//! Vaults (DECISIONS I9, I10; research note 46): the places whose Markdown Demido reads as Obsidian's, and the
//! watching of every place on disk.
//!
//! A vault's index is read the first time it is asked for and kept, and each file that changes on disk is read again
//! by itself: the vault and the Obsidian vault it is kept in step with are watched whole (`notify`, through
//! `notify-debouncer-full`). A folder of Files is watched only where the window looks: each folder it lists, for a
//! minute after it last did, so that a place as large as a home folder costs one watch for each folder open.
//! Changes are told to the windows as they happen (`place.changed`, kept nowhere) and, for a vault kept in step, copied
//! across.

pub mod canvas;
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
use crate::folder::lists::Lists;
use crate::folder::named;
use crate::folder::undo::Journal;
use crate::folder::work::{Going, Works};
use crate::places::{Place, Places};
use crate::{Error, Result};

pub use index::Index;

/// How long a folder the window listed stays watched after it last listed it.
const LOOKED_AT_FOR: Duration = Duration::from_secs(60);
/// How often the folders of vaults kept in step are looked for: a disk that goes or comes back says nothing itself.
const LOOKED_FOR_EVERY: Duration = Duration::from_secs(30);
/// How long changes are gathered before they are told: a program writing many files is one piece of news.
const GATHERED_FOR: Duration = Duration::from_millis(400);

type Watcher = Debouncer<RecommendedWatcher, RecommendedCache>;

/// A folder as it was when it was last watched: which it is, and through which attaching of its disk it is seen.
type Seat = (sync::Identity, Option<u64>);

/// What a watcher saw: whose (`place:` or `step:` and a place's id, or `look:` and a folder), and the paths.
type Seen = (String, Vec<PathBuf>);

pub struct Vaults {
    places: Arc<Places>,
    events: Arc<EventLog>,
    /// Where files deleted in a place are kept (`<deleted>/place-<id>`).
    deleted_in: PathBuf,
    indexes: Mutex<HashMap<String, Arc<RwLock<Index>>>>,
    /// Held while a vault is read for the first time: whoever asks for it meanwhile waits, and does not read it too.
    building: Mutex<()>,
    /// The vaults watched whole, and the Obsidian vaults they are kept in step with: by `place:` or `step:` and id.
    whole: Mutex<HashMap<String, Watcher>>,
    /// The folders the window looks at, each with when it last listed it.
    looked: Mutex<HashMap<PathBuf, (Watcher, Instant)>>,
    /// One pass at a time for each vault kept in step, and what is kept in mind of it from one to the next.
    stepping: Mutex<HashMap<String, Arc<Mutex<sync::Memory>>>>,
    /// How keeping each vault in step stands, as the windows are told.
    stands: Mutex<HashMap<String, sync::InStep>>,
    /// The two folders of each vault kept in step as they were when they were last watched: another in the place of
    /// one (its disk came back) is not the one watched.
    watched: Mutex<HashMap<String, [Option<Seat>; 2]>>,
    seen: mpsc::UnboundedSender<Seen>,
    heard: Mutex<Option<mpsc::UnboundedReceiver<Seen>>>,
    /// Work on files that is under way, what of it can be undone, and the large folders a window is reading.
    works: Arc<Works>,
    journal: Journal,
    lists: Lists,
}

impl Vaults {
    pub fn new(places: Arc<Places>, events: Arc<EventLog>, deleted_in: PathBuf) -> Self {
        let (seen, heard) = mpsc::unbounded_channel();
        Self {
            places,
            events,
            deleted_in,
            indexes: Mutex::default(),
            building: Mutex::default(),
            whole: Mutex::default(),
            looked: Mutex::default(),
            stepping: Mutex::default(),
            stands: Mutex::default(),
            watched: Mutex::default(),
            seen,
            heard: Mutex::new(Some(heard)),
            works: Arc::default(),
            journal: Journal::default(),
            lists: Lists::default(),
        }
    }

    pub fn places(&self) -> &Arc<Places> {
        &self.places
    }

    /// Work on files that is under way.
    pub fn works(&self) -> &Arc<Works> {
        &self.works
    }

    /// What was done with files, to be undone.
    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    /// The large folders that are being read page by page.
    pub fn lists(&self) -> &Lists {
        &self.lists
    }

    /// Where the files deleted in a place are kept. A session's folder has one place for them, whichever window they were
    /// deleted in.
    pub fn kept_in(&self, place: &str) -> PathBuf {
        if let Some(session) = place.strip_prefix("session:") {
            let kept_in = self.deleted_in.join(session.replace(['/', '\\', '.'], "-"));
            // Files kept them apart from the session's own window once: they come together.
            let apart = self.deleted_in.join(format!("place-session-{session}"));
            if let Ok(all) = std::fs::read_dir(&apart) {
                let _ = std::fs::create_dir_all(&kept_in);
                for one in all.filter_map(|e| e.ok()) {
                    let _ = std::fs::rename(one.path(), kept_in.join(one.file_name()));
                }
                let _ = std::fs::remove_dir(&apart);
            }
            return kept_in;
        }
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
        if place.keep_in_step.is_some() {
            self.watched.lock().unwrap_or_else(|e| e.into_inner()).insert(place.id.clone(), folders_of(place));
        }
        if place.kind != "vault" || place.missing {
            return;
        }
        let mut add = |key: String, path: &str| match self.watcher(key.clone()) {
            Ok(mut w) => match w.watch(path, RecursiveMode::Recursive) {
                Ok(()) => {
                    whole.insert(key, w);
                }
                Err(e) => tracing::warn!("Changes in {key} are not followed: {:?}", e.kind),
            },
            Err(e) => tracing::warn!("{e}"),
        };
        add(format!("place:{}", place.id), &place.path);
        if let Some(there) = place.keep_in_step.as_deref().filter(|there| Path::new(there).is_dir()) {
            add(format!("step:{}", place.id), there);
        }
    }

    /// Watches a vault kept in step anew when one of its folders is another than the one watched: its disk was taken out,
    /// or is back. A watcher stays with the folder it was given. Not every system tells a disk that is back from the one
    /// that was there: while a pass is held for a folder that is away, its watchers are made anew each time.
    fn watch_anew(&self, place: &Place) -> bool {
        let now = folders_of(place);
        let moved = self.watched.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id).is_some_and(|then| *then != now);
        let away = self.stands.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id).and_then(|s| s.held.as_ref()).is_some_and(|h| h.why != "many");
        if moved || away {
            self.watch(place);
        }
        moved
    }

    /// Stops watching a place (forgotten).
    pub fn unwatch(&self, id: &str) {
        let mut whole = self.whole.lock().unwrap_or_else(|e| e.into_inner());
        whole.remove(&format!("place:{id}"));
        whole.remove(&format!("step:{id}"));
        self.indexes.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.stepping.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.stands.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.watched.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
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
        let there = || self.indexes.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id).cloned();
        if let Some(index) = there() {
            return Ok(index);
        }
        let _one = self.building.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = there() {
            return Ok(index);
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

    fn memory_of(&self, place: &str) -> Arc<Mutex<sync::Memory>> {
        self.stepping.lock().unwrap_or_else(|e| e.into_inner()).entry(place.to_string()).or_default().clone()
    }

    /// A place with how keeping it in step stands, as the windows are given it.
    pub fn with_step(&self, place: Place) -> Place {
        let in_step = place.keep_in_step.as_ref().and_then(|_| self.stands.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id).cloned());
        Place { in_step, ..place }
    }

    /// Keeps a vault in step with another folder, or (`None`) stops: never in the middle of a pass. What was kept in
    /// mind of the folder before does not count for the new one.
    pub fn keep_in_step(&self, id: &str, with: Option<&str>) -> Result<Place> {
        let memory = self.memory_of(id);
        let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        let before = self.places.get(id)?.keep_in_step;
        let place = self.places.keep_in_step(id, with)?;
        if place.keep_in_step != before {
            *memory = sync::Memory::default();
            self.stands.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        }
        Ok(place)
    }

    /// One pass of keeping a vault in step (`only`: those paths, or every file; `go_on`: the person's yes to what a
    /// pass before was held for). Told to the windows, and a conflict or a pass that is held kept in the log, so that
    /// the person learns of it.
    pub fn step(&self, place: &Place, only: Option<&[String]>, go_on: Option<&str>) -> Result<sync::Stepped> {
        let memory = self.memory_of(&place.id);
        let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        // As it is now: it may have been pointed at another folder, or forgotten, since this pass was wanted.
        let place = &self.places.get(&place.id)?;
        let Some(there) = &place.keep_in_step else { return Ok(sync::Stepped::default()) };
        // Before anything is looked at, so that what changes from now on is heard.
        self.watch_anew(place);
        let pass = sync::Pass { db: self.places.db(), place: &place.id, here: Path::new(&place.path), there: Path::new(there), kept_in: &self.kept_in(&place.id) };
        let done = pass.run(only, go_on, &mut memory)?;
        self.note(place, &done, only);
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

    /// Notes how keeping a vault in step stands after a pass, and tells the windows when that changed.
    fn note(&self, place: &Place, done: &sync::Stepped, only: Option<&[String]>) {
        let mut all = self.stands.lock().unwrap_or_else(|e| e.into_inner());
        let before = all.get(&place.id).cloned().unwrap_or_default();
        // A pass over a few files knows nothing new of the others that were left.
        let about = |path: &str| only.is_some_and(|only| only.iter().any(|p| path == p || path.strip_prefix(p.as_str()).is_some_and(|rest| rest.starts_with('/'))));
        let kept: Vec<sync::Left> = if done.whole { Vec::new() } else { before.left.iter().filter(|l| !about(&l.path)).cloned().collect() };
        let mut left = done.left.clone();
        left.extend(kept.into_iter().filter(|k| !done.left.iter().any(|l| l.path == k.path)));
        let left_in_all = left.len();
        left.truncate(50);
        // Before the first file is looked at, nothing is known of any.
        let (left, left_in_all) = if done.held.is_some() && left.is_empty() { (before.left.clone(), before.left_in_all) } else { (left, left_in_all) };
        let now = sync::InStep { held: done.held.clone(), left, left_in_all, at: crate::now_ms() };
        all.insert(place.id.clone(), now.clone());
        drop(all);
        if (&now.held, &now.left) != (&before.held, &before.left) {
            self.events.tell("vault.step", Some(&place.id), json!({ "vault": place.name, "in_step": now }));
        }
        if let Some(held) = now.held
            && before.held.as_ref().is_none_or(|b| (&b.why, &b.side) != (&held.why, &held.side))
        {
            // Without its name and the folders it is in, which `held.message` has: the log is sent along (F45).
            tracing::warn!("The vault {} is not kept in step now: {} ({})", place.id, held.why, held.side);
            let _ = self.events.append("vault.held", Some(&place.id), json!({ "vault": place.name, "why": held.why, "side": held.side, "message": held.message, "can_go_on": held.go_on.is_some() }));
        }
    }

    /// Looks whether the folders of the vaults kept in step are where they were. A disk that is taken out, or comes
    /// back, is not told by the watchers, which stay with the folder they were given.
    fn look_for_folders(&self) {
        for place in self.places.list().unwrap_or_default() {
            let Some(there) = &place.keep_in_step else { continue };
            let moved = self.watch_anew(&place);
            let held = self.stands.lock().unwrap_or_else(|e| e.into_inner()).get(&place.id).and_then(|s| s.held.clone());
            let back = held.is_some_and(|h| match h.why.as_str() {
                "missing" | "unreadable" => folders_of(&place).iter().all(Option::is_some),
                "empty" => !sync::is_bare(Path::new(if h.side == "here" { &place.path } else { there })).unwrap_or(true),
                _ => false,
            });
            if (moved || back)
                && let Err(e) = self.step(&place, None, None)
            {
                tracing::warn!("The vault {} could not be kept in step: {e}", place.id);
            }
        }
    }

    /// Renames or moves a file or a folder within a place. In a vault the links to it are made to lead to its new place,
    /// unless they are to be left (`update_links`; none: as Obsidian's settings say). The rename stands whatever becomes
    /// of the links: a note that cannot be written is said, and the others are still done.
    pub fn rename(&self, place: &Place, from: &str, to: &str, update_links: Option<bool>) -> Result<Renamed> {
        self.rename_with(place, from, to, update_links, &Going::unseen())
    }

    /// The same, told of as it goes: a folder in a place may be another disk.
    pub(crate) fn rename_with(&self, place: &Place, from: &str, to: &str, update_links: Option<bool>, going: &Going) -> Result<Renamed> {
        let root = Path::new(&place.path);
        let index = if place.kind == "vault" { Some(self.index(place)?) } else { None };
        let plan = index.as_ref().map(|index| {
            let mut i = index.write().unwrap_or_else(|e| e.into_inner());
            i.catch_up();
            let moves = i.moves_of(from, to);
            let canvases = plan_canvases(root, &i, &moves);
            (i.plan_moves(&moves), moves, canvases)
        });
        let mut done = Renamed { entry: crate::folder::across(root, from, root, to, false, going)?, updated: 0, left: 0, failed: Vec::new() };
        self.refresh(&place.id, &[from.to_string(), to.to_string()]);
        let (Some(index), Some((plan, moves, canvases))) = (index, plan) else { return Ok(done) };
        let update = update_links.unwrap_or_else(|| index.read().unwrap_or_else(|e| e.into_inner()).settings.update_links);
        let moves: HashMap<&str, &str> = moves.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let notes = plan.into_iter().map(|(note, wants)| (relink(root, &note, &wants, &index, update), note));
        let canvases = canvases.into_iter().map(|(canvas, wants)| (relink_canvas(root, &canvas, &moves, &wants, &index, update), canvas));
        for (relinked, note) in notes.chain(canvases) {
            match relinked {
                Ok(linked) if !update => done.left += linked.links + linked.refused,
                Ok(linked) => {
                    done.updated += linked.links;
                    if linked.refused > 0 {
                        done.failed.push(sync::Left { path: note.clone(), why: "the new name cannot be written in some of its links".into() });
                    }
                    if linked.links > 0 {
                        self.refresh(&place.id, std::slice::from_ref(&note));
                    }
                }
                Err(e) => {
                    let why = match &e {
                        Error::Io(e) => sync::said(e),
                        Error::Changed(_) => "another program is writing it".into(),
                        e => e.to_string(),
                    };
                    done.failed.push(sync::Left { path: note, why });
                }
            }
        }
        Ok(done)
    }

    /// Remembers a vault just imported as in step with where it came from: every file the same on both sides.
    pub fn stepped_already(&self, place: &Place) -> Result<()> {
        let memory = self.memory_of(&place.id);
        let mut memory = memory.lock().unwrap_or_else(|e| e.into_inner());
        sync::remember_all(self.places.db(), &place.id, Path::new(&place.path), &mut memory)
    }

    /// Follows what the watchers see, as long as the server runs: each vault's index read again where it changed,
    /// the windows told, and a vault kept in step stepped.
    pub async fn follow(self: Arc<Self>) {
        let Some(mut heard) = self.heard.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let mut look = tokio::time::interval(LOOKED_FOR_EVERY);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let (key, paths) = tokio::select! {
                told = heard.recv() => match told {
                    Some(told) => told,
                    None => return,
                },
                _ = look.tick() => {
                    let me = self.clone();
                    let _ = tokio::task::spawn_blocking(move || me.look_for_folders()).await;
                    continue;
                }
            };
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
                let mut rel: Vec<String> = paths.iter().filter_map(|p| p.strip_prefix(&root).ok()).map(named::path_text).filter(|p| !p.is_empty()).collect();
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
                    && let Err(e) = self.step(&place, Some(&rel), None)
                {
                    tracing::warn!("The vault {} could not be kept in step: {e}", place.id);
                }
            }
            _ => {}
        }
    }
}

/// The two folders of a vault kept in step, as they are now: none for one that is not there.
fn folders_of(place: &Place) -> [Option<Seat>; 2] {
    [Some(place.path.as_str()), place.keep_in_step.as_deref()].map(|folder| {
        let folder = Path::new(folder?);
        Some((sync::identity(folder).ok()?, sync::attached(folder)))
    })
}

/// What a rename did.
#[derive(Debug)]
pub struct Renamed {
    pub entry: crate::folder::Entry,
    /// The links made to lead to its new place.
    pub updated: usize,
    /// The links that still lead to its old place, as asked.
    pub left: usize,
    /// The notes whose links could not be written, and why.
    pub failed: Vec<sync::Left>,
}

/// Makes a note's links lead where they should, in its text as it is on disk now, and only over that text: a note
/// another program writes meanwhile is read again.
fn relink(root: &Path, note: &str, wants: &index::Wants, index: &RwLock<Index>, write: bool) -> Result<index::Relinked> {
    let mut tries = 0;
    loop {
        let bytes = std::fs::read(root.join(named::path_of(note)))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| Error::Invalid("it is written in an older kind of letters, which would be lost".into()))?;
        // Its mark is put back as it is saved.
        let text = text.trim_start_matches('\u{feff}');
        let linked = index.read().unwrap_or_else(|e| e.into_inner()).relinked(text, note, wants);
        if !write || linked.links == 0 {
            return Ok(linked);
        }
        match crate::folder::save(root, note, linked.text.as_bytes(), &crate::folder::version_of(&bytes)) {
            Err(Error::Changed(_)) if tries < 3 => tries += 1,
            saved => return saved.map(|_| linked),
        }
    }
}

/// The canvases that name a file which moves, or link to one: each by its path after the move, with what its links must
/// lead to then.
fn plan_canvases(root: &Path, index: &Index, moves: &[(String, String)]) -> Vec<(String, index::Wants)> {
    let moved: HashMap<&str, &str> = moves.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let canvases = index.files.iter().filter(|f| f.to_lowercase().ends_with(".canvas"));
    canvases
        .filter_map(|path| {
            let full = root.join(named::path_of(path));
            let text = std::fs::metadata(&full).ok().filter(|m| m.len() <= canvas::LARGEST).and_then(|_| std::fs::read_to_string(&full).ok())?;
            let wants = canvas::plan(index, &text, path, &moved);
            (!wants.is_empty() || canvas::names(&text, &moved)).then(|| (moved.get(path.as_str()).map_or(path.clone(), |p| p.to_string()), wants))
        })
        .collect()
}

/// Makes a canvas's cards lead where they should, as [`relink`] does a note's links.
fn relink_canvas(root: &Path, path: &str, moved: &HashMap<&str, &str>, wants: &index::Wants, index: &RwLock<Index>, write: bool) -> Result<index::Relinked> {
    let mut tries = 0;
    loop {
        let bytes = std::fs::read(root.join(named::path_of(path)))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| Error::Invalid("it is not text Demido can read".into()))?;
        let (text, links, refused) = canvas::relinked(&index.read().unwrap_or_else(|e| e.into_inner()), text, path, moved, wants);
        let linked = index::Relinked { text, links, refused };
        if !write || linked.links == 0 {
            return Ok(linked);
        }
        match crate::folder::save(root, path, linked.text.as_bytes(), &crate::folder::version_of(&bytes)) {
            Err(Error::Changed(_)) if tries < 3 => tries += 1,
            saved => return saved.map(|_| linked),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::testing::TempDir;

    /// Demido's folder and one beside it, and the vaults of the first.
    fn vaults() -> (TempDir, Arc<EventLog>, Arc<Vaults>) {
        let dir = TempDir::new("demido-vaults");
        let home = dir.join("demido");
        std::fs::create_dir_all(&home).unwrap();
        let db = Arc::new(Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        let vaults = Arc::new(Vaults::new(Arc::new(Places::new(db, &home)), events.clone(), home.join("deleted")));
        (dir, events, vaults)
    }
    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn read(root: &Path, rel: &str) -> String {
        std::fs::read_to_string(root.join(rel)).unwrap()
    }

    #[test]
    fn a_rename_writes_links_in_the_notes_as_they_are_now_and_says_which_it_could_not() {
        let (dir, _, vaults) = vaults();
        let root = dir.join("Notes");
        for (path, text) in [("Inertia.md", "x"), ("A.md", "See [[Inertia]]."), ("B.md", "Also [[Inertia]]."), ("C.md", "And [[Inertia]]."), ("D.md", "Nothing yet.")] {
            write(&root, path, text);
        }
        let place = vaults.places().add(&root.display().to_string(), None, "vault").unwrap();
        vaults.index(&place).unwrap();
        // Written by another program, and nobody told the index: one longer than it was, and one that links to it now.
        write(&root, "A.md", "A first line that was not there before.\n\nSee [[Inertia]], and more words after it.");
        write(&root, "D.md", "Now it names [[Inertia|the first law]].");
        // One that must not be written.
        let mut only_read = std::fs::metadata(root.join("B.md")).unwrap().permissions();
        only_read.set_readonly(true);
        std::fs::set_permissions(root.join("B.md"), only_read.clone()).unwrap();
        let done = vaults.rename(&place, "Inertia.md", "Laws/First law.md", None).unwrap();
        assert_eq!(read(&root, "A.md"), "A first line that was not there before.\n\nSee [[First law]], and more words after it.");
        assert_eq!(read(&root, "B.md"), "Also [[Inertia]].");
        assert_eq!(read(&root, "C.md"), "And [[First law]].", "one that fails does not stop the next");
        assert_eq!(read(&root, "D.md"), "Now it names [[First law|the first law]].");
        assert_eq!((done.updated, done.left, done.failed.iter().map(|f| f.path.as_str()).collect::<Vec<_>>()), (3, 0, vec!["B.md"]));
        // Left as they are when that is what is asked, and counted.
        let done = vaults.rename(&place, "Laws/First law.md", "Second.md", Some(false)).unwrap();
        assert_eq!((done.updated, done.left, done.failed.len()), (0, 3, 0));
        assert_eq!(read(&root, "C.md"), "And [[First law]].");
        #[allow(clippy::permissions_set_readonly_false)]
        only_read.set_readonly(false);
        std::fs::set_permissions(root.join("B.md"), only_read).unwrap();
    }

    #[test]
    fn a_rename_leaves_the_mark_of_a_note_and_says_which_is_in_letters_it_cannot_write() {
        let (dir, _, vaults) = vaults();
        let root = dir.join("Notes");
        write(&root, "Inertia.md", "x");
        write(&root, "Marked.md", "\u{feff}---\r\nabout: \"[[Inertia]]\"\r\n---\r\nSee [[Inertia]].\r\n");
        std::fs::write(root.join("Old.md"), b"Un caff\xe8: [[Inertia]]").unwrap();
        let place = vaults.places().add(&root.display().to_string(), None, "vault").unwrap();
        let done = vaults.rename(&place, "Inertia.md", "First law.md", None).unwrap();
        assert_eq!(read(&root, "Marked.md"), "\u{feff}---\r\nabout: \"[[First law]]\"\r\n---\r\nSee [[First law]].\r\n");
        assert_eq!(std::fs::read(root.join("Old.md")).unwrap(), b"Un caff\xe8: [[Inertia]]");
        assert_eq!((done.updated, done.failed.iter().map(|f| f.path.as_str()).collect::<Vec<_>>()), (2, vec!["Old.md"]));
    }

    #[test]
    fn a_rename_writes_the_canvases_that_name_what_moved_and_leaves_their_other_letters() {
        let (dir, _, vaults) = vaults();
        let root = dir.join("Notes");
        write(&root, "Ideas/A.md", "x");
        write(&root, "Pictures/p.png", "x");
        let board =
            "{\n\t\"nodes\":[\n\t\t{\"id\":\"1\",\"type\":\"file\",\"file\":\"Ideas/A.md\",\"x\":0},\n\t\t{\"type\":\"text\",\"text\":\"See [[A|this]] \\n and [[p.png]]\"}],\n\t\"edges\":[] }";
        write(&root, "Board.canvas", board);
        write(&root, "Other.canvas", "{\"nodes\":[]}");
        let place = vaults.places().add(&root.display().to_string(), None, "vault").unwrap();
        let done = vaults.rename(&place, "Ideas", "Thoughts", None).unwrap();
        // The link by its name alone leads there still, and is not touched.
        assert_eq!((done.updated, done.failed.len()), (1, 0));
        assert_eq!(read(&root, "Board.canvas"), board.replace("Ideas/A.md", "Thoughts/A.md"));
        let done = vaults.rename(&place, "Thoughts/A.md", "Thoughts/B.md", None).unwrap();
        assert_eq!(done.updated, 2);
        assert_eq!(read(&root, "Board.canvas"), board.replace("Ideas/A.md", "Thoughts/B.md").replace("[[A|this]]", "[[B|this]]"));
        assert_eq!(read(&root, "Other.canvas"), "{\"nodes\":[]}");
    }

    // The disk is taken out by renaming its folder, which Windows refuses while a folder in it is watched.
    #[cfg(unix)]
    #[test]
    fn a_vault_that_is_held_is_told_once_and_goes_on_when_its_disk_is_back() {
        let (dir, events, vaults) = vaults();
        let there = dir.join("disk/Obsidian");
        for i in 0..5 {
            write(&there, &format!("{i}.md"), "text");
        }
        let place = vaults.places().new_vault("Mine").unwrap();
        let place = vaults.keep_in_step(&place.id, Some(&there.display().to_string())).unwrap();
        vaults.watch(&place);
        assert_eq!(vaults.step(&place, None, None).unwrap().came.len(), 5);
        assert!(vaults.with_step(place.clone()).in_step.unwrap().held.is_none());
        let told = || events.after(0, 100).unwrap().into_iter().filter(|e| e.kind == "vault.held").count();

        std::fs::rename(dir.join("disk"), dir.join("away")).unwrap();
        vaults.look_for_folders();
        let held = vaults.with_step(place.clone()).in_step.unwrap().held.unwrap();
        assert_eq!((held.why.as_str(), told()), ("missing", 1));
        vaults.step(&place, None, None).unwrap();
        vaults.look_for_folders();
        assert_eq!(told(), 1, "said once, not at every look");
        // The folder the disk is attached to is made before the disk is there.
        std::fs::create_dir_all(&there).unwrap();
        vaults.look_for_folders();
        assert_eq!(vaults.with_step(place.clone()).in_step.unwrap().held.unwrap().why, "empty");
        assert!(!there.join("0.md").exists() && Path::new(&place.path).join("0.md").exists());

        std::fs::remove_dir_all(dir.join("disk")).unwrap();
        write(&dir.join("away"), "Obsidian/5.md", "written while it was away");
        std::fs::rename(dir.join("away"), dir.join("disk")).unwrap();
        vaults.look_for_folders();
        assert!(vaults.with_step(place.clone()).in_step.unwrap().held.is_none());
        assert_eq!(read(Path::new(&place.path), "5.md"), "written while it was away");
    }

    // The disk is taken out by renaming its folder, which Windows refuses while a folder in it is watched.
    #[cfg(unix)]
    #[test]
    fn a_disk_that_is_back_is_heard_again() {
        let (dir, _, vaults) = vaults();
        let there = dir.join("disk/Obsidian");
        write(&there, "A.md", "a");
        let place = vaults.places().new_vault("Mine").unwrap();
        let place = vaults.keep_in_step(&place.id, Some(&there.display().to_string())).unwrap();
        vaults.watch(&place);
        vaults.step(&place, None, None).unwrap();
        // Another folder in the place of the one watched, as when a disk was taken out and is back.
        std::fs::rename(dir.join("disk"), dir.join("away")).unwrap();
        vaults.step(&place, None, None).unwrap();
        write(&there, "A.md", "a");
        assert!(vaults.step(&place, None, None).unwrap().held.is_none());
        write(&there, "B.md", "b");
        let mut heard = vaults.heard.lock().unwrap().take().unwrap();
        let told = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            std::iter::from_fn(|| heard.try_recv().ok()).any(|(key, paths)| key.starts_with("step:") && paths.iter().any(|p| p.ends_with("B.md")))
        });
        assert!(told, "a file written on the disk that is back is told");
    }

    #[test]
    fn another_folder_to_keep_in_step_with_is_a_new_start() {
        let (dir, _, vaults) = vaults();
        let (one, two) = (dir.join("one"), dir.join("two"));
        write(&one, "A.md", "a");
        std::fs::create_dir_all(&two).unwrap();
        let place = vaults.places().new_vault("Mine").unwrap();
        let place = vaults.keep_in_step(&place.id, Some(&one.display().to_string())).unwrap();
        vaults.step(&place, None, None).unwrap();
        let place = vaults.keep_in_step(&place.id, Some(&two.display().to_string())).unwrap();
        let done = vaults.step(&place, None, None).unwrap();
        assert_eq!((done.went.as_slice(), done.held.is_none()), (["A.md".to_string()].as_slice(), true), "what the new folder does not have is not deleted: {done:?}");
        assert!(one.join("A.md").exists() && two.join("A.md").exists());
    }
}
