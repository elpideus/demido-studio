//! Running models.
//!
//! Demido does not keep one process per model itself. It runs one `llama-server` as a router and steers it
//! (DECISIONS K22, research note 12). The router keeps a process per loaded model, measures what each needs,
//! and makes room by unloading the least recently used. Demido decides the rest:
//!
//! - **When.** Nothing loads unless Demido asked (the router runs with autoload off). A model that has not
//!   been used for the time set in "Idle unload" is unloaded. A router with nothing loaded is stopped.
//! - **How much.** Demido always pins the context, because left alone a model takes all the memory it can
//!   (a 610 MB model took 5.3 GB in the trial). Demido always sets a memory margin ("Memory kept free"),
//!   which is also what makes the router measure. Demido checks that a model can fit before asking, because
//!   the router loads one that cannot fit anyway.
//! - **Who may talk to it.** Only Demido: the router listens on this computer only, on a port picked for
//!   the run, with a key made for the run. Its web UI and its own tools are off.
//!
//! The router is started the first time a model is needed, not when Demido starts.
//!
//! Not built yet: asking a loaded model anything (the chat loop), choosing the context per model, lending a
//! loaded model to agents, a model with several files being downloaded by Demido. Only tried on Linux with
//! an NVIDIA card.

pub(crate) mod gguf;
mod known;
pub use known::Tried;
mod router;
pub mod sampling;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use utoipa::ToSchema;

pub use router::{Answer, Launch, Launcher, Piece, ProcessLauncher, Running};

use crate::events::EventLog;
use crate::runtime::Runtimes;
use crate::settings::Settings;
use crate::{Error, Result, now_ms};

/// A router with nothing loaded is stopped after this long.
const ROUTER_IDLES_FOR: Duration = Duration::from_secs(300);
/// How long a model may take to load before Demido gives up on it. Large models on a slow disk take minutes.
const LOAD_MAY_TAKE: Duration = Duration::from_secs(900);

/// Automatic contexts (DECISIONS K35): a model not measured yet gets this; a worked-out one goes in steps of
/// this many tokens, and at most to 32k, past which a model on this kind of computer reads slowly and small
/// models lose track of what they were given (research note 38). The person may give a model more on its page.
const AUTO_UNMEASURED: u64 = 8192;
const AUTO_STEP: u64 = 4096;
const AUTO_MOST: u64 = 32_768;

/// A model on this computer.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct LocalModel {
    /// Its name: the file's name without `.gguf`, or the folder's name for a model of several files.
    pub id: String,
    /// The file or folder, inside the models folder.
    pub file: String,
    /// Bytes on disk.
    pub size: u64,
    /// `unloaded`, `loading` or `loaded`.
    pub state: String,
    /// The most the model itself can hold in mind, in tokens. Known once the runtime has looked at it.
    pub context_length: Option<u64>,
    /// Memory it needs on the graphics card at the context Demido sets, in MiB, as the runtime measured it.
    pub needs_mb: Option<u64>,
    /// What it is loaded with room for, in tokens: its own context, where the person set one, or the one for
    /// every model.
    pub context: u64,
    /// Whether that is its own.
    pub own_context: bool,
    /// Seconds since it was last used. Only while loaded.
    pub idle_for_s: Option<u64>,
    /// Seconds until it is unloaded for being idle. `null` when idle unload is off, or it is not loaded.
    pub unloads_in_s: Option<u64>,
    /// How long it took to load the last time, in milliseconds. `null` until it has been loaded once.
    pub loads_in_ms: Option<u64>,
    /// How fast it writes on this computer, in tokens a second: a running figure from its real answers.
    /// `null` until it has answered something.
    pub tokens_per_second: Option<f64>,
    /// What thinking can be set to for this model, besides `off`. Empty: it does not think. `["on"]`: on or
    /// off. Otherwise its levels. As the runtime reports it; `null` until the model has been loaded once.
    pub thinking: Option<Vec<String>>,
    /// What it takes in besides text: `images`, `sound`, `video`. `null` until it has been loaded once.
    pub takes: Option<Vec<String>>,
    /// How it uses tools, tried on it, and the words chosen for it (L30). `null` until tried.
    pub tried: Option<known::Tried>,
}

/// Where what was found of the makers of models put in the folder by hand is kept, beside the models (K36).
const MAKERS: &str = ".makers.json";

/// What the maker of a model put in the folder by hand is looked for by: its file's own names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MakerHints {
    /// The repository of the model it was made from, as the file says (`general.base_model`).
    pub base_repo: Option<String>,
    pub basename: Option<String>,
    pub size_label: Option<String>,
    pub finetune: Option<String>,
    /// The file's name, without its ending.
    pub file_stem: String,
}

/// What was found of a model's maker (K36): looked for once, and kept, found or not.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoundMaker {
    /// The repository of the model it was made from (`owner/name`), when one was found.
    pub repo: Option<String>,
    /// That maker's settings, from its `generation_config.json`.
    pub sampling: Option<sampling::Sampling>,
    /// How it was found, in words.
    pub by: String,
    /// When it was looked for, in milliseconds since 1970.
    pub looked_at: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EngineStatus {
    /// Whether the runtime is running now. It is started when a model is first needed.
    pub running: bool,
    /// The runtime in use, for example `llama.cpp · CUDA 13.5 (b12359)`. `null` when none is installed.
    pub runtime: Option<String>,
    /// The context every model is loaded with, in tokens; with `automatic`, the one for a model not measured yet.
    pub context: u64,
    /// Whether each model's context is worked out for it (Automatic, the default), not one size for all.
    pub automatic: bool,
    /// Graphics memory kept free, in MiB.
    pub margin_mb: u64,
    /// Minutes without use after which a model is unloaded. `null` means never.
    pub idle_unload_min: Option<u64>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct ModelList {
    /// Where models are kept on this computer.
    pub folder: String,
    pub models: Vec<LocalModel>,
    pub engine: EngineStatus,
}

struct Live {
    router: router::Router,
    /// When each model was last used.
    used: HashMap<String, Instant>,
    /// How many answers each model is writing right now. A model that is writing is never unloaded for being idle.
    answering: HashMap<String, usize>,
    /// Since when nothing has been loaded.
    empty_since: Option<Instant>,
    /// Reads the router's news and passes it on. Ends with the router.
    news: tokio::task::JoinHandle<()>,
}

pub struct Engine {
    models_dir: PathBuf,
    work: PathBuf,
    runtimes: Arc<Runtimes>,
    settings: Arc<Settings>,
    events: Arc<EventLog>,
    launcher: Arc<dyn Launcher>,
    /// What was learned about each model, kept on disk.
    known: known::Known,
    /// The person's settings for each model (`sampling`).
    yours: sampling::Kept,
    /// What each model's file says of itself, read once for each state of the file.
    headers: std::sync::Mutex<HashMap<String, (known::Identity, Option<gguf::Header>)>>,
    live: Mutex<Option<Live>>,
    /// The context each model was given, worked out, when the running runtime started (`None` while none
    /// runs): what it holds until it starts again, whatever was learned since.
    given: std::sync::Mutex<Option<HashMap<String, u64>>>,
    /// How long a router with nothing loaded is kept. Shortened in tests.
    router_idles_for: Duration,
    /// Tests only: stands in for the "Idle unload" setting, whose shortest choice is a minute.
    idle_for_tests: Option<Duration>,
}

impl Engine {
    /// `home` is Demido's data folder.
    pub fn new(home: &Path, runtimes: Arc<Runtimes>, settings: Arc<Settings>, events: Arc<EventLog>, launcher: Arc<dyn Launcher>) -> Self {
        let work = home.join("engine");
        let known = known::Known::open(work.join("known.json"));
        let yours = sampling::Kept::open(work.join("model-settings.json"));
        Self {
            models_dir: home.join("models"),
            work,
            runtimes,
            settings,
            events,
            launcher,
            known,
            yours,
            headers: std::sync::Mutex::default(),
            live: Mutex::new(None),
            given: std::sync::Mutex::default(),
            router_idles_for: ROUTER_IDLES_FOR,
            idle_for_tests: None,
        }
    }

    // ───────── settings for each model ─────────

    /// A model on disk, by its name.
    fn on_disk_named(&self, id: &str) -> Result<LocalModel> {
        self.on_disk().into_iter().find(|m| m.id == id).ok_or_else(|| Error::NotFound(format!("There is no model called \"{id}\" in {}.", self.models_dir.display())))
    }

    /// What a model's file says of itself, read again only when the file changes.
    fn header(&self, m: &LocalModel) -> Option<gguf::Header> {
        let identity = self.identity(m);
        if let Some((seen, header)) = self.headers.lock().unwrap_or_else(|e| e.into_inner()).get(&m.id)
            && *seen == identity
        {
            return header.clone();
        }
        let header = sampling::first_file(&self.models_dir.join(&m.file)).and_then(|f| gguf::read(&f));
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).insert(m.id.clone(), (identity, header.clone()));
        header
    }

    /// Which model a file is, and what its maker says: from the repository it was downloaded from, which
    /// the downloader wrote down beside the models, or else from the file's own names.
    fn maker_of(&self, m: &LocalModel, header: Option<gguf::Header>) -> Option<sampling::MakerSays> {
        let sources: Value = std::fs::read(self.models_dir.join(".sources.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let source = &sources[&m.id];
        // The model it was made from: as its repository's card names it, or the repository's own name
        // without "-GGUF", or what the file names.
        let repo = source["base_model"].as_str().map(str::to_string).or_else(|| source["repo"].as_str().map(|r| r.trim_end_matches("-GGUF").trim_end_matches("-gguf").to_string()));
        let identity = sampling::Identity { repo: repo.clone(), header };
        if let Some((maker, model)) = sampling::maker_for(&identity) {
            return Some(sampling::says(maker, model));
        }
        // Not in Demido's table: the maker's own generation_config.json, kept when it was downloaded.
        let config: Option<sampling::Sampling> = serde_json::from_value(source["maker_sampling"].clone()).ok();
        let config = config.filter(|c| !c.is_empty())?;
        let read_on =
            source["downloaded_at"].as_i64().and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok()).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %B %Y").to_string());
        let base = repo.unwrap_or_default();
        Some(sampling::MakerSays {
            who: base.split('/').next().unwrap_or_default().to_string(),
            source: format!("https://huggingface.co/{base}/blob/main/generation_config.json"),
            read_on,
            how: "generation_config".into(),
            thinking: config,
            plain: config,
            found: None,
        })
    }

    /// What was found of the maker of a model put in the folder by hand (K36), kept beside the models
    /// (`.makers.json`): the repository it was made from, and its maker's settings.
    fn found_maker(&self, id: &str) -> Option<FoundMaker> {
        let all: HashMap<String, FoundMaker> = std::fs::read(self.models_dir.join(MAKERS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        all.get(id).cloned()
    }

    /// The maker of a model put in the folder by hand, as the file's own names lead to it: from Demido's table when
    /// the repository found is there, else that repository's own settings.
    fn maker_found(&self, id: &str, header: Option<gguf::Header>) -> Option<sampling::MakerSays> {
        let found = self.found_maker(id)?;
        let repo = found.repo.clone()?;
        let said = found.by.clone();
        if let Some((maker, model)) = sampling::maker_for(&sampling::Identity { repo: Some(repo.clone()), header }) {
            return Some(sampling::MakerSays { found: Some(said), ..sampling::says(maker, model) });
        }
        let config = found.sampling.filter(|c| !c.is_empty())?;
        let read_on = jiff::Timestamp::from_millisecond(found.looked_at).ok().map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %B %Y").to_string());
        Some(sampling::MakerSays {
            who: repo.split('/').next().unwrap_or_default().to_string(),
            source: format!("https://huggingface.co/{repo}/blob/main/generation_config.json"),
            read_on,
            how: "generation_config".into(),
            thinking: config,
            plain: config,
            found: Some(said),
        })
    }

    /// What to look for the maker of a model by, when nothing is known of it and it was never looked for: a model
    /// put in the folder by hand. `None` otherwise.
    pub fn maker_wanted(&self, id: &str) -> Result<Option<MakerHints>> {
        let m = self.on_disk_named(id)?;
        let header = self.header(&m);
        if self.maker_of(&m, header.clone()).is_some() || self.found_maker(id).is_some() {
            return Ok(None);
        }
        let stem = std::path::Path::new(&m.file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| m.id.clone());
        Ok(Some(MakerHints {
            base_repo: header.as_ref().and_then(|h| h.base_repo.clone()),
            basename: header.as_ref().and_then(|h| h.basename.clone()),
            size_label: header.as_ref().and_then(|h| h.size_label.clone()),
            finetune: header.as_ref().and_then(|h| h.finetune.clone()),
            file_stem: stem,
        }))
    }

    /// Keeps what was found of a model's maker, or that nothing was: it is looked for once.
    pub fn keep_maker(&self, id: &str, found: FoundMaker) -> Result<()> {
        let path = self.models_dir.join(MAKERS);
        let mut all: HashMap<String, FoundMaker> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        all.insert(id.to_string(), found);
        std::fs::write(&path, serde_json::to_vec_pretty(&all)?)?;
        Ok(())
    }

    /// How a model on this computer uses tools, as a trial of it found (L30). `None`: not tried, or not here.
    pub fn tried(&self, id: &str) -> Option<known::Tried> {
        let m = self.on_disk_named(id).ok()?;
        self.known.about(id, self.identity(&m)).and_then(|f| f.tried)
    }

    /// Keeps what a trial of a model found, with what else is known about its file.
    pub fn keep_tried(&self, id: &str, tried: known::Tried) -> Result<()> {
        let m = self.on_disk_named(id)?;
        self.known.learn_tried(id, self.identity(&m), tried);
        Ok(())
    }

    /// An answer from a llama.cpp server another program runs on this computer, at `base` (debug builds: for a trial
    /// of a model Demido does not run itself, `core/dev/wording-trial.py`).
    #[cfg(debug_assertions)]
    pub async fn answer_at(&self, base: &str, body: Value, stop: &std::sync::atomic::AtomicBool) -> Result<Answer> {
        router::stream_answer(base, "", body, stop, &mut |_| {}).await
    }

    /// How many answers a model is writing now.
    pub async fn answering(&self, id: &str) -> u32 {
        self.live.lock().await.as_ref().and_then(|l| l.answering.get(id).copied()).unwrap_or(0) as u32
    }

    /// The runtime in use, for what is kept about what it did.
    pub fn runtime_name(&self) -> String {
        self.status_with(false).runtime.unwrap_or_default()
    }

    /// A model's settings: what each way of answering is sent with, and why.
    pub fn model_settings(&self, id: &str) -> Result<sampling::ModelSettings> {
        let m = self.on_disk_named(id)?;
        let header = self.header(&m);
        let in_file = header.as_ref().map(|h| h.sampling).unwrap_or_default();
        let maker = self.maker_of(&m, header.clone()).or_else(|| self.maker_found(id, header));
        Ok(sampling::decide(id, self.yours.of(id), maker, in_file))
    }

    /// Keeps the person's own settings for a model; empty for both ways of answering, it follows its maker
    /// again.
    pub fn set_model_settings(&self, id: &str, thinking: sampling::Sampling, plain: sampling::Sampling) -> Result<sampling::ModelSettings> {
        self.on_disk_named(id)?;
        self.yours.set(id, thinking, plain)?;
        let _ = self.events.append("model.settings.changed", Some(id), json!({ "thinking": thinking, "plain": plain }));
        self.model_settings(id)
    }

    /// What an answer of this model is sent with, thinking or not. Empty: nothing, and the file's own or the
    /// runtime's settings apply.
    pub fn sampling_for(&self, id: &str, thinks: bool) -> sampling::Sampling {
        // Debug builds only: no maker's settings, for a trial to measure what they change
        // (`core/dev/makers-settings-trial.py`, DECISIONS K30).
        #[cfg(debug_assertions)]
        if std::env::var_os("DEMIDO_DEV_NO_MAKER_SAMPLING").is_some() {
            return sampling::Sampling::default();
        }
        match self.model_settings(id) {
            Ok(s) if thinks => s.thinking.sent,
            Ok(s) => s.plain.sent,
            Err(_) => sampling::Sampling::default(),
        }
    }

    /// Ends a runtime that an earlier Demido left running (it was killed, or crashed): it would hold
    /// graphics memory for nothing. Only the server calls this, once, when it starts; the command line
    /// must not, or it could end the runtime of a server that is running.
    pub fn end_leftover(&self) {
        router::end_leftover(&self.work);
    }

    /// Tests only: a model counts as idle after this long, where the setting's shortest choice is a minute.
    #[cfg(test)]
    pub(crate) fn idle_after(mut self, wait: Duration) -> Self {
        self.idle_for_tests = Some(wait);
        self
    }

    #[cfg(test)]
    fn stop_empty_router_after(mut self, wait: Duration) -> Self {
        self.router_idles_for = wait;
        self
    }

    /// The context for every model: the one the person chose, or, Automatic, the one for a model not
    /// measured yet.
    fn context(&self) -> u64 {
        self.settings.value::<String>("models.context").ok().and_then(|v| v.parse().ok()).unwrap_or(AUTO_UNMEASURED)
    }

    /// Whether each model's context is worked out (the default), not one size for all.
    fn automatic(&self) -> bool {
        self.settings.value::<String>("models.context").map_or(true, |v| v == "auto")
    }

    /// A model's context worked out from what the runtime measured (DECISIONS K35): the most whose memory fits
    /// in half the room its weights leave on the card, so another model or an agent's fits beside it; in steps
    /// of 4096, from 4096 up to 32k or what the model itself can hold. Not measured yet, or without a
    /// graphics card: 8192.
    fn worked_out(&self, m: &LocalModel) -> u64 {
        let Some(f) = self.known.about(&m.id, self.identity(m)) else { return AUTO_UNMEASURED };
        let (Some(per), Some(fixed), Some(card)) = (f.kv_per_token, f.fixed_mb, f.card_mb) else { return AUTO_UNMEASURED };
        let room = card.saturating_sub(self.margin_mb()).saturating_sub(fixed);
        let tokens = (room / 2) as f64 * router::MIB as f64 / per;
        let most = f.context_length.unwrap_or(AUTO_MOST).min(AUTO_MOST);
        ((tokens as u64) / AUTO_STEP * AUTO_STEP).clamp(AUTO_STEP.min(most), most)
    }

    /// What a model on this computer takes in besides text (`images`, `sound`), as the runtime said when it
    /// was last loaded. `None` until it has been loaded once, or when there is no such model.
    pub fn takes(&self, id: &str) -> Option<Vec<String>> {
        let m = self.on_disk().into_iter().find(|m| m.id == id)?;
        self.known.about(id, self.identity(&m)).and_then(|f| f.takes)
    }

    /// What a model is loaded with room for: its own context, where the person set one; else the one for
    /// every model, or, Automatic, its own worked out: as the running runtime was given it, or as the next
    /// start will give it.
    pub fn context_of(&self, id: &str) -> u64 {
        if let Some(own) = self.yours.of(id).context {
            return own;
        }
        if !self.automatic() {
            return self.context();
        }
        if let Some(given) = &*self.given.lock().unwrap_or_else(|e| e.into_inner()) {
            return given.get(id).copied().unwrap_or(AUTO_UNMEASURED);
        }
        self.on_disk().into_iter().find(|m| m.id == id).map_or(AUTO_UNMEASURED, |m| self.worked_out(&m))
    }

    /// The runtime's presets: the context for every model, and each model's own (`--models-preset`). The
    /// runtime reads them when it starts, not after (tried: research note 19), so a change starts it again.
    fn write_presets(&self) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.work)?;
        let mut ini = format!("version = 1\n\n[*]\nc = {}\n", self.context());
        let own = self.yours.contexts();
        // Automatic: each model measured gets its own, worked out now and held while this runtime runs.
        let mut given = HashMap::new();
        if self.automatic() {
            for m in self.on_disk() {
                if !own.iter().any(|(id, _)| *id == m.id) {
                    given.insert(m.id.clone(), self.worked_out(&m));
                }
            }
        }
        let mut sections: Vec<(String, u64)> = own.into_iter().chain(given.iter().filter(|(_, c)| **c != AUTO_UNMEASURED).map(|(id, c)| (id.clone(), *c))).collect();
        sections.sort();
        for (model, context) in sections {
            // A name that would break the file's sections is left at the context for every model.
            if model.contains([']', '[', '\n', '\r', ';', '=']) {
                given.insert(model, AUTO_UNMEASURED);
                continue;
            }
            ini.push_str(&format!("\n[{model}]\nc = {context}\n"));
        }
        let path = self.work.join("presets.ini");
        std::fs::write(&path, ini)?;
        *self.given.lock().unwrap_or_else(|e| e.into_inner()) = Some(given);
        Ok(path)
    }

    /// Gives a model its own context, or (`None`) the one for every model again. The runtime is started again
    /// for it when nothing is being answered (loaded models are then unloaded, and load again when used);
    /// while an answer is being written, the change waits for the runtime's next start.
    pub async fn set_context(&self, id: &str, context: Option<u64>) -> Result<LocalModel> {
        let m = self.on_disk_named(id)?;
        if let Some(c) = context {
            let most = self.known.about(&m.id, self.identity(&m)).and_then(|f| f.context_length).unwrap_or(1 << 20);
            if !(512..=most).contains(&c) {
                return Err(Error::Invalid(format!("{id} can be loaded with room for 512 to {most} tokens; {c} is not in that.")));
            }
        }
        self.yours.set_context(id, context)?;
        let mut live = self.live.lock().await;
        let restarted = matches!(&*live, Some(l) if l.answering.values().all(|n| *n == 0));
        if restarted && let Some(stopping) = self.gone(&mut live, false) {
            let _ = stopping.await;
        }
        drop(live);
        self.events.append("model.context.changed", Some(id), json!({ "context": context, "in_effect": self.context_of(id), "runtime_restarted": restarted }))?;
        self.list().await?.models.into_iter().find(|x| x.id == id).ok_or_else(|| Error::NotFound(id.to_string()))
    }

    fn margin_mb(&self) -> u64 {
        (self.settings.value::<f64>("models.reserve").unwrap_or(0.9) * 1024.0).round() as u64
    }

    /// `None` means "never".
    fn idle_unload(&self) -> Option<Duration> {
        if self.idle_for_tests.is_some() {
            return self.idle_for_tests;
        }
        self.settings.value::<String>("models.idleUnload").ok().and_then(|v| v.parse::<u64>().ok()).map(|minutes| Duration::from_secs(minutes * 60))
    }

    /// Which file a model's facts are about.
    fn identity(&self, m: &LocalModel) -> known::Identity {
        known::Identity::of(&self.models_dir.join(&m.file), m.size)
    }

    /// The runtime in use, by its id. Empty when none is installed.
    fn runtime_id(&self) -> String {
        self.runtimes.installed().into_iter().find(|r| r.version.is_some()).map(|r| r.id).unwrap_or_default()
    }

    fn status_with(&self, running: bool) -> EngineStatus {
        let runtime = self.runtimes.installed().into_iter().find(|r| r.version.is_some()).map(|r| format!("{} ({})", r.name, r.build));
        EngineStatus { running, runtime, context: self.context(), automatic: self.automatic(), margin_mb: self.margin_mb(), idle_unload_min: self.idle_unload().map(|d| d.as_secs() / 60) }
    }

    /// Every model in the models folder, as the folder shows it: nothing is asked of the runtime.
    fn on_disk(&self) -> Vec<LocalModel> {
        let is_model = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")) && p.is_file();
        let Ok(entries) = std::fs::read_dir(&self.models_dir) else { return Vec::new() };
        let mut found: Vec<LocalModel> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let path = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                let (id, size) = if is_model(&path) {
                    (path.file_stem()?.to_string_lossy().into_owned(), std::fs::metadata(&path).ok()?.len())
                } else if path.is_dir() {
                    // A model of several files (a vision part, or shards) is a folder.
                    let parts: Vec<u64> = std::fs::read_dir(&path).ok()?.filter_map(|f| f.ok()).filter(|f| is_model(&f.path())).filter_map(|f| f.metadata().ok().map(|m| m.len())).collect();
                    if parts.is_empty() {
                        return None;
                    }
                    (name.clone(), parts.iter().sum())
                } else {
                    return None;
                };
                Some(LocalModel {
                    id,
                    file: name,
                    size,
                    state: "unloaded".into(),
                    context_length: None,
                    needs_mb: None,
                    context: 0,
                    own_context: false,
                    idle_for_s: None,
                    unloads_in_s: None,
                    loads_in_ms: None,
                    tokens_per_second: None,
                    thinking: None,
                    takes: None,
                    tried: None,
                })
            })
            .collect();
        found.sort_by_key(|m| m.id.to_lowercase());
        found
    }

    /// The models on this computer and what each is doing. With the runtime running, it adds what the
    /// runtime knows (state, what each needs). It never starts the runtime: looking is free.
    pub async fn list(&self) -> Result<ModelList> {
        let mut models = self.on_disk();
        let live = self.live.lock().await;
        if let Some(live) = &*live
            && let Ok(known) = live.router.models(true).await
        {
            let idle = self.idle_unload();
            for m in &mut models {
                let Some(seen) = known.iter().find(|k| k.id == m.id) else { continue };
                m.state = seen.state.clone();
                m.context_length = seen.context_length;
                m.needs_mb = seen.needs_mb;
                self.known.learn_memory(&m.id, self.identity(m), seen.kv_per_token, seen.fixed_mb, seen.device_total_mb);
                if m.state == "loaded" {
                    let since = live.used.get(&m.id).map(|t| t.elapsed()).unwrap_or_default();
                    m.idle_for_s = Some(since.as_secs());
                    m.unloads_in_s = idle.map(|limit| limit.saturating_sub(since).as_secs());
                }
            }
        }
        let runtime = self.runtime_id();
        for m in &mut models {
            // What it is loaded with room for: its own, or the one for every model.
            let context = self.context_of(&m.id);
            m.context = context;
            m.own_context = self.yours.of(&m.id).context.is_some();
            let file = self.identity(m);
            // What the runtime just said is written down.
            if m.context_length.is_some() || m.needs_mb.is_some() {
                self.known.learn(&m.id, file, m.context_length, m.needs_mb.map(|needs| (needs, context, runtime.as_str())), None);
            }
            // What it did not say, because it is not running or has not measured yet, comes from what was kept.
            if let Some(facts) = self.known.about(&m.id, file) {
                m.context_length = m.context_length.or(facts.context_length);
                m.needs_mb = m.needs_mb.or(facts.needs_mb(context, &runtime));
                m.loads_in_ms = facts.load_ms;
                m.tokens_per_second = facts.per_second;
                m.thinking = facts.thinking;
                m.takes = facts.takes;
                m.tried = facts.tried;
            }
        }
        Ok(ModelList { folder: self.models_dir.display().to_string(), models, engine: self.status_with(live.is_some()) })
    }

    /// Starts the runtime if it is not running. Called with the lock held.
    async fn ensure(&self, live: &mut Option<Live>) -> Result<()> {
        if let Some(l) = live {
            if l.router.alive() {
                return Ok(());
            }
            self.gone(live, true);
        }
        let Some(runtime) = self.runtimes.installed().into_iter().find(|r| r.version.is_some()) else {
            return Err(Error::Invalid(if self.runtimes.installed().is_empty() {
                "No model runtime is installed, so no model can be loaded. Install one on the Setup screen, or with: demido runtime install".into()
            } else {
                "A model runtime is installed, but it does not start on this computer. `demido runtime` says why.".into()
            }));
        };
        std::fs::create_dir_all(&self.models_dir)?;
        let root = self.runtimes.folder().join(&runtime.id);
        let (context, margin) = (self.context(), self.margin_mb());
        let presets = self.write_presets()?;
        let router = router::Router::start(&*self.launcher, &self.work, &root, &runtime, &self.models_dir, &presets, margin).await?;
        self.events.append("engine.started", Some(&runtime.id), json!({ "runtime": format!("{} ({})", runtime.name, runtime.build), "context": context, "margin_mb": margin }))?;
        let news = tokio::spawn(router::pass_on_news(router.address(), router.key(), self.events.clone()));
        *live = Some(Live { router, used: HashMap::new(), answering: HashMap::new(), empty_since: Some(Instant::now()), news });
        Ok(())
    }

    /// Lets go of the runtime: stops it if it is still there, and says so in the log. `unexpected` is true
    /// when it ended by itself. Stopping takes a second or two, so it happens off the request threads;
    /// the handle is for a caller that needs to wait until it is really gone.
    fn gone(&self, live: &mut Option<Live>, unexpected: bool) -> Option<tokio::task::JoinHandle<()>> {
        let l = live.take()?;
        *self.given.lock().unwrap_or_else(|e| e.into_inner()) = None;
        l.news.abort();
        let _ = self.events.append("engine.stopped", None, json!({ "unexpected": unexpected }));
        let router = l.router;
        Some(tokio::task::spawn_blocking(move || router.stop()))
    }

    /// Loads a model and waits until it is ready. Starts the runtime if needed.
    pub async fn load(&self, id: &str) -> Result<LocalModel> {
        let Some(on_disk) = self.on_disk().into_iter().find(|m| m.id == id) else {
            return Err(Error::NotFound(format!("There is no model called \"{id}\" in {}. `demido models` lists what is there.", self.models_dir.display())));
        };
        let mut live = self.live.lock().await;
        self.ensure(&mut live).await?;
        let seen = live.as_ref().expect("just made sure").router.models(true).await?.into_iter().find(|m| m.id == id);
        let Some(seen) = seen else {
            return Err(Error::Other(format!("The runtime does not list \"{id}\", though the file is there. It may not be a model it can read.")));
        };
        if seen.state != "loaded" {
            // The runtime loads a model that cannot fit anyway, and it then fails or crawls. Say no first.
            if let (Some(needs), Some(total)) = (seen.needs_mb, seen.device_total_mb)
                && needs + self.margin_mb() > total
            {
                return Err(Error::Invalid(format!(
                    "\"{id}\" needs {needs} MiB on the graphics card at a context of {}. The card has {total} MiB, and {} MiB are kept free. It cannot fit. A smaller context, a smaller version of the model, or less memory kept free would make room.",
                    self.context_of(id),
                    self.margin_mb()
                )));
            }
            live.as_ref().expect("still there").router.load(id).await?;
            let started = Instant::now();
            loop {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let l = live.as_mut().expect("still there");
                if !l.router.alive() {
                    self.gone(&mut live, true);
                    return Err(Error::Other(format!("The runtime stopped while loading \"{id}\". `demido events` shows what it said.")));
                }
                match l.router.models(false).await?.into_iter().find(|m| m.id == id).map(|m| m.state) {
                    Some(state) if state == "loaded" => break,
                    Some(state) if state == "loading" && started.elapsed() < LOAD_MAY_TAKE => {}
                    Some(state) if state == "loading" => {
                        return Err(Error::Other(format!("\"{id}\" was still loading after {} minutes. It was left alone; unload it to stop it.", LOAD_MAY_TAKE.as_secs() / 60)));
                    }
                    // Loading, then not loaded: its process ended.
                    _ if started.elapsed() > Duration::from_millis(600) => {
                        return Err(Error::Other(format!("\"{id}\" did not load: its process ended. The usual reasons are too little memory, or a file the runtime cannot read.")));
                    }
                    _ => {}
                }
            }
            // How long it took is worth knowing the next time someone weighs loading it.
            self.known.learn(id, self.identity(&on_disk), None, None, Some(started.elapsed().as_millis() as u64));
        }
        let l = live.as_mut().expect("still there");
        l.used.insert(id.to_string(), Instant::now());
        l.empty_since = None;
        // What the model can do (think, take pictures, use tools) is asked of the runtime once, and kept.
        let file = self.identity(&on_disk);
        if self.known.about(id, file).is_none_or(|facts| facts.thinking.is_none())
            && let Ok(props) = l.router.props(id).await
        {
            let can = router::abilities_in(&props);
            self.known.learn_abilities(id, file, can.thinking, can.takes, can.tools);
        }
        drop(live);
        self.list().await?.models.into_iter().find(|m| m.id == id).ok_or_else(|| Error::Other(format!("\"{id}\" was loaded and then could not be found.")))
    }

    /// Unloads a model: its process ends and its memory is free again. `why` goes into the log.
    pub async fn unload(&self, id: &str, why: &str) -> Result<()> {
        let mut live = self.live.lock().await;
        let Some(l) = live.as_mut() else {
            return Err(Error::Invalid(format!("\"{id}\" is not loaded: nothing is.")));
        };
        if !l.router.models(false).await?.iter().any(|m| m.id == id && m.state != "unloaded") {
            return Err(Error::Invalid(format!("\"{id}\" is not loaded.")));
        }
        l.router.unload(id).await?;
        l.used.remove(id);
        self.events.tell("model.unloading", Some(id), json!({ "why": why }));
        Ok(())
    }

    /// Deletes a model from the models folder: its file, or its folder with all its parts. A loaded model is
    /// unloaded first; one that is writing an answer is not deleted. What Demido wrote down about it beside
    /// the models (where it came from) and the person's settings for it go too. Cannot be undone; a model
    /// downloaded through Demido can be downloaded again.
    pub async fn delete(&self, id: &str) -> Result<LocalModel> {
        let m = self.on_disk_named(id)?;
        {
            let live = self.live.lock().await;
            if let Some(l) = &*live
                && l.answering.get(id).copied().unwrap_or(0) > 0
            {
                return Err(Error::Busy(format!("{id} is writing an answer. Stop it first, then delete it.")));
            }
        }
        // Unloaded first, and waited for: a file a program has open cannot be deleted on Windows.
        if self.unload(id, "it is being deleted").await.is_ok() {
            for _ in 0..100 {
                let gone = match &*self.live.lock().await {
                    Some(l) => l.router.models(false).await.map(|all| all.iter().all(|x| x.id != id || x.state == "unloaded")).unwrap_or(true),
                    None => true,
                };
                if gone {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        let path = self.models_dir.join(&m.file);
        // Only ever something directly in the models folder: what `on_disk` found there.
        if path.parent() != Some(self.models_dir.as_path()) {
            return Err(Error::Invalid(format!("{} is not in the models folder.", path.display())));
        }
        if path.is_dir() {
            std::fs::remove_dir_all(&path)?
        } else {
            std::fs::remove_file(&path)?
        }
        let sources_path = self.models_dir.join(".sources.json");
        if let Some(mut sources) = std::fs::read(&sources_path).ok().and_then(|b| serde_json::from_slice::<serde_json::Map<String, Value>>(&b).ok())
            && sources.remove(id).is_some()
        {
            let _ = std::fs::write(&sources_path, serde_json::to_vec_pretty(&sources)?);
        }
        let _ = self.yours.forget(id);
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.events.append("model.deleted", Some(id), json!({ "file": m.file, "size": m.size }))?;
        Ok(m)
    }

    /// Asks a loaded model and passes its answer on piece by piece as it is written.
    ///
    /// `body` is the request as the runtime takes it (`model`, `messages` and the rest). The model must be
    /// loaded already: this never loads one, so that nothing loads unless someone asked for it by name.
    /// Setting `stop` ends the answer early; what was written until then is returned.
    pub async fn answer(&self, model: &str, body: Value, stop: &std::sync::atomic::AtomicBool, heard: &mut (dyn FnMut(Piece) + Send)) -> Result<Answer> {
        let (address, key) = {
            let mut live = self.live.lock().await;
            let Some(l) = live.as_mut() else {
                return Err(Error::Invalid(format!("\"{model}\" is not loaded: nothing is.")));
            };
            *l.answering.entry(model.to_string()).or_default() += 1;
            l.used.insert(model.to_string(), Instant::now());
            l.empty_since = None;
            (l.router.address(), l.router.key())
        };
        // The lock is not held while the model writes: looking at the list, or loading another model, must not wait for it.
        let outcome = router::stream_answer(&address, &key, body, stop, heard).await;
        if let Some(l) = self.live.lock().await.as_mut() {
            if let Some(n) = l.answering.get_mut(model) {
                *n = n.saturating_sub(1);
            }
            l.used.insert(model.to_string(), Instant::now());
        }
        // A real answer says how fast this model is on this computer. Short ones are too noisy to count.
        if let Ok(answer) = &outcome
            && answer.timings.written >= 16
            && let Some(on_disk) = self.on_disk().into_iter().find(|m| m.id == model)
        {
            self.known.learn_speed(model, self.identity(&on_disk), answer.timings.per_second);
        }
        outcome
    }

    /// Ends the thought a model is in, so that it goes on to its answer. `answer` is the runtime's name for
    /// the answer being written (`Piece::Started`). False when there was no thought to end.
    pub async fn end_thought(&self, model: &str, answer: &str) -> Result<bool> {
        let (address, key) = match self.live.lock().await.as_ref() {
            Some(l) => (l.router.address(), l.router.key()),
            None => return Ok(false),
        };
        router::end_thought(&address, &key, model, answer).await
    }

    /// Says that a model was just used, so it is not unloaded for being idle.
    pub async fn used(&self, id: &str) {
        if let Some(l) = self.live.lock().await.as_mut() {
            l.used.insert(id.to_string(), Instant::now());
        }
    }

    /// Looks after what is running. Called every few seconds while the server runs:
    /// unloads models nobody used for the set time, stops a runtime with nothing loaded, and notices one that ended by itself.
    pub async fn look_after(&self) {
        let mut live = self.live.lock().await;
        let Some(l) = live.as_mut() else { return };
        if !l.router.alive() {
            self.gone(&mut live, true);
            return;
        }
        let Ok(models) = l.router.models(false).await else { return };
        let idle = self.idle_unload();
        let mut busy = 0;
        for m in models.iter().filter(|m| m.state != "unloaded") {
            if l.answering.get(&m.id).is_some_and(|n| *n > 0) {
                // Writing an answer is use, however long the answer takes.
                l.used.insert(m.id.clone(), Instant::now());
            }
            let since = l.used.entry(m.id.clone()).or_insert_with(Instant::now).elapsed();
            if m.state == "loaded" && idle.is_some_and(|limit| since >= limit) {
                if l.router.unload(&m.id).await.is_ok() {
                    l.used.remove(&m.id);
                    self.events.tell("model.unloading", Some(&m.id), json!({ "why": "idle" }));
                }
            } else {
                busy += 1;
            }
        }
        if busy > 0 {
            l.empty_since = None;
        } else if l.empty_since.get_or_insert_with(Instant::now).elapsed() >= self.router_idles_for {
            self.gone(&mut live, false);
        }
    }

    /// Stops everything. Called when the server stops.
    pub async fn shutdown(&self) {
        let mut live = self.live.lock().await;
        if let Some(l) = live.as_mut() {
            // From here on the log is written here, not from the router's news: it is about to go quiet.
            l.news.abort();
            // Unload first, so that each model's process ends on its own terms, whatever the system does
            // with the children of a program that is stopped.
            if let Ok(models) = l.router.models(false).await {
                for m in models.iter().filter(|m| m.state != "unloaded") {
                    if l.router.unload(&m.id).await.is_ok() {
                        let _ = self.events.append("model.unloaded", Some(&m.id), json!({ "crashed": false, "why": "the server stopped" }));
                    }
                }
            }
        }
        if let Some(stopped) = self.gone(&mut live, false) {
            let _ = stopped.await;
        }
    }
}

/// What the router said about a change to one model, turned into Demido's own news.
/// Loading progress is told and not kept; "loaded" and "unloaded" are kept in the log.
pub(crate) fn news_from(events: &EventLog, said: &Value) {
    let (Some(model), Some(kind)) = (said["model"].as_str(), said["event"].as_str()) else { return };
    let data = &said["data"];
    match (kind, data["status"].as_str()) {
        ("status_change", Some("loading")) => events.tell("model.loading", Some(model), json!({ "progress": data["progress"]["value"], "stage": data["progress"]["current"] })),
        ("status_change", Some("loaded")) => {
            let _ = events.append("model.loaded", Some(model), json!({ "at": now_ms() }));
        }
        ("status_change", Some("unloaded")) => {
            // The runtime ends a model's process with code 0 when it was asked to. Anything else is the process dying.
            let crashed = data["exit_code"].as_i64().is_some_and(|code| code != 0);
            let _ = events.append("model.unloaded", Some(model), json!({ "crashed": crashed, "exit_code": data["exit_code"] }));
        }
        ("model_memory", Some("measured")) => events.tell("model.measured", Some(model), json!({})),
        _ => {}
    }
}

#[cfg(test)]
pub(crate) mod stand_in;
#[cfg(test)]
mod tests;
