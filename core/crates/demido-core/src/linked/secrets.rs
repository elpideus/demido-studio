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

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::secret::{self, Action, Check, Group, Key, Layered, Media, Message, Secret, Seq};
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

    fn secret_keys(&self, id: &str, chat: i64) -> Result<Keys> {
        Ok(self.vault.get(&format!("linked.{id}-secret-{chat}"))?.and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default())
    }

    fn save_secret_keys(&self, id: &str, chat: i64, keys: &Keys) -> Result<()> {
        self.vault.put(&format!("linked.{id}-secret-{chat}"), &serde_json::to_string(keys).map_err(|e| Error::Other(e.to_string()))?).map(|_| ())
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
        self.save_secret_keys(id, chat_id, &Keys { a: Some(b64(&a)), ..Keys::default() })?;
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
        let answer =
            self.ask(id, json!({ "do": "secret_accept", "chat": chat_id, "access_hash": row.access_hash, "g_b": b64(&g_b), "fingerprint": key.id.to_string() }), Duration::from_secs(30)).await?;
        if answer["chat"]["kind"] != "ready" {
            return Err(Error::Net("Telegram did not start the secret chat; it may have been accepted on another device, or cancelled.".into()));
        }
        self.save_secret_keys(id, chat_id, &Keys { key: Some(b64(&key.bytes)), ..Keys::default() })?;
        row.state = "ready".into();
        row.g_a = None;
        row.keyed_at = now_ms();
        self.save_secret_row(id, &row)?;
        self.tell_secret(id, &row)?;
        self.secret_said(id, &row, "You accepted the secret chat here: it is read in Demido only.".into(), false)?;
        self.secret_send_action(id, &mut row, Action::Layer(secret::LAYER)).await?;
        self.events.append("linked.secret", Some(id), json!({ "accepted": true }))?;
        Ok(())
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
        self.secret_forget(id, &row, delete)?;
        self.secret_said(id, &row, if was == "requested" { "You declined the secret chat.".into() } else { "You ended the secret chat.".into() }, false)?;
        Ok(())
    }

    /// A message in a secret chat, as the person wrote it: words, perhaps answering one, perhaps with a file.
    pub async fn secret_send(&self, id: &str, chat: &str, out: super::more::Outgoing) -> Result<Line> {
        self.telegram_secret(id)?;
        let chat_id = id_of(chat).ok_or_else(|| Error::NotFound("There is no such secret chat.".into()))?;
        if out.sticker.is_some() || out.poll.is_some() || out.again.is_some() || out.gif.is_some() {
            return Err(Error::Invalid("A secret chat takes words and files from Demido.".into()));
        }
        let text = out.text.trim().to_string();
        if text.is_empty() && out.file.is_none() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        let _one = self.secret_lock.lock().await;
        let mut row = self.secret_row(id, chat_id)?;
        if row.state != "ready" {
            return Err(Error::Invalid(
                match row.state.as_str() {
                    "asked" => "The other person's phone has not answered yet.",
                    "requested" => "Accept the secret chat first.",
                    _ => "This secret chat has ended.",
                }
                .into(),
            ));
        }
        let random_id = secret::random_i64();
        let mut file = None;
        let mut media = None;
        let mut kept_from = None;
        if let Some(f) = &out.file {
            let path = self.folder(id).join("outbox").join(super::more::safe(&f.upload));
            let bytes = tokio::fs::read(&path).await.map_err(|_| Error::Invalid("The file is not here any more: add it again.".into()))?;
            let (sealed, key, iv) = secret::encrypt_file(&bytes);
            let sealed_path = self.folder(id).join("outbox").join(format!("{}.sealed", super::more::safe(&f.upload)));
            tokio::fs::write(&sealed_path, &sealed).await?;
            let waveform = f.waveform.as_deref().and_then(unb64).map(|w| super::tg::waveform_in(&w));
            let thumb = f.thumb.as_deref().and_then(unb64).filter(|t| t.len() <= 30_000).unwrap_or_default();
            let kind = match f.kind.as_str() {
                "image" | "video" | "gif" | "voice" | "audio" => f.kind.clone(),
                _ => "document".into(),
            };
            media = Some(Media::File(secret::File {
                kind,
                mime: f.mime.clone().unwrap_or_else(|| "application/octet-stream".into()),
                name: f.name.clone(),
                size: bytes.len() as i64,
                key: key.to_vec(),
                iv: iv.to_vec(),
                thumb,
                w: f.width.unwrap_or(0) as i32,
                h: f.height.unwrap_or(0) as i32,
                seconds: f.seconds.unwrap_or(0) as i32,
                waveform,
                emoji: None,
                caption: String::new(),
            }));
            file = Some((sealed_path, secret::file_fingerprint(&key, &iv), b64(&key), b64(&iv)));
            kept_from = Some(path);
        }
        let reply_to = out.quote.as_deref().and_then(|q| q.parse::<i64>().ok());
        let message = Message { random_id, ttl: row.ttl, text: text.clone(), media: media.clone(), reply_to, silent: out.silent, ..Message::default() };
        let sent = self.secret_send_layered(id, &mut row, Secret::Message(Box::new(message)), file.as_ref().map(|(p, fp, _, _)| (p.clone(), *fp))).await?;
        let mut line = Line {
            chat: chat.into(),
            id: random_id.to_string(),
            from_id: self.with_me(id)?.1,
            mine: true,
            text,
            at: sent["date"].as_i64().map(|d| d * 1000).unwrap_or_else(now_ms),
            quote: reply_to.map(|r| json!({ "id": r.to_string() })),
            state: Some("sent".into()),
            extra: (row.ttl > 0).then(|| json!({ "ttl": row.ttl })),
            ..Line::default()
        };
        if let (Some(Media::File(f)), Some((sealed, _, key, iv))) = (&media, &file) {
            line.media = Some(file_json(f));
            line.raw = Some(json!({ "secret": { "file": sent["file"], "key": key, "iv": iv } }).to_string());
            let _ = tokio::fs::remove_file(sealed).await;
        }
        self.keep_line(id, &line)?;
        // What was sent is kept as its file: it need not be fetched back and decrypted.
        if let (Some(from), Some(m)) = (kept_from, &line.media) {
            let mime = m["mime"].as_str().unwrap_or("application/octet-stream").to_string();
            let name = format!("{}.{}", super::more::safe(&line.id), super::more::ext_of(&mime));
            let dir = self.folder(id).join("media");
            tokio::fs::create_dir_all(&dir).await?;
            if tokio::fs::rename(&from, dir.join(&name)).await.is_ok() {
                self.db.with(|c| c.execute("UPDATE linked_messages SET file = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, line.id, name]))?;
            }
        }
        self.touch(id, chat, &line, false)?;
        self.events.append("linked.sent", Some(id), json!({ "chat": "secret", "characters": line.text.chars().count(), "file": out.file.as_ref().map(|f| f.kind.clone()) }))?;
        self.events.tell("linked.message", Some(id), json!({ "chat": chat, "mine": true }));
        self.secret_maybe_rekey(id, &mut row).await?;
        Ok(line)
    }

    /// The person opened a secret chat: Telegram is told it was read; what disappears starts its time; the other
    /// side is told which of its disappearing messages were seen.
    pub async fn secret_read(&self, id: &str, chat: &str) -> Result<()> {
        let Some(chat_id) = id_of(chat) else { return Ok(()) };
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
        if row.state != "ready" {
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

    /// A message of the secret layer, numbered, encrypted, kept to send again if asked, and sent. Answers Telegram's
    /// answer (its date, and a file's place).
    async fn secret_send_layered(&self, id: &str, row: &mut Row, message: Secret, file: Option<(PathBuf, i32)>) -> Result<Value> {
        let keys = self.secret_keys(id, row.id)?;
        let key = keys.key().ok_or_else(|| Error::Other("the secret chat has no key".into()))?;
        let (in_seq, out_seq) = row.seq.next_out();
        let service = matches!(message, Secret::Service { .. });
        let random_id = match &message {
            Secret::Message(m) => m.random_id,
            Secret::Service { random_id, .. } => *random_id,
        };
        let layered = Layered { layer: secret::layer_with(row.layer), in_seq, out_seq, message };
        let data = secret::encrypt(&key, row.creator, &layered.to_bytes());
        // Numbered and kept before it goes: if Demido stops halfway, the numbers still hold.
        self.db.with(|c| {
            c.execute(
                "INSERT OR REPLACE INTO linked_secret_out (account, chat, out_seq, random_id, data, service) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![id, row.id, out_seq, random_id.to_string(), data, service as i64],
            )?;
            // The last hundred are enough to send again.
            c.execute("DELETE FROM linked_secret_out WHERE account = ?1 AND chat = ?2 AND out_seq < ?3", rusqlite::params![id, row.id, out_seq - 200])
        })?;
        row.keyed_count += 1;
        self.save_secret_row(id, row)?;
        let mut asked = json!({ "do": "secret_send", "chat": row.id, "access_hash": row.access_hash, "random_id": random_id.to_string(), "data": b64(&data), "service": service });
        if let Some((path, fingerprint)) = file {
            asked["file"] = json!({ "path": path, "fingerprint": fingerprint });
        }
        self.ask(id, asked, Duration::from_secs(300)).await
    }

    async fn secret_send_action(&self, id: &str, row: &mut Row, action: Action) -> Result<()> {
        self.secret_send_layered(id, row, Secret::Service { random_id: secret::random_i64(), action }, None).await.map(|_| ())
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
        let mut keys = self.secret_keys(id, row.id)?;
        keys.pfs_a = Some(b64(&a));
        // The key before the last change is no longer needed: the other side has moved on.
        keys.other = None;
        self.save_secret_keys(id, row.id, &keys)?;
        row.pfs = json!({ "state": "requested", "exchange": exchange.to_string() });
        self.save_secret_row(id, row)?;
        self.secret_send_action(id, row, Action::RequestKey { exchange, g_a }).await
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
                            Some(news) => {
                                if let Err(e) = me.secret_on(&id, news).await {
                                    tracing::warn!("A secret chat's news was not taken: {e}");
                                }
                            }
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

    async fn secret_on(&self, id: &str, news: Value) -> Result<()> {
        let _one = self.secret_lock.lock().await;
        let (_, me) = self.with_me(id)?;
        if news["chat"].is_object() {
            return self.secret_chat_news(id, &me, &news["chat"]).await;
        }
        if news["message"].is_object() {
            let went = self.secret_message(id, &news["message"]).await;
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
                self.heard(id, Heard::Receipt { chat: chat_name, ids, state: "read".into() })?;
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
                        let mut keys = self.secret_keys(id, chat_id)?;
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
                        self.save_secret_keys(id, chat_id, &keys)?;
                        row.state = "ready".into();
                        row.keyed_at = now_ms();
                        row.access_hash = c["access_hash"].as_str().unwrap_or(&row.access_hash).to_string();
                        self.save_secret_row(id, &row)?;
                        self.tell_secret(id, &row)?;
                        self.secret_said(id, &row, "The secret chat started. It is read in Demido only.".into(), true)?;
                        self.secret_send_action(id, &mut row, Action::Layer(secret::LAYER)).await?;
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
                self.secret_forget(id, &row, c["history_deleted"] == true)?;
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
        let keys = self.secret_keys(id, chat_id)?;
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
            Check::Old => {}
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
                    self.secret_send_action(id, &mut row, Action::Resend { from, to }).await?;
                }
            }
            Check::Next => {
                row.seq.took(layered.in_seq, layered.out_seq);
                self.save_secret_row(id, &row)?;
                self.secret_take(id, &mut row, layered.message, date, &m["file"]).await?;
                self.secret_after_gap(id, &mut row).await?;
            }
        }
        self.save_secret_row(id, &row)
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
                    self.db.with(|c| c.execute("DELETE FROM linked_secret_waiting WHERE account = ?1 AND chat = ?2 AND out_seq = ?3", rusqlite::params![id, row.id, out_seq]))?;
                    if check == Check::Next {
                        row.seq.took(layered.in_seq, layered.out_seq);
                        self.save_secret_row(id, row)?;
                        self.secret_take(id, row, layered.message, waiting["date"].as_i64().unwrap_or(0), &waiting["file"]).await?;
                    }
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
            let _ = self
                .ask(id, json!({ "do": "secret_send", "chat": row.id, "access_hash": row.access_hash, "random_id": random_id, "data": b64(&data), "service": true }), Duration::from_secs(60))
                .await;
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
                self.db.with(|c| c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2", [id, chat.as_str()]))?;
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
                    let mut keys = self.secret_keys(id, row.id)?;
                    if keys.other().is_some_and(|k| k.id == fingerprint) {
                        std::mem::swap(&mut keys.key, &mut keys.other);
                        self.save_secret_keys(id, row.id, &keys)?;
                        row.pfs = json!({});
                        row.keyed_count = 0;
                        row.keyed_at = now_ms();
                        self.save_secret_row(id, row)?;
                    }
                }
            }
            Action::AbortKey(exchange) => {
                if row.pfs["state"] == "requested" && row.pfs["exchange"].as_str() == Some(exchange.to_string().as_str()) {
                    let mut keys = self.secret_keys(id, row.id)?;
                    keys.pfs_a = None;
                    self.save_secret_keys(id, row.id, &keys)?;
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
        let mut keys = self.secret_keys(id, row.id)?;
        keys.other = Some(b64(&key.bytes));
        keys.pfs_a = None;
        self.save_secret_keys(id, row.id, &keys)?;
        row.pfs = json!({ "state": "accepting", "exchange": exchange.to_string() });
        self.save_secret_row(id, row)?;
        self.secret_send_action(id, row, Action::AcceptKey { exchange, g_b, fingerprint: key.id }).await
    }

    /// The other side accepted the new key this side asked for: it is told to switch, and this side switches.
    async fn secret_key_accepted(&self, id: &str, row: &mut Row, exchange: i64, g_b: &[u8], fingerprint: i64) -> Result<()> {
        if row.pfs["state"] != "requested" || row.pfs["exchange"].as_str() != Some(exchange.to_string().as_str()) {
            return Ok(());
        }
        let mut keys = self.secret_keys(id, row.id)?;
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
        // Commit under the old key, then switch; the old one stays to read what was already on its way.
        self.secret_send_action(id, row, Action::CommitKey { exchange, fingerprint }).await?;
        keys.other = keys.key.take();
        keys.key = Some(b64(&key.bytes));
        keys.pfs_a = None;
        self.save_secret_keys(id, row.id, &keys)?;
        row.pfs = json!({});
        row.keyed_count = 0;
        row.keyed_at = now_ms();
        self.save_secret_row(id, row)
    }

    /* ───────── what is kept ───────── */

    pub(super) fn secret_drop_lines(&self, id: &str, chat: &str, msgs: &[String]) -> Result<()> {
        self.db.with(|c| {
            for m in msgs {
                c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, chat, m.as_str()])?;
            }
            Ok(())
        })?;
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
    fn secret_forget(&self, id: &str, row: &Row, delete: bool) -> Result<()> {
        let _ = self.vault.remove(&format!("linked.{id}-secret-{}", row.id));
        self.db.with(|c| {
            c.execute("DELETE FROM linked_secret_out WHERE account = ?1 AND chat = ?2", rusqlite::params![id, row.id])?;
            c.execute("DELETE FROM linked_secret_waiting WHERE account = ?1 AND chat = ?2", rusqlite::params![id, row.id])?;
            if delete {
                c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2", rusqlite::params![id, chat_of(row.id)])?;
            }
            Ok(())
        })?;
        self.tell_secret(id, row)
    }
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
