//! Work on files that takes its time: a large copy, an upload, an archive. How far it is is told to the windows as it
//! goes (`files.work`), and the person can stop it. What is stopped leaves nothing half made: the thing it was at goes,
//! what was done before it stays.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::{Error, Result, now_ms};

/// How often the windows are told how far it is.
const TOLD_EVERY: Duration = Duration::from_millis(250);

/// How far a piece of work is.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FilesWork)]
pub struct Now {
    /// The name the window gave it when it asked for it.
    pub id: String,
    /// `move`, `copy`, `delete`, `undo`, `count`, `pack`, `unpack` or `upload`.
    pub what: String,
    /// The thing it is at.
    pub name: String,
    pub done: u64,
    /// Bytes in all, as far as is known; 0 while nobody knows.
    pub all: u64,
    pub things_done: u64,
    pub things: u64,
    /// When it began, in milliseconds since 1970.
    pub since: i64,
}

/// One piece of work.
pub struct Going {
    id: String,
    what: &'static str,
    since: i64,
    stop: AtomicBool,
    done: AtomicU64,
    all: AtomicU64,
    /// What it will come to, where that was reckoned before it began.
    expected: AtomicU64,
    things_done: AtomicU64,
    things: AtomicU64,
    /// The thing it is at, and when the windows were last told.
    at: Mutex<(String, Instant)>,
    events: Option<Arc<EventLog>>,
}

impl Going {
    /// Work nobody watches: something small.
    pub fn unseen() -> Self {
        Self {
            id: String::new(),
            what: "",
            since: 0,
            stop: AtomicBool::new(false),
            done: AtomicU64::new(0),
            all: AtomicU64::new(0),
            expected: AtomicU64::new(0),
            things_done: AtomicU64::new(0),
            things: AtomicU64::new(0),
            at: Mutex::new((String::new(), Instant::now())),
            events: None,
        }
    }

    pub fn now(&self) -> Now {
        let n = |a: &AtomicU64| a.load(Ordering::Relaxed);
        Now {
            id: self.id.clone(),
            what: self.what.into(),
            name: self.at.lock().unwrap_or_else(|e| e.into_inner()).0.clone(),
            done: n(&self.done),
            all: n(&self.all).max(n(&self.expected)).max(n(&self.done)),
            things_done: n(&self.things_done),
            things: n(&self.things),
            since: self.since,
        }
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Goes on, or not: asked between two things, and between two pieces of a large one.
    pub fn go_on(&self) -> io::Result<()> {
        if self.stopped() { Err(io::Error::new(io::ErrorKind::Interrupted, "it was stopped")) } else { Ok(()) }
    }

    /// So many bytes more are done.
    pub fn step(&self, bytes: u64) -> io::Result<()> {
        self.done.fetch_add(bytes, Ordering::Relaxed);
        self.tell(false);
        self.go_on()
    }

    /// So many bytes more there are to do.
    pub fn more(&self, bytes: u64) {
        self.all.fetch_add(bytes, Ordering::Relaxed);
    }

    /// All of it comes to so many bytes.
    pub fn expect(&self, bytes: u64) {
        self.expected.store(bytes, Ordering::Relaxed);
    }

    pub fn of_things(&self, things: usize) {
        self.things.store(things as u64, Ordering::Relaxed);
    }

    /// The thing it is at now.
    pub fn at(&self, name: &str) {
        self.at.lock().unwrap_or_else(|e| e.into_inner()).0 = super::named::for_the_eye(name);
        self.tell(false);
    }

    pub fn thing_done(&self) {
        self.things_done.fetch_add(1, Ordering::Relaxed);
        self.tell(false);
    }

    fn tell(&self, whatever: bool) {
        let Some(events) = &self.events else { return };
        {
            let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
            if !whatever && at.1.elapsed() < TOLD_EVERY {
                return;
            }
            at.1 = Instant::now();
        }
        events.tell("files.work", Some(&self.id), json!(self.now()));
    }
}

/// Everything under way.
#[derive(Default)]
pub struct Works {
    all: Mutex<HashMap<String, Arc<Going>>>,
}

/// Held while a piece of work goes on; the windows hear of its end when it is let go, however it ended.
pub struct Held {
    pub going: Arc<Going>,
    works: Arc<Works>,
}

impl std::ops::Deref for Held {
    type Target = Going;
    fn deref(&self) -> &Going {
        &self.going
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.works.all.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.going.id);
        if let Some(events) = &self.going.events {
            events.tell("files.work", Some(&self.going.id), json!({ "id": self.going.id, "over": true }));
        }
    }
}

impl Works {
    /// Begins a piece of work, under the id the window will ask about it with. Two of one id are a mistake of the window.
    pub fn begin(self: &Arc<Self>, id: Option<&str>, what: &'static str, events: &Arc<EventLog>) -> Result<Held> {
        let id = match id {
            Some(id) if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => return Err(Error::Invalid("That is not an id for a piece of work.".into())),
            Some(id) => id.to_string(),
            None => uuid::Uuid::now_v7().to_string(),
        };
        let going = Arc::new(Going { id: id.clone(), what, since: now_ms(), events: Some(events.clone()), ..Going::unseen() });
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        if all.contains_key(&id) {
            return Err(Error::Busy("That is under way already.".into()));
        }
        all.insert(id, going.clone());
        Ok(Held { going, works: self.clone() })
    }

    pub fn list(&self) -> Vec<Now> {
        let mut all: Vec<Now> = self.all.lock().unwrap_or_else(|e| e.into_inner()).values().map(|g| g.now()).collect();
        all.sort_by_key(|n| n.since);
        all
    }

    /// Stops one. False when it is over already.
    pub fn stop(&self, id: &str) -> bool {
        let all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        all.get(id).map(|g| g.stop.store(true, Ordering::Relaxed)).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_told_stopped_and_over() {
        let events = Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
        let mut heard = events.listen();
        let works = Arc::new(Works::default());
        let held = works.begin(Some("one"), "copy", &events).unwrap();
        assert!(works.begin(Some("one"), "copy", &events).is_err() && works.begin(Some("../x"), "copy", &events).is_err());
        held.more(100);
        held.at("a\nb");
        held.step(40).unwrap();
        let now = &works.list()[0];
        assert_eq!((now.done, now.all, now.name.as_str()), (40, 100, "a b"));
        assert!(works.stop("one") && !works.stop("two"));
        assert!(held.step(1).is_err() && held.stopped());
        drop(held);
        assert!(works.list().is_empty() && !works.stop("one"));
        let mut last = heard.try_recv().unwrap();
        while let Ok(next) = heard.try_recv() {
            last = next;
        }
        assert_eq!((last.kind.as_str(), last.data["over"].as_bool()), ("files.work", Some(true)));
    }
}
