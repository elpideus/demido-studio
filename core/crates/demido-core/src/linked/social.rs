//! The rest of what WhatsApp's and Telegram's own apps do (DECISIONS G31): stories and statuses (seen, answered,
//! the person's own posted and taken away), groups (made, renamed, described, members added, removed, made admins,
//! an invite link, left), the person's profile (name, about, picture) and their privacy, and scheduled messages:
//! Telegram schedules its own; WhatsApp has none, so Demido keeps them and sends each at its time, while it runs.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::OptionalExtension as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;
use utoipa::ToSchema;

use super::more::Outgoing;
use super::sends::Sending;
use super::{Chat, Heard, Line, Linked, NewChat, Story};
use crate::{Error, Result, now_ms};

/// A scheduled message this much later than its time is not sent any more: the person is asked.
const LATE: i64 = 60 * 60 * 1000;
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
    /// The window's own id for this story, the same when it is posted again after it was not known whether it was: it is
    /// then posted once.
    #[serde(default)]
    pub key: Option<String>,
}

/// A group to make: its name and its first members.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = NewLinkedGroup)]
pub struct NewGroup {
    pub name: String,
    pub members: Vec<String>,
}

/// What changes in a group: its name, its description, members added, removed, made admins or no longer; or the
/// person leaves it.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = LinkedGroupChange)]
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
    /// What its admins decide (WhatsApp): only they write in it; only they change its name, picture and description; anyone
    /// in it adds people; those who come by its link are let in one by one.
    #[serde(default)]
    pub only_admins_write: Option<bool>,
    #[serde(default)]
    pub only_admins_edit: Option<bool>,
    #[serde(default)]
    pub everyone_adds: Option<bool>,
    #[serde(default)]
    pub asks_to_join: Option<bool>,
    /// A picture uploaded first (`POST …/uploads`); an empty one takes the picture away.
    #[serde(default)]
    pub picture: Option<String>,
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
    /// `waiting`, `sending`, `sent`, `failed` (it did not go: `problem` says why), `late` (its time went by while Demido
    /// could not send it: the person says what becomes of it) or `unknown` (nobody knows whether it arrived). Demido's
    /// own, for WhatsApp; Telegram's are all waiting.
    pub state: String,
    pub problem: Option<String>,
}

/// A second try that is not the first one's message.
const SCHEDULED_ALREADY: &str =
    "This message was scheduled already, for another time or with other words. Look at this chat's scheduled messages: delete that one first, or schedule this one as a new message.";

/// A scheduled message of an account, as `scheduled_row` reads it.
const SCHEDULED: &str = "SELECT chat, id, at, body, state, problem FROM linked_scheduled WHERE account = ?1";

/// With all of it as it was given.
fn scheduled_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Scheduled, Value)> {
    let body: Value = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
    let one = Scheduled {
        chat: r.get(0)?,
        id: r.get(1)?,
        at: r.get(2)?,
        text: body["text"].as_str().unwrap_or_default().into(),
        carries: body["file"]["kind"].as_str().map(str::to_string),
        state: r.get(4)?,
        problem: r.get(5)?,
    };
    Ok((one, body))
}

/// One Telegram keeps, and sends at its time.
fn scheduled_at(chat: &str, id: String, at: i64, out: &Outgoing) -> Scheduled {
    let state = if at > now_ms() { "waiting" } else { "sent" };
    Scheduled { chat: chat.into(), id, at, text: out.text.trim().into(), carries: out.file.as_ref().map(|f| f.kind.clone()), state: state.into(), problem: None }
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
        self.story_file_came(id, who, story, &file)?;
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
    pub async fn reply_story(&self, id: &str, who: &str, story: &str, text: &str, key: Option<String>) -> Result<()> {
        let service = self.both(id)?;
        let (_, me) = self.with_me(id)?;
        let s = self.one_story(id, who, story)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        let what = if service == "telegram" {
            json!({ "do": "story_reply", "who": who, "id": story, "text": text })
        } else {
            json!({ "do": "send", "chat": who, "text": text, "quote": { "id": story, "from_id": who, "mine": false, "raw": s.raw, "status": true } })
        };
        let draft = Line { chat: who.into(), from_id: me, mine: true, text: text.into(), at: now_ms(), state: Some("sent".into()), ..Line::default() };
        let (account, to, story) = (id.to_string(), who.to_string(), story.to_string());
        let sending = Sending::new(who, key, Duration::from_secs(60), what, move |me, _, answer| {
            // Telegram tells the message by itself, as it does one sent from the phone.
            if !answer["line"].is_object() {
                return Ok((to, story));
            }
            let line = super::whatsapp::line_from(&answer["line"]);
            me.keep_line(&account, &line)?;
            me.touch(&account, &to, &line, false)?;
            Ok((to, line.id))
        })
        .draft(draft);
        self.send_once(id, sending).await?;
        self.events.append("linked.story_answered", Some(id), json!({}))?;
        Ok(())
    }

    /// The people a WhatsApp status goes to: those in the person's address book they have a chat with, but whom they blocked.
    /// Never a stranger who wrote, whatever name they gave themselves.
    fn status_recipients(&self, id: &str) -> Result<Vec<String>> {
        let sees = |c: &super::Chat| c.extra.as_ref().is_some_and(|e| e["contact"] == true && e["blocked"] != true);
        Ok(self.chats(id)?.into_iter().filter(|c| c.kind == "direct" && c.id.ends_with("@s.whatsapp.net") && sees(c)).map(|c| c.id).collect())
    }

    /// Posts a story or a status as the person, for a day.
    pub async fn post_story(&self, id: &str, post: StoryPost) -> Result<Story> {
        let (account, me) = self.with_me(id)?;
        self.both(id)?;
        let mut known_by = None;
        let file = match &post.file {
            Some(f) => {
                let path = self.folder(id).join("outbox").join(super::more::safe(&f.upload));
                if !path.is_file() {
                    // Posted after all, though nobody knew it then.
                    if let Some(key) = post.key.as_deref().map(str::trim)
                        && let Some((who, story)) = self.sent_already(id, key)?
                    {
                        return self.one_story(id, &who, &story);
                    }
                    return Err(Error::Invalid("The file is not here any more: add it again.".into()));
                }
                super::photo::ready(&path, &f.kind).await?;
                known_by = Some(super::files::digest(&path).await?);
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
        let what = if account.service == "telegram" {
            json!({ "do": "story_post", "file": file, "text": post.text, "audience": audience, "people": post.people })
        } else {
            if to.is_empty() {
                return Err(Error::Invalid("A status goes to your contacts, and Demido knows none of them yet.".into()));
            }
            json!({ "do": "status_post", "text": post.text, "background": post.background, "font": post.font, "file": file, "to": to, "audience": audience })
        };
        let (account, whatsapp, kind) = (id.to_string(), account.service == "whatsapp", post.file.as_ref().map(|f| f.kind.clone()));
        // What it is known by, when it comes with no key: not whom it goes to, which changes with the contacts.
        let body = json!([post.text, post.background, post.font, kind, known_by, audience, post.people]).to_string();
        let mut sending = Sending::new("status", post.key.clone(), Duration::from_secs(300), what, move |this, _, answer| {
            let mut story: Story = serde_json::from_value(answer["story"].clone()).map_err(|e| {
                tracing::warn!("a story that was posted came back unread: {e}");
                Error::Unsure("The story was posted, but Demido could not read it back. Do not post it again.".into())
            })?;
            story.who = me;
            story.mine = true;
            story.seen = true;
            if whatsapp {
                // Whom it went to, to take it back from the same people.
                story.raw = Some(json!({ "raw": answer["story"]["raw"], "to": to }).to_string());
            }
            // Who it is for, to say it beside it.
            story.extra.get_or_insert_with(|| json!({}))["audience"] = json!({ "kind": audience, "people": post.people.len() });
            this.keep_story(&account, &story)?;
            // The service has the file now; it is fetched back when the story is looked at.
            if let Some(f) = &post.file {
                this.added_gone(&account, &f.upload);
            }
            this.events.append("linked.story_posted", Some(&account), json!({ "file": kind }))?;
            Ok((story.who, story.id))
        });
        sending.body = body;
        let (who, story) = self.send_once(id, sending).await?;
        self.one_story(id, &who, &story)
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
        // Made twice, it would be two groups with the same people in them.
        let answer = self.act(id, json!({ "do": "group_new", "name": name, "members": group.members }), Duration::from_secs(60), Vec::new()).await?;
        let chat = answer["chat"].as_str().ok_or_else(|| Error::Unsure("The group was made, but its id did not come back. It appears in the list when someone writes in it.".into()))?.to_string();
        self.heard(id, Heard::Chats(vec![NewChat { id: chat.clone(), name: name.into(), kind: "group".into(), ..NewChat::default() }]))?;
        self.events.append("linked.group_made", Some(id), json!({ "members": group.members.len() }))?;
        self.chats(id)?.into_iter().find(|c| c.id == chat).ok_or_else(|| Error::NotFound("The group was not kept.".into()))
    }

    /// Changes a group: what the person may change there (an admin's, mostly). What went wrong for members who
    /// could not be added comes back.
    pub async fn change_group(&self, id: &str, chat: &str, change: GroupChange) -> Result<Value> {
        let service = self.both(id)?;
        let rules = [change.only_admins_write, change.only_admins_edit, change.everyone_adds, change.asks_to_join];
        if service != "whatsapp" && rules.iter().any(Option::is_some) {
            return Err(Error::Invalid("What a group's members may do is changed here for WhatsApp only.".into()));
        }
        let picture = self.picture_given(id, change.picture.as_deref()).await?;
        let answer = self
            .act(
                id,
                json!({
                    "do": "group_set", "chat": chat, "name": change.name, "about": change.about, "add": change.add, "remove": change.remove, "promote": change.promote, "demote": change.demote,
                    "leave": change.leave, "picture": picture, "only_admins_write": change.only_admins_write, "only_admins_edit": change.only_admins_edit, "everyone_adds": change.everyone_adds,
                    "asks_to_join": change.asks_to_join,
                }),
                Duration::from_secs(60),
                Vec::new(),
            )
            .await?;
        if change.leave && chat.ends_with("@newsletter") {
            // A channel unfollowed is gone from the person's list, as in WhatsApp (G38).
            self.heard(id, Heard::Cleared { chat: chat.into(), delete: true, upto: None, keep_starred: false })?;
            return Ok(json!({ "problems": [] }));
        } else if change.leave {
            self.heard(id, Heard::Chats(vec![NewChat { id: chat.into(), archived: Some(true), ..NewChat::default() }]))?;
        } else if change.name.is_some() || change.about.is_some() {
            self.heard(id, Heard::Chats(vec![NewChat { id: chat.into(), name: change.name.clone().unwrap_or_default(), about: change.about.clone(), ..NewChat::default() }]))?;
        }
        if picture.is_some() {
            if let Some(upload) = change.picture.as_deref().filter(|p| !p.is_empty()) {
                self.added_gone(id, upload);
            }
            self.heard(id, Heard::Picture { id: chat.into() })?;
        }
        // The members as they are now.
        if !change.leave {
            let _ = self.info(id, chat).await;
        }
        Ok(json!({ "problems": answer["problems"] }))
    }

    /// Where a picture that was uploaded to be someone's is; empty: the picture there is goes.
    async fn picture_given(&self, id: &str, upload: Option<&str>) -> Result<Option<Value>> {
        match upload {
            Some("") => Ok(Some(json!(""))),
            Some(upload) => {
                let path = self.folder(id).join("outbox").join(super::more::safe(upload));
                if !path.is_file() {
                    return Err(Error::Invalid("The picture is not here any more: add it again.".into()));
                }
                super::photo::ready(&path, "image").await?;
                Ok(Some(json!(path)))
            }
            None => Ok(None),
        }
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
        let picture = self.picture_given(id, change.picture.as_deref()).await?;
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
    /// while Demido runs. Asked for twice with one `key`, it is scheduled once, as a message is sent once: the answer is
    /// the one that is there, however it stands by then.
    pub async fn schedule(&self, id: &str, chat: &str, at: i64, out: Outgoing) -> Result<Scheduled> {
        let service = self.both(id)?;
        if out.sticker.is_some() || out.emoji.is_some() || out.again.is_some() || out.poll.is_some() || out.contact.is_some() || out.gif.is_some() {
            return Err(Error::Invalid("Only words and a file can be sent later.".into()));
        }
        if !out.more.is_empty() {
            return Err(Error::Invalid("One file at a time can be sent later.".into()));
        }
        if out.text.trim().is_empty() && out.file.is_none() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        // Said now, and not at its time.
        if out.text.trim().chars().count() > super::longest(&service) {
            return Err(Error::Invalid(format!("A message there is {} characters at most.", super::longest(&service))));
        }
        let key = out.key.as_deref().map(str::trim).filter(|k| !k.is_empty());
        if key.is_some_and(|k| k.len() > 200) {
            return Err(Error::Invalid("A message's key is 200 characters at most.".into()));
        }
        // WhatsApp's: the id is made of the key, so that one key has one, whoever asks at once. Telegram's: by its send.
        let sid = match key {
            Some(key) => sha2::Sha256::digest(key.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect(),
            None => uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
        };
        let there = match key {
            Some(_) if service == "whatsapp" => self.db.with(|c| c.query_row(&format!("{SCHEDULED} AND id = ?2"), [id, &sid], scheduled_row).optional())?,
            Some(key) => self.sent_already(id, key)?.filter(|(to, _)| to == chat).map(|(_, there)| (scheduled_at(chat, there, at, &out), Value::Null)),
            None => None,
        };
        // Its time may have come since it was first asked for.
        if there.is_none() && at <= now_ms() + 30_000 {
            if let Some(key) = key
                && self.still_unknown(id, key)?
            {
                return Err(super::sends::not_found_again("Telegram"));
            }
            return Err(Error::Invalid("Pick a time later than now.".into()));
        }
        // The file by what it is: asked for again, it may have been given again, under another name.
        let known_by = match &out.file {
            Some(f) => {
                let path = self.folder(id).join("outbox").join(super::more::safe(&f.upload));
                if path.is_file() {
                    Some(json!([f.kind, f.name, super::files::digest(&path).await?]))
                } else if let Some((there, _)) = there.filter(|(there, _)| there.chat == chat) {
                    // Telegram has the file, and says itself when it sends it.
                    let there = if service == "telegram" && there.state == "waiting" { self.scheduled(id, chat).await?.into_iter().find(|s| s.id == there.id) } else { Some(there) };
                    return there.filter(|s| s.at / 1000 == at / 1000).ok_or_else(|| Error::Invalid(SCHEDULED_ALREADY.into()));
                } else {
                    return Err(Error::Invalid("The file is not here any more: add it again.".into()));
                }
            }
            None => None,
        };
        if service == "telegram" {
            let file = out.file.as_ref().map(|f| json!({ "path": self.folder(id).join("outbox").join(super::more::safe(&f.upload)), "kind": f.kind, "name": f.name, "mime": f.mime, "seconds": f.seconds, "width": f.width, "height": f.height }));
            let quote = out.quote.as_ref().map(|q| json!({ "id": q }));
            let what = json!({ "do": "send", "chat": chat, "text": out.text, "entities": super::more::marks_of(&out.text, &out.entities), "quote": quote, "topic": out.topic, "file": file, "schedule": at / 1000, "silent": out.silent });
            let to = chat.to_string();
            let mut sending = Sending::new(chat, out.key.clone(), Duration::from_secs(300), what, move |_, _, answer| Ok((to, super::whatsapp::line_from(&answer["line"]).id)));
            sending.body = json!(["schedule", at / 1000, out.text.trim(), out.quote, known_by, out.topic, out.silent]).to_string();
            let (_, scheduled) = self.send_once(id, sending).await?;
            // Telegram has the file now.
            if let Some(f) = &out.file {
                self.added_gone(id, &f.upload);
            }
            return Ok(scheduled_at(chat, scheduled, at, &out));
        }
        let body = json!({ "text": out.text, "mentions": out.mentions, "quote": out.quote, "known_by": known_by, "file": out.file.as_ref().map(|f| json!({ "upload": f.upload, "kind": f.kind, "name": f.name, "mime": f.mime, "seconds": f.seconds, "width": f.width, "height": f.height, "thumb": f.thumb, "waveform": f.waveform })) });
        // Looked for and kept in one go: asked for twice at once, one of the two keeps it.
        let (new, (there, was)) = self.db.with(|c| {
            let new = c.execute(
                "INSERT INTO linked_scheduled (account, chat, id, at, body, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT (account, id) DO NOTHING",
                rusqlite::params![id, chat, sid, at, body.to_string(), now_ms()],
            )?;
            Ok((new == 1, c.query_row(&format!("{SCHEDULED} AND id = ?2"), [id, &sid], scheduled_row)?))
        })?;
        if new {
            self.events.append("linked.scheduled", Some(id), json!({ "chat": chat, "id": sid, "in_minutes": (at - now_ms()) / 60_000 }))?;
            return Ok(there);
        }
        if there.chat != chat {
            return Err(Error::Invalid("This message's key was used for another chat already.".into()));
        }
        // The very file given first may have been changed since, to be sent (a voice message, put in Ogg).
        let same_file = was["known_by"] == body["known_by"] || was["file"]["upload"].is_string() && was["file"]["upload"] == body["file"]["upload"];
        if there.at != at || was["text"] != body["text"] || was["quote"] != body["quote"] || !same_file {
            return Err(Error::Invalid(SCHEDULED_ALREADY.into()));
        }
        // The file given again is not needed: the first one is kept.
        if let Some(f) = &out.file
            && was["file"]["upload"] != f.upload.as_str()
        {
            self.added_gone(id, &f.upload);
        }
        Ok(there)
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
        self.kept_schedules(id, Some(chat))
    }

    /// An account's scheduled messages, in every chat, the soonest first. Only where Demido keeps them itself: Telegram
    /// tells those of one chat at a time, and a list with some of them would pass for all.
    pub fn all_scheduled(&self, id: &str) -> Result<Vec<Scheduled>> {
        if self.both(id)? == "telegram" {
            return Err(Error::Invalid("Telegram keeps its scheduled messages itself, and shows those of one chat at a time. Open a chat to see its own.".into()));
        }
        self.kept_schedules(id, None)
    }

    fn kept_schedules(&self, id: &str, chat: Option<&str>) -> Result<Vec<Scheduled>> {
        self.db.with(|c| {
            c.prepare(&format!("{SCHEDULED} AND (?2 IS NULL OR chat = ?2) AND (state != 'sent' OR at > ?3) ORDER BY at, id"))?
                .query_map(rusqlite::params![id, chat, now_ms() - DAY], |r| Ok(scheduled_row(r)?.0))?
                .collect()
        })
    }

    /// Takes a scheduled message back, or (`now`) sends it at once.
    pub async fn unschedule(&self, id: &str, chat: &str, sid: &str, now: bool) -> Result<()> {
        if self.both(id)? == "telegram" {
            // Telegram sends it, or lets it go, once: what is no longer scheduled cannot be sent again.
            self.act(id, json!({ "do": if now { "scheduled_send" } else { "scheduled_delete" }, "chat": chat, "id": sid }), Duration::from_secs(30), Vec::new()).await?;
            return Ok(());
        }
        if now {
            return self.send_scheduled(id, sid, true).await;
        }
        let gone: Option<String> =
            self.db.with(|c| c.query_row("DELETE FROM linked_scheduled WHERE account = ?1 AND id = ?2 AND state NOT IN ('sending', 'sent') RETURNING body", [id, sid], |r| r.get(0)).optional())?;
        let Some(body) = gone else {
            return Err(match self.scheduled_state(id, sid)?.as_deref() {
                Some("sending") => Error::Busy("This message is being sent now.".into()),
                Some(_) => Error::Invalid("This message was sent already.".into()),
                None => Error::NotFound("This message is not scheduled any more.".into()),
            });
        };
        if let Some(upload) = serde_json::from_str::<Value>(&body).unwrap_or_default()["file"]["upload"].as_str() {
            self.added_gone(id, upload);
        }
        self.events.tell("linked.scheduled", Some(id), json!({ "chat": chat, "id": sid, "state": "gone" }));
        Ok(())
    }

    fn scheduled_state(&self, id: &str, sid: &str) -> Result<Option<String>> {
        self.db.with(|c| {
            c.query_row("SELECT state FROM linked_scheduled WHERE account = ?1 AND id = ?2", [id, sid], |r| r.get(0))
                .map(Some)
                .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })
    }

    /// How a scheduled message stands now, for the window.
    fn scheduled_is(&self, id: &str, sid: &str, state: &str, problem: Option<&str>) -> Result<()> {
        let chat: String = self.db.with(|c| {
            c.execute("UPDATE linked_scheduled SET state = ?3, problem = ?4 WHERE account = ?1 AND id = ?2", rusqlite::params![id, sid, state, problem])?;
            c.query_row("SELECT chat FROM linked_scheduled WHERE account = ?1 AND id = ?2", [id, sid], |r| r.get(0))
        })?;
        self.events.tell("linked.scheduled", Some(id), json!({ "chat": chat, "id": sid, "state": state }));
        Ok(())
    }

    /// Sends a scheduled message: taken first, so that its time and the person's "Send now" never both send it. By its
    /// time (`now` false) only one that still waits is; the person may also send one that is late, failed, or whose fate
    /// is not known (it has one id at WhatsApp, and arrives once).
    async fn send_scheduled(&self, id: &str, sid: &str, now: bool) -> Result<()> {
        let from = if now { "('waiting', 'late', 'failed', 'unknown')" } else { "('waiting')" };
        let taken = self.db.with(|c| c.execute(&format!("UPDATE linked_scheduled SET state = 'sending', problem = NULL WHERE account = ?1 AND id = ?2 AND state IN {from}"), [id, sid]))?;
        if taken == 0 {
            return Err(match self.scheduled_state(id, sid)?.as_deref() {
                Some("sending") => Error::Busy("This message is being sent now.".into()),
                Some(_) => Error::Invalid("This message was sent already.".into()),
                None => Error::NotFound("This message is not scheduled any more.".into()),
            });
        }
        let (chat, body): (String, String) = self.db.with(|c| c.query_row("SELECT chat, body FROM linked_scheduled WHERE account = ?1 AND id = ?2", [id, sid], |r| Ok((r.get(0)?, r.get(1)?))))?;
        self.events.tell("linked.scheduled", Some(id), json!({ "chat": chat, "id": sid, "state": "sending" }));
        let went = match serde_json::from_str::<Outgoing>(&body) {
            Ok(out) => self.send_full(id, &chat, Outgoing { key: Some(format!("scheduled:{sid}")), ..out }).await.map(|_| ()),
            Err(e) => {
                tracing::warn!("a scheduled message could not be read: {e}");
                Err(Error::Other("This scheduled message is damaged. Write it again.".into()))
            }
        };
        match &went {
            Ok(()) => self.scheduled_is(id, sid, "sent", None)?,
            Err(e @ Error::Unsure(_)) => self.scheduled_is(id, sid, "unknown", Some(&e.to_string()))?,
            // Not connected at its time: it waits for the connection, for as long as it is not late. One WhatsApp said no
            // to is not tried again and again.
            Err(Error::Net(_) | Error::Locked(_) | Error::Keyring(_)) if !now && !self.connected(id) => self.scheduled_is(id, sid, "waiting", None)?,
            Err(e) => self.scheduled_is(id, sid, "failed", Some(&e.to_string()))?,
        }
        went
    }

    /// When Demido starts: what was being sent when it stopped may have arrived.
    pub(super) fn schedules_left_halfway(&self) {
        let said = "Demido stopped while it was being sent, so it is not known whether it arrived. Look in the chat.";
        if let Err(e) = self.db.with(|c| c.execute("UPDATE linked_scheduled SET state = 'unknown', problem = ?1 WHERE state = 'sending'", [said])) {
            tracing::warn!("the scheduled messages that were being sent when Demido stopped could not be looked at: {e}");
        }
    }

    /// What is due: sent, where its account is connected; asked about, where its time went by more than an hour ago (the
    /// computer was off, or the account not connected): what was meant for then may not be meant for now.
    /// Answers what is being sent, each account's on a task of its own.
    fn send_due(self: &Arc<Self>) -> Result<Vec<tokio::task::JoinHandle<()>>> {
        self.sent_schedules_gone()?;
        let due: Vec<(String, String, String, i64)> = self.db.with(|c| {
            c.prepare("SELECT account, chat, id, at FROM linked_scheduled WHERE state = 'waiting' AND at <= ?1 ORDER BY at")?
                .query_map([now_ms()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect()
        })?;
        // One account's go one after another, in their order; one account's wait keeps no other's, now or at the next look.
        let mut going: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (account, chat, sid, at) in due {
            if now_ms() - at > LATE {
                self.scheduled_is(&account, &sid, "late", Some("Its time went by while Demido could not send it. Send it now, or delete it."))?;
                self.events.append("linked.schedule_late", Some(&account), json!({ "chat": chat, "id": sid }))?;
            } else if self.connected(&account) {
                going.entry(account).or_default().push(sid);
            }
        }
        let mut tasks = Vec::new();
        for (account, all) in going {
            if !self.scheduling.lock().unwrap_or_else(|e| e.into_inner()).insert(account.clone()) {
                continue;
            }
            let going = Scheduling { linked: self.clone(), account };
            tasks.push(tokio::spawn(async move {
                for sid in all {
                    if let Err(e) = going.linked.send_scheduled(&going.account, &sid, false).await {
                        tracing::warn!("a scheduled message did not go: {e}");
                    }
                }
            }));
        }
        Ok(tasks)
    }

    /// One look, and what it sent, to its end.
    #[cfg(test)]
    pub(super) async fn look_at_schedules(self: &Arc<Self>) -> Result<()> {
        for sent in self.send_due()? {
            sent.await.map_err(|e| Error::Other(e.to_string()))?;
        }
        Ok(())
    }

    /// Sends WhatsApp's scheduled messages at their time, as long as Demido runs: looked at every 20 seconds.
    pub fn run_schedules(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(20));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                if let Err(e) = me.send_due() {
                    tracing::warn!("the scheduled messages could not be looked at: {e}");
                }
            }
        });
    }
}

/// An account's scheduled messages being sent: let go of when they are, however that ends.
struct Scheduling {
    linked: Arc<Linked>,
    account: String,
}

impl Drop for Scheduling {
    fn drop(&mut self) {
        self.linked.scheduling.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.account);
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
