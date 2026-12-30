//! A chat's messages over time: what is kept, what the service has beside it, and what is missing between the two.
//!
//! Demido keeps every message it hears, and asks a service for older ones a page at a time. While it was off, or not
//! connected, some pass by: then there is a **gap** between two kept messages (`linked_gaps`: after this one, before
//! that one). A gap is noted when an account connects and the service's newest message of a chat is not the newest
//! kept one, when a page of the newest does not reach a kept one, and when one message far back is kept alone (a
//! pinned one). It is filled where the person reads: scrolling back stops at a gap, asks the service for what is in
//! it, page by page, and goes on; a chat just opened has the nearest part of its gap filled behind.
//!
//! What a service gives of a message kept already is newer than what was kept: its words, its reactions, whether it was
//! changed or is pinned; and a message missing from the middle of a page was deleted. Only what happened here since the
//! page was asked for is newer still, and stays.
//!
//! A message's place in its chat is (when, id): Telegram's times are whole seconds, so several messages share one, and
//! its ids, which are numbers, put them in order. WhatsApp's ids say nothing: there the order they came in does.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Heard, LINE_COLUMNS, Line, Linked, line_row};
use crate::{Error, Result, now_ms};

/// How many messages a list gives at most, and how many a service gives a page.
const LISTED: usize = 200;
pub(super) const PAGE: usize = 50;
/// Fewer than this after a gap are not a screenful: what is before the gap is given too, and the gap marked.
const SCREEN: usize = 50;
/// How many pages of a gap are filled behind when a chat is opened, and the pause between them.
const BEHIND: usize = 4;
const BETWEEN: Duration = Duration::from_secs(1);
/// How many chats that got messages while Demido was away are read when it is back.
const CAUGHT_UP: usize = 20;
/// How long a change heard live is remembered, to keep an older page from undoing it.
const LIVE: i64 = 10 * 60 * 1000;
/// How long a change to a message that is not here waits for it.
const EARLY: i64 = 60 * 60 * 1000;

/// What puts messages of one time in order, in the database: the number an id is, longer ones later; nothing for an id
/// that is not a number, and for a secret chat's (random).
const LONG: &str = "CASE WHEN id GLOB '*[^0-9]*' OR chat LIKE 'secret:%' THEN 0 ELSE length(id) END";
const NAMED: &str = "CASE WHEN id GLOB '*[^0-9]*' OR chat LIKE 'secret:%' THEN '' ELSE id END";

/// Where a message is in its chat.
#[derive(Clone, Debug)]
pub struct Mark {
    pub at: i64,
    pub id: String,
}

impl Mark {
    pub fn of(line: &Line) -> Self {
        Self { at: line.at, id: line.id.clone() }
    }

    /// Before anything at this time.
    fn at(at: i64) -> Self {
        Self { at, id: String::new() }
    }

    /// As `PLACE` says it in the database.
    fn key(&self) -> (i64, usize, &str) {
        if number(&self.id).is_some() { (self.at, self.id.len(), &self.id) } else { (self.at, 0, "") }
    }
}

impl PartialEq for Mark {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Mark {}

impl PartialOrd for Mark {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Mark {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

/// Messages missing between two places.
#[derive(Clone, Debug, PartialEq)]
struct Gap {
    after: Mark,
    before: Mark,
}

/// A chat's newest message at the service, as it says when an account connects.
#[derive(Clone, Debug)]
pub struct Newest {
    pub chat: String,
    pub mark: Mark,
    /// The message itself comes too (`Heard::Said`); else only its id is known.
    pub given: bool,
    /// Up to where the person read, where the service says, for a chat to be read now if it has something new.
    pub read: Option<String>,
}

/// A page of a chat, as a service gave it.
struct Page {
    lines: Vec<Line>,
    /// Whether the chat may go on before it.
    more: bool,
    /// When it was asked for: what was heard since is newer.
    asked: i64,
    /// The last message kept before it was asked for (its row): those kept since cannot be missing from it.
    kept: i64,
}

/// A message this new may not be in a page yet, and is not taken for deleted.
const SETTLES: i64 = 5 * 60 * 1000;

fn number(id: &str) -> Option<u64> {
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.parse().ok()).flatten()
}

/// A Telegram channel or big group: the only chats there whose message ids are their own (Telegram's API adds this
/// much to their ids). A small group's id may begin with the same digits.
pub(super) fn is_channel(chat: &str) -> bool {
    chat.parse::<i64>().is_ok_and(|c| c <= -1_000_000_000_000)
}

impl Linked {
    /// The newest kept messages before a place and not before another, the oldest first. Messages of one time are never
    /// parted: the next page is asked for by time.
    fn kept_between(&self, id: &str, chat: &str, topic: Option<&str>, before: Option<&Mark>, from: Option<&Mark>) -> Result<Vec<Line>> {
        let (before, from) = (before.cloned().unwrap_or(Mark::at(i64::MAX)), from.cloned().unwrap_or(Mark::at(i64::MIN)));
        let ((b_at, b_long, b_named), (f_at, f_long, f_named)) = (before.key(), from.key());
        let there = format!(
            "FROM linked_messages WHERE account = ?1 AND chat = ?2 AND at <= ?3 AND at >= ?6 AND (at, {LONG}, {NAMED}) < (?3, ?4, ?5) AND (at, {LONG}, {NAMED}) >= (?6, ?7, ?8)
             AND (?9 IS NULL OR COALESCE(json_extract(extra, '$.topic'), '1') = ?9)"
        );
        self.db.with(|c| {
            let first: Option<i64> = c
                .query_row(
                    &format!("SELECT at {there} ORDER BY at DESC LIMIT 1 OFFSET {}", LISTED - 1),
                    rusqlite::params![id, chat, b_at, b_long as i64, b_named, f_at, f_long as i64, f_named, topic],
                    |r| r.get(0),
                )
                .map(Some)
                .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?;
            let (f_at, f_long, f_named) = match first {
                Some(at) if at > f_at => (at, 0, ""),
                _ => (f_at, f_long, f_named),
            };
            c.prepare(&format!("SELECT {LINE_COLUMNS} {there} ORDER BY at, {LONG}, {NAMED}, rowid"))?
                .query_map(rusqlite::params![id, chat, b_at, b_long as i64, b_named, f_at, f_long as i64, f_named, topic], line_row)?
                .collect()
        })
    }

    /// A chat's messages, the oldest first: the newest 200, or the 200 before a time.
    pub(crate) fn kept(&self, id: &str, chat: &str, before: Option<i64>) -> Result<Vec<Line>> {
        self.kept_between(id, chat, None, before.map(Mark::at).as_ref(), None)
    }

    /// The same of a forum's topic.
    pub(super) fn kept_in_topic(&self, id: &str, chat: &str, topic: &str, before: Option<i64>) -> Result<Vec<Line>> {
        self.kept_between(id, chat, Some(topic), before.map(Mark::at).as_ref(), None)
    }

    /// These of a chat's messages, by their ids, as they are kept now. One that is not kept is left out.
    pub(crate) fn these(&self, id: &str, chat: &str, ids: &[&str]) -> Result<Vec<Line>> {
        self.get(id)?;
        self.db.with(|c| {
            c.prepare(&format!("SELECT {LINE_COLUMNS} FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id IN (SELECT value FROM json_each(?3)) ORDER BY at, {LONG}, {NAMED}, rowid"))?
                .query_map(rusqlite::params![id, chat, json!(ids).to_string()], line_row)?
                .collect()
        })
    }

    /// The oldest or the newest kept message of a chat, or of its topic.
    pub(super) fn end_of(&self, id: &str, chat: &str, topic: Option<&str>, newest: bool) -> Result<Option<Line>> {
        let way = if newest { "DESC" } else { "ASC" };
        self.db.with(|c| {
            c.query_row(
                &format!(
                    "SELECT {LINE_COLUMNS} FROM linked_messages WHERE account = ?1 AND chat = ?2 AND (?3 IS NULL OR COALESCE(json_extract(extra, '$.topic'), '1') = ?3)
                     ORDER BY at {way}, {LONG} {way}, {NAMED} {way}, rowid {way} LIMIT 1"
                ),
                rusqlite::params![id, chat, topic],
                line_row,
            )
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })
    }

    /// The kept message right before a place, in a chat or its topic. Where messages have numbers, a line Demido made (a
    /// call) is none of them.
    fn kept_before(&self, id: &str, chat: &str, topic: Option<&str>, place: &Mark) -> Result<Option<Mark>> {
        let (at, long, named) = place.key();
        self.db.with(|c| {
            c.query_row(
                &format!(
                    "SELECT at, id FROM linked_messages WHERE account = ?1 AND chat = ?2 AND at <= ?3 AND (at, {LONG}, {NAMED}) < (?3, ?4, ?5) AND (?4 = 0 OR {LONG} > 0)
                     AND (?6 IS NULL OR COALESCE(json_extract(extra, '$.topic'), '1') = ?6)
                     ORDER BY at DESC, {LONG} DESC, {NAMED} DESC, rowid DESC LIMIT 1"
                ),
                rusqlite::params![id, chat, at, long as i64, named, topic],
                |r| Ok(Mark { at: r.get(0)?, id: r.get(1)? }),
            )
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })
    }

    /// The oldest kept message a service can be asked for those before: at Telegram and Discord not a line Demido made (a
    /// call), whose id they do not know.
    fn oldest_asked(&self, id: &str, chat: &str, topic: Option<&str>) -> Result<Option<Line>> {
        let Some(oldest) = self.end_of(id, chat, topic, false)? else { return Ok(None) };
        if number(&oldest.id).is_some() || self.get(id)?.service == "whatsapp" {
            return Ok(Some(oldest));
        }
        let first = self.db.with(|c| {
            c.query_row(
                &format!(
                    "SELECT id FROM linked_messages WHERE account = ?1 AND chat = ?2 AND {LONG} > 0 AND (?3 IS NULL OR COALESCE(json_extract(extra, '$.topic'), '1') = ?3)
                     ORDER BY at, {LONG}, {NAMED} LIMIT 1"
                ),
                rusqlite::params![id, chat, topic],
                |r| r.get::<_, String>(0),
            )
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })?;
        first.map(|first| self.one(id, chat, &first)).transpose()
    }

    /* ───────── gaps ───────── */

    /// A chat's gaps (or a topic's), the newest first.
    fn gaps(&self, id: &str, chat: &str, topic: Option<&str>) -> Result<Vec<Gap>> {
        let mut gaps: Vec<Gap> = self.db.with(|c| {
            c.prepare("SELECT after_at, after_id, before_at, before_id FROM linked_gaps WHERE account = ?1 AND chat = ?2 AND topic = ?3")?
                .query_map([id, chat, topic.unwrap_or_default()], |r| Ok(Gap { after: Mark { at: r.get(0)?, id: r.get(1)? }, before: Mark { at: r.get(2)?, id: r.get(3)? } }))?
                .collect()
        })?;
        gaps.sort_by(|a, b| b.before.cmp(&a.before));
        Ok(gaps)
    }

    fn put_gap(&self, id: &str, chat: &str, topic: Option<&str>, gap: &Gap) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "INSERT OR REPLACE INTO linked_gaps (account, chat, topic, after_at, after_id, before_at, before_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![id, chat, topic.unwrap_or_default(), gap.after.at, gap.after.id, gap.before.at, gap.before.id],
            )
        })?;
        Ok(())
    }

    /// Everything from one place (the chat's beginning, without one) to another (now, without one) is kept: the gaps
    /// there are closed, or made as much smaller.
    fn covered(&self, id: &str, chat: &str, topic: Option<&str>, from: Option<&Mark>, to: Option<&Mark>) -> Result<()> {
        for gap in self.gaps(id, chat, topic)? {
            if to.is_some_and(|to| gap.before > *to) || from.is_some_and(|from| gap.before <= *from) {
                continue;
            }
            self.db.with(|c| {
                c.execute(
                    "DELETE FROM linked_gaps WHERE account = ?1 AND chat = ?2 AND topic = ?3 AND after_at = ?4 AND after_id = ?5",
                    rusqlite::params![id, chat, topic.unwrap_or_default(), gap.after.at, gap.after.id],
                )
            })?;
            if let Some(from) = from.filter(|from| **from > gap.after) {
                self.put_gap(id, chat, topic, &Gap { before: from.clone(), after: gap.after })?;
            }
        }
        Ok(())
    }

    /// An account connected, and says each chat's newest message: where it is not the newest kept one, messages were
    /// missed. Answers the chats to read now, the newest first.
    pub(super) fn newest_heard(&self, id: &str, all: Vec<Newest>) -> Result<Vec<Newest>> {
        let mut behind = Vec::new();
        for newest in all {
            let Some(kept) = self.end_of(id, &newest.chat, None, true)? else {
                // A chat of which nothing is kept: read when it is opened, or now, if it has something not read.
                if newest.read.as_deref().is_some_and(|r| number(r) < number(&newest.mark.id)) {
                    behind.push(newest);
                }
                continue;
            };
            let kept = Mark::of(&kept);
            if match (number(&newest.mark.id), number(&kept.id)) {
                (Some(theirs), Some(ours)) => theirs <= ours,
                // A line Demido made (a call): its time says.
                _ => newest.mark.at <= kept.at,
            } {
                continue;
            }
            // Before the newest one when it comes with this, else before whatever comes after it.
            let before = match number(&newest.mark.id) {
                Some(n) if !newest.given => Mark { at: newest.mark.at, id: (n + 1).to_string() },
                _ => newest.mark.clone(),
            };
            let mut topics: Vec<Option<String>> = vec![None];
            let forum = self
                .db
                .with(|c| c.query_row("SELECT COALESCE(json_extract(extra, '$.forum'), 0) FROM linked_chats WHERE account = ?1 AND id = ?2", [id, &newest.chat], |r| r.get::<_, i64>(0)).or(Ok(0)))?;
            if forum != 0 {
                topics.extend(self.db.with(|c| {
                    c.prepare("SELECT DISTINCT COALESCE(json_extract(extra, '$.topic'), '1') FROM linked_messages WHERE account = ?1 AND chat = ?2")?
                        .query_map([id, &newest.chat], |r| r.get::<_, Option<String>>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })?);
            }
            for topic in topics {
                let Some(last) = self.end_of(id, &newest.chat, topic.as_deref(), true)? else { continue };
                self.put_gap(id, &newest.chat, topic.as_deref(), &Gap { after: Mark::of(&last), before: before.clone() })?;
            }
            behind.push(newest);
        }
        behind.retain(|n| n.read.is_some());
        behind.sort_by_key(|n| std::cmp::Reverse(n.mark.at));
        behind.truncate(CAUGHT_UP);
        Ok(behind)
    }

    /// Keeps one message far from the others (a pinned one, a comment): what is between it and them is missing.
    pub(super) fn keep_alone(&self, id: &str, line: &Line) -> Result<()> {
        let (oldest, newest) = (self.end_of(id, &line.chat, None, false)?, self.end_of(id, &line.chat, None, true)?);
        if !self.keep_line(id, line)? {
            return Ok(());
        }
        let (Some(oldest), Some(newest)) = (oldest, newest) else { return Ok(()) };
        let (mark, oldest, newest) = (Mark::of(line), Mark::of(&oldest), Mark::of(&newest));
        if mark < oldest {
            self.put_gap(id, &line.chat, None, &Gap { after: mark, before: oldest })?;
        } else if mark > newest && !self.gaps(id, &line.chat, None)?.iter().any(|g| g.after == newest) {
            self.put_gap(id, &line.chat, None, &Gap { after: newest, before: mark })?;
        }
        Ok(())
    }

    /// Marks, in a list that goes over gaps, the message before each: what comes after it is missing.
    fn mark_gaps(lines: &mut [Line], gaps: &[Gap]) {
        for gap in gaps {
            if let Some(last) = lines.iter_mut().rev().find(|l| Mark::of(l) < gap.before) {
                last.gap = true;
            }
        }
    }

    /* ───────── pages ───────── */

    /// Something changed in a message, heard live: a page asked for before this is older.
    pub(super) fn changed_live(&self, id: &str, chat: &str, msg: &str) {
        let now = now_ms();
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if live.len() > 1000 {
            live.retain(|_, at| now - *at < LIVE);
        }
        live.insert((id.into(), chat.into(), msg.into()), now);
    }

    fn changed_since(&self, id: &str, chat: &str, msg: &str, since: i64) -> bool {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).get(&(id.to_string(), chat.to_string(), msg.to_string())).is_some_and(|at| *at >= since)
    }

    /// Keeps a message as the service has it now. Whether it was not kept before.
    fn keep_fresh(&self, id: &str, service: &str, line: &Line, asked: i64) -> Result<bool> {
        // What was said of it before the page was asked for is in the page.
        self.early.lock().unwrap_or_else(|e| e.into_inner()).retain(|((a, c, m), at, _)| !(*at < asked && a == id && *c == line.chat && *m == line.id));
        if self.keep_line(id, line)? {
            return Ok(true);
        }
        if self.changed_since(id, &line.chat, &line.id, asked) {
            return Ok(false);
        }
        // A WhatsApp channel's posts say their counts, not whether the person reacted, pinned or not.
        let whole = service != "whatsapp";
        let reactions = Value::from(line.reactions.clone()).to_string();
        self.db.with(|c| {
            // One that was taken for deleted, and is still at the service, was not.
            if whole && !line.deleted {
                c.execute(
                    "UPDATE linked_messages SET deleted = 0, media = ?4, quote = ?5, raw = ?6, extra = COALESCE(?7, extra) WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 1",
                    rusqlite::params![
                        id,
                        line.chat,
                        line.id,
                        line.media.as_ref().map(Value::to_string),
                        line.quote.as_ref().map(Value::to_string),
                        line.raw,
                        line.extra.as_ref().map(Value::to_string)
                    ],
                )?;
            }
            c.execute(
                "UPDATE linked_messages SET text = ?4, edited = CASE WHEN ?5 THEN ?6 ELSE MAX(edited, ?6) END, pinned = CASE WHEN ?5 THEN ?7 ELSE pinned END,
                    reactions = CASE WHEN ?5 THEN ?8 ELSE reactions END, raw = COALESCE(?9, raw)
                 WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 0",
                rusqlite::params![id, line.chat, line.id, line.text, whole, line.edited as i64, line.pinned as i64, reactions, line.raw],
            )
        })?;
        Ok(false)
    }

    /// Keeps a page a service gave of a chat (or a topic): the newest, or those before a place. Answers what was not
    /// kept before.
    fn keep_page(&self, id: &str, chat: &str, topic: Option<&str>, before: Option<&Mark>, page: Page) -> Result<Vec<Line>> {
        let Page { mut lines, more, asked, kept } = page;
        let service = self.get(id)?.service;
        // Asked as a topic's, it is that topic's, whatever it says of itself.
        if let Some(topic) = topic.filter(|t| *t != "1") {
            for line in lines.iter_mut().filter(|l| l.extra.as_ref().is_none_or(|e| e["topic"].is_null())) {
                line.extra.get_or_insert_with(|| json!({}))["topic"] = json!(topic);
            }
        }
        lines.sort_by_key(Mark::of);
        let end = !more;
        let mut new: Vec<Line> = Vec::new();
        for line in &lines {
            if self.keep_fresh(id, &service, line, asked)? {
                new.push(line.clone());
            }
        }
        let Some(oldest) = lines.first().map(Mark::of) else {
            // Nothing there: the chat begins here.
            if end {
                self.covered(id, chat, topic, None, before)?;
            }
            return Ok(new);
        };
        let newest = (before.is_none() && service != "whatsapp").then_some(kept);
        self.missing_were_deleted(id, chat, topic, &lines, asked, newest)?;
        self.covered(id, chat, topic, (!end).then_some(&oldest), before)?;
        // A page whose oldest message was not here does not reach what is kept before it, and what is between the two is
        // missing. The newest of the chat may be here all the same: heard live, before what was missed was asked for.
        if !end
            && new.first().is_some_and(|first| first.id == lines[0].id)
            && let Some(prev) = self.kept_before(id, chat, topic, &oldest)?
            && !number(&prev.id).zip(number(&oldest.id)).is_some_and(|(prev, next)| prev + 1 == next)
            && !self.gaps(id, chat, topic)?.iter().any(|g| g.before > prev && g.after < oldest)
        {
            self.put_gap(id, chat, topic, &Gap { after: prev, before: oldest })?;
        }
        Ok(new)
    }

    /// A kept message whose number is between those of a page, and is not in it, is no longer at the service: it was
    /// deleted while Demido did not hear it. So is one after the last of the chat's newest page (`newest`: the last row
    /// kept when it was asked for), unless it came only just before.
    fn missing_were_deleted(&self, id: &str, chat: &str, topic: Option<&str>, lines: &[Line], asked: i64, newest: Option<i64>) -> Result<()> {
        // A topic's page says nothing of the other topics.
        if topic.is_some() {
            return Ok(());
        }
        let there: HashSet<u64> = lines.iter().filter_map(|l| number(&l.id)).collect();
        let (Some(first), Some(last)) = (there.iter().min(), there.iter().max()) else { return Ok(()) };
        let times = (lines.iter().map(|l| l.at).min().unwrap_or(0), lines.iter().map(|l| l.at).max().unwrap_or(0));
        let kept: Vec<(String, i64, i64)> = self.db.with(|c| {
            c.prepare("SELECT id, at, rowid FROM linked_messages WHERE account = ?1 AND chat = ?2 AND at >= ?3 AND (at <= ?4 OR ?5) AND deleted = 0")?
                .query_map(rusqlite::params![id, chat, times.0, times.1, newest.is_some()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })?;
        for (msg, at, row) in kept {
            let Some(n) = number(&msg) else { continue };
            let within = n < *last || newest.is_some_and(|kept| row <= kept && at < asked - SETTLES);
            if n > *first && within && !there.contains(&n) && !self.changed_since(id, chat, &msg, asked) {
                self.heard(id, Heard::Deleted { chat: chat.into(), id: msg })?;
            }
        }
        Ok(())
    }

    /// How a service is asked for a chat's page: the newest, or those before a message. `None`: it gives none (WhatsApp's
    /// chats: what came is what there is, and older ones are asked of the phone).
    fn page_order(service: &str, chat: &str, topic: Option<&str>, before: Option<&str>) -> Option<Value> {
        match (service, before) {
            ("whatsapp", _) if !chat.ends_with("@newsletter") => None,
            // A WhatsApp channel's posts are WhatsApp's to give, not the phone's (G38).
            ("whatsapp", None) => Some(json!({ "do": "channel_posts", "chat": chat })),
            (_, None) if topic.is_none() => Some(json!({ "do": "history", "chat": chat })),
            (_, before) => Some(json!({ "do": "older", "chat": chat, "topic": topic, "id": before })),
        }
    }

    /// Asks a service for a page and keeps it. What was not kept before.
    async fn page(&self, id: &str, chat: &str, topic: Option<&str>, before: Option<&Mark>) -> Result<Vec<Line>> {
        let service = self.get(id)?.service;
        let Some(what) = Self::page_order(&service, chat, topic, before.map(|b| b.id.as_str())) else { return Ok(Vec::new()) };
        let asked = now_ms();
        let kept = self.db.with(|c| c.query_row("SELECT COALESCE(MAX(rowid), 0) FROM linked_messages", [], |r| r.get(0)))?;
        let answer = self.ask(id, what, Duration::from_secs(60)).await?;
        let lines = Self::lines_of(&answer);
        // A page that is not full is the chat's first, where the service does not say (some leave out what is not shown).
        let more = answer["more"].as_bool().unwrap_or(lines.len() >= PAGE);
        self.keep_page(id, chat, topic, before, Page { lines, more, asked, kept })
    }

    /// The chat's messages as they are kept now: the newest 200, from the last gap on; with too few after it, those before
    /// it too, the gap marked.
    pub(super) fn newest(&self, id: &str, chat: &str, topic: Option<&str>) -> Result<Vec<Line>> {
        let gaps = self.gaps(id, chat, topic)?;
        if let Some(gap) = gaps.first() {
            let lines = self.kept_between(id, chat, topic, None, Some(&gap.before))?;
            if lines.len() >= SCREEN {
                return Ok(lines);
            }
        }
        let mut lines = self.kept_between(id, chat, topic, None, None)?;
        Self::mark_gaps(&mut lines, &gaps);
        Ok(lines)
    }

    /// A chat's messages (or a topic's), the oldest first: what was kept, or with `fresh` the newest from the service too.
    pub(super) async fn read_lines(&self, id: &str, chat: &str, topic: Option<&str>, fresh: bool) -> Result<Vec<Line>> {
        self.get(id)?;
        // A secret chat has no history at Telegram: what came is all there is (G45).
        if fresh && !chat.starts_with("secret:") {
            self.page(id, chat, topic, None).await?;
            // The newest names the chat in the list, as the services' own apps show it (not counted unread).
            if topic.is_none()
                && let Some(newest) = self.end_of(id, chat, None, true)?
            {
                self.touch(id, chat, &newest, false)?;
            }
            self.fill_behind(id, chat, topic)?;
        }
        self.newest(id, chat, topic)
    }

    /// Fills the nearest part of a chat's last gap behind the person who opened it, gently.
    fn fill_behind(&self, id: &str, chat: &str, topic: Option<&str>) -> Result<()> {
        if self.gaps(id, chat, topic)?.is_empty() {
            return Ok(());
        }
        let Some(me) = self.shared() else { return Ok(()) };
        let key = (id.to_string(), chat.to_string(), topic.unwrap_or_default().to_string());
        if !self.filling.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone()) {
            return Ok(());
        }
        tokio::spawn(async move {
            let (id, chat, topic) = (&key.0, &key.1, Some(key.2.as_str()).filter(|t| !t.is_empty()));
            for _ in 0..BEHIND {
                tokio::time::sleep(BETWEEN.mul_f64(me.pace_scale)).await;
                let Some(gap) = me.gaps(id, chat, topic).ok().and_then(|g| g.into_iter().next()) else { break };
                match me.page(id, chat, topic, Some(&gap.before)).await {
                    Ok(_) => me.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": "all" })),
                    Err(e) => {
                        tracing::info!("the messages missed in a chat are asked for again when it is read: {e}");
                        break;
                    }
                }
            }
            me.filling.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        });
        Ok(())
    }

    /// Reads the chats that got messages while Demido was away, one after another, so that the list says so.
    pub(super) fn catch_up(&self, id: &str, behind: Vec<Newest>) {
        let Some(me) = self.shared().filter(|_| !behind.is_empty()) else { return };
        let id = id.to_string();
        tokio::spawn(async move {
            for newest in behind {
                let new = match me.page(&id, &newest.chat, None, None).await {
                    Ok(new) => new,
                    // Asked too much for now: the others are left until they are opened too.
                    Err(e @ Error::TooFast { .. }) => {
                        tracing::info!("the chats that got messages while Demido was away are read when they are opened: {e}");
                        return;
                    }
                    Err(e) => {
                        tracing::info!("a chat could not be caught up with now, and is read when it is opened: {e}");
                        continue;
                    }
                };
                let read = newest.read.as_deref().and_then(number).unwrap_or(0);
                let unread = new.iter().filter(|l| !l.mine && number(&l.id).is_some_and(|n| n > read)).count();
                let kept = me.end_of(&id, &newest.chat, None, true).and_then(|last| match last {
                    Some(last) => {
                        me.touch(&id, &newest.chat, &last, false)?;
                        me.db.with(|c| c.execute("UPDATE linked_chats SET unread = unread + ?3 WHERE account = ?1 AND id = ?2", rusqlite::params![id, newest.chat, unread as i64])).map(|_| ())
                    }
                    None => Ok(()),
                });
                if let Err(e) = kept {
                    tracing::warn!("what a chat got while Demido was away could not be counted: {e}");
                }
                me.events.tell("linked.message", Some(&id), json!({ "chat": newest.chat, "mine": unread == 0, "changed": "all" }));
                tokio::time::sleep(BETWEEN.mul_f64(me.pace_scale)).await;
            }
        });
    }

    /// Older messages of a chat (or a topic) than a time: the kept ones, back to the next gap; what is missing there is
    /// asked of the service first, and when none are left, 50 more. When the service cannot be asked, the kept ones
    /// before the gap are given, and the gap marked.
    pub(super) async fn read_older(&self, id: &str, chat: &str, topic: Option<&str>, before: i64) -> Result<Vec<Line>> {
        let place = Mark::at(before);
        if chat.starts_with("secret:") {
            return self.kept_between(id, chat, topic, Some(&place), None);
        }
        // What a page brings of the very time asked before: the window does not have it, and could not ask for it.
        let mut beside: Vec<Line> = Vec::new();
        // A page may bring only what is marked deleted, or what is there already: a few are asked for at most.
        for _ in 0..4 {
            let gaps = self.gaps(id, chat, topic)?;
            let gap = gaps.iter().find(|g| g.before.at <= before);
            let mut lines = self.kept_between(id, chat, topic, Some(&place), gap.map(|g| &g.before))?;
            if !lines.is_empty() || !beside.is_empty() {
                lines.append(&mut beside);
                return Ok(lines);
            }
            let (from, filling) = match gap {
                Some(gap) => (gap.before.clone(), true),
                None => match self.oldest_asked(id, chat, topic)? {
                    Some(oldest) => {
                        // WhatsApp's phone is asked, and sends them as they come.
                        if self.get(id)?.service == "whatsapp" && !chat.ends_with("@newsletter") {
                            self.ask(id, json!({ "do": "older", "chat": chat, "id": oldest.id, "mine": oldest.mine, "at": oldest.at }), Duration::from_secs(60)).await?;
                            return Ok(Vec::new());
                        }
                        (Mark::of(&oldest), false)
                    }
                    None => return Ok(Vec::new()),
                },
            };
            match self.page(id, chat, topic, Some(&from)).await {
                Ok(new) if new.is_empty() && !filling => return Ok(Vec::new()),
                Ok(new) => beside.extend(new.into_iter().filter(|l| l.at == before)),
                // Not now: what is kept before the gap is better than nothing.
                Err(e) => {
                    let mut lines = self.kept_between(id, chat, topic, Some(&place), None)?;
                    if lines.is_empty() {
                        return Err(e);
                    }
                    Self::mark_gaps(&mut lines, &gaps);
                    return Ok(lines);
                }
            }
        }
        Ok(beside)
    }

    /* ───────── what came before its message ───────── */

    /// A change to a message that is not kept (yet): remembered for a while, and done when the message comes. A phone's
    /// receipt may be here before the answer to the sending it is of, a reaction before the history that holds its message.
    pub(super) fn too_early(&self, id: &str, chat: &str, msg: &str, change: Heard) {
        let mut early = self.early.lock().unwrap_or_else(|e| e.into_inner());
        while early.len() >= 2000 {
            early.pop_front();
        }
        early.push_back(((id.into(), chat.into(), msg.into()), now_ms(), change));
    }

    /// A message was just kept: what was said of it before it came.
    pub(super) fn not_too_early(&self, id: &str, chat: &str, msg: &str) -> Result<()> {
        let changes: Vec<Heard> = {
            let mut early = self.early.lock().unwrap_or_else(|e| e.into_inner());
            if early.is_empty() {
                return Ok(());
            }
            let (mut changes, oldest) = (Vec::new(), now_ms() - EARLY);
            // A channel's ids are its own, and a deletion said with no chat is none of theirs.
            let own_ids = is_channel(chat) || chat.starts_with("secret:");
            early.retain(|((a, c, m), at, change)| {
                let of = a == id && m == msg && (c == chat || (c.is_empty() && !own_ids));
                if of && *at >= oldest {
                    changes.push(change.clone());
                }
                !of
            });
            changes
        };
        for change in changes {
            let change = match change {
                // Said with no chat, as Telegram does outside channels.
                Heard::Deleted { chat: any, .. } if any.is_empty() => Heard::Deleted { chat: chat.into(), id: msg.into() },
                change => change,
            };
            self.heard(id, change)?;
        }
        Ok(())
    }
}
