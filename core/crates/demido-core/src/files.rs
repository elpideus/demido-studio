//! The one way Demido writes a file whole, and reads one it wrote.
//!
//! Writing over a file in place loses it when the power goes, the disk fills up or Demido is stopped at the wrong
//! moment: the old text is gone and the new one is not all there. So a file is written beside its place, flushed
//! to the disk, and moved into place in one step ([`write`], [`write_private`], [`copy`]). What reads the file
//! finds the old one or the new one, never half of one.
//!
//! Reading has its own fault to avoid: a file that is there but cannot be read is not an empty one. Taken for
//! empty, it is written over at the next change, and what was in it is lost for good. [`read_json`] keeps the two
//! apart, for what a person made or chose; [`read_json_or_aside`] is for what Demido can find out again, and
//! keeps the file it could not read beside, as `.broken`.

use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::de::DeserializeOwned;

use crate::{Error, Result};

/// Writes `bytes` as the whole of `path`: all of it, or nothing. A file that is there keeps its permissions, and a
/// link is written through, to the file it leads to.
pub fn write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    put(path, Who::AsItWas, |out| io::Write::write_all(out, bytes.as_ref()))
}

/// The same, for a file that only this user may read: it is private from the moment it exists, also when the one it
/// replaces was not. On Windows the user's data folder is private to the user already.
pub fn write_private(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    put(path, Who::OnlyMe, |out| io::Write::write_all(out, bytes.as_ref()))
}

/// Copies one file over another, whole or not at all, with the permissions of the one copied. Says how many bytes.
pub fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    in_place(to, |beside, _| {
        // The system's own copy: where the disk can share blocks, it takes no room until one side changes.
        let copied = std::fs::copy(from, beside)?;
        // Windows flushes only a file that is open for writing, which a read-only one is not.
        match std::fs::OpenOptions::new().write(true).open(beside).or_else(|_| File::open(beside)).and_then(|f| f.sync_all()) {
            Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied => Ok(copied),
            flushed => flushed.map(|()| copied),
        }
    })
}

/// Who may read the file that is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    /// Who could read the one it replaces; a new file is as the system makes them.
    AsItWas,
    /// Only this user.
    OnlyMe,
}

/// Writes a file through `fill`, whole or not at all: when `fill` fails, what was at `path` is untouched.
pub fn put<T>(path: &Path, who: Who, fill: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
    in_place(path, |beside, there| {
        let keep = there.filter(|_| who == Who::AsItWas);
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        // Never open to more people than it will be in the end.
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            open.mode(if who == Who::OnlyMe { 0o600 } else { keep.as_ref().map_or(0o666, |k| k.mode() & 0o777) });
        }
        let mut out = open.open(beside)?;
        let filled = fill(&mut out)?;
        if let Some(keep) = keep {
            out.set_permissions(keep)?;
        }
        out.sync_all()?;
        Ok(filled)
    })
}

/// Has `make` make a file beside `path`, and moves it into place when it is all there. `make` is told the
/// permissions of the file it replaces, if there is one.
fn in_place<T>(path: &Path, make: impl FnOnce(&Path, Option<std::fs::Permissions>) -> io::Result<T>) -> io::Result<T> {
    let path = &led_to(path);
    let there = match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => return Err(io::Error::new(io::ErrorKind::IsADirectory, "there is a folder of that name")),
        Ok(meta) if !meta.is_file() => return Err(io::Error::new(io::ErrorKind::InvalidInput, "it is not a file")),
        // A file marked read-only, or somebody else's, is not written over. The move into place would not ask.
        Ok(meta) if meta.permissions().readonly() => return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is marked read-only")),
        Ok(meta) => {
            if cfg!(unix)
                && let Err(e) = std::fs::OpenOptions::new().write(true).open(path)
                && e.kind() == io::ErrorKind::PermissionDenied
            {
                return Err(e);
            }
            Some(meta.permissions())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    // Its name starts with a dot, so what lists or watches the folder passes it by, and it is short, so that a
    // file with a name as long as the system allows can still be written.
    let beside = path.with_file_name(format!(".demido-{}.new", uuid::Uuid::new_v4().simple()));
    let made = make(&beside, there).and_then(|made| replace(&beside, path).map(|()| made));
    match &made {
        Ok(_) => settle(path),
        Err(_) => drop(std::fs::remove_file(&beside)),
    }
    made
}

/// Moves a file onto its place. On Windows a virus scanner or the search index may hold the old file for a moment:
/// it is tried again for about a second.
pub(crate) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            // Access denied, a sharing violation, a lock violation.
            Err(e) if cfg!(windows) && tries < 12 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(15 * tries));
            }
            moved => return moved,
        }
    }
}

/// Has the folder of `path` flushed to the disk too, so that the move itself outlives a power cut. Not every file
/// system can, and the file is whole either way: a refusal is let be.
pub fn settle(path: &Path) {
    #[cfg(unix)]
    if let Some(folder) = path.parent().and_then(|p| File::open(if p.as_os_str().is_empty() { Path::new(".") } else { p }).ok()) {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Where a path leads when it is a link, also when nothing is there yet; the path itself when it is none.
fn led_to(path: &Path) -> PathBuf {
    let mut at = path.to_path_buf();
    // As many links after one another as Linux follows.
    for _ in 0..40 {
        let Ok(to) = std::fs::read_link(&at) else { return at };
        at = at.parent().map(|p| p.join(&to)).unwrap_or(to);
    }
    path.to_path_buf()
}

/// A text file: `None` when there is none, an error that says so when it is there and cannot be read.
pub fn read_text(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(unreadable(path, &e.to_string())),
    }
}

/// A JSON file: `None` when there is none. One that is there and cannot be read, or is cut short, is an error, and
/// stays as it is: what would change it stops here instead of writing over it.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match read_text(path)? {
        Some(text) => serde_json::from_str(&text).map(Some).map_err(|e| unreadable(path, &e.to_string())),
        None => Ok(None),
    }
}

/// A JSON file with what Demido can find out again: one that cannot be read is moved beside, as `.broken`, before
/// anything is saved in its place, and counts as none.
pub fn read_json_or_aside<T: DeserializeOwned>(path: &Path) -> Option<T> {
    read_json(path).unwrap_or_else(|why| {
        match set_aside(path) {
            Ok(kept) => tracing::warn!("{why} It is kept as {}, and Demido starts a new one.", kept.display()),
            Err(e) => tracing::error!("{why} It could not be kept beside either: {e}"),
        }
        None
    })
}

/// Moves a file that cannot be read beside, as `<name>.broken`, never over one kept earlier. Says where it is.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kept = (1..).map(|n| path.with_file_name(if n == 1 { format!("{name}.broken") } else { format!("{name}.broken-{n}") })).find(|p| p.symlink_metadata().is_err()).expect("a free name");
    std::fs::rename(path, &kept)?;
    Ok(kept)
}

fn unreadable(path: &Path, why: &str) -> Error {
    Error::Other(format!("Demido cannot read {} ({why}). Nothing is saved over it. Put a good copy in its place, or move it away to start a new one.", path.display()))
}

/// `name` inside `folder`, when `name` is one plain name. Anything that would lead elsewhere is refused: a path,
/// `..`, a drive, and what Windows takes for something other than the name it reads as. Every name that comes from
/// outside (a package, a list, a download) becomes a path here and nowhere else.
pub fn inside(folder: &Path, name: &str) -> Result<PathBuf> {
    if is_plain_name(name) { Ok(folder.join(name)) } else { Err(Error::Invalid(format!("\"{}\" cannot be the name of a file or a folder.", name.escape_debug()))) }
}

/// Whether `name` is one plain name of a file or a folder, on every system Demido runs on.
pub fn is_plain_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    let one = matches!((parts.next(), parts.next()), (Some(Component::Normal(only)), None) if only == name);
    // The names Windows keeps for devices, with whatever ending.
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    one && !device && name.len() <= 255 && !name.contains(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c)) && !name.ends_with(['.', ' '])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    #[test]
    fn a_file_is_written_whole_or_not_at_all() {
        let dir = TempDir::new("demido-files");
        let at = dir.join("a.json");
        write(&at, "one").unwrap();
        write(&at, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "two");
        // What fails half way leaves the old one, and nothing beside it.
        let failed: io::Result<()> = put(&at, Who::AsItWas, |out| {
            io::Write::write_all(out, b"half")?;
            Err(io::Error::other("the disk is full"))
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "two");
        assert_eq!(names(&dir), ["a.json"]);
        // A name as long as a file system takes.
        let long = "n".repeat(255);
        write(&dir.join(&long), "x").unwrap();
        write(&dir.join(&long), "y").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(&long)).unwrap(), "y");
        // A folder is not written over, and a missing one is not made.
        std::fs::create_dir(dir.join("folder")).unwrap();
        assert!(write(&dir.join("folder"), "x").is_err());
        assert!(write(&dir.join("nowhere/a"), "x").is_err() && !dir.join("nowhere").exists());
    }

    #[cfg(unix)]
    #[test]
    fn permissions_are_kept_and_a_private_file_is_private_from_the_start() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("demido-files");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        std::fs::write(dir.join("plain"), "").unwrap();
        write(&dir.join("new"), "").unwrap();
        assert_eq!(mode(&dir.join("new")), mode(&dir.join("plain")), "a new file is as the system makes them");
        let script = dir.join("run.sh");
        std::fs::write(&script, "a").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o754)).unwrap();
        write(&script, "b").unwrap();
        assert_eq!(mode(&script), 0o754);
        copy(&script, &dir.join("copied.sh")).unwrap();
        assert_eq!(mode(&dir.join("copied.sh")), 0o754);

        let key = dir.join("key");
        std::fs::write(&key, "old").unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
        let seen = put(&key, Who::OnlyMe, |out| Ok(out.metadata()?.permissions().mode() & 0o777)).unwrap();
        assert_eq!(seen, 0o600, "before a byte is in it");
        assert_eq!(mode(&key), 0o600, "also when the old one was open to everybody");

        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(write(&script, "c").is_err());
        assert_eq!(std::fs::read_to_string(&script).unwrap(), "b", "a file marked read-only is let be");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_written_through() {
        let dir = TempDir::new("demido-files");
        std::fs::create_dir(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/a.json"), "one").unwrap();
        std::os::unix::fs::symlink("real/a.json", dir.join("a.json")).unwrap();
        std::os::unix::fs::symlink("real/new.json", dir.join("new.json")).unwrap();
        write(&dir.join("a.json"), "two").unwrap();
        write(&dir.join("new.json"), "three").unwrap();
        assert!(dir.join("a.json").is_symlink() && dir.join("new.json").is_symlink());
        assert_eq!(std::fs::read_to_string(dir.join("real/a.json")).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(dir.join("real/new.json")).unwrap(), "three");
        // Two links that lead to each other lead nowhere.
        std::os::unix::fs::symlink("y", dir.join("x")).unwrap();
        std::os::unix::fs::symlink("x", dir.join("y")).unwrap();
        assert!(write(&dir.join("x"), "z").is_err());
    }

    #[test]
    fn a_missing_file_and_one_that_cannot_be_read_are_two_things() {
        let dir = TempDir::new("demido-files");
        let at = dir.join("data.json");
        type Kept = std::collections::BTreeMap<String, u32>;
        assert!(read_json::<Kept>(&at).unwrap().is_none());
        for broken in ["{\"a\": 1, \"b\"", "", "[1]"] {
            std::fs::write(&at, broken).unwrap();
            let why = read_json::<Kept>(&at).unwrap_err().to_string();
            assert!(why.contains("data.json"), "{why}");
            assert_eq!(std::fs::read_to_string(&at).unwrap(), broken, "it is as it was");
        }
        // Kept beside, each one that broke.
        assert!(read_json_or_aside::<Kept>(&at).is_none());
        std::fs::write(&at, "again").unwrap();
        assert!(read_json_or_aside::<Kept>(&at).is_none());
        assert_eq!(names(&dir), ["data.json.broken", "data.json.broken-2"]);
        assert_eq!(std::fs::read_to_string(dir.join("data.json.broken")).unwrap(), "[1]");
        std::fs::write(&at, "{\"a\": 1}").unwrap();
        assert_eq!(read_json_or_aside::<Kept>(&at).unwrap()["a"], 1);
    }

    #[test]
    fn only_one_plain_name_becomes_a_path() {
        let dir = Path::new("tools");
        for good in ["word_count", "1.0.0", "2.0.0-beta.1+linux", "v1", ".hidden", "Notes of May.md", "commerce", "com"] {
            assert_eq!(inside(dir, good).unwrap(), dir.join(good));
        }
        for bad in ["", ".", "..", "../x", "a/b", "a/", "/etc", "a\\b", "..\\x", "C:", "C:\\x", "a:b", "a.", "a ", "a\0b", "a\nb", "con", "NUL", "nul.txt", "com1", "LPT9.log", "a*", "./a"] {
            assert!(inside(dir, bad).is_err(), "{bad:?}");
        }
        assert!(inside(dir, &"n".repeat(256)).is_err());
    }
}
