//! What the person looks up or sets in a chat app beyond its messages (DECISIONS G64 to G69): Discord's servers, the posts
//! of a forum and the threads of a channel; whom a message may name; everything a chat ever held, by what it carries; who
//! read a message; which messages stay where the others disappear; and who asks to join a WhatsApp group.
//!
//! What a service can say itself is asked of it when the person looks, a page at a time, and nothing is asked beforehand.

use std::collections::HashMap;
use std::time::Duration;

use rusqlite::OptionalExtension as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{Chat, Heard, Line, Linked, NewChat, READ};
use crate::{Error, Result};

/// How many found messages a page of a chat's holds.
const FOUND: usize = 50;

/// A new post of a forum, with its first message.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = LinkedNewPost)]
pub struct NewPost {
    pub name: String,
    pub text: String,
    /// The forum's tags it has, by their ids.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Whom its words name (`Outgoing.mentions`).
    #[serde(default)]
    pub mentions: Vec<String>,
}

/// Messages of a chat found by what they carry or say, the newest first.
#[derive(Clone, Debug, Default, Serialize, ToSchema)]
#[schema(as = LinkedFound)]
pub struct Found {
    pub lines: Vec<Line>,
    /// Older ones may be found: ask again with the last one's id as `before`.
    pub more: bool,
    /// How many there are in all, where the service says.
    pub total: Option<i64>,
    /// Whether all there are were looked through. Else only those on this computer were: WhatsApp keeps none itself, and
    /// the others cannot be asked while they are not connected.
    pub whole: bool,
}

/// What to find in a chat.
#[derive(Clone, Debug, Default, Deserialize, utoipa::IntoParams)]
pub struct Look {
    /// `photos` (and videos), `files`, `links`, `voice`, `music`, or `named` (those that name the person). Left out: any.
    pub kind: Option<String>,
    /// Words in them.
    pub q: Option<String>,
    /// Those before this message, by its id.
    pub before: Option<String>,
    /// In one of a Telegram forum's topics only.
    pub topic: Option<String>,
    /// In every channel of the chat's Discord server.
    #[serde(default)]
    pub everywhere: bool,
}

/// A chat as the connection to its service says one, in JSON, and back: a thread found or made, which no event told of.
pub(super) fn said_of(chat: &NewChat) -> Value {
    json!({ "id": chat.id, "name": chat.name, "kind": chat.kind, "place": chat.place, "about": chat.about, "muted_until": chat.muted_until, "extra": chat.extra })
}

fn chat_said(v: &Value) -> Option<NewChat> {
    let text = |k: &str| v[k].as_str().map(str::to_string);
    Some(NewChat {
        id: text("id").filter(|i| !i.is_empty())?,
        name: text("name").unwrap_or_default(),
        kind: text("kind").unwrap_or_else(|| "channel".into()),
        place: text("place"),
        about: text("about"),
        muted_until: v["muted_until"].as_i64(),
        extra: Some(v["extra"].clone()).filter(Value::is_object),
        ..NewChat::default()
    })
}

impl Linked {
    pub(super) fn on_discord(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "discord" => Ok(()),
            _ => Err(Error::Invalid("This is Discord's: the other services do not have it.".into())),
        }
    }

    /// One chat as it is kept.
    pub(super) fn chat_kept(&self, id: &str, chat: &str) -> Result<Chat> {
        self.chats(id)?.into_iter().find(|c| c.id == chat).ok_or_else(|| Error::NotFound("Demido keeps no such chat.".into()))
    }

    fn server_of(&self, id: &str, chat: &str) -> Result<Option<String>> {
        Ok(self.chats(id)?.into_iter().find(|c| c.id == chat).and_then(|c| c.extra).and_then(|e| e["server"].as_str().map(str::to_string)))
    }

    /* ───────── Discord's servers, forums and threads ───────── */

    /// Mutes a whole server, or one group of its channels, until a moment, until the person says otherwise (-1), or no
    /// longer (0), on all their devices.
    pub async fn mute_server(&self, id: &str, server: &str, group: Option<&str>, until: i64) -> Result<()> {
        self.on_discord(id)?;
        if until > 0 && until <= crate::now_ms() {
            return Err(Error::Invalid("Choose a time that is still to come.".into()));
        }
        // What it means for each channel is told by Discord, which says the person's settings again.
        let what = match group {
            Some(group) => json!({ "do": "chat_set", "chat": group, "server": server, "muted_until": until }),
            None => json!({ "do": "server_set", "server": server, "muted_until": until }),
        };
        self.act(id, what, Duration::from_secs(30), Vec::new()).await.map(|_| ())
    }

    /// Every channel of a server is read, on all the person's devices, as Discord's own app marks a server read.
    pub async fn read_server(&self, id: &str, server: &str) -> Result<()> {
        self.on_discord(id)?;
        let unread: Vec<(String, Option<String>)> =
            self.chats(id)?.into_iter().filter(|c| c.unread > 0 && c.extra.as_ref().is_some_and(|e| e["server"] == server)).map(|c| (c.id, c.read_to)).collect();
        if unread.is_empty() {
            return Ok(());
        }
        let mut upto = Vec::new();
        for (chat, before) in &unread {
            upto.push(json!({ "channel_id": chat, "message_id": self.kept(id, chat, None)?.into_iter().rev().find(|l| !l.deleted).map(|l| l.id), "read_to": before }));
        }
        self.db.with(|c| {
            for (chat, _) in &unread {
                c.execute(&format!("{READ} WHERE account = ?1 AND id = ?2"), [id, chat])?;
            }
            Ok(())
        })?;
        self.events.tell("linked.chats", Some(id), json!({}));
        if !self.get(id)?.send_read {
            return Ok(());
        }
        self.ask(id, json!({ "do": "server_read", "chats": upto }), Duration::from_secs(60)).await.map(|_| ())
    }

    /// A chat is unread again from one of its messages on, on all the person's devices, as Discord's "Mark unread" does.
    pub async fn unread_from(&self, id: &str, chat: &str, msg: &str) -> Result<()> {
        self.on_discord(id)?;
        self.one(id, chat, msg)?;
        // Read up to the moment before it: an id begins with its time.
        let before = super::discord::just_before(msg).ok_or_else(|| Error::Invalid("Demido does not know this message's place in the chat.".into()))?;
        let then = vec![Heard::UnreadAfter { chat: chat.into(), id: before.clone() }];
        self.act(id, json!({ "do": "unread", "chat": chat, "id": before }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// The posts of a forum, or the threads of a channel, those last written in first: 25 from a place on, found by name or
    /// by tags. Each is a chat of its own from now on, with its first message.
    pub async fn posts(&self, id: &str, chat: &str, q: &str, tags: &[String], offset: u64) -> Result<Value> {
        self.on_discord(id)?;
        let mut answer = self.ask(id, json!({ "do": "posts", "chat": chat, "q": q, "tags": tags, "offset": offset }), Duration::from_secs(40)).await?;
        let mut chats = Vec::new();
        for post in answer["posts"].as_array_mut().into_iter().flatten() {
            chats.extend(chat_said(&post["chat"]));
            let by = [post["by"].as_str().unwrap_or_default().to_string()];
            post["by_name"] = json!(post["first"]["from_name"].as_str().filter(|_| post["first"]["from_id"] == post["by"]).map(str::to_string).or(self.name_of(id, &by)?));
            post.as_object_mut().map(|p| (p.remove("channel"), p.remove("chat")));
        }
        self.heard(id, Heard::Chats(chats))?;
        for post in answer["posts"].as_array().into_iter().flatten().filter(|p| p["first"].is_object()) {
            self.keep_alone(id, &super::whatsapp::line_from(&post["first"]))?;
        }
        Ok(answer)
    }

    /// A new post in a forum, as the person: the chat it is.
    pub async fn new_post(&self, id: &str, chat: &str, post: NewPost) -> Result<Chat> {
        self.on_discord(id)?;
        let (name, text) = (post.name.trim(), post.text.trim());
        if name.is_empty() || text.is_empty() {
            return Err(Error::Invalid("Give the post a title, and write its first message.".into()));
        }
        if name.chars().count() > 100 || text.chars().count() > super::longest("discord") {
            return Err(Error::Invalid(format!("A title is 100 characters at most, and a message {}.", super::longest("discord"))));
        }
        let forum = self.chat_kept(id, chat)?;
        let tags = forum.extra.as_ref().map(|e| e["tags"].clone()).unwrap_or_default();
        let guarded = |t: &String| tags.as_array().into_iter().flatten().any(|x| x["id"] == t.as_str() && x["guarded"] == true);
        if post.tags.len() > 5 || post.tags.iter().any(guarded) {
            return Err(Error::Invalid("A post has five tags at most, and some are for the server's moderators only.".into()));
        }
        self.made(id, json!({ "do": "post_new", "chat": chat, "name": name, "text": text, "tags": post.tags, "mentions": post.mentions })).await
    }

    /// A new thread in a channel, on one of its messages or on none: the chat it is.
    pub async fn new_thread(&self, id: &str, chat: &str, name: &str, on: Option<&str>) -> Result<Chat> {
        self.on_discord(id)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(Error::Invalid("Give the thread a name, of 100 characters at most.".into()));
        }
        let made = self.made(id, json!({ "do": "thread_new", "chat": chat, "id": on, "name": name })).await?;
        if let Some(on) = on.filter(|on| self.one(id, chat, on).is_ok()) {
            let thread = json!({ "thread": { "id": made.id, "name": made.name, "count": 0 } });
            self.heard(id, Heard::Changed { chat: chat.into(), id: on.into(), media: None, extra: Some(thread) })?;
        }
        Ok(made)
    }

    /// Something made at Discord that is a chat of its own.
    async fn made(&self, id: &str, what: Value) -> Result<Chat> {
        let answer = self.act(id, what, Duration::from_secs(40), Vec::new()).await?;
        let chat = chat_said(&answer["chat"]).ok_or_else(|| Error::Net("Discord did not say what it made. Look for it in the list.".into()))?;
        let made = chat.id.clone();
        self.heard(id, Heard::Chats(vec![chat]))?;
        self.chat_kept(id, &made)
    }

    /// The person follows a Discord thread or post, or no longer: it is in their list, and tells them what is new. Or they
    /// go into an open Telegram group or channel that they were only looking at.
    pub async fn join_thread(&self, id: &str, chat: &str, on: bool) -> Result<()> {
        let mut extra = self.chat_kept(id, chat)?.extra.unwrap_or_else(|| json!({}));
        if on && extra["left"] == true {
            extra["left"] = json!(false);
            let then = vec![Heard::Chats(vec![NewChat { id: chat.into(), extra: Some(extra), ..NewChat::default() }])];
            let answer = self.act(id, json!({ "do": "group_join", "chat": chat }), Duration::from_secs(30), Vec::new()).await?;
            if answer["waits"] == true {
                return Err(Error::Invalid("You have asked to join. An admin decides.".into()));
            }
            return then.into_iter().try_for_each(|h| self.heard(id, h).map(|_| ()));
        }
        self.on_discord(id)?;
        extra["joined"] = json!(on);
        let then = vec![Heard::Chats(vec![NewChat { id: chat.into(), extra: Some(extra), ..NewChat::default() }])];
        self.act(id, json!({ "do": "thread_join", "chat": chat, "on": on }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// The picture of one of Discord's own emoji, by its number: fetched once, and kept for good, as a number is never given
    /// to another.
    pub async fn emoji_file(&self, id: &str, emoji: &str, moving: bool) -> Result<std::path::PathBuf> {
        self.on_discord(id)?;
        if emoji.is_empty() || emoji.len() > 20 || !emoji.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Invalid("This is not an emoji of Discord's.".into()));
        }
        let dir = self.folder(id).join("emoji");
        let path = dir.join(format!("{emoji}{}.webp", if moving { "a" } else { "" }));
        let none = dir.join(format!("{emoji}.none"));
        if path.is_file() {
            return Ok(path);
        }
        // One Discord no longer has is not asked for again for a day.
        if std::fs::metadata(&none).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(86_400)) {
            return Err(Error::NotFound("Discord no longer has this emoji.".into()));
        }
        tokio::fs::create_dir_all(&dir).await?;
        // Beside its place, and moved there whole: many messages show the same one at once.
        let coming = dir.join(format!("{emoji}.{}", uuid::Uuid::new_v4().simple()));
        match self.ask(id, json!({ "do": "emoji", "id": emoji, "moving": moving, "path": coming }), Duration::from_secs(30)).await {
            Ok(_) => {
                tokio::fs::rename(&coming, &path).await?;
                Ok(path)
            }
            Err(Error::NotFound(_)) => {
                let _ = std::fs::write(&none, b"");
                Err(Error::NotFound("Discord no longer has this emoji.".into()))
            }
            Err(e) => Err(e),
        }
    }

    /* ───────── whom a message may name ───────── */

    /// Whom a message in a chat may name, by a part of their name: `[{ id, name, username, kind }]`, `kind` being `person`,
    /// or in a Discord server `role` or `everyone` where the person may name them.
    pub async fn people_to_name(&self, id: &str, chat: &str, q: &str, topic: Option<&str>) -> Result<Value> {
        let service = self.any_service(id)?;
        if chat.starts_with("secret:") {
            return Ok(json!([]));
        }
        let kept = self.chat_kept(id, chat)?;
        let of_service = match service.as_str() {
            "telegram" => kept.kind == "group",
            "discord" => self.server_of(id, chat)?.is_some(),
            _ => false,
        };
        if of_service {
            let answer = self.ask(id, json!({ "do": "people", "chat": chat, "q": q, "topic": topic }), Duration::from_secs(20)).await?;
            return Ok(answer["people"].clone());
        }
        let (_, me) = self.with_me(id)?;
        let mut members = kept.members.clone().unwrap_or_default();
        if kept.kind == "group" && members.as_array().is_none_or(Vec::is_empty) && service == "whatsapp" {
            members = self.info(id, chat).await?["members"].clone();
        }
        let q = q.trim().to_lowercase();
        let mine = |who: &str| who == me;
        let mut people = Vec::new();
        for m in members.as_array().into_iter().flatten() {
            let ids: Vec<String> = ["id", "phone", "lid"].iter().filter_map(|k| m[*k].as_str().map(str::to_string)).collect();
            let Some(who) = ids.first() else { continue };
            if ids.iter().any(|i| mine(i)) {
                continue;
            }
            let number = ids.iter().find_map(|i| i.strip_suffix("@s.whatsapp.net")).map(|n| format!("+{n}"));
            let name = self.name_of(id, &ids)?.or_else(|| m["name"].as_str().map(str::to_string)).or_else(|| number.clone());
            let Some(name) = name else { continue };
            if q.is_empty() || name.to_lowercase().split_whitespace().any(|w| w.starts_with(&q)) || name.to_lowercase().starts_with(&q) || number.as_ref().is_some_and(|n| n.contains(&q)) {
                people.push(json!({ "id": who, "name": name, "username": number.filter(|n| *n != name), "kind": "person" }));
            }
        }
        people.sort_by_key(|p| p["name"].as_str().unwrap_or_default().to_lowercase());
        people.truncate(50);
        Ok(json!(people))
    }

    /* ───────── all a chat ever held ───────── */

    /// A chat's photos, files, links and voice messages, or those that say something, however old: asked of the service,
    /// which has them all; those on this computer for WhatsApp, which has none, for a secret chat, and where the service
    /// cannot be asked now.
    pub async fn find(&self, id: &str, chat: &str, look: Look) -> Result<Found> {
        let service = self.any_service(id)?;
        if service == "whatsapp" || chat.starts_with("secret:") {
            return self.find_kept(id, chat, &look);
        }
        let server = if service == "discord" { self.server_of(id, chat)? } else { None };
        let what = json!({
            "do": "find", "chat": if look.everywhere && server.is_some() { "" } else { chat }, "server": server,
            "kind": look.kind, "q": look.q, "before": look.before, "topic": look.topic,
        });
        let answer = match self.ask(id, what, Duration::from_secs(40)).await {
            Ok(answer) => answer,
            Err(Error::Net(why)) => {
                tracing::info!("a chat is looked through on this computer only: {why}");
                return self.find_kept(id, chat, &look);
            }
            Err(e) => return Err(e),
        };
        let mut lines = Vec::new();
        for mut line in Self::lines_of(&answer) {
            if let (Some(topic), true) = (&look.topic, line.extra.as_ref().is_none_or(|e| e["topic"].is_null())) {
                line.extra.get_or_insert_with(|| json!({}))["topic"] = json!(topic);
            }
            // What it carries opens and is served as that of any other; what is between it and the others is still missing.
            self.keep_alone(id, &line)?;
            lines.push(self.one(id, &line.chat, &line.id).unwrap_or(line));
        }
        lines.retain(|l| !l.deleted);
        Ok(Found { lines, more: answer["more"] == true, total: answer["total"].as_i64(), whole: true })
    }

    fn find_kept(&self, id: &str, chat: &str, look: &Look) -> Result<Found> {
        let of_kind = match look.kind.as_deref().unwrap_or_default() {
            "photos" => "json_extract(media, '$.kind') IN ('image', 'video', 'gif')",
            "files" => "json_extract(media, '$.kind') = 'document'",
            "voice" => "json_extract(media, '$.kind') = 'voice' OR (json_extract(media, '$.kind') = 'video' AND json_extract(media, '$.round') = 1)",
            "music" => "json_extract(media, '$.kind') = 'audio'",
            "links" => "text LIKE '%http://%' OR text LIKE '%https://%' OR json_extract(extra, '$.link.url') IS NOT NULL",
            "named" => "json_extract(extra, '$.for_me') = 1",
            _ => "1",
        };
        let words = crate::sessions::find::fold(look.q.as_deref().unwrap_or_default().trim());
        let lines: Vec<Line> = self.db.with(|c| {
            let before: Option<(i64, i64)> = match &look.before {
                Some(b) => c.query_row("SELECT at, rowid FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, chat, b], |r| Ok((r.get(0)?, r.get(1)?))).optional()?,
                None => None,
            };
            let (at, row) = before.unwrap_or((i64::MAX, i64::MAX));
            let mut read = c.prepare(&format!(
                "SELECT {} FROM linked_messages WHERE account = ?1 AND chat = ?2 AND deleted = 0 AND (at, rowid) < (?3, ?4) AND ({of_kind})
                 AND (?5 IS NULL OR COALESCE(json_extract(extra, '$.topic'), '1') = ?5) ORDER BY at DESC, rowid DESC",
                super::LINE_COLUMNS
            ))?;
            let mut found = Vec::new();
            for line in read.query_map(rusqlite::params![id, chat, at, row, look.topic], super::line_row)? {
                let line = line?;
                let says = || {
                    crate::sessions::find::fold(&line.text).contains(&words) || line.media.as_ref().and_then(|m| m["name"].as_str()).is_some_and(|n| crate::sessions::find::fold(n).contains(&words))
                };
                if words.is_empty() || says() {
                    found.push(line);
                    if found.len() > FOUND {
                        break;
                    }
                }
            }
            Ok(found)
        })?;
        let more = lines.len() > FOUND;
        Ok(Found { lines: lines.into_iter().take(FOUND).collect(), more, total: None, whole: false })
    }

    /* ───────── who read a message, and which stay ───────── */

    /// Who has one of the person's own messages, and who read it: `{ read: [{ id, name, at }], delivered: [...], waiting:
    /// [...] }`, those who are told of by the service. Telegram says who read it, in small groups and for a week; WhatsApp
    /// told Demido as it came, so of a message sent before that, it knows nobody.
    pub async fn read_by(&self, id: &str, chat: &str, msg: &str) -> Result<Value> {
        let service = self.any_service(id)?;
        let line = self.one(id, chat, msg)?;
        if !line.mine {
            return Err(Error::Invalid("Who read a message is told of your own only.".into()));
        }
        match service.as_str() {
            "telegram" if !chat.starts_with("secret:") => {
                let mut answer = self.ask(id, json!({ "do": "read_by", "chat": chat, "id": msg }), Duration::from_secs(30)).await?;
                for who in answer["read"].as_array_mut().into_iter().flatten().filter(|w| w["name"].is_null()) {
                    who["name"] = json!(self.name_of(id, &[who["id"].as_str().unwrap_or_default().to_string()])?);
                }
                Ok(json!({ "read": answer["read"] }))
            }
            "whatsapp" => {
                let told: Vec<(String, String, i64)> = self.db.with(|c| {
                    c.prepare("SELECT who, state, at FROM linked_receipts WHERE account = ?1 AND chat = ?2 AND id = ?3 ORDER BY at")?
                        .query_map([id, chat, msg], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                        .collect()
                })?;
                let (mut read, mut delivered, mut has) = (Vec::new(), Vec::new(), Vec::new());
                for (who, state, at) in told {
                    let one = json!({ "id": who, "name": self.name_of(id, std::slice::from_ref(&who))?, "at": at });
                    has.push(who);
                    if state == "delivered" { &mut delivered } else { &mut read }.push(one);
                }
                // The others of the group, by whichever of their ids they are told of.
                let (_, me) = self.with_me(id)?;
                let mut waiting = Vec::new();
                for m in self.chat_kept(id, chat)?.members.unwrap_or_default().as_array().into_iter().flatten() {
                    let ids: Vec<String> = ["id", "phone", "lid"].iter().filter_map(|k| m[*k].as_str().map(str::to_string)).collect();
                    if !ids.is_empty() && !ids.contains(&me) && !ids.iter().any(|i| has.contains(i)) {
                        waiting.push(json!({ "id": ids[0], "name": self.name_of(id, &ids)? }));
                    }
                }
                Ok(json!({ "read": read, "delivered": delivered, "waiting": waiting }))
            }
            _ => Err(Error::Invalid("Discord does not say who read a message.".into())),
        }
    }

    /// Keeps a message for everyone in a WhatsApp chat whose messages disappear, or lets it go with the others again.
    pub async fn stay(&self, id: &str, chat: &str, msg: &str, stays: bool) -> Result<()> {
        if self.any_service(id)? != "whatsapp" {
            return Err(Error::Invalid("Only WhatsApp keeps single messages where the others disappear.".into()));
        }
        let line = self.one(id, chat, msg)?;
        if line.expires.is_none() && stays {
            return Err(Error::Invalid("This message does not disappear.".into()));
        }
        let then = vec![Heard::Stays { chat: chat.into(), id: msg.into(), stays }];
        self.act(id, json!({ "do": "keep", "chat": chat, "id": msg, "mine": line.mine, "from_id": line.from_id, "stays": stays }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /* ───────── who asks to join a WhatsApp group ───────── */

    fn on_whatsapp(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "whatsapp" => Ok(()),
            _ => Err(Error::Invalid("This is done for WhatsApp's groups only.".into())),
        }
    }

    /// Those who asked to join a group whose admins let people in: `[{ id, name, at }]`.
    pub async fn asked_to_join(&self, id: &str, chat: &str) -> Result<Value> {
        self.on_whatsapp(id)?;
        let mut answer = self.ask(id, json!({ "do": "group_requests", "chat": chat }), Duration::from_secs(30)).await?;
        for who in answer["requests"].as_array_mut().into_iter().flatten() {
            let them = who["id"].as_str().unwrap_or_default().to_string();
            who["name"] = json!(self.name_of(id, std::slice::from_ref(&them))?.or_else(|| them.strip_suffix("@s.whatsapp.net").map(|n| format!("+{n}"))));
        }
        Ok(answer["requests"].clone())
    }

    /// Lets some of them in, or turns them away.
    pub async fn let_in(&self, id: &str, chat: &str, who: &[String], yes: bool) -> Result<()> {
        self.on_whatsapp(id)?;
        if who.is_empty() {
            return Err(Error::Invalid("Say whom.".into()));
        }
        self.act(id, json!({ "do": "group_requests", "chat": chat, "who": who, "let_in": yes }), Duration::from_secs(30), Vec::new()).await?;
        if yes {
            // The members as they are now.
            let _ = self.info(id, chat).await;
        }
        Ok(())
    }

    /// What a group's invite link, or in Telegram the name of an open group or channel, leads to: `{ id, name, about,
    /// members, asks, inside }`. The person is not in it by this, and nobody there is told.
    pub async fn invited(&self, id: &str, link: &str) -> Result<Value> {
        let link = self.invite(id, link)?;
        let answer = self.ask(id, json!({ "do": "group_about", "link": link }), Duration::from_secs(30)).await?;
        let inside = answer["inside"].as_bool().map_or_else(|| self.chats(id).map(|all| all.iter().any(|c| answer["id"] == c.id.as_str() && c.members.is_some())), Ok)?;
        Ok(json!({ "id": answer["id"], "name": answer["name"], "about": answer["about"], "members": answer["members"], "asks": answer["asks"], "inside": inside, "person": answer["person"] }))
    }

    /// Joins the group a link leads to, or asks to: `{ chat, waits }`.
    pub async fn join_group(&self, id: &str, link: &str) -> Result<Value> {
        let link = self.invite(id, link)?;
        let answer = self.act(id, json!({ "do": "group_join", "link": link }), Duration::from_secs(30), Vec::new()).await?;
        let waits = answer["waits"] == true;
        if let Some(chat) = answer["chat"].as_str().filter(|_| !waits) {
            // Telegram says the whole of it; WhatsApp is asked for that right after.
            let new = chat_said(&answer["whole"]).unwrap_or_else(|| NewChat { id: chat.into(), kind: "group".into(), ..NewChat::default() });
            self.heard(id, Heard::Chats(vec![NewChat { archived: Some(false), ..new }]))?;
            let _ = self.info(id, chat).await;
        }
        Ok(json!({ "chat": answer["chat"], "waits": waits }))
    }

    /// The part of an invite link that its service knows it by.
    fn invite(&self, id: &str, link: &str) -> Result<String> {
        match self.get(id)?.service.as_str() {
            "whatsapp" => invite_code(link),
            "telegram" => telegram_invite(link),
            _ => Err(Error::Invalid("Discord lets nobody join a server from another program. Open the invite in Discord.".into())),
        }
    }

    /// Who, of a group, has a message: a receipt of each of them, and how far the message is for all. In a chat with one
    /// person the receipt says it by itself; a group's message is delivered, or read, when it is so for everyone in it, as
    /// WhatsApp's own ticks say.
    pub(super) fn receipts_of(&self, id: &str, chat: &str, msgs: &[String], state: &str, who: &str, at: i64) -> Result<HashMap<String, Option<String>>> {
        let others = self.db.with(|c| {
            c.query_row("SELECT COALESCE(json_array_length(members), 0) FROM linked_chats WHERE account = ?1 AND id = ?2 AND kind = 'group'", [id, chat], |r| r.get::<_, i64>(0)).optional()
        })?;
        self.db.with(|c| {
            let mut out = HashMap::new();
            for msg in msgs {
                let kept = c.query_row("SELECT COUNT(*) FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3 AND mine = 1", [id, chat, msg], |r| r.get::<_, i64>(0))? > 0;
                if kept {
                    c.execute(
                        &format!(
                            "INSERT INTO linked_receipts (account, chat, id, who, state, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                             ON CONFLICT (account, chat, id, who) DO UPDATE SET state = ?5, at = ?6 WHERE {} > {}",
                            super::rank_sql("?5"),
                            super::rank_sql("linked_receipts.state")
                        ),
                        rusqlite::params![id, chat, msg, who, state, at],
                    )?;
                }
                // A group whose members are not known: one receipt says what there is to say.
                let all = match others {
                    Some(n) if n > 1 && kept => {
                        let count = |from: &str| {
                            c.query_row(
                                &format!("SELECT COUNT(*) FROM linked_receipts WHERE account = ?1 AND chat = ?2 AND id = ?3 AND {} >= {}", super::rank_sql("state"), super::rank_sql("?4")),
                                [id, chat, msg, from],
                                |r| r.get::<_, i64>(0),
                            )
                        };
                        let mut far = None;
                        for step in ["played", "read", "delivered"] {
                            if count(step)? >= n - 1 {
                                far = Some(step.to_string());
                                break;
                            }
                        }
                        far
                    }
                    _ => Some(state.to_string()),
                };
                out.insert(msg.clone(), all);
            }
            Ok(out)
        })
    }
}

/// The code of a WhatsApp group's invite link, whatever of the link was given.
fn invite_code(link: &str) -> Result<String> {
    let code = link.trim().trim_end_matches('/').rsplit('/').next().unwrap_or_default().split(['?', '#']).next().unwrap_or_default();
    if code.len() < 8 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::Invalid("This is not an invite link of a WhatsApp group.".into()));
    }
    Ok(code.into())
}

/// What a Telegram link to a group or channel names: the code of a private one's invite, or "@" and the name of an open one.
fn telegram_invite(link: &str) -> Result<String> {
    let link = link.trim();
    let of = |s: &str| s.split(['?', '#', '/', '&']).next().unwrap_or_default().to_string();
    let bare = link.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    let site = ["t.me/", "telegram.me/", "telegram.dog/"].iter().find_map(|s| bare.strip_prefix(s));
    let code = site.and_then(|s| s.strip_prefix('+').or_else(|| s.strip_prefix("joinchat/"))).or_else(|| link.strip_prefix("tg://join?invite=")).or_else(|| link.strip_prefix('+')).map(of);
    let name = site.or_else(|| link.strip_prefix("tg://resolve?domain=")).or_else(|| link.strip_prefix('@')).map(of);
    let made_of = |s: &str, more: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || more.as_bytes().contains(&b));
    match (code, name) {
        (Some(code), _) if code.len() >= 8 && made_of(&code, "-_") => Ok(code),
        (None, Some(name)) if name.len() >= 4 && made_of(&name, "_") && name != "joinchat" => Ok(format!("@{name}")),
        _ => Err(Error::Invalid("This is no link to a Telegram group or channel.".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_telegram_link_is_known_by_its_code_or_its_name() {
        for link in ["https://t.me/+AbCdEf_12-3x", "t.me/joinchat/AbCdEf_12-3x", "tg://join?invite=AbCdEf_12-3x", "+AbCdEf_12-3x", "https://telegram.me/joinchat/AbCdEf_12-3x?x=1"] {
            assert_eq!(telegram_invite(link).unwrap(), "AbCdEf_12-3x", "{link}");
        }
        for link in ["https://t.me/heron_watch", "t.me/heron_watch/12", "@heron_watch", "tg://resolve?domain=heron_watch&post=3"] {
            assert_eq!(telegram_invite(link).unwrap(), "@heron_watch", "{link}");
        }
        for link in ["", "https://example.org/heron_watch", "https://not.me/heron_watch", "t.me/+short", "t.me/a b", "@ab", "heron_watch"] {
            assert!(telegram_invite(link).is_err(), "{link}");
        }
    }

    #[test]
    fn an_invite_link_is_known_by_its_code() {
        for link in ["https://chat.whatsapp.com/HERONWATCH", "chat.whatsapp.com/HERONWATCH/", " HERONWATCH ", "https://chat.whatsapp.com/HERONWATCH?mode=ac_t"] {
            assert_eq!(invite_code(link).unwrap(), "HERONWATCH", "{link}");
        }
        assert!(invite_code("https://example.org/").is_err());
        assert!(invite_code("").is_err());
    }
}
