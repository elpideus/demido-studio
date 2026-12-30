//! Loading a model, which takes from a second to many minutes, without holding up anything else.
//!
//! Two locks. The turn to load (`Engine::loads`) is held from a load's beginning to its end: one model at a time, so that
//! each is fitted to what the card has free once the one before is there. The runtime's own lock (`Engine::live`) is held
//! only while something is asked of it, so everything else goes on meanwhile: the list, the answers of other models, an
//! unload, the server's stop. The runtime may be gone between two looks at it.
//!
//! A load belongs to everyone who waits for it, not to whoever asked first. When that one leaves, the next goes on with
//! it where it stood. When the last leaves before it is over, it is given up: a model nobody waits for would take the
//! card for nothing.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::{Engine, How, LOAD_MAY_TAKE, Live, LocalModel, router, setups};
use crate::events::EventLog;
use crate::stopping::unless_stopped;
use crate::{Error, Result};

/// How often the runtime is looked at while something is waited for.
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// How long a model that was asked to unload is waited for. It ends in a quarter of a second (research note 12).
const UNLOADS_WITHIN: Duration = Duration::from_secs(10);

/// The turn to load a model, and the models that are being loaded or wait for it, by name.
type Turn = OwnedMutexGuard<()>;
pub(super) type Wanted = Arc<std::sync::Mutex<HashMap<String, Arc<Load>>>>;

/// One load, from when the first asks for it until it is over or was ended.
#[derive(Default)]
pub(super) struct Load {
    /// Set when it is over for everyone who waits: the person unloaded the model, Demido stops, or nobody waited.
    ended: AtomicBool,
    /// Held by the one of them who loads it. The others wait behind.
    leads: Mutex<()>,
    now: std::sync::Mutex<Now>,
}

/// Where a load stands, kept apart from whoever leads it, so that the next can go on from there.
#[derive(Default)]
struct Now {
    waiting: usize,
    /// The turn, once it has come.
    turn: Option<Turn>,
    asked: Option<Asked>,
}

/// The runtime was asked to load it.
#[derive(Clone)]
struct Asked {
    at: Instant,
    /// What it said to that, once it has: it makes room first, and answers only then.
    said: Arc<OnceLock<std::result::Result<(), String>>>,
}

impl Load {
    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// Ends it for everyone who waits, and gives what it held to whoever tidies up after it.
    fn end(&self) -> (Option<Turn>, Option<Asked>) {
        let mut now = self.now();
        self.ended.store(true, Ordering::Relaxed);
        (now.turn.take(), now.asked.take())
    }
}

/// Someone who waits for a model. Dropped when they have it, or when they leave.
struct Waiting {
    id: String,
    load: Arc<Load>,
    wanted: Wanted,
    live: Arc<Mutex<Option<Live>>>,
    events: Arc<EventLog>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut wanted = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        let mut now = self.load.now();
        now.waiting -= 1;
        if now.waiting > 0 || self.load.has_ended() {
            return;
        }
        // Without a task to end it in, Demido is ending, and the runtime with it.
        let (true, Ok(tasks)) = (now.asked.is_some(), tokio::runtime::Handle::try_current()) else {
            // Nothing was asked of the runtime, or it is over.
            now.turn = None;
            wanted.remove(&self.id);
            return;
        };
        let (id, load, wanted, live, events) = (self.id.clone(), self.load.clone(), self.wanted.clone(), self.live.clone(), self.events.clone());
        tasks.spawn(async move {
            let held = {
                let mut wanted = wanted.lock().unwrap_or_else(|e| e.into_inner());
                // Someone asked for it again in this moment and goes on with it, or it was ended meanwhile.
                if load.has_ended() || load.now().waiting > 0 {
                    return;
                }
                wanted.remove(&id);
                load.end()
            };
            if let Ok(true) = let_go(live, id.clone(), held, false).await {
                events.tell("model.unloading", Some(&id), json!({ "why": "nobody waits for it any more" }));
            }
        });
    }
}

/// Unloads a model whose load was ended, and gives the turn back only when it is out of the card. One that is loaded by
/// now stays, unless `loaded_too`. Whether there was anything to unload.
async fn let_go(live: Arc<Mutex<Option<Live>>>, id: String, (turn, asked): (Option<Turn>, Option<Asked>), loaded_too: bool) -> Result<bool> {
    // While the runtime makes room for it, it is not loading yet, and cannot be told to stop.
    while asked.as_ref().is_some_and(|a| a.said.get().is_none()) {
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    {
        let mut live = live.lock().await;
        let Some(l) = live.as_mut() else { return Ok(false) };
        let state = l.router.models(false).await?.into_iter().find(|m| m.id == id).map(|m| m.state).unwrap_or_default();
        if state != "loading" && !(loaded_too && state == "loaded") {
            return Ok(false);
        }
        l.unload(&id).await?;
    }
    tokio::spawn(async move {
        until_unloaded(&live, &id).await;
        drop(turn);
    });
    Ok(true)
}

/// Waits until the runtime says that a model is unloaded, for as long as that may take.
pub(super) async fn until_unloaded(live: &Mutex<Option<Live>>, id: &str) {
    let until = Instant::now() + UNLOADS_WITHIN;
    while Instant::now() < until {
        let gone = match &*live.lock().await {
            Some(l) => l.router.models(false).await.map_or(true, |all| all.iter().all(|m| m.id != id || m.state == "unloaded")),
            None => true,
        };
        if gone {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

impl Engine {
    fn wanted(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Load>>> {
        self.wanted.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether someone waits for this model to load.
    pub(super) fn is_wanted(&self, id: &str) -> bool {
        self.wanted().contains_key(id)
    }

    /// Whether nobody waits for any model to load. Under a load, the runtime is not started again.
    pub(super) fn nothing_is_loaded_now(&self) -> bool {
        self.wanted().is_empty()
    }

    /// Why a load ended with neither the model nor a fault.
    fn was_ended(&self, id: &str) -> Error {
        Error::Stopped(if self.closing.load(Ordering::Relaxed) { format!("Demido is being stopped, so \"{id}\" is not loaded.") } else { format!("\"{id}\" was unloaded while it was being loaded.") })
    }

    /// Counts the caller as waiting for a model.
    fn wait_for(&self, id: &str) -> Result<Waiting> {
        let mut wanted = self.wanted();
        if self.closing.load(Ordering::Relaxed) {
            return Err(self.was_ended(id));
        }
        let load = wanted.entry(id.to_string()).or_default().clone();
        load.now().waiting += 1;
        Ok(Waiting { id: id.to_string(), load, wanted: self.wanted.clone(), live: self.live.clone(), events: self.events.clone() })
    }

    /// Ends the load of a model for everyone who waits for it, and has the runtime let go of it. Whether anyone waited.
    pub(super) async fn end_load(&self, id: &str) -> Result<bool> {
        let held = {
            let mut wanted = self.wanted();
            let Some(load) = wanted.remove(id) else { return Ok(false) };
            load.end()
        };
        // In a task of its own: whoever asked may leave, and the model would load on for nobody.
        tokio::spawn(let_go(self.live.clone(), id.to_string(), held, true)).await.map_err(|e| Error::Other(format!("The model could not be unloaded: {e}")))??;
        Ok(true)
    }

    /// Ends every load, and refuses new ones: Demido is being stopped.
    pub(super) fn end_all_loads(&self) {
        let mut wanted = self.wanted();
        self.closing.store(true, Ordering::Relaxed);
        for (_, load) in wanted.drain() {
            load.end();
        }
    }

    /// Loads a model and waits until it is ready. Starts the runtime if needed. Dropping this gives the load up, unless
    /// someone else waits for the same model.
    pub async fn load(&self, id: &str) -> Result<LocalModel> {
        let Some(on_disk) = self.on_disk().into_iter().find(|m| m.id == id) else {
            return Err(Error::NotFound(format!("There is no model called \"{id}\" in {}. `demido models` lists what is there.", self.models_dir.display())));
        };
        self.held(id)?;
        let waiting = self.wait_for(id)?;
        let done = unless_stopped(&waiting.load.ended, self.load_in_turn(&on_disk, &waiting.load)).await;
        match done {
            Some(done) if !waiting.load.has_ended() => done?,
            _ => return Err(self.was_ended(id)),
        }
        // What the model can do (think, take pictures, use tools) is asked of the runtime once, and kept.
        let file = self.identity(&on_disk);
        if self.known.about(id, file).is_none_or(|facts| facts.thinking.is_none())
            && let Some(l) = &*self.live.lock().await
            && let Ok(props) = l.router.props(id).await
        {
            let can = router::abilities_in(&props);
            self.known.learn_abilities(id, file, can.thinking, can.takes, can.tools);
        }
        self.list().await?.models.into_iter().find(|m| m.id == id).ok_or_else(|| Error::Other(format!("\"{id}\" was loaded and then could not be found.")))
    }

    async fn load_in_turn(&self, m: &LocalModel, load: &Load) -> Result<()> {
        let _leads = load.leads.lock().await;
        // One that is loaded waits for nobody else's load.
        let done = if self.is_loaded(&m.id).await {
            Ok(())
        } else {
            // Whoever led before may have had the turn already.
            if load.now().turn.is_none() {
                let turn = match self.loads.clone().try_lock_owned() {
                    Ok(turn) => turn,
                    Err(_) => {
                        self.events.tell("model.loading", Some(&m.id), json!({ "progress": 0.0, "stage": "waiting" }));
                        self.loads.clone().lock_owned().await
                    }
                };
                load.now().turn = Some(turn);
            }
            self.load_now(m, load).await
        };
        let mut now = load.now();
        if done.is_ok() {
            now.asked = None;
        }
        // Over, well or not: the next model may load. One that loads on although this went wrong keeps the turn, for
        // whoever goes on with it or ends it.
        if now.asked.is_none() {
            now.turn = None;
        }
        done
    }

    /// Has the runtime load a model and waits until it is there. Called with the turn.
    async fn load_now(&self, m: &LocalModel, load: &Load) -> Result<()> {
        let id = m.id.as_str();
        if self.ensure().await? {
            // A runtime that was just started was asked nothing.
            load.now().asked = None;
        }
        let since = Instant::now();
        let mut look_again = true;
        // When the runtime was asked by this caller, and what the card had free before: what is learned from a load is
        // learned by the one who saw all of it.
        let mut began = None;
        loop {
            // Read before the state is: a model is loading from before the runtime says yes to it, so one that is not
            // loading after that has ended.
            let asked = load.now().asked.clone();
            let said = asked.as_ref().and_then(|a| a.said.get().cloned());
            let mut seen = self.seen(id, look_again).await?;
            if seen.is_none() && look_again {
                // In a folder that was added since the runtime started: its presets name it now.
                self.write_given(&mut self.given_now())?;
                seen = self.seen(id, true).await?;
            }
            look_again = false;
            let Some(seen) = seen else {
                return Err(Error::Other(format!("The runtime does not list \"{id}\", though the file is there. It may not be a model it can read.")));
            };
            match (seen.state.as_str(), &asked, said) {
                ("loaded", ..) => break,
                ("unloaded", None, _) => {
                    let seen = self.fit_setup(m, seen).await?;
                    self.refuse_one_that_cannot_fit(m, &seen)?;
                    began = Some((Instant::now(), (self.computer)().card_free_mb));
                    self.ask_to_load(id, load).await?;
                }
                // It makes room first.
                ("unloaded", Some(_), None) => {}
                ("unloaded", Some(_), Some(said)) => {
                    load.now().asked = None;
                    said.map_err(Error::Other)?;
                    return Err(Error::Other(format!("\"{id}\" did not load: its process ended. The usual reasons are too little memory, or a file the runtime cannot read.")));
                }
                _ if asked.as_ref().map_or(since, |a| a.at).elapsed() >= LOAD_MAY_TAKE => {
                    return Err(Error::Other(format!("\"{id}\" was still loading after {} minutes, so it was given up.", LOAD_MAY_TAKE.as_secs() / 60)));
                }
                _ => {}
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        self.used(id).await;
        if let Some((at, free_before)) = began {
            // How long it took is worth knowing the next time someone weighs loading it.
            self.known.learn(id, self.identity(m), None, None, Some(at.elapsed().as_millis() as u64));
            self.fit_spare(id, m, free_before);
        }
        Ok(())
    }

    /// What the runtime says of a model now. `look_again`: it looks at the folder and its presets again first. An error
    /// when the runtime is not there any more.
    pub(super) async fn seen(&self, id: &str, look_again: bool) -> Result<Option<router::Seen>> {
        let mut live = self.live.lock().await;
        if live.as_mut().is_some_and(|l| !l.router.alive()) {
            self.gone(&mut live, true);
        }
        let Some(l) = live.as_ref() else {
            return Err(Error::Other(format!("The runtime stopped while loading \"{id}\". `demido events` shows what it said.")));
        };
        Ok(l.router.models(look_again).await?.into_iter().find(|m| m.id == id))
    }

    /// Asks the runtime to load a model, and does not wait for what it says: neither the runtime's lock is held for that
    /// (unloading another to make room takes seconds), nor is the asking left half way when whoever asked leaves.
    async fn ask_to_load(&self, id: &str, load: &Load) -> Result<()> {
        let live = self.live.lock().await;
        let Some(l) = live.as_ref() else { return Err(Error::Other(format!("The runtime stopped while loading \"{id}\". `demido events` shows what it said."))) };
        let mut now = load.now();
        // Ended in this moment: whoever ended it has looked already, and would not see it begin.
        if load.has_ended() {
            return Err(self.was_ended(id));
        }
        let (asking, said) = (l.router.load(id), Arc::new(OnceLock::new()));
        now.asked = Some(Asked { at: Instant::now(), said: said.clone() });
        tokio::spawn(async move { said.set(asking.await.map_err(|e| e.to_string())) });
        Ok(())
    }

    /// The runtime loads a model that cannot fit anyway, and it then fails or crawls. Says no first.
    fn refuse_one_that_cannot_fit(&self, m: &LocalModel, seen: &router::Seen) -> Result<()> {
        let id = m.id.as_str();
        // With its experts in the computer's memory, less what a load showed the runtime's measure to overstate (K39).
        let spare = if seen.cpu_moe { self.known.about(id, self.identity(m)).and_then(|f| f.experts_spare_mb).unwrap_or(0) } else { 0 };
        let (Some(needs), Some(total)) = (seen.needs_mb.map(|n| n.saturating_sub(spare)), seen.device_total_mb) else { return Ok(()) };
        if needs + self.margin_mb() <= total {
            return Ok(());
        }
        // A model made of experts that is run all on the card could run with them in the computer's memory.
        // A dense one, with the feed-forward weights of its first layers there (K41).
        let instead = if !seen.cpu_moe && self.header(m).and_then(|h| h.experts).is_some() {
            " It is made of experts: kept in the computer's memory, the rest fits (its page in Models, How it runs)."
        } else if seen.cpu_ffn.is_none() && self.ffn_of(m).is_some() {
            " With part of each of its first layers in the computer's memory, the rest fits (its page in Models, How it runs: Part in memory)."
        } else {
            ""
        };
        Err(Error::Invalid(format!(
            "\"{id}\" needs {needs} MiB on the graphics card at a context of {}. The card has {total} MiB, and {} MiB are kept free. It cannot fit. A smaller context, a smaller version of the model, or less memory kept free would make room.{instead}",
            self.context_of(id),
            self.margin_mb()
        )))
    }

    /// Before a model loads, makes its presets match how it should run now (K37): with its experts in the computer's
    /// memory or not (as the person chose since the runtime started, or as what was measured since says), and their
    /// cache fitted to what is free on the card now, which is only known as it loads. The runtime reads its presets
    /// again when it is asked to look again (llama.cpp b12977, seen 2026-12-09); one that does not is started again
    /// for it when nothing else is loaded. Called with the turn, for a model that is not loaded.
    async fn fit_setup(&self, m: &LocalModel, mut seen: router::Seen) -> Result<router::Seen> {
        let id = m.id.as_str();
        let yours = self.yours.of(id);
        // Turned to the other way, fitted, then fitted again at the context worked out for that way.
        for _ in 0..4 {
            // Just started, the runtime is still measuring it, or measuring the others first: what is free and what it
            // takes are known in a moment. A model it cannot measure ends "failed", which is not waited for.
            let started = Instant::now();
            while (seen.measuring || seen.unmeasured) && started.elapsed() < Duration::from_secs(30) {
                tokio::time::sleep(Duration::from_millis(150)).await;
                match self.seen(id, false).await? {
                    Some(s) => seen = s,
                    None => break,
                }
            }
            self.learn_seen(m, &seen);
            let (how, _) = self.how(m, &yours);
            let experts = how == How::Experts;
            let cache = match (experts, yours.expert_cache_mib) {
                (false, _) => None,
                (true, Some(own)) => Some(own),
                // Measured that way: what is free now, less what the rest of it takes (its cache is counted in its context).
                (true, None) if seen.cpu_moe && seen.measured && seen.needs_mb.is_some() && seen.free_mb.is_some() => {
                    // Less what a load showed the measure to overstate (K39).
                    let spare = self.known.about(id, self.identity(m)).and_then(|f| f.experts_spare_mb).unwrap_or(0);
                    let rest = seen.needs_mb.unwrap_or(0).saturating_sub(seen.expert_cache_mib.unwrap_or(0)).saturating_sub(spare);
                    Some(setups::cache_for(seen.free_mb.unwrap_or(0), self.margin_mb(), rest, seen.host_mb))
                }
                (true, None) => Some(self.cache_worked_out(m, self.context_of(id), seen.free_mb)),
            };
            // A dense model with feed-forward weights in the computer's memory (K41): measured that way, from what is free
            // now and what the rest takes with all of them there; else worked out from what was kept.
            let ffn = (how == How::Ffn).then(|| match seen.cpu_ffn {
                Some(first) if seen.measured && seen.needs_mb.is_some() && seen.free_mb.is_some() => {
                    let rest = seen.needs_mb.unwrap_or(0).saturating_sub(self.ffn_on_card_mb(m, first));
                    self.ffn_of(m).map_or(0, |layers| setups::ffn_layers_for(seen.free_mb.unwrap_or(0), self.margin_mb(), rest, &layers))
                }
                _ => self.ffn_worked_out(m, self.context_of(id), seen.free_mb),
            });
            let has = seen.cpu_moe.then(|| seen.expert_cache_mib.unwrap_or(0));
            let close = match (has, cache) {
                (Some(a), Some(b)) => a.abs_diff(b) < setups::CACHE_STEP,
                (None, None) => true,
                _ => false,
            } && seen.cpu_ffn == ffn;
            let mut given = self.given_now();
            // A context of its own that was set, or taken back, while another model was loading or writing.
            let same_context = given.own.get(id) == yours.context.as_ref();
            if close && same_context {
                break;
            }
            match yours.context {
                Some(own) => given.own.insert(id.to_string(), own),
                None => given.own.remove(id),
            };
            match cache {
                Some(c) => given.experts.insert(id.to_string(), c),
                None => given.experts.remove(id),
            };
            match ffn {
                Some(layers) => given.ffn.insert(id.to_string(), layers),
                None => given.ffn.remove(id),
            };
            // Its context, worked out for the way it now runs: it is not loaded, so nothing else changes.
            if self.automatic() && yours.context.is_none() {
                given.contexts.insert(id.to_string(), self.worked_out(m, how));
            }
            self.write_given(&mut given)?;
            *self.given.lock().unwrap_or_else(|e| e.into_inner()) = Some(given);
            // Only its context changed: it is measured again, and looked at again above.
            if close {
                match self.seen(id, true).await? {
                    Some(s) => seen = s,
                    None => break,
                }
                continue;
            }
            let mut fresh = None;
            if self.rereads_presets.load(Ordering::Relaxed) {
                self.seen(id, true).await?;
                // Its command line changes at once when it reads them again; measuring it takes a moment more.
                let started = Instant::now();
                let mut taken = false;
                while started.elapsed() < Duration::from_secs(if taken { 30 } else { 3 }) {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    let Some(s) = self.seen(id, false).await? else { continue };
                    taken = s.cpu_moe.then(|| s.expert_cache_mib.unwrap_or(0)) == cache && s.cpu_ffn == ffn;
                    if taken && s.measured && s.needs_mb.is_some() {
                        fresh = Some(s);
                        break;
                    }
                }
                if !taken {
                    self.rereads_presets.store(false, Ordering::Relaxed);
                }
            }
            match fresh {
                Some(s) => seen = s,
                // A runtime that reads its presets only when it starts: started again, if that unloads nothing.
                None if self.stop_if_empty().await? => {
                    self.ensure().await?;
                    let Some(s) = self.seen(id, true).await? else { break };
                    seen = s;
                }
                None => {
                    tracing::warn!("The runtime did not take the new settings of {id}; it loads as it is set.");
                    break;
                }
            }
            let _ = self.events.append("model.setup.fitted", Some(id), json!({ "experts_in_memory": seen.cpu_moe, "cache_mib": seen.expert_cache_mib, "ffn_layers": seen.cpu_ffn }));
        }
        Ok(seen)
    }

    /// Stops the runtime if that unloads nothing, so that it reads its presets when it is started again. Whether it did.
    async fn stop_if_empty(&self) -> Result<bool> {
        let mut live = self.live.lock().await;
        let Some(l) = live.as_ref() else { return Ok(true) };
        if !self.nothing_is_written() || l.router.models(false).await?.iter().any(|m| m.state != "unloaded") {
            return Ok(false);
        }
        if let Some(stopping) = self.gone(&mut live, false) {
            let _ = stopping.await;
        }
        Ok(true)
    }
}
