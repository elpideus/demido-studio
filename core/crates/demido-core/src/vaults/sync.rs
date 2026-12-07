//! A vault in Demido's folder kept in step with an Obsidian vault elsewhere, both ways (DECISIONS I10, research note
//! 46), and a vault imported by copying it.
//!
//! For each file Demido remembers its version on both sides when they were last the same (`vault_sync`). A file
//! changed on one side since is copied to the other; one deleted there is deleted on the other side too, never for
//! good: into Demido's kept deleted files on Demido's side, into the vault's own `.trash` (Obsidian's) on the other. A
//! file changed on both sides is kept as both: Demido's side's as it is, the other's beside it on both sides as
//! "Name (conflict, date).md". A change wins over a deletion. Obsidian's settings (`.obsidian/`), its trash and any
//! other folder whose name starts with a dot are left alone.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use utoipa::ToSchema;

use crate::db::Db;
use crate::{Result, now_ms};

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
}

impl Stepped {
    pub fn is_empty(&self) -> bool {
        self.came.is_empty() && self.went.is_empty() && self.deleted_here.is_empty() && self.deleted_there.is_empty() && self.conflicts.is_empty()
    }
}

/// Each file's version, remembered by its size and when it last changed, so that a file is read again only when one
/// of them did.
#[derive(Default)]
pub struct Versions {
    seen: HashMap<PathBuf, (u64, Option<SystemTime>, String)>,
}

impl Versions {
    fn of(&mut self, file: &Path) -> Option<String> {
        let meta = std::fs::metadata(file).ok().filter(|m| m.is_file())?;
        let (size, modified) = (meta.len(), meta.modified().ok());
        if let Some((s, m, v)) = self.seen.get(file)
            && *s == size
            && *m == modified
        {
            return Some(v.clone());
        }
        let version = crate::folder::version_of(&std::fs::read(file).ok()?);
        self.seen.insert(file.to_path_buf(), (size, modified, version.clone()));
        Some(version)
    }
}

fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// Every file under a folder but the skipped ones, by path from it, with `/`.
pub fn files_under(root: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if skipped(&name) {
                continue;
            }
            let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push((entry.path(), path)),
                Ok(t) if t.is_file() => {
                    out.insert(path);
                }
                _ => {}
            }
        }
    }
    out
}

/// Writes a file whole beside its place and moves it in: never half written. The folders on the way are made.
fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let beside = to.with_file_name(format!(".{name}.demido-{}", uuid::Uuid::new_v4().simple()));
    let done = std::fs::copy(from, &beside).and_then(|_| std::fs::rename(&beside, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    done
}

/// Copies a vault into a folder of Demido's: every file but Obsidian's settings, its trash and the other skipped ones.
/// Returns how many files were copied.
pub fn copy_vault(from: &Path, to: &Path) -> Result<usize> {
    let files = files_under(from);
    for rel in &files {
        copy_file(&from.join(rel), &to.join(rel))?;
    }
    Ok(files.len())
}

/// The name of the copy kept of a file changed on both sides: "Name (conflict, 2026-12-07 2130).md".
pub fn conflict_name(path: &str, now_ms: i64) -> String {
    let when = jiff::Timestamp::from_millisecond(now_ms).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H%M").to_string()).unwrap_or_default();
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(f, n)| (f, n));
    let (stem, ext) = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or((name, ""), |(s, e)| (s, e));
    let named = if ext.is_empty() { format!("{stem} (conflict, {when})") } else { format!("{stem} (conflict, {when}).{ext}") };
    if folder.is_empty() { named } else { format!("{folder}/{named}") }
}

/// Moves a file into a vault's own trash (`.trash`, as Obsidian does), beside any of the same name there.
fn into_trash(root: &Path, rel: &str) -> std::io::Result<()> {
    let from = root.join(rel);
    let mut to = root.join(".trash").join(rel);
    let mut n = 2;
    while to.exists() {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let (stem, ext) = name.rsplit_once('.').map_or((name.to_string(), String::new()), |(s, e)| (s.to_string(), format!(".{e}")));
        to = root.join(".trash").join(rel).with_file_name(format!("{stem} {n}{ext}"));
        n += 1;
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&from, &to).or_else(|_| std::fs::copy(&from, &to).and_then(|_| std::fs::remove_file(&from)))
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
pub fn remember_all(db: &Db, place: &str, here: &Path, versions: &mut Versions) -> Result<()> {
    for rel in files_under(here) {
        let v = versions.of(&here.join(&rel));
        remember(db, place, &rel, v.as_deref())?;
    }
    Ok(())
}

/// One pass: the files under `only` (each a file or a folder, from either vault's root), or every file of both. What
/// is deleted on Demido's side is kept in `kept_in`.
pub fn step(db: &Db, place: &str, here: &Path, there: &Path, only: Option<&[String]>, kept_in: &Path, versions: &mut Versions) -> Result<Stepped> {
    let state = remembered(db, place)?;
    let mut paths: BTreeSet<String> = BTreeSet::new();
    match only {
        None => {
            paths.extend(files_under(here));
            paths.extend(files_under(there));
            paths.extend(state.keys().cloned());
        }
        Some(list) => {
            for p in list {
                let p = p.trim_matches('/');
                if p.is_empty() || p.split('/').any(skipped) {
                    continue;
                }
                paths.insert(p.to_string());
                for root in [here, there] {
                    if root.join(p).is_dir() {
                        paths.extend(files_under(&root.join(p)).into_iter().map(|f| format!("{p}/{f}")));
                    }
                }
                paths.extend(state.keys().filter(|k| k.starts_with(&format!("{p}/"))).cloned());
            }
        }
    }
    let mut out = Stepped::default();
    for p in paths {
        let (h_file, t_file) = (here.join(&p), there.join(&p));
        if h_file.is_dir() || t_file.is_dir() {
            continue;
        }
        let h = versions.of(&h_file);
        let t = versions.of(&t_file);
        if h == t {
            remember(db, place, &p, h.as_deref())?;
            continue;
        }
        let was = state.get(&p);
        let (changed_here, changed_there) = match was {
            None => (h.is_some(), t.is_some()),
            Some((sh, st)) => (h != *sh, t != *st),
        };
        match (changed_here, changed_there, &h, &t) {
            // Only one side changed: it is copied to the other, or its deletion is.
            (true, false, Some(v), _) | (true, true, Some(v), None) => {
                copy_file(&h_file, &t_file)?;
                remember(db, place, &p, Some(v))?;
                out.went.push(p);
            }
            (true, false, None, _) => {
                if t_file.exists() {
                    into_trash(there, &p)?;
                    out.deleted_there.push(p.clone());
                }
                remember(db, place, &p, None)?;
            }
            (false, true, _, Some(v)) | (true, true, None, Some(v)) => {
                copy_file(&t_file, &h_file)?;
                remember(db, place, &p, Some(v))?;
                out.came.push(p);
            }
            (false, true, _, None) => {
                if h_file.exists() {
                    crate::folder::delete(here, &p, kept_in, false)?;
                    out.deleted_here.push(p.clone());
                }
                remember(db, place, &p, None)?;
            }
            // Both changed, differently: both kept. Demido's side's stays the file; the other's goes beside it on
            // both sides.
            _ => {
                let copy = conflict_name(&p, now_ms());
                copy_file(&t_file, &here.join(&copy))?;
                copy_file(&t_file, &there.join(&copy))?;
                copy_file(&h_file, &t_file)?;
                remember(db, place, &p, h.as_deref())?;
                let c = versions.of(&here.join(&copy));
                remember(db, place, &copy, c.as_deref())?;
                out.conflicts.push(copy);
            }
        }
    }
    Ok(out)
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

    #[test]
    fn two_vaults_are_kept_in_step_both_ways_and_nothing_is_lost() {
        let (here, there, kept) = (crate::testing::TempDir::new("demido-step-here"), crate::testing::TempDir::new("demido-step-there"), crate::testing::TempDir::new("demido-step-kept"));
        let db = Db::memory().unwrap();
        let mut v = Versions::default();
        write(&here, "Mine.md", "mine");
        write(&there, "Theirs.md", "theirs");
        write(&there, "folder/Deep.md", "deep");
        write(&there, ".obsidian/app.json", "{}");
        write(&here, "Both.md", "same");
        write(&there, "Both.md", "same");
        // The first pass: each side's files go to the other; Obsidian's settings stay where they are.
        let first = step(&db, "v", &here, &there, None, &kept, &mut v).unwrap();
        assert_eq!((first.came.len(), first.went.len(), first.conflicts.len()), (2, 1, 0), "{first:?}");
        assert_eq!(read(&there, "Mine.md").as_deref(), Some("mine"));
        assert_eq!(read(&here, "folder/Deep.md").as_deref(), Some("deep"));
        assert!(read(&here, ".obsidian/app.json").is_none());

        // A change on one side goes to the other; nothing more happens on a pass with nothing new.
        write(&there, "Theirs.md", "theirs, changed in Obsidian");
        let second = step(&db, "v", &here, &there, Some(&["Theirs.md".into()]), &kept, &mut v).unwrap();
        assert_eq!(second.came, ["Theirs.md"]);
        assert_eq!(read(&here, "Theirs.md").as_deref(), Some("theirs, changed in Obsidian"));
        assert!(step(&db, "v", &here, &there, None, &kept, &mut v).unwrap().is_empty());

        // Deleted in Demido's: into the other vault's trash. Deleted in the other: kept in Demido's deleted files.
        std::fs::remove_file(here.join("Mine.md")).unwrap();
        std::fs::remove_dir_all(there.join("folder")).unwrap();
        let third = step(&db, "v", &here, &there, Some(&["Mine.md".into(), "folder".into()]), &kept, &mut v).unwrap();
        assert_eq!((third.deleted_there.as_slice(), third.deleted_here.as_slice()), (["Mine.md".to_string()].as_slice(), ["folder/Deep.md".to_string()].as_slice()));
        assert_eq!(read(&there, ".trash/Mine.md").as_deref(), Some("mine"));
        assert!(!here.join("folder/Deep.md").exists() && !crate::folder::deleted(&kept).unwrap().is_empty(), "kept, to be put back");

        // Changed on both sides: both kept, the other's beside it on both sides.
        write(&here, "Both.md", "changed in Demido");
        write(&there, "Both.md", "changed in Obsidian");
        let fourth = step(&db, "v", &here, &there, None, &kept, &mut v).unwrap();
        assert_eq!(fourth.conflicts.len(), 1, "{fourth:?}");
        let copy = &fourth.conflicts[0];
        assert!(copy.starts_with("Both (conflict, ") && copy.ends_with(").md"), "{copy}");
        assert_eq!((read(&here, "Both.md").as_deref(), read(&there, "Both.md").as_deref()), (Some("changed in Demido"), Some("changed in Demido")));
        assert_eq!((read(&here, copy).as_deref(), read(&there, copy).as_deref()), (Some("changed in Obsidian"), Some("changed in Obsidian")));
        assert!(step(&db, "v", &here, &there, None, &kept, &mut v).unwrap().is_empty(), "in step again");
    }

    #[test]
    fn an_imported_vault_leaves_obsidians_own_folders_behind() {
        let (from, to) = (crate::testing::TempDir::new("demido-import-from"), crate::testing::TempDir::new("demido-import-to"));
        write(&from, "A.md", "a");
        write(&from, "pics/b.png", "b");
        write(&from, ".obsidian/workspace.json", "{}");
        write(&from, ".trash/Old.md", "old");
        assert_eq!(copy_vault(&from, &to).unwrap(), 2);
        assert!(to.join("pics/b.png").exists() && !to.join(".obsidian").exists() && !to.join(".trash").exists());
        assert_eq!(conflict_name("a/b.c.md", 0).split(" (conflict, ").next(), Some("a/b.c"));
    }
}
