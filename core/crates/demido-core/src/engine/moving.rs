//! Moving models to another folder or another disk (DECISIONS K43).
//!
//! **Whole or not at all.** On the same disk a model is renamed. To another disk it is copied into the target's
//! `.incoming` first, written through to the disk, read again there and compared by its checksum, and given its name;
//! only then does the original go. Stopped, out of room or broken off anywhere before that, what was copied is deleted and
//! the model is where it was. Of several models each is moved so, one after another.
//!
//! **What runs is stopped first, and that is said.** The room is checked before anything is touched. A model that is
//! writing an answer is not moved, and one that is being moved is not loaded meanwhile.
//!
//! Where: Demido's own models folder, one of the person's (K38), or a folder that becomes one of them. What is known of a
//! model (where it came from, what was tried on it, the person's settings) goes with it: its name does not change.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use super::{Engine, INCOMING_PARTS, LocalModel};
use crate::{Error, Result, now_ms};

/// Kept free on the target's disk, beside the models.
const ROOM_TO_SPARE: u64 = 512 * 1024 * 1024;
/// How a model is called in `.incoming` while it is copied there, and while its original waits to be deleted.
const COPYING: &str = ".moving";
const LEAVING: &str = ".moved";
/// How often a window is told how it goes.
const TOLD_EVERY: Duration = Duration::from_millis(500);
const AT_A_TIME: usize = 1024 * 1024;

/// What moving some models would mean, before it is done.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct MovePlan {
    pub models: Vec<String>,
    /// The folder they go into, and whether it becomes one of the person's folders of models by this.
    pub to: String,
    pub new_folder: bool,
    /// In bytes: of them all, and what is free there.
    pub size: u64,
    pub room: Option<u64>,
    /// They stay on their disk: moved at once, needing no room.
    pub same_disk: bool,
    /// Those that are loaded, and are unloaded first.
    pub unloads: Vec<String>,
    /// The folders of the person's they leave: another program may read its models there.
    pub leaves: Vec<String>,
    /// Why it cannot be done, in words. `null`: it can.
    pub problem: Option<String>,
}

/// A move, as it goes.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Moving {
    pub models: Vec<String>,
    pub to: String,
    /// `moving`, `done`, `stopped` or `failed`.
    pub state: String,
    /// The one that is moved now.
    pub now: Option<String>,
    /// Whether it is copied (`copying`) or read again to be sure (`checking`).
    pub step: Option<String>,
    /// In bytes, of them all.
    pub total: u64,
    pub done: u64,
    /// Those that are there already.
    pub moved: Vec<String>,
    /// Those that were unloaded for it.
    pub unloaded: Vec<String>,
    pub problem: Option<String>,
    pub started_at: i64,
}

/// How a copy goes, and whether it is to stop.
#[derive(Default)]
struct Course {
    copied: AtomicU64,
    checked: AtomicU64,
    stop: AtomicBool,
}

#[derive(Default)]
pub(super) struct Moves {
    now: std::sync::Mutex<Option<Moving>>,
    course: std::sync::Mutex<Option<Arc<Course>>>,
}

fn stopped() -> Error {
    Error::Stopped("The move was stopped. The model is where it was.".into())
}

/// The files of a model, with their paths inside it. `Err`: one of them is a link to a file elsewhere.
fn files_of(path: &Path) -> Result<Vec<(PathBuf, u64)>> {
    fn walk(root: &Path, at: &Path, found: &mut Vec<(PathBuf, u64)>) -> Result<()> {
        let facts = std::fs::symlink_metadata(at)?;
        if facts.file_type().is_symlink() {
            let name = at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return Err(Error::Invalid(format!("{name} is a link to a file elsewhere, which another program may need where it is. Move it with the program it belongs to.")));
        }
        if facts.is_dir() {
            for entry in std::fs::read_dir(at)? {
                walk(root, &entry?.path(), found)?;
            }
        } else {
            found.push((at.strip_prefix(root).unwrap_or(Path::new("")).to_path_buf(), facts.len()));
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(path, path, &mut found)?;
    Ok(found)
}

/// How large a model is, all of its files. `None`: it is not there, or cannot be read.
fn size_of(path: &Path) -> Option<u64> {
    Some(files_of(path).ok()?.iter().map(|(_, size)| size).sum())
}

/// Whether two folders are on one disk, as far as the system says: then a rename moves between them.
fn on_one_disk(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev())
    }
    #[cfg(not(unix))]
    {
        let disk = |p: &Path| std::fs::canonicalize(p).ok().and_then(|p| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase()));
        disk(a).is_some() && disk(a) == disk(b)
    }
}

/// Folders models are never moved into: the system's own, the top of a disk, and a person's whole home.
fn is_no_place_for_models(dir: &Path) -> Option<&'static str> {
    if dir.parent().is_none() {
        return Some("It is the top of a disk. Choose a folder on it, or make one.");
    }
    if std::env::home_dir().and_then(|h| h.canonicalize().ok()).is_some_and(|h| h == dir) {
        return Some("It is your whole home folder. Choose a folder in it, or make one.");
    }
    #[cfg(unix)]
    let of_the_system =
        ["/usr", "/etc", "/bin", "/sbin", "/lib", "/lib64", "/boot", "/proc", "/sys", "/dev", "/run/systemd", "/System", "/Library", "/Applications"].iter().any(|s| dir.starts_with(s));
    #[cfg(not(unix))]
    let of_the_system =
        ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(std::env::var_os).filter_map(|p| std::fs::canonicalize(p).ok()).any(|s| dir.starts_with(s));
    of_the_system.then_some("It belongs to the system.")
}

/// Copies one file, told how it goes, and gives its checksum. Written through to the disk when it returns.
fn copy_file(from: &Path, to: &Path, course: &Course) -> Result<[u8; 32]> {
    let mut read = std::fs::File::open(from)?;
    let facts = read.metadata()?;
    let mut write = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let (mut hash, mut buffer) = (Sha256::new(), vec![0u8; AT_A_TIME]);
    loop {
        if course.stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let n = read.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        write.write_all(&buffer[..n])?;
        course.copied.fetch_add(n as u64, Ordering::Relaxed);
    }
    write.sync_all()?;
    if let Ok(changed) = facts.modified() {
        let _ = write.set_modified(changed);
    }
    let _ = write.set_permissions(facts.permissions());
    Ok(hash.finalize().into())
}

fn checksum(path: &Path, course: &Course) -> Result<[u8; 32]> {
    let mut read = std::fs::File::open(path)?;
    let (mut hash, mut buffer) = (Sha256::new(), vec![0u8; AT_A_TIME]);
    loop {
        if course.stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let n = read.read(&mut buffer)?;
        if n == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&buffer[..n]);
        course.checked.fetch_add(n as u64, Ordering::Relaxed);
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
}

/// Copies a model, whole, into the target's `.incoming`, and reads it again there. What was copied is deleted when it
/// does not end well.
fn copy_beside(from: &Path, to: &Path, course: &Course) -> Result<()> {
    let _ = remove(to);
    let done = (|| {
        let mut sums = Vec::new();
        for (inside, _) in files_of(from)? {
            let (a, b) = if inside.as_os_str().is_empty() { (from.to_path_buf(), to.to_path_buf()) } else { (from.join(&inside), to.join(&inside)) };
            if let Some(dir) = b.parent() {
                std::fs::create_dir_all(dir)?;
            }
            sums.push((copy_file(&a, &b, course)?, b));
        }
        for (sum, copy) in sums {
            if checksum(&copy, course)? != sum {
                return Err(Error::Invalid("What was read back from the disk is not what was written to it, so the model stays where it was. That disk may be failing.".into()));
            }
        }
        Ok(())
    })();
    if done.is_err() {
        let _ = remove(to);
    }
    done
}

/// An empty `.incoming` is not left in a folder of the person's.
fn tidy(folder: &Path) {
    let _ = std::fs::remove_dir(folder.join(INCOMING_PARTS));
}

/// Moves one model's file or folder. `Ok(Some)`: it is moved, and this of the original could not be deleted.
fn move_one(from: &Path, to: &Path, course: &Course) -> Result<Option<PathBuf>> {
    let name = from.file_name().ok_or_else(|| Error::Invalid("The model has no name.".into()))?.to_string_lossy().into_owned();
    if to.exists() {
        return Err(Error::Invalid(format!("There is a {name} in that folder already.")));
    }
    let root = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
    let (source, target) = (root(from), root(to));
    if on_one_disk(&source, &target) {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(None),
            // One disk that is several to the system: copied like any other.
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
            Err(e) => return Err(e.into()),
        }
    }
    let size: u64 = files_of(from)?.iter().map(|(_, size)| size).sum();
    if let Some(room) = crate::system::free_bytes(&target)
        && room < size + ROOM_TO_SPARE
    {
        return Err(Error::Invalid(no_room(size, room)));
    }
    let copy = target.join(INCOMING_PARTS).join(format!("{name}{COPYING}"));
    let away = source.join(INCOMING_PARTS).join(format!("{name}{LEAVING}"));
    // The original has to be able to leave: known before gigabytes are copied.
    std::fs::create_dir_all(target.join(INCOMING_PARTS))?;
    std::fs::create_dir_all(source.join(INCOMING_PARTS))?;
    let done = (|| {
        copy_beside(from, &copy, course)?;
        // Copying takes minutes: what came there meanwhile is not Demido's to write over.
        if to.exists() {
            return Err(Error::Invalid(format!("There is a {name} in that folder already.")));
        }
        // From here on it is a matter of names, each put back when the next cannot be given.
        std::fs::rename(from, &away)?;
        if let Err(e) = std::fs::rename(&copy, to) {
            std::fs::rename(&away, from)?;
            return Err(e.into());
        }
        crate::files::settle(to);
        Ok(remove(&away).is_err().then(|| away.clone()))
    })();
    if done.is_err() {
        let _ = remove(&copy);
    }
    tidy(&source);
    tidy(&target);
    done
}

fn no_room(size: u64, room: u64) -> String {
    let gb = crate::hub::gb;
    format!("There is not room for it there: it needs {}, with a little to spare, and that disk has {} free.", gb(size + ROOM_TO_SPARE), gb(room))
}

impl Engine {
    pub(super) fn root_of(&self, m: &LocalModel) -> PathBuf {
        m.folder.as_ref().map(PathBuf::from).unwrap_or_else(|| self.models_dir.clone())
    }

    /// The models on this computer as whoever downloaded them knows them (`hub::newer`).
    pub fn downloaded(&self) -> Vec<crate::hub::newer::Downloaded> {
        self.on_disk().into_iter().map(|m| crate::hub::newer::Downloaded { folder: self.root_of(&m), noted_as: Self::noted_as(&m), model: m.id }).collect()
    }

    pub fn downloaded_one(&self, id: &str) -> Result<crate::hub::newer::Downloaded> {
        self.on_disk_named(id)?;
        self.downloaded().into_iter().find(|m| m.model == id).ok_or_else(|| Error::NotFound(format!("There is no model called \"{id}\".")))
    }

    /// Why a model cannot be loaded or deleted just now: its files are being changed.
    pub(super) fn held(&self, id: &str) -> Result<()> {
        match self.held.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            Some(why) => Err(Error::Busy(format!("{id} {why}. Try again when that is done."))),
            None => Ok(()),
        }
    }

    pub(super) fn hold(&self, id: &str, why: Option<&'static str>) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        match why {
            Some(why) => held.insert(id.to_string(), why),
            None => held.remove(id),
        };
    }

    /// The folder models are to go into, as it was written, and whether it becomes a folder of models by this. Empty:
    /// Demido's own.
    fn where_to(&self, to: &str) -> Result<(PathBuf, bool)> {
        let written = to.trim();
        if written.is_empty() {
            return Ok((self.models_dir.clone(), false));
        }
        let dir = PathBuf::from(written);
        if !dir.is_absolute() {
            return Err(Error::Invalid(format!("\"{written}\" is not a whole path: give it from the top (/home/…, D:\\…).")));
        }
        let real = dir.canonicalize().ok().filter(|d| d.is_dir()).ok_or_else(|| Error::Invalid(format!("There is no folder at {written}.")))?;
        let folders = self.folders();
        if let Some(there) = folders.iter().find(|f| f.canonicalize().is_ok_and(|f| f == real)) {
            return Ok((there.clone(), false));
        }
        if let Some(why) = is_no_place_for_models(&real) {
            return Err(Error::Invalid(format!("Models are not moved to {written}. {why}")));
        }
        for f in folders.iter().filter_map(|f| f.canonicalize().ok()) {
            if real.starts_with(&f) || f.starts_with(&real) {
                let which = if real.starts_with(&f) { "is inside" } else { "holds" };
                return Err(Error::Invalid(format!("{written} {which} a folder of models Demido reads already ({}): the one would be taken for a model in the other. Choose another.", f.display())));
            }
        }
        Ok((dir, true))
    }

    /// What moving these models there would mean. Changes nothing.
    pub async fn move_plan(&self, models: &[String], to: &str) -> Result<MovePlan> {
        let mut plan = MovePlan { models: Vec::new(), to: to.trim().to_string(), new_folder: false, size: 0, room: None, same_disk: true, unloads: Vec::new(), leaves: Vec::new(), problem: None };
        let there = self.on_disk();
        let chosen: Vec<LocalModel> =
            models.iter().map(|id| there.iter().find(|m| m.id == *id).cloned().ok_or_else(|| Error::NotFound(format!("There is no model called \"{id}\".")))).collect::<Result<_>>()?;
        if chosen.is_empty() {
            return Err(Error::Invalid("Say which models to move.".into()));
        }
        let (dir, new) = match self.where_to(to) {
            Ok(found) => found,
            Err(Error::Invalid(why)) => {
                plan.models = models.to_vec();
                plan.size = chosen.iter().map(|m| m.size).sum();
                plan.problem = Some(why);
                return Ok(plan);
            }
            Err(e) => return Err(e),
        };
        (plan.to, plan.new_folder, plan.room) = (dir.display().to_string(), new, crate::system::free_bytes(&dir));
        let running = self.list().await?.models;
        let mut problem = None;
        for m in &chosen {
            let from = self.root_of(m);
            if from == dir {
                problem.get_or_insert(format!("{} is in that folder already.", m.id));
                continue;
            }
            // Two of one name in different folders are told apart by their folders: a move would give one the other's name.
            let twin = there.iter().find(|o| o.id != m.id && Self::noted_as(o).eq_ignore_ascii_case(&Self::noted_as(m)));
            if let Some(twin) = twin {
                problem.get_or_insert(format!("Another model has the same name, in {}. Delete or rename one of them first.", self.root_of(twin).display()));
            }
            if dir.join(&m.file).exists() {
                problem.get_or_insert(format!("There is a {} in that folder already.", m.file));
            }
            if let Err(e) = files_of(&self.path_of(m)) {
                problem.get_or_insert(e.to_string());
            }
            if self.writing(&m.id) > 0 {
                problem.get_or_insert(format!("{} is writing an answer. Stop it, or wait until it is done.", m.id));
            }
            if let Err(e) = self.held(&m.id) {
                problem.get_or_insert(e.to_string());
            }
            if !on_one_disk(&from, &dir) {
                plan.same_disk = false;
            }
            if running.iter().any(|r| r.id == m.id && r.state != "unloaded") {
                plan.unloads.push(m.id.clone());
            }
            if let Some(folder) = m.folder.clone().filter(|f| !plan.leaves.contains(f)) {
                plan.leaves.push(folder);
            }
            plan.models.push(m.id.clone());
            plan.size += m.size;
        }
        if !plan.same_disk
            && let Some(room) = plan.room.filter(|room| *room < plan.size + ROOM_TO_SPARE)
        {
            problem.get_or_insert(no_room(plan.size, room));
        }
        plan.problem = problem;
        Ok(plan)
    }

    /// The move that goes, or the last one of this run.
    pub fn moving(&self) -> Option<Moving> {
        self.moves.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn tell_move(&self, change: impl FnOnce(&mut Moving)) -> Option<Moving> {
        let now = {
            let mut now = self.moves.now.lock().unwrap_or_else(|e| e.into_inner());
            let m = now.as_mut()?;
            change(m);
            m.clone()
        };
        self.events.tell("model.move", now.now.as_deref(), json!(now));
        Some(now)
    }

    /// Begins to move models. Gives the move back at once; it goes on by itself.
    pub async fn start_move(self: &Arc<Self>, models: &[String], to: &str) -> Result<Moving> {
        let plan = self.move_plan(models, to).await?;
        if let Some(why) = plan.problem {
            return Err(Error::Invalid(why));
        }
        let dir = PathBuf::from(&plan.to);
        let course = Arc::new(Course::default());
        let begun = {
            let mut now = self.moves.now.lock().unwrap_or_else(|e| e.into_inner());
            if now.as_ref().is_some_and(|m| m.state == "moving") {
                return Err(Error::Busy("Models are being moved already. Wait until that is done, or stop it.".into()));
            }
            let begun = Moving {
                models: plan.models.clone(),
                to: plan.to.clone(),
                state: "moving".into(),
                now: None,
                step: None,
                total: plan.size,
                done: 0,
                moved: Vec::new(),
                unloaded: plan.unloads,
                problem: None,
                started_at: now_ms(),
            };
            *now = Some(begun.clone());
            *self.moves.course.lock().unwrap_or_else(|e| e.into_inner()) = Some(course.clone());
            begun
        };
        if plan.new_folder
            && let Err(e) = self.add_folder(&dir)
        {
            self.tell_move(|m| (m.state, m.problem) = ("failed".into(), Some(e.to_string())));
            return Err(e);
        }
        let engine = self.clone();
        tokio::spawn(async move { engine.move_all(plan.models, dir, course).await });
        Ok(begun)
    }

    /// Adds a folder to those of the person's that are read for models.
    fn add_folder(&self, dir: &Path) -> Result<()> {
        let written = self.settings.value::<String>("models.folders").unwrap_or_default();
        let folders = std::env::split_paths(written.trim()).filter(|d| !d.as_os_str().is_empty()).chain([dir.to_path_buf()]);
        let joined = std::env::join_paths(folders).map_err(|_| Error::Invalid("The folder's path has the character that separates paths in it: it cannot be listed.".into()))?;
        self.settings.set("models.folders", json!(joined.to_string_lossy()))?;
        Ok(())
    }

    /// Stops the move that goes. The model it is at stays where it was; those that are there already stay there.
    pub fn stop_move(&self) -> Option<Moving> {
        if let Some(course) = self.moves.course.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            course.stop.store(true, Ordering::Relaxed);
        }
        self.moving()
    }

    async fn move_all(self: Arc<Self>, models: Vec<String>, dir: PathBuf, course: Arc<Course>) {
        let mut before = 0u64;
        let mut left_over = Vec::new();
        let mut ended = Ok(());
        for id in &models {
            self.hold(id, Some("is being moved to another folder"));
            let result = self.move_named(id, &dir, &course, before).await;
            self.hold(id, None);
            match result {
                Ok((size, left)) => {
                    before += size;
                    left_over.extend(left);
                    self.tell_move(|m| {
                        m.moved.push(id.clone());
                        (m.done, m.step) = (before, None);
                    });
                    let _ = self.events.append("model.moved", Some(id), json!({ "to": dir.display().to_string() }));
                }
                Err(e) => {
                    ended = Err((id.clone(), e));
                    break;
                }
            }
        }
        self.folders_changed().await;
        let left = (!left_over.is_empty()).then(|| {
            let at = left_over.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
            format!("They are moved, but this of the originals could not be deleted: {at}. Delete it yourself to have its room back.")
        });
        let (state, problem) = match &ended {
            Ok(()) => ("done", left),
            Err((_, Error::Stopped(_))) => ("stopped", None),
            Err((id, e)) => ("failed", Some(format!("{id} was not moved, and is where it was. {e}"))),
        };
        if let Err((id, _)) = &ended
            && state == "failed"
        {
            let _ = self.events.append("model.move.failed", Some(id), json!({ "to": dir.display().to_string(), "problem": problem }));
        }
        self.tell_move(|m| (m.state, m.problem, m.now, m.step) = (state.into(), problem, None, None));
    }

    /// Moves one model, and all that is written down of it. Its size, and what of the original could not be deleted.
    async fn move_named(&self, id: &str, dir: &Path, course: &Arc<Course>, before: u64) -> Result<(u64, Option<PathBuf>)> {
        let m = self.on_disk_named(id)?;
        if course.stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        if self.writing(id) > 0 {
            return Err(Error::Busy("It is writing an answer.".into()));
        }
        self.tell_move(|now| (now.now, now.step) = (Some(id.to_string()), Some("copying".into())));
        // Unloaded first, and waited for: a file a program has open cannot be moved on Windows.
        self.unload_and_wait(id, "it is being moved").await;
        let was = self.identity(&m);
        let (from, to, source) = (self.path_of(&m), dir.join(&m.file), self.root_of(&m));
        course.copied.store(0, Ordering::Relaxed);
        course.checked.store(0, Ordering::Relaxed);
        let work = {
            let (from, to, course) = (from.clone(), to.clone(), course.clone());
            crate::aside::aside(move || move_one(&from, &to, &course))
        };
        tokio::pin!(work);
        let left = loop {
            tokio::select! {
                done = &mut work => break done?,
                () = tokio::time::sleep(TOLD_EVERY) => {
                    // Copying and reading again are half of the work each.
                    let (copied, checked) = (course.copied.load(Ordering::Relaxed), course.checked.load(Ordering::Relaxed));
                    self.tell_move(|now| (now.done, now.step) = (before + (copied + checked) / 2, Some(if checked > 0 { "checking" } else { "copying" }.into())));
                }
            }
        };
        self.carry_note(&source, dir, &Self::noted_as(&m));
        self.headers.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.ffns.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Ok(now) = self.on_disk_named(id) {
            self.known.same(id, was, self.identity(&now));
        }
        Ok((m.size, left))
    }

    /// What was written down of a model beside it (where it came from) goes with it, with a word that Demido put it
    /// there: such a one it may delete in a folder of the person's (`LocalModel::deletable`).
    fn carry_note(&self, from: &Path, to: &Path, noted_as: &str) {
        let read = |dir: &Path| -> serde_json::Map<String, Value> { crate::files::read_json_or_aside(&dir.join(".sources.json")).unwrap_or_default() };
        let write = |dir: &Path, all: &serde_json::Map<String, Value>| {
            let path = dir.join(".sources.json");
            let done = if all.is_empty() { std::fs::remove_file(&path) } else { serde_json::to_vec_pretty(all).map_err(std::io::Error::other).and_then(|text| crate::files::write(&path, text)) };
            if let Err(e) = done {
                tracing::warn!("Where a model came from could not be written down beside it: {e}");
            }
        };
        let mut old = read(from);
        let noted = old.remove(noted_as);
        let was_noted = noted.is_some();
        let mut note = noted.unwrap_or_else(|| json!({}));
        if let Some(note) = note.as_object_mut() {
            note.remove("moved_at");
            if to != self.models_dir {
                note.insert("moved_at".into(), json!(now_ms()));
            }
        }
        if note.as_object().is_none_or(|n| !n.is_empty()) {
            let mut new = read(to);
            new.insert(noted_as.to_string(), note);
            write(to, &new);
        }
        if was_noted {
            write(from, &old);
        }
    }

    /// What a move left when Demido ended in the middle of it: half a copy is deleted, an original on its way out is
    /// deleted when its copy is there, and put back when it is not. Called once, by the server as it starts.
    pub async fn finish_moves(&self) {
        let folders = self.folders();
        let _ = crate::aside::aside(move || {
            let mut leaving = Vec::new();
            for folder in &folders {
                for entry in std::fs::read_dir(folder.join(INCOMING_PARTS)).into_iter().flatten().flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if let Some(own) = name.strip_suffix(LEAVING) {
                        leaving.push((folder.clone(), entry.path(), own.to_string()));
                    }
                }
            }
            for (folder, path, own) in leaving {
                // Its copy has its name and its size. Another model of that name is none, and nothing is put over it.
                let size = size_of(&path);
                if size.is_some() && folders.iter().any(|f| size_of(&f.join(&own)) == size) {
                    let _ = remove(&path);
                } else if !folder.join(&own).exists() {
                    let _ = std::fs::rename(&path, folder.join(&own));
                }
            }
            for folder in &folders {
                for entry in std::fs::read_dir(folder.join(INCOMING_PARTS)).into_iter().flatten().flatten() {
                    if entry.file_name().to_string_lossy().ends_with(COPYING) {
                        let _ = remove(&entry.path());
                    }
                }
                tidy(folder);
            }
            Ok(())
        })
        .await;
    }
}

impl crate::hub::Uses for Engine {
    fn let_go<'a>(&'a self, model: &'a str) -> futures_util::future::BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if self.writing(model) > 0 {
                return Err(Error::Busy(format!("{model} is writing an answer: the newer version takes its place when that is done.")));
            }
            self.held(model)?;
            self.hold(model, Some("is being replaced by its newer version"));
            self.unload_and_wait(model, "a newer version takes its place").await;
            Ok(())
        })
    }

    fn changed<'a>(&'a self, model: &'a str) -> futures_util::future::BoxFuture<'a, ()> {
        Box::pin(async move {
            self.hold(model, None);
            self.headers.lock().unwrap_or_else(|e| e.into_inner()).remove(model);
            self.ffns.lock().unwrap_or_else(|e| e.into_inner()).remove(model);
            self.folders_changed().await;
        })
    }
}

/// How long a move is looked at in a test, or by the command line.
impl Engine {
    pub async fn wait_for_move(&self, at_most: Duration) -> Option<Moving> {
        let since = Instant::now();
        while since.elapsed() < at_most {
            match self.moving() {
                Some(m) if m.state != "moving" => return Some(m),
                None => return None,
                _ => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn course() -> Course {
        Course::default()
    }

    #[test]
    fn a_copy_is_whole_and_checked_or_there_is_none() {
        let dir = TempDir::new("demido-move-copy");
        let (from, to) = (dir.join("m"), dir.join("copy"));
        std::fs::create_dir_all(from.join("inner")).unwrap();
        std::fs::write(from.join("a.gguf"), vec![7u8; 3 * AT_A_TIME + 5]).unwrap();
        std::fs::write(from.join("inner/b.gguf"), b"bb").unwrap();
        let c = course();
        copy_beside(&from, &to, &c).unwrap();
        assert_eq!(std::fs::read(to.join("inner/b.gguf")).unwrap(), b"bb");
        assert_eq!(std::fs::metadata(to.join("a.gguf")).unwrap().len(), 3 * AT_A_TIME as u64 + 5);
        assert_eq!(std::fs::metadata(to.join("a.gguf")).unwrap().modified().unwrap(), std::fs::metadata(from.join("a.gguf")).unwrap().modified().unwrap());
        let size = 3 * AT_A_TIME as u64 + 7;
        assert_eq!((c.copied.load(Ordering::Relaxed), c.checked.load(Ordering::Relaxed)), (size, size));
        // Stopped: nothing is left of it.
        let c = course();
        c.stop.store(true, Ordering::Relaxed);
        assert!(matches!(copy_beside(&from, &to, &c), Err(Error::Stopped(_))));
        assert!(!to.exists() && from.join("a.gguf").exists());
    }

    /// `/dev/shm` is another disk than the temporary folder to Linux.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_that_came_there_while_it_was_copied_is_not_written_over() {
        let (here, there) = (TempDir::new("demido-move-late"), PathBuf::from(format!("/dev/shm/demido-move-late-{}", uuid::Uuid::new_v4())));
        std::fs::create_dir(&there).unwrap();
        if on_one_disk(&here, &there) {
            std::fs::remove_dir(&there).unwrap();
            return;
        }
        let (from, to) = (here.join("m.gguf"), there.join("m.gguf"));
        std::fs::write(&from, vec![7u8; 40 * 1024 * 1024]).unwrap();
        let c = course();
        let done = std::thread::scope(|s| {
            let moving = s.spawn(|| move_one(&from, &to, &c));
            while c.copied.load(Ordering::Relaxed) == 0 && !moving.is_finished() {
                std::thread::yield_now();
            }
            std::fs::write(&to, b"another program's").unwrap();
            moving.join().unwrap()
        });
        let (kept, left) = (std::fs::read(&to).unwrap(), std::fs::read_dir(&there).unwrap().count());
        std::fs::remove_dir_all(&there).unwrap();
        assert_eq!(kept, b"another program's");
        assert!(done.unwrap_err().to_string().contains("There is a m.gguf in that folder already"));
        assert!(from.exists() && !here.join(INCOMING_PARTS).exists() && left == 1, "the model is where it was, and nothing is left of the copy");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_file_elsewhere_is_not_moved() {
        let dir = TempDir::new("demido-move-link");
        std::fs::write(dir.join("real.gguf"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("real.gguf"), dir.join("m.gguf")).unwrap();
        assert!(files_of(&dir.join("m.gguf")).unwrap_err().to_string().contains("is a link to a file elsewhere"));
    }

    #[test]
    fn a_whole_disk_a_home_and_the_systems_folders_are_no_place_for_models() {
        assert!(is_no_place_for_models(Path::new("/")).is_some());
        #[cfg(unix)]
        assert!(is_no_place_for_models(Path::new("/usr/share")).is_some());
        assert!(is_no_place_for_models(&std::env::home_dir().unwrap().canonicalize().unwrap()).is_some());
        assert!(is_no_place_for_models(&std::env::temp_dir().join("models")).is_none());
    }
}
