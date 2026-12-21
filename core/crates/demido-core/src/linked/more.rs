//! A chat app's messages in full (DECISIONS G24): files sent and fetched, profile pictures, replies, reactions,
//! edits and deletions, read receipts, typing, older messages, pinning, archiving and muting, a group's members,
//! and a search of everything kept. Done for WhatsApp, through its helper; Telegram and Discord say so where
//! they do not have it yet.

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{Account, Heard, Line, Linked, NewChat, Order};
use crate::{Error, Result, now_ms};

/// The most a file sent may be: what WhatsApp takes for a document is more, but a window's upload this big is
/// already slow; said when it is more.
pub const MOST_SENT: usize = 100 * 1024 * 1024;
/// A picture is asked for again after a day.
const PICTURE_KEPT: i64 = 24 * 60 * 60 * 1000;
/// At most a few pictures are asked for at once: a list of chats asks for many.
static PICTURES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

/// A message to send, as the person wrote it: words, perhaps in answer to another, perhaps with a file.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct Outgoing {
    #[serde(default)]
    pub text: String,
    /// The message it answers, by its id.
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub file: Option<OutFile>,
    /// A sticker of the person's Telegram sets, by its id (`stickers`).
    #[serde(default)]
    pub sticker: Option<String>,
    /// One of Telegram's custom emoji, by its document (an emoji pack's), sent on its own (DECISIONS G51).
    #[serde(default)]
    pub emoji: Option<String>,
    /// What another message carries (a sticker or a GIF seen in a chat), sent again: `{ chat, id }`.
    #[serde(default)]
    pub again: Option<Again>,
    /// A poll to send.
    #[serde(default)]
    pub poll: Option<NewPoll>,
    /// Sent without a sound (Telegram).
    #[serde(default)]
    pub silent: bool,
    /// Into a Telegram forum's topic, by its id (DECISIONS G39); none is the General topic.
    #[serde(default)]
    pub topic: Option<String>,
    /// A GIF a search found (DECISIONS G40).
    #[serde(default)]
    pub gif: Option<super::gifs::GifPick>,
}

/// A message whose sticker or GIF is sent again.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct Again {
    pub chat: String,
    pub id: String,
}

/// A poll: a question, two answers or more, and whether several may be picked.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewPoll {
    pub question: String,
    pub options: Vec<String>,
    #[serde(default)]
    pub multiple: bool,
}

/// A file to send, uploaded first (`POST …/uploads`).
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct OutFile {
    /// What the upload answered.
    pub upload: String,
    /// `image`, `video`, `gif`, `voice` (a voice message), `audio`, `sticker` (a WebP of 512 by 512) or `document`.
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub seconds: Option<u32>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// A small JPEG of it, in base64, made by the window.
    #[serde(default)]
    pub thumb: Option<String>,
    /// A voice message's waveform: 64 values from 0 to 100, in base64.
    #[serde(default)]
    pub waveform: Option<String>,
}

/// A name for a file on disk, made of what is safe in one.
pub(super) fn safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).take(120).collect();
    if s.is_empty() || s.starts_with('.') { format!("f{s}") } else { s }
}

/// The ending a file of a type has.
pub fn ext_of(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or("").trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "application/x-tgsticker" => "tgs",
        "video/3gpp" => "3gp",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/aac" => "m4a",
        "audio/wav" | "audio/x-wav" => "wav",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "application/zip" => "zip",
        _ => "bin",
    }
}

/// What a message's file is, when its message says no type.
pub(super) fn mime_of(media: &Value) -> String {
    if let Some(m) = media["mime"].as_str().filter(|m| !m.is_empty()) {
        return m.to_string();
    }
    match media["kind"].as_str().unwrap_or_default() {
        "image" => "image/jpeg",
        "video" | "gif" => "video/mp4",
        "voice" => "audio/ogg; codecs=opus",
        "audio" => "audio/mpeg",
        "sticker" => match media["format"].as_str() {
            Some("tgs") => "application/x-tgsticker",
            Some("webm") => "video/webm",
            _ => "image/webp",
        },
        _ => "application/octet-stream",
    }
    .into()
}

/// A channel post's reaction counts after the person's own reaction moved from `before` (if any) to `now` (none
/// when empty): one fewer of the old, one more of the new, and an emoji no one is left on gone.
pub(super) fn recount(counts: &[Value], before: Option<&str>, now: &str) -> Vec<Value> {
    let mut all: Vec<(String, i64)> = counts.iter().filter_map(|c| Some((c["emoji"].as_str()?.to_string(), c["count"].as_i64().unwrap_or(0)))).collect();
    if let Some(b) = before.filter(|b| !b.is_empty())
        && let Some(c) = all.iter_mut().find(|(e, _)| e == b)
    {
        c.1 -= 1;
    }
    if !now.is_empty() {
        match all.iter_mut().find(|(e, _)| e == now) {
            Some(c) => c.1 += 1,
            None => all.push((now.to_string(), 1)),
        }
    }
    all.into_iter().filter(|(_, n)| *n > 0).map(|(emoji, count)| json!({ "emoji": emoji, "count": count })).collect()
}

/// A message as the window and the helpers say one, in JSON.
pub fn line_json(line: &Line) -> Value {
    serde_json::to_value(line).unwrap_or(Value::Null)
}

impl Linked {
    fn service_of(&self, id: &str) -> Result<String> {
        Ok(self.get(id)?.service)
    }

    /// Anything the helper does, said in JSON, answered in JSON.
    pub(super) async fn ask(&self, id: &str, what: Value, within: Duration) -> Result<Value> {
        self.order_within(id, within, |done| Order::Ask { what, done }).await
    }

    /// What all three services do (Discord since G36): files, replies, reactions, changing and deleting one's own,
    /// typing, pictures, a person's profile, pins.
    pub(super) fn any_service(&self, id: &str) -> Result<String> {
        self.service_of(id)
    }

    /// WhatsApp and Telegram do all of it; Discord much of it (`any_service`).
    fn whatsapp_only(&self, id: &str) -> Result<()> {
        match self.service_of(id)?.as_str() {
            "whatsapp" | "telegram" => Ok(()),
            _ => Err(Error::Invalid("Not done for Discord yet.".into())),
        }
    }

    /// A file to send, kept until it is sent: what to send it by.
    pub async fn upload(&self, id: &str, bytes: &[u8]) -> Result<String> {
        self.any_service(id)?;
        if bytes.is_empty() {
            return Err(Error::Invalid("The file is empty.".into()));
        }
        if bytes.len() > MOST_SENT {
            return Err(Error::Invalid(format!("A file sent from Demido is {} MB at most.", MOST_SENT / 1024 / 1024)));
        }
        let dir = self.folder(id).join("outbox");
        tokio::fs::create_dir_all(&dir).await?;
        let name = uuid::Uuid::new_v4().simple().to_string();
        tokio::fs::write(dir.join(&name), bytes).await?;
        Ok(name)
    }

    /// Sends a message as the person: words, a reply, a file, a voice message.
    pub async fn send_full(&self, id: &str, chat: &str, mut out: Outgoing) -> Result<Line> {
        if chat.starts_with("secret:") {
            return self.secret_send(id, chat, out).await;
        }
        // A GIF a search found, sent as each service sends one (G40): Telegram's by its document, Discord's as its
        // link, WhatsApp's as a GIF file.
        if let Some(pick) = out.gif.take() {
            match self.get(id)?.service.as_str() {
                "telegram" if pick.via.is_none() => out.sticker = Some(pick.doc.ok_or_else(|| Error::Invalid("No GIF was chosen.".into()))?),
                "discord" if pick.via.is_none() => out.text = pick.url.ok_or_else(|| Error::Invalid("No GIF was chosen.".into()))?,
                "whatsapp" => {
                    let upload = self.gif_upload(id, &pick).await?;
                    out.file = Some(OutFile { upload, kind: "gif".into(), name: Some("gif.mp4".into()), mime: Some("video/mp4".into()), width: pick.width, height: pick.height, ..OutFile::default() });
                }
                _ => return Err(Error::Invalid("That GIF was found for another account.".into())),
            }
        }
        let carries = out.file.is_some() || out.sticker.is_some() || out.emoji.is_some() || out.again.is_some() || out.poll.is_some();
        if !carries && out.quote.is_none() && !out.silent && out.topic.is_none() {
            return self.send(id, chat, &out.text).await;
        }
        self.any_service(id)?;
        let service = self.service_of(id)?;
        let text = out.text.trim().to_string();
        if !carries && text.is_empty() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        // A favourite of WhatsApp's is sent again from its file, as a sticker seen in a chat is (DECISIONS G50).
        let faved = match (&out.sticker, service.as_str()) {
            (Some(doc), "whatsapp") => Some(self.faved_raw(id, doc)?),
            _ => None,
        };
        if out.emoji.is_some() && service != "telegram" {
            return Err(Error::Invalid("Custom emoji are Telegram's.".into()));
        }
        if service == "discord" && (out.sticker.is_some() || out.poll.is_some() || out.again.is_some()) {
            return Err(Error::Invalid("From Demido, Discord takes words, a reply, a file or a voice message.".into()));
        }
        // A sticker or a GIF seen in a chat: Telegram fetches it by its message; WhatsApp sends its file again.
        let again = match &out.again {
            _ if faved.is_some() => faved.map(|raw| json!({ "raw": raw })),
            Some(a) => {
                let line = self.one(id, &a.chat, &a.id)?;
                if service == "whatsapp" {
                    Some(json!({ "raw": line.raw.ok_or_else(|| Error::Invalid("Demido kept no way to send this again.".into()))? }))
                } else {
                    Some(json!({ "chat": a.chat, "id": a.id }))
                }
            }
            None => None,
        };
        let quote = match &out.quote {
            Some(q) => {
                let quoted = self.one(id, chat, q)?;
                Some(json!({ "id": quoted.id, "from_id": quoted.from_id, "mine": quoted.mine, "raw": quoted.raw }))
            }
            None => None,
        };
        let mut sent_file = None;
        let file = match &out.file {
            Some(f) => {
                let path = self.folder(id).join("outbox").join(safe(&f.upload));
                if !path.is_file() {
                    return Err(Error::Invalid("The file is not here any more: add it again.".into()));
                }
                if !matches!(f.kind.as_str(), "image" | "video" | "gif" | "voice" | "audio" | "document" | "sticker") {
                    return Err(Error::Invalid(format!("\"{}\" is not a kind of file to send.", f.kind)));
                }
                let (mut mime, mut seconds) = (f.mime.clone().unwrap_or_else(|| "application/octet-stream".into()), f.seconds);
                // A voice message recorded in WebM (Chromium's) is put in Ogg, as WhatsApp sends one: the same sound.
                if f.kind == "voice" && mime.contains("webm") {
                    let webm = tokio::fs::read(&path).await?;
                    let (ogg, length) = super::ogg::webm_to_ogg(&webm)?;
                    tokio::fs::write(&path, ogg).await?;
                    mime = "audio/ogg; codecs=opus".into();
                    seconds = seconds.or(Some(length));
                }
                sent_file = Some((path.clone(), mime.clone()));
                Some(json!({ "path": path, "kind": f.kind, "name": f.name, "mime": mime, "seconds": seconds, "width": f.width, "height": f.height, "thumb": f.thumb, "waveform": f.waveform }))
            }
            None => None,
        };
        let poll = out.poll.as_ref().map(|p| json!({ "question": p.question, "options": p.options, "multiple": p.multiple }));
        let answer = self
            .ask(
                id,
                json!({ "do": "send", "chat": chat, "text": text, "quote": quote, "file": file, "sticker": if service == "whatsapp" { None } else { out.sticker.clone() }, "copy": again, "emoji": out.emoji, "poll": poll, "silent": out.silent, "topic": out.topic }),
                Duration::from_secs(300),
            )
            .await?;
        let mut line = super::whatsapp::line_from(&answer["line"]);
        // Sent into a forum's topic: kept as the topic's, whatever Telegram's answer says (G39).
        if let Some(topic) = out.topic.as_deref().filter(|t| *t != "1")
            && line.extra.as_ref().is_none_or(|e| e["topic"].is_null())
        {
            line.extra.get_or_insert_with(|| json!({}))["topic"] = json!(topic);
        }
        self.keep_line(id, &line)?;
        // What was sent is kept as its file: it need not be fetched back.
        if let Some((path, mime)) = sent_file {
            let name = format!("{}.{}", safe(&line.id), ext_of(&mime));
            let dir = self.folder(id).join("media");
            tokio::fs::create_dir_all(&dir).await?;
            if tokio::fs::rename(&path, dir.join(&name)).await.is_ok() {
                self.db.with(|c| c.execute("UPDATE linked_messages SET file = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, line.id, name]))?;
            }
        }
        self.touch(id, chat, &line, false)?;
        let kind = out
            .file
            .as_ref()
            .map(|f| f.kind.clone())
            .or_else(|| out.sticker.as_ref().map(|_| "sticker".into()))
            .or_else(|| out.poll.as_ref().map(|_| "poll".into()))
            .or_else(|| out.again.as_ref().map(|_| "again".into()));
        self.events.append("linked.sent", Some(id), json!({ "chat": chat, "characters": text.chars().count(), "file": kind, "reply": out.quote.is_some() }))?;
        self.events.tell("linked.message", Some(id), json!({ "chat": chat, "mine": true }));
        self.one(id, chat, &line.id)
    }

    /// A message's file: kept here once fetched, fetched through the helper the first time it is asked for. Its
    /// type, and the name to save it by.
    pub async fn file(&self, id: &str, chat: &str, msg: &str) -> Result<(PathBuf, String, String)> {
        let line = self.one(id, chat, msg)?;
        let media = line.media.clone().ok_or_else(|| Error::NotFound("This message carries no file.".into()))?;
        let mime = mime_of(&media);
        let kind = media["kind"].as_str().unwrap_or("file").to_string();
        let name = media["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("{kind}-{}.{}", safe(msg), ext_of(&mime)));
        let dir = self.folder(id).join("media");
        let kept: Option<String> = self.db.with(|c| c.query_row("SELECT file FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, chat, msg], |r| r.get(0)))?;
        if let Some(kept) = kept {
            let path = dir.join(&kept);
            if path.is_file() {
                return Ok((path, mime, name));
            }
        }
        self.any_service(id)?;
        // A secret chat's file: fetched encrypted, and decrypted here (G45).
        if chat.starts_with("secret:") {
            let file = format!("{}.{}", safe(msg), ext_of(&mime));
            tokio::fs::create_dir_all(&dir).await?;
            self.secret_file(id, &line, &dir.join(&file)).await?;
            self.db.with(|c| c.execute("UPDATE linked_messages SET file = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, file]))?;
            return Ok((dir.join(file), mime, name));
        }
        // WhatsApp's file is fetched by the message kept; Telegram's by its chat and its id.
        let raw = line.raw.clone();
        if raw.is_none() && matches!(self.service_of(id)?.as_str(), "whatsapp" | "discord") {
            return Err(Error::NotFound("Demido kept no way to fetch this file.".into()));
        }
        let file = format!("{}.{}", safe(msg), ext_of(&mime));
        let path = dir.join(&file);
        tokio::fs::create_dir_all(&dir).await?;
        self.ask(id, json!({ "do": "download", "raw": raw, "path": path, "chat": chat, "id": msg, "from_id": line.from_id, "mine": line.mine }), Duration::from_secs(300)).await?;
        self.db.with(|c| c.execute("UPDATE linked_messages SET file = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, file]))?;
        Ok((path, mime, name))
    }

    /// Someone's or a group's picture: kept for a day, then asked for again. `None`: they have none, or show it
    /// to nobody.
    pub async fn picture(&self, id: &str, who: &str) -> Result<Option<PathBuf>> {
        self.any_service(id)?;
        let dir = self.folder(id).join("pictures");
        let kept: Option<(Option<String>, i64)> = self.db.with(|c| {
            c.query_row("SELECT file, asked_at FROM linked_pictures WHERE account = ?1 AND who = ?2", [id, who], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(Some)
                .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })?;
        if let Some((file, at)) = &kept
            && now_ms() - at < PICTURE_KEPT
        {
            return Ok(file.as_ref().map(|f| dir.join(f)).filter(|p| p.is_file()));
        }
        let _turn = PICTURES.acquire().await.map_err(|e| Error::Other(e.to_string()))?;
        let keep = |file: Option<&str>| {
            self.db.with(|c| {
                c.execute(
                    "INSERT INTO linked_pictures (account, who, file, asked_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (account, who) DO UPDATE SET file = excluded.file, asked_at = excluded.asked_at",
                    rusqlite::params![id, who, file, now_ms()],
                )
            })
        };
        let file = format!("{}.jpg", safe(who));
        tokio::fs::create_dir_all(&dir).await?;
        let answer = match self.ask(id, json!({ "do": "picture", "id": who, "path": dir.join(&file) }), Duration::from_secs(30)).await {
            Ok(a) => a,
            // Not allowed to see it, or no such person: none, for a day.
            Err(_) => {
                keep(None)?;
                return Ok(None);
            }
        };
        // Telegram's side saves it where it was told; WhatsApp's helper says where to fetch it.
        if answer["saved"] == true && dir.join(&file).is_file() {
            keep(Some(&file))?;
            return Ok(Some(dir.join(file)));
        }
        let Some(url) = answer["url"].as_str().filter(|u| u.starts_with("https://")) else {
            keep(None)?;
            return Ok(None);
        };
        let http = reqwest::Client::builder().timeout(Duration::from_secs(20)).build().map_err(|e| Error::Other(e.to_string()))?;
        let got = http.get(url).send().await.map_err(|e| Error::Net(format!("The picture could not be fetched ({}).", e.without_url())))?;
        if !got.status().is_success() {
            keep(None)?;
            return Ok(None);
        }
        let bytes = got.bytes().await.map_err(|e| Error::Net(e.without_url().to_string()))?;
        if bytes.len() > 5 * 1024 * 1024 {
            return Ok(None);
        }
        tokio::fs::write(dir.join(&file), &bytes).await?;
        keep(Some(&file))?;
        Ok(Some(dir.join(file)))
    }

    /// Reacts to a message as the person; an empty emoji takes their reaction away.
    pub async fn react(&self, id: &str, chat: &str, msg: &str, emoji: &str) -> Result<Line> {
        self.any_service(id)?;
        let line = self.one(id, chat, msg)?;
        self.ask(id, json!({ "do": "react", "chat": chat, "id": msg, "from_id": line.from_id, "mine": line.mine, "emoji": emoji }), Duration::from_secs(30)).await?;
        // A WhatsApp channel's post shows its reactions as counts: the person's own moves them at once (G38).
        if let Some(counts) = line.extra.as_ref().and_then(|e| e["counts"].as_array()) {
            let before = line.reactions.iter().find(|r| r["mine"] == true).and_then(|r| r["emoji"].as_str());
            self.heard(id, Heard::Changed { chat: chat.into(), id: msg.into(), media: None, extra: Some(json!({ "counts": recount(counts, before, emoji) })) })?;
        }
        let (_, me) = self.with_me(id)?;
        self.heard(id, Heard::Reaction { chat: chat.into(), id: msg.into(), from_id: me, from_name: String::new(), mine: true, emoji: emoji.into() })?;
        self.one(id, chat, msg)
    }

    /// Changes the words of one of the person's own messages, for everyone.
    pub async fn edit(&self, id: &str, chat: &str, msg: &str, text: &str) -> Result<Line> {
        self.any_service(id)?;
        let line = self.one(id, chat, msg)?;
        let text = text.trim();
        if !line.mine {
            return Err(Error::Invalid("Only your own messages can be changed.".into()));
        }
        if text.is_empty() {
            return Err(Error::Invalid("Write what it should say.".into()));
        }
        self.ask(id, json!({ "do": "edit", "chat": chat, "id": msg, "text": text }), Duration::from_secs(30)).await?;
        self.heard(id, Heard::Edit { chat: chat.into(), id: msg.into(), text: text.into() })?;
        self.one(id, chat, msg)
    }

    /// Deletes one of the person's own messages, for everyone.
    pub async fn delete(&self, id: &str, chat: &str, msg: &str) -> Result<Line> {
        self.any_service(id)?;
        let line = self.one(id, chat, msg)?;
        // In a secret chat, any message is deleted on both sides, as Telegram's apps do (G45).
        if chat.starts_with("secret:") {
            self.secret_delete(id, chat, &[msg.to_string()]).await?;
            return Ok(Line { deleted: true, ..line });
        }
        if !line.mine {
            return Err(Error::Invalid("Only your own messages can be deleted for everyone.".into()));
        }
        self.ask(id, json!({ "do": "delete", "chat": chat, "id": msg }), Duration::from_secs(30)).await?;
        self.heard(id, Heard::Deleted { chat: chat.into(), id: msg.into() })?;
        self.one(id, chat, msg)
    }

    /// The person opened a chat: none unread; and, where the account sends read receipts, the people who wrote
    /// are told, and the chat is read on the person's other devices too.
    pub async fn read(&self, id: &str, chat: &str) -> Result<()> {
        if chat.starts_with("secret:") {
            self.db.with(|c| c.execute("UPDATE linked_chats SET unread = 0 WHERE account = ?1 AND id = ?2", [id, chat]))?;
            self.events.tell("linked.chats", Some(id), json!({}));
            return self.secret_read(id, chat).await;
        }
        let account = self.get(id)?;
        let unread: i64 = self.db.with(|c| c.query_row("SELECT unread FROM linked_chats WHERE account = ?1 AND id = ?2", [id, chat], |r| r.get(0)).or(Ok(0)))?;
        self.db.with(|c| c.execute("UPDATE linked_chats SET unread = 0 WHERE account = ?1 AND id = ?2", [id, chat]))?;
        self.events.tell("linked.chats", Some(id), json!({}));
        if !account.send_read || unread <= 0 {
            return Ok(());
        }
        if account.service == "telegram" {
            return self.ask(id, json!({ "do": "read", "chat": chat }), Duration::from_secs(30)).await.map(|_| ());
        }
        // Discord: read up to the newest, on the person's other devices too.
        if account.service == "discord" {
            let Some(newest) = self.kept(id, chat, None)?.into_iter().rev().find(|l| !l.deleted) else { return Ok(()) };
            return self.ask(id, json!({ "do": "read", "chat": chat, "id": newest.id }), Duration::from_secs(30)).await.map(|_| ());
        }
        let theirs: Vec<Value> =
            self.kept(id, chat, None)?.into_iter().rev().filter(|l| !l.mine && !l.deleted).take(unread.min(100) as usize).map(|l| json!({ "id": l.id, "from_id": l.from_id })).collect();
        if theirs.is_empty() {
            return Ok(());
        }
        self.ask(id, json!({ "do": "read", "chat": chat, "messages": theirs }), Duration::from_secs(30)).await.map(|_| ())
    }

    /// The person is typing or recording in a chat, or stopped (`paused`).
    pub async fn typing(&self, id: &str, chat: &str, state: &str) -> Result<()> {
        if chat.starts_with("secret:") {
            return self.secret_typing(id, chat, state).await;
        }
        self.any_service(id)?;
        let state = if matches!(state, "typing" | "recording" | "paused") { state } else { "paused" };
        self.ask(id, json!({ "do": "typing", "chat": chat, "state": state }), Duration::from_secs(15)).await.map(|_| ())
    }

    /// Older messages of a chat: the kept ones before a time; and when there are none left, the phone is asked
    /// for 50 more, which come as they arrive.
    pub async fn older(&self, id: &str, chat: &str, before: i64) -> Result<Vec<Line>> {
        let kept = self.kept(id, chat, Some(before))?;
        if kept.is_empty() && !chat.starts_with("secret:") {
            let oldest = self.kept(id, chat, None)?.into_iter().next();
            if let Some(o) = oldest {
                let answer = self.ask(id, json!({ "do": "older", "chat": chat, "id": o.id, "mine": o.mine, "at": o.at }), Duration::from_secs(60)).await?;
                // Telegram gives them at once; WhatsApp's phone sends them as they come.
                if let Some(lines) = answer["lines"].as_array() {
                    for l in lines {
                        self.keep_line(id, &super::whatsapp::line_from(l))?;
                    }
                    return self.kept(id, chat, Some(before));
                }
            }
        }
        Ok(kept)
    }

    /// Pins, archives or mutes a chat, at the service and on all the person's devices.
    pub async fn set_chat(&self, id: &str, chat: &str, pinned: Option<bool>, archived: Option<bool>, muted: Option<bool>, marked: Option<bool>) -> Result<()> {
        self.whatsapp_only(id)?;
        self.ask(id, json!({ "do": "chat_set", "chat": chat, "pinned": pinned, "archived": archived, "muted": muted, "marked": marked }), Duration::from_secs(30)).await?;
        self.heard(id, Heard::Chats(vec![NewChat { id: chat.into(), pinned, archived, muted_until: muted.map(|m| if m { -1 } else { 0 }), marked, ..NewChat::default() }]))
    }

    /// Who someone is (their about text, their number), or a group's description and its members, each named as
    /// Demido knows them.
    pub async fn info(&self, id: &str, who: &str) -> Result<Value> {
        self.any_service(id)?;
        let mut answer = self.ask(id, json!({ "do": "info", "id": who }), Duration::from_secs(30)).await?;
        if let Some(members) = answer["members"].as_array_mut().filter(|_| who.ends_with("@g.us")) {
            for m in members.iter_mut() {
                let ids: Vec<String> = ["id", "phone", "lid"].iter().filter_map(|k| m[*k].as_str().map(str::to_string)).collect();
                m["name"] = json!(self.name_of(id, &ids)?);
            }
            let about = answer["about"].as_str().map(str::to_string);
            self.heard(
                id,
                Heard::Chats(vec![NewChat {
                    id: who.into(),
                    name: answer["name"].as_str().unwrap_or_default().into(),
                    kind: "group".into(),
                    about,
                    members: Some(answer["members"].clone()),
                    ..NewChat::default()
                }]),
            )?;
        }
        answer.as_object_mut().map(|o| {
            o.remove("event");
            o.remove("n")
        });
        Ok(answer)
    }

    /// The name Demido knows someone by, from any of their ids: their direct chat's, or the name on their messages.
    pub(super) fn name_of(&self, id: &str, ids: &[String]) -> Result<Option<String>> {
        self.db.with(|c| {
            for who in ids {
                let chat: Option<String> = c.query_row("SELECT name FROM linked_chats WHERE account = ?1 AND id = ?2", [id, who], |r| r.get(0)).ok();
                if let Some(n) = chat.filter(|n| !super::is_placeholder(n, who)) {
                    return Ok(Some(n));
                }
                let said: Option<String> =
                    c.query_row("SELECT from_name FROM linked_messages WHERE account = ?1 AND from_id = ?2 AND from_name != '' ORDER BY at DESC LIMIT 1", [id, who], |r| r.get(0)).ok();
                if let Some(n) = said.filter(|n| !super::is_placeholder(n, who)) {
                    return Ok(Some(n));
                }
            }
            Ok(None)
        })
    }

    /// The kept messages that hold some words, the newest first.
    pub fn search(&self, id: &str, words: &str) -> Result<Vec<Line>> {
        self.search_in(id, words, None)
    }

    /// The kept messages that hold some words, in one chat or all, the newest first.
    pub fn search_in(&self, id: &str, words: &str, chat: Option<&str>) -> Result<Vec<Line>> {
        self.get(id)?;
        let words = words.trim();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let like = format!("%{}%", words.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        self.db.with(|c| {
            c.prepare(&format!(
                "SELECT {} FROM linked_messages WHERE account = ?1 AND deleted = 0 AND text LIKE ?2 ESCAPE '\\' AND (?3 IS NULL OR chat = ?3) ORDER BY at DESC LIMIT 200",
                super::LINE_COLUMNS
            ))?
            .query_map(rusqlite::params![id, like, chat], super::line_row)?
            .collect()
        })
    }

    /// Whether opening a chat sends read receipts, for this account.
    pub fn set_send_read(&self, id: &str, on: bool) -> Result<Account> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE linked_accounts SET send_read = ?2 WHERE id = ?1", rusqlite::params![id, on as i64]))?;
        self.events.tell("linked.changed", Some(id), json!({}));
        self.get(id)
    }
}
