//! A vault in Demido's folder kept in step with an Obsidian vault elsewhere, both ways (DECISIONS I10, research note
//! 46), and a vault imported by copying it.
//!
//! For each file Demido remembers its version on both sides when they were last the same (`vault_sync`). A file
//! changed on one side since is copied to the other; one deleted there is deleted on the other side too, never for
//! good: into Demido's kept deleted files on Demido's side, into the vault's own `.trash` (Obsidian's) on the other. A
//! file changed on both sides is kept as both: Demido's side's as it is, the other's beside it on both sides as
//! "Name (conflict, date).md". A change wins over a deletion. Obsidian's settings (`.obsidian/`), its trash and any
//! other folder whose name starts with a dot are left alone.
//!
//! **A file that cannot be seen is not a deleted one.** The other vault may be on a disk that is not attached, a
//! network folder that is down, or behind a folder that cannot be read, and each of those looks much like a person who
//! deleted everything. So a pass looks first and does after:
//!
//! - A folder that is not there, or cannot be read, stops the pass before it starts ([`Held`]), and in the middle of
//!   it: both are looked at again before each file is touched, and it must still be the same folder.
//! - A folder with nothing at all in it where there were files (the place a disk is attached to, with no disk), and
//!   more deletions at once than a person makes by hand, stop the pass too, and the person is asked. Their yes is for
//!   the files they were shown, and no others.
//! - A file or a folder inside that cannot be read is left as it is on both sides, and said ([`Left`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::db::Db;
use crate::files::{self, Who};
use crate::{Error, Result, now_ms};

/// What a pass did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Stepped {
    /// Copied from the other vault into Demido's, by path.
    pub came: Vec<String>,
    /// Copied from Demido's vault into the other.
    pub went: Vec<String>,
    /// Deleted in Demido's vault (kept, to be put back) because they were deleted in the other.
    pub deleted_here: Vec<String>,
    /// Moved to the other vault's `.trash` because they were deleted in Demido's.
    pub deleted_there: Vec<String>,
    /// The copies made of files changed on both sides: the other side's version, beside the file, on both sides.
    pub conflicts: Vec<String>,
    /// What could not be kept in step, and was left as it is on both sides.
    pub left: Vec<Left>,
    /// Why the pass stopped, when it did.
    pub held: Option<Held>,
    /// Whether every file was looked at, and not only some.
    #[serde(skip)]
    pub whole: bool,
}

impl Stepped {
    pub fn is_empty(&self) -> bool {
        self.came.is_empty() && self.went.is_empty() && self.deleted_here.is_empty() && self.deleted_there.is_empty() && self.conflicts.is_empty()
    }
}

/// A file or a folder a pass left as it is on both sides, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Left {
    pub path: String,
    /// In a few words, after the path: "your user may not read or change it".
    pub why: String,
}

/// Why a vault is not being kept in step now. Nothing is copied or deleted while it is held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Held {
    /// `missing`: one of the two folders is not there. `unreadable`: it is, and cannot be read. Both go on by
    /// themselves when it is back. `empty`: there is nothing at all in a folder that held files. `many`: more files are
    /// gone at once than are deleted without asking. These two go on when the files are back, or with the person's yes.
    pub why: String,
    /// The side it is about: `here` (Demido's vault) or `there` (the other).
    pub side: String,
    /// What happened and what to do, for the person.
    pub message: String,
    /// How many files going on would delete in Demido's vault, and in the other.
    pub deletes_here: usize,
    pub deletes_there: usize,
    /// Some of them, by path: the first twenty.
    pub some: Vec<String>,
    /// What going on is asked with (`POST /places/{id}/step?go_on=`): the yes is for these files, as they were shown.
    /// None when there is nothing to say yes to.
    pub go_on: Option<String>,
}

/// How keeping a vault in step stands, since the server started.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct InStep {
    /// Why it is held, when it is.
    pub held: Option<Held>,
    /// What is not in step because it could not be read or written: at most fifty.
    pub left: Vec<Left>,
    /// How many there are in all.
    pub left_in_all: usize,
    /// When the last pass was made (ms).
    pub at: i64,
}

/// One of the two vaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Here,
    There,
}

impl Side {
    fn word(self) -> &'static str {
        match self {
            Side::Here => "here",
            Side::There => "there",
        }
    }
    fn other(self) -> Self {
        match self {
            Side::Here => Side::There,
            Side::There => Side::Here,
        }
    }
    /// Where what is deleted on this side goes.
    fn kept(self) -> &'static str {
        match self {
            Side::Here => "kept for 30 days, to be put back",
            Side::There => "moved to its .trash folder",
        }
    }
}

/// The files a pass would delete, each with the side it would be deleted on.
type Removals = BTreeSet<(Side, String)>;

/// A file as it is on one side.
#[derive(Clone, Debug, PartialEq)]
enum Found {
    There(String),
    Folder,
    /// Not there, for certain.
    Gone,
    /// It cannot be told: this is never taken for gone.
    Unknown(String),
}

impl Found {
    fn version(&self) -> Option<&str> {
        match self {
            Found::There(v) => Some(v),
            _ => None,
        }
    }
}

/// Why something could not be done to a file, in words that fit after its path.
pub fn said(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => "your user may not read or change it".into(),
        io::ErrorKind::StorageFull => "the disk is full".into(),
        io::ErrorKind::ReadOnlyFilesystem => "its disk can only be read".into(),
        _ => e.to_string(),
    }
}

/// Each file's version, remembered by its size and when it last changed, so that a file is read again only when one
/// of them did.
#[derive(Default)]
struct Versions {
    seen: HashMap<PathBuf, (u64, SystemTime, String)>,
}

impl Versions {
    fn of(&mut self, file: &Path) -> Found {
        let meta = match std::fs::metadata(file) {
            Ok(m) if m.is_file() => m,
            Ok(_) => return Found::Folder,
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Self::gone(file),
            Err(e) => return Found::Unknown(said(&e)),
        };
        let (size, modified) = (meta.len(), meta.modified().ok());
        if let (Some((s, m, v)), Some(modified)) = (self.seen.get(file), modified)
            && *s == size
            && *m == modified
        {
            return Found::There(v.clone());
        }
        match std::fs::File::open(file).and_then(|mut f| carried(&mut f, &mut io::sink())) {
            Ok(version) => {
                // Some disks note the time to two seconds only: a file changed just now may change again without
                // looking changed, so it is read again until it has settled.
                if let Some(modified) = modified.filter(|m| m.elapsed().is_ok_and(|ago| ago > Duration::from_secs(3))) {
                    self.seen.insert(file.to_path_buf(), (size, modified, version.clone()));
                }
                Found::There(version)
            }
            Err(e) => Found::Unknown(said(&e)),
        }
    }

    /// Nothing answers to that name. That is a deleted file, unless something says otherwise.
    fn gone(file: &Path) -> Found {
        if file.symlink_metadata().is_ok() {
            return Found::Unknown("it is a link to something that is not there".into());
        }
        // A file iCloud took off the computer to save room leaves this in its place.
        if let Some(name) = file.file_name()
            && file.with_file_name(format!(".{}.icloud", name.to_string_lossy())).symlink_metadata().is_ok()
        {
            return Found::Unknown("it is in iCloud, and not on this computer now".into());
        }
        Found::Gone
    }
}

/// Copies what one reads into the other, and says the version of what was read.
fn carried(from: &mut impl Read, to: &mut impl Write) -> io::Result<String> {
    let (mut hash, mut part) = (Sha256::new(), vec![0; 128 * 1024]);
    loop {
        let n = match from.read(&mut part) {
            Ok(0) => return Ok(crate::folder::version_from(&hash.finalize())),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hash.update(&part[..n]);
        to.write_all(&part[..n])?;
    }
}

fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// What is in a folder: its files, but those in the skipped folders, and what in it cannot be read, each by path from
/// it, with `/`.
#[derive(Default)]
struct Look {
    files: BTreeSet<String>,
    shut: BTreeMap<String, String>,
}

impl Look {
    /// Adds what is under `rel` (empty: everything) in a vault.
    fn under(&mut self, root: &Path, rel: &str) {
        let mut stack = vec![rel.to_string()];
        while let Some(rel) = stack.pop() {
            let entries = match std::fs::read_dir(root.join(&rel)) {
                Ok(entries) => entries,
                // Gone since it was listed: its files are looked for one by one.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    self.shut.insert(rel, said(&e));
                    continue;
                }
            };
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    // The list broke off: what was not listed cannot be told from what is not there.
                    Err(e) => {
                        self.shut.insert(rel.clone(), said(&e));
                        break;
                    }
                };
                let name = entry.file_name();
                let shown = name.to_string_lossy();
                if skipped(&shown) {
                    continue;
                }
                let path = if rel.is_empty() { shown.to_string() } else { format!("{rel}/{shown}") };
                if name.to_str().is_none() {
                    self.shut.insert(path, "its name is not written in a way Demido can read".into());
                    continue;
                }
                match entry.file_type() {
                    Ok(t) if t.is_dir() => stack.push(path),
                    Ok(t) if t.is_file() => {
                        self.files.insert(path);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.shut.insert(path, said(&e));
                    }
                }
            }
        }
    }

    /// Whether a path is in something that cannot be read (or is it).
    fn hides(&self, path: &str) -> bool {
        !self.shut.is_empty() && (self.shut.contains_key("") || self.shut.contains_key(path) || path.match_indices('/').any(|(at, _)| self.shut.contains_key(&path[..at])))
    }
}

/// What tells a folder from another put in its place: the disk it is on (a disk attached where another was, or the bare
/// folder a disk is attached to), and its number there.
pub type Identity = (u64, u64);

pub fn identity(folder: &Path) -> io::Result<Identity> {
    let meta = std::fs::metadata(folder)?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    Ok((meta.created().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64), 0))
}

/// Which attaching of a disk a folder is seen through, where the system tells. A disk taken out and put back, or a folder
/// on the network that came back by itself, can have the very [`Identity`] it had: what watched it before hears nothing.
#[cfg(target_os = "linux")]
pub fn attached(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut at = std::mem::MaybeUninit::<libc::statx>::zeroed();
    // SAFETY: `path` ends with a zero and `at` is as large as the call writes; all zeros is a valid `statx`.
    let at = unsafe {
        if libc::statx(libc::AT_FDCWD, path.as_ptr(), 0, libc::STATX_MNT_ID | libc::STATX_MNT_ID_UNIQUE, at.as_mut_ptr()) != 0 {
            return None;
        }
        at.assume_init()
    };
    // The number given once and never again since Linux 6.8; before it, one that may come again.
    (at.stx_mask & (libc::STATX_MNT_ID | libc::STATX_MNT_ID_UNIQUE) != 0).then_some(at.stx_mnt_id)
}
#[cfg(not(target_os = "linux"))]
pub fn attached(_: &Path) -> Option<u64> {
    None
}

/// Whether there is nothing at all in a folder, hidden or not.
pub fn is_bare(folder: &Path) -> io::Result<bool> {
    Ok(std::fs::read_dir(folder)?.next().transpose()?.is_none())
}

/// Whether two paths are one file: on a disk that takes `note.md` and `Note.md` for the same name.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((a.symlink_metadata(), b.symlink_metadata()), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
    }
    #[cfg(not(unix))]
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Copies a file of one vault into another, whole or not at all, and only if it is still the version `want`. The
/// folders on the way are made, but never the vault's own folder: it is not there when its disk is not.
fn carry(from: &Path, to_root: &Path, rel: &str, want: &str) -> io::Result<()> {
    if let Some((folders, _)) = rel.rsplit_once('/') {
        let mut at = to_root.to_path_buf();
        for part in folders.split('/') {
            at.push(part);
            match std::fs::create_dir(&at) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                made => made?,
            }
        }
    }
    let to = to_root.join(rel);
    let mut source = std::fs::File::open(from)?;
    // A new file that only this user may read where it comes from is as private where it goes.
    #[cfg(unix)]
    let private = {
        use std::os::unix::fs::MetadataExt;
        source.metadata()?.mode() & 0o077 == 0 && !to.exists()
    };
    #[cfg(not(unix))]
    let private = false;
    files::put(&to, if private { Who::OnlyMe } else { Who::AsItWas }, |out| {
        if carried(&mut source, out)? == want { Ok(()) } else { Err(io::Error::other("it changed while it was copied, and is taken at the next pass")) }
    })
}

/// What an import copied.
#[derive(Debug, Default, PartialEq)]
pub struct Copied {
    pub files: usize,
    /// What could not be read, and so is not in the copy.
    pub left: Vec<Left>,
}

/// Copies a vault into a folder of Demido's: every file but Obsidian's settings, its trash and the other skipped ones.
/// What cannot be read is said; a vault that goes away meanwhile is an error.
pub fn copy_vault(from: &Path, to: &Path) -> Result<Copied> {
    let away = |e: io::Error| Error::NotFound(format!("{} cannot be read: {}. Nothing was imported.", from.display(), said(&e)));
    let first = identity(from).map_err(away)?;
    let (mut look, mut versions) = (Look::default(), Versions::default());
    look.under(from, "");
    if let Some(why) = look.shut.get("") {
        return Err(Error::NotFound(format!("{} cannot be read: {why}. Nothing was imported.", from.display())));
    }
    let mut out = Copied { files: 0, left: look.shut.iter().map(|(path, why)| Left { path: path.clone(), why: why.clone() }).collect() };
    for rel in &look.files {
        let file = from.join(rel);
        let done = match versions.of(&file) {
            Found::There(v) => carry(&file, to, rel, &v).map_err(|e| said(&e)),
            Found::Unknown(why) => Err(why),
            Found::Gone | Found::Folder => Err("it was moved or deleted while the vault was copied".into()),
        };
        match done {
            Ok(()) => out.files += 1,
            Err(why) => {
                if identity(from).map_err(away)? != first {
                    return Err(away(io::Error::other("its disk went away")));
                }
                out.left.push(Left { path: rel.clone(), why });
            }
        }
    }
    Ok(out)
}

/// The name of the copy kept of a file changed on both sides: "Name (conflict, 2026-12-07 2130).md".
pub fn conflict_name(path: &str, now_ms: i64) -> String {
    let when = jiff::Timestamp::from_millisecond(now_ms).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H%M").to_string()).unwrap_or_default();
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(f, n)| (f, n));
    let (stem, ext) = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or((name, ""), |(s, e)| (s, e));
    let named = if ext.is_empty() { format!("{stem} (conflict, {when})") } else { format!("{stem} (conflict, {when}).{ext}") };
    if folder.is_empty() { named } else { format!("{folder}/{named}") }
}

/// The same name with a number: "Name (conflict, 2026-12-07 2130) 2.md".
fn numbered(path: &str, n: usize) -> String {
    let (folder, name) = path.rsplit_once('/').map_or((String::new(), path), |(f, n)| (format!("{f}/"), n));
    let (stem, ext) = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    format!("{folder}{stem} {n}{ext}")
}

/// Moves a file into a vault's own trash (`.trash`, as Obsidian does), beside any of the same name there.
fn into_trash(root: &Path, rel: &str) -> io::Result<()> {
    let (from, trash) = (root.join(rel), root.join(".trash"));
    let mut to = trash.join(rel);
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = trash.join(numbered(rel, n));
        n += 1;
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&from, &to).or_else(|_| files::copy(&from, &to).and_then(|_| std::fs::remove_file(&from)))
}

/// Gives a file, and the folders it is in, the small and capital letters it has on the other side.
fn recase(root: &Path, from: &str, to: &str) -> io::Result<()> {
    let mut at = root.to_path_buf();
    for (old, new) in from.split('/').zip(to.split('/')) {
        if old != new {
            std::fs::rename(at.join(old), at.join(new))?;
        }
        at.push(new);
    }
    Ok(())
}

/// Each file's version on Demido's side and on the other, when they were last the same.
type Remembered = BTreeMap<String, (Option<String>, Option<String>)>;

fn remembered(db: &Db, place: &str) -> Result<Remembered> {
    db.with(|c| {
        let mut q = c.prepare("SELECT path, here, there FROM vault_sync WHERE place_id = ?1")?;
        let rows = q.query_map([place], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?))))?;
        rows.collect()
    })
}

fn remember(db: &Db, place: &str, path: &str, version: Option<&str>) -> Result<()> {
    db.with(|c| match version {
        Some(v) => c.execute(
            "INSERT INTO vault_sync (place_id, path, here, there) VALUES (?1, ?2, ?3, ?3) ON CONFLICT (place_id, path) DO UPDATE SET here = ?3, there = ?3",
            rusqlite::params![place, path, v],
        ),
        None => c.execute("DELETE FROM vault_sync WHERE place_id = ?1 AND path = ?2", rusqlite::params![place, path]),
    })?;
    Ok(())
}

/// Remembers every file of a vault as the same on both sides: after an import, where both are copies.
pub fn remember_all(db: &Db, place: &str, here: &Path, memory: &mut Memory) -> Result<()> {
    let mut look = Look::default();
    look.under(here, "");
    for rel in &look.files {
        if let Found::There(v) = memory.versions.of(&here.join(rel)) {
            remember(db, place, rel, Some(&v))?;
        }
    }
    Ok(())
}

/// What is kept in mind of a vault from one pass to the next.
#[derive(Default)]
pub struct Memory {
    versions: Versions,
    /// The last pass was held: the next one looks at every file, for what happened meanwhile.
    held: bool,
    /// What the person was asked about: the word their yes comes with, and the files it is for.
    asked: Option<(String, Removals)>,
    /// What was deleted not long ago: a vault that goes a few files at a time goes all the same.
    lately: Vec<(Instant, usize)>,
    /// A test's: called before each file is touched.
    #[cfg(test)]
    before_each: Option<Box<dyn FnMut() + Send>>,
}

/// How far back what was deleted counts with what would be.
const LATELY: Duration = Duration::from_secs(600);

/// Whether so many deletions at once, of so many files, are asked about first: more than ten that are over a fifth of
/// the vault, more than a hundred, or all there is.
fn many(gone: usize, of: usize) -> bool {
    gone > 100 || (gone > 10 && gone * 5 > of) || (gone > 3 && gone >= of)
}

/// What is to be done about a file.
#[derive(Debug)]
enum What {
    /// From Demido's side to the other, or the other way.
    Copy(Side),
    /// Deleted on this side, for it is gone from the other.
    Delete(Side),
    /// Its name differs from the other side's only in small and capital letters, and this side takes the two for one.
    Recase(Side, String),
    /// Changed on both sides.
    Both,
}

struct Planned {
    path: String,
    here: Found,
    there: Found,
    what: What,
    /// A deletion that only follows a move: what was in the file is under another name now, on the side it is gone from.
    moved: bool,
}

/// A folder renamed is as many files gone as it holds, and as many new ones with the same in them: nothing is lost.
fn find_moved(plan: &mut [Planned]) {
    let of = |p: &Planned, side: Side| if side == Side::Here { &p.here } else { &p.there }.version().map(str::to_string);
    let new: BTreeSet<(Side, String)> = plan.iter().filter_map(|p| if let What::Copy(from) = p.what { of(p, from).map(|v| (from, v)) } else { None }).collect();
    for p in plan.iter_mut() {
        if let What::Delete(side) = p.what {
            p.moved = of(p, side).is_some_and(|v| new.contains(&(side.other(), v)));
        }
    }
}

/// The two vaults of a pass, and where what is deleted on Demido's side is kept.
pub struct Pass<'a> {
    pub db: &'a Db,
    pub place: &'a str,
    pub here: &'a Path,
    pub there: &'a Path,
    pub kept_in: &'a Path,
}

fn how_many(n: usize) -> String {
    if n == 1 { "1 file".into() } else { format!("{n} files") }
}

impl Pass<'_> {
    fn root(&self, side: Side) -> &Path {
        match side {
            Side::Here => self.here,
            Side::There => self.there,
        }
    }

    /// The disks both folders are on, as they are now; or which of the two cannot be looked at, and why. (Not the
    /// folders' own numbers: some network folders give a new one from time to time.)
    fn stand(&self) -> std::result::Result<[u64; 2], (Side, io::Error)> {
        let of = |side: Side| {
            let root = self.root(side);
            identity(root).and_then(|id| is_bare(root).map(|_| id.0)).map_err(|e| (side, e))
        };
        Ok([of(Side::Here)?, of(Side::There)?])
    }

    /// Held for a folder that is not there, or cannot be read.
    fn away(&self, side: Side, e: &io::Error) -> Held {
        let missing = matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory);
        let what = if missing { "is not there now: its disk is not attached, or the folder was moved or deleted".to_string() } else { format!("cannot be read now ({})", said(e)) };
        Held {
            why: if missing { "missing" } else { "unreadable" }.into(),
            side: side.word().into(),
            message: format!("{} {what}. Until it is back nothing is copied or deleted, and then keeping in step goes on by itself.", self.root(side).display()),
            deletes_here: 0,
            deletes_there: 0,
            some: Vec::new(),
            go_on: None,
        }
    }

    /// Asks the person first: `bare` is the side with nothing in it, if one has.
    fn ask(&self, removals: &Removals, bare: Option<Side>, held_before: usize) -> (Held, String) {
        let on = |side: Side| removals.iter().filter(|(s, _)| *s == side).count();
        let (deletes_here, deletes_there) = (on(Side::Here), on(Side::There));
        // What is deleted on one side is gone from the other.
        let side = bare.unwrap_or(if deletes_here >= deletes_there { Side::There } else { Side::Here });
        let (gone_from, other) = (self.root(side).display(), self.root(side.other()).display());
        let message = match bare {
            Some(_) if removals.is_empty() => {
                format!("{gone_from} is empty, and it held {} before. Its disk may not be attached. If it is right as it is, go on: what is in {other} is copied into it.", how_many(held_before))
            }
            Some(_) => format!(
                "{gone_from} is empty, and it held {} before. Its disk may not be attached, so nothing was deleted. If you emptied it yourself, go on: {} will be deleted from {other} too ({}).",
                how_many(held_before),
                how_many(removals.len()),
                side.other().kept()
            ),
            None if deletes_here > 0 && deletes_there > 0 => format!(
                "Gone from {}: {}. Gone from {}: {}. That is a lot at once, so nothing was deleted yet. If you deleted them yourself, go on: each will be deleted on the other side too ({} in Demido's vault, {} in the other).",
                self.there.display(),
                how_many(deletes_here),
                self.here.display(),
                how_many(deletes_there),
                Side::Here.kept(),
                Side::There.kept()
            ),
            None => format!(
                "{} gone from {gone_from}. That is a lot at once, so nothing was deleted in {other} yet. If you deleted them yourself, go on: they will be deleted there too ({}). If not, put them back, and keeping in step goes on by itself.",
                if removals.len() == 1 { "1 file is".to_string() } else { format!("{} are", how_many(removals.len())) },
                side.other().kept()
            ),
        };
        let listed: String = removals.iter().map(|(s, p)| format!("{}\t{p}\n", s.word())).chain([format!("{:?}", bare)]).collect();
        let token = crate::folder::version_of(listed.as_bytes()).trim_matches('"').to_string();
        let held = Held {
            why: if bare.is_some() { "empty" } else { "many" }.into(),
            side: side.word().into(),
            message,
            deletes_here,
            deletes_there,
            some: removals.iter().take(20).map(|(_, p)| p.clone()).collect(),
            go_on: Some(token.clone()),
        };
        (held, token)
    }

    /// One pass: the files under `only` (each a file or a folder, from either vault's root), or every file of both.
    /// `go_on` is the person's yes to what a pass before was held for.
    pub fn run(&self, only: Option<&[String]>, go_on: Option<&str>, memory: &mut Memory) -> Result<Stepped> {
        let state = remembered(self.db, self.place)?;
        let mut out = Stepped::default();
        let stood = match self.stand() {
            Ok(stood) => stood,
            Err((side, e)) => {
                memory.held = true;
                out.held = Some(self.away(side, &e));
                return Ok(out);
            }
        };
        // The one of the two with nothing in it: to be asked about, where files were in step before.
        let bare_now = || match (is_bare(self.here), is_bare(self.there)) {
            (Ok(true), Ok(false)) => Some(Side::Here),
            (Ok(false), Ok(true)) => Some(Side::There),
            _ => None,
        };
        let began_bare = bare_now();
        let bare = began_bare.filter(|_| !state.is_empty());
        let only = only.filter(|_| !memory.held && bare.is_none());
        out.whole = only.is_none();

        // First everything is looked at, and nothing touched.
        let (paths, looks) = self.look(only, &state);
        for (look, root) in looks.iter().zip([self.here, self.there]) {
            for (path, why) in &look.shut {
                let path = if path.is_empty() { &root.display().to_string() } else { path };
                if !out.left.iter().any(|l| l.path == *path) {
                    out.left.push(Left { path: path.clone(), why: why.clone() });
                }
            }
        }
        let mut same: Vec<(String, Option<String>)> = Vec::new();
        let mut plan: Vec<Planned> = Vec::new();
        for path in paths {
            if looks.iter().any(|l| l.hides(&path)) {
                continue;
            }
            let (here, there) = (memory.versions.of(&self.here.join(&path)), memory.versions.of(&self.there.join(&path)));
            let what = match (&here, &there) {
                (Found::Unknown(why), _) | (_, Found::Unknown(why)) => {
                    out.left.push(Left { path, why: why.clone() });
                    continue;
                }
                (Found::Folder, Found::There(_)) | (Found::There(_), Found::Folder) => {
                    out.left.push(Left { path, why: "it is a file on one side and a folder on the other".into() });
                    continue;
                }
                (Found::Folder, _) | (_, Found::Folder) => continue,
                _ => {
                    let (h, t) = (here.version(), there.version());
                    if h == t {
                        same.push((path, h.map(str::to_string)));
                        continue;
                    }
                    let (changed_here, changed_there) = match state.get(&path) {
                        None => (h.is_some(), t.is_some()),
                        Some((sh, st)) => (h != sh.as_deref(), t != st.as_deref()),
                    };
                    // Only one side changed: it is copied to the other, or its deletion is. A change wins over a
                    // deletion; changed on both sides, both are kept.
                    match (changed_here, changed_there, h, t) {
                        (true, _, Some(_), None) | (true, false, Some(_), _) => What::Copy(Side::Here),
                        (_, true, None, Some(_)) | (false, true, _, Some(_)) => What::Copy(Side::There),
                        (true, false, None, _) => What::Delete(Side::There),
                        (false, true, _, None) => What::Delete(Side::Here),
                        _ => What::Both,
                    }
                }
            };
            plan.push(Planned { path, here, there, what, moved: false });
        }
        self.find_recased(&same, &mut plan);
        find_moved(&mut plan);
        // New names before old ones: what was moved is on both sides under one before it leaves the other.
        plan.sort_by_key(|p| match p.what {
            What::Recase(..) => 0,
            What::Copy(_) | What::Both => 1,
            What::Delete(_) => 2,
        });

        // Then it is weighed.
        let removals: Removals = plan.iter().filter(|p| !p.moved).filter_map(|p| if let What::Delete(side) = p.what { Some((side, p.path.clone())) } else { None }).collect();
        memory.lately.retain(|(at, _)| at.elapsed() < LATELY);
        let lately: usize = memory.lately.iter().map(|(_, n)| n).sum();
        let (yes, asked_still) = match &memory.asked {
            Some((token, asked)) => (go_on == Some(token.as_str()) && removals.is_subset(asked), !removals.is_disjoint(asked)),
            None => (false, false),
        };
        let a_lot = !removals.is_empty() && (asked_still || many(removals.len() + lately, state.len() + lately));
        if !yes && (bare.is_some() || a_lot) {
            // Part of it was looked at: the rest may show that they were only moved.
            if only.is_some() {
                return self.run(None, go_on, memory);
            }
            let (held, token) = self.ask(&removals, bare, state.len());
            memory.asked = Some((token, removals));
            memory.held = true;
            out.held = Some(held);
            return Ok(out);
        }
        memory.asked = None;
        memory.held = false;
        if yes {
            memory.lately.clear();
        }

        // Then it is done, each file looked at once more just before.
        for (path, version) in same {
            let known = state.get(&path);
            if known.is_some() != version.is_some() || known.is_some_and(|(h, t)| *h != version || *t != version) {
                remember(self.db, self.place, &path, version.as_deref())?;
            }
        }
        for planned in plan {
            #[cfg(test)]
            if let Some(hook) = memory.before_each.as_mut() {
                hook();
            }
            let still = |out: &mut Stepped| match self.stand() {
                Ok(now) if now == stood && bare_now().is_none_or(|side| began_bare == Some(side)) => true,
                Ok(_) => {
                    out.held = Some(self.swapped(stood));
                    false
                }
                Err((side, e)) => {
                    out.held = Some(self.away(side, &e));
                    false
                }
            };
            // The folder last, after the file: a file that is gone with its disk is not taken for a deleted one.
            let as_planned = memory.versions.of(&self.here.join(&planned.path)) == planned.here && memory.versions.of(&self.there.join(&planned.path)) == planned.there;
            if !still(&mut out) {
                memory.held = true;
                break;
            }
            // Changed this moment: the next pass sees it as it is then.
            if !as_planned {
                continue;
            }
            match self.do_one(&planned, &mut out) {
                Ok(()) => {
                    if matches!(planned.what, What::Delete(_)) && !planned.moved && !yes {
                        memory.lately.push((Instant::now(), 1));
                    }
                }
                Err(e) => {
                    if !still(&mut out) {
                        memory.held = true;
                        break;
                    }
                    let why = match &e {
                        Error::Io(e) => said(e),
                        e => e.to_string(),
                    };
                    out.left.push(Left { path: planned.path, why });
                }
            }
        }
        Ok(out)
    }

    /// The pass found one of the folders to be another than when it began.
    fn swapped(&self, stood: [u64; 2]) -> Held {
        let side = if identity(self.here).is_ok_and(|id| id.0 == stood[0]) && !is_bare(self.here).unwrap_or(true) { Side::There } else { Side::Here };
        Held {
            why: "missing".into(),
            side: side.word().into(),
            message: format!(
                "{} went away while it was being kept in step: its disk may have been taken out. Nothing more was copied or deleted, and it goes on by itself when it is back.",
                self.root(side).display()
            ),
            deletes_here: 0,
            deletes_there: 0,
            some: Vec::new(),
            go_on: None,
        }
    }

    /// The paths a pass is about, and what was seen of each side on the way.
    fn look(&self, only: Option<&[String]>, state: &Remembered) -> (BTreeSet<String>, [Look; 2]) {
        let mut paths: BTreeSet<String> = BTreeSet::new();
        let mut looks = [Look::default(), Look::default()];
        let roots = [self.here, self.there];
        match only {
            None => {
                for (look, root) in looks.iter_mut().zip(roots) {
                    look.under(root, "");
                }
                paths.extend(state.keys().cloned());
            }
            Some(list) => {
                for p in list {
                    let p = p.trim_matches('/');
                    if p.is_empty() || p.split('/').any(skipped) {
                        continue;
                    }
                    paths.insert(p.to_string());
                    for (look, root) in looks.iter_mut().zip(roots) {
                        if root.join(p).is_dir() {
                            look.under(root, p);
                        }
                    }
                    paths.extend(state.keys().filter(|k| k.starts_with(&format!("{p}/"))).cloned());
                }
            }
        }
        for look in &looks {
            paths.extend(look.files.iter().cloned());
        }
        (paths, looks)
    }

    /// A file renamed from `note.md` to `Note.md` on one side looks deleted under its old name. Where the other side
    /// takes the two names for one, deleting the old would delete the note: it is given its new letters instead.
    fn find_recased(&self, same: &[(String, Option<String>)], plan: &mut [Planned]) {
        if !plan.iter().any(|p| matches!(p.what, What::Delete(_))) {
            return;
        }
        let mut by_letters: HashMap<String, Vec<String>> = HashMap::new();
        let there = same.iter().filter(|(_, v)| v.is_some()).map(|(p, _)| p).chain(plan.iter().filter(|p| !matches!(p.what, What::Delete(_))).map(|p| &p.path));
        for path in there {
            by_letters.entry(path.to_lowercase()).or_default().push(path.clone());
        }
        for p in plan.iter_mut() {
            if let What::Delete(side) = p.what
                && let Some(new) = by_letters.get(&p.path.to_lowercase()).into_iter().flatten().find(|new| **new != p.path && same_file(&self.root(side).join(&p.path), &self.root(side).join(new)))
            {
                p.what = What::Recase(side, new.clone());
            }
        }
    }

    fn do_one(&self, p: &Planned, out: &mut Stepped) -> Result<()> {
        let path = p.path.as_str();
        let remember = |path: &str, version: Option<&str>| remember(self.db, self.place, path, version);
        let version = |side: Side| if side == Side::Here { &p.here } else { &p.there }.version().unwrap_or_default();
        match &p.what {
            What::Copy(from) => {
                carry(&self.root(*from).join(path), self.root(from.other()), path, version(*from))?;
                remember(path, Some(version(*from)))?;
                if *from == Side::Here { &mut out.went } else { &mut out.came }.push(p.path.clone());
            }
            What::Delete(Side::There) => {
                into_trash(self.there, path)?;
                remember(path, None)?;
                out.deleted_there.push(p.path.clone());
            }
            What::Delete(Side::Here) => {
                crate::folder::delete(self.here, path, self.kept_in, false)?;
                remember(path, None)?;
                out.deleted_here.push(p.path.clone());
            }
            What::Recase(side, new) => {
                recase(self.root(*side), path, new)?;
                remember(path, None)?;
            }
            // Demido's side's stays the file; the other's goes beside it on both sides, first.
            What::Both => {
                let first = conflict_name(path, now_ms());
                let free = |name: &String| [self.here, self.there].iter().all(|root| root.join(name).symlink_metadata().is_err());
                let copy = std::iter::once(first.clone()).chain((2..).map(|n| numbered(&first, n))).find(free).unwrap_or(first);
                let theirs = self.there.join(path);
                carry(&theirs, self.here, &copy, version(Side::There))?;
                carry(&theirs, self.there, &copy, version(Side::There))?;
                remember(&copy, Some(version(Side::There)))?;
                out.conflicts.push(copy);
                carry(&self.here.join(path), self.there, path, version(Side::Here))?;
                remember(path, Some(version(Side::Here)))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn read(root: &Path, rel: &str) -> Option<String> {
        std::fs::read_to_string(root.join(rel)).ok()
    }
    fn step(db: &Db, here: &Path, there: &Path, only: Option<&[String]>, kept: &Path, memory: &mut Memory) -> Result<Stepped> {
        Pass { db, place: "v", here, there, kept_in: kept }.run(only, None, memory)
    }

    /// Two vaults of `n` notes in step, in a folder of their own: `here`, `there` and `kept`.
    struct Two {
        dir: crate::testing::TempDir,
        db: Db,
        memory: Memory,
    }

    impl Two {
        fn new(n: usize) -> Two {
            let mut two = Two { dir: crate::testing::TempDir::new("demido-step-two"), db: Db::memory().unwrap(), memory: Memory::default() };
            for folder in ["here", "there", "kept"] {
                std::fs::create_dir_all(two.dir.join(folder)).unwrap();
            }
            for i in 0..n {
                write(&two.here(), &format!("notes/{i}.md"), &format!("note {i}"));
            }
            assert_eq!(two.step().went.len(), n);
            two
        }
        fn here(&self) -> PathBuf {
            self.dir.join("here")
        }
        fn there(&self) -> PathBuf {
            self.dir.join("there")
        }
        fn step(&mut self) -> Stepped {
            self.go(None, None)
        }
        fn go(&mut self, only: Option<&[String]>, go_on: Option<&str>) -> Stepped {
            let (here, there, kept) = (self.here(), self.there(), self.dir.join("kept"));
            Pass { db: &self.db, place: "v", here: &here, there: &there, kept_in: &kept }.run(only, go_on, &mut self.memory).unwrap()
        }
        fn files(&self, root: &Path) -> usize {
            let mut look = Look::default();
            look.under(root, "");
            look.files.len()
        }
        fn counts(&self) -> (usize, usize) {
            (self.files(&self.here()), self.files(&self.there()))
        }
    }

    #[test]
    fn a_vault_whose_disk_is_away_is_left_whole_and_goes_on_when_it_is_back() {
        for side in ["here", "there"] {
            let mut two = Two::new(3);
            let (folder, away) = (two.dir.join(side), two.dir.join("away"));
            std::fs::rename(&folder, &away).unwrap();
            // Told of one file, of a folder, or of nothing: it is the same.
            for only in [None, Some(["notes/1.md".to_string()].as_slice()), Some(["notes".to_string()].as_slice())] {
                let done = two.go(only, None);
                let held = done.held.clone().unwrap();
                assert_eq!((held.why.as_str(), held.side.as_str(), held.go_on), ("missing", side, None));
                assert!(done.is_empty() && !folder.exists(), "nothing is made where the disk goes");
            }
            // The place the disk is attached to is there, and empty.
            std::fs::create_dir(&folder).unwrap();
            let held = two.step().held.unwrap();
            assert_eq!((held.why.as_str(), held.side.as_str(), held.deletes_here + held.deletes_there), ("empty", side, 3));
            assert_eq!(two.go(Some(&["notes/1.md".into()]), None).held.unwrap().why, "empty");
            // Back, with what was changed there meanwhile.
            std::fs::remove_dir(&folder).unwrap();
            write(&away, "notes/1.md", "changed elsewhere");
            std::fs::rename(&away, &folder).unwrap();
            let done = two.go(Some(&["notes/2.md".into()]), None);
            assert!(done.held.is_none() && done.came.len() + done.went.len() == 1, "every file is looked at after a time away: {done:?}");
            assert_eq!(two.counts(), (3, 3));
            assert_eq!(read(&two.here(), "notes/1.md"), read(&two.there(), "notes/1.md"));
        }
    }

    #[test]
    fn an_emptied_vault_is_asked_about_and_the_yes_is_for_what_was_shown() {
        let mut two = Two::new(3);
        std::fs::remove_dir_all(two.there().join("notes")).unwrap();
        let held = two.step().held.unwrap();
        assert_eq!((held.why.as_str(), held.deletes_here, held.some.len()), ("empty", 3, 3));
        // Another yes is not this one, and one more file to go was not in it.
        assert!(two.go(None, Some("something else")).held.is_some());
        write(&two.here(), "notes/3.md", "new");
        let done = two.go(None, held.go_on.as_deref());
        assert!(done.held.is_none(), "{done:?}");
        assert_eq!((done.deleted_here.len(), done.went.as_slice()), (3, ["notes/3.md".to_string()].as_slice()));
        assert_eq!(crate::folder::deleted(&two.dir.join("kept")).unwrap().len(), 3, "kept, to be put back");
        assert_eq!(two.counts(), (1, 1));
    }

    #[test]
    fn many_deletions_at_once_are_asked_about_and_a_few_are_not() {
        let mut two = Two::new(40);
        for i in 0..5 {
            std::fs::remove_file(two.there().join(format!("notes/{i}.md"))).unwrap();
        }
        assert_eq!(two.step().deleted_here.len(), 5, "a few are just done");
        // A few more, and a few more again: they add up.
        for i in 5..14 {
            std::fs::remove_file(two.there().join(format!("notes/{i}.md"))).unwrap();
        }
        let held = two.step().held.unwrap();
        assert_eq!((held.why.as_str(), held.side.as_str(), held.deletes_here), ("many", "there", 9));
        assert_eq!(two.counts(), (35, 26));
        // Nothing else goes across meanwhile, and what is shown stays the same while nothing changes.
        write(&two.here(), "notes/new.md", "new");
        assert_eq!(two.go(Some(&["notes/new.md".into()]), None).held.unwrap().go_on, held.go_on);
        // More are gone by the time the person says yes: they are asked again.
        std::fs::remove_file(two.there().join("notes/20.md")).unwrap();
        let again = two.go(None, held.go_on.as_deref()).held.unwrap();
        assert_eq!(again.deletes_here, 10);
        assert_ne!(again.go_on, held.go_on);
        // Some come back: still the person's to say, about those that did not.
        write(&two.there(), "notes/20.md", "note 20");
        assert_eq!(two.step().held.unwrap().deletes_here, 9);
        let done = two.go(None, again.go_on.as_deref());
        assert!(done.held.is_some(), "a yes to what was shown before the last look is not taken");
        let done = two.go(None, done.held.unwrap().go_on.as_deref());
        assert_eq!((done.held.is_none(), done.deleted_here.len(), done.went.len()), (true, 9, 1), "{done:?}");
        assert_eq!(two.counts(), (27, 27));
    }

    #[test]
    fn files_put_back_end_the_wait_by_themselves() {
        let mut two = Two::new(12);
        std::fs::rename(two.here().join("notes"), two.dir.join("aside")).unwrap();
        write(&two.here(), "Other.md", "x");
        assert_eq!(two.step().held.unwrap().why, "many");
        std::fs::rename(two.dir.join("aside"), two.here().join("notes")).unwrap();
        let done = two.step();
        assert!(done.held.is_none() && done.went == ["Other.md"], "{done:?}");
        assert_eq!(two.counts(), (13, 13));
    }

    #[test]
    fn a_folder_renamed_is_not_many_deletions() {
        let mut two = Two::new(30);
        std::fs::rename(two.there().join("notes"), two.there().join("Physics")).unwrap();
        // Heard of in two parts, the old name first.
        let done = two.go(Some(&["notes".into()]), None);
        assert!(done.held.is_none(), "{done:?}");
        assert_eq!((done.came.len(), done.deleted_here.len()), (30, 30));
        assert_eq!(two.counts(), (30, 30));
        assert_eq!(read(&two.here(), "Physics/7.md").as_deref(), Some("note 7"));
    }

    #[test]
    fn a_disk_taken_out_half_way_stops_the_pass_there() {
        for bare in [false, true] {
            let mut two = Two::new(30);
            for i in 0..3 {
                std::fs::remove_file(two.there().join(format!("notes/{i}.md"))).unwrap();
            }
            for i in 3..8 {
                write(&two.here(), &format!("notes/{i}.md"), "changed here");
            }
            let (there, away) = (two.there(), two.dir.join("away"));
            let mut n = 0;
            let (from, to) = (there.clone(), away.clone());
            two.memory.before_each = Some(Box::new(move || {
                n += 1;
                if n == 7 {
                    std::fs::rename(&from, &to).unwrap();
                    if bare {
                        std::fs::create_dir(&from).unwrap();
                    }
                }
            }));
            let done = two.step();
            assert_eq!(done.held.as_ref().unwrap().side, "there", "{done:?}");
            assert_eq!((done.went.len(), done.deleted_here.len()), (5, 1), "what was done before it went, and no more");
            assert_eq!(two.files(&two.here()), 29);
            assert_eq!(there.exists(), bare);
            two.memory.before_each = None;
            if bare {
                assert_eq!(two.files(&there), 0, "nothing is written where the disk was");
                std::fs::remove_dir(&there).unwrap();
            }
            std::fs::rename(&away, &there).unwrap();
            let done = two.step();
            assert_eq!((done.held.is_none(), done.deleted_here.len()), (true, 2), "{done:?}");
            assert_eq!(two.counts(), (27, 27));
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_read_is_not_taken_for_deleted() {
        use std::os::unix::fs::PermissionsExt;
        let shut = |p: &Path, mode: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
        let mut two = Two::new(3);
        write(&two.there(), "shut/A.md", "a");
        write(&two.there(), "shut/deep/B.md", "b");
        write(&two.there(), "C.md", "c");
        assert_eq!(two.step().came.len(), 3);
        write(&two.here(), "shut/A.md", "changed here");
        write(&two.here(), "notes/0.md", "changed here too");
        write(&two.there(), "C.md", "changed, and shut");
        shut(&two.there().join("shut"), 0o000);
        shut(&two.there().join("C.md"), 0o000);
        // The super-user reads everything: there is nothing to see here then.
        if std::fs::read_dir(two.there().join("shut")).is_ok() {
            shut(&two.there().join("shut"), 0o755);
            return;
        }
        let done = two.step();
        assert_eq!((done.held.is_none(), done.went.as_slice()), (true, ["notes/0.md".to_string()].as_slice()), "the rest goes on: {done:?}");
        assert_eq!(done.left.iter().map(|l| l.path.as_str()).collect::<Vec<_>>(), ["shut", "C.md"]);
        assert_eq!(read(&two.here(), "shut/deep/B.md").as_deref(), Some("b"));
        // A folder that cannot be written in: its files are said, and the others still go.
        shut(&two.there().join("shut"), 0o555);
        shut(&two.there().join("C.md"), 0o644);
        let done = two.step();
        assert_eq!((done.came.as_slice(), done.left.len(), done.left[0].path.as_str()), (["C.md".to_string()].as_slice(), 1, "shut/A.md"), "{done:?}");
        shut(&two.there().join("shut"), 0o755);
        assert_eq!(two.step().went, ["shut/A.md"]);
        // The whole of it cannot be read.
        shut(&two.there(), 0o000);
        let held = two.step().held.unwrap();
        shut(&two.there(), 0o755);
        assert_eq!((held.why.as_str(), held.side.as_str(), held.go_on), ("unreadable", "there", None));
        assert!(two.step().is_empty());
        assert_eq!(two.counts(), (6, 6));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_nothing_and_a_file_left_in_the_cloud_are_not_deleted_ones() {
        let mut two = Two::new(3);
        std::fs::remove_file(two.there().join("notes/0.md")).unwrap();
        std::os::unix::fs::symlink("/nowhere/at/all", two.there().join("notes/0.md")).unwrap();
        std::fs::rename(two.there().join("notes/1.md"), two.there().join("notes/.1.md.icloud")).unwrap();
        let done = two.step();
        assert_eq!((done.is_empty(), done.left.len()), (true, 2), "{done:?}");
        assert_eq!(two.files(&two.here()), 3);
    }

    #[test]
    fn a_second_conflict_does_not_take_the_place_of_the_first() {
        let mut two = Two::new(1);
        for i in 0..3 {
            write(&two.here(), "notes/0.md", &format!("here {i}"));
            write(&two.there(), "notes/0.md", &format!("there {i}"));
            assert_eq!(two.step().conflicts.len(), 1);
        }
        assert_eq!(two.counts(), (4, 4), "three changes of the other side, each kept");
    }

    #[test]
    fn two_vaults_are_kept_in_step_both_ways_and_nothing_is_lost() {
        let (here, there, kept) = (crate::testing::TempDir::new("demido-step-here"), crate::testing::TempDir::new("demido-step-there"), crate::testing::TempDir::new("demido-step-kept"));
        let db = Db::memory().unwrap();
        let mut v = Memory::default();
        write(&here, "Mine.md", "mine");
        write(&there, "Theirs.md", "theirs");
        write(&there, "folder/Deep.md", "deep");
        write(&there, ".obsidian/app.json", "{}");
        write(&here, "Both.md", "same");
        write(&there, "Both.md", "same");
        // The first pass: each side's files go to the other; Obsidian's settings stay where they are.
        let first = step(&db, &here, &there, None, &kept, &mut v).unwrap();
        assert_eq!((first.came.len(), first.went.len(), first.conflicts.len()), (2, 1, 0), "{first:?}");
        assert_eq!(read(&there, "Mine.md").as_deref(), Some("mine"));
        assert_eq!(read(&here, "folder/Deep.md").as_deref(), Some("deep"));
        assert!(read(&here, ".obsidian/app.json").is_none());

        // A change on one side goes to the other; nothing more happens on a pass with nothing new.
        write(&there, "Theirs.md", "theirs, changed in Obsidian");
        let second = step(&db, &here, &there, Some(&["Theirs.md".into()]), &kept, &mut v).unwrap();
        assert_eq!(second.came, ["Theirs.md"]);
        assert_eq!(read(&here, "Theirs.md").as_deref(), Some("theirs, changed in Obsidian"));
        assert!(step(&db, &here, &there, None, &kept, &mut v).unwrap().is_empty());

        // Deleted in Demido's: into the other vault's trash. Deleted in the other: kept in Demido's deleted files.
        std::fs::remove_file(here.join("Mine.md")).unwrap();
        std::fs::remove_dir_all(there.join("folder")).unwrap();
        let third = step(&db, &here, &there, Some(&["Mine.md".into(), "folder".into()]), &kept, &mut v).unwrap();
        assert_eq!((third.deleted_there.as_slice(), third.deleted_here.as_slice()), (["Mine.md".to_string()].as_slice(), ["folder/Deep.md".to_string()].as_slice()));
        assert_eq!(read(&there, ".trash/Mine.md").as_deref(), Some("mine"));
        assert!(!here.join("folder/Deep.md").exists() && !crate::folder::deleted(&kept).unwrap().is_empty(), "kept, to be put back");

        // Changed on both sides: both kept, the other's beside it on both sides.
        write(&here, "Both.md", "changed in Demido");
        write(&there, "Both.md", "changed in Obsidian");
        let fourth = step(&db, &here, &there, None, &kept, &mut v).unwrap();
        assert_eq!(fourth.conflicts.len(), 1, "{fourth:?}");
        let copy = &fourth.conflicts[0];
        assert!(copy.starts_with("Both (conflict, ") && copy.ends_with(").md"), "{copy}");
        assert_eq!((read(&here, "Both.md").as_deref(), read(&there, "Both.md").as_deref()), (Some("changed in Demido"), Some("changed in Demido")));
        assert_eq!((read(&here, copy).as_deref(), read(&there, copy).as_deref()), (Some("changed in Obsidian"), Some("changed in Obsidian")));
        assert!(step(&db, &here, &there, None, &kept, &mut v).unwrap().is_empty(), "in step again");
    }

    #[test]
    fn an_imported_vault_leaves_obsidians_own_folders_behind() {
        let (from, to) = (crate::testing::TempDir::new("demido-import-from"), crate::testing::TempDir::new("demido-import-to"));
        write(&from, "A.md", "a");
        write(&from, "pics/b.png", "b");
        write(&from, ".obsidian/workspace.json", "{}");
        write(&from, ".trash/Old.md", "old");
        assert_eq!(copy_vault(&from, &to).unwrap(), Copied { files: 2, left: Vec::new() });
        assert!(to.join("pics/b.png").exists() && !to.join(".obsidian").exists() && !to.join(".trash").exists());
        assert_eq!(conflict_name("a/b.c.md", 0).split(" (conflict, ").next(), Some("a/b.c"));
    }
}
