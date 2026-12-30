//! Telegram's secret chats as the person has them in Demido (DECISIONS G45). A secret chat lives on one device:
//! one started or accepted here is read here only, never on the person's phone. So Demido never accepts one by
//! itself: someone's request is shown, and the person accepts it here, or on their phone, or declines it.
//!
//! The encryption is `secret.rs`'s; Telegram is asked through the account's connection (`tg.rs`, `secret_*`).
//! Each chat's state is kept in `linked_secret` (sequence numbers, layer, timer, a key change under way), its keys
//! in the vault (`linked.<account>-secret-<chat>`), what was sent in `linked_secret_out` (encrypted, to send again
//! when the other side asks), and what came before its turn in `linked_secret_waiting`. Its messages are lines of
//! the chat `secret:<id>`, like any other chat's. Telegram's news of secret chats is taken one at a time, in its
//! order, by a worker for each account; one lock keeps sending and taking apart.
//!
//! A message's number is a promise: the other side waits for every number, and asks again for one that did not come. So
//! a number is given back only when its message certainly did not go; when nobody knows whether it did, it stays used,
//! and the message is kept to be asked for.

use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::orders::Came;
use super::secret::{self, Action, Check, Group, Key, Layered, Media, Message, Secret, Seq};
use super::sends::Sending;
use super::{Heard, Line, Linked, NewChat};
use crate::{Error, Result, now_ms};

/// The chat a secret chat's lines are kept in.
pub fn chat_of(id: i64) -> String {
    format!("secret:{id}")
}

/// A secret chat's id at Telegram, from its chat in Demido.
pub fn id_of(chat: &str) -> Option<i64> {
    chat.strip_prefix("secret:")?.parse().ok()
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}

fn unb64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

fn keys_name(id: &str, chat: i64) -> String {
    format!("linked.{id}-secret-{chat}")
}

/// Whether the person can write in it now.
fn going(row: &Row) -> Result<()> {
    Err(Error::Invalid(
        match row.state.as_str() {
            "ready" => return Ok(()),
            "asked" => "The other person's phone has not answered yet.",
            "requested" => "Accept the secret chat first.",
            _ => "This secret chat has ended.",
        }
        .into(),
    ))
}

/// Where a secret chat stands, its keys aside.
#[derive(Clone, Debug)]
struct Row {
    id: i64,
    access_hash: String,
    peer: String,
    creator: bool,
    /// `asked` (the person asked; the other's phone has not answered), `requested` (someone asks the person),
    /// `ready`, `closed`, `elsewhere` (accepted on another of the person's devices).
    state: String,
    layer: i32,
    seq: Seq,
    ttl: i32,
    keyed_count: i64,
    keyed_at: i64,
    /// A key change under way: `{ "state": "requested" | "accepting", "exchange": "…" }`; asked again: `resent_to`.
    pfs: Value,
    g_a: Option<String>,
}

/// Its keys, in the vault: the one in use, the other (before or after a change), and the secret halves of a key
/// being agreed.
#[derive(Default, Serialize, Deserialize)]
struct Keys {
    key: Option<String>,
    other: Option<String>,
    a: Option<String>,
    pfs_a: Option<String>,
}

impl Keys {
    fn key(&self) -> Option<Key> {
        self.key.as_deref().and_then(unb64).map(Key::new)
    }
    fn other(&self) -> Option<Key> {
        self.other.as_deref().and_then(unb64).map(Key::new)
    }
}

/// What the person sees of a secret chat, in its chat's `extra`.
fn said_state(row: &Row) -> Value {
    json!({ "secret": { "state": row.state, "peer": row.peer, "ttl": row.ttl, "creator": row.creator } })
}

const ROW: &str = "id, access_hash, peer, creator, state, layer, my_in, my_out, his_in, ttl, keyed_count, keyed_at, pfs, g_a";

fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    let creator: i64 = r.get(3)?;
    Ok(Row {
        id: r.get(0)?,
        access_hash: r.get(1)?,
        peer: r.get(2)?,
        creator: creator != 0,
        state: r.get(4)?,
        layer: r.get::<_, i64>(5)? as i32,
        seq: Seq { creator: creator != 0, my_in: r.get::<_, i64>(6)? as i32, my_out: r.get::<_, i64>(7)? as i32, his_in: r.get::<_, i64>(8)? as i32 },
        ttl: r.get::<_, i64>(9)? as i32,
        keyed_count: r.get(10)?,
        keyed_at: r.get(11)?,
        pfs: r.get::<_, Option<String>>(12)?.and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_else(|| json!({})),
        g_a: r.get(13)?,
    })
}

impl Linked {
    fn telegram_secret(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "telegram" => Ok(()),
            _ => Err(Error::Invalid("Secret chats are Telegram's.".into())),
        }
    }

    fn secret_row(&self, id: &str, chat: i64) -> Result<Row> {
        self.db
            .with(|c| {
                c.query_row(&format!("SELECT {ROW} FROM linked_secret WHERE account = ?1 AND id = ?2"), rusqlite::params![id, chat], row_of)
                    .map(Some)
                    .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
            })?
            .ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))
    }

    fn save_secret_row(&self, id: &str, r: &Row) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "INSERT INTO linked_secret (account, id, access_hash, peer, creator, state, layer, my_in, my_out, his_in, ttl, keyed_count, keyed_at, pfs, g_a, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT (account, id) DO UPDATE SET access_hash = excluded.access_hash, peer = excluded.peer, creator = excluded.creator, state = excluded.state,
                    layer = excluded.layer, my_in = excluded.my_in, my_out = excluded.my_out, his_in = excluded.his_in, ttl = excluded.ttl,
                    keyed_count = excluded.keyed_count, keyed_at = excluded.keyed_at, pfs = excluded.pfs, g_a = excluded.g_a",
                rusqlite::params![
                    id,
                    r.id,
                    r.access_hash,
                    r.peer,
                    r.creator as i64,
                    r.state,
                    r.layer,
                    r.seq.my_in,
                    r.seq.my_out,
                    r.seq.his_in,
                    r.ttl,
                    r.keyed_count,
                    r.keyed_at,
                    r.pfs.to_string(),
                    r.g_a,
                    now_ms()
                ],
            )
        })?;
        Ok(())
    }

    async fn secret_keys(&self, id: &str, chat: i64) -> Result<Keys> {
        Ok(self.vault.read(&keys_name(id, chat)).await?.and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default())
    }

    async fn save_secret_keys(&self, id: &str, chat: i64, keys: &Keys) -> Result<()> {
        let keys = serde_json::to_string(keys).map_err(|e| Error::Other(e.to_string()))?;
        self.vault.keep(&keys_name(id, chat), &keys).await.map(|_| ())
    }

    /// What an account's secret chats' keys are named in the vault.
    pub(super) fn secret_key_names(&self, id: &str) -> Result<Vec<String>> {
        let chats: Vec<i64> = self.db.with(|c| c.prepare("SELECT id FROM linked_secret WHERE account = ?1")?.query_map([id], |r| r.get(0))?.collect())?;
        Ok(chats.into_iter().map(|chat| keys_name(id, chat)).collect())
    }

    /// The chat, kept and told to every window: named as the other person, with where it stands.
    fn tell_secret(&self, id: &str, row: &Row) -> Result<()> {
        let name = self.name_of(id, std::slice::from_ref(&row.peer))?.unwrap_or_else(|| "Someone".into());
        self.heard(id, Heard::Chats(vec![NewChat { id: chat_of(row.id), name, kind: "secret".into(), extra: Some(said_state(row)), ..NewChat::default() }]))
    }

    /// A line of what happened in a secret chat (started, a timer set, a screenshot taken), as Telegram's apps
    /// show one.
    fn secret_said(&self, id: &str, row: &Row, text: String, count: bool) -> Result<()> {
        let line = Line { chat: chat_of(row.id), id: format!("s{}", secret::random_i64()), text, at: now_ms(), extra: Some(json!({ "service": true })), ..Line::default() };
        let name = self.name_of(id, std::slice::from_ref(&row.peer))?.unwrap_or_else(|| "Someone".into());
        self.heard(id, Heard::Said { chat: NewChat { id: chat_of(row.id), name, kind: "secret".into(), weak: true, ..NewChat::default() }, line: Box::new(line), count })
    }

    /// Telegram's group for keys, checked once (the check of a safe prime takes a while), and Telegram's
    /// randomness to mix into this side's secret.
    async fn secret_group(&self, id: &str) -> Result<(Group, Vec<u8>)> {
        let answer = self.ask(id, json!({ "do": "secret_dh" }), Duration::from_secs(30)).await?;
        let random = answer["random"].as_str().and_then(unb64).unwrap_or_default();
        if let (Some(g), Some(p)) = (answer["g"].as_i64(), answer["p"].as_str().and_then(unb64)) {
            let group = tokio::task::spawn_blocking(move || Group::checked(g as i32, &p)).await.map_err(|e| Error::Other(e.to_string()))?.map_err(Error::Invalid)?;
            self.secret_groups.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), group.clone());
            return Ok((group, random));
        }
        let kept = self.secret_groups.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
        kept.map(|g| (g, random)).ok_or_else(|| Error::Net("Telegram gave no numbers for the key.".into()))
    }

    /* ───────── what the person does ───────── */

    /// The person starts a secret chat with someone, by their chat (a person, on Telegram). It begins when their
    /// phone answers; it will be read in Demido only.
    pub async fn secret_start(&self, id: &str, user: &str) -> Result<String> {
        self.telegram_secret(id)?;
        let chat = self.chats(id)?.into_iter().find(|c| c.id == user && c.kind == "direct").ok_or_else(|| Error::Invalid("A secret chat is with a person you have a chat with.".into()))?;
        if chat.extra.as_ref().is_some_and(|e| e["bot"] == true || e["own"] == true) {
            return Err(Error::Invalid("A secret chat is with another person, not a bot or yourself.".into()));
        }
        let _one = self.secret_lock.lock().await;
        let (group, random) = self.secret_group(id).await?;
        let (a, g_a) = group.half(&random);
        let random_id = i64::from(i32::from_le_bytes(secret::random(4).try_into().expect("four")).unsigned_abs() as i32);
        let answer = self.ask(id, json!({ "do": "secret_request", "user": user, "random_id": random_id, "g_a": b64(&g_a) }), Duration::from_secs(30)).await?;
        let c = &answer["chat"];
        let chat_id = c["id"].as_i64().ok_or_else(|| Error::Net("Telegram gave the secret chat no id.".into()))?;
        let row = Row {
            id: chat_id,
            access_hash: c["access_hash"].as_str().unwrap_or("0").into(),
            peer: user.into(),
            creator: true,
            state: "asked".into(),
            layer: 46,
            seq: Seq { creator: true, ..Seq::default() },
            ttl: 0,
            keyed_count: 0,
            keyed_at: now_ms(),
            pfs: json!({}),
            g_a: None,
        };
        // Without this side's secret the chat could never start: it is taken back then.
        if let Err(e) = self.save_secret_keys(id, chat_id, &Keys { a: Some(b64(&a)), ..Keys::default() }).await {
            let _ = self.ask(id, json!({ "do": "secret_discard", "chat": chat_id, "delete": true }), Duration::from_secs(30)).await;
            return Err(e);
        }
        self.save_secret_row(id, &row)?;
        self.tell_secret(id, &row)?;
        self.secret_said(id, &row, format!("You asked {} for a secret chat. It starts when their phone answers, and it is read in Demido only.", chat.name), false)?;
        self.events.append("linked.secret", Some(id), json!({ "started": true }))?;
        Ok(chat_of(chat_id))
    }

    /// The person accepts someone's request, here: the chat will be read in Demido only.
    pub async fn secret_accept(&self, id: &str, chat: &str) -> Result<()> {
        self.telegram_secret(id)?;
        let chat_id = id_of(chat).ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))?;
        let _one = self.secret_lock.lock().await;
        let mut row = self.secret_row(id, chat_id)?;
        if row.state != "requested" {
            return Err(Error::Invalid("This secret chat is not waiting for your answer.".into()));
        }
        let g_a = row.g_a.as_deref().and_then(unb64).ok_or_else(|| Error::Other("the request's half of the key is missing".into()))?;
        let (group, random) = self.secret_group(id).await?;
        let (b, g_b) = group.half(&random);
        let key = group.key(&b, &g_a).map_err(Error::Invalid)?;
        // Kept before Telegram is told: from then on the chat is here only, and nothing else opens it. If the answer never
        // comes, Telegram's news that it started, with this key's mark, says that it is this one (`secret_chat_news`).
        self.save_secret_keys(id, chat_id, &Keys { key: Some(b64(&key.bytes)), ..Keys::default() }).await?;
        let answer =
            self.ask(id, json!({ "do": "secret_accept", "chat": chat_id, "access_hash": row.access_hash, "g_b": b64(&g_b), "fingerprint": key.id.to_string() }), Duration::from_secs(30)).await?;
        if answer["chat"]["kind"] != "ready" {
            return Err(Error::Net("Telegram did not start the secret chat; it may have been accepted on another device, or cancelled.".into()));
        }
        self.secret_accepted(id, &mut row).await
    }

    /// The chat someone asked for is accepted here: it starts.
    async fn secret_accepted(&self, id: &str, row: &mut Row) -> Result<()> {
        row.state = "ready".into();
        row.g_a = None;
        row.keyed_at = now_ms();
        self.save_secret_row(id, row)?;
        self.tell_secret(id, row)?;
        self.secret_said(id, row, "You accepted the secret chat here: it is read in Demido only.".into(), false)?;
        self.events.append("linked.secret", Some(id), json!({ "accepted": true }))?;
        self.secret_layer_said(id, row).await;
        Ok(())
    }

    /// Tells the other side which layer Demido reads, when a chat starts. One that cannot be told now learns it from
    /// the first message.
    async fn secret_layer_said(&self, id: &str, row: &mut Row) {
        if let Err(e) = self.secret_send_action(id, row, Action::Layer(secret::LAYER)).await {
            tracing::info!("a secret chat's layer was not said yet: {e}");
        }
    }

    /// The person declines a request, or ends a secret chat, at Telegram and on both sides; with `delete`, its
    /// messages go too.
    pub async fn secret_close(&self, id: &str, chat: &str, delete: bool) -> Result<()> {
        self.telegram_secret(id)?;
        let chat_id = id_of(chat).ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))?;
        let _one = self.secret_lock.lock().await;
        let mut row = self.secret_row(id, chat_id)?;
        self.ask(id, json!({ "do": "secret_discard", "chat": chat_id, "delete": delete }), Duration::from_secs(30)).await?;
        let was = row.state.clone();
        row.state = "closed".into();
        self.save_secret_row(id, &row)?;
        self.secret_forget(id, &row, delete).await?;
        self.secret_said(id, &row, if was == "requested" { "You declined the secret chat.".into() } else { "You ended the secret chat.".into() }, false)?;
        Ok(())
    }

    /// A message in a secret chat, as the person wrote it: words, perhaps answering one, perhaps with a file.
    pub async fn secret_send(&self, id: &str, chat: &str, out: super::more::Outgoing) -> Result<Line> {
        self.telegram_secret(id)?;
        let chat_id = id_of(chat).ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))?;
        if out.sticker.is_some() || out.poll.is_some() || out.contact.is_some() || out.again.is_some() || out.gif.is_some() {
            return Err(Error::Invalid("A secret chat takes words and files from Demido.".into()));
        }
        if !out.more.is_empty() {
            return Err(Error::Invalid("In a secret chat each file is a message of its own.".into()));
        }
        let text = out.text.trim().to_string();
        if text.is_empty() && out.file.is_none() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        let row = self.secret_row(id, chat_id)?;
        going(&row)?;
        // Read here, where the keyring may take its time: `what` below finds them read.
        self.secret_keys(id, chat_id).await?;
        let (_, me) = self.with_me(id)?;
        // A file is sealed with a key of its own, which goes in the message.
        let mut sealed = None;
        if let Some(f) = &out.file {
            let path = self.folder(id).join("outbox").join(super::more::safe(&f.upload));
            if !path.is_file() {
                return Err(Error::Invalid("The file is not here any more: add it again.".into()));
            }
            super::photo::ready(&path, &f.kind).await?;
            let bytes = tokio::fs::read(&path).await?;
            let size = bytes.len();
            let (data, key, iv) = tokio::task::spawn_blocking(move || secret::encrypt_file(&bytes)).await.map_err(|e| Error::Other(e.to_string()))?;
            let sealed_path = self.folder(id).join("outbox").join(format!("{}.sealed", uuid::Uuid::new_v4().simple()));
            tokio::fs::write(&sealed_path, &data).await?;
            let waveform = f.waveform.as_deref().and_then(unb64).map(|w| super::tg::waveform_in(&w));
            let thumb = f.thumb.as_deref().and_then(unb64).filter(|t| t.len() <= 30_000).unwrap_or_default();
            let kind = match f.kind.as_str() {
                "image" | "video" | "gif" | "voice" | "audio" => f.kind.clone(),
                _ => "document".into(),
            };
            let media = secret::File {
                kind,
                mime: f.mime.clone().unwrap_or_else(|| "application/octet-stream".into()),
                name: f.name.clone(),
                size: size as i64,
                key: key.to_vec(),
                iv: iv.to_vec(),
                thumb,
                w: f.width.unwrap_or(0) as i32,
                h: f.height.unwrap_or(0) as i32,
                seconds: f.seconds.unwrap_or(0) as i32,
                waveform,
                emoji: None,
                caption: String::new(),
            };
            sealed = Some(Sealed { note: json!({ "path": sealed_path, "fingerprint": secret::file_fingerprint(&key, &iv), "key": b64(&key), "iv": b64(&iv) }), media, from: path });
        }
        let reply_to = out.quote.as_deref().and_then(|q| q.parse::<i64>().ok());
        let draft = Line {
            chat: chat.into(),
            from_id: me,
            mine: true,
            text: text.clone(),
            at: now_ms(),
            quote: reply_to.map(|r| json!({ "id": r.to_string() })),
            media: sealed.as_ref().map(|s| file_json(&s.media)),
            state: Some("sent".into()),
            extra: (row.ttl > 0).then(|| json!({ "ttl": row.ttl })),
            ..Line::default()
        };
        let what_file = match &sealed {
            Some(s) => Some(super::files::digest(&s.from).await?),
            None => None,
        };
        let body = json!([text, out.quote, out.file.as_ref().map(|f| (&f.kind, &f.name)), what_file]).to_string();
        let within = Duration::from_secs(if sealed.is_some() { 300 } else { 60 });
        let here = sealed.as_ref().map(|s| s.note.clone());
        let what = {
            let (id, sealed) = (id.to_string(), sealed.as_ref().map(|s| (s.note.clone(), s.media.clone())));
            move |me: &Linked, claim: &super::sends::Claim| {
                let random_id: i64 = claim.sid.parse().map_err(|_| Error::Other("a secret message has no number".into()))?;
                let mut row = me.secret_row(&id, chat_id)?;
                going(&row)?;
                // The first try may have arrived: the very same bytes go again, which the other side takes once.
                let (data, file) = if claim.again.is_some() {
                    let data: Option<Vec<u8>> = me.db.with(|c| {
                        c.query_row("SELECT data FROM linked_secret_out WHERE account = ?1 AND chat = ?2 AND random_id = ?3", rusqlite::params![id, chat_id, claim.sid], |r| r.get(0))
                            .map(Some)
                            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
                    })?;
                    let data = data.ok_or_else(|| Error::Invalid("It is too long ago to send this message again. Write it anew if it did not arrive.".into()))?;
                    let file = claim.note.clone();
                    if file.as_ref().and_then(|f| f["path"].as_str()).is_some_and(|p| !std::path::Path::new(p).is_file()) {
                        return Err(Error::Invalid("The file is not here any more. Write the message anew if it did not arrive.".into()));
                    }
                    (data, file)
                } else {
                    let (note, media) = sealed.unzip();
                    if let Some(note) = &note {
                        me.note_send(&id, claim, note)?;
                    }
                    let message = Message { random_id, ttl: row.ttl, text, media: media.map(Media::File), reply_to, silent: out.silent, ..Message::default() };
                    let keys: Keys = me.vault.get(&keys_name(&id, chat_id))?.and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default();
                    (me.secret_number(&id, &mut row, &keys, Secret::Message(Box::new(message)))?.1, note)
                };
                let mut what = json!({ "do": "secret_send", "chat": chat_id, "access_hash": row.access_hash, "random_id": claim.sid, "data": b64(&data), "service": false, "silent": out.silent });
                if let Some(file) = file {
                    what["file"] = json!({ "path": file["path"], "fingerprint": file["fingerprint"] });
                }
                Ok(what)
            }
        };
        let keep = {
            let (account, to, line, kind) = (id.to_string(), chat.to_string(), draft.clone(), out.file.as_ref().map(|f| f.kind.clone()));
            move |me: &Linked, claim: &super::sends::Claim, answer: &Value| {
                let mut line = Line { id: claim.sid.clone(), at: answer["date"].as_i64().map_or(line.at, |d| d * 1000), ..line };
                let note = if claim.again.is_some() { claim.note.clone() } else { sealed.as_ref().map(|s| s.note.clone()) };
                if let Some(note) = &note {
                    line.raw = Some(json!({ "secret": { "file": answer["file"], "key": note["key"], "iv": note["iv"] } }).to_string());
                }
                me.keep_line(&account, &line)?;
                // What was sent is kept as its file: it need not be fetched back and decrypted.
                if let Some(s) = &sealed {
                    me.keep_sent_file(&account, &to, &line.id, &s.from, &s.media.mime)?;
                }
                if let Some(path) = note.as_ref().and_then(|n| n["path"].as_str()) {
                    let _ = std::fs::remove_file(path);
                }
                me.touch(&account, &to, &line, false)?;
                me.events.append("linked.sent", Some(&account), json!({ "chat": "secret", "characters": line.text.chars().count(), "file": kind }))?;
                Ok((to, line.id))
            }
        };
        let undo = {
            let id = id.to_string();
            move |me: &Linked, claim: &super::sends::Claim| {
                let mut row = me.secret_row(&id, chat_id)?;
                me.secret_unnumber(&id, &mut row, &claim.sid)
            }
        };
        let sending = Sending {
            chat: chat.into(),
            key: out.key.clone(),
            body,
            within,
            draft: Some(draft),
            what: Box::new(what),
            keep: Box::new(keep),
            undo: Some(Box::new(undo)),
            secret: true,
            in_turn: false,
            shown: true,
        };
        let went = self.send_once(id, sending).await;
        // A sealed copy is needed again only for a message that may have arrived (its note names it).
        if let Some(path) = here.as_ref().and_then(|n| n["path"].as_str())
            && !matches!(went, Err(Error::Unsure(_)))
        {
            let _ = tokio::fs::remove_file(path).await;
        }
        let (_, msg) = went?;
        // The message is sent, whatever becomes of a new key.
        {
            let _one = self.secret_lock.lock().await;
            let mut row = self.secret_row(id, chat_id)?;
            if let Err(e) = self.secret_maybe_rekey(id, &mut row).await {
                tracing::warn!("a secret chat's new key was not asked for yet: {e}");
            }
        }
        self.one(id, chat, &msg)
    }

    /// The person opened a secret chat: Telegram is told it was read; what disappears starts its time; the other
    /// side is told which of its disappearing messages were seen.
    ///
    /// Where the account sends no read receipts, neither is told; what disappears starts its time all the same.
    pub async fn secret_read(&self, id: &str, chat: &str) -> Result<()> {
        let Some(chat_id) = id_of(chat) else { return Ok(()) };
        let tells = self.get(id)?.send_read;
        let _one = self.secret_lock.lock().await;
        let mut row = self.secret_row(id, chat_id)?;
        let lines = self.kept(id, chat, None)?;
        let now = now_ms();
        let mut seen = Vec::new();
        for l in lines.iter().filter(|l| !l.mine) {
            if let Some(ttl) = l.extra.as_ref().and_then(|e| e["ttl"].as_i64()).filter(|t| *t > 0)
                && l.extra.as_ref().is_none_or(|e| e["expires"].is_null())
            {
                self.secret_expires(id, chat, &l.id, now + ttl * 1000)?;
                if let Ok(r) = l.id.parse::<i64>() {
                    seen.push(r);
                }
            }
        }
        if row.state != "ready" || !tells {
            return Ok(());
        }
        if let Some(newest) = lines.iter().rev().find(|l| !l.mine) {
            self.ask(id, json!({ "do": "secret_read", "chat": chat_id, "access_hash": row.access_hash, "max_date": newest.at / 1000 }), Duration::from_secs(30)).await?;
        }
        if !seen.is_empty() {
            self.secret_send_action(id, &mut row, Action::Read(seen)).await?;
        }
        Ok(())
    }

    /// The person is typing in a secret chat, or stopped.
    pub async fn secret_typing(&self, id: &str, chat: &str, state: &str) -> Result<()> {
        let Some(chat_id) = id_of(chat) else { return Ok(()) };
        let row = self.secret_row(id, chat_id)?;
        if row.state != "ready" {
            return Ok(());
        }
        self.ask(id, json!({ "do": "secret_typing", "chat": chat_id, "access_hash": row.access_hash, "state": state }), Duration::from_secs(15)).await.map(|_| ())
    }

    /// Messages deleted on both sides.
    pub async fn secret_delete(&self, id: &str, chat: &str, msgs: &[String]) -> Result<()> {
        let chat_id = id_of(chat).ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))?;
        let _one = self.secret_lock.lock().await;
        let mut row = self.secret_row(id, chat_id)?;
        let ids: Vec<i64> = msgs.iter().filter_map(|m| m.parse().ok()).collect();
        if row.state == "ready" && !ids.is_empty() {
            self.secret_send_action(id, &mut row, Action::Delete(ids)).await?;
        }
        self.secret_drop_lines(id, chat, msgs)
    }

    /// How long messages last once seen, from now on, for both sides (0: forever).
    pub async fn secret_timer(&self, id: &str, chat: &str, seconds: i32) -> Result<()> {
        let chat_id = id_of(chat).ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))?;
        if !(0..=7 * 24 * 3600).contains(&seconds) {
            return Err(Error::Invalid("A timer is a week at most.".into()));
        }
        let _one = self.secret_lock.lock().await;
        let mut row = self.secret_row(id, chat_id)?;
        if row.state != "ready" {
            return Err(Error::Invalid("This secret chat is not going now.".into()));
        }
        self.secret_send_action(id, &mut row, Action::Ttl(seconds)).await?;
        row.ttl = seconds;
        self.save_secret_row(id, &row)?;
        self.tell_secret(id, &row)?;
        self.secret_said(
            id,
            &row,
            if seconds == 0 { "You turned off disappearing messages.".into() } else { format!("You set messages to disappear {} after they are seen.", lasting(seconds)) },
            false,
        )
    }

    /// A secret chat's file: fetched from Telegram, encrypted as it is kept there, and decrypted here.
    pub(super) async fn secret_file(&self, id: &str, line: &Line, path: &std::path::Path) -> Result<()> {
        let raw: Value = line.raw.as_deref().and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
        let s = &raw["secret"];
        let (key, iv) = (s["key"].as_str().and_then(unb64), s["iv"].as_str().and_then(unb64));
        let (Some(key), Some(iv)) = (key, iv) else { return Err(Error::NotFound("Demido kept no way to open this file.".into())) };
        let f = &s["file"];
        if f["fingerprint"].as_i64().is_some_and(|fp| fp as i32 != secret::file_fingerprint(&key, &iv)) {
            return Err(Error::Invalid("This file's key does not check out; it was not opened.".into()));
        }
        let size = line.media.as_ref().and_then(|m| m["size"].as_u64()).unwrap_or(0) as usize;
        let sealed = path.with_extension("sealed");
        self.ask(id, json!({ "do": "secret_file", "id": f["id"], "access_hash": f["access_hash"], "dc": f["dc"], "size": f["size"], "path": sealed }), Duration::from_secs(300)).await?;
        let mut data = tokio::fs::read(&sealed).await?;
        let _ = tokio::fs::remove_file(&sealed).await;
        let size = if size > 0 { size } else { data.len() };
        secret::decrypt_file(&mut data, &key, &iv, size).map_err(Error::Invalid)?;
        tokio::fs::write(path, data).await?;
        Ok(())
    }

    /* ───────── sending ───────── */

    /// A message of the secret layer numbered, encrypted, and kept to send again if the other side asks: before it goes, so
    /// that the numbers hold if Demido stops halfway. Answers its random id, and its bytes.
    fn secret_number(&self, id: &str, row: &mut Row, keys: &Keys, message: Secret) -> Result<(String, Vec<u8>)> {
        let key = keys.key().ok_or_else(|| Error::Other("the secret chat has no key".into()))?;
        let mut seq = row.seq;
        let (in_seq, out_seq) = seq.next_out();
        let service = matches!(message, Secret::Service { .. });
        let random_id = match &message {
            Secret::Message(m) => m.random_id,
            Secret::Service { random_id, .. } => *random_id,
        }
        .to_string();
        let layered = Layered { layer: secret::layer_with(row.layer), in_seq, out_seq, message };
        let data = secret::encrypt(&key, row.creator, &layered.to_bytes());
        self.db.with(|c| {
            let all = c.unchecked_transaction()?;
            all.execute(
                "INSERT OR REPLACE INTO linked_secret_out (account, chat, out_seq, random_id, data, service) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![id, row.id, out_seq, random_id, data, service as i64],
            )?;
            // The last hundred are enough to send again.
            all.execute("DELETE FROM linked_secret_out WHERE account = ?1 AND chat = ?2 AND out_seq < ?3", rusqlite::params![id, row.id, out_seq - 200])?;
            all.execute("UPDATE linked_secret SET my_out = ?3, keyed_count = ?4 WHERE account = ?1 AND id = ?2", rusqlite::params![id, row.id, seq.my_out, row.keyed_count + 1])?;
            all.commit()
        })?;
        row.seq = seq;
        row.keyed_count += 1;
        Ok((random_id, data))
    }

    /// A message that certainly did not go gives its number back, for the next one. Only the last can: the lock is held
    /// from its numbering to here.
    fn secret_unnumber(&self, id: &str, row: &mut Row, random_id: &str) -> Result<()> {
        let undone = self.db.with(|c| {
            let all = c.unchecked_transaction()?;
            let last: Option<i64> = all
                .query_row("SELECT out_seq FROM linked_secret_out WHERE account = ?1 AND chat = ?2 AND random_id = ?3", rusqlite::params![id, row.id, random_id], |r| r.get(0))
                .map(Some)
                .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?;
            if last.is_none_or(|out_seq| out_seq / 2 + 1 != i64::from(row.seq.my_out)) {
                return Ok(false);
            }
            all.execute("DELETE FROM linked_secret_out WHERE account = ?1 AND chat = ?2 AND random_id = ?3", rusqlite::params![id, row.id, random_id])?;
            all.execute("UPDATE linked_secret SET my_out = ?3, keyed_count = ?4 WHERE account = ?1 AND id = ?2", rusqlite::params![id, row.id, row.seq.my_out - 1, (row.keyed_count - 1).max(0)])?;
            all.commit()?;
            Ok(true)
        })?;
        if undone {
            row.seq.my_out -= 1;
            row.keyed_count = (row.keyed_count - 1).max(0);
        }
        Ok(())
    }

    /// Something of the secret layer that is not a message (a timer, a deletion, a key). When it is not known whether it
    /// went it counts as sent: its number is used, so the other side asks for it if it did not come.
    async fn secret_send_action(&self, id: &str, row: &mut Row, action: Action) -> Result<()> {
        let keys = self.secret_keys(id, row.id).await?;
        let (random_id, data) = self.secret_number(id, row, &keys, Secret::Service { random_id: secret::random_i64(), action })?;
        let what = json!({ "do": "secret_send", "chat": row.id, "access_hash": row.access_hash, "random_id": random_id, "data": b64(&data), "service": true });
        let e = match self.place(id, what, Duration::from_secs(60)).await {
            Ok(Came::Answered(Ok(_)) | Came::Answered(Err(Error::Unsure(_))) | Came::Unknown | Came::Late(_)) => return Ok(()),
            Ok(Came::NotDone) => self.not_done(id),
            Ok(Came::Answered(Err(e))) | Err(e) => e,
        };
        self.secret_unnumber(id, row, &random_id)?;
        Err(e)
    }

    /// After a hundred messages, or a week, a new key is agreed, as Telegram's apps do (perfect forward secrecy).
    async fn secret_maybe_rekey(&self, id: &str, row: &mut Row) -> Result<()> {
        let due = row.keyed_count >= secret::REKEY_AFTER || now_ms() - row.keyed_at > secret::REKEY_WEEK_MS;
        if !due || row.pfs["state"].as_str().is_some_and(|s| !s.is_empty()) || row.state != "ready" {
            return Ok(());
        }
        let (group, random) = self.secret_group(id).await?;
        let (a, g_a) = group.half(&random);
        let exchange = secret::random_i64();
        let mut keys = self.secret_keys(id, row.id).await?;
        keys.pfs_a = Some(b64(&a));
        // The key before the last change is no longer needed: the other side has moved on.
        keys.other = None;
        self.save_secret_keys(id, row.id, &keys).await?;
        row.pfs = json!({ "state": "requested", "exchange": exchange.to_string() });
        self.save_secret_row(id, row)?;
        let went = self.secret_send_action(id, row, Action::RequestKey { exchange, g_a }).await;
        if went.is_err() {
            // Not asked for: it is tried again with the next message, not waited for.
            row.pfs = json!({});
            self.save_secret_row(id, row)?;
        }
        went
    }

    /* ───────── what Telegram tells ───────── */

    /// Telegram's news of a secret chat, for the account's worker, in its order.
    pub(super) fn secret_queued(self: &std::sync::Arc<Self>, id: &str, news: Value) {
        let mut queues = self.secret_queues.lock().unwrap_or_else(|e| e.into_inner());
        let queue = queues.entry(id.to_string()).or_insert_with(|| {
            let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
            let (me, id) = (self.clone(), id.to_string());
            tokio::spawn(async move {
                let mut sweep = tokio::time::interval(Duration::from_secs(5));
                loop {
                    tokio::select! {
                        news = rx.recv() => match news {
                            Some(news) => me.secret_news(&id, news).await,
                            None => break,
                        },
                        _ = sweep.tick() => { let _ = me.secret_sweep(&id); }
                    }
                }
            });
            tx
        });
        let _ = queue.send(news);
    }

    /// One piece of a secret chat's news, taken in for certain: Telegram keeps an encrypted message only until it is told
    /// that it was taken. While the keyring does not give the chat's keys, it is tried again, and those after it wait.
    async fn secret_news(&self, id: &str, news: Value) {
        let mut tries = 0;
        while let Err(e) = self.secret_on(id, news.clone()).await {
            tracing::warn!("a secret chat's news was not taken: {e}");
            tries += 1;
            let pause = match e {
                Error::Keyring(_) | Error::Locked(_) => Duration::from_secs(60),
                Error::Db(_) if tries < 10 => Duration::from_secs(5),
                // A chat that starts needs an answer of Telegram's for its key, and is told of once.
                Error::TooFast { wait, .. } if news["chat"].is_object() => wait.max(Duration::from_secs(5)),
                Error::Net(_) if tries < 10 && news["chat"].is_object() => Duration::from_secs(30),
                _ => return,
            };
            tokio::select! {
                _ = tokio::time::sleep(pause) => {}
                _ = self.vault.until_unlocked(), if matches!(e, Error::Locked(_)) => {}
            }
            if self.get(id).is_err() {
                return;
            }
        }
    }

    async fn secret_on(&self, id: &str, news: Value) -> Result<()> {
        if news["position"].is_object() {
            return self.keep_position(id, &news["position"]);
        }
        let _one = self.secret_lock.lock().await;
        let (_, me) = self.with_me(id)?;
        if news["chat"].is_object() {
            return self.secret_chat_news(id, &me, &news["chat"]).await;
        }
        if news["message"].is_object() {
            let went = self.secret_message(id, &news["message"]).await;
            if matches!(went, Err(Error::Keyring(_) | Error::Locked(_) | Error::Db(_))) {
                return went;
            }
            // Telegram is told the news was taken, so that it is not given again.
            if let Some(qts) = news["qts"].as_i64() {
                let _ = self.ask(id, json!({ "do": "secret_ack", "qts": qts }), Duration::from_secs(30)).await;
            }
            return went;
        }
        if let Some(chat) = news["typing"].as_i64() {
            let row = self.secret_row(id, chat)?;
            return self.heard(id, Heard::Typing { chat: chat_of(chat), from_id: row.peer, state: "typing".into() });
        }
        if let Some(chat) = news["read"].as_i64() {
            let max = news["max_date"].as_i64().unwrap_or(0) * 1000;
            let chat_name = chat_of(chat);
            let now = now_ms();
            let mine: Vec<Line> = self.kept(id, &chat_name, None)?.into_iter().filter(|l| l.mine && l.at <= max).collect();
            let ids: Vec<String> = mine.iter().filter(|l| l.state.as_deref() != Some("read")).map(|l| l.id.clone()).collect();
            for l in &mine {
                if let Some(ttl) = l.extra.as_ref().and_then(|e| e["ttl"].as_i64()).filter(|t| *t > 0)
                    && l.extra.as_ref().is_none_or(|e| e["expires"].is_null())
                {
                    self.secret_expires(id, &chat_name, &l.id, now + ttl * 1000)?;
                }
            }
            if !ids.is_empty() {
                self.heard(id, Heard::Receipt { chat: chat_name, ids, state: "read".into(), who: None, at: None })?;
            }
        }
        Ok(())
    }

    async fn secret_chat_news(&self, id: &str, me: &str, c: &Value) -> Result<()> {
        let Some(chat_id) = c["id"].as_i64() else { return Ok(()) };
        let kept = self.secret_row(id, chat_id).ok();
        match c["kind"].as_str().unwrap_or_default() {
            // Someone asks the person for a secret chat: shown, never accepted by Demido on its own.
            "requested" => {
                let admin = c["admin"].as_str().unwrap_or_default().to_string();
                if kept.is_some() || admin == me {
                    return Ok(());
                }
                let row = Row {
                    id: chat_id,
                    access_hash: c["access_hash"].as_str().unwrap_or("0").into(),
                    peer: admin,
                    creator: false,
                    state: "requested".into(),
                    layer: 46,
                    seq: Seq::default(),
                    ttl: 0,
                    keyed_count: 0,
                    keyed_at: now_ms(),
                    pfs: json!({}),
                    g_a: c["g_a"].as_str().map(str::to_string),
                };
                self.save_secret_row(id, &row)?;
                self.tell_secret(id, &row)?;
                let name = self.name_of(id, std::slice::from_ref(&row.peer))?.unwrap_or_else(|| "Someone".into());
                self.secret_said(
                    id,
                    &row,
                    format!("{name} asks for a secret chat. Accepted here, it is read in Demido only, not on your phone; accepted on your phone, it is read there only."),
                    true,
                )?;
            }
            "waiting" => {
                if let Some(mut row) = kept {
                    row.access_hash = c["access_hash"].as_str().unwrap_or(&row.access_hash).to_string();
                    self.save_secret_row(id, &row)?;
                }
            }
            "ready" => {
                let Some(mut row) = kept else { return Ok(()) };
                match row.state.as_str() {
                    // The other phone answered the person's request: the key, from this side's secret.
                    "asked" => {
                        let mut keys = self.secret_keys(id, chat_id).await?;
                        let a = keys.a.as_deref().and_then(unb64).ok_or_else(|| Error::Other("this side's secret is missing".into()))?;
                        let g_b = c["g_a_or_b"].as_str().and_then(unb64).unwrap_or_default();
                        let cached = self.secret_groups.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
                        let group = match cached {
                            Some(g) => g,
                            None => self.secret_group(id).await?.0,
                        };
                        let key = group.key(&a, &g_b).map_err(Error::Invalid)?;
                        if c["fingerprint"].as_str() != Some(key.id.to_string().as_str()) {
                            row.state = "closed".into();
                            self.save_secret_row(id, &row)?;
                            let _ = self.ask(id, json!({ "do": "secret_discard", "chat": chat_id, "delete": false }), Duration::from_secs(30)).await;
                            return self.secret_said(id, &row, "The secret chat's keys did not agree, so it was ended.".into(), true);
                        }
                        keys.key = Some(b64(&key.bytes));
                        keys.a = None;
                        self.save_secret_keys(id, chat_id, &keys).await?;
                        row.state = "ready".into();
                        row.keyed_at = now_ms();
                        row.access_hash = c["access_hash"].as_str().unwrap_or(&row.access_hash).to_string();
                        self.save_secret_row(id, &row)?;
                        self.tell_secret(id, &row)?;
                        self.secret_said(id, &row, "The secret chat started. It is read in Demido only.".into(), true)?;
                        self.secret_layer_said(id, &mut row).await;
                    }
                    // Accepted here, though the answer to it never came: the key Demido made is the chat's.
                    "requested" if self.secret_keys(id, chat_id).await?.key().is_some_and(|k| c["fingerprint"].as_str() == Some(k.id.to_string().as_str())) => {
                        row.access_hash = c["access_hash"].as_str().unwrap_or(&row.access_hash).to_string();
                        self.secret_accepted(id, &mut row).await?;
                    }
                    // Accepted on another of the person's devices: read there, not here.
                    "requested" => {
                        row.state = "elsewhere".into();
                        row.g_a = None;
                        self.save_secret_row(id, &row)?;
                        self.tell_secret(id, &row)?;
                        self.secret_said(id, &row, "Accepted on another of your devices: the secret chat is read there only.".into(), false)?;
                    }
                    _ => {}
                }
            }
            "discarded" => {
                let Some(mut row) = kept else { return Ok(()) };
                if row.state == "closed" {
                    return Ok(());
                }
                row.state = "closed".into();
                self.save_secret_row(id, &row)?;
                self.secret_forget(id, &row, c["history_deleted"] == true).await?;
                self.secret_said(id, &row, "The secret chat ended.".into(), false)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// An encrypted message: decrypted, taken in its order (or kept until those before it come), and done.
    async fn secret_message(&self, id: &str, m: &Value) -> Result<()> {
        let Some(chat_id) = m["chat"].as_i64() else { return Ok(()) };
        let mut row = self.secret_row(id, chat_id)?;
        if row.state != "ready" {
            return Ok(());
        }
        let keys = self.secret_keys(id, chat_id).await?;
        let held: Vec<Key> = [keys.key(), keys.other()].into_iter().flatten().collect();
        let bytes = m["bytes"].as_str().and_then(unb64).unwrap_or_default();
        let (_, payload) = secret::decrypt(&held.iter().collect::<Vec<_>>(), row.creator, &bytes).map_err(Error::Invalid)?;
        let layered = Layered::from_bytes(&payload).map_err(Error::Invalid)?;
        if layered.layer > row.layer {
            row.layer = layered.layer;
        }
        // Asked to send again: done at once, before its own turn, as TDLib does.
        if let Secret::Service { action: Action::Resend { from, to }, .. } = &layered.message {
            self.secret_resend(id, &row, *from, *to).await?;
        }
        let date = m["date"].as_i64().unwrap_or(0) * 1000;
        match row.seq.check(layered.in_seq, layered.out_seq) {
            // Taken before; one that waited for it may not be, when Demido stopped in between.
            Check::Old => self.secret_after_gap(id, &mut row).await?,
            Check::Bad(why) => tracing::warn!("A secret message was dropped: {why}."),
            Check::Gap => {
                // Kept until those before it come; they are asked for once.
                let waiting = json!({ "payload": b64(&payload), "date": date, "file": m["file"] }).to_string();
                self.db.with(|c| {
                    c.execute(
                        "INSERT OR REPLACE INTO linked_secret_waiting (account, chat, out_seq, data) VALUES (?1, ?2, ?3, ?4)",
                        rusqlite::params![id, chat_id, layered.out_seq, waiting.into_bytes()],
                    )
                })?;
                let (from, to) = row.seq.resend_range(layered.out_seq);
                if row.pfs["resent_to"].as_i64().is_none_or(|r| r < i64::from(to)) {
                    row.pfs["resent_to"] = json!(to);
                    self.save_secret_row(id, &row)?;
                    if let Err(e) = self.secret_send_action(id, &mut row, Action::Resend { from, to }).await {
                        // Not asked for: the next message that comes asks for them.
                        tracing::warn!("the messages missing in a secret chat were not asked for yet: {e}");
                        if let Some(pfs) = row.pfs.as_object_mut() {
                            pfs.remove("resent_to");
                        }
                    }
                }
            }
            Check::Next => {
                self.secret_next(id, &mut row, layered, date, &m["file"]).await?;
                self.secret_after_gap(id, &mut row).await?;
            }
        }
        self.save_secret_row(id, &row)
    }

    /// The message whose turn it is: counted once it is kept or done, never before. Where the database or the keyring did
    /// not take it now, it is the next one still, and comes again.
    async fn secret_next(&self, id: &str, row: &mut Row, layered: Layered, date: i64, file: &Value) -> Result<()> {
        match self.secret_take(id, row, layered.message, date, file).await {
            Err(e @ (Error::Db(_) | Error::Keyring(_) | Error::Locked(_))) => return Err(e),
            Err(e) => tracing::warn!("what a secret message asked for could not be done: {e}"),
            Ok(()) => {}
        }
        row.seq.took(layered.in_seq, layered.out_seq);
        self.save_secret_row(id, row)?;
        self.secret_counted(id, row)
    }

    /// The other side says how many of this side's messages it took: one whose fate was not known, and is among them,
    /// arrived.
    fn secret_counted(&self, id: &str, row: &Row) -> Result<()> {
        let arrived: Vec<String> = self.db.with(|c| {
            c.prepare(
                "SELECT s.sid FROM linked_sends s JOIN linked_secret_out o ON o.account = s.account AND o.random_id = s.sid
                 WHERE s.account = ?1 AND s.chat = ?2 AND s.state = 'unknown' AND o.chat = ?3 AND o.out_seq / 2 < ?4",
            )?
            .query_map(rusqlite::params![id, chat_of(row.id), row.id, row.seq.his_in], |r| r.get(0))?
            .collect()
        })?;
        self.settled_by_receipt(id, &arrived)
    }

    /// What came before its turn, taken now that those before it are here.
    async fn secret_after_gap(&self, id: &str, row: &mut Row) -> Result<()> {
        loop {
            let next: Option<(i64, Vec<u8>)> = self.db.with(|c| {
                c.query_row("SELECT out_seq, data FROM linked_secret_waiting WHERE account = ?1 AND chat = ?2 ORDER BY out_seq LIMIT 1", rusqlite::params![id, row.id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map(Some)
                    .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
            })?;
            let Some((out_seq, data)) = next else { return Ok(()) };
            let waiting: Value = serde_json::from_slice(&data).unwrap_or_default();
            let layered = waiting["payload"].as_str().and_then(unb64).and_then(|p| Layered::from_bytes(&p).ok());
            let Some(layered) = layered else {
                self.db.with(|c| c.execute("DELETE FROM linked_secret_waiting WHERE account = ?1 AND chat = ?2 AND out_seq = ?3", rusqlite::params![id, row.id, out_seq]))?;
                continue;
            };
            match row.seq.check(layered.in_seq, layered.out_seq) {
                Check::Gap => return Ok(()),
                check => {
                    if check == Check::Next {
                        self.secret_next(id, row, layered, waiting["date"].as_i64().unwrap_or(0), &waiting["file"]).await?;
                    }
                    self.db.with(|c| c.execute("DELETE FROM linked_secret_waiting WHERE account = ?1 AND chat = ?2 AND out_seq = ?3", rusqlite::params![id, row.id, out_seq]))?;
                }
            }
        }
    }

    /// The other side's messages again, as it asked, by their places among this side's.
    async fn secret_resend(&self, id: &str, row: &Row, from: i32, to: i32) -> Result<()> {
        if to - from > 200 {
            return Ok(());
        }
        let again: Vec<(String, Vec<u8>, i64)> = self.db.with(|c| {
            c.prepare("SELECT random_id, data, service FROM linked_secret_out WHERE account = ?1 AND chat = ?2 AND out_seq / 2 BETWEEN ?3 AND ?4 ORDER BY out_seq")?
                .query_map(rusqlite::params![id, row.id, from / 2, to / 2], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })?;
        for (random_id, data, _) in again {
            // Sent again as a service message: a file goes once, and its words are what count.
            let what = json!({ "do": "secret_send", "chat": row.id, "access_hash": row.access_hash, "random_id": random_id, "data": b64(&data), "service": true });
            match self.ask(id, what, Duration::from_secs(60)).await {
                // One whose fate was not known has arrived now.
                Ok(_) => self.settled_by_receipt(id, &[random_id])?,
                Err(e) => tracing::warn!("a secret message the other side asked for again did not go: {e}"),
            }
        }
        Ok(())
    }

    /// A message taken in its order: kept as a line, or done (a timer, a deletion, a key change…).
    async fn secret_take(&self, id: &str, row: &mut Row, message: Secret, date: i64, file: &Value) -> Result<()> {
        let chat = chat_of(row.id);
        let name = self.name_of(id, std::slice::from_ref(&row.peer))?.unwrap_or_else(|| "Someone".into());
        match message {
            Secret::Message(m) => {
                let m = *m;
                let mut extra = json!({});
                if !m.entities.is_empty() {
                    extra["entities"] = json!(m.entities);
                }
                if m.ttl > 0 {
                    extra["ttl"] = json!(m.ttl);
                }
                if let Some(g) = m.grouped {
                    extra["album"] = json!(g.to_string());
                }
                let mut line = Line {
                    chat: chat.clone(),
                    id: m.random_id.to_string(),
                    from_id: row.peer.clone(),
                    from_name: name.clone(),
                    text: m.text,
                    at: if date > 0 { date } else { now_ms() },
                    quote: m.reply_to.map(|r| json!({ "id": r.to_string() })),
                    ..Line::default()
                };
                match m.media {
                    Some(Media::File(f)) => {
                        if !f.caption.is_empty() && line.text.is_empty() {
                            line.text = f.caption.clone();
                        }
                        line.media = Some(file_json(&f));
                        line.raw = Some(json!({ "secret": { "file": file, "key": b64(&f.key), "iv": b64(&f.iv) } }).to_string());
                    }
                    Some(Media::Place { lat, long, title, address }) => line.media = Some(json!({ "kind": "location", "lat": lat, "long": long, "name": title, "address": address })),
                    Some(Media::Contact { phone, first, last }) => line.media = Some(json!({ "kind": "contact", "name": format!("{first} {last}").trim(), "phone": phone })),
                    Some(Media::Page { url }) => extra["link"] = json!({ "url": url }),
                    Some(Media::Sticker { emoji }) => line.media = Some(json!({ "kind": "sticker", "emoji": emoji })),
                    None => {}
                }
                if extra.as_object().is_some_and(|o| !o.is_empty()) {
                    line.extra = Some(extra);
                }
                self.heard(id, Heard::Said { chat: NewChat { id: chat, name, kind: "secret".into(), weak: true, ..NewChat::default() }, line: Box::new(line), count: true })?;
            }
            Secret::Service { action, .. } => self.secret_action(id, row, action, &name).await?,
        }
        Ok(())
    }

    async fn secret_action(&self, id: &str, row: &mut Row, action: Action, name: &str) -> Result<()> {
        let chat = chat_of(row.id);
        match action {
            Action::Ttl(s) => {
                row.ttl = s;
                self.save_secret_row(id, row)?;
                self.tell_secret(id, row)?;
                self.secret_said(
                    id,
                    row,
                    if s == 0 { format!("{name} turned off disappearing messages.") } else { format!("{name} set messages to disappear {} after they are seen.", lasting(s)) },
                    false,
                )?;
            }
            Action::Read(ids) => {
                // The other side opened some of the person's disappearing messages: their time starts.
                let now = now_ms();
                for r in ids {
                    if let Ok(l) = self.one(id, &chat, &r.to_string())
                        && let Some(ttl) = l.extra.as_ref().and_then(|e| e["ttl"].as_i64()).filter(|t| *t > 0)
                    {
                        self.secret_expires(id, &chat, &l.id, now + ttl * 1000)?;
                    }
                }
            }
            Action::Delete(ids) => self.secret_drop_lines(id, &chat, &ids.iter().map(i64::to_string).collect::<Vec<_>>())?,
            Action::Screenshot(_) => self.secret_said(id, row, format!("{name} took a screenshot."), true)?,
            Action::Flush => {
                self.secret_drop(id, &chat, None)?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": "all" }));
            }
            Action::Layer(l) => {
                if l > row.layer {
                    row.layer = l;
                    self.save_secret_row(id, row)?;
                }
            }
            Action::Typing(state) => self.heard(id, Heard::Typing { chat, from_id: row.peer.clone(), state: state.into() })?,
            Action::Resend { .. } | Action::Noop => {}
            Action::RequestKey { exchange, g_a } => self.secret_key_asked(id, row, exchange, &g_a).await?,
            Action::AcceptKey { exchange, g_b, fingerprint } => self.secret_key_accepted(id, row, exchange, &g_b, fingerprint).await?,
            Action::CommitKey { exchange, fingerprint } => {
                if row.pfs["state"] == "accepting" && row.pfs["exchange"].as_str() == Some(exchange.to_string().as_str()) {
                    let mut keys = self.secret_keys(id, row.id).await?;
                    if keys.other().is_some_and(|k| k.id == fingerprint) {
                        std::mem::swap(&mut keys.key, &mut keys.other);
                        self.save_secret_keys(id, row.id, &keys).await?;
                        row.pfs = json!({});
                        row.keyed_count = 0;
                        row.keyed_at = now_ms();
                        self.save_secret_row(id, row)?;
                    }
                }
            }
            Action::AbortKey(exchange) => {
                if row.pfs["state"] == "requested" && row.pfs["exchange"].as_str() == Some(exchange.to_string().as_str()) {
                    let mut keys = self.secret_keys(id, row.id).await?;
                    keys.pfs_a = None;
                    self.save_secret_keys(id, row.id, &keys).await?;
                    row.pfs = json!({});
                    self.save_secret_row(id, row)?;
                }
            }
        }
        Ok(())
    }

    /// The other side asks for a new key: this side's half, and the key, kept aside until it commits.
    async fn secret_key_asked(&self, id: &str, row: &mut Row, exchange: i64, g_a: &[u8]) -> Result<()> {
        if row.pfs["state"] == "requested" {
            let ours: i64 = row.pfs["exchange"].as_str().and_then(|e| e.parse().ok()).unwrap_or(0);
            // Both asked at once: the larger exchange wins; on a tie, both are dropped.
            if ours > exchange {
                return Ok(());
            }
            row.pfs = json!({});
            if ours == exchange {
                return self.save_secret_row(id, row);
            }
        }
        if row.pfs["state"].as_str().is_some_and(|s| !s.is_empty()) {
            return Ok(());
        }
        let (group, random) = self.secret_group(id).await?;
        let (b, g_b) = group.half(&random);
        let key = group.key(&b, g_a).map_err(Error::Invalid)?;
        let mut keys = self.secret_keys(id, row.id).await?;
        keys.other = Some(b64(&key.bytes));
        keys.pfs_a = None;
        self.save_secret_keys(id, row.id, &keys).await?;
        row.pfs = json!({ "state": "accepting", "exchange": exchange.to_string() });
        self.save_secret_row(id, row)?;
        self.secret_send_action(id, row, Action::AcceptKey { exchange, g_b, fingerprint: key.id }).await
    }

    /// The other side accepted the new key this side asked for: it is told to switch, and this side switches.
    async fn secret_key_accepted(&self, id: &str, row: &mut Row, exchange: i64, g_b: &[u8], fingerprint: i64) -> Result<()> {
        if row.pfs["state"] != "requested" || row.pfs["exchange"].as_str() != Some(exchange.to_string().as_str()) {
            return Ok(());
        }
        let mut keys = self.secret_keys(id, row.id).await?;
        let a = keys.pfs_a.as_deref().and_then(unb64).ok_or_else(|| Error::Other("this side's half of the new key is missing".into()))?;
        let cached = self.secret_groups.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
        let group = match cached {
            Some(g) => g,
            None => self.secret_group(id).await?.0,
        };
        let key = group.key(&a, g_b).map_err(Error::Invalid)?;
        if key.id != fingerprint {
            row.pfs = json!({});
            self.save_secret_row(id, row)?;
            return self.secret_send_action(id, row, Action::AbortKey(exchange)).await;
        }
        // The new key is kept before the other side is told to write with it: what it writes could not be read otherwise.
        keys.other = Some(b64(&key.bytes));
        self.save_secret_keys(id, row.id, &keys).await?;
        // Commit under the old key, then switch; the old one stays to read what was already on its way.
        self.secret_send_action(id, row, Action::CommitKey { exchange, fingerprint }).await?;
        keys.other = keys.key.take();
        keys.key = Some(b64(&key.bytes));
        keys.pfs_a = None;
        self.save_secret_keys(id, row.id, &keys).await?;
        row.pfs = json!({});
        row.keyed_count = 0;
        row.keyed_at = now_ms();
        self.save_secret_row(id, row)
    }

    /* ───────── what is kept ───────── */

    /// Messages that go (all of a chat's, without `msgs`), with their files: what disappears leaves nothing behind.
    fn secret_drop(&self, id: &str, chat: &str, msgs: Option<&[String]>) -> Result<()> {
        let gone = self.files_of(id, chat, msgs)?;
        self.db.with(|c| {
            for (_, msg, _) in &gone {
                c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, chat, msg])?;
            }
            Ok(())
        })?;
        self.files_gone(id, &gone)
    }

    pub(super) fn secret_drop_lines(&self, id: &str, chat: &str, msgs: &[String]) -> Result<()> {
        self.secret_drop(id, chat, Some(msgs))?;
        self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": "all" }));
        Ok(())
    }

    fn secret_expires(&self, id: &str, chat: &str, msg: &str, at: i64) -> Result<()> {
        self.heard(id, Heard::Changed { chat: chat.into(), id: msg.into(), media: None, extra: Some(json!({ "expires": at })) })
    }

    /// Disappearing messages whose time is up, gone.
    fn secret_sweep(&self, id: &str) -> Result<()> {
        let gone: Vec<(String, String)> = self.db.with(|c| {
            c.prepare("SELECT chat, id FROM linked_messages WHERE account = ?1 AND chat LIKE 'secret:%' AND json_extract(extra, '$.expires') IS NOT NULL AND json_extract(extra, '$.expires') < ?2")?
                .query_map(rusqlite::params![id, now_ms()], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })?;
        for (chat, msg) in gone {
            self.secret_drop_lines(id, &chat, &[msg])?;
        }
        Ok(())
    }

    /// A secret chat ended: its keys forgotten; its messages too, when they were deleted.
    async fn secret_forget(&self, id: &str, row: &Row, delete: bool) -> Result<()> {
        if let Err(e) = self.vault.forget(&keys_name(id, row.id)).await {
            tracing::warn!("the keys of a secret chat that ended are still in the vault: {e}");
        }
        if delete {
            self.secret_drop(id, &chat_of(row.id), None)?;
        }
        self.db.with(|c| {
            c.execute("DELETE FROM linked_secret_out WHERE account = ?1 AND chat = ?2", rusqlite::params![id, row.id])?;
            c.execute("DELETE FROM linked_secret_waiting WHERE account = ?1 AND chat = ?2", rusqlite::params![id, row.id])
        })?;
        self.tell_secret(id, row)
    }
}

/// A file to send, sealed: where, and with what (kept with the send, to send the same again).
struct Sealed {
    note: Value,
    media: secret::File,
    from: std::path::PathBuf,
}

/// A secret file as Demido's lines show one.
fn file_json(f: &secret::File) -> Value {
    let mut m = json!({ "kind": f.kind, "mime": f.mime, "size": f.size });
    if let Some(n) = &f.name {
        m["name"] = json!(n);
    }
    if f.w > 0 {
        m["width"] = json!(f.w);
        m["height"] = json!(f.h);
    }
    if f.seconds > 0 {
        m["seconds"] = json!(f.seconds);
    }
    if !f.thumb.is_empty() {
        m["thumb"] = json!(b64(&f.thumb));
    }
    if let Some(w) = &f.waveform {
        m["waveform"] = json!(b64(&super::tg::waveform_out(w)));
    }
    if let Some(e) = &f.emoji {
        m["emoji"] = json!(e);
    }
    m
}

/// A timer, as a person says it.
fn lasting(s: i32) -> String {
    let (n, unit) = match s {
        s if s < 60 => (s, "second"),
        s if s < 3600 => (s / 60, "minute"),
        s if s < 86_400 => (s / 3600, "hour"),
        s if s < 604_800 => (s / 86_400, "day"),
        s => (s / 604_800, "week"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}
