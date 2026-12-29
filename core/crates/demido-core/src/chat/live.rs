//! The answers being written right now, each with one owner.
//!
//! What is known of an answer while it is written is in one place, `Live`: how to stop it, what it is doing, and what
//! was written and thought so far. The window is given it when it opens in the middle of an answer; an answer that
//! breaks off is stored from it; a schedule asks it whether the model is in use.
//!
//! Whoever wants to write in a session takes its `Place` first, and there is one for each session. A place that is let
//! go of, in whatever way, has stored its answer before: an early return, an error and a panic lose no words, and
//! never leave a session that looks as if it were being answered for ever. While the place is held nobody else
//! writes in the session; once it is free, what was written is in the store.
//!
//! The store stays the truth for an answer that has ended (DECISIONS L2). This is only for the ones that have not.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{Chat, TELL_EVERY};
use crate::events::EventLog;
use crate::{Error, Result};

/// What was written so far is stored this often while an answer is being written: what a power cut can take.
const SAVE_EVERY: Duration = Duration::from_secs(4);

/// What is said of an answer that Demido's own end cut short.
pub(super) const STOPPED_WITH_DEMIDO: &str = "Demido was stopped while this was being written.";

/// What an answer that is not finished is doing now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// It was just asked for.
    Starting,
    /// Its model is being loaded into this computer's memory.
    Loading,
    /// The question is with the model, which has not begun: it answers another one first, or is slow to begin.
    Waiting,
    /// The provider is too busy, and is asked again in a moment (`note` says when).
    Retrying,
    /// The model reads what it was asked.
    Reading,
    /// The older part of the conversation is being made shorter, so that there is room.
    Shortening,
    /// It chooses a tool, uses one, or does its tasks.
    Working,
    /// It waits for the person: for a yes to something, or to a plan.
    Asking,
    /// The model thinks.
    Thinking,
    /// The model writes the answer.
    Writing,
}

/// An answer that is being written, as a window that opens in the middle of it needs it: what `message.delta` news
/// told until now, whole.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Unfinished {
    /// The message it will be.
    pub message: String,
    /// The answer so far.
    pub text: String,
    /// How long `text` is, counted as `text_at` in `message.delta` is: in UTF-16 units, as a string's `length` in
    /// JavaScript.
    pub text_length: usize,
    /// What the model thought so far.
    pub thought: String,
    pub thought_length: usize,
    pub phase: Phase,
    /// What there is to say about the phase, for a person.
    pub note: Option<String>,
}

/// How long a text is in UTF-16 units: what a window counts in.
fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// A text that grows, and how much of it was told.
#[derive(Default)]
struct Growing {
    all: String,
    /// Up to here it may be shown. The rest is held back until it is known what it is.
    shown: usize,
    /// Up to here it was told, in bytes and in UTF-16 units.
    told: usize,
    told_units: usize,
}

impl Growing {
    /// What was not told yet and may be: with where it goes.
    fn news(&mut self) -> (String, usize) {
        let (piece, at) = (self.all[self.told..self.shown].to_string(), self.told_units);
        self.told = self.shown;
        self.told_units += units(&piece);
        (piece, at)
    }
}

struct Inside {
    /// The answer being written, once it is stored: what a provider's cost is counted against. A session that is only
    /// being made shorter has none.
    answer: Option<String>,
    /// The runtime's own name for the answer, once it has said it. A thought is ended by it.
    named: Option<String>,
    phase: Phase,
    note: Option<String>,
    /// Whether the model it asks runs on this computer. Agents of one answer may use several models, one at a time.
    here: Option<String>,
    text: Growing,
    thought: Growing,
    last_told: Instant,
    last_saved: Instant,
    /// The end of the answer is in the store: nothing is left to do when the place is let go of.
    stored: bool,
}

/// An answer that is being written, or a session that is being made shorter.
pub(crate) struct Live {
    pub(super) session: String,
    /// Set to stop it.
    pub(super) stop: Arc<AtomicBool>,
    events: Arc<EventLog>,
    /// The window of Demido this answer was asked for from, when it was from one (DECISIONS I42).
    window: std::sync::OnceLock<String>,
    inside: Mutex<Inside>,
}

impl Live {
    fn new(session: &str, events: Arc<EventLog>) -> Self {
        Self {
            session: session.to_string(),
            stop: Arc::new(AtomicBool::new(false)),
            events,
            window: std::sync::OnceLock::new(),
            inside: Mutex::new(Inside {
                answer: None,
                named: None,
                phase: Phase::Starting,
                note: None,
                here: None,
                text: Growing::default(),
                thought: Growing::default(),
                last_told: Instant::now(),
                last_saved: Instant::now(),
                stored: false,
            }),
        }
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// It was asked for from this window of Demido. Said once, before anything is written.
    pub(super) fn is_from(&self, window: Option<&str>) {
        if let Some(window) = window {
            let _ = self.window.set(window.to_string());
        }
    }

    pub(super) fn window(&self) -> Option<&str> {
        self.window.get().map(String::as_str)
    }

    pub(super) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub(super) fn answer(&self) -> Option<String> {
        self.inside().answer.clone()
    }

    /// From here on it writes this answer.
    pub(super) fn writes(&self, answer: &str) {
        self.inside().answer = Some(answer.to_string());
    }

    pub(super) fn named(&self) -> Option<String> {
        self.inside().named.clone()
    }

    pub(super) fn is_named(&self, name: &str) {
        self.inside().named = Some(name.to_string());
    }

    /// The model it asks now, when that runs on this computer.
    pub(super) fn model_here(&self) -> Option<String> {
        self.inside().here.clone()
    }

    /// From here on it asks this model.
    pub(super) fn asks(&self, model: &str) {
        self.inside().here = crate::providers::split(model).is_none().then(|| model.to_string());
    }

    pub(super) fn phase(&self) -> Phase {
        self.inside().phase
    }

    /// What it is doing now. The windows are told when that changed (`message.phase`).
    pub(super) fn does(&self, phase: Phase, note: Option<&str>) {
        let mut inside = self.inside();
        if inside.phase == phase && inside.note.as_deref() == note {
            return;
        }
        (inside.phase, inside.note) = (phase, note.map(str::to_string));
        if let Some(answer) = &inside.answer {
            self.events.tell("message.phase", Some(&self.session), json!({ "message": answer, "phase": phase, "note": note }));
        }
    }

    /// The same, when it is still waiting for its model: the first word of an answer nobody sees being written.
    pub(super) fn has_begun(&self) {
        let waits = matches!(self.inside().phase, Phase::Waiting | Phase::Retrying | Phase::Reading);
        if waits {
            self.does(Phase::Working, None);
        }
    }

    /// Adds to the answer. `may_show` says of the whole of it so far whether it may be shown; what may not is held back
    /// (and kept all the same). What `look` finds in the whole is given back.
    pub(super) fn write<T>(&self, text: &str, may_show: impl FnOnce(&str) -> bool, look: impl FnOnce(&str) -> T) -> T {
        self.does(Phase::Writing, None);
        let mut inside = self.inside();
        inside.text.all.push_str(text);
        if may_show(&inside.text.all) {
            inside.text.shown = inside.text.all.len();
        }
        look(&inside.text.all)
    }

    /// Adds to the thought. What `look` finds in the whole of it is given back.
    pub(super) fn think<T>(&self, thought: &str, look: impl FnOnce(&str) -> T) -> T {
        self.does(Phase::Thinking, None);
        let mut inside = self.inside();
        inside.thought.all.push_str(thought);
        inside.thought.shown = inside.thought.all.len();
        look(&inside.thought.all)
    }

    /// All that was written so far was the thought: the model only now closed it.
    pub(super) fn was_thought(&self) {
        self.does(Phase::Thinking, None);
        let mut inside = self.inside();
        let text = std::mem::take(&mut inside.text);
        inside.thought.all.push_str(&text.all);
        inside.thought.shown = inside.thought.all.len();
    }

    /// What was held back is shown after all, as this: the whole of the answer.
    pub(super) fn shows(&self, whole: &str) {
        let mut inside = self.inside();
        let text = &mut inside.text;
        if !whole.starts_with(&text.all[..text.told]) {
            (text.told, text.told_units) = (0, 0);
        }
        text.all = whole.to_string();
        text.shown = text.all.len();
    }

    /// The answer is written again from its first word: what was written of it goes.
    pub(super) fn begins_again(&self) {
        let mut inside = self.inside();
        (inside.text, inside.thought) = Default::default();
    }

    /// Tells the windows what was written since they were told last, every few tens of milliseconds, or `now`; and says
    /// when what was written is to be stored (`SAVE_EVERY`).
    ///
    /// Each piece says where it goes. A window that has less than that has missed something, and one that has more
    /// lets go of the rest: the answer was begun again, or it had read further already.
    pub(super) fn tell(&self, now: bool) -> bool {
        let mut inside = self.inside();
        if !now && inside.last_told.elapsed() < TELL_EVERY {
            return false;
        }
        inside.last_told = Instant::now();
        let Some(answer) = inside.answer.clone() else { return false };
        let ((text, text_at), (thought, thought_at)) = (inside.text.news(), inside.thought.news());
        if !text.is_empty() || !thought.is_empty() {
            self.events.tell("message.delta", Some(&self.session), json!({ "message": answer, "text": text, "text_at": text_at, "thought": thought, "thought_at": thought_at }));
        }
        let save = inside.last_saved.elapsed() >= SAVE_EVERY;
        if save {
            inside.last_saved = Instant::now();
        }
        save
    }

    /// What was written and thought so far, whole: also what is held back.
    pub(super) fn so_far(&self) -> (String, String) {
        let inside = self.inside();
        (inside.text.all.clone(), inside.thought.all.clone())
    }

    /// The end of the answer is in the store.
    pub(super) fn is_stored(&self) {
        self.inside().stored = true;
    }

    fn unfinished(&self) -> Option<Unfinished> {
        let inside = self.inside();
        let (text, thought) = (&inside.text.all[..inside.text.shown], &inside.thought.all[..inside.thought.shown]);
        Some(Unfinished {
            message: inside.answer.clone()?,
            text_length: units(text),
            text: text.to_string(),
            thought_length: units(thought),
            thought: thought.to_string(),
            phase: inside.phase,
            note: inside.note.clone(),
        })
    }
}

/// A session's place among those being answered, held by whoever writes in it. Let go of, it is free again, and what
/// was written is stored.
pub(super) struct Place {
    chat: Arc<Chat>,
    pub(super) live: Arc<Live>,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.chat.store_unfinished(&self.live, "Something went wrong in Demido while this was being written. What was written until then is kept. Ask again.");
        self.chat.turns().remove(&self.live.session);
    }
}

impl Chat {
    /// Takes a session's place, or says that it is taken. Its model counts as in use from this moment, and not only
    /// from when it is asked: a schedule's run that looks in between would take it.
    pub(super) fn take_place(self: &Arc<Self>, session_id: &str) -> Result<Place> {
        let model = self.sessions.get(session_id)?.model;
        let mut turns = self.turns();
        // Asked with the list in hand: `close` sets it before it looks at who is there.
        if self.closing.load(Ordering::SeqCst) {
            return Err(Error::Busy("Demido is stopping.".into()));
        }
        if let Some(there) = turns.get(session_id) {
            return Err(Error::Busy(
                if there.answer().is_some() { "This session is still writing its last answer. Wait for it, or stop it." } else { "This session is being made shorter. Wait for that, or stop it." }
                    .into(),
            ));
        }
        let live = Arc::new(Live::new(session_id, self.events.clone()));
        live.asks(&model);
        turns.insert(session_id.to_string(), live.clone());
        Ok(Place { chat: self.clone(), live })
    }

    /// The answer being written in a session, when one is.
    pub(super) fn running_in(&self, session_id: &str) -> Option<Arc<Live>> {
        self.turns().get(session_id).cloned()
    }

    /// The answer being written in a session as it is now: what a window that opens needs.
    pub fn unfinished(&self, session_id: &str) -> Option<Unfinished> {
        let mut now = self.running_in(session_id)?.unfinished()?;
        if self.waits_for_the_person(session_id) {
            now.phase = Phase::Asking;
        }
        Some(now)
    }

    /// Whether an answer waits for the person: for a yes to something, or to a plan.
    fn waits_for_the_person(&self, session_id: &str) -> bool {
        self.asking().contains_key(session_id) || self.plans().contains_key(session_id)
    }

    /// The models on this computer that answers being written use now. One that waits for the person uses none: that may
    /// take all night. One whose model runs elsewhere takes nothing from this computer.
    pub fn models_in_use(&self) -> Vec<String> {
        let all: Vec<Arc<Live>> = self.turns().values().cloned().collect();
        let mut used: Vec<String> = all.iter().filter(|l| !self.waits_for_the_person(&l.session)).filter_map(|l| l.model_here()).collect();
        used.sort();
        used.dedup();
        used
    }

    /// Keeps the models in use loaded, however long a tool takes between two questions. Called every few seconds,
    /// before the engine unloads what nobody used.
    pub async fn keep_models_in_use(&self) {
        for model in self.models_in_use() {
            self.engine.used(&model).await;
        }
    }

    /// Stores what was written so far of an answer that is still being written: a power cut then takes seconds of it.
    pub(super) fn save_so_far(&self, live: &Live) {
        let Some(answer) = live.answer() else { return };
        let (text, thought) = live.so_far();
        if let Err(e) = self.sessions.keep_so_far(&answer, &text, &thought) {
            tracing::warn!("What was written of an answer so far could not be stored: {e}");
        }
    }

    /// Stores an answer that never came to its end, as it stands, and says so. Nothing when its end is stored already.
    fn store_unfinished(&self, live: &Live, why: &str) {
        let (answer, stored) = {
            let inside = live.inside();
            (inside.answer.clone(), inside.stored)
        };
        let Some(answer) = answer.filter(|_| !stored) else { return };
        let (mut text, mut thought) = live.so_far();
        // One that was to be written again, and has no word yet: the words it had stay.
        if text.is_empty()
            && let Ok(was) = self.sessions.message(&answer)
        {
            text = was.content;
            if thought.is_empty() {
                thought = was.thought.unwrap_or_default();
            }
        }
        // One the person stopped was stopped, whatever happened after.
        let (state, kind, why) = if self.closing.load(Ordering::Relaxed) {
            ("stopped", "message.stopped", Some(STOPPED_WITH_DEMIDO))
        } else if live.stopped() {
            ("stopped", "message.stopped", None)
        } else {
            ("failed", "message.failed", Some(why))
        };
        match self.sessions.finish(&answer, &text, Some(&thought), state, why, None) {
            Ok(_) => {
                live.is_stored();
                let data: Value = json!({ "message": answer, "problem": why });
                let _ = self.events.append(kind, Some(&live.session), data);
            }
            // The session was deleted meanwhile.
            Err(Error::NotFound(_)) => {}
            Err(e) => tracing::error!("An answer that broke off could not be stored: {e}"),
        }
    }

    /// Lets no answer begin any more when none is being written now: before the server goes down for an update, which
    /// waits for that. Whether that is so. The list is held while both are looked at: nobody slips in between.
    pub fn shut_when_idle(&self) -> bool {
        let turns = self.turns();
        if turns.is_empty() {
            self.closing.store(true, Ordering::SeqCst);
        }
        turns.is_empty()
    }

    /// Whether no answer may begin, because Demido stops.
    pub(crate) fn stopping(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    /// The server goes on after all: answers may begin again.
    pub fn open_again(&self) {
        self.closing.store(false, Ordering::SeqCst);
    }

    /// Stops every answer being written and waits for what they wrote to be stored, `within` this long: before the
    /// server ends, and before the models are unloaded under them. Nothing new is begun from here on.
    pub async fn close(&self, within: Duration) {
        self.closing.store(true, Ordering::SeqCst);
        let all: Vec<Arc<Live>> = self.turns().values().cloned().collect();
        for live in &all {
            live.stop.store(true, Ordering::Relaxed);
        }
        let until = Instant::now() + within;
        while !self.turns().is_empty() && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // One that did not hear the stop in time (a program that will not end) is stored as it stands.
        let left: Vec<Arc<Live>> = self.turns().values().cloned().collect();
        for live in left {
            self.store_unfinished(&live, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn live() -> (Live, tokio::sync::broadcast::Receiver<crate::events::Event>) {
        let events = Arc::new(EventLog::new(Arc::new(Db::memory().unwrap())));
        let ear = events.listen();
        let live = Live::new("s", events);
        live.writes("m");
        (live, ear)
    }

    /// What a window does with each piece: it lets go of what it has past the place the piece goes to, and adds it.
    /// `None`: something is missing before it.
    fn told(have: &str, at: u64, piece: &str) -> Option<String> {
        let have: Vec<u16> = have.encode_utf16().collect();
        let kept = have.get(..at as usize)?;
        Some(String::from_utf16(kept).unwrap() + piece)
    }

    #[test]
    fn each_piece_says_where_it_goes_in_the_windows_own_units() {
        let (live, mut ear) = live();
        let mut have = String::new();
        for piece in ["Ciao 👋 ", "città", " 中文", "."] {
            live.write(piece, |_| true, |_| ());
            live.tell(true);
        }
        let mut pieces = 0;
        while let Ok(e) = ear.try_recv() {
            if e.kind == "message.delta" {
                have = told(&have, e.data["text_at"].as_u64().unwrap(), e.data["text"].as_str().unwrap()).expect("nothing is missing");
                pieces += 1;
            }
        }
        let now = live.unfinished().unwrap();
        assert_eq!((have.as_str(), pieces), ("Ciao 👋 città 中文.", 4));
        assert_eq!((now.text.as_str(), now.text_length), (have.as_str(), have.encode_utf16().count()));
        assert_eq!(told("Ciao", 8, "città"), None, "a window that missed a piece can tell");
    }

    #[test]
    fn what_is_held_back_is_kept_and_not_shown() {
        let (live, mut ear) = live();
        live.write("{\"result\": ", |_| false, |_| ());
        live.tell(true);
        assert!(std::iter::from_fn(|| ear.try_recv().ok()).all(|e| e.kind != "message.delta"));
        let now = live.unfinished().unwrap();
        assert_eq!((now.text.as_str(), now.text_length, now.phase), ("", 0, Phase::Writing));
        assert_eq!(live.so_far().0, "{\"result\": ", "kept, should it break off now");
        live.shows("Four.");
        live.tell(true);
        let told = ear.try_recv().unwrap();
        assert_eq!((told.data["text"].as_str(), told.data["text_at"].as_u64()), (Some("Four."), Some(0)));
    }

    #[test]
    fn an_answer_begun_again_goes_in_the_place_of_the_first() {
        let (live, mut ear) = live();
        live.write("A first try", |_| true, |_| ());
        live.tell(true);
        live.begins_again();
        live.write("The second", |_| true, |_| ());
        live.tell(true);
        let mut have = String::new();
        while let Ok(e) = ear.try_recv() {
            if e.kind == "message.delta" {
                have = told(&have, e.data["text_at"].as_u64().unwrap(), e.data["text"].as_str().unwrap()).unwrap();
            }
        }
        assert_eq!(have, "The second");
    }

    #[test]
    fn what_it_does_is_told_once_when_it_changes() {
        let (live, mut ear) = live();
        live.does(Phase::Waiting, None);
        live.does(Phase::Waiting, None);
        live.does(Phase::Retrying, Some("Asked again in 5 seconds."));
        live.has_begun();
        live.has_begun();
        let told: Vec<(Value, Value)> = std::iter::from_fn(|| ear.try_recv().ok()).map(|e| (e.data["phase"].clone(), e.data["note"].clone())).collect();
        assert_eq!(told, [(json!("waiting"), Value::Null), (json!("retrying"), json!("Asked again in 5 seconds.")), (json!("working"), Value::Null)]);
    }
}
