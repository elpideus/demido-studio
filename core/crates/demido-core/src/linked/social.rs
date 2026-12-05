//! The rest of what WhatsApp's and Telegram's own apps do (DECISIONS G31): stories and statuses (seen, answered,
//! the person's own posted and taken away), groups (made, renamed, described, members added, removed, made admins,
//! an invite link, left), the person's profile (name, about, picture) and their privacy, and scheduled messages:
//! Telegram schedules its own; WhatsApp has none, so Demido keeps them and sends each at its time, while it runs.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::more::Outgoing;
use super::{Chat, Heard, Linked, NewChat, Story};
use crate::{Error, Result, now_ms};

/// A day: how long a story or a status is shown.
const DAY: i64 = 24 * 60 * 60 * 1000;

/// A story or a status the person posts: a WhatsApp text status (its words, background and font), or a photo or
/// a video with a caption (uploaded first).
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct StoryPost {
    #[serde(default)]
    pub text: String,
    /// A text status's background, `0xAARRGGBB`.
    #[serde(default)]
    pub background: Option<u32>,
    /// A text status's font, as WhatsApp numbers them (0 to 5).
    #[serde(default)]
    pub font: Option<i32>,
    #[serde(default)]
    pub file: Option<super::more::OutFile>,
    /// Who it is for (DECISIONS G41): `contacts` (the default), `only` (some people), `except` (contacts but some);
    /// on Telegram also `everyone` and `close` (close friends).
    #[serde(default)]
    pub audience: Option<String>,
    /// The people `only` and `except` name, by their ids.
    #[serde(default)]
    pub people: Vec<String>,
}

/// A group to make: its name and its first members.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewGroup {
    pub name: String,
    pub members: Vec<String>,
}

/// What changes in a group: its name, its description, members added, removed, made admins or no longer; or the
/// person leaves it.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct GroupChange {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub about: Option<String>,
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
    #[serde(default)]
    pub promote: Vec<String>,
    #[serde(default)]
    pub demote: Vec<String>,
    #[serde(default)]
    pub leave: bool,
}

/// The person's own profile, changed: what is said changes.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct ProfileChange {
    #[serde(default)]
    pub name: Option<String>,
    /// Telegram's last name.
    #[serde(default)]
    pub last_name: Option<String>,
    #[serde(default)]
    pub about: Option<String>,
    /// A picture uploaded first (`POST …/uploads`); an empty one takes the picture away.
    #[serde(default)]
    pub picture: Option<String>,
    /// Telegram's username, without the `@`; an empty one takes it away.
    #[serde(default)]
    pub username: Option<String>,
}

/// Whether a Telegram username is one Telegram can take: 5 to 32 letters (a to z), digits or underscores,
/// starting with a letter, not ending with an underscore. Empty takes the username away.
pub fn username_ok(name: &str) -> bool {
    name.is_empty() || ((5..=32).contains(&name.len()) && name.starts_with(|c: char| c.is_ascii_alphabetic()) && !name.ends_with('_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// A message scheduled for later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Scheduled {
    pub chat: String,
    pub id: String,
    /// When it is sent (milliseconds since 1970).
    pub at: i64,
    pub text: String,
    /// What it carries, by kind (`image`, `document`…), if anything.
    pub carries: Option<String>,
    /// `waiting`, `sent` or `failed` (Demido's own, for WhatsApp); Telegram's are all waiting.
    pub state: String,
    pub problem: Option<String>,
}

const STORY_COLUMNS: &str = "who, id, who_name, at, expires, text, media, extra, raw, file, seen, mine";

fn story_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Story> {
    let json = |i: usize| -> rusqlite::Result<Option<Value>> { Ok(r.get::<_, Option<String>>(i)?.and_then(|t| serde_json::from_str(&t).ok())) };
    Ok(Story {
        who: r.get(0)?,
        id: r.get(1)?,
        who_name: r.get(2)?,
        at: r.get(3)?,
        expires: r.get(4)?,
        text: r.get(5)?,
        media: json(6)?,
        extra: json(7)?,
        raw: r.get(8)?,
        file: r.get::<_, Option<String>>(9)?.is_some(),
        seen: r.get::<_, i64>(10)? != 0,
        mine: r.get::<_, i64>(11)? != 0,
    })
}

impl Linked {
    fn both(&self, id: &str) -> Result<String> {
        let service = self.get(id)?.service;
        match service.as_str() {
            "whatsapp" | "telegram" => Ok(service),
            _ => Err(Error::Invalid("Not done for Discord yet.".into())),
        }
    }

    /// Keeps a story: one kept already gets what the service says now, and keeps whether it was seen.
    pub(super) fn keep_story(&self, id: &str, s: &Story) -> Result<()> {
        let expires = if s.expires > 0 { s.expires } else { s.at + DAY };
        self.db.with(|c| {
            c.execute(
                &format!(
                    "INSERT INTO linked_stories ({STORY_COLUMNS}, account) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?11, ?12)
                     ON CONFLICT (account, who, id) DO UPDATE SET who_name = CASE WHEN excluded.who_name = '' THEN linked_stories.who_name ELSE excluded.who_name END,
                        text = excluded.text, media = COALESCE(excluded.media, linked_stories.media),
                        extra = CASE WHEN excluded.extra IS NULL THEN linked_stories.extra
                          WHEN json_extract(linked_stories.extra, '$.viewers') IS NULL THEN excluded.extra
                          ELSE json_set(excluded.extra, '$.viewers', json(json_extract(linked_stories.extra, '$.viewers'))) END,
                        raw = COALESCE(excluded.raw, linked_stories.raw), expires = excluded.expires, seen = MAX(linked_stories.seen, excluded.seen)"
                ),
                rusqlite::params![
                    s.who,
                    s.id,
                    s.who_name,
                    s.at,
                    expires,
                    s.text,
                    s.media.as_ref().map(Value::to_string),
                    s.extra.as_ref().map(Value::to_string),
                    s.raw,
                    s.seen as i64,
                    s.mine as i64,
                    id
                ],
            )
        })?;
        Ok(())
    }

    /// The stories and statuses of the last day, the person's own first, then the newest; Telegram's asked for
    /// again with `fresh`. Those gone are forgotten, with their files.
    pub async fn stories(&self, id: &str, fresh: bool) -> Result<Vec<Story>> {
        let service = self.both(id)?;
        if fresh && service == "telegram" {
            let answer = self.ask(id, json!({ "do": "stories" }), Duration::from_secs(60)).await?;
            for s in answer["stories"].as_array().into_iter().flatten() {
                if let Ok(story) = serde_json::from_value::<Story>(s.clone()) {
                    self.keep_story(id, &story)?;
                }
            }
        }
        let gone: Vec<String> = self
            .db
            .with(|c| c.prepare("SELECT file FROM linked_stories WHERE account = ?1 AND expires < ?2 AND file IS NOT NULL")?.query_map(rusqlite::params![id, now_ms()], |r| r.get(0))?.collect())?;
        for f in gone {
            let _ = std::fs::remove_file(self.folder(id).join("stories").join(f));
        }
        self.db.with(|c| c.execute("DELETE FROM linked_stories WHERE account = ?1 AND expires < ?2", rusqlite::params![id, now_ms()]))?;
        let mut all: Vec<Story> =
            self.db.with(|c| c.prepare(&format!("SELECT {STORY_COLUMNS} FROM linked_stories WHERE account = ?1 ORDER BY mine DESC, at"))?.query_map([id], story_row)?.collect())?;
        // A name the address book knows is the better one.
        let chats = self.chats(id)?;
        for s in all.iter_mut() {
            if let Some(c) = chats.iter().find(|c| c.id == s.who && !super::is_placeholder(&c.name, &c.id)) {
                s.who_name = c.name.clone();
            }
        }
        Ok(all)
    }

    fn one_story(&self, id: &str, who: &str, story: &str) -> Result<Story> {
        self.db
            .with(|c| {
                c.query_row(&format!("SELECT {STORY_COLUMNS} FROM linked_stories WHERE account = ?1 AND who = ?2 AND id = ?3"), [id, who, story], story_row)
                    .map(Some)
                    .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
            })?
            .ok_or_else(|| Error::NotFound("Demido keeps no such story.".into()))
    }

    /// A story's file: kept once fetched.
    pub async fn story_file(&self, id: &str, who: &str, story: &str) -> Result<(PathBuf, String)> {
        let service = self.both(id)?;
        let s = self.one_story(id, who, story)?;
        let media = s.media.clone().ok_or_else(|| Error::NotFound("This story carries no file.".into()))?;
        let mime = super::more::mime_of(&media);
        let dir = self.folder(id).join("stories");
        let kept: Option<String> = self.db.with(|c| c.query_row("SELECT file FROM linked_stories WHERE account = ?1 AND who = ?2 AND id = ?3", [id, who, story], |r| r.get(0)))?;
        if let Some(path) = kept.map(|k| dir.join(k)).filter(|p| p.is_file()) {
            return Ok((path, mime));
        }
        tokio::fs::create_dir_all(&dir).await?;
        let file = format!("{}-{}.{}", super::more::safe(who), super::more::safe(story), super::more::ext_of(&mime));
        let path = dir.join(&file);
        if service == "telegram" {
            self.ask(id, json!({ "do": "story_file", "who": who, "id": story, "path": path }), Duration::from_secs(300)).await?;
        } else {
            let raw = s.raw.ok_or_else(|| Error::NotFound("Demido kept no way to fetch this status.".into()))?;
            self.ask(id, json!({ "do": "download", "raw": raw, "path": path, "chat": "status@broadcast", "id": story, "from_id": who, "mine": s.mine }), Duration::from_secs(300)).await?;
        }
        self.db.with(|c| c.execute("UPDATE linked_stories SET file = ?4 WHERE account = ?1 AND who = ?2 AND id = ?3", rusqlite::params![id, who, story, file]))?;
        Ok((path, mime))
    }

    /// The person saw a story: kept so; and, where the account sends read receipts, the one who showed it is told,
    /// as the services' apps do.
    pub async fn see_story(&self, id: &str, who: &str, story: &str) -> Result<()> {
        let account = self.get(id)?;
        let s = self.one_story(id, who, story)?;
        if !s.seen && !s.mine && account.send_read {
            let what = if account.service == "telegram" { json!({ "do": "story_read", "who": who, "id": story }) } else { json!({ "do": "status_seen", "who": who, "id": story }) };
            self.ask(id, what, Duration::from_secs(30)).await?;
        }
        self.heard(id, Heard::StorySeen { who: who.into(), ids: vec![story.into()] })
    }

    /// Answers someone's story or status: a message to them, in answer to it.
    pub async fn reply_story(&self, id: &str, who: &str, story: &str, text: &str) -> Result<()> {
        let service = self.both(id)?;
        let s = self.one_story(id, who, story)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        if service == "telegram" {
            self.ask(id, json!({ "do": "story_reply", "who": who, "id": story, "text": text }), Duration::from_secs(30)).await?;
        } else {
            let quote = json!({ "id": story, "from_id": who, "mine": false, "raw": s.raw, "status": true });
            let answer = self.ask(id, json!({ "do": "send", "chat": who, "text": text, "quote": quote }), Duration::from_secs(60)).await?;
            let line = super::whatsapp::line_from(&answer["line"]);
            self.keep_line(id, &line)?;
            self.touch(id, who, &line, false)?;
        }
        self.events.append("linked.story_answered", Some(id), json!({}))?;
        Ok(())
    }

    /// The people a WhatsApp status goes to: the person's contacts, as their chats name them.
    fn status_recipients(&self, id: &str) -> Result<Vec<String>> {
        Ok(self.chats(id)?.into_iter().filter(|c| c.kind == "direct" && c.id.ends_with("@s.whatsapp.net") && !super::is_placeholder(&c.name, &c.id)).map(|c| c.id).collect())
    }

    /// Posts a story or a status as the person, for a day.
    pub async fn post_story(&self, id: &str, post: StoryPost) -> Result<Story> {
        let (account, me) = self.with_me(id)?;
        self.both(id)?;
        let file = match &post.file {
            Some(f) => {
                let path = self.folder(id).join("outbox").join(super::more::safe(&f.upload));
                if !path.is_file() {
                    return Err(Error::Invalid("The file is not here any more: add it again.".into()));
                }
                Some(json!({ "path": path, "kind": f.kind, "mime": f.mime, "seconds": f.seconds, "width": f.width, "height": f.height, "thumb": f.thumb }))
            }
            None if account.service == "telegram" => return Err(Error::Invalid("A Telegram story is a photo or a video.".into())),
            None if post.text.trim().is_empty() => return Err(Error::Invalid("Write something, or add a photo or a video.".into())),
            None => None,
        };
        let audience = post.audience.clone().unwrap_or_else(|| "contacts".into());
        let allowed: &[&str] = if account.service == "telegram" { &["everyone", "contacts", "close", "only", "except"] } else { &["contacts", "only", "except"] };
        if !allowed.contains(&audience.as_str()) {
            return Err(Error::Invalid(format!("\"{audience}\" is not who a story can be for here.")));
        }
        if matches!(audience.as_str(), "only" | "except") && post.people.is_empty() {
            return Err(Error::Invalid("Choose the people.".into()));
        }
        // Whom a status goes to: WhatsApp's status is sent to each who may see it.
        let to: Vec<String> = match audience.as_str() {
            "only" => post.people.clone(),
            "except" => self.status_recipients(id)?.into_iter().filter(|c| !post.people.contains(c)).collect(),
            _ => self.status_recipients(id)?,
        };
        let answer = if account.service == "telegram" {
            self.ask(id, json!({ "do": "story_post", "file": file, "text": post.text, "audience": audience, "people": post.people }), Duration::from_secs(300)).await?
        } else {
            if to.is_empty() {
                return Err(Error::Invalid("A status goes to your contacts, and Demido knows none of them yet.".into()));
            }
            self.ask(id, json!({ "do": "status_post", "text": post.text, "background": post.background, "font": post.font, "file": file, "to": to, "audience": audience }), Duration::from_secs(300))
                .await?
        };
        let mut story: Story = serde_json::from_value(answer["story"].clone()).map_err(|e| Error::Other(format!("the story came back unread ({e})")))?;
        story.who = me;
        story.mine = true;
        story.seen = true;
        if account.service == "whatsapp" {
            // Whom it went to, to take it back from the same people.
            story.raw = Some(json!({ "raw": answer["story"]["raw"], "to": to }).to_string());
        }
        // Who it is for, to say it beside it.
        story.extra.get_or_insert_with(|| json!({}))["audience"] = json!({ "kind": audience, "people": post.people.len() });
        self.keep_story(id, &story)?;
        self.events.append("linked.story_posted", Some(id), json!({ "file": post.file.as_ref().map(|f| f.kind.clone()) }))?;
        self.one_story(id, &story.who, &story.id)
    }

    /// Who saw one of the person's own stories, the first to see it first (DECISIONS G41): Telegram's list, with
    /// how each reacted; WhatsApp's from the receipts its contacts' phones sent, each named as Demido knows them.
    pub async fn story_viewers(&self, id: &str, story: &str) -> Result<Value> {
        let (account, me) = self.with_me(id)?;
        let s = self.one_story(id, &me, story)?;
        if account.service == "telegram" {
            return self.ask(id, json!({ "do": "story_views", "id": story }), Duration::from_secs(30)).await;
        }
        let mut views: Vec<Value> = s.extra.as_ref().and_then(|e| e["viewers"].as_array().cloned()).unwrap_or_default();
        for v in views.iter_mut() {
            let ids: Vec<String> = v["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            v["name"] = json!(self.name_of(id, &ids)?);
        }
        views.sort_by_key(|v| v["at"].as_i64().unwrap_or(0));
        Ok(json!({ "count": views.len(), "views": views }))
    }

    /// Takes one of the person's stories away.
    pub async fn delete_story(&self, id: &str, story: &str) -> Result<()> {
        let (account, me) = self.with_me(id)?;
        let s = self.one_story(id, &me, story)?;
        if account.service == "telegram" {
            self.ask(id, json!({ "do": "story_delete", "id": story }), Duration::from_secs(30)).await?;
        } else {
            let kept: Value = s.raw.as_deref().and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
            let to = kept["to"].as_array().cloned().filter(|t| !t.is_empty()).map(Value::from).unwrap_or_else(|| json!(self.status_recipients(id).unwrap_or_default()));
            self.ask(id, json!({ "do": "status_revoke", "id": story, "to": to }), Duration::from_secs(60)).await?;
        }
        self.heard(id, Heard::StoryGone { who: me, id: story.into() })
    }

    /* ───────── groups ───────── */

    /// Makes a group with its first members; the person is its admin.
    pub async fn new_group(&self, id: &str, group: NewGroup) -> Result<Chat> {
        self.both(id)?;
        let name = group.name.trim();
        if name.is_empty() || group.members.is_empty() {
            return Err(Error::Invalid("A group needs a name and one member at least.".into()));
        }
        let answer = self.ask(id, json!({ "do": "group_new", "name": name, "members": group.members }), Duration::from_secs(60)).await?;
        let chat = answer["chat"].as_str().ok_or_else(|| Error::Net("The group was made, but its id did not come back.".into()))?.to_string();
        self.heard(id, Heard::Chats(vec![NewChat { id: chat.clone(), name: name.into(), kind: "group".into(), ..NewChat::default() }]))?;
        self.events.append("linked.group_made", Some(id), json!({ "members": group.members.len() }))?;
        self.chats(id)?.into_iter().find(|c| c.id == chat).ok_or_else(|| Error::NotFound("The group was not kept.".into()))
    }

    /// Changes a group: what the person may change there (an admin's, mostly). What went wrong for members who
    /// could not be added comes back.
    pub async fn change_group(&self, id: &str, chat: &str, change: GroupChange) -> Result<Value> {
        self.both(id)?;
        let answer = self
            .ask(
                id,
                json!({ "do": "group_set", "chat": chat, "name": change.name, "about": change.about, "add": change.add, "remove": change.remove, "promote": change.promote, "demote": change.demote, "leave": change.leave }),
                Duration::from_secs(60),
            )
            .await?;
        if change.leave && chat.ends_with("@newsletter") {
            // A channel unfollowed is gone from the person's list, as in WhatsApp (G38).
            self.heard(id, Heard::Cleared { chat: chat.into(), delete: true })?;
            return Ok(json!({ "problems": [] }));
        } else if change.leave {
            self.heard(id, Heard::Chats(vec![NewChat { id: chat.into(), archived: Some(true), ..NewChat::default() }]))?;
        } else if change.name.is_some() || change.about.is_some() {
            self.heard(id, Heard::Chats(vec![NewChat { id: chat.into(), name: change.name.clone().unwrap_or_default(), about: change.about.clone(), ..NewChat::default() }]))?;
        }
        // The members as they are now.
        if !change.leave {
            let _ = self.info(id, chat).await;
        }
        Ok(json!({ "problems": answer["problems"] }))
    }

    /// A group's invite link; `reset` makes a new one, and the old stops working.
    pub async fn invite_link(&self, id: &str, chat: &str, reset: bool) -> Result<String> {
        self.both(id)?;
        let answer = self.ask(id, json!({ "do": "group_link", "chat": chat, "reset": reset }), Duration::from_secs(30)).await?;
        answer["link"].as_str().map(str::to_string).ok_or_else(|| Error::Net("No link came back.".into()))
    }

    /* ───────── the person's profile and privacy ───────── */

    /// The person's own profile: name, about, number, username.
    pub async fn profile(&self, id: &str) -> Result<Value> {
        self.both(id)?;
        let (_, me) = self.with_me(id)?;
        let mut answer = self.ask(id, json!({ "do": "profile" }), Duration::from_secs(30)).await?;
        answer["id"] = json!(me);
        Ok(clean(answer))
    }

    /// Changes the person's profile at the service.
    pub async fn set_profile(&self, id: &str, change: ProfileChange) -> Result<Value> {
        self.both(id)?;
        let picture = match change.picture.as_deref() {
            Some("") => Some(json!("")),
            Some(upload) => {
                let path = self.folder(id).join("outbox").join(super::more::safe(upload));
                if !path.is_file() {
                    return Err(Error::Invalid("The picture is not here any more: add it again.".into()));
                }
                Some(json!(path))
            }
            None => None,
        };
        let username = change.username.as_deref().map(|u| u.trim().trim_start_matches('@').to_string());
        if let Some(u) = &username {
            if self.get(id)?.service != "telegram" {
                return Err(Error::Invalid("A username is changed here only for Telegram.".into()));
            }
            if !username_ok(u) {
                return Err(Error::Invalid("A Telegram username is 5 to 32 letters, digits or underscores, starts with a letter and does not end with an underscore.".into()));
            }
        }
        self.ask(id, json!({ "do": "profile_set", "name": change.name, "last_name": change.last_name, "about": change.about, "picture": picture, "username": username }), Duration::from_secs(60))
            .await?;
        if let Some(u) = &username {
            // The account is shown by its username, or by its number without one.
            let handle = if u.is_empty() { self.ask(id, json!({ "do": "profile" }), Duration::from_secs(30)).await?["phone"].as_str().unwrap_or_default().to_string() } else { format!("@{u}") };
            if !handle.is_empty() {
                self.db.with(|c| c.execute("UPDATE linked_accounts SET handle = ?2 WHERE id = ?1", [id, &handle]))?;
                self.events.tell("linked.changed", Some(id), json!({}));
            }
        }
        if let Some(name) = change.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            let full = match change.last_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                Some(last) => format!("{name} {last}"),
                None => name.to_string(),
            };
            self.db.with(|c| c.execute("UPDATE linked_accounts SET name = ?2 WHERE id = ?1", [id, &full]))?;
            self.events.tell("linked.changed", Some(id), json!({}));
        }
        if picture.is_some() {
            let (_, me) = self.with_me(id)?;
            self.heard(id, Heard::Picture { id: me })?;
        }
        self.profile(id).await
    }

    /// The person's privacy at the service: who sees what, each as one of the service's own choices.
    pub async fn privacy(&self, id: &str) -> Result<Value> {
        self.both(id)?;
        self.ask(id, json!({ "do": "privacy" }), Duration::from_secs(30)).await.map(|a| a["settings"].clone())
    }

    /// Changes one of the person's privacy settings at the service.
    pub async fn set_privacy(&self, id: &str, key: &str, value: &str) -> Result<Value> {
        self.both(id)?;
        self.ask(id, json!({ "do": "privacy_set", "key": key, "value": value }), Duration::from_secs(30)).await?;
        self.events.append("linked.privacy", Some(id), json!({ "key": key, "value": value }))?;
        self.privacy(id).await
    }

    /* ───────── scheduled messages ───────── */

    /// Schedules a message: Telegram keeps and sends it itself; WhatsApp's is kept by Demido and sent at its time,
    /// while Demido runs.
    pub async fn schedule(&self, id: &str, chat: &str, at: i64, out: Outgoing) -> Result<Scheduled> {
        let service = self.both(id)?;
        if at <= now_ms() + 30_000 {
            return Err(Error::Invalid("Pick a time later than now.".into()));
        }
        if out.text.trim().is_empty() && out.file.is_none() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        if service == "telegram" {
            let file = out.file.as_ref().map(|f| json!({ "path": self.folder(id).join("outbox").join(super::more::safe(&f.upload)), "kind": f.kind, "name": f.name, "mime": f.mime, "seconds": f.seconds, "width": f.width, "height": f.height }));
            let answer = self.ask(id, json!({ "do": "send", "chat": chat, "text": out.text, "file": file, "schedule": at / 1000, "silent": out.silent }), Duration::from_secs(300)).await?;
            let line = super::whatsapp::line_from(&answer["line"]);
            return Ok(Scheduled {
                chat: chat.into(),
                id: line.id,
                at,
                text: line.text,
                carries: line.media.and_then(|m| m["kind"].as_str().map(str::to_string)),
                state: "waiting".into(),
                problem: None,
            });
        }
        let sid = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
        let body = json!({ "text": out.text, "quote": out.quote, "file": out.file.as_ref().map(|f| json!({ "upload": f.upload, "kind": f.kind, "name": f.name, "mime": f.mime, "seconds": f.seconds, "width": f.width, "height": f.height, "thumb": f.thumb, "waveform": f.waveform })) });
        self.db.with(|c| {
            c.execute("INSERT INTO linked_scheduled (account, chat, id, at, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", rusqlite::params![id, chat, sid, at, body.to_string(), now_ms()])
        })?;
        self.events.append("linked.scheduled", Some(id), json!({ "chat": chat, "in_minutes": (at - now_ms()) / 60_000 }))?;
        Ok(Scheduled { chat: chat.into(), id: sid, at, text: out.text, carries: out.file.map(|f| f.kind), state: "waiting".into(), problem: None })
    }

    /// A chat's scheduled messages, the soonest first (WhatsApp's own, sent or not, for a day after).
    pub async fn scheduled(&self, id: &str, chat: &str) -> Result<Vec<Scheduled>> {
        if self.both(id)? == "telegram" {
            // Telegram lists a channel's scheduled messages only to its admins: for the others there are none.
            let answer = match self.ask(id, json!({ "do": "scheduled", "chat": chat }), Duration::from_secs(30)).await {
                Ok(a) => a,
                Err(e) if e.to_string().contains("ADMIN_REQUIRED") || e.to_string().contains("CHANNEL_PRIVATE") => return Ok(Vec::new()),
                Err(e) => return Err(e),
            };
            let mut out: Vec<Scheduled> = answer["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| Scheduled {
                    chat: chat.into(),
                    id: l["id"].as_str().unwrap_or_default().into(),
                    at: l["at"].as_i64().unwrap_or(0),
                    text: l["text"].as_str().unwrap_or_default().into(),
                    carries: l["media"]["kind"].as_str().map(str::to_string),
                    state: "waiting".into(),
                    problem: None,
                })
                .collect();
            out.sort_by_key(|s| s.at);
            return Ok(out);
        }
        self.db.with(|c| {
            c.prepare("SELECT chat, id, at, body, state, problem FROM linked_scheduled WHERE account = ?1 AND chat = ?2 AND (state != 'sent' OR at > ?3) ORDER BY at")?
                .query_map(rusqlite::params![id, chat, now_ms() - DAY], |r| {
                    let body: Value = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
                    Ok(Scheduled {
                        chat: r.get(0)?,
                        id: r.get(1)?,
                        at: r.get(2)?,
                        text: body["text"].as_str().unwrap_or_default().into(),
                        carries: body["file"]["kind"].as_str().map(str::to_string),
                        state: r.get(4)?,
                        problem: r.get(5)?,
                    })
                })?
                .collect()
        })
    }

    /// Takes a scheduled message back, or (`now`) sends it at once.
    pub async fn unschedule(&self, id: &str, chat: &str, sid: &str, now: bool) -> Result<()> {
        if self.both(id)? == "telegram" {
            self.ask(id, json!({ "do": if now { "scheduled_send" } else { "scheduled_delete" }, "chat": chat, "id": sid }), Duration::from_secs(30)).await?;
            return Ok(());
        }
        if now {
            self.send_scheduled(id, sid).await
        } else {
            self.db.with(|c| c.execute("DELETE FROM linked_scheduled WHERE account = ?1 AND id = ?2 AND state = 'waiting'", [id, sid]))?;
            Ok(())
        }
    }

    async fn send_scheduled(&self, id: &str, sid: &str) -> Result<()> {
        let (chat, body): (String, String) =
            self.db.with(|c| c.query_row("SELECT chat, body FROM linked_scheduled WHERE account = ?1 AND id = ?2 AND state = 'waiting'", [id, sid], |r| Ok((r.get(0)?, r.get(1)?))))?;
        let out: Outgoing = serde_json::from_str(&body).map_err(|e| Error::Other(format!("a scheduled message could not be read ({e})")))?;
        let went = self.send_full(id, &chat, out).await;
        let (state, problem) = match &went {
            Ok(_) => ("sent", None),
            Err(e) => ("failed", Some(e.to_string())),
        };
        self.db.with(|c| c.execute("UPDATE linked_scheduled SET state = ?3, problem = ?4 WHERE account = ?1 AND id = ?2", rusqlite::params![id, sid, state, problem]))?;
        self.events.tell("linked.scheduled", Some(id), json!({ "chat": chat, "state": state }));
        went.map(|_| ())
    }

    /// Sends WhatsApp's scheduled messages at their time, as long as Demido runs: looked at every 20 seconds.
    pub fn run_schedules(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(20));
            loop {
                tick.tick().await;
                let due: Vec<(String, String)> = me
                    .db
                    .with(|c| {
                        c.prepare("SELECT account, id FROM linked_scheduled WHERE state = 'waiting' AND at <= ?1 ORDER BY at LIMIT 20")?
                            .query_map([now_ms()], |r| Ok((r.get(0)?, r.get(1)?)))?
                            .collect()
                    })
                    .unwrap_or_default();
                for (account, sid) in due {
                    let _ = me.send_scheduled(&account, &sid).await;
                }
            }
        });
    }
}

/// An answer of the helper without its own fields.
fn clean(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.remove("event");
        o.remove("n");
    }
    v
}
