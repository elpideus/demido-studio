//! Schedules and monitors: work Demido does with nobody there (brief 4.27; DECISIONS section J).
//!
//! A schedule is a session of its own (J1): what to do, in the person's words, and when, as a rule kept in
//! code (`when`). It always runs autonomously, with every tool, and has no permission level (J2, the
//! owner's direction); what still holds in a run is what holds at every level (the folder, the sandbox,
//! Undo, the public internet only, the cleaning of text from outside). A monitor watches a shop's page for
//! a price, read by code from the shop's own product data, and says something only when what it watches
//! for becomes true (J5). Every run is kept, with what it did; three failures in a row pause a schedule and
//! say why (J10). A run can be given what is new since the last (`news`, J18), and a schedule can end, leave its next
//! run out, say less, and be brought back after it was deleted (J20 to J23). The runs themselves are made by
//! `Scheduler` (`runner`).

use std::sync::Arc;

use jiff::tz::TimeZone;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::db::Db;
use crate::{Error, Result, now_ms};

pub mod news;
pub mod runner;
pub mod when;

pub use news::Source;
pub use runner::Scheduler;
pub use when::{Price, Understood, Watch, When};

/// Failures in a row after which a schedule pauses itself (J10).
pub const PAUSES_AFTER: i64 = 3;

/// How long a deleted schedule and its runs are kept, to be brought back (J23): 30 days.
const DELETED_KEPT_MS: i64 = 30 * 86_400_000;
/// Two moments no further apart than this may be the same day's on a clock that was put right, or in another time zone:
/// a run then is not done again. Further ahead than this, the clock itself was wrong.
const SAME_DAY_MS: i64 = 26 * 3_600_000;

/// What kind of thing kept a run from being done, or paused a schedule (J19): what the window's advice goes by. The
/// words beside it are for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ScheduleWhy)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The person paused it, or left this run out.
    You,
    /// Its limit for the month is spent.
    Limit,
    /// The server its model is on did not answer.
    Server,
    /// Its model is not here any more, or cannot run a schedule.
    Model,
    /// It took longer than a run may.
    Time,
    /// Another answer was at work all the while it waited.
    Busy,
    /// Demido stopped while it was under way, or its answer was stopped.
    Stopped,
    /// Its page could not be read, or no price was found there.
    Page,
    /// What is new could not be read: the mail, the chats, the folder, the page.
    News,
    /// Tools are off, and a run that is given what is new reads it with one.
    Tools,
    /// Its own rule could not be read.
    Rule,
    /// The model was asked, and its answer failed.
    Answer,
    /// A fault of Demido's own.
    Fault,
}

impl Why {
    fn key(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
    }

    fn from_key(key: Option<String>) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(key?)).ok()
    }
}

/// What the person is told of a schedule's runs (J22). That it paused itself is told whatever this says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ScheduleTell)]
#[serde(rename_all = "snake_case")]
pub enum Tell {
    /// Every run that has something to say.
    #[default]
    All,
    /// Only what went wrong.
    Trouble,
    Never,
}

impl Tell {
    fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Trouble => "trouble",
            Self::Never => "never",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "trouble" => Self::Trouble,
            "never" => Self::Never,
            _ => Self::All,
        }
    }
}

/// One schedule, as it is now.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Schedule {
    pub id: String,
    /// The session of its own that its runs are in.
    pub session_id: String,
    /// What to do, in the person's words.
    pub what: String,
    /// The sentence it was made from.
    pub said: String,
    pub when: When,
    /// When, in words: "Every day at 07:00".
    pub when_said: String,
    /// For a monitor: what it watches for.
    pub watch: Option<Watch>,
    pub watch_said: Option<String>,
    /// `on`, `paused` (by the person, or by itself after failures: `paused_why` says), or `done` (once, and run).
    pub state: String,
    pub paused_why: Option<String>,
    /// The kind of why it is paused.
    pub paused_kind: Option<Why>,
    /// When it runs next. `null` when it is not due again.
    pub next_at: Option<i64>,
    /// It is due, runs only once, and could not run yet: since when it waits.
    pub waits_since: Option<i64>,
    /// What it waits for, in words.
    pub waits_for: Option<String>,
    /// The kind of what it waits for: its model's `server`, or an answer that keeps it `busy`.
    pub waits_kind: Option<Why>,
    pub last_run_at: Option<i64>,
    /// Runs in a row that failed.
    pub failures: i64,
    /// A monitor's last reading.
    pub watched: Option<Watched>,
    /// The most a paid provider may cost this schedule in a calendar month, in dollars (J8). `null`: no
    /// limit of its own; the limit for everything still holds.
    pub limit_month_usd: Option<f64>,
    /// What its runs cost in this calendar month at paid providers, in dollars.
    pub spent_month_usd: f64,
    /// No run after this moment (J20). `null`: it goes on.
    pub ends_at: Option<i64>,
    /// It is done after so many runs by its rule; those left out or failed do not count, nor those the person started.
    pub most_runs: Option<u32>,
    /// How many of those are done.
    pub runs_done: u32,
    /// The run to come that the person left out (J21), while its time is still ahead.
    pub skipped_at: Option<i64>,
    pub tell: Tell,
    /// Where its runs get what is new since the last (J18).
    pub gives: Vec<Source>,
    /// No run when nothing is new there: the model is not asked.
    pub only_new: bool,
    /// Deleted then, and kept 30 days to be brought back. `null`: it is not deleted.
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    /// The model its runs use: its session's.
    pub model: String,
    /// Its last run.
    pub last_run: Option<Run>,
}

/// What a monitor last read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Watched {
    /// The price at its first reading: what "drops" is measured from.
    pub first: Option<f64>,
    pub last: Option<f64>,
    pub currency: Option<String>,
    /// Whether what it watches for was true at the last reading: it speaks up only when this becomes true.
    pub holds: bool,
    /// The shop's own line for it: "Merino sweater: 64.00 EUR, InStock".
    pub line: Option<String>,
}

/// One run of a schedule.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Run {
    pub id: String,
    pub schedule_id: String,
    /// When it was due. A run the person started is due when they started it.
    pub due_at: i64,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    /// `running`, `done`, `failed`, `told` (a monitor spoke up), `quiet` (a monitor, and nothing new) or
    /// `skipped` (it did not run, and `note` says why).
    pub state: String,
    /// It ran after its time: the computer was asleep, Demido was not running, or it had to wait.
    pub late: bool,
    /// The person started it ("Run now").
    pub by_hand: bool,
    /// The answer it wrote in its session, if it wrote one.
    pub message_id: Option<String>,
    /// What happened, in one line.
    pub note: String,
    /// The kind of what went wrong, for a run that failed or was left out.
    pub why: Option<Why>,
}

/// What a new schedule is made of. The session is made by the caller (`Scheduler::make`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, ToSchema)]
pub struct New {
    /// The sentence it was made from.
    pub said: String,
    pub what: String,
    pub when: When,
    #[serde(default)]
    pub watch: Option<Watch>,
    /// The model its runs use. Left out: one that is loaded, or else the first on this computer.
    #[serde(default)]
    pub model: Option<String>,
    /// A folder for its runs' tools, by its full path.
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub limit_month_usd: Option<f64>,
    /// No run after this moment.
    #[serde(default)]
    pub ends_at: Option<i64>,
    /// Done after so many runs.
    #[serde(default)]
    pub most_runs: Option<u32>,
    #[serde(default)]
    pub tell: Tell,
    /// Where its runs get what is new since the last: at most four.
    #[serde(default)]
    pub gives: Vec<Source>,
    /// No run when nothing is new there.
    #[serde(default)]
    pub only_new: bool,
}

/// A change to a schedule. What is left out stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, ToSchema)]
#[schema(as = ScheduleChange)]
pub struct Change {
    pub what: Option<String>,
    pub when: Option<When>,
    /// `on` or `paused`.
    pub state: Option<String>,
    /// Set to a number, or to `null` to take the limit off. Left out: as it is.
    #[serde(default, deserialize_with = "some_or_null")]
    pub limit_month_usd: Option<Option<f64>>,
    /// What a monitor watches for. A monitor stays one, and a task a task.
    pub watch: Option<Watch>,
    /// A moment, or `null` for no end.
    #[serde(default, deserialize_with = "some_or_null")]
    pub ends_at: Option<Option<i64>>,
    /// A number of runs, or `null` for no end. Counted from when the schedule was made.
    #[serde(default, deserialize_with = "some_or_null")]
    pub most_runs: Option<Option<u32>>,
    pub tell: Option<Tell>,
    pub gives: Option<Vec<Source>>,
    pub only_new: Option<bool>,
}

/// What is kept of a run's end beside its state and its note.
#[derive(Clone, Debug, Default)]
pub struct Also {
    pub why: Option<Why>,
    /// How far it got in each source (J18), by the source's key: kept for the next run.
    pub seen: Option<serde_json::Map<String, serde_json::Value>>,
}

/// A text on one line, cut to `at_most` characters.
pub(crate) fn one_line(text: &str, at_most: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= at_most { flat } else { format!("{}…", flat.chars().take(at_most).collect::<String>()) }
}

fn some_or_null<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> std::result::Result<Option<Option<T>>, D::Error> {
    Ok(Some(Option::<T>::deserialize(d)?))
}

pub struct Schedules {
    db: Arc<Db>,
    /// The time zone its rules are read in. `None`: this computer's own, as it is set now.
    tz: Option<TimeZone>,
}

const COLUMNS: &str = "id, session_id, what, said, rule, watch, state, paused_why, next_at, last_run_at, failures, watched, limit_month_usd, created_at, updated_at, (SELECT model FROM sessions WHERE sessions.id = schedules.session_id), ends_at, most_runs, runs_done, tell, gives, only_new, skipped_at, paused_kind, deleted_at, waits_since, waits_for";
const RUN_COLUMNS: &str = "id, schedule_id, due_at, started_at, ended_at, state, late, by_hand, message_id, note, why";

/// What cannot be kept: a limit that is no sum, an end in the past, a source that is not there.
fn check_limit(limit: Option<f64>) -> Result<()> {
    match limit {
        Some(l) if !l.is_finite() || l < 0.0 => Err(Error::Invalid("A limit is a sum of money of zero or more.".into())),
        _ => Ok(()),
    }
}

fn check_watch(watch: &Watch) -> Result<()> {
    crate::web::guard::address(&watch.url).map(|_| ()).map_err(|e| Error::Invalid(format!("The monitor's address cannot be read: {e}.")))
}

fn check_end(ends_at: Option<i64>, most_runs: Option<u32>, now: i64) -> Result<()> {
    if ends_at.is_some_and(|end| end <= now) {
        return Err(Error::Invalid("That end has passed already: choose a day to come.".into()));
    }
    if most_runs.is_some_and(|n| !(1..=10_000).contains(&n)) {
        return Err(Error::Invalid("A number of runs is from 1 to 10,000.".into()));
    }
    Ok(())
}

fn check_gives(gives: &[Source], watch: bool) -> Result<()> {
    if watch && !gives.is_empty() {
        return Err(Error::Invalid("A monitor reads its own page, and is given nothing else.".into()));
    }
    if gives.len() > news::MOST_SOURCES {
        return Err(Error::Invalid(format!("A schedule is given what is new from {} places at most.", news::MOST_SOURCES)));
    }
    gives.iter().try_for_each(|source| source.check().map_err(Error::Invalid))
}

impl Schedules {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db, tz: None }
    }

    /// The same, in another time zone: for tests, so that "at 7" means the same on every computer.
    pub fn in_zone(mut self, tz: TimeZone) -> Self {
        self.tz = Some(tz);
        self
    }

    /// The time zone its rules are read in: this computer's as it is set now, so that a person who travels has their
    /// "at 7" where they are.
    pub fn tz(&self) -> TimeZone {
        self.tz.clone().unwrap_or_else(TimeZone::system)
    }

    /// When a rule is due after a moment, up to its end.
    fn next(&self, when: &When, ends_at: Option<i64>, after: i64) -> Option<i64> {
        when.next_after(after, &self.tz()).filter(|next| ends_at.is_none_or(|end| *next <= end))
    }

    fn row(&self, r: &rusqlite::Row) -> rusqlite::Result<Schedule> {
        let rule: String = r.get(4)?;
        let watch: Option<String> = r.get(5)?;
        let watched: Option<String> = r.get(11)?;
        let when = serde_json::from_str::<When>(&rule);
        let watch = watch.map(|w| serde_json::from_str::<Watch>(&w)).transpose();
        let gives = serde_json::from_str::<Vec<Source>>(&r.get::<_, String>(20)?);
        // A rule this Demido cannot read (kept by a newer one, or damaged) is not guessed at: the schedule stands still
        // and says so, rather than run at some other time or do something else.
        let broken = when.is_err() || watch.is_err() || gives.is_err();
        let (when, watch) = (when.unwrap_or_default(), watch.unwrap_or_default());
        let state: String = r.get(6)?;
        let next_at: Option<i64> = r.get(8)?;
        let unread = broken && state != "done";
        Ok(Schedule {
            id: r.get(0)?,
            session_id: r.get(1)?,
            what: r.get(2)?,
            said: r.get(3)?,
            when_said: if broken { "At a time that could not be read".into() } else { when.said(&self.tz()) },
            when,
            watch_said: watch.as_ref().map(Watch::said),
            watch,
            state: if unread { "paused".into() } else { state },
            paused_why: if unread { Some("Its rule could not be read, so it does not run. Choose its time again to turn it on.".into()) } else { r.get(7)? },
            paused_kind: if unread { Some(Why::Rule) } else { Why::from_key(r.get(23)?) },
            next_at: next_at.filter(|_| !unread),
            last_run_at: r.get(9)?,
            failures: r.get(10)?,
            watched: watched.and_then(|w| serde_json::from_str(&w).ok()),
            limit_month_usd: r.get(12)?,
            spent_month_usd: 0.0,
            ends_at: r.get(16)?,
            most_runs: r.get(17)?,
            runs_done: r.get(18)?,
            skipped_at: r.get::<_, Option<i64>>(22)?.filter(|at| *at > now_ms()),
            tell: Tell::from_key(&r.get::<_, String>(19)?),
            gives: gives.unwrap_or_default(),
            only_new: r.get::<_, i64>(21)? != 0,
            deleted_at: r.get(24)?,
            waits_since: r.get(25)?,
            waits_for: r.get(26)?,
            waits_kind: r.get::<_, Option<String>>(26)?.map(|what| if what == runner::ITS_SERVER { Why::Server } else { Why::Busy }),
            created_at: r.get(13)?,
            updated_at: r.get(14)?,
            model: r.get::<_, Option<String>>(15)?.unwrap_or_default(),
            last_run: None,
        })
    }

    /// The same, with what its runs say of it: the last of them, and what they cost this month.
    fn with_runs(&self, mut schedule: Schedule) -> Result<Schedule> {
        schedule.last_run = self.runs(&schedule.id, 1)?.into_iter().next();
        schedule.spent_month_usd = self.spent(&schedule.session_id, crate::providers::this_month().0)?;
        Ok(schedule)
    }

    fn run_row(r: &rusqlite::Row) -> rusqlite::Result<Run> {
        Ok(Run {
            id: r.get(0)?,
            schedule_id: r.get(1)?,
            due_at: r.get(2)?,
            started_at: r.get(3)?,
            ended_at: r.get(4)?,
            state: r.get(5)?,
            late: r.get::<_, i64>(6)? != 0,
            by_hand: r.get::<_, i64>(7)? != 0,
            message_id: r.get(8)?,
            note: r.get(9)?,
            why: Why::from_key(r.get(10)?),
        })
    }

    /// Keeps a new schedule, for a session already made for it. It is due first at the first moment its rule
    /// gives after now.
    pub fn create(&self, session_id: &str, new: &New) -> Result<Schedule> {
        let now = now_ms();
        new.when.check().map_err(Error::Invalid)?;
        let what = new.what.trim();
        if what.is_empty() && new.watch.is_none() {
            return Err(Error::Invalid("Say what the schedule should do.".into()));
        }
        new.watch.as_ref().map_or(Ok(()), check_watch)?;
        check_limit(new.limit_month_usd)?;
        check_end(new.ends_at, new.most_runs, now)?;
        check_gives(&new.gives, new.watch.is_some())?;
        let id = uuid::Uuid::now_v7().to_string();
        let next = self.next(&new.when, new.ends_at, now);
        if next.is_none() && new.ends_at.is_some() {
            return Err(Error::Invalid("It would never run: its end comes before its first time.".into()));
        }
        let rule = serde_json::to_string(&new.when)?;
        let watch = new.watch.as_ref().map(serde_json::to_string).transpose()?;
        let gives = serde_json::to_string(&new.gives)?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO schedules (id, session_id, what, said, rule, watch, state, next_at, failures, limit_month_usd, created_at, updated_at, ends_at, most_runs, tell, gives, only_new)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'on', ?7, 0, ?8, ?9, ?9, ?10, ?11, ?12, ?13, ?14)",
                rusqlite::params![id, session_id, what, new.said.trim(), rule, watch, next, new.limit_month_usd, now, new.ends_at, new.most_runs, new.tell.key(), gives, i64::from(new.only_new)],
            )
        })?;
        self.get(&id)
    }

    /// One of them, deleted or not.
    pub(crate) fn any(&self, id: &str) -> Result<Schedule> {
        let found = self.db.with(|c| c.query_row(&format!("SELECT {COLUMNS} FROM schedules WHERE id = ?1"), [id], |r| self.row(r)).optional())?;
        self.with_runs(found.ok_or_else(|| Error::NotFound(format!("There is no schedule {id}.")))?)
    }

    pub fn get(&self, id: &str) -> Result<Schedule> {
        let found = self.any(id)?;
        if found.deleted_at.is_some() {
            return Err(Error::NotFound(format!("There is no schedule {id}: it was deleted.")));
        }
        Ok(found)
    }

    fn all_where(&self, sql: &str) -> Result<Vec<Schedule>> {
        let all = self.db.with(|c| {
            let mut q = c.prepare(&format!("SELECT {COLUMNS} FROM schedules WHERE {sql}"))?;
            q.query_map([], |r| self.row(r))?.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        all.into_iter().map(|s| self.with_runs(s)).collect()
    }

    /// Every schedule, the next due first; those not due again last.
    pub fn list(&self) -> Result<Vec<Schedule>> {
        self.all_where("deleted_at IS NULL ORDER BY next_at IS NULL, next_at, created_at")
    }

    /// The deleted ones that can still be brought back, the last deleted first (J23).
    pub fn deleted(&self) -> Result<Vec<Schedule>> {
        self.all_where("deleted_at IS NOT NULL ORDER BY deleted_at DESC")
    }

    /// The schedule of a session, if the session is one's.
    pub fn of_session(&self, session_id: &str) -> Result<Option<Schedule>> {
        let id: Option<String> = self.db.with(|c| c.query_row("SELECT id FROM schedules WHERE session_id = ?1 AND deleted_at IS NULL", [session_id], |r| r.get(0)).optional())?;
        id.map(|id| self.get(&id)).transpose()
    }

    /// The schedules that are on and due by `now`, the longest waiting first.
    pub fn due(&self, now: i64) -> Result<Vec<Schedule>> {
        let ids: Vec<String> = self.db.with(|c| {
            let mut q = c.prepare("SELECT id FROM schedules WHERE state = 'on' AND deleted_at IS NULL AND next_at IS NOT NULL AND next_at <= ?1 ORDER BY next_at")?;
            q.query_map([now], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()
        })?;
        let all: Vec<Schedule> = ids.iter().map(|id| self.get(id)).collect::<Result<_>>()?;
        // One whose rule cannot be read says it is paused, whatever is kept of it.
        Ok(all.into_iter().filter(|s| s.state == "on").collect())
    }

    /// Puts right the next times that a clock set back, or another time zone, left wrong (J24): "at 7" is 7 o'clock
    /// where the person is now, and a schedule never waits for a day that only a wrong clock had reached. What ran
    /// already today does not run again for it. Gives those that were moved.
    pub fn set_right(&self, now: i64) -> Result<Vec<Schedule>> {
        let mut moved = Vec::new();
        for s in self.all_where("state = 'on' AND deleted_at IS NULL AND next_at IS NOT NULL")? {
            let Some(next_at) = s.next_at.filter(|next| *next > now) else { continue };
            let left_out = s.skipped_at.unwrap_or(0);
            let right = match &s.when {
                // A moment is a moment, whatever the clock said before.
                When::Once { .. } => continue,
                When::Every { minutes } => {
                    let latest = now.max(left_out) + i64::from(*minutes) * 60_000;
                    (next_at > latest).then_some(latest)
                }
                rule => {
                    let ran: Option<i64> = self.db.with(|c| {
                        c.query_row(
                            "SELECT max(due_at) FROM schedule_runs WHERE schedule_id = ?1 AND by_hand = 0 AND due_at <= ?2 AND coalesce(why, '') <> 'you'",
                            rusqlite::params![s.id, now + SAME_DAY_MS],
                            |r| r.get(0),
                        )
                    })?;
                    self.next(rule, s.ends_at, now.max(ran.unwrap_or(0)).max(left_out)).filter(|right| *right != next_at)
                }
            };
            if let Some(right) = right {
                self.db.with(|c| c.execute("UPDATE schedules SET next_at = ?2 WHERE id = ?1", rusqlite::params![s.id, right]))?;
                moved.push(self.get(&s.id)?);
            }
        }
        Ok(moved)
    }

    pub fn change(&self, id: &str, change: &Change) -> Result<Schedule> {
        let before = self.get(id)?;
        let now = now_ms();
        if let Some(when) = &change.when {
            when.check().map_err(Error::Invalid)?;
        }
        let what = change.what.as_deref().map(str::trim).unwrap_or(&before.what).to_string();
        if what.is_empty() && before.watch.is_none() {
            return Err(Error::Invalid("Say what the schedule should do.".into()));
        }
        if let Some(watch) = &change.watch {
            if before.watch.is_none() {
                return Err(Error::Invalid("This schedule is a task, not a monitor: make a new one to watch a page.".into()));
            }
            check_watch(watch)?;
        }
        if let Some(gives) = &change.gives {
            check_gives(gives, before.watch.is_some())?;
        }
        let when = change.when.clone().unwrap_or(before.when.clone());
        // A new time is what a schedule whose rule could not be read was waiting for.
        let mended = before.paused_kind == Some(Why::Rule) && change.when.is_some();
        let state = match change.state.as_deref() {
            Some("on") if before.paused_kind == Some(Why::Rule) && !mended => return Err(Error::Invalid("Its rule could not be read: choose its time again.".into())),
            None if mended => "on".to_string(),
            None => before.state.clone(),
            Some(s @ ("on" | "paused")) => s.to_string(),
            Some(other) => return Err(Error::Invalid(format!("A schedule is \"on\" or \"paused\", not \"{other}\"."))),
        };
        let ends_at = change.ends_at.unwrap_or(before.ends_at);
        let most_runs = change.most_runs.unwrap_or(before.most_runs);
        let new_end = change.ends_at.is_some() || change.most_runs.is_some();
        if new_end {
            check_end(change.ends_at.flatten(), most_runs, now)?;
        }
        // Done, and given a later end or more runs: it goes on.
        let state = if new_end && before.state == "done" && change.state.is_none() { "on".to_string() } else { state };
        // Turned on again, or given a new time, it is due at the next moment its rule gives from now. One that waits to
        // run once goes on waiting.
        let waits = before.waits_since.is_some() && when == before.when;
        let fresh = !waits && (change.when.is_some() || (state == "on" && before.state != "on"));
        let next = if fresh { self.next(&when, ends_at, now) } else { before.next_at.filter(|next| ends_at.is_none_or(|end| *next <= end)) };
        let next = next.filter(|_| most_runs.is_none_or(|most| before.runs_done < most));
        let state = if state == "on" && next.is_none() { "done".to_string() } else { state };
        let (why, kind, failures) = if state == "on" {
            (None, None, 0)
        } else if state == "paused" && before.state == "on" {
            (Some("Paused by you.".to_string()), Some(Why::You), before.failures)
        } else {
            (before.paused_why.clone(), before.paused_kind, before.failures)
        };
        let limit = change.limit_month_usd.unwrap_or(before.limit_month_usd);
        check_limit(limit)?;
        // A rule that was not changed stays as it was written, the more so when it could not be read.
        let rule = change.when.as_ref().map(serde_json::to_string).transpose()?;
        let watch = change.watch.as_ref().map(serde_json::to_string).transpose()?;
        let gives = change.gives.as_ref().map(serde_json::to_string).transpose()?;
        // Another page, or another price, is watched from its first reading on.
        let watched_anew = change.watch.is_some() && change.watch != before.watch;
        let left_out = before.skipped_at.filter(|_| !fresh);
        self.db.with(|c| {
            c.execute(
                "UPDATE schedules SET what = ?2, rule = COALESCE(?3, rule), state = ?4, paused_why = ?5, next_at = ?6, failures = ?7, limit_month_usd = ?8, updated_at = ?9, watch = COALESCE(?10, watch),
                 watched = CASE WHEN ?11 THEN NULL ELSE watched END, ends_at = ?12, most_runs = ?13, tell = ?14, gives = COALESCE(?15, gives), only_new = ?16, paused_kind = ?17, skipped_at = ?18,
                 waits_since = CASE WHEN ?19 THEN waits_since END, waits_for = CASE WHEN ?19 THEN waits_for END WHERE id = ?1",
                rusqlite::params![
                    id,
                    what,
                    rule,
                    state,
                    why,
                    next,
                    failures,
                    limit,
                    now,
                    watch,
                    watched_anew,
                    ends_at,
                    most_runs,
                    change.tell.unwrap_or(before.tell).key(),
                    gives,
                    i64::from(change.only_new.unwrap_or(before.only_new)),
                    kind.map(Why::key),
                    left_out,
                    waits
                ],
            )
        })?;
        self.get(id)
    }

    /// Leaves the next run out (J21), as the person asked: it stands among the runs as left out by them, and the one
    /// after it comes at its own time.
    pub fn skip_next(&self, id: &str) -> Result<Schedule> {
        let before = self.get(id)?;
        let now = now_ms();
        let Some(due) = before.next_at.filter(|_| before.state == "on") else {
            return Err(Error::Invalid("It is not due again, so there is no run to leave out.".into()));
        };
        if matches!(before.when, When::Once { .. }) {
            return Err(Error::Invalid("It runs only once. Give it another time, or delete it.".into()));
        }
        if due <= now {
            return Err(Error::Busy("That run is due now. Leave out the one after it when it has ended.".into()));
        }
        let next = self.next(&before.when, before.ends_at, due);
        let run = uuid::Uuid::now_v7().to_string();
        self.db.with(|c| {
            let t = c.unchecked_transaction()?;
            t.execute(
                "INSERT INTO schedule_runs (id, schedule_id, due_at, started_at, ended_at, state, late, by_hand, note, why) VALUES (?1, ?2, ?3, ?4, ?4, 'skipped', 0, 0, 'You left this run out.', ?5)",
                rusqlite::params![run, id, due, now, Why::You.key()],
            )?;
            t.execute(
                "UPDATE schedules SET next_at = ?2, skipped_at = ?3, state = ?4, updated_at = ?5 WHERE id = ?1",
                rusqlite::params![id, next, due, if next.is_some() { "on" } else { "done" }, now],
            )?;
            t.commit()
        })?;
        self.get(id)
    }

    /// Takes the run that was left out back in, while its time is still ahead.
    pub fn unskip(&self, id: &str) -> Result<Schedule> {
        let before = self.get(id)?;
        let Some(due) = before.skipped_at else {
            return Err(Error::Invalid("No run to come was left out.".into()));
        };
        self.db.with(|c| {
            let t = c.unchecked_transaction()?;
            t.execute("DELETE FROM schedule_runs WHERE schedule_id = ?1 AND due_at = ?2 AND state = 'skipped' AND why = ?3", rusqlite::params![id, due, Why::You.key()])?;
            // One left out before it, if that is still to come, is what is left out now.
            t.execute(
                "UPDATE schedules SET next_at = ?2, updated_at = ?4, state = CASE state WHEN 'done' THEN 'on' ELSE state END,
                 skipped_at = (SELECT max(due_at) FROM schedule_runs WHERE schedule_id = ?1 AND state = 'skipped' AND why = ?3 AND due_at > ?4) WHERE id = ?1",
                rusqlite::params![id, due, Why::You.key(), now_ms()],
            )?;
            t.commit()
        })?;
        self.get(id)
    }

    /// Deletes a schedule: it runs no more and is in no list, and it can be brought back with its runs for 30 days
    /// (J23). Its session stays, with everything its runs wrote.
    pub fn delete(&self, id: &str) -> Result<Schedule> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE schedules SET deleted_at = ?2 WHERE id = ?1", rusqlite::params![id, now_ms()]))?;
        self.any(id)
    }

    /// Brings a deleted schedule back as it was, with its runs. One that was on is due at the next moment its rule
    /// gives from now: what it missed meanwhile is not made up for. One that waited to run once goes on waiting.
    pub fn bring_back(&self, id: &str) -> Result<Schedule> {
        let gone = self.any(id)?;
        if gone.deleted_at.is_none() {
            return Ok(gone);
        }
        let next = match gone.waits_since {
            Some(_) => gone.next_at,
            None => self.next(&gone.when, gone.ends_at, now_ms().max(gone.skipped_at.unwrap_or(0))),
        };
        self.db.with(|c| {
            c.execute(
                "UPDATE schedules SET deleted_at = NULL, next_at = CASE WHEN ?3 THEN ?2 ELSE next_at END, state = CASE WHEN ?3 AND ?2 IS NULL THEN 'done' ELSE state END WHERE id = ?1",
                rusqlite::params![id, next, gone.state == "on"],
            )
        })?;
        self.get(id)
    }

    /// Forgets for good what was deleted more than 30 days ago.
    pub fn forget_deleted(&self, now: i64) -> Result<usize> {
        self.db.with(|c| c.execute("DELETE FROM schedules WHERE deleted_at < ?1", [now - DELETED_KEPT_MS]))
    }

    /// How far the last good run got in each source (J18), by the source's key.
    pub(crate) fn seen(&self, id: &str) -> Result<serde_json::Map<String, serde_json::Value>> {
        let kept: String = self.db.with(|c| c.query_row("SELECT seen FROM schedules WHERE id = ?1", [id], |r| r.get(0)))?;
        Ok(serde_json::from_str(&kept).unwrap_or_default())
    }

    /// Forgets the news earlier runs were shown, but for the last few: they are others' words, and grow with every run.
    pub(crate) fn forget_shown(&self, session_id: &str) -> Result<usize> {
        self.db.with(|c| c.execute("DELETE FROM shown WHERE session_id = ?1 AND n <= (SELECT max(n) FROM shown WHERE session_id = ?1) - 12", [session_id]))
    }

    /// The runs of a schedule, the last first.
    pub fn runs(&self, id: &str, at_most: usize) -> Result<Vec<Run>> {
        self.db.with(|c| {
            let mut q = c.prepare(&format!("SELECT {RUN_COLUMNS} FROM schedule_runs WHERE schedule_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT ?2"))?;
            q.query_map(rusqlite::params![id, at_most as i64], Self::run_row)?.collect::<rusqlite::Result<Vec<_>>>()
        })
    }

    /// The runs before one of them, the last first, and whether there are more before those: read further back in steps.
    pub fn runs_before(&self, id: &str, before: Option<&str>, at_most: usize) -> Result<(Vec<Run>, bool)> {
        let Some(before) = before else {
            let mut runs = self.runs(id, at_most + 1)?;
            let more = runs.len() > at_most;
            runs.truncate(at_most);
            return Ok((runs, more));
        };
        let mut runs = self.db.with(|c| {
            let mut q = c.prepare(&format!(
                "SELECT {RUN_COLUMNS} FROM schedule_runs WHERE schedule_id = ?1 AND (started_at, rowid) < (SELECT started_at, rowid FROM schedule_runs WHERE id = ?2) ORDER BY started_at DESC, rowid DESC LIMIT ?3"
            ))?;
            q.query_map(rusqlite::params![id, before, at_most as i64 + 1], Self::run_row)?.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        let more = runs.len() > at_most;
        runs.truncate(at_most);
        Ok((runs, more))
    }

    /// Writes down that a run has started.
    pub fn start_run(&self, schedule_id: &str, due_at: i64, late: bool, by_hand: bool) -> Result<Run> {
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        self.db.with(|c| {
            let t = c.unchecked_transaction()?;
            t.execute(
                "INSERT INTO schedule_runs (id, schedule_id, due_at, started_at, state, late, by_hand, note) VALUES (?1, ?2, ?3, ?4, 'running', ?5, ?6, '')",
                rusqlite::params![id, schedule_id, due_at, now, i64::from(late), i64::from(by_hand)],
            )?;
            t.execute("UPDATE schedules SET waits_for = NULL WHERE id = ?1", [schedule_id])?;
            t.commit()
        })?;
        self.run(&id)
    }

    /// Writes down that one which is due cannot run yet, and what it waits for. Gives whether that is new.
    pub fn waits(&self, id: &str, why: &str) -> Result<bool> {
        let changed =
            self.db.with(|c| c.execute("UPDATE schedules SET waits_since = COALESCE(waits_since, ?2), waits_for = ?3 WHERE id = ?1 AND waits_for IS NOT ?3", rusqlite::params![id, now_ms(), why]))?;
        Ok(changed > 0)
    }

    /// Forgets a run in which nothing was done yet.
    pub fn take_back(&self, run_id: &str) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM schedule_runs WHERE id = ?1", [run_id])).map(|_| ())
    }

    pub fn run(&self, id: &str) -> Result<Run> {
        self.db
            .with(|c| c.query_row(&format!("SELECT {RUN_COLUMNS} FROM schedule_runs WHERE id = ?1"), [id], Self::run_row).optional())?
            .ok_or_else(|| Error::NotFound(format!("There is no run {id}.")))
    }

    /// Writes down how a run ended, and what follows for its schedule: when it is due next (unless the person
    /// started it), how many runs in a row failed, and a pause after three (J10). `watched`: a monitor's reading.
    /// All of it is kept at once, or none of it.
    pub fn end_run(&self, run_id: &str, state: &str, message_id: Option<&str>, note: &str, watched: Option<&Watched>, also: &Also) -> Result<Schedule> {
        let run = self.run(run_id)?;
        let before = self.any(&run.schedule_id)?;
        // Ended already: it is not counted twice.
        if run.state != "running" {
            return Ok(before);
        }
        let now = now_ms();
        let ended = state.to_string();
        let was_due = !run.by_hand || (state != "skipped" && before.next_at.is_some_and(|at| at <= run.started_at));
        let runs_done = before.runs_done + u32::from(was_due && matches!(state, "done" | "told" | "quiet"));
        let failed = state == "failed";
        let failures = if failed {
            before.failures + 1
        } else if state == "skipped" {
            before.failures
        } else {
            0
        };
        // A missed run is run once, late, and the next is counted from now: missed runs are never run several
        // times over to catch up (J9). One the person started moves nothing, unless it was due already: then this was
        // that run, and there is no second one.
        let next = if was_due { self.next(&before.when, before.ends_at, now.max(run.due_at).max(before.skipped_at.unwrap_or(0))) } else { before.next_at };
        // As many runs as it was to do: done.
        let next = next.filter(|_| before.most_runs.is_none_or(|most| runs_done < most));
        let (state, why, kind) = if before.state != "on" {
            (before.state.clone(), before.paused_why.clone(), before.paused_kind)
        } else if failures >= PAUSES_AFTER {
            ("paused".to_string(), Some(format!("Paused after {failures} runs in a row failed. The last: {}", one_line(note, 200))), also.why)
        } else if next.is_none() {
            ("done".to_string(), None, None)
        } else {
            ("on".to_string(), None, None)
        };
        let watched = watched.map(serde_json::to_string).transpose()?;
        let seen = also.seen.as_ref().map(serde_json::to_string).transpose()?;
        self.db.with(|c| {
            let t = c.unchecked_transaction()?;
            t.execute(
                "UPDATE schedule_runs SET ended_at = ?2, state = ?3, message_id = ?4, note = ?5, why = ?6 WHERE id = ?1",
                rusqlite::params![run_id, now, ended, message_id, one_line(note, 300), also.why.map(Why::key)],
            )?;
            t.execute(
                "UPDATE schedules SET state = ?2, paused_why = ?3, next_at = ?4, last_run_at = ?5, failures = ?6, watched = COALESCE(?7, watched), updated_at = ?5, runs_done = ?8, seen = COALESCE(?9, seen), paused_kind = ?10,
                 waits_since = CASE WHEN ?11 THEN NULL ELSE waits_since END, waits_for = CASE WHEN ?11 THEN NULL ELSE waits_for END WHERE id = ?1",
                rusqlite::params![before.id, state, why, next, now, failures, watched, runs_done, seen, kind.map(Why::key), was_due],
            )?;
            t.commit()
        })?;
        self.any(&before.id)
    }

    /// What a session's answers from paid providers cost since `from_ms`, in dollars (J8).
    pub fn spent(&self, session_id: &str, from_ms: i64) -> Result<f64> {
        self.db.with(|c| c.query_row("SELECT COALESCE(SUM(cost_usd), 0.0) FROM usage WHERE session_id = ?1 AND at >= ?2", rusqlite::params![session_id, from_ms], |r| r.get(0)))
    }

    /// A run left `running` when Demido stopped never finished: it is said to have failed, so that it does
    /// not count as running for ever. Its schedule is due again by its rule. Gives those runs. One that had said nothing in
    /// its session yet is taken back: nothing was done, and its schedule is still due, late, as if Demido had not run (J9). Not
    /// one that was late already, so that a run that brings Demido down is not begun at every start.
    pub fn close_unfinished(&self) -> Result<Vec<Run>> {
        self.db.with(|c| {
            c.execute(
                "DELETE FROM schedule_runs WHERE state = 'running' AND by_hand = 0 AND late = 0 AND NOT EXISTS
                 (SELECT 1 FROM schedules s JOIN messages m ON m.session_id = s.session_id WHERE s.id = schedule_runs.schedule_id AND m.created_at >= schedule_runs.started_at)",
                [],
            )
        })?;
        let ids: Vec<String> = self.db.with(|c| {
            let mut q = c.prepare("SELECT id FROM schedule_runs WHERE state = 'running'")?;
            q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()
        })?;
        for id in &ids {
            self.end_run(id, "failed", None, "Demido stopped while this run was under way.", None, &Also { why: Some(Why::Stopped), ..Also::default() })?;
        }
        ids.iter().map(|id| self.run(id)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (Schedules, Arc<crate::sessions::Sessions>) {
        let db = Arc::new(Db::memory().unwrap());
        (Schedules::new(db.clone()).in_zone(TimeZone::get("Europe/Rome").unwrap()), Arc::new(crate::sessions::Sessions::new(db)))
    }
    fn new(when: When) -> New {
        New { said: "Give me my report every morning at 7".into(), what: "Give me my report".into(), when, ..New::default() }
    }

    #[test]
    fn a_schedule_is_kept_with_its_session_and_is_due_by_its_rule() {
        let (s, sessions) = store();
        let session = sessions.create(Some("Report"), "small").unwrap();
        let made = s.create(&session.id, &new(When::Daily { at: "07:00".into() })).unwrap();
        assert_eq!((made.state.as_str(), made.when_said.as_str(), made.session_id.as_str(), made.model.as_str()), ("on", "Every day at 07:00", session.id.as_str(), "small"));
        let next = made.next_at.unwrap();
        assert!(next > now_ms() && next - now_ms() <= 25 * 3_600_000);
        assert_eq!(s.of_session(&session.id).unwrap().map(|x| x.id), Some(made.id.clone()));
        assert!(s.due(now_ms()).unwrap().is_empty(), "not due yet");
        assert_eq!(s.due(next).unwrap().len(), 1);
        assert!(s.create(&session.id, &new(When::Every { minutes: 5 })).is_err(), "never more often than every 15 minutes");
        let mut nothing = new(When::Daily { at: "07:00".into() });
        nothing.what = " ".into();
        assert!(s.create(&session.id, &nothing).is_err());
        // Its session goes, and it goes with it.
        sessions.delete(&session.id).unwrap();
        assert!(s.get(&made.id).is_err());
    }

    #[test]
    fn three_failed_runs_in_a_row_pause_a_schedule_and_say_why() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Every { minutes: 60 })).unwrap();
        for n in 1..=3 {
            let run = s.start_run(&made.id, made.next_at.unwrap(), false, false).unwrap();
            let after = s.end_run(&run.id, "failed", None, "the model could not be loaded", None, &Also::default()).unwrap();
            assert_eq!(after.failures, n);
            assert_eq!(after.state, if n < 3 { "on" } else { "paused" });
        }
        let paused = s.get(&made.id).unwrap();
        assert!(paused.paused_why.as_deref().unwrap().starts_with("Paused after 3 runs in a row failed. The last: the model could not be loaded"));
        assert!(s.due(i64::MAX).unwrap().is_empty(), "a paused schedule is not due");
        // Turned on again: due from now, and the count starts over.
        let on = s.change(&made.id, &Change { state: Some("on".into()), ..Change::default() }).unwrap();
        assert_eq!((on.state.as_str(), on.failures, on.paused_why), ("on", 0, None));
        assert!(on.next_at.unwrap() > now_ms());
        // A run that went well also starts the count over.
        let run = s.start_run(&made.id, now_ms(), false, false).unwrap();
        s.end_run(&run.id, "failed", None, "x", None, &Also::default()).unwrap();
        let run = s.start_run(&made.id, now_ms(), false, false).unwrap();
        assert_eq!(s.end_run(&run.id, "done", None, "It is done.", None, &Also::default()).unwrap().failures, 0);
        assert_eq!(s.runs(&made.id, 10).unwrap().len(), 5);
        assert_eq!(s.get(&made.id).unwrap().last_run.unwrap().state, "done");
    }

    #[test]
    fn a_missed_run_runs_once_and_the_next_is_counted_from_now() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Every { minutes: 60 })).unwrap();
        // Due ten hours ago (the computer slept): one run, and the next an hour from now, not ten runs.
        let long_ago = now_ms() - 10 * 3_600_000;
        let run = s.start_run(&made.id, long_ago, true, false).unwrap();
        let after = s.end_run(&run.id, "done", None, "Done, late.", None, &Also::default()).unwrap();
        let next = after.next_at.unwrap();
        assert!(next > now_ms() + 59 * 60_000 && next <= now_ms() + 60 * 60_000, "{}", next - now_ms());
        assert!(s.runs(&made.id, 10).unwrap()[0].late);
        // A run the person started does not move the next one.
        let run = s.start_run(&made.id, now_ms(), false, true).unwrap();
        assert_eq!(s.end_run(&run.id, "done", None, "By hand.", None, &Also::default()).unwrap().next_at, Some(next));
        // Once, and run: done.
        let once = s.create(&session.id, &new(When::Once { at_ms: now_ms() + 60_000 })).unwrap();
        let run = s.start_run(&once.id, once.next_at.unwrap(), false, false).unwrap();
        let after = s.end_run(&run.id, "done", None, "Done.", None, &Also::default()).unwrap();
        assert_eq!((after.state.as_str(), after.next_at), ("done", None));
        // A run left running when Demido stopped is closed as failed, once something was said in it.
        let run = s.start_run(&made.id, now_ms(), false, false).unwrap();
        sessions.add(&session.id, "user", "Give me my report", "done", None).unwrap();
        let closed = s.close_unfinished().unwrap();
        assert_eq!((closed.len(), closed[0].why), (1, Some(Why::Stopped)));
        assert_eq!(s.run(&run.id).unwrap().state, "failed");
    }

    #[test]
    fn a_change_keeps_what_it_does_not_name() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Daily { at: "07:00".into() })).unwrap();
        let changed = s.change(&made.id, &Change { when: Some(When::Daily { at: "08:15".into() }), limit_month_usd: Some(Some(2.5)), ..Change::default() }).unwrap();
        assert_eq!((changed.what.as_str(), changed.when_said.as_str(), changed.limit_month_usd), ("Give me my report", "Every day at 08:15", Some(2.5)));
        let paused = s.change(&made.id, &Change { state: Some("paused".into()), ..Change::default() }).unwrap();
        assert_eq!((paused.state.as_str(), paused.paused_why.as_deref(), paused.limit_month_usd), ("paused", Some("Paused by you."), Some(2.5)));
        let off = s.change(&made.id, &serde_json::from_str::<Change>(r#"{"limit_month_usd": null}"#).unwrap()).unwrap();
        assert_eq!(off.limit_month_usd, None);
        assert!(s.change(&made.id, &Change { state: Some("maybe".into()), ..Change::default() }).is_err());
        s.delete(&made.id).unwrap();
        assert!(s.get(&made.id).is_err());
        assert!(sessions.get(&session.id).is_ok(), "the session stays, with what its runs wrote");
    }

    fn at(text: &str) -> i64 {
        text.parse::<jiff::civil::DateTime>().unwrap().to_zoned_datetime(TimeZone::get("Europe/Rome").unwrap()).unwrap().timestamp().as_millisecond()
    }
    fn kept(s: &Schedules, id: &str, sql: &str) {
        s.db.with(|c| c.execute(&format!("UPDATE schedules SET {sql} WHERE id = ?1"), [id])).unwrap();
    }
    fn ran(s: &Schedules, id: &str, due: i64, state: &str) -> Schedule {
        let run = s.start_run(id, due, false, false).unwrap();
        s.end_run(&run.id, state, None, "It ran.", None, &Also::default()).unwrap()
    }

    #[test]
    fn a_schedule_ends_after_its_last_day_or_its_number_of_runs() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let three = s.create(&session.id, &New { most_runs: Some(3), ..new(When::Every { minutes: 60 }) }).unwrap();
        ran(&s, &three.id, now_ms(), "done");
        // One that failed, one left out, and one by hand are none of the three.
        ran(&s, &three.id, now_ms(), "failed");
        ran(&s, &three.id, now_ms(), "skipped");
        let run = s.start_run(&three.id, now_ms(), false, true).unwrap();
        s.end_run(&run.id, "done", None, "By hand.", None, &Also::default()).unwrap();
        assert_eq!(ran(&s, &three.id, now_ms(), "quiet").runs_done, 2);
        let done = ran(&s, &three.id, now_ms(), "done");
        assert_eq!((done.state.as_str(), done.next_at, done.runs_done), ("done", None, 3));
        // Given more runs, it goes on.
        let on = s.change(&three.id, &Change { most_runs: Some(Some(5)), ..Change::default() }).unwrap();
        assert!(on.state == "on" && on.next_at.is_some());
        // A last day: the run after it does not come.
        let soon = s.create(&session.id, &New { ends_at: Some(now_ms() + 90 * 60_000), ..new(When::Every { minutes: 60 }) }).unwrap();
        assert!(soon.next_at.is_some());
        assert_eq!(ran(&s, &soon.id, now_ms() + 60 * 60_000, "done").state, "done");
        assert_eq!(s.change(&soon.id, &serde_json::from_str::<Change>(r#"{"ends_at": null}"#).unwrap()).unwrap().state, "on");
        // What could never run, or ended yesterday, is not kept.
        for wrong in [
            New { ends_at: Some(now_ms() + 60_000), ..new(When::Every { minutes: 60 }) },
            New { ends_at: Some(5), ..new(When::Every { minutes: 60 }) },
            New { most_runs: Some(0), ..new(When::Every { minutes: 60 }) },
        ] {
            assert!(s.create(&session.id, &wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_next_run_can_be_left_out_and_taken_back() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Daily { at: "07:00".into() })).unwrap();
        let first = made.next_at.unwrap();
        let skipped = s.skip_next(&made.id).unwrap();
        let second = skipped.next_at.unwrap();
        assert!(second > first && skipped.skipped_at == Some(first));
        // Never in silence: it stands among the runs.
        let run = &s.runs(&made.id, 5).unwrap()[0];
        assert_eq!((run.state.as_str(), run.due_at, run.why, run.note.as_str()), ("skipped", first, Some(Why::You), "You left this run out."));
        // Neither a run by hand nor a look at the clock brings it back.
        let by_hand = s.start_run(&made.id, now_ms(), false, true).unwrap();
        assert_eq!(s.end_run(&by_hand.id, "done", None, "x", None, &Also::default()).unwrap().next_at, Some(second));
        assert!(s.set_right(now_ms()).unwrap().is_empty());
        // The one after it too, and both taken back one by one.
        let third = s.skip_next(&made.id).unwrap();
        assert_eq!((third.skipped_at, third.next_at.unwrap() > second), (Some(second), true));
        assert_eq!(s.unskip(&made.id).unwrap().skipped_at, Some(first));
        let back = s.unskip(&made.id).unwrap();
        assert_eq!((back.next_at, back.skipped_at, back.state.as_str()), (Some(first), None, "on"));
        assert!(s.unskip(&made.id).is_err());
        assert_eq!(s.runs(&made.id, 9).unwrap().len(), 1, "only the run by hand is left");
        let once = s.create(&session.id, &new(When::Once { at_ms: now_ms() + 60_000 })).unwrap();
        assert!(s.skip_next(&once.id).is_err());
    }

    #[test]
    fn a_deleted_schedule_comes_back_with_its_runs_for_a_month() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Every { minutes: 60 })).unwrap();
        ran(&s, &made.id, now_ms(), "done");
        assert!(s.delete(&made.id).unwrap().deleted_at.is_some());
        assert!(s.get(&made.id).is_err() && s.list().unwrap().is_empty() && s.due(i64::MAX / 2).unwrap().is_empty() && s.of_session(&session.id).unwrap().is_none());
        assert_eq!(sessions.get(&session.id).unwrap().schedule_id, None, "its session is one like any other meanwhile");
        assert_eq!(s.deleted().unwrap().len(), 1);
        // It was due long ago when it comes back: from now on again, not made up for.
        kept(&s, &made.id, "next_at = 1000");
        let back = s.bring_back(&made.id).unwrap();
        assert!(back.next_at.unwrap() > now_ms() && back.state == "on" && s.deleted().unwrap().is_empty());
        assert_eq!(s.runs(&made.id, 9).unwrap().len(), 1);
        s.delete(&made.id).unwrap();
        assert_eq!(s.forget_deleted(now_ms() + 29 * 86_400_000).unwrap(), 0);
        assert_eq!(s.forget_deleted(now_ms() + 31 * 86_400_000).unwrap(), 1);
        assert!(s.bring_back(&made.id).is_err());
    }

    #[test]
    fn runs_are_read_further_back_in_steps() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Every { minutes: 60 })).unwrap();
        for n in 0..7 {
            ran(&s, &made.id, n, "done");
        }
        let mut seen: Vec<i64> = Vec::new();
        let mut before: Option<String> = None;
        loop {
            let (runs, more) = s.runs_before(&made.id, before.as_deref(), 3).unwrap();
            seen.extend(runs.iter().map(|r| r.due_at));
            before = runs.last().map(|r| r.id.clone());
            if !more {
                break;
            }
        }
        assert_eq!(seen, [6, 5, 4, 3, 2, 1, 0], "each once, the last first");
    }

    #[test]
    fn a_clock_that_moved_leaves_no_schedule_waiting_and_repeats_no_run() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let daily = s.create(&session.id, &new(When::Daily { at: "07:00".into() })).unwrap();
        let hourly = s.create(&session.id, &new(When::Every { minutes: 60 })).unwrap();
        let once = s.create(&session.id, &new(When::Once { at_ms: at("2031-01-01T09:00") })).unwrap();
        let next = |id: &str| s.get(id).unwrap().next_at.unwrap();
        // The clock stood at 2030 for a while, and both ran then: their next runs would be years away.
        s.db.with(|c| {
            c.execute(
                "INSERT INTO schedule_runs (id, schedule_id, due_at, started_at, state, late, by_hand, note) VALUES ('x', ?1, ?2, ?2, 'done', 0, 0, '')",
                rusqlite::params![daily.id, at("2030-05-01T07:00")],
            )
        })
        .unwrap();
        kept(&s, &daily.id, &format!("next_at = {}", at("2030-05-02T07:00")));
        kept(&s, &hourly.id, &format!("next_at = {}", at("2030-05-01T08:00")));
        let now = at("2027-01-10T10:00");
        assert_eq!(s.set_right(now).unwrap().len(), 2);
        assert_eq!((next(&daily.id), next(&hourly.id)), (at("2027-01-11T07:00"), at("2027-01-10T11:00")));
        assert_eq!(next(&once.id), at("2031-01-01T09:00"), "a moment stays the moment it is");
        assert!(s.set_right(now).unwrap().is_empty(), "right once is right");
        // It ran at 07:00, and the clock was put back by a minute, or by an hour: not twice that day.
        s.db.with(|c| {
            c.execute(
                "INSERT INTO schedule_runs (id, schedule_id, due_at, started_at, state, late, by_hand, note) VALUES ('y', ?1, ?2, ?2, 'done', 0, 0, '')",
                rusqlite::params![daily.id, at("2027-01-11T07:00")],
            )
        })
        .unwrap();
        kept(&s, &daily.id, &format!("next_at = {}", at("2027-01-12T07:00")));
        for clock in ["2027-01-11T06:59", "2027-01-11T06:00"] {
            assert!(s.set_right(at(clock)).unwrap().is_empty());
        }
        assert_eq!(next(&daily.id), at("2027-01-12T07:00"));
        // In another time zone, 7 o'clock is 7 o'clock there.
        let there = Schedules::new(s.db.clone()).in_zone(TimeZone::get("Asia/Tokyo").unwrap());
        there.set_right(at("2027-01-11T12:00")).unwrap();
        assert_eq!(next(&daily.id), at("2027-01-11T23:00"), "07:00 in Tokyo is 23:00 in Rome");
    }

    #[test]
    fn a_rule_that_cannot_be_read_stands_still_and_says_so() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let made = s.create(&session.id, &new(When::Every { minutes: 60 })).unwrap();
        kept(&s, &made.id, r#"rule = '{"kind":"when the moon is full"}', next_at = 5"#);
        let lost = s.get(&made.id).unwrap();
        assert_eq!((lost.state.as_str(), lost.paused_kind, lost.next_at), ("paused", Some(Why::Rule), None));
        assert!(lost.paused_why.unwrap().contains("could not be read") && s.due(i64::MAX / 2).unwrap().is_empty());
        assert!(s.change(&made.id, &Change { state: Some("on".into()), ..Change::default() }).is_err());
        // Another change leaves the rule as it is written; a new time turns it on again.
        s.change(&made.id, &Change { what: Some("Report".into()), ..Change::default() }).unwrap();
        assert_eq!(s.get(&made.id).unwrap().paused_kind, Some(Why::Rule));
        let on = s.change(&made.id, &Change { when: Some(When::Daily { at: "07:00".into() }), ..Change::default() }).unwrap();
        assert!(on.state == "on" && on.next_at.is_some() && on.paused_why.is_none());
    }

    #[test]
    fn a_monitor_can_watch_something_else_and_a_task_is_given_what_is_new() {
        let (s, sessions) = store();
        let session = sessions.create(None, "small").unwrap();
        let watch = |url: &str, below: f64| Watch { url: url.into(), price: Price::Below { below } };
        let monitor = s.create(&session.id, &New { watch: Some(watch("https://shop.example.com/a", 70.0)), ..new(When::Every { minutes: 360 }) }).unwrap();
        let run = s.start_run(&monitor.id, now_ms(), false, false).unwrap();
        s.end_run(&run.id, "quiet", None, "79 EUR", Some(&Watched { first: Some(79.0), last: Some(79.0), ..Watched::default() }), &Also::default()).unwrap();
        let other = s.change(&monitor.id, &Change { watch: Some(watch("https://shop.example.com/b", 60.0)), ..Change::default() }).unwrap();
        assert_eq!((other.watched, other.watch_said.as_deref()), (None, Some("The price at shop.example.com is under 60")));
        assert!(s.change(&monitor.id, &Change { gives: Some(vec![Source::Mail { account: None }]), ..Change::default() }).is_err(), "a monitor is given nothing else");
        let task = s.create(&session.id, &New { gives: vec![Source::Mail { account: None }], only_new: true, tell: Tell::Trouble, ..new(When::Daily { at: "07:00".into() }) }).unwrap();
        assert_eq!((task.gives.len(), task.only_new, task.tell), (1, true, Tell::Trouble));
        assert!(s.change(&task.id, &Change { watch: Some(watch("https://shop.example.com/a", 70.0)), ..Change::default() }).is_err());
        assert!(s.change(&task.id, &Change { gives: Some(vec![Source::Folder { path: "/nowhere/at/all".into() }]), ..Change::default() }).is_err());
        // How far a run got is kept when it went well, and a failed one leaves it as it was.
        let mark = |n: i64| serde_json::Map::from_iter([("mail:".to_string(), serde_json::json!({ "at": n }))]);
        let run = s.start_run(&task.id, now_ms(), false, false).unwrap();
        s.end_run(&run.id, "done", None, "x", None, &Also { seen: Some(mark(1)), ..Also::default() }).unwrap();
        ran(&s, &task.id, now_ms(), "failed");
        assert_eq!(s.seen(&task.id).unwrap(), mark(1));
    }
}
