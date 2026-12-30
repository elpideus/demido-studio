//! Running schedules when they are due (DECISIONS J1 to J10).
//!
//! The server looks every few seconds (`LOOK_EVERY`) and runs what is due: tasks one at a time, and monitors beside
//! them, never behind them. A run of a task is the schedule's words said in its session, answered as any request is,
//! at Autonomous (J2); a run of a monitor reads the shop's own price, by code, and needs no model at all (J5). A run
//! whose model is on this computer waits for an answer that uses one here, rather than taking the model from it (J7).
//! An answer that waits for the person uses none, however long that takes, and one at a provider takes nothing from
//! this computer. A run that was missed while the computer slept
//! or Demido was not running is run once when it can be, and said to be late; missed runs are never run
//! several times over (J9). A run that cannot have its model is left out; but one that comes only once stays due, says
//! since when it waits, and runs when it can (`not_yet`). What a run did is in the schedule's session, and the window is
//! told (J6).
//!
//! A run that is given what is new since the last (J18) is shown it before it begins. A fault in a run ends that run and
//! no more than that (J24), and a run whose end could not be saved is saved as soon as it can be, never said to be done
//! before.

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{FutureExt, StreamExt};
use serde_json::json;
use tokio::task::JoinSet;

use super::news::Fresh;
use super::when::{Price, Watch, When, number};
use super::{Also, New, Run, Schedule, Schedules, Watched, Why, one_line};
use crate::chat::Chat;
use crate::events::EventLog;
use crate::jobs::{kept_running, said_by, tell};
use crate::sessions::{Session, Sessions};
use crate::{Error, Result, now_ms};

/// How often the server looks for what is due.
pub const LOOK_EVERY: Duration = Duration::from_secs(20);
/// A run that starts later than this after its time is said to be late.
pub const LATE_AFTER_MS: i64 = 2 * 60_000;
/// The longest a run of a task may take before it is stopped.
const AT_MOST: Duration = Duration::from_secs(30 * 60);
/// The longest a run waits for another answer to be done with its model.
const WAITS_AT_MOST: Duration = Duration::from_secs(30 * 60);
/// The longest the reading of what is new may take, all of it together.
const NEWS_AT_MOST: Duration = Duration::from_secs(5 * 60);
/// How long one that runs only once waits for its model before it is left out after all: over a weekend, or a week away.
const ONCE_WAITS_AT_MOST_MS: i64 = 7 * 24 * 60 * 60_000;
/// How often a server that is off is asked again for one that waits for it.
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(60);

/// What one that runs only once waits for.
const ITS_SESSION: &str = "Its session is still being answered.";
const THE_MODELS: &str = "Another session is still being answered by a model on this computer.";
pub(super) const ITS_SERVER: &str = "The server its model is on does not answer.";

/// How many monitors are read at once at most.
const MONITORS_AT_ONCE: usize = 4;

/// How a run ended.
struct Outcome {
    state: &'static str,
    message: Option<String>,
    note: String,
    watched: Option<Watched>,
    also: Also,
    /// Nothing was done, and later it may be: what for.
    waits_for: Option<&'static str>,
}

impl Outcome {
    fn new(state: &'static str, note: impl Into<String>) -> Self {
        Self { state, message: None, note: note.into(), watched: None, also: Also::default(), waits_for: None }
    }
    fn failed(why: Why, note: impl Into<String>) -> Self {
        Self { also: Also { why: Some(why), ..Also::default() }, ..Self::new("failed", note) }
    }
    fn skipped(why: Why, note: impl Into<String>) -> Self {
        Self { also: Also { why: Some(why), ..Also::default() }, ..Self::new("skipped", note) }
    }
}

/// A run that ended, and whose end could not be saved yet.
struct Unsaved {
    run: String,
    outcome: Outcome,
}

/// Takes a schedule off the running ones when its run ends, however it ends.
struct Running<'a> {
    of: &'a Scheduler,
    id: &'a str,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.of.running().remove(self.id);
    }
}

pub struct Scheduler {
    schedules: Arc<Schedules>,
    sessions: Arc<Sessions>,
    chat: Arc<Chat>,
    events: Arc<EventLog>,
    /// The schedules running now: one is never run twice at once.
    running: Mutex<HashSet<String>>,
    /// The schedules waiting for the vault to be unlocked, said once each (U43).
    waiting: Mutex<HashSet<String>>,
    /// Runs that ended and could not be saved, by their schedule: it does not run again before they are.
    unsaved: Mutex<HashMap<String, Unsaved>>,
    /// What went wrong with the schedules themselves since the last look: a run that could not be begun or saved.
    trouble: Mutex<Option<String>>,
    /// Tests only: the next run breaks, as a fault in Demido would break it.
    #[cfg(test)]
    pub(crate) breaks: AtomicBool,
    /// When the server of one that waits for it was last asked.
    asked: Mutex<HashMap<String, Instant>>,
    at_most: Duration,
    waits_at_most: Duration,
    look: Duration,
    asked_again_after: Duration,
}

impl Scheduler {
    pub fn new(schedules: Arc<Schedules>, sessions: Arc<Sessions>, chat: Arc<Chat>, events: Arc<EventLog>) -> Self {
        Self {
            schedules,
            sessions,
            chat,
            events,
            running: Mutex::default(),
            waiting: Mutex::default(),
            unsaved: Mutex::default(),
            trouble: Mutex::default(),
            #[cfg(test)]
            breaks: AtomicBool::new(false),
            asked: Mutex::default(),
            at_most: AT_MOST,
            waits_at_most: WAITS_AT_MOST,
            look: Duration::from_millis(500),
            asked_again_after: ASKED_AGAIN_AFTER,
        }
    }

    /// Tests only: shorter waits.
    #[cfg(test)]
    pub(crate) fn quicker(mut self, at_most: Duration, waits_at_most: Duration) -> Self {
        (self.at_most, self.waits_at_most, self.look, self.asked_again_after) = (at_most, waits_at_most, Duration::from_millis(10), Duration::ZERO);
        self
    }

    pub fn schedules(&self) -> &Arc<Schedules> {
        &self.schedules
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn unsaved(&self) -> std::sync::MutexGuard<'_, HashMap<String, Unsaved>> {
        self.unsaved.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Notes what went wrong, for the next look to say (`jobs`): a full disk is no fault of one run.
    fn troubled(&self, what: String) {
        tracing::warn!("{what}");
        self.tells(what);
    }

    fn tells(&self, what: String) {
        *self.trouble.lock().unwrap_or_else(|e| e.into_inner()) = Some(what);
    }

    /// Whether a schedule is running now.
    pub fn is_running(&self, id: &str) -> bool {
        self.running().contains(id)
    }

    /// Makes a schedule and the session of its own that its runs are in (J1). Its session runs at
    /// Autonomous, and its level is never asked about (J2). A program such as Claude Code or OpenCode is not
    /// offered: their terms are for a person's own use, not for runs with nobody there (U23).
    pub async fn make(&self, new: &New) -> Result<Schedule> {
        make_with(&self.chat, &self.schedules, &self.events, new).await
    }

    /// Looks for what is due every few seconds, for as long as the server runs. A task may take half an hour, or wait as
    /// long for its model: the monitors due meanwhile are read all the same. A fault in one round ends neither (J24).
    pub async fn keep_looking(self: &Arc<Self>) {
        let this: &Self = self;
        let tasks = kept_running("schedule tasks", "Your schedules", LOOK_EVERY, self.events.clone(), move || this.tasks_round());
        let under_way: Mutex<JoinSet<()>> = Mutex::default();
        let under_way = &under_way;
        let monitors = kept_running("schedules", "Your schedules", LOOK_EVERY, self.events.clone(), move || std::future::ready(self.monitors_round(under_way)));
        tokio::join!(tasks, monitors);
    }

    async fn tasks_round(&self) -> Result<()> {
        self.run_tasks(now_ms()).await;
        Ok(())
    }

    /// Begins the monitors that are due, each on its own, and says what went wrong since the last round. This round is
    /// never held up, so it also puts right what a moved clock left wrong, and saves what could not be saved.
    fn monitors_round(self: &Arc<Self>, under_way: &Mutex<JoinSet<()>>) -> Result<()> {
        self.put_in_order(now_ms());
        let mut under_way = under_way.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(ended) = under_way.try_join_next() {
            if let Err(e) = ended {
                self.troubled(format!("A monitor broke off: {e}"));
            }
        }
        for schedule in self.due(now_ms(), true) {
            if under_way.len() < MONITORS_AT_ONCE && !self.is_running(&schedule.id) {
                let this = self.clone();
                under_way.spawn(async move { this.run_due(schedule).await });
            }
        }
        match self.trouble.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(trouble) => Err(Error::Other(trouble)),
            None => Ok(()),
        }
    }

    /// What is done before each look: the next times are put right after the clock or the time zone moved (J24), runs
    /// whose end could not be saved are saved, and what was deleted long ago is forgotten.
    fn put_in_order(&self, now: i64) {
        self.unsaved().retain(|_, kept| match self.end(&kept.run, &kept.outcome) {
            Ok(_) => false,
            Err(e) => {
                self.troubled(format!("How a run of a schedule ended could not be saved: {e}"));
                true
            }
        });
        match self.schedules.set_right(now) {
            Ok(moved) => {
                for schedule in moved {
                    tell(&self.events, "schedule.moved", &schedule.id, json!({ "what": schedule.what, "next_at": schedule.next_at }));
                }
            }
            Err(e) => self.troubled(format!("The next times of the schedules could not be looked at: {e}")),
        }
        if let Err(e) = self.schedules.forget_deleted(now) {
            self.troubled(format!("The schedules deleted long ago could not be cleared away: {e}"));
        }
    }

    /// Says of each run left unfinished when Demido stopped that it failed, in the log and in the window (J10).
    pub fn close_unfinished(&self) -> Result<usize> {
        let runs = self.schedules.close_unfinished()?;
        for run in &runs {
            self.say_it_ran(run, &self.schedules.any(&run.schedule_id)?);
        }
        Ok(runs.len())
    }

    /// Runs whatever is due by `now`, and ends when all of it has run.
    pub async fn look(&self, now: i64) {
        self.put_in_order(now);
        let monitors = futures_util::stream::iter(self.due(now, true)).for_each_concurrent(MONITORS_AT_ONCE, |schedule| self.run_due(schedule));
        tokio::join!(self.run_tasks(now), monitors);
    }

    /// The tasks due by `now`, one at a time, the longest waiting first.
    async fn run_tasks(&self, now: i64) {
        for schedule in self.due(now, false) {
            self.run_due(schedule).await;
        }
    }

    /// What is due by `now`: the monitors, or the tasks.
    fn due(&self, now: i64, monitors: bool) -> Vec<Schedule> {
        match self.schedules.due(now) {
            Ok(due) => due.into_iter().filter(|s| s.watch.is_some() == monitors).collect(),
            Err(e) => {
                self.troubled(format!("The schedules could not be read: {e}"));
                Vec::new()
            }
        }
    }

    /// Runs one that is due, unless it must wait.
    async fn run_due(&self, schedule: Schedule) {
        if self.is_running(&schedule.id) || self.chat.stopping() {
            return;
        }
        // A run that needs a provider's key waits while the vault is locked, still due, and so runs once, late,
        // when the vault is unlocked (U43, as a missed run does).
        let needs_a_key = schedule.watch.is_none() && self.sessions.get(&schedule.session_id).is_ok_and(|s| self.chat.needs_a_key(&s.model));
        if needs_a_key && self.chat.vault_locked() {
            if self.waiting.lock().unwrap_or_else(|e| e.into_inner()).insert(schedule.id.clone()) {
                let _ = self.events.append("schedule.waiting", Some(&schedule.id), json!({ "for": "the vault" }));
            }
            return;
        }
        self.waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&schedule.id);
        if let Some(why) = self.not_yet(&schedule).await {
            return self.put_off(&schedule.id, why);
        }
        // It may have been run by hand, paused or given another time while it was behind others.
        if !self.schedules.get(&schedule.id).is_ok_and(|now| now.state == "on" && now.next_at == schedule.next_at) {
            return;
        }
        match self.run(&schedule.id, false).await {
            Ok(_) | Err(Error::Busy(_)) => {}
            // By its id: what it is for is in the person's words, and this goes into the log (F45).
            Err(e) => {
                tracing::warn!("A run of the schedule {} could not be made: {e}", schedule.id);
                self.tells(format!("A run could not be made: {e}"));
            }
        }
    }

    /// What one that runs only once waits for, when its model cannot be used now: it has no next time to be done at. A
    /// monitor needs its model only where a page does not say its price; that it does is known once it waited.
    async fn not_yet(&self, schedule: &Schedule) -> Option<&'static str> {
        if !may_wait(schedule) || (schedule.watch.is_some() && schedule.waits_since.is_none()) {
            return None;
        }
        let session = self.sessions.get(&schedule.session_id).ok()?;
        if let Some(why) = self.in_its_way(&session) {
            return Some(why);
        }
        let asked = || self.asked.lock().unwrap_or_else(|e| e.into_inner());
        if asked().get(&schedule.id).is_some_and(|at| at.elapsed() < self.asked_again_after) {
            return Some(ITS_SERVER);
        }
        let answers = self.chat.its_server_answers(&session.model).await.is_ok();
        if answers {
            asked().remove(&schedule.id);
            return None;
        }
        asked().insert(schedule.id.clone(), Instant::now());
        Some(ITS_SERVER)
    }

    /// Leaves one due, and says once what it waits for.
    fn put_off(&self, id: &str, why: &str) {
        match self.schedules.waits(id, why) {
            Ok(true) => {
                let _ = self.events.append("schedule.waiting", Some(id), json!({ "for": why }));
            }
            Ok(false) => {}
            Err(e) => tracing::warn!("That the schedule {id} waits could not be written down: {e}"),
        }
    }

    /// Runs a schedule now. `by_hand`: the person asked for it ("Run now"); its next time does not move, unless it was
    /// due already: then this is that run.
    pub async fn run(&self, id: &str, by_hand: bool) -> Result<Run> {
        if !self.running().insert(id.to_string()) {
            return Err(Error::Busy("This schedule is running already.".into()));
        }
        let _until_it_ends = Running { of: self, id };
        self.run_once(id, by_hand).await
    }

    async fn run_once(&self, id: &str, by_hand: bool) -> Result<Run> {
        if self.unsaved().contains_key(id) {
            return Err(Error::Busy("How its last run ended could not be saved yet. Is the disk full? It runs again once that is saved.".into()));
        }
        let schedule = self.schedules.get(id)?;
        if schedule.paused_kind == Some(Why::Rule) {
            return Err(Error::Invalid(schedule.paused_why.unwrap_or_default()));
        }
        let now = now_ms();
        let due = if by_hand { now } else { schedule.next_at.unwrap_or(now) };
        let late = !by_hand && now - due > LATE_AFTER_MS;
        let run = self.schedules.start_run(&schedule.id, due, late, by_hand)?;
        tell(&self.events, "schedule.started", &schedule.id, json!({ "run": run.id, "session": schedule.session_id, "late": late, "by_hand": by_hand }));
        // A model the run loads is unloaded when it ends (J7); one that was loaded already stays.
        let model = self.sessions.get(&schedule.session_id).map(|s| s.model).ok();
        let was_loaded = match &model {
            Some(model) => self.chat.loaded(model).await,
            None => true,
        };
        // A fault in it is this run's end, and nothing more: the next comes at its time (J24).
        let work = AssertUnwindSafe(async {
            #[cfg(test)]
            assert!(!self.breaks.swap(false, std::sync::atomic::Ordering::Relaxed), "broken by its test");
            match &schedule.watch {
                Some(watch) => self.watch(&schedule, watch).await,
                None => self.task(&schedule).await,
            }
        });
        let mut outcome = work.catch_unwind().await.unwrap_or_else(|fault| Outcome::failed(Why::Fault, format!("A fault in Demido ended it: {}.", said_by(fault.as_ref()))));
        if let Some(model) = model.filter(|_| !was_loaded) {
            self.chat.unload_after_a_run(&model).await;
        }
        // Demido stops, and nothing was said in it yet: nothing was done, and it is still due when Demido is back (J9).
        if !by_hand && self.chat.stopping() && outcome.message.is_none() && matches!(outcome.state, "failed" | "skipped") {
            self.schedules.take_back(&run.id)?;
            return Ok(Run { state: outcome.state.into(), note: outcome.note, why: outcome.also.why, ..run });
        }
        if let Some(why) = outcome.waits_for.filter(|_| !by_hand) {
            if may_wait(&schedule) {
                self.schedules.take_back(&run.id)?;
                self.put_off(id, why);
                return Ok(Run { state: outcome.state.into(), note: outcome.note, why: outcome.also.why, ..run });
            }
            if schedule.waits_since.is_some() {
                outcome.note = format!("It waited for seven days. {}", outcome.note);
            }
        }
        match self.end(&run.id, &outcome) {
            Ok(run) => Ok(run),
            Err(e) => {
                // Kept here, and saved at the next look that can: until then it is neither done nor run again.
                self.unsaved().insert(id.to_string(), Unsaved { run: run.id, outcome });
                Err(Error::Other(format!("The run ended, but that could not be saved: {e}")))
            }
        }
    }

    /// Saves how a run ended, and says it.
    fn end(&self, run_id: &str, outcome: &Outcome) -> Result<Run> {
        let after = self.schedules.end_run(run_id, outcome.state, outcome.message.as_deref(), &outcome.note, outcome.watched.as_ref(), &outcome.also)?;
        let run = self.schedules.run(run_id)?;
        self.say_it_ran(&run, &after);
        Ok(run)
    }

    /// The window says what a run gave (J6); a monitor that spoke up and a run that failed most of all, and as much of it
    /// as the person wants told (J22).
    fn say_it_ran(&self, run: &Run, after: &Schedule) {
        // What it changed, said by Demido whatever its answer says (J15).
        let made = run.message_id.as_deref().and_then(|m| self.chat.made(&after.session_id, m).ok()).unwrap_or_default();
        tell(
            &self.events,
            "schedule.ran",
            &after.id,
            json!({
                "run": run.id, "session": after.session_id, "what": after.what, "watch": after.watch_said,
                "state": run.state, "note": run.note, "why": run.why, "late": run.late, "by_hand": run.by_hand, "message": run.message_id,
                "paused": after.state == "paused", "paused_why": after.paused_why, "tell": after.tell, "deleted": after.deleted_at.is_some(),
                "made": made,
            }),
        );
    }

    /// A task: the schedule's words, said in its session, and answered as any request is.
    async fn task(&self, schedule: &Schedule) -> Outcome {
        let session = match self.sessions.get(&schedule.session_id) {
            Ok(session) => session,
            Err(e) => return Outcome::failed(Why::Fault, format!("Its session could not be opened: {e}")),
        };
        if let Err(e) = refuse_a_program(&session.model) {
            return Outcome::skipped(Why::Model, e.to_string());
        }
        if let Some(cannot) = self.past_its_limit(schedule, &session) {
            return cannot;
        }
        if let Some(cannot) = self.cannot_be_asked(&session.model).await {
            return cannot;
        }
        // Schedules have no permission level: they always run autonomously (J2, the owner's direction).
        if session.permission != "autonomous"
            && let Err(e) = self.chat.set_permission(&session.id, "autonomous")
        {
            return Outcome::failed(Why::Fault, format!("Its session could not be set to run on its own: {e}"));
        }
        // Read before it waits for its model: with nothing new, one that runs only for that needs none (J18).
        let given = match self.news(schedule, &session).await {
            Ok(given) => given,
            Err(could_not) => return *could_not,
        };
        let seen = (!given.is_empty()).then(|| schedule.gives.iter().zip(&given).map(|(source, fresh)| (source.key(), fresh.mark.clone())).collect());
        if schedule.only_new && !given.is_empty() && given.iter().all(|fresh| fresh.count == 0) {
            let missing: Vec<&str> = given.iter().filter_map(|fresh| fresh.missing.as_deref()).collect();
            let note = match missing.is_empty() {
                true => "Nothing was new since the last run, so its model was not asked.".to_string(),
                false => format!("Nothing was new in what could be read, so its model was not asked. {}", missing.join(" ")),
            };
            return Outcome { also: Also { why: None, seen }, ..Outcome::new("quiet", note) };
        }
        if let Some(gave_up) = self.waits_its_turn(&session).await {
            return gave_up;
        }
        if let Err(why) = self.chat.its_server_answers(&session.model).await {
            return server_is_off(&why);
        }
        let said = match self.shown(schedule, &session, &given) {
            Ok(said) => said,
            Err(e) => return Outcome::failed(Why::Fault, format!("What is new could not be kept for it: {e}")),
        };
        let turn = match self.chat.say(&session.id, &said) {
            Ok(turn) => turn,
            Err(e) => return Outcome::failed(Why::Answer, format!("It could not be started: {e}")),
        };
        let answer = turn.answer.id;
        let started = std::time::Instant::now();
        loop {
            match self.sessions.message(&answer) {
                Ok(m) if m.state != "answering" => {
                    return match m.state.as_str() {
                        "done" => Outcome {
                            message: Some(answer),
                            also: Also { why: None, seen },
                            ..Outcome::new("done", Some(one_line(&crate::plain::words(&m.content), 200)).filter(|n| !n.is_empty()).unwrap_or_else(|| "It answered.".into()))
                        },
                        ended => {
                            let why = self.why_it_failed(&session.model, ended).await;
                            Outcome { message: Some(answer), ..Outcome::failed(why, m.problem.unwrap_or_else(|| format!("The answer ended {}.", m.state))) }
                        }
                    };
                }
                Ok(_) if started.elapsed() > self.at_most => {
                    self.chat.stop(&session.id);
                    // Stopping ends the answer; what it wrote so far stays in the session.
                    for _ in 0..200 {
                        if !self.chat.answering(&session.id) {
                            break;
                        }
                        tokio::time::sleep(self.look).await;
                    }
                    return Outcome { message: Some(answer), ..Outcome::failed(Why::Time, format!("It took longer than {} minutes, so it was stopped.", self.at_most.as_secs() / 60)) };
                }
                Ok(_) => tokio::time::sleep(self.look).await,
                Err(e) => return Outcome::failed(Why::Fault, format!("Its answer could not be read: {e}")),
            }
        }
    }

    /// What is new in each source a schedule is given (J18), in their order. A source on the other side that does not
    /// answer leaves the run out; one that cannot be read at all fails it, as nothing it says could be true.
    async fn news(&self, schedule: &Schedule, session: &Session) -> std::result::Result<Vec<Fresh>, Box<Outcome>> {
        if schedule.gives.is_empty() {
            return Ok(Vec::new());
        }
        if self.chat.tools_told(session).is_none() {
            return Err(Box::new(Outcome::failed(Why::Tools, "It is given what is new, and a model reads that with a tool; tools are off (Settings, Tools).")));
        }
        let seen = self.schedules.seen(&schedule.id).map_err(|e| Outcome::failed(Why::Fault, format!("How far its last run got could not be read: {e}")))?;
        let all = async {
            let mut all = Vec::new();
            for source in &schedule.gives {
                all.push(source.fresh(&self.chat, &session.id, seen.get(&source.key()), now_ms()).await.map_err(|not| {
                    let why = not.why.trim_end_matches('.');
                    match not.away {
                        true => Outcome::skipped(Why::News, format!("What is new could not be read just now, so this run was left out: {why}.")),
                        false => Outcome::failed(Why::News, format!("What is new could not be read: {why}.")),
                    }
                })?);
            }
            Ok(all)
        };
        tokio::time::timeout(NEWS_AT_MOST, all).await.unwrap_or_else(|_| Err(Box::new(Outcome::skipped(Why::News, "What is new could not be read within five minutes, so this run was left out."))))
    }

    /// What a run says in its session: the schedule's words, and the number of each thing that is new. The things
    /// themselves are shown as others' words, never put among the person's own (J18, as I26 has it).
    fn shown(&self, schedule: &Schedule, session: &Session, given: &[Fresh]) -> Result<String> {
        let mut said = schedule.what.clone();
        for (at, (source, fresh)) in schedule.gives.iter().zip(given).enumerate() {
            let n = match fresh.count {
                // Where something could not be read, that is said in what it is shown.
                0 if fresh.missing.is_none() => None,
                _ => Some(self.sessions.show(&session.id, fresh.kind, &fresh.title, fresh.address.as_deref(), &fresh.text)?),
            };
            said.push_str(if at == 0 { "\n\n" } else { "\n" });
            said.push_str(&source.told(n));
        }
        if !given.is_empty() {
            self.schedules.forget_shown(&session.id)?;
        }
        Ok(said)
    }

    /// A paid provider: only up to the schedule's own limit for the month (J8). The limit for everything is the
    /// provider's own, and holds as for any session.
    fn past_its_limit(&self, schedule: &Schedule, session: &Session) -> Option<Outcome> {
        let limit = schedule.limit_month_usd?;
        crate::providers::split(&session.model).filter(|(d, _)| d.id != crate::providers::own::OWN)?;
        let (from, _) = crate::providers::this_month();
        match self.schedules.spent(&session.id, from) {
            Ok(spent) if spent >= limit => {
                let then = if matches!(schedule.when, When::Once { .. }) { "Raise the limit and run it by hand." } else { "It runs again next month, or when the limit is raised." };
                Some(Outcome::skipped(Why::Limit, format!("Its limit for this month is spent: ${spent:.2} of ${limit:.2}. {then}")))
            }
            Ok(_) => None,
            Err(e) => Some(Outcome::failed(Why::Fault, format!("What it spent this month could not be read: {e}"))),
        }
    }

    /// What keeps its model from being asked at all, before anything is begun.
    async fn cannot_be_asked(&self, model: &str) -> Option<Outcome> {
        match self.chat.cannot_be_asked(model).await? {
            // Money comes back with the month, and a model that is gone does not.
            (Why::Limit, said) => Some(Outcome::skipped(Why::Limit, format!("There is nothing left to spend on its model, so this run was left out. {said}"))),
            (why, said) => Some(Outcome::failed(why, said)),
        }
    }

    /// The kind of why an answer failed, from how things stand and not from its words.
    async fn why_it_failed(&self, model: &str, ended: &str) -> Why {
        if ended == "stopped" {
            return Why::Stopped;
        }
        if self.chat.its_server_answers(model).await.is_err() {
            return Why::Server;
        }
        self.chat.cannot_be_asked(model).await.map_or(Why::Answer, |(why, _)| why)
    }

    /// Waits while a run would take the model from an answer (J7), or its own session is being answered: at most so long.
    /// A run that gave up waiting is skipped, not failed: nothing is wrong with the schedule, and it is not paused for it.
    /// `None` when its turn has come.
    async fn waits_its_turn(&self, session: &Session) -> Option<Outcome> {
        let waited_from = Instant::now();
        loop {
            let why = self.in_its_way(session)?;
            if waited_from.elapsed() > self.waits_at_most {
                let minutes = self.waits_at_most.as_secs() / 60;
                let note = if why == ITS_SESSION {
                    format!("Its session was still being answered after {minutes} minutes, so this run was left out.")
                } else {
                    format!("Another session was still being answered after {minutes} minutes, so this run was left out rather than take the model from it.")
                };
                return Some(Outcome { waits_for: Some(why), ..Outcome::skipped(Why::Busy, note) });
            }
            tokio::time::sleep(self.look).await;
        }
    }

    /// The answer a run has to wait for now, if there is one.
    fn in_its_way(&self, session: &Session) -> Option<&'static str> {
        let here = crate::providers::split(&session.model).is_none();
        if self.chat.answering(&session.id) { Some(ITS_SESSION) } else { (here && !self.chat.models_in_use().is_empty()).then_some(THE_MODELS) }
    }

    /// A monitor: the shop's own price, read by code from the page's product data and compared by code (J5).
    /// It says something only when what it watches for becomes true; while it stays true, nothing more.
    async fn watch(&self, schedule: &Schedule, watch: &Watch) -> Outcome {
        let stop = AtomicBool::new(false);
        let (offers, address) = match self.chat.offers_at(&watch.url, &stop).await {
            Ok(found) => found,
            Err(e) => return Outcome::failed(Why::Page, format!("The page could not be read: {e}.")),
        };
        // The shop's own data where there is one; where there is none, the page's text read for its price by
        // the schedule's model, and the person told so (J5).
        let (price_now, currency, line, address, by_model) = match offers.into_iter().next() {
            Some(offer) => (offer.price, offer.currency, offer.line, address, false),
            None => {
                match self.sessions.get(&schedule.session_id) {
                    Ok(session) => {
                        if let Some(cannot) = self.past_its_limit(schedule, &session) {
                            return cannot;
                        }
                        if let Some(cannot) = self.cannot_be_asked(&session.model).await {
                            return cannot;
                        }
                        if let Some(gave_up) = self.waits_its_turn(&session).await {
                            return gave_up;
                        }
                        if let Err(why) = self.chat.its_server_answers(&session.model).await {
                            return server_is_off(&why);
                        }
                    }
                    Err(e) => return Outcome::failed(Why::Fault, format!("Its session could not be opened: {e}")),
                }
                match self.chat.price_on_page(&schedule.session_id, &watch.url, &schedule.said, &stop).await {
                    Ok((price, at)) => (price, before_currency(schedule), format!("{} (read from the page's text)", number(price)), at, true),
                    Err(e) => {
                        return Outcome::failed(
                            Why::Page,
                            format!("The page gives no product data of its own (the description shops publish for search engines), and its price could not be read from its text either: {e}."),
                        );
                    }
                }
            }
        };
        let before = schedule.watched.clone().unwrap_or_default();
        let first = before.first.or(Some(price_now));
        let holds = watch.price.holds(price_now, first);
        let watched = Watched { first, last: Some(price_now), currency: currency.clone(), holds, line: Some(line.clone()) };
        let price = format!("{}{}", number(price_now), currency.as_ref().map(|c| format!(" {c}")).unwrap_or_default());
        let against = match &watch.price {
            Price::Below { below } => format!("under the {} you set", number(*below)),
            Price::Above { above } => format!("over the {} you set", number(*above)),
            Price::Drops => format!("lower than the {} it was when this monitor first looked", first.map(number).unwrap_or_default()),
        };
        if holds && !before.holds {
            let source = if by_model {
                format!(
                    "The page at {address} gives no product data of its own, so the schedule's model read the price from the page's text. A page can tell a model a false price (research note 24): look at the page before you act on this."
                )
            } else {
                format!(
                    "The shop's own product data at {address} says: \"{line}\". Demido read this from the data the page publishes for search engines, not from its text, so a note in a review or a comment on the page cannot change it."
                )
            };
            let text = format!("The price is now {price}: {against}.\n\n{source}");
            let said = match self.sessions.add(&schedule.session_id, "assistant", &text, "done", None) {
                Ok(m) => m,
                // What it saw is not kept either: the next look finds it again, and tells it then.
                Err(e) => return Outcome::failed(Why::Fault, format!("It found the price, but could not write it down: {e}")),
            };
            tell(&self.events, "message.added", &schedule.session_id, json!({ "message": said.id, "answer": said.id, "by": "schedule" }));
            let how = if by_model { " (read from the page's text by the model)" } else { "" };
            return Outcome { message: Some(said.id), watched: Some(watched), ..Outcome::new("told", format!("{price}{how}, {against}: you were told.")) };
        }
        let note = match (holds, &watch.price) {
            (true, _) => format!("{price}: still {against}. You were told before."),
            (false, Price::Drops) if before.first.is_none() => format!("{price}: the first reading, which a drop is measured from."),
            (false, Price::Below { below }) => format!("{price}: not under {}.", number(*below)),
            (false, Price::Above { above }) => format!("{price}: not over {}.", number(*above)),
            (false, Price::Drops) => format!("{price}: not lower than the first reading."),
        };
        Outcome { watched: Some(watched), ..Outcome::new("quiet", note) }
    }
}

/// Why a run was left out whose model is on a server of the person's own that is not there now. A computer that is off
/// at night is nothing wrong with the schedule, so it is not counted as a failure and does not pause it.
fn server_is_off(why: &str) -> Outcome {
    Outcome { waits_for: Some(ITS_SERVER), ..Outcome::skipped(Why::Server, format!("The server its model is on did not answer, so this run was left out. {why}")) }
}

/// Whether one that cannot run now stays due: it runs only once, and has not waited too long yet.
fn may_wait(schedule: &Schedule) -> bool {
    matches!(schedule.when, When::Once { .. }) && schedule.waits_since.is_none_or(|since| now_ms() - since < ONCE_WAITS_AT_MOST_MS)
}

/// The currency a monitor saw before, for a price read from a page's text, which says no currency.
fn before_currency(schedule: &Schedule) -> Option<String> {
    schedule.watched.as_ref().and_then(|w| w.currency.clone())
}

/// A program such as Claude Code or OpenCode never runs a schedule (U23).
fn refuse_a_program(model: &str) -> Result<()> {
    match crate::providers::split(model) {
        Some((def, _)) if def.program => Err(Error::Invalid(format!(
            "{} cannot run a schedule: its terms are for a person's own use, not for runs with nobody there. Choose a model on this computer, or one through an API.",
            def.name
        ))),
        _ => Ok(()),
    }
}

/// Makes a schedule and the session of its own that its runs are in (J1): from the Schedules screen, or from a
/// model in a session when the person said yes (J13). Its session runs at Autonomous, and its level is never asked
/// about (J2). A program such as Claude Code or OpenCode is not offered: their terms are for a person's own use,
/// not for runs with nobody there (U23).
pub(crate) async fn make_with(chat: &Chat, schedules: &Schedules, events: &EventLog, new: &New) -> Result<Schedule> {
    new.when.check().map_err(Error::Invalid)?;
    if let Some(model) = &new.model {
        refuse_a_program(model)?;
    }
    // A monitor's session is named for what it watches; a task's, for what it does.
    let title = match &new.watch {
        Some(watch) => watch.said(),
        None => new.what.trim().to_string(),
    };
    let session = chat.start(Some(&one_line(&title, 60)), new.model.as_deref()).await?;
    let made = (|| -> Result<Schedule> {
        refuse_a_program(&session.model)?;
        if let Some(folder) = &new.folder {
            chat.set_folder(&session.id, Some(folder))?;
        }
        chat.set_permission(&session.id, "autonomous")?;
        schedules.create(&session.id, new)
    })();
    match made {
        Ok(made) => {
            events.append("schedule.created", Some(&made.id), json!({ "session": made.session_id, "what": made.what, "when": made.when_said, "watch": made.watch_said }))?;
            Ok(made)
        }
        Err(e) => {
            let _ = chat.delete(&session.id);
            Err(e)
        }
    }
}
