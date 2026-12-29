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
//! What is said to a loaded model is in `chat.rs`. Tried by hand only on Linux with an NVIDIA card.

pub(crate) mod gguf;
mod known;
pub use known::{Chooses, Tried};
mod router;
pub mod sampling;
mod setups;
pub use setups::Way;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use utoipa::ToSchema;

pub use router::{Answer, Launch, Launcher, Piece, ProcessLauncher, Running, ThoughtEnded};

use crate::events::EventLog;
use crate::runtime::Runtimes;
use crate::settings::Settings;
use crate::stopping::unless_stopped;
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
    /// The folder of the person's it is in (IDEAS 86, DECISIONS K38), when it is not in Demido's own models folder.
    #[serde(default)]
    pub folder: Option<String>,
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
    /// How it did at choosing a model for a piece of work (O19). `null` until tried.
    pub chooses: Option<known::Chooses>,
    /// Of ten copying tasks with known answers, how many it got right (O22). `null` until tried.
    pub copies: Option<(u32, u32)>,
    /// How many of the sight trial's pictures its descriptions held the facts of (L37). `null` until tried.
    pub sight: Option<(u32, u32)>,
    /// The file of its vision part, when its folder has one (H6): what lets it see (L37).
    pub vision_part: Option<String>,
    /// How it is run (K37): all of it on the graphics card, or its experts in the computer's memory.
    pub setup: SetupState,
}

/// How a model is run (DECISIONS K37), as the person chose it and as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct SetupState {
    /// What the person chose: `auto` (Demido decides), `card` or `experts`.
    pub chosen: Way,
    /// Whether its experts are kept in the computer's memory: as it runs now, or as it will at its next load.
    pub experts_in_memory: bool,
    /// Why, in a sentence.
    pub why: String,
    /// How many experts it is made of, as its file says. `null`: it is not made of experts, so it runs one way.
    pub experts: Option<u32>,
    /// The card's memory for the experts used most, in MiB: as the runtime has it now, or the person's own. `null`
    /// while it is worked out when the model loads (from what is free on the card then).
    pub cache_mib: Option<u64>,
    /// Whether that is the person's own figure.
    pub own_cache: bool,
    /// What its experts take in the computer's memory, in MiB, as the runtime measured it.
    pub experts_mb: Option<u64>,
    /// The computer's memory, in MiB. When the experts take more, the rest is read from the disk as it is used.
    pub memory_mb: u64,
    /// A dense model too big for the card (K41): how many layers' feed-forward weights are kept in the computer's
    /// memory, as the runtime has it now or will at its next load. `null` when it runs all on the card, or while that is
    /// worked out as it loads.
    pub ffn_layers: Option<u32>,
    /// Whether a dense model keeps feed-forward weights in the computer's memory: as it runs now, or as it will at its
    /// next load.
    pub ffn_in_memory: bool,
    /// How many layers a dense model has, as its file's table of tensors says. `null` for a model of experts, or a file
    /// not read so far.
    pub layers: Option<u32>,
}

/// What the running runtime was given for each model when it started, or since (`write_presets`): its context,
/// worked out, and for a model run with its experts in the computer's memory, the card's memory for their cache.
#[derive(Clone, Debug, Default)]
struct Given {
    contexts: HashMap<String, u64>,
    experts: HashMap<String, u64>,
    /// A dense model run with feed-forward weights in the computer's memory (K41): how many layers', from the first.
    ffn: HashMap<String, u32>,
}

/// What each layer's feed-forward weights take in a dense model, in bytes, in the order of its layers (K41).
type FfnLayers = std::sync::Arc<Vec<u64>>;

/// How a model runs (K37, K41): all on the card as far as it goes, its experts in the computer's memory, or (a dense
/// model) the feed-forward weights of its first layers there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    Card,
    Experts,
    Ffn,
}

/// What a model's files say of where it comes from (L37).
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Origins {
    /// The repository of the model it was made from, as its file names it (`general.base_model.0.repo_url`).
    pub in_file: Option<String>,
    /// The same, as the card of the repository it was downloaded from names it.
    pub in_card: Option<String>,
    /// The repository it was downloaded from.
    pub downloaded_from: Option<String>,
    /// Its kind, as its file says (`gemma3`, `qwen3`).
    pub architecture: Option<String>,
    /// Where its vision part came from, when Demido lent it one.
    pub vision_part: Option<Value>,
}

/// Where a model is made a folder with its vision part, inside the folder it is in: a dot folder, so that nothing takes
/// it for a model meanwhile.
const INCOMING_PARTS: &str = ".incoming";

/// The vision part in a model's folder: the file with `mmproj` in its name, as llama.cpp names them.
fn vision_file_in(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok().map(|e| e.path())).find(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("mmproj")))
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
    /// What each layer's feed-forward weights take, by model, read from its file's table of tensors when first wanted
    /// (K41), and again only when the file changes.
    ffns: std::sync::Mutex<HashMap<String, (known::Identity, Option<FfnLayers>)>>,
    live: Mutex<Option<Live>>,
    /// How many answers each model is writing right now. A model that is writing is never unloaded for being idle.
    answering: Arc<std::sync::Mutex<HashMap<String, usize>>>,
    /// What each model was given when the running runtime started (`None` while none runs): what it holds until it
    /// starts again, whatever was learned since; but for a model run with its experts in memory, fitted as it loads.
    given: std::sync::Mutex<Option<Given>>,
    /// This computer, for a model run with its experts in memory: asked when the runtime starts and when one loads.
    /// The system's own in a real Demido; a fixed one in tests.
    computer: fn() -> crate::system::ForModels,
    /// The same, once: what does not change while Demido runs (cores, the computer's memory, the card's size).
    computer_once: std::sync::OnceLock<crate::system::ForModels>,
    /// Whether the runtime reads its presets again when asked to look again (llama.cpp b12977 does): until one is
    /// seen not to, after which it is started again to read them.
    rereads_presets: std::sync::atomic::AtomicBool,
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
            ffns: std::sync::Mutex::default(),
            live: Mutex::new(None),
            answering: Arc::default(),
            given: std::sync::Mutex::default(),
            computer: crate::system::for_models,
            computer_once: std::sync::OnceLock::new(),
            rereads_presets: std::sync::atomic::AtomicBool::new(true),
            router_idles_for: ROUTER_IDLES_FOR,
            idle_for_tests: None,
        }
    }

    // ───────── settings for each model ─────────

    /// A model on disk, by its name.
    fn on_disk_named(&self, id: &str) -> Result<LocalModel> {
        self.on_disk().into_iter().find(|m| m.id == id).ok_or_else(|| Error::NotFound(format!("There is no model called \"{id}\" in {}.", self.models_dir.display())))
    }

    /// What each layer's feed-forward weights take in a dense model (K41), in bytes, read from its file once; `None` for a
    /// model of experts or a file that does not say.
    fn ffn_of(&self, m: &LocalModel) -> Option<FfnLayers> {
        if self.header(m).is_none_or(|h| h.experts.is_some()) {
            return None;
        }
        let identity = self.identity(m);
        if let Some((seen, layers)) = self.ffns.lock().unwrap_or_else(|e| e.into_inner()).get(&m.id)
            && *seen == identity
        {
            return layers.clone();
        }
        let layers = sampling::first_file(&self.path_of(m)).and_then(|f| gguf::ffn_layers(&f)).map(std::sync::Arc::new);
        self.ffns.lock().unwrap_or_else(|e| e.into_inner()).insert(m.id.clone(), (identity, layers.clone()));
        layers
    }

    /// What a model's file says of itself, read again only when the file changes.
    fn header(&self, m: &LocalModel) -> Option<gguf::Header> {
        let identity = self.identity(m);
        if let Some((seen, header)) = self.headers.lock().unwrap_or_else(|e| e.into_inner()).get(&m.id)
            && *seen == identity
        {
            return header.clone();
        }
        let header = sampling::first_file(&self.path_of(m)).and_then(|f| gguf::read(&f));
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).insert(m.id.clone(), (identity, header.clone()));
        header
    }

    /// Which model a file is, and what its maker says: from the repository it was downloaded from, which
    /// the downloader wrote down beside the models, or else from the file's own names.
    fn maker_of(&self, m: &LocalModel, header: Option<gguf::Header>) -> Option<sampling::MakerSays> {
        let sources: Value = std::fs::read(self.path_of(m).with_file_name(".sources.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let source = &sources[Self::noted_as(m)];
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
        let mut all: HashMap<String, FoundMaker> = crate::files::read_json_or_aside(&path).unwrap_or_default();
        all.insert(id.to_string(), found);
        crate::files::write(&path, serde_json::to_vec_pretty(&all)?)?;
        Ok(())
    }

    /// How a model on this computer uses tools, as a trial of it found (L30). `None`: not tried, or not here.
    /// The repository each model on this computer was downloaded from, as the downloader wrote it down beside them:
    /// local id to `owner/name`.
    pub fn repos(&self) -> HashMap<String, String> {
        // The note is by file, in each folder the downloader put models in.
        let mut out = HashMap::new();
        for m in self.on_disk() {
            let sources: Value = std::fs::read(self.path_of(&m).with_file_name(".sources.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            if let Some(repo) = sources[Self::noted_as(&m)]["repo"].as_str() {
                out.insert(m.id.clone(), repo.to_string());
            }
        }
        out
    }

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

    /// The folder a model is in: Demido's own models folder, or the person's own it was found in.
    pub fn folder_of(&self, id: &str) -> Result<PathBuf> {
        let m = self.on_disk_named(id)?;
        Ok(m.folder.map(PathBuf::from).unwrap_or_else(|| self.models_dir.clone()))
    }

    /// How a model did at the sight trial (L37): right, of how many. `None`: not tried, or not here.
    pub fn sight(&self, id: &str) -> Option<(u32, u32)> {
        let m = self.on_disk_named(id).ok()?;
        self.known.about(id, self.identity(&m)).and_then(|f| f.sight)
    }

    pub fn keep_sight(&self, id: &str, right: u32, of: u32) -> Result<()> {
        let m = self.on_disk_named(id)?;
        self.known.learn_sight(id, self.identity(&m), right, of);
        Ok(())
    }

    /// Whether a model on this computer sees (L37, H3): as the runtime said when it loaded it, else by its files, for the
    /// runtime gives a model sight only with a vision part beside it. `None`: there is no such model.
    pub fn sees(&self, id: &str) -> Option<bool> {
        let m = self.on_disk().into_iter().find(|m| m.id == id)?;
        let said = self.known.about(id, self.identity(&m)).and_then(|f| f.takes);
        Some(match said {
            Some(takes) => takes.iter().any(|t| t == "images"),
            None => m.vision_part.is_some(),
        })
    }

    /// What a model's files say it was made from (L37): the repository its file names (`general.base_model.0`), else
    /// the one its download's card named; and the repository it was downloaded from, as `.sources.json` says.
    pub fn origins(&self, id: &str) -> Result<Origins> {
        let m = self.on_disk_named(id)?;
        let header = self.header(&m);
        let sources: Value = std::fs::read(self.path_of(&m).with_file_name(".sources.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let source = &sources[Self::noted_as(&m)];
        Ok(Origins {
            in_file: header.as_ref().and_then(|h| h.base_repo.clone()),
            in_card: source["base_model"].as_str().map(str::to_string),
            downloaded_from: source["repo"].as_str().map(str::to_string),
            architecture: header.and_then(|h| h.architecture),
            vision_part: source.get("vision_part").cloned().filter(|v| !v.is_null()),
        })
    }

    /// Gives a model the vision part downloaded for it (L37, H6): unloaded first, a model of one file becomes a folder
    /// of its name holding it and the part, and the part goes into a folder model; where it came from is written in
    /// `.sources.json`; what was tried of its words is carried over. The runtime is started again, when it answers
    /// nothing, so that it reads it.
    pub async fn add_vision_part(&self, id: &str, part: &Path, note: Value) -> Result<LocalModel> {
        let m = self.on_disk_named(id)?;
        if m.vision_part.is_some() {
            return Err(Error::Invalid(format!("{id} has a vision part already.")));
        }
        let before = self.identity(&m);
        self.unload_and_wait(id).await;
        let path = self.path_of(&m);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| self.models_dir.clone());
        let name = part.file_name().ok_or_else(|| Error::Invalid("The vision part has no name.".into()))?;
        if path.is_dir() {
            std::fs::rename(part, path.join(name))?;
        } else {
            // Made beside, complete, then given the model's name: never half a model under it.
            let making = dir.join(INCOMING_PARTS).join(id);
            std::fs::create_dir_all(&making)?;
            std::fs::rename(part, making.join(name))?;
            std::fs::rename(&path, making.join(&m.file))?;
            std::fs::rename(&making, dir.join(id))?;
        }
        self.note_vision_part(&dir, &m, Some(note));
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        let after = self.on_disk_named(id)?;
        self.known.carry(id, before, self.identity(&after));
        self.folders_changed().await;
        self.events.append("model.vision_part.added", Some(id), json!({ "file": name.to_string_lossy() }))?;
        Ok(after)
    }

    /// Takes a model's vision part away again (L37): one that was lent and did not see. A folder left with one file is
    /// that file again, as it was before. The part's file is deleted; a part that was not lent cannot be taken.
    pub async fn take_vision_part(&self, id: &str) -> Result<LocalModel> {
        let m = self.on_disk_named(id)?;
        let path = self.path_of(&m);
        let (Some(file), true) = (m.vision_part.clone(), self.origins(id)?.vision_part.is_some()) else {
            return Err(Error::Invalid(format!("{id} has no vision part that Demido lent it.")));
        };
        let before = self.identity(&m);
        self.unload_and_wait(id).await;
        std::fs::remove_file(path.join(&file))?;
        let rest: Vec<PathBuf> = std::fs::read_dir(&path)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| self.models_dir.clone());
        if let [only] = rest.as_slice()
            && only.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
            && let Some(stem) = only.file_stem().filter(|s| s.to_string_lossy() == id)
        {
            let file = dir.join(format!("{}.gguf", stem.to_string_lossy()));
            let moved_out = dir.join(INCOMING_PARTS).join(format!("{id}.gguf"));
            std::fs::create_dir_all(dir.join(INCOMING_PARTS))?;
            std::fs::rename(only, &moved_out)?;
            std::fs::remove_dir(&path)?;
            std::fs::rename(moved_out, file)?;
        }
        self.note_vision_part(&dir, &m, None);
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        let after = self.on_disk_named(id)?;
        self.known.carry(id, before, self.identity(&after));
        self.folders_changed().await;
        self.events.append("model.vision_part.removed", Some(id), json!({ "file": file }))?;
        Ok(after)
    }

    /// Unloads a model, if it is loaded, and waits until it is.
    async fn unload_and_wait(&self, id: &str) {
        if self.unload(id, "its vision part changes").await.is_ok() {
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
    }

    /// Writes down (or, with `None`, takes away) where a model's vision part came from, in `.sources.json` beside it.
    fn note_vision_part(&self, dir: &Path, m: &LocalModel, note: Option<Value>) {
        let path = dir.join(".sources.json");
        let mut all: serde_json::Map<String, Value> = crate::files::read_json_or_aside(&path).unwrap_or_default();
        let entry = all.entry(Self::noted_as(m)).or_insert_with(|| json!({}));
        if let Some(obj) = entry.as_object_mut() {
            match note {
                Some(n) => obj.insert("vision_part".into(), n),
                None => obj.remove("vision_part"),
            };
            // A model put there by hand has no other note: an empty one is not kept.
            if obj.is_empty() {
                all.remove(&Self::noted_as(m));
            }
        }
        if let Ok(text) = serde_json::to_vec_pretty(&all) {
            let _ = crate::files::write(&path, text);
        }
    }

    /// Whether a model would fit on the graphics card beside those loaded now, without unloading any (O23): from what
    /// the runtime measured it needs and what the card has free. `None`: not known yet (never loaded).
    pub async fn fits_beside(&self, id: &str) -> Result<Option<bool>> {
        let mut live = self.live.lock().await;
        self.ensure(&mut live).await?;
        let seen = live.as_ref().expect("just made sure").router.models(true).await?.into_iter().find(|m| m.id == id);
        Ok(seen.and_then(|s| if s.state == "loaded" { Some(true) } else { s.needs_mb.zip(s.free_mb).map(|(needs, free)| needs + self.margin_mb() <= free) }))
    }

    /// How a model on this computer did at choosing a model for a piece of work (O19). `None`: not tried.
    pub fn chooses(&self, id: &str) -> Option<known::Chooses> {
        let m = self.on_disk_named(id).ok()?;
        self.known.about(id, self.identity(&m)).and_then(|f| f.chooses)
    }

    pub fn keep_chooses(&self, id: &str, chooses: known::Chooses) -> Result<()> {
        let m = self.on_disk_named(id)?;
        self.known.learn_chooses(id, self.identity(&m), chooses);
        Ok(())
    }

    /// How many of ten copying tasks a model on this computer got right (O22). `None`: not tried.
    pub fn copies(&self, id: &str) -> Option<(u32, u32)> {
        let m = self.on_disk_named(id).ok()?;
        self.known.about(id, self.identity(&m)).and_then(|f| f.copies)
    }

    pub fn keep_copies(&self, id: &str, right: u32, of: u32) -> Result<()> {
        let m = self.on_disk_named(id)?;
        self.known.learn_copies(id, self.identity(&m), right, of);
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
        self.writing(id) as u32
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

    /// Tests only: this computer, as a test says it is.
    #[cfg(test)]
    pub(crate) fn on_computer(mut self, computer: fn() -> crate::system::ForModels) -> Self {
        self.computer = computer;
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
    /// Run with its experts in the computer's memory (K37), from what it takes run that way: the cache of its experts
    /// takes the room the context leaves.
    /// A dense model with feed-forward weights in the computer's memory (K41): from what it takes with all of them there;
    /// the feed-forward weights kept on the card take the room the context leaves.
    fn worked_out(&self, m: &LocalModel, how: How) -> u64 {
        let Some(f) = self.known.about(&m.id, self.identity(m)) else { return AUTO_UNMEASURED };
        let (per, fixed) = match how {
            How::Experts => (f.experts_kv_per_token, f.experts_fixed_mb),
            How::Ffn => (f.ffn_kv_per_token, f.ffn_fixed_mb),
            How::Card => (f.kv_per_token, f.fixed_mb),
        };
        let (Some(per), Some(fixed), Some(card)) = (per, fixed, f.card_mb) else { return AUTO_UNMEASURED };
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
            return given.contexts.get(id).copied().unwrap_or(AUTO_UNMEASURED);
        }
        self.on_disk().into_iter().find(|m| m.id == id).map_or(AUTO_UNMEASURED, |m| {
            let how = self.how(&m, &self.yours.of(id)).0;
            self.worked_out(&m, how)
        })
    }

    /// This computer, as far as it does not change while Demido runs.
    fn computer(&self) -> crate::system::ForModels {
        *self.computer_once.get_or_init(self.computer)
    }

    /// The model a session begins with when none is named: one that is loaded, or else the one last talked to (`last`,
    /// the newest first), or else the largest that fits where it runs fastest, or else the smallest there is.
    pub fn first_of<'a>(&self, models: &'a [LocalModel], last: &[String]) -> Option<&'a LocalModel> {
        let computer = self.computer();
        let room = computer.card_total_mb.unwrap_or(computer.memory_mb / 2);
        let fits = |m: &&LocalModel| m.needs_mb.unwrap_or_else(|| crate::hub::needs_mb(m.size, None, m.context)) + self.margin_mb() <= room;
        models
            .iter()
            .find(|m| m.state == "loaded")
            .or_else(|| last.iter().find_map(|id| models.iter().find(|m| m.id == *id)))
            .or_else(|| models.iter().filter(fits).max_by_key(|m| m.size))
            .or_else(|| models.iter().min_by_key(|m| m.size))
    }

    /// How a model runs (K37, K41), and why: a model of experts as `experts_way` says, a dense one as `ffn_way` does.
    fn how(&self, m: &LocalModel, yours: &sampling::Yours) -> (How, &'static str) {
        if self.header(m).and_then(|h| h.experts).is_some() {
            let (experts, why) = self.experts_way(m, yours);
            return (if experts { How::Experts } else { How::Card }, why);
        }
        self.ffn_way(m, yours)
    }

    /// Whether a dense model is run with the feed-forward weights of its first layers in the computer's memory (K41),
    /// and why: as the person chose, or, left to Demido, when all of it would not fit on the card: what the runtime
    /// measured it takes there besides its context, and never less than its file (a runtime fitting it to the card
    /// measures only what it put there).
    fn ffn_way(&self, m: &LocalModel, yours: &sampling::Yours) -> (How, &'static str) {
        if self.ffn_of(m).is_none() {
            return (How::Card, "Its file does not say what each layer takes, so it runs all on the card, as far as it fits.");
        }
        match yours.setup {
            Way::Card | Way::Experts => (How::Card, "You chose this."),
            Way::Ffn => (How::Ffn, "You chose this."),
            Way::Auto => {
                let facts = self.known.about(&m.id, self.identity(m));
                let Some(card) = facts.as_ref().and_then(|f| f.card_mb).or(self.computer().card_total_mb) else {
                    return (How::Card, "There is no graphics card to keep the rest of it on.");
                };
                let file = m.size.div_ceil(router::MIB);
                let takes = facts.and_then(|f| f.fixed_mb).map_or(file, |fixed| fixed.max(file));
                if takes + self.margin_mb() > card { (How::Ffn, "All of it would not fit on the graphics card.") } else { (How::Card, "It fits on the graphics card, where it is fastest.") }
            }
        }
    }

    /// How many layers' feed-forward weights a dense model keeps in the computer's memory (K41), worked out from what it
    /// takes with all of them there at this context and what is free on the card (`free_mb`). All of them until it was
    /// measured that way: then it is fitted as it loads.
    fn ffn_worked_out(&self, m: &LocalModel, context: u64, free_mb: Option<u64>) -> u32 {
        let Some(layers) = self.ffn_of(m) else { return 0 };
        let all = layers.len() as u32;
        let facts = self.known.about(&m.id, self.identity(m));
        let (Some(free), Some(f)) = (free_mb, facts) else { return all };
        let (Some(fixed), Some(per)) = (f.ffn_fixed_mb, f.ffn_kv_per_token) else { return all };
        let rest = fixed + (per * context as f64 / router::MIB as f64).ceil() as u64;
        setups::ffn_layers_for(free, self.margin_mb(), rest, &layers)
    }

    /// What the feed-forward weights of a dense model's layers from `first` on take, in MiB: those kept on the card.
    fn ffn_on_card_mb(&self, m: &LocalModel, first: u32) -> u64 {
        self.ffn_of(m).map_or(0, |layers| layers.iter().skip(first as usize).sum::<u64>().div_ceil(router::MIB))
    }

    /// Whether a model is run with its experts in the computer's memory (K37), and why. Only a model made of experts
    /// can be; then as the person chose, or, left to Demido, when all of it would not fit on the card: what the
    /// runtime measured it takes there besides its context, or before that its file, and the memory kept free.
    fn experts_way(&self, m: &LocalModel, yours: &sampling::Yours) -> (bool, &'static str) {
        if self.header(m).and_then(|h| h.experts).is_none() {
            return (false, "It is not made of experts, so it runs one way.");
        }
        match yours.setup {
            // Its layers' feed-forward weights are not chosen for a model of experts (refused): it runs all on the card.
            Way::Card | Way::Ffn => (false, "You chose this."),
            Way::Experts => (true, "You chose this."),
            Way::Auto => {
                let facts = self.known.about(&m.id, self.identity(m));
                let Some(card) = facts.as_ref().and_then(|f| f.card_mb).or(self.computer().card_total_mb) else {
                    return (false, "There is no graphics card to keep the rest of it on.");
                };
                let takes = facts.and_then(|f| f.fixed_mb).unwrap_or(m.size.div_ceil(router::MIB));
                if takes + self.margin_mb() > card { (true, "All of it would not fit on the graphics card.") } else { (false, "It fits on the graphics card, where it is fastest.") }
            }
        }
    }

    /// The card's memory for the experts of a model run with them in the computer's memory, worked out from what it
    /// takes run that way at this context and what is free on the card (`free_mb`). 0 until it was measured that way:
    /// then it is fitted as it loads.
    fn cache_worked_out(&self, m: &LocalModel, context: u64, free_mb: Option<u64>) -> u64 {
        let facts = self.known.about(&m.id, self.identity(m));
        let (Some(free), Some(f)) = (free_mb, facts) else { return 0 };
        let (Some(fixed), Some(per)) = (f.experts_fixed_mb, f.experts_kv_per_token) else { return 0 };
        // The runtime's measure, less what a load showed it to overstate (K39): its working memory is measured larger
        // than it takes once loaded.
        let rest = (fixed + (per * context as f64 / router::MIB as f64).ceil() as u64).saturating_sub(f.experts_spare_mb.unwrap_or(0));
        setups::cache_for(free, self.margin_mb(), rest, f.experts_host_mb)
    }

    /// The runtime's presets: the context for every model, and each model's own (`--models-preset`). The
    /// runtime reads them when it starts, not after (tried: research note 19), so a change starts it again.
    fn write_presets(&self) -> Result<PathBuf> {
        let own = self.yours.contexts();
        let all_yours = self.yours.all();
        let models = self.on_disk();
        let mut given = Given::default();
        // Run with its experts in the computer's memory: their cache from what is free on the card now.
        let mut free = None;
        for m in &models {
            let yours = all_yours.get(&m.id).cloned().unwrap_or_default();
            let how = self.how(m, &yours).0;
            // Automatic: each model measured gets its own, worked out now and held while this runtime runs.
            let context = match own.iter().find(|(id, _)| *id == m.id) {
                Some((_, c)) => *c,
                None if self.automatic() => {
                    let c = self.worked_out(m, how);
                    given.contexts.insert(m.id.clone(), c);
                    c
                }
                None => self.context(),
            };
            match how {
                How::Experts => {
                    let free = *free.get_or_insert_with(|| (self.computer)().card_free_mb);
                    given.experts.insert(m.id.clone(), yours.expert_cache_mib.unwrap_or_else(|| self.cache_worked_out(m, context, free)));
                }
                How::Ffn => {
                    let free = *free.get_or_insert_with(|| (self.computer)().card_free_mb);
                    given.ffn.insert(m.id.clone(), self.ffn_worked_out(m, context, free));
                }
                How::Card => {}
            }
        }
        let path = self.write_given(&mut given)?;
        *self.given.lock().unwrap_or_else(|e| e.into_inner()) = Some(given);
        Ok(path)
    }

    /// Writes the presets for what each model is given: the context for every model, each model's own or worked out,
    /// and the settings of a model run with its experts in the computer's memory (K37).
    fn write_given(&self, given: &mut Given) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.work)?;
        let mut ini = format!("version = 1\n\n[*]\nc = {}\n", self.context());
        let mut sections: std::collections::BTreeMap<String, Vec<(&str, String)>> = Default::default();
        for (model, context) in self.yours.contexts().into_iter().chain(given.contexts.iter().filter(|(_, c)| **c != AUTO_UNMEASURED).map(|(id, c)| (id.clone(), *c))) {
            sections.entry(model).or_default().push(("c", context.to_string()));
        }
        let computer = self.computer();
        for (model, cache) in &given.experts {
            sections.entry(model.clone()).or_default().extend(setups::experts_keys(*cache, computer.cores, computer.threads));
        }
        for (model, layers) in &given.ffn {
            sections.entry(model.clone()).or_default().extend(setups::ffn_keys(*layers, computer.cores, computer.threads));
        }
        // A model in a folder of the person's (K38) is named by its file: the runtime reads only Demido's own folder.
        // Its vision part, when it has one, with it.
        for m in self.on_disk().into_iter().filter(|m| m.folder.is_some()) {
            let path = self.path_of(&m);
            let Some(first) = sampling::first_file(&path).filter(|f| !f.display().to_string().contains(['\n', '\r', ';'])) else { continue };
            let keys = sections.entry(m.id.clone()).or_default();
            keys.push(("model", first.display().to_string()));
            if path.is_dir()
                && let Some(vision) = vision_file_in(&path)
            {
                keys.push(("mmproj", vision.display().to_string()));
            }
        }
        for (model, keys) in sections {
            // A name that would break the file's sections is left at the context for every model, run all on the card.
            if model.contains([']', '[', '\n', '\r', ';', '=']) {
                given.contexts.insert(model.clone(), AUTO_UNMEASURED);
                given.experts.remove(&model);
                given.ffn.remove(&model);
                continue;
            }
            ini.push_str(&format!("\n[{model}]\n"));
            for (key, value) in keys {
                ini.push_str(&format!("{key} = {value}\n"));
            }
        }
        let path = self.work.join("presets.ini");
        crate::files::write(&path, ini)?;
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
        let restarted = live.is_some() && self.nothing_is_written();
        if restarted && let Some(stopping) = self.gone(&mut live, false) {
            let _ = stopping.await;
        }
        drop(live);
        self.events.append("model.context.changed", Some(id), json!({ "context": context, "in_effect": self.context_of(id), "runtime_restarted": restarted }))?;
        self.list().await?.models.into_iter().find(|x| x.id == id).ok_or_else(|| Error::NotFound(id.to_string()))
    }

    /// Sets how a model is run (K37): Demido decides, all of it on the card, or its experts in the computer's memory;
    /// and the card's memory for their cache, or (`None`) worked out as it loads. A model not loaded runs so at its next
    /// load, the runtime reading its settings again then; a loaded one is unloaded for it when it is answering nothing
    /// (it loads again when used), and else at its next load.
    pub async fn set_setup(&self, id: &str, setup: Way, cache_mib: Option<u64>) -> Result<LocalModel> {
        let m = self.on_disk_named(id)?;
        let made_of_experts = self.header(&m).and_then(|h| h.experts).is_some();
        if !made_of_experts && (setup == Way::Experts || cache_mib.is_some()) {
            return Err(Error::Invalid(format!("{id} is not made of experts: it runs all on the graphics card, or with the feed-forward weights of its first layers in the computer's memory.")));
        }
        if setup == Way::Ffn && made_of_experts {
            return Err(Error::Invalid(format!("{id} is made of experts: it keeps its experts in the computer's memory, not its layers' feed-forward weights.")));
        }
        if setup == Way::Ffn && self.ffn_of(&m).is_none() {
            return Err(Error::Invalid(format!("{id}'s file does not say what each of its layers takes, so it runs all on the graphics card.")));
        }
        if let Some(c) = cache_mib
            && let Some(card) = self.computer().card_total_mb.or_else(|| self.known.about(id, self.identity(&m)).and_then(|f| f.card_mb))
            && c > card
        {
            return Err(Error::Invalid(format!("The graphics card has {card} MiB; {c} MiB for the experts is more than all of it.")));
        }
        self.yours.set_setup(id, setup, cache_mib)?;
        {
            let live = self.live.lock().await;
            if let Some(l) = &*live
                && self.writing(id) == 0
                && l.router.models(false).await.is_ok_and(|all| all.iter().any(|x| x.id == id && x.state == "loaded"))
            {
                let _ = l.router.unload(id).await;
            }
        }
        self.events.append("model.setup.changed", Some(id), json!({ "setup": setup, "cache_mib": cache_mib }))?;
        // Unloading takes a moment; the list says what is so once it has.
        for _ in 0..50 {
            let m = self.list().await?.models.into_iter().find(|x| x.id == id).ok_or_else(|| Error::NotFound(id.to_string()))?;
            if m.state != "loaded" || self.answering(id).await > 0 {
                return Ok(m);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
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
        known::Identity::of(&self.path_of(m), m.size)
    }

    /// The runtime in use, by its id. Empty when none is installed.
    fn runtime_id(&self) -> String {
        self.runtimes.installed().into_iter().find(|r| r.version.is_some()).map(|r| r.id).unwrap_or_default()
    }

    fn status_with(&self, running: bool) -> EngineStatus {
        let runtime = self.runtimes.installed().into_iter().find(|r| r.version.is_some()).map(|r| format!("{} ({})", r.name, r.build));
        EngineStatus { running, runtime, context: self.context(), automatic: self.automatic(), margin_mb: self.margin_mb(), idle_unload_min: self.idle_unload().map(|d| d.as_secs() / 60) }
    }

    /// The folders models are found in (K38): Demido's own first, then the person's own (`models.folders`, one a
    /// line), each once, each a folder that is there now.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut all = vec![self.models_dir.clone()];
        let chosen = self.settings.value::<String>("models.folders").unwrap_or_default();
        for dir in std::env::split_paths(chosen.trim()).filter(|d| !d.as_os_str().is_empty()) {
            let same = |d: &PathBuf| d == &dir || std::fs::canonicalize(d).ok().is_some_and(|c| std::fs::canonicalize(&dir).ok().as_ref() == Some(&c));
            if dir.is_absolute() && dir.is_dir() && !all.iter().any(same) {
                all.push(dir);
            }
        }
        all
    }

    /// The name the downloader's note (`.sources.json`) knows a model by: its file's without `.gguf`, or its folder's.
    fn noted_as(m: &LocalModel) -> String {
        Path::new(&m.file)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
            .then(|| Path::new(&m.file).file_stem().map(|s| s.to_string_lossy().into_owned()))
            .flatten()
            .unwrap_or_else(|| m.file.clone())
    }

    /// The person's other folders of models were changed (K38): the runtime is started again when it is answering
    /// nothing, so that it reads them (else at its next start). Whether it was.
    pub async fn folders_changed(&self) -> bool {
        let mut live = self.live.lock().await;
        let restarted = live.is_some() && self.nothing_is_written();
        if restarted && let Some(stopping) = self.gone(&mut live, false) {
            let _ = stopping.await;
        }
        restarted
    }

    /// Where a model's file or folder is: in Demido's own models folder, or in the person's own it was found in.
    fn path_of(&self, m: &LocalModel) -> PathBuf {
        m.folder.as_ref().map(PathBuf::from).unwrap_or_else(|| self.models_dir.clone()).join(&m.file)
    }

    /// Every model in the models folders, as the folders show them: nothing is asked of the runtime. A model whose
    /// name one in an earlier folder has is named with its folder too.
    fn on_disk(&self) -> Vec<LocalModel> {
        let mut found: Vec<LocalModel> = Vec::new();
        for (i, dir) in self.folders().into_iter().enumerate() {
            let folder = (i > 0).then(|| dir.display().to_string());
            for mut m in self.on_disk_in(&dir) {
                if found.iter().any(|f| f.id == m.id) {
                    m.id = format!("{} ({})", m.id, dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                }
                m.folder = folder.clone();
                found.push(m);
            }
        }
        found.sort_by_key(|m| m.id.to_lowercase());
        found
    }

    /// The models in one folder.
    fn on_disk_in(&self, dir: &Path) -> Vec<LocalModel> {
        let is_model = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")) && p.is_file();
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let found: Vec<LocalModel> = entries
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
                    folder: None,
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
                    chooses: None,
                    copies: None,
                    sight: None,
                    vision_part: path.is_dir().then(|| vision_file_in(&path)).flatten().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())),
                    setup: SetupState::default(),
                })
            })
            .collect();
        found
    }

    /// The models on this computer and what each is doing. With the runtime running, it adds what the
    /// runtime knows (state, what each needs). It never starts the runtime: looking is free.
    pub async fn list(&self) -> Result<ModelList> {
        let mut models = self.on_disk();
        let live = self.live.lock().await;
        // How the runtime has each model: with its experts in the computer's memory, and their cache.
        let mut has: HashMap<String, (bool, Option<u64>, Option<u32>)> = HashMap::new();
        if let Some(live) = &*live
            && let Ok(known) = live.router.models(true).await
        {
            let idle = self.idle_unload();
            for m in &mut models {
                let Some(seen) = known.iter().find(|k| k.id == m.id) else { continue };
                m.state = seen.state.clone();
                m.context_length = seen.context_length;
                m.needs_mb = seen.needs_mb;
                has.insert(m.id.clone(), (seen.cpu_moe, seen.expert_cache_mib, seen.cpu_ffn));
                self.learn_seen(m, seen);
                if m.state == "loaded" {
                    let since = live.used.get(&m.id).map(|t| t.elapsed()).unwrap_or_default();
                    m.idle_for_s = Some(since.as_secs());
                    m.unloads_in_s = idle.map(|limit| limit.saturating_sub(since).as_secs());
                }
            }
        }
        let runtime = self.runtime_id();
        let all_yours = self.yours.all();
        let memory_mb = self.computer().memory_mb;
        for m in &mut models {
            // What it is loaded with room for: its own, or the one for every model.
            let context = self.context_of(&m.id);
            m.context = context;
            let yours = all_yours.get(&m.id).cloned().unwrap_or_default();
            m.own_context = yours.context.is_some();
            let file = self.identity(m);
            // How it runs (K37): as it is loaded, or as it will load.
            let (how, why) = self.how(m, &yours);
            let decided = how == How::Experts;
            let (now, cache, now_ffn) = has.get(&m.id).copied().unwrap_or((decided, None, None));
            let loaded = m.state != "unloaded";
            let in_memory = if loaded { now } else { decided };
            // Loaded otherwise than it is now set: the other way, or with another cache of the person's.
            let pending = loaded && (now != decided || (now && yours.expert_cache_mib.is_some_and(|own| own != cache.unwrap_or(0))) || now_ffn.is_some() != (how == How::Ffn));
            let given_ffn = self.given.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|g| g.ffn.get(&m.id).copied());
            m.setup = SetupState {
                chosen: yours.setup,
                experts_in_memory: in_memory,
                why: if pending { "It is loaded as it was set before, being used. It loads as it is set now when it loads again.".into() } else { why.into() },
                experts: self.header(m).and_then(|h| h.experts),
                cache_mib: if loaded && now {
                    cache.or(Some(0))
                } else if in_memory {
                    yours.expert_cache_mib
                } else {
                    None
                },
                own_cache: yours.expert_cache_mib.is_some(),
                experts_mb: None,
                memory_mb,
                ffn_layers: if loaded {
                    now_ffn
                } else if how == How::Ffn {
                    given_ffn
                } else {
                    None
                },
                ffn_in_memory: if loaded { now_ffn.is_some() } else { how == How::Ffn },
                layers: self.ffn_of(m).map(|l| l.len() as u32),
            };
            // What the runtime just said is written down: about the way the runtime has it.
            if m.context_length.is_some() || m.needs_mb.is_some() {
                // What it needs run with feed-forward weights in memory is not what it needs all on the card (K41).
                self.known.learn(&m.id, file, m.context_length, m.needs_mb.filter(|_| now_ffn.is_none()).map(|needs| (needs, context, runtime.as_str(), now)), None);
            }
            // What it did not say, because it is not running or has not measured yet, comes from what was kept.
            if let Some(facts) = self.known.about(&m.id, file) {
                m.setup.experts_mb = facts.experts_host_mb;
                m.context_length = m.context_length.or(facts.context_length);
                m.needs_mb = m.needs_mb.or(facts.needs_mb(context, &runtime, in_memory));
                m.loads_in_ms = facts.load_ms;
                m.tokens_per_second = facts.per_second;
                m.thinking = facts.thinking;
                m.takes = facts.takes;
                m.tried = facts.tried;
                m.chooses = facts.chooses;
                m.copies = facts.copies;
                m.sight = facts.sight;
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
        *live = Some(Live { router, used: HashMap::new(), empty_since: Some(Instant::now()), news });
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
        let seen = if seen.state == "unloaded" { self.fit_setup(&mut live, &on_disk, seen).await? } else { seen };
        if seen.state != "loaded" {
            // The runtime loads a model that cannot fit anyway, and it then fails or crawls. Say no first.
            // With its experts in the computer's memory, less what a load showed the runtime's measure to overstate (K39).
            let spare = if seen.cpu_moe { self.known.about(id, self.identity(&on_disk)).and_then(|f| f.experts_spare_mb).unwrap_or(0) } else { 0 };
            if let (Some(needs), Some(total)) = (seen.needs_mb.map(|n| n.saturating_sub(spare)), seen.device_total_mb)
                && needs + self.margin_mb() > total
            {
                // A model made of experts that is run all on the card could run with them in the computer's memory.
                // A dense one, with the feed-forward weights of its first layers there (K41).
                let instead = if !seen.cpu_moe && self.header(&on_disk).and_then(|h| h.experts).is_some() {
                    " It is made of experts: kept in the computer's memory, the rest fits (its page in Models, How it runs)."
                } else if seen.cpu_ffn.is_none() && self.ffn_of(&on_disk).is_some() {
                    " With part of each of its first layers in the computer's memory, the rest fits (its page in Models, How it runs: Part in memory)."
                } else {
                    ""
                };
                return Err(Error::Invalid(format!(
                    "\"{id}\" needs {needs} MiB on the graphics card at a context of {}. The card has {total} MiB, and {} MiB are kept free. It cannot fit. A smaller context, a smaller version of the model, or less memory kept free would make room.{instead}",
                    self.context_of(id),
                    self.margin_mb()
                )));
            }
            // What the card had free before, to see what the load really took (K39).
            let free_before = (self.computer)().card_free_mb;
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
            self.fit_spare(id, &on_disk, free_before);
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

    /// After a model with its experts in the computer's memory has loaded (K39): what the card still has free beyond
    /// the margin is what the runtime's measure overstated, added to what was found before and kept, so that its next
    /// cache fills it. Only when the load visibly took memory, and never past what the measure was.
    fn fit_spare(&self, id: &str, m: &LocalModel, free_before: Option<u64>) {
        self.fit_spare_at(id, m, free_before, (self.computer)().card_free_mb);
    }

    /// The same, with the card's free memory after as read. For a test, by the model's name.
    #[cfg(test)]
    pub(crate) fn fit_spare_with(&self, id: &str, before: Option<u64>, after: Option<u64>) {
        let m = self.on_disk_named(id).expect("a model of the test");
        self.fit_spare_at(id, &m, before, after);
    }

    fn fit_spare_at(&self, id: &str, m: &LocalModel, free_before: Option<u64>, free_after: Option<u64>) {
        let cache = self.given.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|g| g.experts.get(id).copied());
        let (Some(cache), Some(before), Some(after)) = (cache, free_before, free_after) else { return };
        if after >= before {
            return;
        }
        let file = self.identity(m);
        let Some(facts) = self.known.about(id, file) else { return };
        let Some(fixed) = facts.experts_fixed_mb else { return };
        // A cache that holds all its experts already leaves the card free for that reason: nothing was overstated.
        if facts.experts_host_mb.is_none_or(|host| cache + setups::CACHE_STEP >= host) {
            return;
        }
        let spare = after.saturating_sub(self.margin_mb());
        // Less than this is the card's own coming and going.
        if spare < 256 {
            return;
        }
        let total = (facts.experts_spare_mb.unwrap_or(0) + spare).min(fixed);
        self.known.learn_experts_spare(id, file, total);
        let _ = self.events.append("model.experts.spare", Some(id), json!({ "free_after_mb": after, "spare_mb": spare, "kept_mb": total }));
    }

    /// Writes down what the runtime measured a model to take: run all on the card, or with its experts in the
    /// computer's memory (K37), each apart.
    fn learn_seen(&self, m: &LocalModel, seen: &router::Seen) {
        if seen.cpu_moe {
            // Its experts' cache is counted in its context: what a token takes is what is left of that.
            let cache = seen.expert_cache_mib.unwrap_or(0) as f64 * router::MIB as f64;
            let per = seen.kv_per_token.zip(seen.n_ctx).map(|(per, n)| per - cache / n as f64).filter(|p| *p > 0.0);
            self.known.learn_experts_memory(&m.id, self.identity(m), per, seen.fixed_mb, seen.host_mb, seen.device_total_mb);
        } else if let Some(first) = seen.cpu_ffn {
            // What it takes with all its feed-forward weights in the computer's memory: the measure less those on the card.
            let on_card = self.ffn_on_card_mb(m, first);
            self.known.learn_ffn_memory(&m.id, self.identity(m), seen.kv_per_token, seen.fixed_mb.map(|f| f.saturating_sub(on_card)), seen.device_total_mb);
        } else {
            self.known.learn_memory(&m.id, self.identity(m), seen.kv_per_token, seen.fixed_mb, seen.device_total_mb);
        }
    }

    /// Before a model loads, makes its presets match how it should run now (K37): with its experts in the computer's
    /// memory or not (as the person chose since the runtime started, or as what was measured since says), and their
    /// cache fitted to what is free on the card now, which is only known as it loads. The runtime reads its presets
    /// again when it is asked to look again (llama.cpp b12977, seen 2026-12-09); one that does not is started again
    /// for it when nothing else is loaded. Called with the lock held, for a model that is not loaded.
    async fn fit_setup(&self, live: &mut Option<Live>, m: &LocalModel, mut seen: router::Seen) -> Result<router::Seen> {
        let id = m.id.as_str();
        let yours = self.yours.of(id);
        // Turned to the other way, fitted, then fitted again at the context worked out for that way.
        for _ in 0..4 {
            // Just started, the runtime is still measuring it, or measuring the others first: what is free and what it
            // takes are known in a moment. A model it cannot measure ends "failed", which is not waited for.
            let started = Instant::now();
            while (seen.measuring || seen.unmeasured) && started.elapsed() < Duration::from_secs(30) {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let Some(l) = live.as_ref() else { break };
                match l.router.models(false).await?.into_iter().find(|x| x.id == id) {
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
            if close {
                break;
            }
            let mut given = self.given.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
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
            let Some(l) = live.as_ref() else { break };
            let mut fresh = None;
            if self.rereads_presets.load(std::sync::atomic::Ordering::Relaxed) {
                l.router.models(true).await?;
                // Its command line changes at once when it reads them again; measuring it takes a moment more.
                let started = Instant::now();
                let mut taken = false;
                while started.elapsed() < Duration::from_secs(if taken { 30 } else { 3 }) {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    let Some(s) = l.router.models(false).await?.into_iter().find(|x| x.id == id) else { continue };
                    taken = s.cpu_moe.then(|| s.expert_cache_mib.unwrap_or(0)) == cache && s.cpu_ffn == ffn;
                    if taken && s.measured && s.needs_mb.is_some() {
                        fresh = Some(s);
                        break;
                    }
                }
                if !taken {
                    self.rereads_presets.store(false, std::sync::atomic::Ordering::Relaxed);
                }
            }
            match fresh {
                Some(s) => seen = s,
                // A runtime that reads its presets only when it starts: started again, if that unloads nothing.
                None if l.router.models(false).await?.iter().all(|x| x.state == "unloaded") && self.nothing_is_written() => {
                    if let Some(stopping) = self.gone(live, false) {
                        let _ = stopping.await;
                    }
                    self.ensure(live).await?;
                    let l = live.as_ref().expect("just started");
                    let Some(s) = l.router.models(true).await?.into_iter().find(|x| x.id == id) else { break };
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
        // A folder of the person's (K38) may be another program's too: Demido deletes only from its own.
        if let Some(folder) = &m.folder {
            return Err(Error::Invalid(format!("{id} is in a folder of yours ({folder}), which Demido only reads models from: delete it there.")));
        }
        if self.writing(id) > 0 {
            return Err(Error::Busy(format!("{id} is writing an answer. Stop it first, then delete it.")));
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
            let _ = crate::files::write(&sources_path, serde_json::to_vec_pretty(&sources)?);
        }
        let _ = self.yours.forget(id);
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.events.append("model.deleted", Some(id), json!({ "file": m.file, "size": m.size }))?;
        Ok(m)
    }

    /// How many answers a model is writing right now.
    fn writing(&self, id: &str) -> usize {
        self.answering.lock().unwrap_or_else(|e| e.into_inner()).get(id).copied().unwrap_or(0)
    }

    fn nothing_is_written(&self) -> bool {
        self.answering.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    /// Whether a model is loaded now, as the runtime says. One that is counts as used from this moment, so that it is
    /// still there when it is asked. Starts nothing.
    pub async fn is_loaded(&self, id: &str) -> bool {
        let mut live = self.live.lock().await;
        let Some(l) = live.as_mut() else { return false };
        let loaded = l.router.models(false).await.is_ok_and(|all| all.iter().any(|m| m.id == id && m.state == "loaded"));
        if loaded {
            l.used.insert(id.to_string(), Instant::now());
        }
        loaded
    }

    /// Whether a model's file is on this computer.
    pub fn is_here(&self, id: &str) -> bool {
        self.on_disk().iter().any(|m| m.id == id)
    }

    /// Asks a loaded model and passes its answer on piece by piece as it is written.
    ///
    /// `body` is the request as the runtime takes it (`model`, `messages` and the rest). The model must be
    /// loaded already: this never loads one, so that nothing loads unless someone asked for it by name.
    /// Setting `stop` ends the answer early; what was written until then is returned.
    pub async fn answer(&self, model: &str, body: Value, stop: &std::sync::atomic::AtomicBool, heard: &mut (dyn FnMut(Piece) + Send)) -> Result<Answer> {
        // Another model that is loading holds this, for as long as it takes.
        let Some(mut live) = unless_stopped(stop, self.live.lock()).await else {
            return Ok(Answer { stopped: true, ..Answer::default() });
        };
        let Some(l) = live.as_mut() else {
            return Err(Error::Invalid(format!("\"{model}\" is not loaded: nothing is.")));
        };
        let writing = Writing::of(&self.answering, model);
        l.used.insert(model.to_string(), Instant::now());
        l.empty_since = None;
        let (address, key) = (l.router.address(), l.router.key());
        // The lock is not held while the model writes: looking at the list, or loading another model, must not wait for it.
        drop(live);
        let outcome = router::stream_answer(&address, &key, body, stop, heard).await;
        drop(writing);
        // Not waited for: another model that is loading would hold up the end of this answer. That it was used while it
        // wrote is noticed every few seconds all the same (`look_after`).
        if let Ok(mut live) = self.live.try_lock()
            && let Some(l) = live.as_mut()
        {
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
            if self.writing(&m.id) > 0 {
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

/// An answer a model is writing, counted for as long as this is held: however the answer ends, and also when whoever
/// waited for it is gone.
struct Writing {
    all: Arc<std::sync::Mutex<HashMap<String, usize>>>,
    model: String,
}

impl Writing {
    fn of(all: &Arc<std::sync::Mutex<HashMap<String, usize>>>, model: &str) -> Self {
        *all.lock().unwrap_or_else(|e| e.into_inner()).entry(model.to_string()).or_default() += 1;
        Self { all: all.clone(), model: model.to_string() }
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = all.get_mut(&self.model) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.model);
            }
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
