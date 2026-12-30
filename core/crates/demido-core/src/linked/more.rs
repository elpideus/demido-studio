//! A chat app's messages in full (DECISIONS G24): files sent and fetched, profile pictures, replies, reactions,
//! edits and deletions, read receipts, typing, older messages, pinning, archiving and muting, a group's members,
//! and a search of everything kept. Done for WhatsApp, through its helper; Telegram and Discord say so where
//! they do not have it yet.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use rusqlite::OptionalExtension as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::sends::Sending;
use super::{Account, Heard, Line, Linked, NewChat, READ};
use crate::sessions::find::{Query, fold, fold_into};
use crate::{Error, Result, now_ms};

/// The most a file sent may be: what WhatsApp takes for a document is more, but a window's upload this big is
/// already slow; said when it is more.
pub const MOST_SENT: usize = 100 * 1024 * 1024;
/// A picture is asked for again after a day.
const PICTURE_KEPT: i64 = 24 * 60 * 60 * 1000;
/// At most a few pictures are asked for at once: a list of chats asks for many.
static PICTURES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

/// The kept messages a search found.
pub(crate) struct Said {
    /// The newest, each with its account.
    pub lines: Vec<(String, Line)>,
    /// How many there are in each account.
    pub count: HashMap<String, usize>,
    /// Every message was read: the search was not ended before.
    pub whole: bool,
}

/// A message to send, as the person wrote it: words, perhaps in answer to another, perhaps with a file.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = LinkedOutgoing)]
pub struct Outgoing {
    #[serde(default)]
    pub text: String,
    /// The message it answers, by its id.
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub file: Option<OutFile>,
    /// Further files of the same message, after `file`: an album in Telegram (photos and videos, or documents, or music),
    /// any files in Discord. Ten at most with the first.
    #[serde(default)]
    pub more: Vec<OutFile>,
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
    /// Somebody's name and number to send, as a card (WhatsApp, Telegram). It goes without words.
    #[serde(default)]
    pub contact: Option<ContactCard>,
    /// Sent without a sound (Telegram).
    #[serde(default)]
    pub silent: bool,
    /// Into a Telegram forum's topic, by its id (DECISIONS G39); none is the General topic.
    #[serde(default)]
    pub topic: Option<String>,
    /// A GIF a search found (DECISIONS G40).
    #[serde(default)]
    pub gif: Option<super::gifs::GifPick>,
    /// The formatting of its words, in UTF-16 units, as Telegram takes it (DECISIONS G65). Elsewhere it is written in the
    /// words themselves.
    #[serde(default)]
    pub entities: Vec<Mark>,
    /// Whom its words name, by the ids the service knows them by: only they are told so. A Discord role is `&` and its id;
    /// `everyone` and `here` are themselves.
    #[serde(default)]
    pub mentions: Vec<String>,
    /// The window's own id for this message, the same when it is sent again ("Try again"): with it, the message arrives
    /// once however often it is sent. Any words, 200 characters at most.
    #[serde(default)]
    pub key: Option<String>,
}

/// A file on its way with a message: where it is, what tells it from others, what it is for the chat, and for the service.
struct Ready {
    path: PathBuf,
    mime: String,
    known_by: Value,
    media: Value,
    file: Value,
}

/// A piece of formatted words: `bold`, `italic`, `underline`, `strike`, `spoiler`, `code`, `pre` (with its language), `quote`,
/// `link` (with its address), `mention` (someone by their id, behind their name) or `emoji` (a custom one, by its document).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = LinkedMark)]
pub struct Mark {
    pub kind: String,
    pub offset: i64,
    pub length: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
}

/// The formatting of words whose spaces at both ends were taken off: moved with them, and what is left of it.
pub(super) fn marks_of(said: &str, marks: &[Mark]) -> Vec<Mark> {
    let lead = (said.len() - said.trim_start().len()).min(said.len());
    let lead = said[..lead].encode_utf16().count() as i64;
    let long = said.trim().encode_utf16().count() as i64;
    marks
        .iter()
        .filter_map(|m| {
            let (from, to) = ((m.offset - lead).clamp(0, long), (m.offset - lead + m.length).clamp(0, long));
            (to > from).then(|| Mark { offset: from, length: to - from, ..m.clone() })
        })
        .take(100)
        .collect()
}

/// What a chat is changed to, at the service and on all the person's devices; what is not said stays.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = LinkedChatChange)]
pub struct ChatChange {
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    /// Muted until the person says otherwise, or not at all.
    pub muted: Option<bool>,
    /// Muted until a moment (milliseconds since 1970); -1: until the person says otherwise; 0: not at all.
    pub muted_until: Option<i64>,
    /// Marked unread by the person, or no longer.
    pub marked: Option<bool>,
    /// How long new messages stay before they disappear for everyone, in seconds; 0: for good.
    pub lasting: Option<i64>,
    /// Among WhatsApp's favourites, or no longer.
    pub favourite: Option<bool>,
}

/// A message whose sticker or GIF is sent again.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct Again {
    pub chat: String,
    pub id: String,
}

/// Somebody's name and number, as a message carries them.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = LinkedContactCard)]
pub struct ContactCard {
    pub name: String,
    /// With its country: "+44 7700 900123".
    pub phone: String,
}

impl ContactCard {
    /// Its name on one line and its number as the services take it. A card without either says nothing to who gets it.
    fn ready(&self) -> Result<Value> {
        let name = self.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let digits: String = self.phone.chars().filter(char::is_ascii_digit).collect();
        if name.is_empty() || name.chars().count() > 200 || !(7..=15).contains(&digits.len()) {
            return Err(Error::Invalid("A contact needs a name, and a number with its country.".into()));
        }
        Ok(json!({ "kind": "contact", "name": name, "phone": format!("+{digits}"), "vcard": format!("TEL:+{digits}") }))
    }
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
#[schema(as = LinkedFile)]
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

/// The name a message's file is kept by. The chat is in it: in Telegram every channel has a message 1234.
pub(super) fn file_name(chat: &str, msg: &str, mime: &str) -> String {
    format!("{}-{}.{}", safe(chat), safe(msg), ext_of(mime))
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

/// A message's id, and which of its files is meant: Discord's messages carry up to ten, the first as the message's own and
/// the others as `<id>_1`, `<id>_2` (their place in `extra.more`).
pub(super) fn part_of(msg: &str) -> (&str, usize) {
    match msg.rsplit_once('_') {
        Some((id, n)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => n.parse().map_or((msg, 0), |n| (id, n)),
        _ => (msg, 0),
    }
}

/// What one of a message's files is.
pub(super) fn carried(line: &Line, part: usize) -> Option<Value> {
    match part {
        0 => line.media.clone(),
        n => line.extra.as_ref().and_then(|e| e["more"].get(n - 1)).cloned(),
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

    /// What all three services do (Discord since G36): files, replies, reactions, changing and deleting one's own,
    /// typing, pictures, a person's profile, pins.
    pub(super) fn any_service(&self, id: &str) -> Result<String> {
        self.service_of(id)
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
        let carries = out.file.is_some() || out.sticker.is_some() || out.emoji.is_some() || out.again.is_some() || out.poll.is_some() || out.contact.is_some();
        let (account, me) = self.with_me(id)?;
        let service = account.service;
        let text = out.text.trim().to_string();
        if !carries && text.is_empty() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        if text.chars().count() > super::longest(&service) {
            return Err(Error::Invalid(format!("A message there is {} characters at most.", super::longest(&service))));
        }
        // A favourite of WhatsApp's is sent again from its file, as a sticker seen in a chat is (DECISIONS G50).
        let faved = match (&out.sticker, service.as_str()) {
            (Some(doc), "whatsapp") => Some(self.faved_raw(id, doc)?),
            _ => None,
        };
        if out.emoji.is_some() && service != "telegram" {
            return Err(Error::Invalid("Custom emoji are Telegram's.".into()));
        }
        let contact = out.contact.as_ref().map(ContactCard::ready).transpose()?;
        if contact.is_some() && (!text.is_empty() || out.file.is_some()) {
            return Err(Error::Invalid("A contact goes in a message of its own.".into()));
        }
        if service == "discord" && (out.sticker.is_some() || out.again.is_some() || contact.is_some()) {
            return Err(Error::Invalid("From Demido, Discord takes words, a reply, a file, a voice message or a poll.".into()));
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
        // One that arrived after all, though nobody knew it then: what it was sent with (its file, the message it
        // answers) may be gone since.
        let arrived = match out.key.as_deref().map(str::trim) {
            Some(key) => self.sent_already(id, key)?.filter(|(to, _)| to == chat),
            None => None,
        };
        let quote = match &out.quote {
            Some(q) => {
                let quoted = match (self.one(id, chat, q), &arrived) {
                    (Err(Error::NotFound(_)), Some((chat, msg))) => return self.one(id, chat, msg),
                    (quoted, _) => quoted?,
                };
                Some(json!({ "id": quoted.id, "from_id": quoted.from_id, "mine": quoted.mine, "raw": quoted.raw }))
            }
            None => None,
        };
        if !out.more.is_empty() {
            self.together(&service, &out)?;
        }
        let mut files = Vec::new();
        for f in out.file.iter().chain(&out.more) {
            match self.file_to_send(id, f).await? {
                Some(ready) => files.push(ready),
                None => match &arrived {
                    Some((chat, msg)) => return self.one(id, chat, msg),
                    None => return Err(Error::Invalid("The file is not here any more: add it again.".into())),
                },
            }
        }
        let media = files.first().map(|f| f.media.clone()).or_else(|| contact.clone());
        let poll = out.poll.as_ref().map(|p| json!({ "question": p.question, "options": p.options, "multiple": p.multiple }));
        let topic = out.topic.clone().filter(|t| t != "1");
        let entities = if service == "telegram" { marks_of(&out.text, &out.entities) } else { Vec::new() };
        let mut extra = json!({});
        if let Some(topic) = &topic {
            extra["topic"] = json!(topic);
        }
        if !entities.is_empty() {
            extra["entities"] = json!(entities);
        }
        if !out.mentions.is_empty() {
            extra["mentions"] = json!(out.mentions);
        }
        if files.len() > 1 {
            extra["more"] = files[1..].iter().map(|f| f.media.clone()).collect();
        }
        // In a chat whose messages disappear, this one does too, for everyone: WhatsApp is told with each of them.
        let lasting = self.lasting(id, chat)?;
        // The message as it will be, for one that arrives and never says so.
        let draft = Line {
            chat: chat.into(),
            from_id: me,
            mine: true,
            text: text.clone(),
            at: now_ms(),
            media: media.clone(),
            quote: quote.as_ref().map(|q| json!({ "id": q["id"], "from_id": q["from_id"] })),
            state: Some("sent".into()),
            extra: extra.as_object().is_some_and(|e| !e.is_empty()).then_some(extra),
            expires: (lasting > 0).then(|| now_ms() + lasting * 1000),
            ..Line::default()
        };
        let what = json!({
            "do": "send",
            "chat": chat,
            "text": text,
            "quote": quote,
            "file": files.first().map(|f| &f.file),
            "more": files.iter().skip(1).map(|f| &f.file).collect::<Vec<_>>(),
            "sticker": if service == "whatsapp" { None } else { out.sticker.clone() },
            "copy": again,
            "emoji": out.emoji,
            "poll": poll,
            "contact": contact,
            "silent": out.silent,
            "topic": out.topic,
            "entities": entities,
            "mentions": out.mentions,
            "lasting": lasting,
        });
        let kind = out
            .file
            .as_ref()
            .map(|f| f.kind.clone())
            .or_else(|| out.sticker.as_ref().map(|_| "sticker".into()))
            .or_else(|| out.poll.as_ref().map(|_| "poll".into()))
            .or_else(|| contact.as_ref().map(|_| "contact".into()))
            .or_else(|| out.again.as_ref().map(|_| "again".into()));
        let said = json!({ "chat": chat, "characters": text.chars().count(), "file": kind, "reply": out.quote.is_some() });
        let mut body = json!([text, out.quote, files.first().map(|f| &f.known_by), out.sticker, out.emoji, out.again.as_ref().map(|a| [&a.chat, &a.id]), poll, out.topic]);
        // The same words in bold are another message. Said only where there is any: what waits from before is known as it was.
        if let Some(body) = body.as_array_mut().filter(|_| !entities.is_empty() || !out.mentions.is_empty()) {
            body.push(json!([entities, out.mentions]));
        }
        if let Some(body) = body.as_array_mut().filter(|_| files.len() > 1) {
            body.push(files[1..].iter().map(|f| f.known_by.clone()).collect());
        }
        if let Some((body, card)) = body.as_array_mut().zip(contact.as_ref()) {
            body.push(json!([card["name"], card["phone"]]));
        }
        let body = body.to_string();
        // A file takes as long as it takes; words go at once, or are not sent.
        let within = Duration::from_secs(if carries { 300 } else { 60 });
        let (account, to) = (id.to_string(), chat.to_string());
        let mut sending = Sending::new(chat, out.key.clone(), within, what, move |me, _, answer| {
            // An album of Telegram's is a message for each file; everything else is one.
            let mut lines = if answer["line"].is_object() { vec![super::whatsapp::line_from(&answer["line"])] } else { Self::lines_of(answer) };
            for line in &mut lines {
                // Sent into a forum's topic: kept as the topic's, whatever Telegram's answer says (G39).
                if let Some(topic) = &topic
                    && line.extra.as_ref().is_none_or(|e| e["topic"].is_null())
                {
                    line.extra.get_or_insert_with(|| json!({}))["topic"] = json!(topic);
                }
                if lasting > 0 && line.expires.is_none() {
                    line.expires = Some(line.at + lasting * 1000);
                }
                me.keep_line(&account, line)?;
            }
            // What was sent is kept as its file: it need not be fetched back. (The further files of one message are.)
            for (line, file) in lines.iter().zip(&files) {
                me.keep_sent_file(&account, &to, &line.id, &file.path, &file.mime)?;
            }
            let line = lines.pop().ok_or_else(|| Error::Other("the service answered no message".into()))?;
            let first = lines.first().map_or_else(|| line.id.clone(), |l| l.id.clone());
            me.touch(&account, &to, &line, false)?;
            me.events.append("linked.sent", Some(&account), said)?;
            Ok((to, first))
        })
        .draft(draft);
        sending.body = body;
        // Words arrive in the order they were written; a file goes beside them, for as long as it takes.
        sending.in_turn = !carries;
        let (chat, msg) = self.send_once(id, sending).await?;
        self.one(id, &chat, &msg)
    }

    /// Whether some files can go in one message.
    fn together(&self, service: &str, out: &Outgoing) -> Result<()> {
        let kinds: Vec<&str> = out.file.iter().chain(&out.more).map(|f| f.kind.as_str()).collect();
        let fit = match service {
            "discord" => !kinds.contains(&"voice"),
            "telegram" => kinds.iter().all(|k| matches!(*k, "image" | "video")) || kinds.iter().all(|k| *k == kinds[0] && matches!(*k, "document" | "audio")),
            _ => return Err(Error::Invalid("Each file is a message of its own there.".into())),
        };
        if out.file.is_none() || kinds.len() > 10 || !fit {
            return Err(Error::Invalid("Those files cannot go in one message: ten at most, and of kinds that go together.".into()));
        }
        Ok(())
    }

    /// A file that was given to Demido (`upload`), ready to go with a message. `None`: it is not here any more.
    async fn file_to_send(&self, id: &str, f: &OutFile) -> Result<Option<Ready>> {
        let path = self.folder(id).join("outbox").join(safe(&f.upload));
        if !path.is_file() {
            return Ok(None);
        }
        if !matches!(f.kind.as_str(), "image" | "video" | "gif" | "voice" | "audio" | "document" | "sticker") {
            return Err(Error::Invalid(format!("\"{}\" is not a kind of file to send.", f.kind)));
        }
        let (mut mime, mut seconds) = (f.mime.clone().unwrap_or_else(|| "application/octet-stream".into()), f.seconds);
        // A voice message recorded in WebM (Chromium's) is put in Ogg, as WhatsApp sends one: the same sound. One sent again
        // was put in it the first time.
        if f.kind == "voice" && mime.contains("webm") {
            let bytes = tokio::fs::read(&path).await?;
            let length = if bytes.starts_with(b"OggS") {
                super::ogg::seconds(&bytes)
            } else {
                let (ogg, length) = super::ogg::webm_to_ogg(&bytes)?;
                // Whole or not at all: a half of it would be sent at the next try.
                let part = path.with_extension("part");
                tokio::fs::write(&part, &ogg).await?;
                tokio::fs::rename(&part, &path).await?;
                Some(length)
            };
            (seconds, mime) = (seconds.or(length), "audio/ogg; codecs=opus".into());
        }
        super::photo::ready(&path, &f.kind).await?;
        let size = tokio::fs::metadata(&path).await?.len();
        let known_by = json!([f.kind, f.name, super::files::digest(&path).await?]);
        let media = json!({ "kind": f.kind, "name": f.name, "mime": mime, "size": size, "seconds": seconds, "width": f.width, "height": f.height, "thumb": f.thumb, "waveform": f.waveform });
        let mut file = media.clone();
        file["path"] = json!(path);
        Ok(Some(Ready { path, mime, known_by, media, file }))
    }

    /// A file that was sent, kept as its message's. One that cannot be moved is fetched back when it is asked for.
    pub(super) fn keep_sent_file(&self, id: &str, chat: &str, msg: &str, from: &std::path::Path, mime: &str) -> Result<()> {
        let (name, dir) = (file_name(chat, msg, mime), self.folder(id).join("media"));
        std::fs::create_dir_all(&dir)?;
        if std::fs::rename(from, dir.join(&name)).is_ok()
            && let Err(e) = self.file_came(id, chat, msg, &name)
        {
            tracing::info!("the file of a message that was sent is not kept: {e}");
        }
        Ok(())
    }

    /// A message's file: kept here once fetched, fetched through the helper the first time it is asked for. Its
    /// type, and the name to save it by.
    pub async fn file(&self, id: &str, chat: &str, msg: &str) -> Result<(PathBuf, String, String)> {
        let (whole, part) = part_of(msg);
        let line = self.one(id, chat, whole)?;
        let media = carried(&line, part).ok_or_else(|| Error::NotFound("This message carries no file.".into()))?;
        let mime = mime_of(&media);
        let kind = media["kind"].as_str().unwrap_or("file").to_string();
        let name = media["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("{kind}-{}.{}", safe(msg), ext_of(&mime)));
        let dir = self.folder(id).join("media");
        let kept: Option<String> = match part {
            0 => self.db.with(|c| c.query_row("SELECT file FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, chat, msg], |r| r.get(0)))?,
            _ => Some(file_name(chat, msg, &mime)),
        };
        if let Some(kept) = kept {
            let path = dir.join(&kept);
            if path.is_file() {
                return Ok((path, mime, name));
            }
        }
        self.any_service(id)?;
        // A secret chat's file: fetched encrypted, and decrypted here (G45).
        if chat.starts_with("secret:") {
            let file = file_name(chat, msg, &mime);
            tokio::fs::create_dir_all(&dir).await?;
            self.secret_file(id, &line, &dir.join(&file)).await?;
            self.file_came(id, chat, msg, &file)?;
            return Ok((dir.join(file), mime, name));
        }
        // WhatsApp's file is fetched by the message kept; Telegram's by its chat and its id.
        let raw = line.raw.clone();
        if raw.is_none() && matches!(self.service_of(id)?.as_str(), "whatsapp" | "discord") {
            return Err(Error::NotFound("Demido kept no way to fetch this file.".into()));
        }
        let file = file_name(chat, msg, &mime);
        let path = dir.join(&file);
        tokio::fs::create_dir_all(&dir).await?;
        self.ask(id, json!({ "do": "download", "raw": raw, "part": part, "path": path, "chat": chat, "id": whole, "from_id": line.from_id, "mine": line.mine }), Duration::from_secs(300)).await?;
        match part {
            0 => self.file_came(id, chat, msg, &file)?,
            _ => self.part_came(id, chat, whole, &file)?,
        }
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
        let keep_at = |file: Option<&str>, at: i64| {
            self.db.with(|c| {
                c.execute(
                    "INSERT INTO linked_pictures (account, who, file, asked_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (account, who) DO UPDATE SET file = excluded.file, asked_at = excluded.asked_at",
                    rusqlite::params![id, who, file, at],
                )
            })
        };
        let keep = |file: Option<&str>| keep_at(file, now_ms());
        let file = format!("{}.jpg", safe(who));
        tokio::fs::create_dir_all(&dir).await?;
        // Whoever wrote on Discord came with their picture's name: Discord is not asked who each of them is.
        let avatar: Option<String> = self.db.with(|c| {
            c.query_row(
                "SELECT json_extract(m.raw, '$.author.avatar') FROM linked_messages m JOIN linked_accounts a ON a.id = m.account AND a.service = 'discord'
                 WHERE m.account = ?1 AND m.from_id = ?2 AND json_valid(m.raw) ORDER BY m.at DESC LIMIT 1",
                [id, who],
                |r| r.get(0),
            )
            .optional()
            .map(Option::flatten)
        })?;
        let answer = match self.ask(id, json!({ "do": "picture", "id": who, "avatar": avatar, "path": dir.join(&file) }), Duration::from_secs(30)).await {
            Ok(a) => a,
            Err(e) => {
                // Not allowed to see it, or no such person: none, for a day. A service that does not answer now, or has to be
                // left alone, says nothing of it: asked again in ten minutes.
                let again = if matches!(e, Error::NotFound(_) | Error::Invalid(_)) { 0 } else { PICTURE_KEPT - 10 * 60_000 };
                keep_at(None, now_ms() - again)?;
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
        let got = http.get(url).send().await.map_err(|e| crate::refused::not_reached("The server that has the picture", &e.without_url()))?;
        if !got.status().is_success() {
            keep(None)?;
            return Ok(None);
        }
        let bytes = got.bytes().await.map_err(|e| crate::refused::not_reached("The server that has the picture", &e.without_url()))?;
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
        let (_, me) = self.with_me(id)?;
        let mut then = Vec::new();
        // A WhatsApp channel's post shows its reactions as counts: the person's own moves them at once (G38).
        if let Some(counts) = line.extra.as_ref().and_then(|e| e["counts"].as_array()) {
            let before = line.reactions.iter().find(|r| r["mine"] == true).and_then(|r| r["emoji"].as_str());
            then.push(Heard::Changed { chat: chat.into(), id: msg.into(), media: None, extra: Some(json!({ "counts": recount(counts, before, emoji) })) });
        }
        then.push(Heard::Reaction { chat: chat.into(), id: msg.into(), from_id: me, from_name: String::new(), mine: true, emoji: emoji.into() });
        self.act(id, json!({ "do": "react", "chat": chat, "id": msg, "from_id": line.from_id, "mine": line.mine, "emoji": emoji }), Duration::from_secs(30), then).await?;
        self.one(id, chat, msg)
    }

    /// Changes the words of one of the person's own messages, for everyone.
    pub async fn edit(&self, id: &str, chat: &str, msg: &str, said: &str, marks: &[Mark], mentions: &[String]) -> Result<Line> {
        let service = self.any_service(id)?;
        let line = self.one(id, chat, msg)?;
        let text = said.trim();
        if !line.mine {
            return Err(Error::Invalid("Only your own messages can be changed.".into()));
        }
        if text.is_empty() {
            return Err(Error::Invalid("Write what it should say.".into()));
        }
        if text.chars().count() > super::longest(&service) {
            return Err(Error::Invalid(format!("A message there is {} characters at most.", super::longest(&service))));
        }
        let entities = if service == "telegram" { marks_of(said, marks) } else { Vec::new() };
        // The formatting of the old words goes with them, and whom they named.
        let extra = json!({ "entities": Some(&entities).filter(|e| !e.is_empty()), "mentions": Some(mentions).filter(|m| !m.is_empty()) });
        let then = vec![Heard::Edit { chat: chat.into(), id: msg.into(), text: text.into(), extra: Some(extra) }];
        self.act(id, json!({ "do": "edit", "chat": chat, "id": msg, "text": text, "entities": entities, "mentions": mentions, "raw": line.raw }), Duration::from_secs(30), then).await?;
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
        // An admin of a group, and who looks after a server, delete those of others too: the service knows who may.
        let kept = self.chat_kept(id, chat).ok();
        let group = kept.is_some_and(|c| c.kind == "group" || c.extra.is_some_and(|e| e["server"].is_string()));
        if !line.mine && !group {
            return Err(Error::Invalid("Only your own messages can be deleted for everyone.".into()));
        }
        self.act(
            id,
            json!({ "do": "delete", "chat": chat, "id": msg, "mine": line.mine, "from_id": line.from_id }),
            Duration::from_secs(30),
            vec![Heard::Deleted { chat: chat.into(), id: msg.into() }],
        )
        .await?;
        self.one(id, chat, msg)
    }

    /// The person opened a chat: none unread; and, where the account sends read receipts, the people who wrote
    /// are told, and the chat is read on the person's other devices too.
    pub async fn read(&self, id: &str, chat: &str) -> Result<()> {
        if chat.starts_with("secret:") {
            self.db.with(|c| c.execute(&format!("{READ} WHERE account = ?1 AND id = ?2"), [id, chat]))?;
            self.events.tell("linked.chats", Some(id), json!({}));
            return self.secret_read(id, chat).await;
        }
        let account = self.get(id)?;
        let (unread, named, before): (i64, i64, Option<String>) = self
            .db
            .with(|c| c.query_row("SELECT unread, mentions, read_to FROM linked_chats WHERE account = ?1 AND id = ?2", [id, chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).or(Ok((0, 0, None))))?;
        self.db.with(|c| c.execute(&format!("{READ} WHERE account = ?1 AND id = ?2"), [id, chat]))?;
        self.events.tell("linked.chats", Some(id), json!({}));
        if !account.send_read || unread <= 0 {
            return Ok(());
        }
        if account.service == "telegram" {
            return self.ask(id, json!({ "do": "read", "chat": chat, "named": named > 0 }), Duration::from_secs(30)).await.map(|_| ());
        }
        // Discord: read up to the newest, on the person's other devices too.
        if account.service == "discord" {
            let newest = self.kept(id, chat, None)?.into_iter().rev().find(|l| !l.deleted).map(|l| l.id);
            return self.ask(id, json!({ "do": "read", "chat": chat, "id": newest, "read_to": before }), Duration::from_secs(30)).await.map(|_| ());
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

    /// Older messages of a chat than a time: the kept ones; where some are missing, or none are left, the service is asked
    /// first (`history.rs`). WhatsApp's phone sends them as they come.
    pub async fn older(&self, id: &str, chat: &str, before: i64) -> Result<Vec<Line>> {
        self.read_older(id, chat, None, before).await
    }

    /// How long new messages of a chat stay, in seconds; 0: for good.
    pub(super) fn lasting(&self, id: &str, chat: &str) -> Result<i64> {
        self.db.with(|c| c.query_row("SELECT lasting FROM linked_chats WHERE account = ?1 AND id = ?2", [id, chat], |r| r.get(0)).or(Ok(0)))
    }

    /// Pins, archives, mutes a chat or puts it among the favourites, or sets how long its messages stay, at the service and
    /// on all the person's devices.
    pub async fn set_chat(&self, id: &str, chat: &str, change: ChatChange) -> Result<()> {
        let ChatChange { pinned, archived, muted, muted_until, marked, lasting, favourite } = change;
        let service = self.any_service(id)?;
        let until = muted_until.or(muted.map(|m| if m { -1 } else { 0 }));
        if until.is_some_and(|u| u > 0 && u <= now_ms()) {
            return Err(Error::Invalid("Choose a time that is still to come.".into()));
        }
        let kept = self.chats(id)?.into_iter().find(|c| c.id == chat).ok_or_else(|| Error::NotFound("Demido keeps no such chat.".into()))?;
        let server = kept.extra.as_ref().and_then(|e| e["server"].as_str()).map(str::to_string);
        if service == "discord" && (pinned.is_some() || archived.is_some() || marked.is_some() || lasting.is_some() || favourite.is_some()) {
            return Err(Error::Invalid("Discord lets a chat be muted; it does not pin, archive or mark one.".into()));
        }
        if chat.starts_with("secret:") && lasting.is_some() {
            return Err(Error::Invalid("A secret chat has a timer of its own.".into()));
        }
        if let Some(on) = favourite {
            self.set_favourite(id, &service, chat, on).await?;
        }
        if pinned.is_none() && archived.is_none() && until.is_none() && marked.is_none() && lasting.is_none() {
            return Ok(());
        }
        let then = vec![Heard::Chats(vec![NewChat { id: chat.into(), pinned, archived, muted_until: until, marked, lasting, ..NewChat::default() }])];
        let what = json!({ "do": "chat_set", "chat": chat, "pinned": pinned, "archived": archived, "muted_until": until, "marked": marked, "lasting": lasting, "group": kept.kind == "group", "server": server });
        self.act(id, what, Duration::from_secs(30), then).await.map(|_| ())
    }

    /// Puts a chat among WhatsApp's favourites, at their end, or takes it out. WhatsApp keeps them as one list: the whole of
    /// it goes each time.
    async fn set_favourite(&self, id: &str, service: &str, chat: &str, on: bool) -> Result<()> {
        if service != "whatsapp" {
            return Err(Error::Invalid("Favourites are WhatsApp's.".into()));
        }
        let mut all: Vec<(i64, String)> = self.chats(id)?.into_iter().filter(|c| c.id != chat).filter_map(|c| Some((c.favourite?, c.id))).collect();
        all.sort();
        let mut all: Vec<String> = all.into_iter().map(|(_, id)| id).collect();
        if on {
            all.push(chat.into());
        }
        let then = vec![Heard::Favourites(all.iter().map(|c| vec![c.clone()]).collect())];
        self.act(id, json!({ "do": "favourites", "chats": all }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// Who someone is (their about text, their number), or a group's description and its members, each named as
    /// Demido knows them. A group's description that was not read is `null`; one that says nothing is empty.
    pub async fn info(&self, id: &str, who: &str) -> Result<Value> {
        self.any_service(id)?;
        let mut answer = self.ask(id, json!({ "do": "info", "id": who }), Duration::from_secs(30)).await?;
        if let Some(members) = answer["members"].as_array_mut().filter(|_| who.ends_with("@g.us")) {
            for m in members.iter_mut() {
                let ids: Vec<String> = ["id", "phone", "lid"].iter().filter_map(|k| m[*k].as_str().map(str::to_string)).collect();
                m["name"] = json!(self.name_of(id, &ids)?);
            }
            // WhatsApp gives none for a group without one: what was kept of it is out of date then.
            let about = answer["about"].as_str().unwrap_or_default().to_string();
            answer["about"] = json!(about);
            // What its admins decided for it, beside what else is known of it (its community).
            let mut extra = self.chat_kept(id, who).ok().and_then(|c| c.extra).unwrap_or_else(|| json!({}));
            for (k, v) in answer["extra"].as_object().into_iter().flatten() {
                extra[k] = v.clone();
            }
            self.heard(
                id,
                Heard::Chats(vec![NewChat {
                    id: who.into(),
                    name: answer["name"].as_str().unwrap_or_default().into(),
                    kind: "group".into(),
                    about: Some(about),
                    members: Some(answer["members"].clone()),
                    lasting: answer["lasting"].as_i64(),
                    extra: Some(extra),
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

    /// The kept messages a search finds, in one chat or all, the newest first.
    pub fn search_in(&self, id: &str, words: &str, chat: Option<&str>) -> Result<Vec<Line>> {
        self.get(id)?;
        Ok(self.find_said(Some(id), chat, &Query::from(words), 200, &|| false)?.lines.into_iter().map(|(_, line)| line).collect())
    }

    /// The kept messages a search finds: in one chat, in one account, or in all of them, the newest first. Every word is
    /// in the message, or in the name of its chat or of who wrote it ("mara lisbon"), and one at least in the message
    /// itself. No index is kept for it, as for what was said in sessions (S12): every message is read, beside the one
    /// connection, which takes a tenth of a second for some hundred thousand. Ended where it is once `stopped`.
    pub(crate) fn find_said(&self, id: Option<&str>, chat: Option<&str>, q: &Query, most: usize, stopped: &dyn Fn() -> bool) -> Result<Said> {
        let mut said = Said { lines: Vec::new(), count: HashMap::new(), whole: true };
        if q.words.is_empty() || q.of_sessions() || q.words.len() > 64 {
            return Ok(said);
        }
        // Which of the words are in each chat's name: a bit for each.
        let mut named: HashMap<String, HashMap<String, u64>> = HashMap::new();
        for account in self.all()?.into_iter().filter(|a| id.is_none_or(|id| a.id == id)) {
            let chats = self.db.with(|c| {
                c.prepare("SELECT id, name FROM linked_chats WHERE account = ?1 AND (?2 IS NULL OR id = ?2)")?
                    .query_map(rusqlite::params![account.id, chat], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?;
            named.insert(account.id, chats.into_iter().map(|(chat, name)| (chat, q.bits_in(&fold(&name)))).collect());
        }
        let every = q.bits();
        self.db.reading(|c| {
            // All of them are read in the order they lie in the file: an index would send it from page to page.
            let from = if chat.is_some() { "linked_messages WHERE account = ?1 AND chat = ?2" } else { "linked_messages NOT INDEXED WHERE (?1 IS NULL OR account = ?1) AND ?2 IS NULL" };
            let mut read = c.prepare(&format!("SELECT rowid, account, chat, from_name, text, at FROM {from} AND deleted = 0"))?;
            let mut rows = read.query(rusqlite::params![id, chat])?;
            let (mut found, mut text, mut n): (Vec<(i64, i64)>, String, usize) = (Vec::new(), String::new(), 0);
            while let Some(r) = rows.next()? {
                n += 1;
                if n.is_multiple_of(512) && stopped() {
                    said.whole = false;
                    break;
                }
                let of = |i: usize| r.get_ref(i).and_then(|v| Ok(v.as_str()?));
                fold_into(&mut text, of(4)?);
                let mut have = q.bits_in(&text);
                if have == 0 || q.not.iter().any(|w| text.contains(w.as_str())) {
                    continue;
                }
                let account = of(1)?;
                if have != every {
                    have |= named.get(account).and_then(|chats| chats.get(of(2).ok()?)).copied().unwrap_or(0);
                }
                if have != every {
                    fold_into(&mut text, of(3)?);
                    have |= q.bits_in(&text);
                }
                if have == every {
                    match said.count.get_mut(account) {
                        Some(count) => *count += 1,
                        None => _ = said.count.insert(account.to_string(), 1),
                    }
                    found.push((r.get(5)?, r.get(0)?));
                }
            }
            found.sort_unstable_by(|a, b| b.cmp(a));
            let mut one = c.prepare(&format!("SELECT {}, account FROM linked_messages WHERE rowid = ?1", super::LINE_COLUMNS))?;
            for (_, row) in found.into_iter().take(most) {
                // One taken away since is not shown.
                match one.query_row([row], |r| Ok((r.get::<_, String>("account")?, super::line_row(r)?))) {
                    Ok(line) => said.lines.push(line),
                    Err(rusqlite::Error::QueryReturnedNoRows) => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        })?;
        Ok(said)
    }

    /// Whether opening a chat sends read receipts, for this account.
    pub fn set_send_read(&self, id: &str, on: bool) -> Result<Account> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE linked_accounts SET send_read = ?2 WHERE id = ?1", rusqlite::params![id, on as i64]))?;
        self.events.tell("linked.changed", Some(id), json!({}));
        self.get(id)
    }
}
