//! Vaults (DECISIONS I9, I10; research note 46): the places whose Markdown Demido reads as Obsidian's, and the
//! watching of every place on disk.
//!
//! A vault's index is read the first time it is asked for and kept, and each file that changes on disk is read again
//! by itself: the vault and the Obsidian vault it is kept in step with are watched whole (`notify`, through
//! `notify-debouncer-full`). A folder of Files is watched only where the window looks: each folder it lists, for a
//! minute after it last did, so that a place as large as a home folder costs one watch for each folder open.
//! Changes are told to the windows as they happen (`place.changed`, kept nowhere) and, for a vault kept in step, copied
//! across.

pub mod index;
pub mod markdown;
pub mod sync;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};
use serde_json::json;
use tokio::sync::mpsc;

use crate::events::EventLog;
use crate::places::{Place, Places};
use crate::{Error, Result};

pub use index::Index;

/// How long a folder the window listed stays watched after it last listed it.
const LOOKED_AT_FOR: Duration = Duration::from_secs(60);
/// How long changes are gathered before they are told: a program writing many files is one piece of news.
const GATHERED_FOR: Duration = Duration::from_millis(400);

type Watcher = Debouncer<RecommendedWatcher, RecommendedCache>;

/// What a watcher saw: whose (`place:` or `step:` and a place's id, or `look:` and a folder), and the paths.
type Seen = (String, Vec<PathBuf>);

pub struct Vaults {
    places: Arc<Places>,
    events: Arc<EventLog>,
    /// Where files deleted in a place are kept (`<deleted>/place-<id>`).
    deleted_in: PathBuf,
    indexes: Mutex<HashMap<String, Arc<RwLock<Index>>>>,
    /// The vaults watched whole, and the Obsidian vaults they are kept in step with: by `place:` or `step:` and id.
    whole: Mutex<HashMap<String, Watcher>>,
    /// The folders the window looks at, each with when it last listed it.
    looked: Mutex<HashMap<PathBuf, (Watcher, Instant)>>,
    /// One pass at a time for each vault kept in step, and each file's version remembered.
    stepping: Mutex<HashMap<String, Arc<Mutex<sync::Versions>>>>,
    seen: mpsc::UnboundedSender<Seen>,
    heard: Mutex<Option<mpsc::UnboundedReceiver<Seen>>>,
}

impl Vaults {
    pub fn new(places: Arc<Places>, events: Arc<EventLog>, deleted_in: PathBuf) -> Self {
        let (seen, heard) = mpsc::unbounded_channel();
        Self { places, events, deleted_in, indexes: Mutex::default(), whole: Mutex::default(), looked: Mutex::default(), stepping: Mutex::default(), seen, heard: Mutex::new(Some(heard)) }
    }

    pub fn places(&self) -> &Arc<Places> {
        &self.places
    }

    /// Where the files deleted in a place are kept.
    pub fn kept_in(&self, place: &str) -> PathBuf {
        self.deleted_in.join(format!("place-{}", place.replace([':', '/', '\\'], "-")))
    }

    fn watcher(&self, key: String) -> Result<Watcher> {
        let seen = self.seen.clone();
        new_debouncer(GATHERED_FOR, None, move |result: DebounceEventResult| {
            if let Ok(events) = result {
                let paths: Vec<PathBuf> = events.into_iter().flat_map(|e| e.event.paths.clone()).collect();
                if !paths.is_empty() {
                    let _ = seen.send((key.clone(), paths));
                }
            }
        })
        .map_err(|e| Error::Other(format!("Changes on disk cannot be followed here: {e}")))
    }

    /// Watches a vault whole, and the Obsidian vault it is kept in step with. Again for a place watched already: its
    /// watchers are made anew (a vault newly kept in step).
    pub fn watch(&self, place: &Place) {
        let mut whole = self.whole.lock().unwrap_or_else(|e| e.into_inner());
        whole.remove(&format!("place:{}", place.id));
        whole.remove(&format!("step:{}", place.id));
        if place.kind != "vault" || place.missing {
            return;
        }
        let mut add = |key: String, path: &str| match self.watcher(key.clone()) {
            Ok(mut w) => match w.watch(path, RecursiveMode::Recursive) {
                Ok(()) => {
                    whole.insert(key, w);
                }
                Err(e) => tracing::warn!("Changes in {path} are not followed: {e}"),
            },
            Err(e) => tracing::warn!("{e}"),
        };
        add(format!("place:{}", place.id), &place.path);
        if let Some(there) = &place.keep_in_step {
            add(format!("step:{}", place.id), there);
        }
    }

    /// Stops watching a place (forgotten).
    pub fn unwatch(&self, id: &str) {
        let mut whole = self.whole.lock().unwrap_or_else(|e| e.into_inner());
        whole.remove(&format!("place:{id}"));
        whole.remove(&format!("step:{id}"));
        self.indexes.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    }

    /// Watches every vault, as the server starts.
    pub fn watch_all(&self) -> Result<()> {
        for place in self.places.list()? {
            self.watch(&place);
        }
        Ok(())
    }

    /// A folder the window lists: watched (by itself, not what is inside its folders) for a minute after.
    pub fn looked_at(&self, dir: &Path) {
        let Ok(dir) = dir.canonicalize() else { return };
        let mut looked = self.looked.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        looked.retain(|_, (_, at)| now.duration_since(*at) < LOOKED_AT_FOR);
        if let Some((_, at)) = looked.get_mut(&dir) {
            *at = now;
            return;
        }
        if let Ok(mut w) = self.watcher(format!("look:{}", dir.display()))
            && w.watch(&dir, RecursiveMode::NonRecursive).is_ok()
        {
            looked.insert(dir, (w, now));
        }
    }

    /// A vault's index: read the first time it is asked for (on a thread that may wait), then kept up to date.
    pub fn index(&self, place: &Place) -> Result<Arc<RwLock<Index>>> {
        if place.kind != "vault" {
            return Err(Error::Invalid(format!("\"{}\" is a folder, not a vault: its notes are not read.", place.name)));
        }
        if place.missing {
            return Err(Error::NotFound(format!("The vault \"{}\" is not there now ({}).", place.name, place.path)));
        }
        if let Some(index) = self.indexes.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id) {
            return Ok(index.clone());
        }
        let index = Arc::new(RwLock::new(Index::build(Path::new(&place.path))));
        self.indexes.lock().unwrap_or_else(|e| e.into_inner()).entry(place.id.clone()).or_insert(index.clone());
        Ok(index)
    }

    /// Reads files of a vault again, now: after Demido itself wrote them (a save, a rename).
    pub fn refresh(&self, place: &str, paths: &[String]) {
        if let Some(index) = self.indexes.lock().unwrap_or_else(|e| e.into_inner()).get(place).cloned() {
            let mut index = index.write().unwrap_or_else(|e| e.into_inner());
            for p in paths {
                index.refresh(p);
            }
        }
    }

    fn versions_of(&self, place: &str) -> Arc<Mutex<sync::Versions>> {
        self.stepping.lock().unwrap_or_else(|e| e.into_inner()).entry(place.to_string()).or_default().clone()
    }

    /// One pass of keeping a vault in step (`only`: those paths, or every file). Told to the windows, and a conflict
    /// kept in the log, so that the person learns of it.
    pub fn step(&self, place: &Place, only: Option<&[String]>) -> Result<sync::Stepped> {
        let Some(there) = &place.keep_in_step else { return Ok(sync::Stepped::default()) };
        let versions = self.versions_of(&place.id);
        let mut versions = versions.lock().unwrap_or_else(|e| e.into_inner());
        let done = sync::step(self.places.db(), &place.id, Path::new(&place.path), Path::new(there), only, &self.kept_in(&place.id), &mut versions)?;
        if !done.is_empty() {
            let changed: Vec<String> = done.came.iter().chain(&done.deleted_here).chain(&done.conflicts).cloned().collect();
            self.refresh(&place.id, &changed);
            self.events.tell("place.changed", Some(&place.id), json!({ "paths": changed, "stepped": done }));
            if !done.conflicts.is_empty() {
                let _ = self.events.append("vault.conflict", Some(&place.id), json!({ "vault": place.name, "kept": done.conflicts }));
            }
        }
        Ok(done)
    }

    /// Remembers a vault just imported as in step with where it came from: every file the same on both sides.
    pub fn stepped_already(&self, place: &Place) -> Result<()> {
        let versions = self.versions_of(&place.id);
        let mut versions = versions.lock().unwrap_or_else(|e| e.into_inner());
        sync::remember_all(self.places.db(), &place.id, Path::new(&place.path), &mut versions)
    }

    /// Follows what the watchers see, as long as the server runs: each vault's index read again where it changed,
    /// the windows told, and a vault kept in step stepped.
    pub async fn follow(self: Arc<Self>) {
        let Some(mut heard) = self.heard.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        while let Some((key, paths)) = heard.recv().await {
            // What came close together is one piece of news for each watcher.
            let mut all: HashMap<String, Vec<PathBuf>> = HashMap::from([(key, paths)]);
            while let Ok((k, p)) = heard.try_recv() {
                all.entry(k).or_default().extend(p);
            }
            for (key, paths) in all {
                let me = self.clone();
                let _ = tokio::task::spawn_blocking(move || me.seen(&key, paths)).await;
            }
        }
    }

    fn seen(&self, key: &str, paths: Vec<PathBuf>) {
        let (kind, id) = key.split_once(':').unwrap_or((key, ""));
        match kind {
            "look" => {
                // A folder of Files: which places it is in is the window's to know; it is told the folder's path.
                let mut dirs: Vec<String> = paths.iter().filter_map(|p| p.parent().map(|d| d.display().to_string())).collect();
                dirs.sort();
                dirs.dedup();
                self.events.tell("folder.changed", None, json!({ "folders": dirs }));
            }
            "place" | "step" => {
                let Ok(place) = self.places.get(id) else { return };
                let root = if kind == "place" { PathBuf::from(&place.path) } else { place.keep_in_step.as_deref().map(PathBuf::from).unwrap_or_default() };
                let root = root.canonicalize().unwrap_or(root);
                let mut rel: Vec<String> = paths
                    .iter()
                    .filter_map(|p| p.strip_prefix(&root).ok())
                    .map(|p| p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
                    .filter(|p| !p.is_empty())
                    .collect();
                rel.sort();
                rel.dedup();
                if rel.is_empty() {
                    return;
                }
                let theirs = rel.iter().any(|p| p.starts_with(".obsidian/"));
                let rel: Vec<String> = rel.into_iter().filter(|p| !p.split('/').any(|part| part.starts_with('.'))).collect();
                if kind == "place" {
                    if theirs && let Some(index) = self.indexes.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id).cloned() {
                        index.write().unwrap_or_else(|e| e.into_inner()).settings_changed();
                    }
                    if rel.is_empty() {
                        return;
                    }
                    self.refresh(&place.id, &rel);
                    self.events.tell("place.changed", Some(&place.id), json!({ "paths": rel }));
                }
                if place.keep_in_step.is_some()
                    && !rel.is_empty()
                    && let Err(e) = self.step(&place, Some(&rel))
                {
                    tracing::warn!("The vault \"{}\" could not be kept in step: {e}", place.name);
                }
            }
            _ => {}
        }
    }
}
