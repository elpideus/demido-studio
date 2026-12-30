//! A Discord account's friends: who they are, who asks to be one, whom the person asked, and whom they blocked
//! (DECISIONS G71).
//!
//! Discord says all of them when the account connects (`relationships` in READY), and each change as it comes, so that
//! nothing is ever asked for them. Asking somebody new to be a friend is left to Discord's own app: Discord answers it with
//! a test of whether one is a person, and locks accounts that ask by program.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::members::Shared;
use crate::{Error, Result};

/// Somebody Discord puts in a relation with the person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = LinkedFriend)]
pub struct Friend {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    /// `friend`; `asks` (they ask to be one); `asked` (the person asked them); `blocked`.
    pub state: String,
    /// `online`, `idle`, `dnd` or `offline`, for a friend.
    #[serde(default)]
    pub status: Option<String>,
}

/// What Discord's number of a relation means. Others are of its own making (a suggestion, somebody played with).
fn state_of(kind: u64) -> Option<&'static str> {
    match kind {
        1 => Some("friend"),
        2 => Some("blocked"),
        3 => Some("asks"),
        4 => Some("asked"),
        _ => None,
    }
}

/// One of them, as READY or a change gives it: with the person in it, or by their id beside a list of `users`.
fn friend_of(r: &Value, users: &HashMap<&str, &Value>) -> Option<Friend> {
    let id = r["user"]["id"].as_str().or_else(|| r["user_id"].as_str()).or_else(|| r["id"].as_str())?;
    let user = if r["user"].is_object() { &r["user"] } else { users.get(id).copied().unwrap_or(&Value::Null) };
    let name = r["nickname"].as_str().filter(|n| !n.is_empty()).map_or_else(|| super::discord::name_of(user), str::to_string);
    Some(Friend { id: id.into(), name, username: user["username"].as_str().map(str::to_string), state: state_of(r["type"].as_u64()?)?.into(), status: None })
}

impl Shared {
    /// READY came, with all of them.
    pub(super) fn befriended(&self, ready: &Value) {
        let users: HashMap<&str, &Value> = ready["users"].as_array().into_iter().flatten().filter_map(|u| Some((u["id"].as_str()?, u))).collect();
        let all = ready["relationships"].as_array().into_iter().flatten().filter_map(|r| friend_of(r, &users)).map(|f| (f.id.clone(), f)).collect();
        self.lock().friends = Some(all);
    }

    /// Discord says that one came or changed. A change names only what is new of it.
    pub(super) fn friend_is(&self, d: &Value) {
        let mut s = self.lock();
        let all = s.friends.get_or_insert_default();
        if let Some(new) = friend_of(d, &HashMap::new()) {
            let old = all.remove(&new.id).filter(|_| !d["user"].is_object());
            let new = match old {
                Some(old) => Friend { state: new.state, name: d["nickname"].as_str().filter(|n| !n.is_empty()).map_or(old.name, str::to_string), ..old },
                None => new,
            };
            all.insert(new.id.clone(), new);
        } else if let Some(id) = d["id"].as_str() {
            all.remove(id);
        }
    }

    /// One of them is none any more.
    pub(super) fn friend_was(&self, id: &str) {
        if let Some(all) = &mut self.lock().friends {
            all.remove(id);
        }
    }

    /// All of them by name, with who is online; none: Discord has not said them yet.
    pub(super) fn friends(&self) -> Option<Vec<Friend>> {
        let s = self.lock();
        let mut all: Vec<Friend> = s.friends.as_ref()?.values().cloned().collect();
        for f in all.iter_mut().filter(|f| f.state == "friend") {
            f.status = Some(s.status_of(&f.id).unwrap_or("offline").to_string());
        }
        all.sort_by_cached_key(|f| (f.name.to_lowercase(), f.id.clone()));
        Some(all)
    }
}

impl super::Linked {
    /// A Discord account's friends, who asks to be one, whom the person asked, and whom they blocked.
    pub async fn friends(&self, id: &str) -> Result<Vec<Friend>> {
        self.on_discord(id)?;
        let answer = self.ask(id, json!({ "do": "friends" }), Duration::from_secs(20)).await?;
        serde_json::from_value(answer["friends"].clone()).map_err(|_| Error::Net("Discord has not said yet who your friends are. Try again in a moment.".into()))
    }

    /// Says yes to somebody who asks to be a friend; or no to them, takes back what the person asked, or ends the friendship.
    pub async fn befriend(&self, id: &str, who: &str, yes: bool) -> Result<()> {
        let state = self.friends(id).await?.into_iter().find(|f| f.id == who).map(|f| f.state);
        match (yes, state.as_deref()) {
            // Done already, here or on another device.
            (true, Some("friend")) | (false, None) => return Ok(()),
            (true, Some("asks")) | (false, Some("asks" | "asked" | "friend")) => {}
            (true, _) => return Err(Error::Invalid("They did not ask to be your friend. Ask them in Discord's own app: it wants to see there that you are a person.".into())),
            (false, _) => return Err(Error::Invalid("They are blocked. Unblock them instead.".into())),
        }
        self.ask(id, json!({ "do": "befriend", "id": who, "yes": yes }), Duration::from_secs(30)).await?;
        self.events.tell("linked.friends", Some(id), json!({}));
        Ok(())
    }

    /// Blocks somebody on Discord, or unblocks them.
    pub(super) async fn block_on_discord(&self, id: &str, who: &str, blocked: bool) -> Result<()> {
        self.ask(id, json!({ "do": "block", "id": who, "blocked": blocked }), Duration::from_secs(30)).await?;
        self.events.tell("linked.friends", Some(id), json!({}));
        Ok(())
    }
}
