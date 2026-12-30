//! The downloads of models: their order, pausing and going on, and what each does until the model is in its place
//! (DECISIONS H14).
//!
//! They stand in a list, in the order they are done; as many go at once as the person set (one, unless they change it),
//! and the next begins when one ends, is paused or fails. The order is the person's. The list is kept beside the models
//! (`.downloads.json`), so that what was going when Demido stopped goes on when it starts again, and what was paused
//! stays paused: the pieces are in `.incoming`, and a download goes on from them.
//!
//! A connection that breaks is not the end of one: it is tried again by itself, after longer and longer, and only then
//! waits for the person. What cannot get better by trying (a file that is gone, one that is not what was published) is
//! said at once.
//!
//! A newer version of a model already here (`newer`) is downloaded beside it, complete and checked, and only then takes
//! its place: the model is unloaded for that moment, and what is there stays as it was if anything goes wrong.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::places::{Piece, Place, read_address, shown};
use super::{FoundPart, Hub, HubFile, INCOMING, Machine, ROOM_TO_SPARE, SOURCES, base_name, gb};
use crate::runtime::RemoteFile;
use crate::stopping::unless_stopped;
use crate::{Error, Result, now_ms};

/// Where the list of downloads is kept, beside the models.
const DOWNLOADS: &str = ".downloads.json";
/// How long to wait before a download whose connection broke is tried again: longer each time nothing came.
pub(super) const TRY_AGAIN_AFTER: [Duration; 6] =
    [Duration::from_secs(5), Duration::from_secs(20), Duration::from_secs(60), Duration::from_secs(180), Duration::from_secs(600), Duration::from_secs(1800)];
/// The most downloads at once.
const MOST_AT_ONCE: usize = 4;
/// Windows are told how a download goes this often at most: it is millions of pieces.
const TOLD_EVERY: Duration = Duration::from_millis(500);
/// How long a model that is writing an answer is waited for before a newer version takes its place.
const WAITS_FOR_ANSWERS: Duration = Duration::from_secs(6 * 3600);

/// A download, as it goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ModelDownload)]
pub struct Download {
    pub id: String,
    /// `owner/name`. Empty for a file at an address.
    pub repo: String,
    pub quant: String,
    /// What the model will be called in the models folder.
    pub local_id: String,
    pub files: Vec<String>,
    /// In bytes.
    pub total: u64,
    pub done: u64,
    /// `waiting` (for its turn), `downloading`, `paused`, `done` or `failed`.
    pub state: String,
    /// Why it failed; while it is `downloading`, that its connection broke.
    pub problem: Option<String>,
    /// While it is `downloading` and its connection broke: when it is tried again by itself, in milliseconds since 1970.
    #[serde(default)]
    pub again_at: Option<i64>,
    pub started_at: i64,
    /// The folder it goes into (K38), from its start to its end: Demido's own, or one of the person's.
    pub folder: String,
    /// For a vision part lent to a model on this computer (L37): that model. The part is left in `.incoming` when it is
    /// complete, and the model is given it from there.
    #[serde(default)]
    pub part_for: Option<String>,
    #[serde(default)]
    pub place: Place,
    /// Where it comes from, to open or to show: the model's page, or the file's address without what follows its `?`.
    #[serde(default)]
    pub from: String,
    /// The place gives a checksum for every file: what comes is compared with it. Else only its size is.
    #[serde(default)]
    pub checksum: bool,
    /// How fast it comes, in bytes a second, while it does.
    #[serde(default)]
    pub per_second: Option<u64>,
    /// It takes the place of this model when it is complete (DECISIONS H15): a newer version of it.
    #[serde(default)]
    pub replaces: Option<String>,
}

impl Download {
    pub fn is_going(&self) -> bool {
        matches!(self.state.as_str(), "waiting" | "downloading")
    }
}

/// Where a download's files go when they are complete.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Shape {
    /// One file, under its own name.
    File,
    /// A model of several files: a folder named after it.
    Folder,
    /// A vision part for a model on this computer (L37): left where it was downloaded, for the model to be given it.
    Part,
}

/// Where a downloaded model came from, kept beside the models.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Source {
    /// `owner/name`. Empty for a file at an address.
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub quant: String,
    #[serde(default)]
    pub files: Vec<HubFile>,
    #[serde(default)]
    pub licence: Option<String>,
    #[serde(default)]
    pub downloaded_at: i64,
    /// The model it was made from, as its repository's card or its file names it (`owner/name`).
    #[serde(default)]
    pub base_model: Option<String>,
    /// The settings in that model's own `generation_config.json`, read when it was downloaded
    /// (`engine::sampling`). `null` when there is none, or it says nothing of them.
    #[serde(default)]
    pub maker_sampling: Option<crate::engine::sampling::Sampling>,
    #[serde(default, skip_serializing_if = "Place::is_hugging_face")]
    pub place: Place,
    /// Of a file at an address: where it was, whole, to ask whether it changed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_network: bool,
    /// What its server said of the version that was taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stamps: Vec<Option<String>>,
}

/// One download in the list, with all it takes to go on with it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Entry {
    pub download: Download,
    source: Source,
    pieces: Vec<Piece>,
    shape: Shape,
    /// Its maker asks people to accept terms: its files go with the person's token.
    #[serde(default)]
    gated: bool,
    /// It was going when Demido stopped: it goes on by itself when Demido starts again.
    #[serde(default)]
    goes_on: bool,
    /// The file at its address is another than was looked at: before it goes on it is looked at again.
    #[serde(default)]
    was_changed: bool,
}

/// What becomes of a download that is told to stop.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    /// It waits for the person.
    Pause,
    /// Another goes first: it waits for its turn.
    Wait,
    /// It is taken off the list; with `true`, what was downloaded is deleted.
    Leave(bool),
}

/// A download that goes: how it is told to stop, and what then.
pub(super) struct Going {
    stop: Arc<AtomicBool>,
    then: Then,
}

/// Where a download is put in the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = DownloadTo)]
pub enum To {
    /// At once: what goes now waits for it.
    Now,
    /// Next, after what goes now.
    First,
    Up,
    Down,
    Last,
}

/// Whoever uses the models: asked to let go of one whose files change.
pub trait Uses: Send + Sync {
    /// Unloads a model and waits until it is. `Error::Busy` while it is writing an answer.
    fn let_go<'a>(&'a self, model: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Its files are other files now.
    fn changed<'a>(&'a self, model: &'a str) -> BoxFuture<'a, ()>;
}

/// The bytes of an entry that are on disk already.
fn here_of(entry: &Entry) -> u64 {
    let dir = incoming_of(&entry.download);
    entry
        .pieces
        .iter()
        .map(|p| {
            let to = dir.join(base_name(&p.file.path));
            let size = |path: &Path| std::fs::metadata(path).map(|m| m.len()).ok();
            size(&to).or_else(|| size(&crate::runtime::part_of(&to))).unwrap_or(0).min(p.file.size)
        })
        .sum()
}

fn incoming_of(d: &Download) -> PathBuf {
    PathBuf::from(&d.folder).join(INCOMING).join(&d.local_id)
}

/// The list as it was kept: what was going then waits for `Hub::go_on`.
pub(super) fn read_list(models_dir: &Path) -> Vec<Entry> {
    let mut list: Vec<Entry> = crate::files::read_json_or_aside(&models_dir.join(DOWNLOADS)).unwrap_or_default();
    for entry in &mut list {
        (entry.download.per_second, entry.download.again_at) = (None, None);
        if entry.download.is_going() {
            entry.goes_on = true;
            entry.download.state = "paused".into();
            entry.download.problem = None;
        }
        entry.download.done = here_of(entry);
    }
    list
}

/// How fast something comes, smoothed over a few seconds.
struct Speed {
    at: Instant,
    bytes: u64,
    per_second: Option<f64>,
}

impl Speed {
    fn from(bytes: u64) -> Self {
        Self { at: Instant::now(), bytes, per_second: None }
    }

    fn now(&mut self, bytes: u64) -> Option<u64> {
        let went = self.at.elapsed().as_secs_f64();
        if went > 0.0 {
            let just = bytes.saturating_sub(self.bytes) as f64 / went;
            // A new figure counts for as much of the old one as the time it covers.
            let weight = (went / 4.0).clamp(0.05, 1.0);
            self.per_second = Some(self.per_second.map_or(just, |old| old + (just - old) * weight));
            (self.at, self.bytes) = (Instant::now(), bytes);
        }
        self.per_second.map(|p| p.round() as u64)
    }
}

/// What is asked for when a download is added.
pub(super) struct New {
    pub source: Source,
    pub pieces: Vec<Piece>,
    pub shape: Shape,
    pub local_id: String,
    pub folder: PathBuf,
    pub from: String,
    pub gated: bool,
    pub part_for: Option<String>,
    pub replaces: Option<String>,
}

impl Hub {
    pub(super) fn list(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.downloads.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn going(&self) -> MutexGuard<'_, HashMap<String, Going>> {
        self.stops.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The downloads, in the order they are done; the ones of this run that ended are among them.
    pub fn downloads(&self) -> Vec<Download> {
        self.list().iter().map(|e| e.download.clone()).collect()
    }

    /// Keeps the list for the next start. What is done needs nothing more, and a vision part's download belongs to whoever
    /// waits for it now (`sight`).
    fn keep_list(&self) {
        let kept: Vec<Entry> = self.list().iter().filter(|e| e.shape != Shape::Part && e.download.state != "done").cloned().collect();
        let path = self.models_dir.join(DOWNLOADS);
        let done = if kept.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec_pretty(&kept).map_err(std::io::Error::other).and_then(|text| crate::files::write(&path, text))
        };
        if let Err(e) = done {
            tracing::warn!("The list of downloads could not be kept: {e}");
        }
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Download)) -> Option<Download> {
        let mut all = self.list();
        let found = all.iter_mut().find(|e| e.download.id == id)?;
        change(&mut found.download);
        Some(found.download.clone())
    }

    fn one(&self, id: &str) -> Result<Download> {
        self.list().iter().find(|e| e.download.id == id).map(|e| e.download.clone()).ok_or_else(|| Error::NotFound(format!("There is no download \"{id}\".")))
    }

    fn tell(&self, download: &Download) {
        self.events.tell("model.download", Some(&download.local_id), json!(download));
    }

    /// The order changed, or one left the list.
    fn tell_all(&self) {
        self.events.tell("model.downloads", None, json!({}));
    }

    fn at_once(&self) -> usize {
        self.settings.as_ref().and_then(|s| s.value::<String>("models.downloadsAtOnce").ok()).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).clamp(1, MOST_AT_ONCE)
    }

    /// Whether there is room for this much in a folder, beside what is still to come into it. `Err` says what is lacking.
    pub(super) fn room_for(&self, folder: &Path, bytes: u64) -> Result<()> {
        let to_come: u64 = self.list().iter().filter(|e| e.download.is_going() && Path::new(&e.download.folder) == folder).map(|e| e.download.total.saturating_sub(e.download.done)).sum();
        let needs = bytes + to_come + ROOM_TO_SPARE;
        match crate::system::free_bytes(folder) {
            Some(room) if room < needs => {
                let beside = if to_come > 0 { format!(" (with {} still to come of other downloads)", gb(to_come)) } else { String::new() };
                Err(Error::Invalid(format!("There is not room for it: it needs {}{beside}, with a little to spare, and the disk the models folder is on has {} free.", gb(needs), gb(room))))
            }
            _ => Ok(()),
        }
    }

    /// Puts a download at the end of the list, and begins it if it is its turn.
    pub(super) fn add(self: &Arc<Self>, new: New) -> Result<Download> {
        for name in std::iter::once(new.local_id.as_str()).chain(new.pieces.iter().map(|p| base_name(&p.file.path))) {
            if !super::may_be_named(name) {
                return Err(Error::Invalid(format!("\"{}\" cannot be the name of a model here.", name.escape_debug())));
            }
        }
        let _one = self.adding.lock().unwrap_or_else(|e| e.into_inner());
        let total: u64 = new.pieces.iter().map(|p| p.file.size).sum();
        let going = |e: &Entry| e.download.local_id == new.local_id && Path::new(&e.download.folder) == new.folder;
        // Asked for again while it goes, waits or is paused: the one there is, which goes on.
        let there = self.list().iter().find(|e| going(e) && e.download.state != "done").cloned();
        if let Some(there) = there {
            if there.source.place == new.source.place && there.source.repo == new.source.repo && there.pieces.iter().map(|p| &p.file).eq(new.pieces.iter().map(|p| &p.file)) {
                return if there.download.is_going() { Ok(there.download) } else { self.go_on_with(&there.download.id) };
            }
            if there.download.is_going() {
                return Err(Error::Busy(format!("{} is being downloaded from somewhere else already. Take that download off the list first.", new.local_id)));
            }
            // Another file under that name, given up or stopped: what came of it is no part of this one, and its room is
            // free again. It is only given up for one that can come.
            self.room_for(&new.folder, total.saturating_sub(here_of(&there)))?;
            self.list().retain(|e| e.download.id != there.download.id);
            let _ = std::fs::remove_dir_all(incoming_of(&there.download));
        }
        self.room_for(&new.folder, total)?;
        let download = Download {
            id: uuid::Uuid::now_v7().to_string(),
            repo: new.source.repo.clone(),
            quant: new.source.quant.clone(),
            local_id: new.local_id,
            files: new.pieces.iter().map(|p| base_name(&p.file.path).to_string()).collect(),
            total,
            done: 0,
            state: "waiting".into(),
            problem: None,
            again_at: None,
            started_at: now_ms(),
            folder: new.folder.display().to_string(),
            part_for: new.part_for,
            place: new.source.place,
            from: new.from,
            checksum: new.pieces.iter().all(|p| p.file.sha256.is_some()),
            per_second: None,
            replaces: new.replaces,
        };
        let mut entry = Entry { download: download.clone(), source: new.source, pieces: new.pieces, shape: new.shape, gated: new.gated, goes_on: false, was_changed: false };
        entry.download.done = here_of(&entry);
        let subject = entry.download.part_for.clone().unwrap_or_else(|| entry.download.local_id.clone());
        self.events.append("model.download.started", Some(&subject), json!({ "repo": download.repo, "quant": download.quant, "from": download.from, "files": download.files, "total": total }))?;
        let download = entry.download.clone();
        self.list().push(entry);
        self.keep_list();
        self.next();
        // It may have begun already.
        self.one(&download.id)
    }

    /// Begins what is next, as many as may go at once.
    fn next(self: &Arc<Self>) {
        let most = self.at_once();
        let mut begun = Vec::new();
        {
            let mut all = self.list();
            while all.iter().filter(|e| e.download.state == "downloading").count() < most {
                let Some(entry) = all.iter_mut().find(|e| e.download.state == "waiting") else { break };
                (entry.download.state, entry.download.problem) = ("downloading".into(), None);
                let stop = Arc::new(AtomicBool::new(false));
                self.going().insert(entry.download.id.clone(), Going { stop: stop.clone(), then: Then::Pause });
                begun.push((entry.clone(), stop));
            }
        }
        for (entry, stop) in begun {
            self.tell(&entry.download);
            let hub = self.clone();
            tokio::spawn(async move { hub.carry_out(entry, &stop).await });
        }
    }

    /// What was going when Demido last stopped goes on. Called once, by the server as it starts: a command that only looks
    /// at the list must not begin one.
    pub fn go_on(self: &Arc<Self>) {
        for entry in self.list().iter_mut().filter(|e| e.goes_on) {
            entry.goes_on = false;
            entry.download.state = "waiting".into();
        }
        self.keep_list();
        self.next();
    }

    /// Stops what goes, and waits until it did.
    async fn end(&self, id: &str, then: Then) {
        let was = {
            let mut going = self.going();
            going.get_mut(id).map(|g| {
                g.then = then;
                g.stop.store(true, Ordering::Relaxed);
            })
        };
        if was.is_some() {
            let since = Instant::now();
            // Checking what came of a large file is not stopped half way: that ends by itself.
            while self.going().contains_key(id) && since.elapsed() < Duration::from_secs(20) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }

    /// Pauses a download: what came of it is kept, and it goes on only when the person says so. The next begins.
    pub async fn pause(self: &Arc<Self>, id: &str) -> Result<Download> {
        let now = self.one(id)?;
        match now.state.as_str() {
            "downloading" => self.end(id, Then::Pause).await,
            "waiting" => {
                if let Some(now) = self.update(id, |d| d.state = "paused".into()) {
                    self.tell(&now);
                }
                self.keep_list();
            }
            "paused" => {}
            _ => return Err(Error::Invalid(format!("{} is not being downloaded now.", now.local_id))),
        }
        self.one(id)
    }

    fn go_on_with(self: &Arc<Self>, id: &str) -> Result<Download> {
        let now = self.one(id)?;
        if now.state == "done" {
            return Err(Error::Invalid(format!("{} is downloaded already.", now.local_id)));
        }
        if !now.is_going() {
            let folder = PathBuf::from(&now.folder);
            if !folder.is_dir() {
                return Err(Error::Invalid(format!("The folder it goes into is not there now: {}. Its disk may not be attached.", now.folder)));
            }
            self.room_for(&folder, now.total.saturating_sub(now.done))?;
            if let Some(now) = self.update(id, |d| (d.state, d.problem) = ("waiting".into(), None)) {
                self.tell(&now);
            }
            self.keep_list();
            self.next();
        }
        self.one(id)
    }

    /// Goes on with a download that was paused or that failed, from where it is.
    pub async fn resume(self: &Arc<Self>, id: &str) -> Result<Download> {
        self.go_on_with(id)
    }

    /// Changes a download's place in the order.
    pub async fn put_in_order(self: &Arc<Self>, id: &str, to: To) -> Result<Vec<Download>> {
        let now = self.one(id)?;
        if now.state == "done" {
            return Err(Error::Invalid(format!("{} is downloaded already.", now.local_id)));
        }
        if to == To::Now && now.state != "downloading" {
            if now.state != "waiting" {
                self.room_for(Path::new(&now.folder), now.total.saturating_sub(now.done))?;
            }
            // What goes gives way, and goes on after it.
            let going: Vec<String> = self.downloads().into_iter().filter(|d| d.state == "downloading").map(|d| d.id).collect();
            let gives_way = (going.len() >= self.at_once()).then(|| going.last().cloned()).flatten();
            self.place_in_list(id, To::First);
            self.update(id, |d| (d.problem, d.state) = (None, "waiting".into()));
            match gives_way {
                Some(other) => {
                    // Behind the one that takes its turn, before it stops: then it is not the next again.
                    self.behind(&other, id);
                    self.end(&other, Then::Wait).await;
                }
                None => self.next(),
            }
        } else if to != To::Now {
            self.place_in_list(id, to);
        }
        self.keep_list();
        self.tell_all();
        Ok(self.downloads())
    }

    /// Moves one in the list, among those that did not end: what goes now stays before them.
    fn place_in_list(&self, id: &str, to: To) {
        let mut all = self.list();
        let Some(at) = all.iter().position(|e| e.download.id == id) else { return };
        let still = |e: &Entry| e.download.state != "done" && e.download.state != "downloading";
        let others: Vec<usize> = all.iter().enumerate().filter(|(i, e)| *i != at && still(e)).map(|(i, _)| i).collect();
        let wanted = match to {
            To::Now | To::First => others.first().copied(),
            To::Last => others.last().map(|i| i + 1),
            To::Up => others.iter().rev().find(|i| **i < at).copied(),
            To::Down => others.iter().find(|i| **i > at).map(|i| i + 1),
        };
        let Some(wanted) = wanted else { return };
        // Taken out first, what was behind it moves up by one.
        if matches!(to, To::Now | To::First) && wanted > at {
            return;
        }
        let entry = all.remove(at);
        let wanted = if wanted > at { wanted - 1 } else { wanted };
        all.insert(wanted, entry);
    }

    /// Puts one right behind another.
    fn behind(&self, id: &str, other: &str) {
        let mut all = self.list();
        let Some(at) = all.iter().position(|e| e.download.id == id) else { return };
        let entry = all.remove(at);
        let after = all.iter().position(|e| e.download.id == other).map_or(at, |i| i + 1);
        let after = after.min(all.len());
        all.insert(after, entry);
    }

    /// Pauses a download that goes or waits; one that is paused or ended is taken off the list. With `discard`, it is
    /// taken off in any case, and what was downloaded of it is deleted. A model that is complete stays.
    pub async fn stop(self: &Arc<Self>, id: &str, discard: bool) -> Result<Download> {
        let now = self.one(id)?;
        if now.is_going() && !discard {
            return self.pause(id).await;
        }
        if now.state == "downloading" {
            self.end(id, Then::Leave(discard)).await;
        }
        self.list().retain(|e| e.download.id != id);
        if discard && now.state != "done" {
            let dir = incoming_of(&now);
            crate::aside::remove(vec![dir]).await;
        }
        self.keep_list();
        self.tell_all();
        self.next();
        Ok(now)
    }

    /// Waits until a download has ended or is paused, for a test, the command line or whoever goes on with what came.
    pub async fn wait_for(&self, id: &str, at_most: Duration) -> Option<Download> {
        let started = Instant::now();
        while started.elapsed() < at_most {
            match self.downloads().into_iter().find(|d| d.id == id) {
                Some(d) if !d.is_going() => return Some(d),
                None => return None,
                _ => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        None
    }

    // ----- what is downloaded -----------------------------------------------------------------------------

    /// Starts downloading a quantization of a model on Hugging Face. Gives the download back at once; it goes on by itself.
    pub async fn start(self: &Arc<Self>, repo: &str, quant: &str, machine: Machine) -> Result<Download> {
        self.start_with(repo, quant, None, machine).await
    }

    /// The same, with the vision part whose file name holds `vision` (`Q8_0`) in place of the one in half precision.
    pub async fn start_with(self: &Arc<Self>, repo: &str, quant: &str, vision: Option<&str>, machine: Machine) -> Result<Download> {
        self.start_from(Place::HuggingFace, repo, quant, vision, machine).await
    }

    /// The same, from the hub named.
    pub async fn start_from(self: &Arc<Self>, place: Place, repo: &str, quant: &str, vision: Option<&str>, machine: Machine) -> Result<Download> {
        let detail = self.detail_at(place, repo, machine).await?;
        // A gated model is downloaded with the person's token, and only once its maker's terms are accepted.
        if detail.model.gated && self.token_now().await.is_none() {
            return Err(Error::Invalid(format!(
                "{repo} is gated: its maker asks people to accept its terms first. Accept them on its page ({}), then add your Hugging Face token under Models (a token that may read is enough), and download it again.",
                detail.page
            )));
        }
        let chosen = detail
            .quants
            .iter()
            .find(|q| q.name == quant)
            .ok_or_else(|| Error::NotFound(format!("{repo} has no {quant}. It has: {}.", detail.quants.iter().map(|q| q.name.as_str()).collect::<Vec<_>>().join(", "))))?;
        if chosen.on_disk {
            return Err(Error::Invalid(format!("{} is on this computer already.", chosen.local_id)));
        }
        let mut files = chosen.files.clone();
        files.extend(match vision {
            Some(kind) => Some(
                detail.vision_parts.iter().find(|f| f.path.to_uppercase().contains(&kind.to_uppercase())).cloned().ok_or_else(|| Error::NotFound(format!("{repo} has no vision part in {kind}.")))?,
            ),
            None => detail.vision_part.clone(),
        });
        self.add(New {
            pieces: self.pieces_of(place, repo, &detail.revision, &files),
            shape: if files.len() > 1 { Shape::Folder } else { Shape::File },
            source: Source {
                repo: repo.into(),
                revision: detail.revision.clone(),
                quant: quant.into(),
                files,
                licence: detail.model.licence.clone(),
                base_model: detail.model.base_model.clone(),
                place,
                ..Source::default()
            },
            local_id: chosen.local_id.clone(),
            folder: self.download_folder(),
            from: detail.page.clone(),
            gated: detail.model.gated,
            part_for: None,
            replaces: None,
        })
    }

    pub(super) fn pieces_of(&self, place: Place, repo: &str, revision: &str, files: &[HubFile]) -> Vec<Piece> {
        files.iter().map(|f| Piece { file: f.clone(), address: self.address_of(place, repo, revision, &f.path), stamp: None }).collect()
    }

    /// Starts downloading the GGUF file at an address of the person's (H13), as it was looked at.
    pub async fn start_address(self: &Arc<Self>, written: &str, own_network: bool, machine: Machine) -> Result<Download> {
        let url = match read_address(written)? {
            super::places::Named::Link(url) => url,
            super::places::Named::Repo { place, repo, .. } => {
                let looked = self.look(written, own_network, machine).await?;
                let Some(quant) = looked.quant else {
                    return Err(Error::Invalid(format!("{repo} on {} has several sizes: say which.", place.name())));
                };
                return self.start_from(place, &repo, &quant, None, machine).await;
            }
        };
        let seen = self.seen_at(&url, own_network, machine).await?;
        if seen.file.on_disk {
            return Err(Error::Invalid(format!("{} is on this computer already.", seen.file.local_id)));
        }
        self.add(self.new_from(&url, seen, self.download_folder()))
    }

    pub(super) fn new_from(&self, url: &url::Url, seen: super::places::Seen, folder: PathBuf) -> New {
        let files: Vec<HubFile> = seen.pieces.iter().map(|p| p.file.clone()).collect();
        New {
            shape: if files.len() > 1 { Shape::Folder } else { Shape::File },
            source: Source {
                quant: seen.file.quant.clone().unwrap_or_default(),
                files,
                base_model: seen.file.base_model.clone(),
                place: Place::Link,
                address: Some(url.to_string()),
                own_network: seen.file.own_network,
                stamps: seen.pieces.iter().map(|p| p.stamp.clone()).collect(),
                ..Source::default()
            },
            pieces: seen.pieces,
            local_id: seen.file.local_id,
            folder,
            from: shown(url),
            gated: false,
            part_for: None,
            replaces: None,
        }
    }

    /// Starts downloading a vision part for a model on this computer (L37): checked and resumable as a model's files
    /// are, into `.incoming` of the folder the model is in, and left there for the model to be given it. Never with the
    /// person's token: a gated base's part is not offered.
    pub async fn start_part(self: &Arc<Self>, found: &FoundPart, model: &str, folder: &Path) -> Result<Download> {
        self.add(New {
            pieces: self.pieces_of(Place::HuggingFace, &found.repo, &found.revision, std::slice::from_ref(&found.file)),
            shape: Shape::Part,
            source: Source {
                repo: found.repo.clone(),
                revision: found.revision.clone(),
                quant: "vision part".into(),
                files: vec![found.file.clone()],
                base_model: Some(found.base.clone()),
                ..Source::default()
            },
            local_id: format!("{model}.vision"),
            folder: folder.to_path_buf(),
            from: Self::page_of(Place::HuggingFace, &found.repo),
            gated: false,
            part_for: Some(model.to_string()),
            replaces: None,
        })
    }

    /// Where a vision part's download left its file (L37).
    pub fn part_file(download: &Download) -> PathBuf {
        incoming_of(download).join(&download.files[0])
    }

    // ----- one download -----------------------------------------------------------------------------------

    async fn carry_out(self: Arc<Self>, mut entry: Entry, stop: &AtomicBool) {
        let id = entry.download.id.clone();
        let result = match self.look_again(&mut entry).await {
            Ok(()) => self.fetch_all(&entry, stop).await,
            Err(e) => Err(e),
        };
        if let Err(Error::Changed(_)) = &result
            && let Some(kept) = self.list().iter_mut().find(|e| e.download.id == id)
        {
            kept.was_changed = true;
        }
        let then = self.going().get(&id).map_or(Then::Pause, |g| g.then);
        let (state, problem) = match result {
            Ok(()) => ("done", None),
            Err(Error::Stopped(_)) if then == Then::Wait => ("waiting", None),
            Err(Error::Stopped(_)) => ("paused", None),
            Err(Error::Changed(_)) => {
                ("failed", Some("The file at this address is another one than it was when you looked at it. Go on to take the one that is there now, from its beginning.".to_string()))
            }
            Err(e) => ("failed", Some(e.to_string())),
        };
        let ended = self.update(&id, |d| {
            (d.state, d.problem, d.per_second, d.again_at) = (state.into(), problem.clone(), None, None);
            if state == "done" {
                d.done = d.total;
            }
        });
        // Whoever waits for it to end sees how it did.
        self.going().remove(&id);
        self.keep_list();
        if let Some(ended) = ended
            && !matches!(then, Then::Leave(_))
        {
            self.tell(&ended);
            let kind = match state {
                "done" => "model.downloaded",
                "failed" => "model.download.failed",
                "waiting" => "",
                _ => "model.download.stopped",
            };
            if !kind.is_empty() {
                let _ = self.events.append(kind, Some(&ended.local_id), json!({ "repo": ended.repo, "quant": ended.quant, "from": ended.from, "replaces": ended.replaces, "problem": problem }));
            }
        }
        self.next();
    }

    /// A file at an address that was another one than was looked at: what is there now is looked at, and taken from its
    /// beginning.
    async fn look_again(&self, entry: &mut Entry) -> Result<()> {
        let (true, Some(address)) = (entry.was_changed, entry.source.address.clone()) else { return Ok(()) };
        let url = url::Url::parse(&address).map_err(|_| Error::Invalid("The address it comes from cannot be read.".into()))?;
        self.links.lock().expect("not poisoned").remove(url.as_str());
        // Whether it fits this computer was said when it was chosen.
        let seen = self.seen_at(&url, entry.source.own_network, Machine { card_mb: 0, ram_mb: 0, margin_mb: 0, context: 8192 }).await?;
        crate::aside::remove(vec![incoming_of(&entry.download)]).await;
        let (local_id, replaces) = (entry.download.local_id.clone(), entry.download.replaces.clone());
        let new = self.new_from(&url, seen, PathBuf::from(&entry.download.folder));
        if new.pieces.len() != entry.pieces.len() || (replaces.is_none() && new.local_id != local_id) {
            return Err(Error::Invalid("What is at this address now is another model. Take this off the list, and look at the address again.".into()));
        }
        (entry.pieces, entry.source, entry.was_changed) = (new.pieces, new.source, false);
        entry.download.total = entry.pieces.iter().map(|p| p.file.size).sum();
        entry.download.checksum = entry.pieces.iter().all(|p| p.file.sha256.is_some());
        entry.download.done = 0;
        if let Some(kept) = self.list().iter_mut().find(|e| e.download.id == entry.download.id) {
            *kept = entry.clone();
        }
        self.keep_list();
        Ok(())
    }

    /// Each file in turn, then the whole into its place.
    async fn fetch_all(&self, entry: &Entry, stop: &AtomicBool) -> Result<()> {
        let (id, into) = (entry.download.id.as_str(), PathBuf::from(&entry.download.folder));
        if !into.is_dir() && into != self.models_dir {
            return Err(Error::Invalid(format!("The folder it goes into is not there now: {}. Its disk may not be attached.", into.display())));
        }
        let incoming = incoming_of(&entry.download);
        tokio::fs::create_dir_all(&incoming).await?;
        let http = match entry.source.place {
            Place::Link => self.link_client(entry.source.own_network)?,
            // A gated model's files go with the person's token; any other's without.
            _ if entry.gated => match self.token_now().await {
                Some(token) => self.with_token(&token)?,
                None => return Err(Error::Invalid(format!("{} is gated, and there is no Hugging Face token now. Add it under Models, then go on.", entry.download.repo))),
            },
            _ => self.http.clone(),
        };
        let mut source = entry.source.clone();
        let mut before = 0u64;
        for (piece, noted) in entry.pieces.iter().zip(source.files.iter_mut()) {
            let to = incoming.join(base_name(&piece.file.path));
            if !to.exists() {
                let sha256 = self.fetch_one(entry, piece, &http, &to, before, stop).await?;
                // What came, where the place gave no checksum: the file is known again by it.
                noted.sha256.get_or_insert(sha256);
            }
            before += piece.file.size;
            self.update(id, |d| d.done = before);
        }
        // A vision part is given to its model from where it is (L37).
        if entry.shape == Shape::Part {
            return Ok(());
        }
        source.downloaded_at = now_ms();
        source.maker_sampling = self.maker_sampling_at(source.place, source.base_model.as_deref()).await;
        match &entry.download.replaces {
            Some(model) => self.put_in_place_of(entry, model, &source, stop).await?,
            None => {
                // Complete and checked: into its place, where Demido and the runtime see it.
                if entry.shape == Shape::Folder {
                    tokio::fs::rename(&incoming, into.join(&entry.download.local_id)).await?;
                } else {
                    let file = &entry.download.files[0];
                    if into.join(file).exists() {
                        return Err(Error::Invalid(format!("There is a {file} in the models folder by now.")));
                    }
                    tokio::fs::rename(incoming.join(file), into.join(file)).await?;
                    tokio::fs::remove_dir(&incoming).await.ok();
                }
            }
        }
        self.note_source(&into, &entry.download.local_id, &source);
        Ok(())
    }

    /// One file, tried again by itself when its connection breaks. Its SHA-256.
    async fn fetch_one(&self, entry: &Entry, piece: &Piece, http: &reqwest::Client, to: &Path, before: u64, stop: &AtomicBool) -> Result<String> {
        let id = entry.download.id.as_str();
        let remote = RemoteFile { name: base_name(&piece.file.path).to_string(), url: piece.address.clone(), size: piece.file.size, sha256: piece.file.sha256.clone() };
        let mut tries = 0;
        loop {
            let mut told_at = Instant::now() - TOLD_EVERY;
            let mut speed: Option<Speed> = None;
            let mut came = 0u64;
            let mut first = None;
            let got = crate::runtime::download_as(http, &remote, piece.stamp.as_deref(), to, stop, |bytes| {
                came = bytes.saturating_sub(*first.get_or_insert(bytes));
                if told_at.elapsed() < TOLD_EVERY {
                    return;
                }
                told_at = Instant::now();
                let per_second = speed.get_or_insert_with(|| Speed::from(bytes)).now(bytes).filter(|p| *p > 0);
                if let Some(now) = self.update(id, |d| (d.done, d.per_second, d.problem, d.again_at) = (before + bytes, per_second, None, None)) {
                    self.tell(&now);
                }
            })
            .await;
            match got {
                Ok(got) => return Ok(got.sha256),
                // Hugging Face says no to a gated model's files until its terms are accepted with this account.
                Err(Error::Invalid(said)) if entry.gated && said.contains(crate::runtime::SIGNED_OUT) => {
                    return Err(Error::Invalid(format!(
                        "Hugging Face did not let your token download {}. Accept its maker's terms on its page with the same account ({}); a token that may read is enough. Then download it again.",
                        entry.download.repo, entry.download.from
                    )));
                }
                Err(Error::Net(said)) => {
                    // It came some way: the next break is a new one.
                    if came > 0 {
                        tries = 0;
                    }
                    let Some(wait) = self.waits.get(tries).copied() else { return Err(Error::Net(said)) };
                    tries += 1;
                    let again_at = now_ms() + wait.as_millis() as i64;
                    let broke = "The connection broke off. It goes on by itself.";
                    if let Some(now) = self.update(id, |d| (d.per_second, d.problem, d.again_at) = (None, Some(broke.into()), Some(again_at))) {
                        self.tell(&now);
                    }
                    if unless_stopped(stop, tokio::time::sleep(wait)).await.is_none() {
                        return Err(Error::Stopped(String::new()));
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Puts a newer version where the model it is of stands (H15): the model is let go of first, the old files are only
    /// deleted once the new are in their place, and are put back when that fails. What the person added to the model's
    /// folder (a vision part lent to it) stays with it.
    async fn put_in_place_of(&self, entry: &Entry, model: &str, source: &Source, stop: &AtomicBool) -> Result<()> {
        if let Some(uses) = self.uses.get() {
            let since = Instant::now();
            loop {
                match uses.let_go(model).await {
                    Err(Error::Busy(why)) if since.elapsed() < WAITS_FOR_ANSWERS => {
                        if let Some(now) = self.update(&entry.download.id, |d| d.problem = Some(format!("It is downloaded. {why}"))) {
                            self.tell(&now);
                        }
                        if unless_stopped(stop, tokio::time::sleep(Duration::from_secs(2))).await.is_none() {
                            return Err(Error::Stopped(String::new()));
                        }
                    }
                    other => break other?,
                }
            }
        }
        let (into, incoming, local_id) = (PathBuf::from(&entry.download.folder), incoming_of(&entry.download), entry.download.local_id.clone());
        let old_files: Vec<String> = self.source_of(&into, &local_id).map(|s| s.files.iter().map(|f| base_name(&f.path).to_string()).collect()).unwrap_or_default();
        let new_files: Vec<String> = source.files.iter().map(|f| base_name(&f.path).to_string()).collect();
        let shape = entry.shape;
        let done = crate::aside::aside(move || {
            let aside = into.join(INCOMING).join(format!("{local_id}.before"));
            let folder = into.join(&local_id);
            // Demido ended when the old one had left and the new one was not in its place yet: it is put back first.
            for left in std::fs::read_dir(&aside).into_iter().flatten().flatten() {
                let home = into.join(left.file_name());
                if !folder.exists() && !home.exists() {
                    std::fs::rename(left.path(), home)?;
                }
            }
            let _ = std::fs::remove_dir_all(&aside);
            std::fs::create_dir_all(&aside)?;
            if folder.is_dir() || shape == Shape::Folder {
                let file = into.join(format!("{local_id}.gguf"));
                let old = if folder.is_dir() { folder.clone() } else { file };
                let away = aside.join(old.file_name().unwrap_or_default());
                std::fs::rename(&old, &away)?;
                // What is in the folder and was not downloaded with the model goes with it.
                let mut taken = Vec::new();
                let mut put = || -> std::io::Result<()> {
                    if away.is_dir() {
                        for other in std::fs::read_dir(&away)?.flatten() {
                            let name = other.file_name();
                            let known = name.to_string_lossy().into_owned();
                            if !old_files.contains(&known) && !new_files.contains(&known) {
                                std::fs::rename(other.path(), incoming.join(&name))?;
                                taken.push(name);
                            }
                        }
                    }
                    std::fs::rename(&incoming, &folder)
                };
                if let Err(e) = put() {
                    for name in taken {
                        let _ = std::fs::rename(incoming.join(&name), away.join(&name));
                    }
                    std::fs::rename(&away, &old)?;
                    return Err(e.into());
                }
            } else {
                let name = &new_files[0];
                let (at, away) = (into.join(name), aside.join(name));
                std::fs::rename(&at, &away)?;
                if let Err(e) = std::fs::rename(incoming.join(name), &at) {
                    std::fs::rename(&away, &at)?;
                    return Err(e.into());
                }
                let _ = std::fs::remove_dir(&incoming);
            }
            let _ = std::fs::remove_dir_all(&aside);
            Ok(())
        })
        .await;
        if let Some(uses) = self.uses.get() {
            uses.changed(model).await;
        }
        done
    }

    /// What was written down of where a model came from.
    pub(super) fn source_of(&self, folder: &Path, local_id: &str) -> Option<Source> {
        let all: serde_json::Map<String, Value> = std::fs::read(folder.join(SOURCES)).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
        serde_json::from_value(all.get(local_id)?.clone()).ok()
    }

    /// Writes down where a model came from, beside the models of the folder it went into. What others wrote of it there (a
    /// vision part lent to it), and of other models, stays.
    fn note_source(&self, folder: &Path, local_id: &str, source: &Source) {
        let path = folder.join(SOURCES);
        let mut all: serde_json::Map<String, Value> = crate::files::read_json_or_aside(&path).unwrap_or_default();
        let part = all.get(local_id).and_then(|old| old.get("vision_part")).cloned();
        let mut note = json!(source);
        if let Some(part) = part {
            note["vision_part"] = part;
        }
        all.insert(local_id.to_string(), note);
        if let Ok(text) = serde_json::to_vec_pretty(&all) {
            let _ = crate::files::write(&path, text);
        }
    }
}

/// The list, as `Hub` holds it.
pub(super) type List = Mutex<Vec<Entry>>;
