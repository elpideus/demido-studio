//! Sending once (DECISIONS G17 to G25, in the person's name to real people): a message is never sent twice, however
//! often it is tried again.
//!
//! Every send has a row of its own (`linked_sends`), written before anything goes, and from it an id the service
//! knows it by: Discord's nonce, Telegram's random id, WhatsApp's message id. Tried again, it goes with the same id, and
//! the service (or, for WhatsApp, the phones it reaches) takes it for the same message. What names a send is its
//! `key`: the window's own, given with the message and given again when the person presses "Try again"; or one made
//! here. Without one, a message whose fate is not known, written again in the same chat within the hour, is taken for
//! the second try that it is.
//!
//! A send ends in one of three ways, and they are never mixed up: **sent**, **not sent** (for certain: any error but
//! `Unsure`), and **not known** (`Unsure`: the connection broke while it went, or the answer never came). One not
//! known may still settle by itself: its answer comes late, its own echo arrives, or a phone says it was delivered;
//! then it is kept as the sent message it is, and the window is told (`linked.message` with its `key`).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use sha2::Digest;
use tokio::time::Instant;

use super::orders::{Came, service_name};
use super::{Line, Linked};
use crate::{Error, Result, now_ms};

/// Written again within this time, words whose fate is not known are the second try.
const SECOND_TRY: i64 = 60 * 60 * 1000;
/// How long a send is remembered once its fate is known.
const REMEMBERED: i64 = 7 * 24 * 60 * 60 * 1000;
/// And while it is not: forgotten, it would go as a new message when it is tried again.
const NOT_KNOWN: i64 = 365 * 24 * 60 * 60 * 1000;
/// How far this computer's clock and a service's may be apart, where only a clock can say what was there before.
const CLOCKS: i64 = 10 * 60 * 1000;
/// A message that settles a send comes within this time of its last try.
const SETTLES: i64 = 15 * 60 * 1000;

/// A message that was sent: its chat, and its id there.
pub(super) type Place = (String, String);

type What = Box<dyn FnOnce(&Linked, &Claim) -> Result<Value> + Send>;
type Keep = Box<dyn FnOnce(&Linked, &Claim, &Value) -> Result<Place> + Send>;
type Undo = Box<dyn FnOnce(&Linked, &Claim) -> Result<()> + Send>;

/// Something to send: how its order is made once it has its id, how its answer is kept, and what is put back when it
/// was certainly not sent.
pub(super) struct Sending {
    pub chat: String,
    pub key: Option<String>,
    /// What it is, to know it again when it comes with no key.
    pub body: String,
    pub within: Duration,
    /// The line it becomes, as far as it is known now: kept when only a delivery receipt ever says that it arrived.
    pub draft: Option<Line>,
    pub what: What,
    pub keep: Keep,
    pub undo: Option<Undo>,
    /// In a secret chat: one at a time, in the order they are numbered.
    pub secret: bool,
    /// One at a time in its chat, in the order they were given.
    pub in_turn: bool,
    /// A message of a chat, and not a story or something Telegram keeps for later: the window shows it in its chat.
    pub shown: bool,
}

/// A send that may go now.
#[derive(Clone, Debug)]
pub(super) struct Claim {
    pub key: String,
    /// Its id at the service, the same at every try.
    pub sid: String,
    /// When it was first tried, if that try may have arrived.
    pub again: Option<i64>,
    /// What was noted of it at the first try (`note`).
    pub note: Option<Value>,
    /// At a second try: the messages that other sends of this chat became, so that none of them is taken for this one.
    pub taken: Vec<String>,
    /// The newest message there was before the first try, where the service numbers its messages: whatever has a greater
    /// number came after, whatever any clock says.
    pub known: Option<String>,
}

/// What is known of a try whose fate is not, to find the message it became among those of its chat.
#[derive(Clone, Debug, Default)]
pub(super) struct Look {
    pub known: Option<u64>,
    pub first: i64,
    pub taken: Vec<String>,
    pub text: String,
    /// What it carries: its `kind`, `size`, `width` and `height`, a poll's `question`.
    pub media: Option<Value>,
    /// How many files it carries after the first, in the same message (Discord).
    pub more: usize,
    pub quote: Option<String>,
    pub topic: Option<String>,
}

/// Whether a message is the one looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Like {
    Not,
    /// All but the message it answers, which may have been deleted since: nobody can say.
    Maybe,
    Same,
}

impl Look {
    /// From an order, as `Sending::new` makes one.
    pub(super) fn of(what: &Value) -> Self {
        let topic = what["topic"].as_str().filter(|t| *t != "1").map(str::to_string);
        Self {
            known: what["known"].as_str().and_then(|k| k.parse().ok()),
            first: what["again"].as_i64().unwrap_or_else(now_ms),
            taken: what["taken"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect(),
            text: what["text"].as_str().unwrap_or_default().to_string(),
            media: what["file"].as_object().map(|f| Value::Object(f.clone())),
            more: what["more"].as_array().map_or(0, Vec::len),
            quote: what["quote"]["id"].as_str().map(str::to_string),
            topic,
        }
    }

    /// Where the search begins: after this message, or after this time.
    pub(super) fn after(&self) -> (Option<u64>, i64) {
        (self.known, self.first - CLOCKS)
    }

    /// Whether a message was there before the first try, and with it all before it.
    pub(super) fn before(&self, id: &str, at: i64) -> bool {
        match (self.known, id.parse::<u64>()) {
            (Some(known), Ok(id)) => id <= known,
            _ => at < self.first - CLOCKS,
        }
    }

    pub(super) fn like(&self, line: &Line) -> Like {
        // A service may put words' spaces and line ends in order.
        let words = |t: &str| t.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let topic = line.extra.as_ref().and_then(|e| e["topic"].as_str());
        let quote = line.quote.as_ref().and_then(|q| q["id"].as_str());
        if !line.mine
            || line.deleted
            || self.before(&line.id, line.at)
            || self.taken.contains(&line.id)
            || words(&self.text) != words(&line.text)
            || !same_file(self.media.as_ref(), line.media.as_ref())
            || self.more != line.extra.as_ref().and_then(|e| e["more"].as_array()).map_or(0, Vec::len)
            || (topic != self.topic.as_deref() && !(self.topic.is_none() && self.quote.is_some()))
        {
            return Like::Not;
        }
        match (self.quote.as_deref(), quote) {
            (ours, theirs) if ours == theirs => Like::Same,
            (Some(_), None) => Like::Maybe,
            _ => Like::Not,
        }
    }
}

/// What a second try answers where the first could not be found, nor certainly ruled out: nothing goes then.
pub(super) fn not_found_again(service: &str) -> Error {
    Error::Unsure(format!(
        "{service} did not say whether the first try arrived, and Demido could not find out by looking in the chat, so nothing was sent again. Look there: if it did not arrive, write it as a new message."
    ))
}

/// Whether what a message at a service carries can be what was sent. A service keeps a file as it is, and its size says
/// so; but Telegram makes a photo's picture again, and a video of a GIF.
fn same_file(ours: Option<&Value>, theirs: Option<&Value>) -> bool {
    let (ours, theirs) = match (ours, theirs) {
        (None, None) => return true,
        // The GIF a link shows is the service's, and says no size.
        (None, Some(theirs)) => return theirs["kind"] == "gif" && theirs["size"].is_null(),
        (Some(_), None) => return false,
        (Some(ours), Some(theirs)) => (ours, theirs),
    };
    if ours["kind"] == "poll" || theirs["kind"] == "poll" {
        return ours["kind"] == theirs["kind"] && ours["question"].as_str().map(str::trim) == theirs["question"].as_str().map(str::trim);
    }
    if ours["kind"] == "contact" || theirs["kind"] == "contact" {
        return ours["kind"] == theirs["kind"] && ours["name"].as_str().map(str::trim) == theirs["name"].as_str().map(str::trim);
    }
    match (ours["size"].as_u64(), theirs["size"].as_u64()) {
        (Some(ours), Some(theirs)) if ours == theirs => return true,
        (Some(_), Some(_)) => {}
        _ => return ours["kind"] == theirs["kind"],
    }
    if ours["mime"] == "image/gif" && theirs["kind"] == "gif" {
        return true;
    }
    let shape = |m: &Value| Some(m["width"].as_f64()? / m["height"].as_f64().filter(|h| *h > 0.0)?);
    ours["kind"] == "image" && theirs["kind"] == "image" && shape(ours).zip(shape(theirs)).is_none_or(|(a, b)| (a / b - 1.0).abs() < 0.02)
}

/// No row is no answer, not a fault.
fn none<T>(e: rusqlite::Error) -> rusqlite::Result<Option<T>> {
    if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) }
}

enum Claimed {
    Go(Claim),
    Already(Place),
}

impl Sending {
    /// A message whose order is ready: the send's id is put in it (`sid`), and when it was first tried if that try may
    /// have arrived (`again`).
    pub(super) fn new(chat: &str, key: Option<String>, within: Duration, mut what: Value, keep: impl FnOnce(&Linked, &Claim, &Value) -> Result<Place> + Send + 'static) -> Self {
        Self {
            chat: chat.into(),
            key,
            body: what.to_string(),
            within,
            draft: None,
            what: Box::new(move |_, claim| {
                what["sid"] = json!(claim.sid);
                what["again"] = json!(claim.again);
                what["taken"] = json!(claim.taken);
                what["known"] = json!(claim.known);
                Ok(what)
            }),
            keep: Box::new(keep),
            undo: None,
            secret: false,
            in_turn: false,
            shown: false,
        }
    }

    pub(super) fn draft(self, line: Line) -> Self {
        Self { draft: Some(line), shown: true, ..self }
    }

    pub(super) fn shown(self) -> Self {
        Self { shown: true, ..self }
    }
}

/// The id a service knows a send by: made of its account, its chat and its key, so that it is the same at every try.
fn sid(service: &str, account: &str, chat: &str, key: &str) -> String {
    let mut h = sha2::Sha256::new();
    for part in [account, chat, key] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    let sum = h.finalize();
    let hex: String = sum.iter().map(|b| format!("{b:02x}")).collect();
    match service {
        // 25 characters at most.
        "discord" => hex[..24].to_string(),
        "telegram" => i64::from_le_bytes([sum[0], sum[1], sum[2], sum[3], sum[4], sum[5], sum[6], sum[7]]).max(i64::MIN + 1).to_string(),
        // As WhatsApp's own web app makes them.
        _ => format!("3EB0{}", hex[..18].to_uppercase()),
    }
}

/// The ids of the messages one send makes at once (Telegram's forwarding of several): the send's own, and others made
/// of it.
pub(super) fn nth_random_id(sid: &str, n: usize) -> i64 {
    if n == 0
        && let Ok(id) = sid.parse()
    {
        return id;
    }
    let sum = sha2::Sha256::digest(format!("{sid}/{n}").as_bytes());
    i64::from_le_bytes([sum[0], sum[1], sum[2], sum[3], sum[4], sum[5], sum[6], sum[7]])
}

/// A send under way: if its task stops in the middle (a fault), nobody knows whether it went, and it may be tried again.
struct Under<'a> {
    linked: &'a Linked,
    id: &'a str,
    key: String,
    ended: bool,
}

impl Drop for Under<'_> {
    fn drop(&mut self) {
        if !self.ended
            && let Err(e) = self.linked.db.with(|c| c.execute("UPDATE linked_sends SET state = 'unknown' WHERE account = ?1 AND key = ?2 AND state = 'sending'", [self.id, &self.key]))
        {
            tracing::warn!("what became of a message whose sending stopped in the middle could not be kept: {e}");
        }
    }
}

/// The newest number of an account's messages that a new one in this chat will be greater than: a Telegram channel's are
/// its own; those of Telegram's other chats, and all of Discord's, are one row. `None` where they say nothing of when
/// (WhatsApp's), or where the message goes to another chat than the one it is known by (a comment, a story).
fn newest_number(c: &rusqlite::Connection, id: &str, service: &str, chat: &str) -> rusqlite::Result<Option<String>> {
    if service == "whatsapp" || chat.parse::<i64>().is_err() && service == "telegram" {
        return Ok(None);
    }
    let channel = service == "telegram" && super::history::is_channel(chat);
    // The newest of each of the chats that were last written in, and of this one: any of them says it.
    c.query_row(
        "SELECT CAST(MAX(CAST(n AS INTEGER)) AS TEXT) FROM (
            SELECT (SELECT m.id FROM linked_messages m WHERE m.account = ?1 AND m.chat = c.id AND m.id NOT GLOB '*[^0-9]*' AND m.id != '' ORDER BY m.at DESC, length(m.id) DESC, m.id DESC LIMIT 1) AS n
            FROM (SELECT ?2 AS id UNION SELECT id FROM
                (SELECT id FROM linked_chats WHERE account = ?1 AND NOT ?3 AND id NOT LIKE 'secret:%' AND (?4 = 'discord' OR CAST(id AS INTEGER) > -1000000000000) ORDER BY COALESCE(last_at, 0) DESC LIMIT 30)) c)",
        rusqlite::params![id, chat, channel, service],
        |r| r.get(0),
    )
}

impl Linked {
    /// Sends something once, and answers the message it became. On a task of its own: whoever asked may go away (a
    /// window closed), and what is sent is kept all the same.
    pub(super) async fn send_once(&self, id: &str, sending: Sending) -> Result<Place> {
        let Some(me) = self.shared() else { return self.send_claimed(id, sending).await };
        let id = id.to_string();
        tokio::spawn(async move { me.send_claimed(&id, sending).await }).await.map_err(|e| {
            tracing::warn!("a sending stopped in the middle: {e}");
            Error::Unsure("The sending stopped in the middle. Look in the chat before you send it again.".into())
        })?
    }

    async fn send_claimed(&self, id: &str, s: Sending) -> Result<Place> {
        let one = if s.secret { Some(self.secret_lock.lock().await) } else { None };
        let claim = match self.claim(id, &s)? {
            Claimed::Go(claim) => claim,
            Claimed::Already(place) => return Ok(place),
        };
        let mut under = Under { linked: self, id, key: claim.key.clone(), ended: false };
        let went = self.send_taken(id, s, claim, one).await;
        under.ended = true;
        went
    }

    async fn send_taken(&self, id: &str, s: Sending, claim: Claim, one: Option<tokio::sync::MutexGuard<'_, ()>>) -> Result<Place> {
        let shown = s.shown;
        let until = Instant::now() + s.within;
        // The one before it is waited for as long as this one itself may take.
        let turn = if s.in_turn { tokio::time::timeout_at(until, self.turn(id, &s.chat).lock_owned()).await.map(Some) } else { Ok(None) };
        let what = match (s.what)(self, &claim) {
            Ok(what) => what,
            Err(e) => return Err(self.not_sent(id, &claim, e)),
        };
        let came = match &turn {
            Ok(_) => self.place_until(id, what, until).await.unwrap_or_else(|e| Came::Answered(Err(e))),
            Err(_) => Came::NotDone,
        };
        drop(turn);
        let undo = |undo: Option<Undo>| {
            // After a first try that may have arrived, there is nothing of this one's to put back.
            if claim.again.is_none()
                && let Some(undo) = undo
                && let Err(e) = undo(self, &claim)
            {
                tracing::warn!("what a message that was not sent had changed could not be put back: {e}");
            }
        };
        match came {
            Came::Answered(Ok(answer)) => self.was_sent(id, &claim, shown, s.keep, &answer),
            Came::Answered(Err(Error::Unsure(why))) => self.not_known(id, &claim, &s.chat, Some(why)),
            Came::Answered(Err(e)) => {
                undo(s.undo);
                Err(self.not_sent(id, &claim, e))
            }
            Came::NotDone => {
                undo(s.undo);
                let e = self.not_done(id);
                Err(self.not_sent(id, &claim, e))
            }
            Came::Unknown => self.not_known(id, &claim, &s.chat, None),
            Came::Late(wait) => {
                let went = self.not_known(id, &claim, &s.chat, None);
                drop(one);
                // Its answer may still come: then it is kept as what it is.
                if let Some(me) = self.shared() {
                    let (id, chat, keep, undo) = (id.to_string(), s.chat, s.keep, s.undo);
                    tokio::spawn(async move {
                        match wait.await {
                            Ok(Ok(answer)) => {
                                if let Err(e) = me.was_sent(&id, &claim, shown, keep, &answer) {
                                    tracing::warn!("a message that was sent late could not be kept: {e}");
                                }
                            }
                            // Nobody knows more than before.
                            Ok(Err(Error::Unsure(_))) | Err(_) => {}
                            // It did not go after all. (In a secret chat its number is used: the other side asks for it
                            // again, and gets it then.)
                            Ok(Err(_)) => {
                                if claim.again.is_none() && undo.is_none() {
                                    let _ = me.db.with(|c| c.execute("UPDATE linked_sends SET state = 'failed' WHERE account = ?1 AND key = ?2 AND state = 'unknown'", [&id, &claim.key]));
                                    me.events.tell("linked.not_sent", Some(&id), json!({ "chat": chat, "key": claim.key }));
                                }
                            }
                        }
                    });
                }
                went
            }
        }
    }

    /// Whose turn it is in a chat: the next one's, in the order they came.
    fn turn(&self, id: &str, chat: &str) -> super::Turn {
        let mut turns = self.turns.lock().unwrap_or_else(|e| e.into_inner());
        if turns.len() > 200 {
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
        }
        turns.entry((id.into(), chat.into())).or_default().clone()
    }

    /// Takes a send for this try: its row is written before anything goes, and only one try is under way at a time.
    fn claim(&self, id: &str, s: &Sending) -> Result<Claimed> {
        let service = self.get(id)?.service;
        let body: String = sha2::Sha256::digest(s.body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        let given = s.key.as_deref().map(str::trim).filter(|k| !k.is_empty());
        if given.is_some_and(|k| k.len() > 200) {
            return Err(Error::Invalid("A message's key is 200 characters at most.".into()));
        }
        let (now, fresh) = (now_ms(), uuid::Uuid::new_v4().simple().to_string());
        type Row = (String, String, String, String, Option<String>, Option<String>, i64, Option<String>, String, Option<String>);
        let row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<Row> { Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)) };
        const ROW: &str = "SELECT key, chat, sid, state, msg_chat, msg, at, note, body, known FROM linked_sends WHERE account = ?1";
        self.db.with(|c| {
            // One that is known is remembered beside an earlier one of its chat that is not: it is not that one.
            c.execute(
                "DELETE FROM linked_sends WHERE tried < ?1 OR (tried < ?2 AND state IN ('sent', 'failed') AND NOT EXISTS
                    (SELECT 1 FROM linked_sends other WHERE other.account = linked_sends.account AND other.chat = linked_sends.chat AND other.state NOT IN ('sent', 'failed') AND other.at <= linked_sends.tried))",
                [now - NOT_KNOWN, now - REMEMBERED],
            )?;
            let old = match given {
                Some(key) => c.query_row(&format!("{ROW} AND key = ?2"), [id, key], row).map(Some).or_else(none)?,
                None => c
                    .query_row(&format!("{ROW} AND chat = ?2 AND body = ?3 AND state = 'unknown' AND tried > ?4 ORDER BY at DESC LIMIT 1"), rusqlite::params![id, s.chat, body, now - SECOND_TRY], row)
                    .map(Some)
                    .or_else(none)?,
            };
            let draft = s.draft.as_ref().and_then(|d| serde_json::to_string(d).ok());
            let Some((key, chat, sid, state, msg_chat, msg, at, note, was, known)) = old else {
                let key = given.unwrap_or(&fresh).to_string();
                let sid = sid(&service, id, &s.chat, &key);
                let known = newest_number(c, id, &service, &s.chat)?;
                c.execute(
                    "INSERT INTO linked_sends (account, key, chat, body, sid, state, at, tried, known, draft) VALUES (?1, ?2, ?3, ?4, ?5, 'sending', ?6, ?6, ?7, ?8)",
                    rusqlite::params![id, key, s.chat, body, sid, now, known, draft],
                )?;
                return Ok(Ok(Claimed::Go(Claim { key, sid, again: None, note: None, taken: Vec::new(), known })));
            };
            if chat != s.chat {
                return Ok(Err(Error::Invalid("This message's key was used for another chat already.".into())));
            }
            // What may have arrived is what was sent first: other words are another message.
            if was != body && state != "failed" {
                return Ok(Err(Error::Invalid("This message was changed since it was first sent, and that one may have arrived. Send this one as a new message.".into())));
            }
            match (state.as_str(), msg_chat, msg) {
                ("sent", Some(chat), Some(msg)) => Ok(Ok(Claimed::Already((chat, msg)))),
                ("sent", _, _) => Ok(Err(Error::Invalid("This message was sent already. Look in the chat.".into()))),
                ("sending", _, _) => Ok(Err(Error::Busy("This message is being sent now.".into()))),
                // Nothing of it ever went: this is its first try, whatever it says now.
                ("failed", _, _) => {
                    let known = newest_number(c, id, &service, &s.chat)?;
                    c.execute(
                        "UPDATE linked_sends SET state = 'sending', body = ?3, at = ?4, tried = ?4, known = ?5, draft = ?6 WHERE account = ?1 AND key = ?2",
                        rusqlite::params![id, key, body, now, known, draft],
                    )?;
                    Ok(Ok(Claimed::Go(Claim { key, sid, again: None, note: note.and_then(|n| serde_json::from_str(&n).ok()), taken: Vec::new(), known })))
                }
                _ => {
                    c.execute("UPDATE linked_sends SET state = 'sending', tried = ?3 WHERE account = ?1 AND key = ?2", rusqlite::params![id, key, now])?;
                    let taken = c
                        .prepare("SELECT msg FROM linked_sends WHERE account = ?1 AND (msg_chat = ?2 OR chat = ?2) AND state = 'sent' AND msg IS NOT NULL")?
                        .query_map([id, &s.chat], |r| r.get(0))?
                        .collect::<rusqlite::Result<_>>()?;
                    Ok(Ok(Claimed::Go(Claim { key, sid, again: Some(at), note: note.and_then(|n| serde_json::from_str(&n).ok()), taken, known })))
                }
            }
        })?
    }

    /// Notes something of a send, to have it at a second try.
    pub(super) fn note_send(&self, id: &str, claim: &Claim, note: &Value) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE linked_sends SET note = ?3 WHERE account = ?1 AND key = ?2", [id, &claim.key, &note.to_string()]))?;
        Ok(())
    }

    fn was_sent(&self, id: &str, claim: &Claim, shown: bool, keep: Keep, answer: &Value) -> Result<Place> {
        let kept = keep(self, claim, answer);
        let place = kept.as_ref().ok().cloned();
        self.db.with(|c| {
            c.execute(
                "UPDATE linked_sends SET state = 'sent', msg_chat = ?3, msg = ?4, tried = ?5, draft = NULL, note = NULL WHERE account = ?1 AND key = ?2",
                rusqlite::params![id, claim.key, place.as_ref().map(|p| &p.0), place.as_ref().map(|p| &p.1), now_ms()],
            )
        })?;
        match kept {
            Ok(place) => {
                if shown {
                    self.events.tell("linked.message", Some(id), json!({ "chat": place.0, "mine": true, "id": place.1, "key": claim.key }));
                }
                Ok(place)
            }
            Err(e) => {
                tracing::warn!("a message that was sent could not be kept: {e}");
                Err(Error::Unsure("The message was sent, but Demido could not keep it. Do not send it again.".into()))
            }
        }
    }

    /// It certainly did not go at this try. If an earlier try may have arrived, that is still so.
    fn not_sent(&self, id: &str, claim: &Claim, e: Error) -> Error {
        let state = if claim.again.is_some() { "unknown" } else { "failed" };
        if let Err(e) = self.db.with(|c| c.execute("UPDATE linked_sends SET state = ?3 WHERE account = ?1 AND key = ?2 AND state = 'sending'", [id, &claim.key, state])) {
            tracing::warn!("what became of a message could not be kept: {e}");
        }
        match claim.again {
            Some(_) => Error::Unsure(format!("{e} It is still not known whether the first try arrived. Look in the chat.")),
            None => e,
        }
    }

    fn not_known(&self, id: &str, claim: &Claim, chat: &str, why: Option<String>) -> Result<Place> {
        self.db.with(|c| c.execute("UPDATE linked_sends SET state = 'unknown' WHERE account = ?1 AND key = ?2 AND state = 'sending'", [id, &claim.key]))?;
        // Its own echo may have come before the connection broke: then it was sent.
        if let Some(place) = self.sent_already(id, &claim.key)? {
            return Ok(place);
        }
        self.events.append("linked.not_known", Some(id), json!({ "chat": chat, "key": claim.key }))?;
        let name = self.get(id).map_or("The service", |a| service_name(&a.service));
        Err(Error::Unsure(why.unwrap_or_else(|| {
            format!("{name} did not answer while the message was being sent, so it is not known whether it arrived. Look in the chat. If you send it again from here, it still arrives only once.")
        })))
    }

    /// The message a send became, by its key, once it is known.
    pub(super) fn sent_already(&self, id: &str, key: &str) -> Result<Option<Place>> {
        self.db.with(|c| {
            c.query_row("SELECT msg_chat, msg FROM linked_sends WHERE account = ?1 AND key = ?2 AND state = 'sent' AND msg IS NOT NULL", [id, key], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(Some)
                .or_else(none)
        })
    }

    /// Whether nobody knows what became of a send.
    pub(super) fn still_unknown(&self, id: &str, key: &str) -> Result<bool> {
        self.db.with(|c| c.query_row("SELECT EXISTS (SELECT 1 FROM linked_sends WHERE account = ?1 AND key = ?2 AND state = 'unknown')", [id, key], |r| r.get(0)))
    }

    /// A send known by its id at the service arrived: its echo came, with the message it became.
    pub(super) fn settled(&self, id: &str, sid: &str, chat: &str, msg: &str) -> Result<()> {
        let unknown: Option<String> = self.db.with(|c| {
            let unknown = c.query_row("SELECT key FROM linked_sends WHERE account = ?1 AND sid = ?2 AND state = 'unknown'", [id, sid], |r| r.get(0)).map(Some).or_else(none)?;
            c.execute(
                "UPDATE linked_sends SET state = 'sent', msg_chat = ?3, msg = ?4, tried = ?5, draft = NULL, note = NULL WHERE account = ?1 AND sid = ?2 AND state IN ('sending', 'unknown')",
                rusqlite::params![id, sid, chat, msg, now_ms()],
            )?;
            Ok(unknown)
        })?;
        // The window may still show it as one whose fate is not known.
        if let Some(key) = unknown {
            self.events.tell("linked.message", Some(id), json!({ "chat": chat, "mine": true, "id": msg, "key": key }));
        }
        Ok(())
    }

    /// A message of the person's came in from the service: if it is one whose fate was not known, it is known now.
    pub(super) fn settled_by_line(&self, id: &str, line: &Line) -> Result<()> {
        if !line.mine {
            return Ok(());
        }
        type Row = (String, i64, i64, Option<String>, Option<String>);
        let waiting: Vec<Row> = self.db.with(|c| {
            c.prepare("SELECT sid, at, tried, known, draft FROM linked_sends WHERE account = ?1 AND chat = ?2 AND state = 'unknown' ORDER BY at")?
                .query_map([id, &line.chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                .collect()
        })?;
        for (sid, first, tried, known, draft) in waiting {
            // Where the ids are chosen here, another id is another message, whatever it says.
            if sid == line.id {
                return self.settled(id, &sid, &line.chat, &line.id);
            }
            if sid.starts_with("3EB0") {
                continue;
            }
            let Some(draft) = draft.and_then(|d| serde_json::from_str::<Line>(&d).ok()) else { continue };
            let look = Look {
                known: known.and_then(|k| k.parse().ok()),
                first,
                taken: Vec::new(),
                text: draft.text,
                media: draft.media,
                more: draft.extra.as_ref().and_then(|e| e["more"].as_array()).map_or(0, Vec::len),
                quote: draft.quote.as_ref().and_then(|q| q["id"].as_str().map(str::to_string)),
                topic: draft.extra.as_ref().and_then(|e| e["topic"].as_str().map(str::to_string)),
            };
            // Another send's message is not this one's, though it says the same ("ok", twice).
            let another = self.db.with(|c| c.query_row("SELECT COUNT(*) FROM linked_sends WHERE account = ?1 AND msg_chat = ?2 AND msg = ?3", [id, &line.chat, &line.id], |r| r.get::<_, i64>(0)))? > 0;
            if !another && line.at < tried + SETTLES && look.like(line) == Like::Same {
                return self.settled(id, &sid, &line.chat, &line.id);
            }
        }
        Ok(())
    }

    /// Someone's phone says messages arrived: one whose fate was not known did, and is kept as the sent message it is
    /// (WhatsApp, whose message ids are chosen here).
    pub(super) fn settled_by_receipt(&self, id: &str, ids: &[String]) -> Result<()> {
        for sid in ids {
            let draft: Option<String> = self.db.with(|c| c.query_row("SELECT draft FROM linked_sends WHERE account = ?1 AND sid = ?2 AND state = 'unknown'", [id, sid], |r| r.get(0)).or_else(none))?;
            let Some(mut line) = draft.and_then(|d| serde_json::from_str::<Line>(&d).ok()) else { continue };
            line.id = sid.clone();
            self.keep_line(id, &line)?;
            self.touch(id, &line.chat, &line, false)?;
            self.settled(id, sid, &line.chat, sid)?;
        }
        Ok(())
    }

    /// When Demido starts: what was being sent when it stopped may have arrived.
    pub(super) fn sends_left_halfway(&self) {
        if let Err(e) = self.db.with(|c| c.execute("UPDATE linked_sends SET state = 'unknown' WHERE state = 'sending'", [])) {
            tracing::warn!("what was being sent when Demido stopped could not be looked at: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_send_has_the_same_id_at_every_try_and_another_in_another_chat() {
        for service in ["discord", "telegram", "whatsapp"] {
            let first = sid(service, "a", "100", "k1");
            assert_eq!(first, sid(service, "a", "100", "k1"));
            assert_ne!(first, sid(service, "a", "200", "k1"));
            assert_ne!(first, sid(service, "a", "100", "k2"));
            assert_ne!(first, sid(service, "b", "100", "k1"));
            // Where one part ends and the next begins matters.
            assert_ne!(sid(service, "a", "1001", "k"), sid(service, "a", "100", "1k"));
        }
        assert!(sid("discord", "a", "b", "c").len() <= 25);
        let telegram = sid("telegram", "a", "b", "c");
        assert_eq!(nth_random_id(&telegram, 0).to_string(), telegram);
        assert_ne!(nth_random_id(&telegram, 1), nth_random_id(&telegram, 2));
        let whatsapp = sid("whatsapp", "a", "b", "c");
        assert!(whatsapp.starts_with("3EB0") && whatsapp.len() == 22 && whatsapp.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase()));
    }

    #[test]
    fn a_first_try_is_known_by_what_it_is_and_where_it_is_and_no_clock_is_asked() {
        let look = |more: Value| {
            let mut what = json!({ "text": "ok", "again": 1_000_000_000, "known": "500", "taken": ["503"] });
            what.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            Look::of(&what)
        };
        // By the service's clock an hour before the first try.
        let line = |id: &str| Line { id: id.into(), mine: true, text: "ok".into(), at: 1_000_000_000 - 3_600_000, ..Line::default() };
        let plain = look(json!({}));
        assert_eq!(plain.like(&line("501")), Like::Same);
        assert_eq!(plain.like(&Line { text: " ok\n".into(), ..line("501") }), Like::Same);
        // There before; another send's; someone else's; deleted; other words; an answer; in a topic; with a file.
        let photo = |size: u64, w: u32, h: u32| Some(json!({ "kind": "image", "size": size, "width": w, "height": h }));
        for not in [
            line("500"),
            line("503"),
            Line { mine: false, ..line("501") },
            Line { deleted: true, ..line("501") },
            Line { text: "okay".into(), ..line("501") },
            Line { quote: Some(json!({ "id": "4" })), ..line("501") },
            Line { extra: Some(json!({ "topic": "7" })), ..line("501") },
            Line { media: photo(10, 4, 3), ..line("501") },
        ] {
            assert_eq!(plain.like(&not), Like::Not, "{not:?}");
        }
        // An answer whose message is gone since: nobody can say.
        let answer = look(json!({ "quote": { "id": "4" } }));
        assert_eq!(
            [line("501"), Line { quote: Some(json!({ "id": "4" })), ..line("501") }, Line { quote: Some(json!({ "id": "5" })), ..line("501") }].map(|l| answer.like(&l)),
            [Like::Maybe, Like::Same, Like::Not]
        );
        // Nothing was known before it: then its time says, and the clocks may be apart by some minutes.
        let unknown = look(json!({ "known": null }));
        assert_eq!((unknown.like(&line("501")), unknown.like(&Line { at: 1_000_000_000 - 300_000, ..line("501") })), (Like::Not, Like::Same));
    }

    #[test]
    fn a_file_is_known_by_its_size_and_a_photo_telegram_made_again_by_its_shape() {
        let same = |ours: Value, theirs: Value| same_file((!ours.is_null()).then_some(&ours), (!theirs.is_null()).then_some(&theirs));
        let file = |kind: &str, size: u64| json!({ "kind": kind, "size": size });
        // A picture sent as a document is a picture at Discord; another file of the same kind is another file.
        assert!(same(file("document", 9), file("image", 9)) && !same(file("document", 9), file("document", 8)));
        let photo = |size: u64, w: u32, h: u32| json!({ "kind": "image", "size": size, "width": w, "height": h });
        assert!(same(photo(900, 4000, 3000), photo(200, 1280, 960)) && !same(photo(900, 4000, 3000), photo(200, 960, 1280)));
        assert!(same(json!({ "kind": "gif", "mime": "image/gif", "size": 900 }), json!({ "kind": "gif", "mime": "video/mp4", "size": 80 })));
        let poll = |q: &str| json!({ "kind": "poll", "question": q });
        assert!(same(poll("When?"), poll("When? ")) && !same(poll("When?"), poll("Where?")));
        let card = |n: &str| json!({ "kind": "contact", "name": n });
        assert!(same(card("Mary"), card("Mary")) && !same(card("Mary"), card("Percy")));
        // A link that shows a GIF was sent as words.
        assert!(same(Value::Null, json!({ "kind": "gif" })) && !same(Value::Null, file("gif", 9)) && !same(file("gif", 9), Value::Null));
    }
}
