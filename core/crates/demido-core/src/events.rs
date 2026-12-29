//! The log of what happened.
//!
//! Every change the core makes is appended here and sent to whoever is listening. Nothing is ever edited.
//! The window uses it to stay current, the command line to follow along, and you to see what was done.
//! Each event has a number that only goes up, so a listener that reconnects can ask for "everything after".

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::broadcast;
use utoipa::ToSchema;

use crate::db::Db;
use crate::{Result, now_ms};

#[derive(Clone, Debug, Default, Serialize, Deserialize, ToSchema)]
pub struct Event {
    /// Its place in the log. Only goes up.
    pub seq: i64,
    pub id: String,
    /// When, in milliseconds since 1970.
    pub at: i64,
    /// What happened, for example `setting.changed`.
    pub kind: String,
    /// What it is about, for example a setting's id.
    pub subject: Option<String>,
    #[schema(value_type = Object)]
    pub data: Value,
}

/// Told, and not kept, to a listener that something was said which it did not hear, and will not be given again: it
/// reads anew whatever it shows. `data.missed` is how many it missed, as far as that is known.
pub const MISSED: &str = "events.missed";

/// Told, and not kept, to a listener at once and then every few seconds: the connection is alive, and it was given
/// everything up to the number in `data.upto`.
pub const HERE: &str = "events.here";

/// How far a listener may fall behind before something is lost to it.
const HELD_FOR_A_LISTENER: usize = 1024;

/// How many events a listener that was away is given again at most. One that missed more is told so, and is given the
/// newest: it reads what it shows anew, and the whole log is there to be asked for (`GET /api/v1/events`).
const GIVEN_AGAIN: u32 = 1000;

pub struct EventLog {
    db: Arc<Db>,
    live: broadcast::Sender<Event>,
    /// Held while an event is written down and told, so that they are told in the order of their numbers: a listener
    /// takes a number it is past for one it has heard.
    in_order: std::sync::Mutex<()>,
}

/// A listener that is given what it missed (`EventLog::follow`).
struct Follower {
    log: Arc<EventLog>,
    ear: broadcast::Receiver<Event>,
    /// Read from the log, to be given before anything new.
    first: std::collections::VecDeque<Event>,
    /// The number of the last stored event it was given.
    upto: i64,
}

impl Follower {
    async fn next(&mut self) -> Option<Event> {
        loop {
            if let Some(e) = self.first.pop_front() {
                return Some(e);
            }
            match self.ear.recv().await {
                // News that is told and not kept (progress) has no place in the log.
                Ok(e) if e.seq == 0 => return Some(e),
                Ok(e) if e.seq > self.upto => {
                    self.upto = e.seq;
                    return Some(e);
                }
                // It was among those read from the log.
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(missed)) => self.catches_up(missed),
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    /// Reads what was stored since the last one it was given. `lost`: how many went by unheard while it listened.
    fn catches_up(&mut self, mut lost: u64) {
        if lost > 0 {
            // What still waits to be heard goes with the rest: after what is read from the log now it would be old news,
            // words of an answer that came after its end.
            lost += self.ear.len() as u64;
            self.ear = self.log.listen();
        }
        let newest = self.log.newest().unwrap_or(self.upto);
        // Its number is from a log that is no longer here (a backup was put back): what it knows is from another time.
        let another_log = newest < self.upto;
        let from = if another_log { newest } else { self.upto.max(newest - i64::from(GIVEN_AGAIN)) };
        if lost > 0 || another_log || from > self.upto {
            let missed = lost.max((from - self.upto).max(0) as u64);
            self.first.push_back(Event { seq: 0, id: String::new(), at: now_ms(), kind: MISSED.into(), subject: None, data: serde_json::json!({ "missed": missed }) });
        }
        self.first.extend(self.log.after(from, GIVEN_AGAIN).unwrap_or_default());
        self.upto = self.first.back().map_or(from, |e| e.seq.max(from));
    }
}

impl EventLog {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db, live: broadcast::channel(HELD_FOR_A_LISTENER).0, in_order: std::sync::Mutex::new(()) }
    }

    /// Writes one event down and tells the listeners.
    pub fn append(&self, kind: &str, subject: Option<&str>, data: Value) -> Result<Event> {
        let (id, at, text) = (uuid::Uuid::now_v7().to_string(), now_ms(), data.to_string());
        let _in_order = self.in_order.lock().unwrap_or_else(|e| e.into_inner());
        let seq = self.db.with(|c| {
            c.execute("INSERT INTO events (id, at, kind, subject, data) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![id, at, kind, subject, text])?;
            Ok(c.last_insert_rowid())
        })?;
        let event = Event { seq, id, at, kind: kind.to_string(), subject: subject.map(str::to_string), data };
        let _ = self.live.send(event.clone()); // nobody listening is not an error
        Ok(event)
    }

    /// Says something to whoever is listening now, and keeps nothing. For progress: a download reports
    /// several times a second, and that is news, not history. Such an event has no number (`seq` 0) and no
    /// id, and a client that reconnects does not get it again.
    pub fn tell(&self, kind: &str, subject: Option<&str>, data: Value) {
        let _ = self.live.send(Event { seq: 0, id: String::new(), at: now_ms(), kind: kind.to_string(), subject: subject.map(str::to_string), data });
    }

    /// Up to `limit` events with a number greater than `seq`, oldest first.
    pub fn after(&self, seq: i64, limit: u32) -> Result<Vec<Event>> {
        self.db.with(|c| {
            let mut q = c.prepare("SELECT seq, id, at, kind, subject, data FROM events WHERE seq > ?1 ORDER BY seq LIMIT ?2")?;
            let rows = q.query_map(rusqlite::params![seq, limit], |r| {
                let data: String = r.get(5)?;
                Ok(Event { seq: r.get(0)?, id: r.get(1)?, at: r.get(2)?, kind: r.get(3)?, subject: r.get(4)?, data: serde_json::from_str(&data).unwrap_or(Value::Null) })
            })?;
            rows.collect()
        })
    }

    /// The events of these kinds among the last `within` there were, the newest first. The log has no index by kind: how far
    /// back it is read is what keeps this quick.
    pub fn of_kinds(&self, kinds: &[&str], within: i64) -> Result<Vec<Event>> {
        let marks = vec!["?"; kinds.len()].join(", ");
        self.db.with(|c| {
            let mut q =
                c.prepare(&format!("SELECT seq, id, at, kind, subject, data FROM events WHERE seq > (SELECT coalesce(max(seq), 0) FROM events) - ? AND kind IN ({marks}) ORDER BY seq DESC"))?;
            let mut given: Vec<&dyn rusqlite::ToSql> = vec![&within];
            given.extend(kinds.iter().map(|k| k as &dyn rusqlite::ToSql));
            let rows = q.query_map(given.as_slice(), |r| {
                let data: String = r.get(5)?;
                Ok(Event { seq: r.get(0)?, id: r.get(1)?, at: r.get(2)?, kind: r.get(3)?, subject: r.get(4)?, data: serde_json::from_str(&data).unwrap_or(Value::Null) })
            })?;
            rows.collect()
        })
    }

    /// The newest `limit` events, oldest first.
    pub fn latest(&self, limit: u32) -> Result<Vec<Event>> {
        let top: i64 = self.db.with(|c| c.query_row("SELECT coalesce(max(seq), 0) FROM events", [], |r| r.get(0)))?;
        self.after((top - i64::from(limit)).max(0), limit)
    }

    pub fn listen(&self) -> broadcast::Receiver<Event> {
        self.live.subscribe()
    }

    /// The number of the newest event that was ever stored, also when it is forgotten since.
    pub fn newest(&self) -> Result<i64> {
        self.db.with(|c| c.query_row("SELECT max(coalesce((SELECT max(seq) FROM events), 0), coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'events'), 0))", [], |r| r.get(0)))
    }

    /// Everything that happens from now on, for a listener that may be slow or go away: a window. `seen` is the number
    /// of the last event it was given before, and what was stored since comes first. Whatever it could not be given is
    /// said to it, as an event of its own (`MISSED`); nothing is dropped in silence.
    pub fn follow(self: &Arc<Self>, seen: Option<i64>) -> impl tokio_stream::Stream<Item = Event> + Send + use<> {
        // Listen first, then read what was missed: an event stored in between is in both, and is given once.
        let ear = self.listen();
        let mut follower = Follower { log: self.clone(), ear, first: Default::default(), upto: seen.unwrap_or(0) };
        match seen {
            Some(_) => follower.catches_up(0),
            None => follower.upto = 0,
        }
        futures_util::stream::unfold(follower, async |mut follower| follower.next().await.map(|e| (e, follower)))
    }

    /// Forgets events older than `days`. Returns how many went.
    pub fn forget_older_than(&self, days: u32) -> Result<usize> {
        let before = now_ms() - i64::from(days) * 86_400_000;
        self.db.with(|c| c.execute("DELETE FROM events WHERE at < ?1", [before]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn events_keep_their_order_and_can_be_read_from_any_point() {
        let log = EventLog::new(Arc::new(Db::memory().unwrap()));
        let a = log.append("test.one", None, json!({ "n": 1 })).unwrap();
        let b = log.append("test.two", Some("thing"), json!({ "n": 2 })).unwrap();
        assert!(b.seq > a.seq);
        let all = log.after(0, 10).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].subject.as_deref(), Some("thing"));
        let later = log.after(a.seq, 10).unwrap();
        assert_eq!(later.len(), 1);
        assert_eq!(later[0].data["n"], 2);
    }

    #[test]
    fn a_listener_hears_what_is_appended() {
        let log = EventLog::new(Arc::new(Db::memory().unwrap()));
        let mut ear = log.listen();
        log.append("test.heard", None, json!({})).unwrap();
        assert_eq!(ear.try_recv().unwrap().kind, "test.heard");
    }

    /// All that a listener is given until nothing more is there.
    async fn given(stream: &mut (impl tokio_stream::Stream<Item = Event> + Unpin)) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(Some(e)) = tokio::time::timeout(std::time::Duration::from_millis(100), tokio_stream::StreamExt::next(stream)).await {
            out.push(e);
        }
        out
    }

    #[tokio::test]
    async fn a_listener_that_fell_behind_is_told_so_and_given_what_was_stored() {
        let log = Arc::new(EventLog::new(Arc::new(Db::memory().unwrap())));
        let mut window = Box::pin(log.follow(None));
        log.append("test.first", None, json!({})).unwrap();
        assert_eq!(given(&mut window).await.len(), 1);
        // It does not read for a while, and more is said than is held for it.
        let kept: Vec<i64> = (0..3).map(|n| log.append("test.kept", None, json!({ "n": n })).unwrap().seq).collect();
        for n in 0..HELD_FOR_A_LISTENER + 10 {
            log.tell("test.progress", None, json!({ "n": n }));
        }
        let heard = given(&mut window).await;
        assert_eq!((heard[0].kind.as_str(), heard[0].seq), (MISSED, 0));
        assert_eq!(heard[0].data["missed"], 3 + HELD_FOR_A_LISTENER + 10);
        assert_eq!(heard.len(), 1 + kept.len(), "nothing that was only told comes after what followed it");
        assert_eq!(heard.iter().filter(|e| e.seq > 0).map(|e| e.seq).collect::<Vec<_>>(), kept, "what was stored comes all the same, once each");
        // From then on it hears as before.
        let after = log.append("test.after", None, json!({})).unwrap();
        assert_eq!(given(&mut window).await.iter().map(|e| e.seq).collect::<Vec<_>>(), [after.seq]);
    }

    #[tokio::test]
    async fn a_listener_that_was_away_gets_what_it_missed_or_is_told_it_was_too_much() {
        let log = Arc::new(EventLog::new(Arc::new(Db::memory().unwrap())));
        let seen = log.append("test.seen", None, json!({})).unwrap().seq;
        for n in 0..5 {
            log.append("test.missed", None, json!({ "n": n })).unwrap();
        }
        let back = given(&mut Box::pin(log.follow(Some(seen)))).await;
        assert_eq!((back.len(), back.iter().all(|e| e.kind == "test.missed")), (5, true), "all of it, and nothing to be told");
        for n in 0..GIVEN_AGAIN {
            log.append("test.missed", None, json!({ "n": n })).unwrap();
        }
        let back = given(&mut Box::pin(log.follow(Some(seen)))).await;
        assert_eq!((back[0].kind.as_str(), &back[0].data["missed"]), (MISSED, &json!(5)));
        assert_eq!((back.len(), back[1].seq), (1 + GIVEN_AGAIN as usize, seen + 6), "the newest of them");
        // A number from another log (a backup was put back): it is told to read anew, and hears what comes.
        let mut window = Box::pin(log.follow(Some(999_999)));
        assert_eq!(given(&mut window).await.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), [MISSED]);
        log.append("test.after", None, json!({})).unwrap();
        assert_eq!(given(&mut window).await.len(), 1);
    }

    #[test]
    fn what_is_only_told_is_heard_and_not_kept() {
        let log = EventLog::new(Arc::new(Db::memory().unwrap()));
        let mut ear = log.listen();
        log.tell("test.progress", Some("thing"), json!({ "done": 5 }));
        let heard = ear.try_recv().unwrap();
        assert_eq!((heard.kind.as_str(), heard.seq), ("test.progress", 0));
        assert!(log.after(0, 10).unwrap().is_empty());
    }
}
