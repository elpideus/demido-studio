//! A new version put in the place of the one there is, and the way back (DECISIONS F41 to F43).
//!
//! A note in Demido's data folder says what is being done before anything is moved, so that whoever starts next knows
//! how far it came: after a power cut, a crash, or as planned. Which version is in place is never read from the note
//! but from the program itself: it is moved last, in one step, and what starts is what is there.
//!
//! - The version before starts and the note is still there: it was not finished. What was moved goes back.
//! - The new version starts: it is on trial until it has answered (`came_up`), and the note goes. Started too often
//!   without that, or told what went wrong, it gives its place back.
//! - Going back, the database goes first (`db::put_back`), then the files, the program last.
//!
//! Each step may be done twice: one that was cut short is done again at the next start.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Error, Result, files, now_ms, refused};

/// Where the new files are unpacked, and where the old ones are kept, inside the folder Demido runs from.
pub(super) const STAGED: &str = ".demido-update";
pub(super) const BEFORE: &str = ".demido-before";
/// What `.demido-before` says of itself: the version, and all that going back to it needs.
const VERSION_FILE: &str = "version";
const HOW_BACK: &str = "back.json";
/// In Demido's data folder, under `updates`: the change under way, and how the last one ended when it went wrong.
const NOTE: &str = "change.json";
const LAST: &str = "last.json";
/// Held by the Demido that changes the version in the folder it runs from: two may run from one, each with its own data.
const LOCK: &str = ".demido-update.lock";
/// How often a new version may start without coming up. Twice: a power cut in its first seconds is not its fault.
const MOST_STARTS: u32 = 2;

/// A change of version under way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The version before, and the new one. Going back keeps them as they are.
    pub from: String,
    pub to: String,
    /// How many changes to the database the version before knows (`db::known`).
    pub database: i64,
    /// The folder Demido runs from: a data folder may be used by another Demido too.
    pub folder: PathBuf,
    /// What is moved, the program apart, and which of these the version before had.
    pub names: Vec<String>,
    pub had: Vec<String>,
    /// How many times the new version was started without coming up.
    #[serde(default)]
    pub starts: u32,
    /// How long it may take to come up, in seconds.
    #[serde(default)]
    pub within_s: u64,
    /// The new version gives its place back.
    #[serde(default)]
    pub back: bool,
    /// Why, in words. `None`: the person asked for it.
    #[serde(default)]
    pub why: Option<String>,
    /// Going back, once the database is: where the one of the new version is kept.
    #[serde(default)]
    pub kept: Option<PathBuf>,
}

/// How the last change ended, when it ended with the version before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Last {
    /// The version that is not used: it is not installed by itself again.
    pub version: String,
    /// The folder it was to be put in, as in `Note`. Not said by a Demido before this one.
    #[serde(default)]
    pub folder: PathBuf,
    /// What went wrong, for the person. `None`: they went back themselves.
    pub problem: Option<String>,
    /// Where the database as the newer version left it is kept, when the version before could not read it.
    #[serde(default)]
    pub kept: Option<PathBuf>,
    pub at: i64,
    /// Whether that version had been in place, and gave it back.
    #[serde(default)]
    pub went_back: bool,
    /// Whether the log says so yet.
    #[serde(default)]
    pub told: bool,
}

/// What a version that starts finds.
#[derive(Debug, PartialEq)]
pub enum AtStart {
    /// No change under way.
    Usual,
    /// This version is on trial: `came_up` or `failed` is to be said, within this many seconds.
    OnTrial(u64),
    /// This version gave its place to the one before: that one is to be started.
    WentBack,
}

/// Where one Demido is: its folder and its program in it, its data and its database.
#[derive(Clone, Debug)]
pub struct Place {
    pub folder: PathBuf,
    pub program: String,
    pub notes: PathBuf,
    pub database: PathBuf,
}

impl Place {
    pub fn new(program: &Path, home: &Path) -> Option<Self> {
        let folder = program.parent()?;
        // Its real name: the note must know it again however the program was started.
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
        Some(Self { folder, program: program.file_name()?.to_string_lossy().into_owned(), notes: home.join("updates"), database: crate::paths::Paths::at(home).db() })
    }

    pub fn program(&self) -> PathBuf {
        self.folder.join(&self.program)
    }

    /// The program of the version before, kept.
    pub fn program_before(&self) -> PathBuf {
        self.folder.join(BEFORE).join(&self.program)
    }

    pub fn note(&self) -> Option<Note> {
        files::read_json::<Note>(&self.notes.join(NOTE)).ok().flatten().filter(|n| n.folder == self.folder)
    }

    fn keep(&self, note: &Note) -> Result<()> {
        std::fs::create_dir_all(&self.notes)?;
        Ok(files::write(&self.notes.join(NOTE), serde_json::to_string_pretty(note)?)?)
    }

    fn forget(&self) {
        let note = self.notes.join(NOTE);
        let _ = std::fs::remove_file(&note);
        files::settle(&note);
    }

    pub fn last(&self) -> Option<Last> {
        files::read_json::<Last>(&self.notes.join(LAST)).ok().flatten().filter(|l| l.folder == self.folder || l.folder.as_os_str().is_empty())
    }

    pub(super) fn keep_last(&self, last: Option<&Last>) {
        let at = self.notes.join(LAST);
        let kept = match last {
            // What is kept there of a Demido in another folder is not this one's to take away.
            None if at.exists() && self.last().is_none() => Ok(()),
            None => std::fs::remove_file(&at).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            Some(last) => std::fs::create_dir_all(&self.notes).and_then(|()| files::write(&at, serde_json::to_string_pretty(last).unwrap_or_default())),
        };
        if let Err(e) = kept {
            tracing::warn!("How the last update ended could not be written down: {e}");
        }
    }

    /// Has this folder to itself for as long as what is given back is kept, or the process runs. `None`: another Demido
    /// has it now.
    pub(super) fn alone(&self) -> std::io::Result<Option<File>> {
        let lock = File::options().create(true).truncate(false).write(true).open(self.folder.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(TryLockError::WouldBlock) => Ok(None),
            // A disk that knows no locks: as it was before there was one.
            Err(TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Unsupported => Ok(Some(lock)),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    // ───────── forward ─────────

    /// Puts the files in `new` in place of those there are, which are kept. When this comes back with an error, all is
    /// as it was. The program that runs goes on running: it has its file open, whatever name leads to it.
    pub fn put(&self, new: &Path, from: &str, to: &str, within_s: u64) -> Result<()> {
        let helper = if cfg!(windows) { "demido-whatsapp.exe" } else { "demido-whatsapp" };
        let names: Vec<String> = [helper, "ui", "README.txt", "LICENSE.txt"].into_iter().filter(|n| new.join(n).exists()).map(str::to_string).collect();
        let had = names.iter().filter(|n| self.folder.join(n).exists()).cloned().collect();
        let note = Note { from: from.into(), to: to.into(), database: crate::db::known(), folder: self.folder.clone(), names, had, starts: 0, within_s, back: false, why: None, kept: None };
        let before = self.folder.join(BEFORE);
        let _ = std::fs::remove_dir_all(&before);
        std::fs::create_dir_all(&before)?;
        files::write(&before.join(VERSION_FILE), from)?;
        files::write(&before.join(HOW_BACK), serde_json::to_string_pretty(&note)?)?;
        self.keep(&note)?;
        let placed = note.names.iter().try_for_each(|n| self.swap(n, new, &before)).and_then(|()| self.swap_the_program(new, &before));
        if let Err(e) = placed {
            self.undo(&note).map_err(|undo| {
                Error::Other(format!("The new files could not be put in place, nor all the old ones back ({}): that is done when Demido starts next.", refused::whole(&undo).trim_end_matches('.')))
            })?;
            return Err(Error::Other(format!("The new files could not be put in place. {e}")));
        }
        files::settle(&self.program());
        Ok(())
    }

    /// Moves what is here by this name aside, and the one from elsewhere in. What is not elsewhere is only moved aside.
    fn swap(&self, name: &str, from: &Path, aside: &Path) -> std::io::Result<()> {
        let (here, there, out) = (self.folder.join(name), from.join(name), aside.join(name));
        if here.exists() {
            gone(&out)?;
            files::replace(&here, &out)?;
        }
        if there.exists() { files::replace(&there, &here) } else { Ok(()) }
    }

    /// The same for the program, which decides which version starts. In one step: at no moment is there none.
    #[cfg(unix)]
    fn swap_the_program(&self, from: &Path, aside: &Path) -> std::io::Result<()> {
        let (here, there, out) = (self.program(), from.join(&self.program), aside.join(&self.program));
        gone(&out)?;
        std::fs::hard_link(&here, &out).or_else(|_| files::copy(&here, &out).map(|_| ()))?;
        // All that was moved before it is on the disk before it is.
        files::settle(&out);
        files::settle(&here);
        files::replace(&there, &here)
    }

    /// Windows does not put a file over a program that runs, but lets it be moved: for a moment there is none. A power
    /// cut in that moment is the one that leaves Demido to be put right by hand, from `.demido-before`.
    #[cfg(not(unix))]
    fn swap_the_program(&self, from: &Path, aside: &Path) -> std::io::Result<()> {
        let (here, there, out) = (self.program(), from.join(&self.program), aside.join(&self.program));
        if here.exists() {
            gone(&out)?;
            files::replace(&here, &out)?;
        }
        files::replace(&there, &here).inspect_err(|_| drop(files::replace(&out, &here)))
    }

    /// Puts back what `put` moved, before the new version ran: it changed nothing of the person's.
    pub fn undo(&self, note: &Note) -> Result<()> {
        self.files_back(note)?;
        let _ = std::fs::remove_dir_all(self.folder.join(BEFORE));
        self.forget();
        Ok(())
    }

    // ───────── back ─────────

    /// The version there is to go back to, and what it needs. `None`: none is kept, or what is kept does not say how.
    pub fn before(&self) -> Option<Note> {
        files::read_json::<Note>(&self.folder.join(BEFORE).join(HOW_BACK)).ok().flatten().filter(|_| self.program_before().is_file())
    }

    /// Writes down that the version before is to come back at the next start.
    pub fn ask_back(&self, before: Note, now: &str) -> Result<()> {
        self.keep(&Note { to: now.into(), folder: self.folder.clone(), back: true, why: None, ..before })
    }

    /// Takes `ask_back` back: the server was not started again.
    pub fn stay(&self) {
        self.forget();
    }

    /// All files as the version before had them, the program last.
    fn files_back(&self, note: &Note) -> Result<()> {
        let (before, aside) = (self.folder.join(BEFORE), self.folder.join(STAGED));
        std::fs::create_dir_all(&aside)?;
        for name in &note.names {
            // One the version before had and that is not among those kept is in its place: it was not moved, or is back.
            if before.join(name).exists() || !note.had.contains(name) {
                self.swap(name, &before, &aside)?;
            }
        }
        if self.program_before().exists() {
            self.swap_the_program(&before, &aside)?;
            files::settle(&self.program());
        }
        Ok(())
    }

    /// Gives the place back to the version before: its database, its files, its program. Nobody may have the database
    /// open. When this comes back with an error, the next start goes on with it.
    pub fn go_back(&self, note: &Note) -> Result<()> {
        let mut note = Note { back: true, ..note.clone() };
        self.keep(&note)?;
        if let Some(kept) = crate::db::put_back(&self.database, note.database)? {
            note.kept = Some(kept);
            self.keep(&note)?;
        }
        self.files_back(&note)?;
        let kept = note.kept.as_ref().map(|k| format!(" What the newer one wrote is kept in {}.", k.display())).unwrap_or_default();
        let problem = note.why.as_ref().map(|why| format!("Version {} did not come up, so version {} is back, with its database.{kept} {why}", note.to, note.from));
        self.keep_last(Some(&Last { version: note.to.clone(), folder: self.folder.clone(), problem, kept: note.kept, at: now_ms(), went_back: true, told: false }));
        let _ = std::fs::remove_dir_all(self.folder.join(BEFORE));
        self.forget();
        Ok(())
    }

    // ───────── at a start ─────────

    /// What a version that starts to serve has to do first, before it opens the database.
    pub fn at_start(&self, version: &str) -> Result<AtStart> {
        let Some(mut note) = self.note() else { return Ok(AtStart::Usual) };
        if version == note.from {
            // The program that runs is the right one: it stays where it is.
            let _ = std::fs::remove_file(self.program_before());
            if note.back {
                // It is back. What was left to do when the power went is done.
                self.go_back(&note)?;
            } else {
                self.undo(&note)?;
                let problem = format!("Version {} was not installed: it was interrupted while its files were put in place. Nothing was replaced.", note.to);
                self.keep_last(Some(&Last { version: note.to, folder: self.folder.clone(), problem: Some(problem), kept: None, at: now_ms(), went_back: false, told: false }));
            }
            return Ok(AtStart::Usual);
        }
        if version != note.to {
            // Another version was put here by hand since.
            self.forget();
            return Ok(AtStart::Usual);
        }
        if !note.back && note.why.is_none() && note.starts < MOST_STARTS {
            note.starts += 1;
            self.keep(&note)?;
            return Ok(AtStart::OnTrial(note.within_s));
        }
        if !self.program_before().is_file() {
            // Somebody took the version before away: this one is all there is.
            tracing::warn!("The version before, {}, is not in {} any more: this one goes on.", note.from, self.folder.join(BEFORE).display());
            self.forget();
            return Ok(AtStart::Usual);
        }
        if !note.back {
            note.why.get_or_insert_with(|| "It was started twice and ended each time before it answered.".into());
        }
        if !crate::db::can_put_back(&self.database, note.database)? {
            // With its files back it could not start either: neither would.
            let why = note.why.map(|why| format!(" {why}")).unwrap_or_default();
            let problem = format!("Version {} could not come back: there is no whole copy of the database that it can read. Version {} goes on.{why}", note.from, note.to);
            self.forget();
            self.keep_last(Some(&Last { version: note.to, folder: self.folder.clone(), problem: Some(problem), kept: None, at: now_ms(), went_back: false, told: false }));
            return Ok(AtStart::Usual);
        }
        self.go_back(&note)?;
        Ok(AtStart::WentBack)
    }

    /// The version on trial answers: it stays. The one before is kept until the next update.
    pub fn came_up(&self) {
        self.forget();
        self.keep_last(None);
    }

    /// The version on trial did not come up: the next start gives its place back.
    pub fn failed(&self, why: &str) {
        if let Some(mut note) = self.note().filter(|n| !n.back) {
            note.why = Some(why.to_string());
            if let Err(e) = self.keep(&note) {
                tracing::error!("That this version did not come up could not be written down: {e}");
            }
        }
    }
}

/// Makes room for a file or a folder: what an earlier try left there goes.
fn gone(path: &Path) -> std::io::Result<()> {
    let removed = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    removed.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{self, Db};

    const HELPER: &str = if cfg!(windows) { "demido-whatsapp.exe" } else { "demido-whatsapp" };
    const PROGRAM: &str = if cfg!(windows) { "demido.exe" } else { "demido" };

    /// A server's folder with version 1 in it, and version 2 unpacked: it brings a README, which version 1 has not.
    fn installed(name: &str) -> (crate::testing::TempDir, Place, PathBuf) {
        let dir = crate::testing::TempDir::new(name);
        let home = dir.join("data");
        std::fs::create_dir_all(&home).unwrap();
        let place = Place::new(&dir.join("app").join(PROGRAM), &home).unwrap();
        let new = place.folder.join(STAGED).join("demido-studio-2");
        for (folder, version) in [(&place.folder, "1"), (&new, "2")] {
            std::fs::create_dir_all(folder.join("ui")).unwrap();
            std::fs::write(folder.join(PROGRAM), format!("program {version}")).unwrap();
            std::fs::write(folder.join(HELPER), format!("helper {version}")).unwrap();
            std::fs::write(folder.join("ui/index.html"), format!("window {version}")).unwrap();
        }
        std::fs::write(new.join("README.txt"), "read me 2").unwrap();
        (dir, place, new)
    }

    /// What is in place: each file's version.
    fn there(place: &Place) -> [String; 4] {
        [PROGRAM, HELPER, "ui/index.html", "README.txt"].map(|n| std::fs::read_to_string(place.folder.join(n)).unwrap_or_default())
    }
    fn one() -> [String; 4] {
        ["program 1".into(), "helper 1".into(), "window 1".into(), String::new()]
    }
    fn two() -> [String; 4] {
        ["program 2".into(), "helper 2".into(), "window 2".into(), "read me 2".into()]
    }

    #[test]
    fn a_new_version_is_on_trial_until_it_answers_and_the_one_before_stays_to_go_back_to() {
        let (_dir, place, new) = installed("demido-change-forward");
        assert_eq!(place.at_start("1").unwrap(), AtStart::Usual);
        place.put(&new, "1", "2", 90).unwrap();
        assert_eq!(there(&place), two());
        assert_eq!(place.at_start("2").unwrap(), AtStart::OnTrial(90));
        place.came_up();
        assert_eq!((place.note(), place.last()), (None, None));
        assert_eq!(place.at_start("2").unwrap(), AtStart::Usual);
        // Weeks later: the person goes back. It is done at the next start, by the one that leaves.
        let before = place.before().expect("kept");
        assert_eq!((before.from.as_str(), before.database), ("1", db::known()));
        place.ask_back(before, "2").unwrap();
        assert_eq!(there(&place), two(), "nothing is moved while it runs");
        assert_eq!(place.at_start("2").unwrap(), AtStart::WentBack);
        assert_eq!(there(&place), one());
        assert_eq!(place.at_start("1").unwrap(), AtStart::Usual);
        let last = place.last().unwrap();
        assert_eq!((last.version.as_str(), last.problem), ("2", None), "it is not installed by itself again, and nothing went wrong");
        assert!(place.before().is_none() && place.note().is_none());
    }

    #[test]
    fn a_version_that_does_not_come_up_gives_its_place_back_and_says_why() {
        // It says itself what went wrong.
        let (_dir, place, new) = installed("demido-change-failed");
        place.put(&new, "1", "2", 90).unwrap();
        assert_eq!(place.at_start("2").unwrap(), AtStart::OnTrial(90));
        place.failed("Could not listen on 127.0.0.1:7341.");
        assert_eq!(place.at_start("2").unwrap(), AtStart::WentBack);
        assert_eq!(there(&place), one());
        let problem = place.last().unwrap().problem.unwrap();
        assert_eq!(problem, "Version 2 did not come up, so version 1 is back, with its database. Could not listen on 127.0.0.1:7341.");

        // It ends without a word, as a crash does: once may be a power cut, twice is not.
        let (_dir, place, new) = installed("demido-change-crashed");
        place.put(&new, "1", "2", 90).unwrap();
        assert_eq!(place.at_start("2").unwrap(), AtStart::OnTrial(90));
        assert_eq!(place.at_start("2").unwrap(), AtStart::OnTrial(90));
        assert_eq!(place.at_start("2").unwrap(), AtStart::WentBack);
        assert_eq!(there(&place), one());
        assert!(place.last().unwrap().problem.unwrap().contains("started twice"));
    }

    /// The new version changed the database, and the copy made before is gone or damaged: with the old files back, neither
    /// version could ever start.
    #[test]
    fn with_no_database_for_the_version_before_this_one_goes_on() {
        for damaged in [false, true] {
            let (_dir, place, new) = installed("demido-change-no-copy");
            drop(Db::open(&place.database).unwrap());
            place.put(&new, "1", "2", 90).unwrap();
            assert_eq!(place.at_start("2").unwrap(), AtStart::OnTrial(90));
            rusqlite::Connection::open(&place.database).unwrap().execute_batch(&format!("PRAGMA user_version = {};", db::known() + 1)).unwrap();
            if damaged {
                std::fs::write(place.database.with_file_name(format!("demido.db.v{}", db::known())), "not a database").unwrap();
            }
            place.failed("Could not listen on 127.0.0.1:7341.");
            assert_eq!(place.at_start("2").unwrap(), AtStart::Usual);
            assert_eq!(there(&place), two());
            let last = place.last().unwrap();
            let problem = last.problem.unwrap();
            assert!(!last.went_back && problem.contains("Version 1 could not come back") && problem.contains("Could not listen"), "{problem}");
            assert_eq!(place.at_start("2").unwrap(), AtStart::Usual);
        }
    }

    /// The power goes after each move there is, forward and back: what starts next has all its files, of one version.
    #[test]
    fn a_power_cut_at_any_step_leaves_one_whole_version_to_start() {
        // Forward. What a cut leaves is made by hand: the first `moved` names are the new ones.
        for moved in 0..=3 {
            let (_dir, place, new) = installed(&format!("demido-change-cut-{moved}"));
            place.put(&new, "1", "2", 90).unwrap();
            let names: Vec<String> = place.note().unwrap().names;
            let (before, staged) = (place.folder.join(BEFORE), new.clone());
            // As if the program, and the names after `moved`, had not been reached.
            std::fs::rename(place.program(), staged.join(PROGRAM)).unwrap();
            std::fs::hard_link(before.join(PROGRAM), place.program()).unwrap();
            for name in names.iter().skip(moved) {
                std::fs::rename(place.folder.join(name), staged.join(name)).unwrap();
                if before.join(name).exists() {
                    std::fs::rename(before.join(name), place.folder.join(name)).unwrap();
                }
            }
            assert_eq!(place.at_start("1").unwrap(), AtStart::Usual);
            assert_eq!(there(&place), one(), "{moved} of {names:?} were moved");
            assert!(place.note().is_none() && place.last().unwrap().problem.unwrap().contains("Nothing was replaced"));
        }
        // In the middle of one: the old one is moved aside, and the new one not yet in.
        let (_dir, place, new) = installed("demido-change-cut-between");
        place.put(&new, "1", "2", 90).unwrap();
        std::fs::remove_file(place.program()).unwrap();
        std::fs::hard_link(place.program_before(), place.program()).unwrap();
        std::fs::remove_dir_all(place.folder.join("ui")).unwrap();
        assert_eq!(place.at_start("1").unwrap(), AtStart::Usual);
        assert_eq!(there(&place), one());

        // Back: cut before the program is moved, the new version starts and goes on; cut after it, the old one does.
        let (_dir, place, new) = installed("demido-change-cut-back");
        place.put(&new, "1", "2", 90).unwrap();
        let note = Note { back: true, why: Some("It crashed.".into()), ..place.note().unwrap() };
        place.keep(&note).unwrap();
        place.swap("ui", &place.folder.join(BEFORE), &place.folder.join(STAGED)).unwrap();
        assert_eq!(place.at_start("2").unwrap(), AtStart::WentBack);
        assert_eq!(there(&place), one());
        place.keep(&note).unwrap();
        assert_eq!(place.at_start("1").unwrap(), AtStart::Usual);
        assert_eq!((there(&place), place.note()), (one(), None));
        assert!(place.last().unwrap().problem.unwrap().contains("It crashed."), "and it is still said");
    }

    #[test]
    fn going_back_brings_the_database_the_version_before_can_read_and_keeps_the_newer_one() {
        let (_dir, place, new) = installed("demido-change-database");
        drop(Db::open(&place.database).unwrap());
        place.put(&new, "1", "2", 90).unwrap();
        // The new version copies the database, then changes it.
        let beside = PathBuf::from(format!("{}.v{}", place.database.display(), db::known()));
        db::copy_whole(&place.database, &beside, db::known()).unwrap();
        let conn = rusqlite::Connection::open(&place.database).unwrap();
        conn.execute_batch(&format!("CREATE TABLE of_version_two (x); PRAGMA user_version = {};", db::known() + 1)).unwrap();
        place.at_start("2").unwrap();
        place.failed("It crashed.");
        // Open in another program: nothing is moved, and it is tried again at the next start.
        conn.query_row("SELECT count(*) FROM of_version_two", [], |_| Ok(())).unwrap();
        assert!(matches!(place.at_start("2"), Err(Error::Busy(_))));
        assert_eq!(there(&place), two());
        drop(conn);
        assert_eq!(place.at_start("2").unwrap(), AtStart::WentBack);
        assert_eq!((there(&place), db::version_of(&place.database).unwrap()), (one(), Some(db::known())));
        let last = place.last().unwrap();
        let kept = last.kept.unwrap();
        assert_eq!(db::version_of(&kept).unwrap(), Some(db::known() + 1));
        assert!(last.problem.unwrap().contains(&kept.display().to_string()), "where it is kept is said");
    }

    #[test]
    fn a_note_of_another_folder_or_another_version_moves_nothing() {
        let (dir, place, new) = installed("demido-change-elsewhere");
        place.put(&new, "1", "2", 90).unwrap();
        let elsewhere = Place { folder: dir.join("another"), ..place.clone() };
        assert_eq!(elsewhere.at_start("2").unwrap(), AtStart::Usual);
        assert!(place.note().is_some(), "it is not that Demido's to take away");
        assert_eq!(place.at_start("3").unwrap(), AtStart::Usual);
        assert!(place.note().is_none());
        assert_eq!(there(&place), two());
    }

    #[test]
    fn without_the_version_before_the_new_one_goes_on() {
        let (_dir, place, new) = installed("demido-change-nothing-kept");
        place.put(&new, "1", "2", 90).unwrap();
        place.failed("It crashed.");
        std::fs::remove_dir_all(place.folder.join(BEFORE)).unwrap();
        assert_eq!(place.at_start("2").unwrap(), AtStart::Usual);
        assert_eq!(there(&place), two());
        assert!(place.before().is_none());
    }
}
