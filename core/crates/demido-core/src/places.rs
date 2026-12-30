//! Places (DECISIONS I8, research note 46): the folders the Files window reaches. Only those the person adds (their
//! home folder offered first), Demido's own vault and the vaults made or imported in Demido's folder, and each
//! session's folder; never the rest of the computer. A place is remembered by its path; forgetting it touches nothing
//! in it. A vault is a place whose Markdown is read as Obsidian's (`vaults`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::db::Db;
use crate::{Error, Result, now_ms};

/// Demido's own vault: there from the first time it is needed, in Demido's folder.
pub const OWN_VAULT: &str = "vault";

/// A place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Place {
    /// For a session's folder, `session:` and the session's id.
    pub id: String,
    /// `folder` (one the person added), `vault`, or `session` (a session's folder).
    pub kind: String,
    pub name: String,
    /// Its full path on the computer the core runs on.
    pub path: String,
    /// In Demido's own folder: Demido's vault, or one made or imported there.
    pub own: bool,
    /// An Obsidian vault elsewhere kept in step with this one, both ways (DECISIONS I10).
    pub keep_in_step: Option<String>,
    /// Obsidian has opened it: it has `.obsidian/`.
    pub obsidian: bool,
    /// It is not there now: a disk not attached, a folder moved or deleted.
    pub missing: bool,
    pub created_at: i64,
    /// How keeping it in step stands: why it is held, and what could not be. None when it is not kept in step, or no
    /// pass was made yet.
    #[serde(default)]
    pub in_step: Option<crate::vaults::sync::InStep>,
}

pub struct Places {
    db: Arc<Db>,
    home: PathBuf,
}

/// A name made from a folder's path: its last part.
fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| path.display().to_string())
}

/// Whether a path (a real one) is in the vaults of a Demido's folder: the only part of it that is the person's to open.
fn in_the_vaults_of(home: &Path, path: &Path) -> bool {
    ["vault", "vaults"].iter().any(|v| path.starts_with(home.join(v)))
}

/// The Demido's own folder a path (a real one) is in, if it is in one. Known by the database in it, so that it is found
/// wherever it is, and one of another Demido, or a copy the person keeps, is left alone too.
fn demidos_folder(path: &Path) -> Option<&Path> {
    path.ancestors().find(|a| a.join("demido.db").is_file())
}

/// Whether a path (a real one) is in Demido's own folder, which holds its database and the person's keys, and not in
/// one of its vaults: never opened for a session, whatever folder holds it.
pub(crate) fn is_demidos_own(path: &Path) -> bool {
    demidos_folder(path).is_some_and(|home| !in_the_vaults_of(home, path))
}

/// The same for a folder by its name in one held open, when the folders above it are known not to be.
pub(crate) fn is_demidos_own_from(dir: &crate::beneath::Dir, name: &std::ffi::OsStr) -> bool {
    dir.dir(name).is_ok_and(|own| own.look(std::ffi::OsStr::new("demido.db")).is_ok_and(|m| m.is_file()))
}

/// The person's own home folder.
fn home_of_the_person() -> Option<PathBuf> {
    directories::BaseDirs::new().and_then(|d| d.home_dir().canonicalize().ok())
}

/// Whether a folder (a real path) is the person's home, or holds it.
pub(crate) fn holds_the_home(folder: &Path) -> bool {
    home_of_the_person().is_some_and(|home| home.starts_with(folder))
}

/// Whether a model may work in a folder at all: not in the person's whole home. `Err` says why, to the model.
pub(crate) fn fit_for_a_model(folder: &Path) -> std::result::Result<(), String> {
    let real = folder.canonicalize().map_err(|_| "the session's folder is not there any more".to_string())?;
    if holds_the_home(&real) {
        return Err("this session's folder is the person's whole home folder, with their keys and passwords in it, so nothing in it is used. Ask them to choose a folder inside it, under Folder in this session".into());
    }
    Ok(())
}

/// Whether a file is one that other programs run or obey because of where it lies: in a folder of a program's own
/// (`~/.config`, `~/.ssh`), whose names say nothing by themselves, or where systems keep what starts by itself. The
/// folder and the file are real paths.
pub(crate) fn obeyed_by_place(folder: &Path, file: &Path) -> bool {
    if demidos_folder(folder).is_some_and(|home| in_the_vaults_of(home, folder)) {
        return false;
    }
    let names = |path: &Path| path.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    let on_the_way = names(folder);
    // Copies of a project that git and assistants keep for work beside it.
    let a_copy = |i: usize| on_the_way[i] == ".worktrees" || (on_the_way[i] == ".claude" && on_the_way.get(i + 1).is_some_and(|n| n == "worktrees"));
    if on_the_way.iter().enumerate().any(|(i, name)| name.starts_with('.') && !a_copy(i)) {
        return true;
    }
    // Windows keeps the folder for temporary files there too: what lies in it is no program's settings.
    if std::env::temp_dir().canonicalize().is_ok_and(|temp| file.starts_with(temp)) {
        return false;
    }
    let Some(at) = home_of_the_person().and_then(|home| file.strip_prefix(home).ok().map(names)) else { return false };
    matches!(at.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), ["bin" | "library" | "appdata", ..] | ["documents", "powershell" | "windowspowershell", ..])
}

/// A folder's name made fit for a path: letters, digits, spaces, `-` and `_`.
pub fn safe_name(name: &str) -> String {
    let kept: String = name.trim().chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    let kept = kept.trim_matches(['-', ' ']).to_string();
    if kept.is_empty() { "Vault".into() } else { kept.chars().take(60).collect() }
}

impl Places {
    pub fn new(db: Arc<Db>, home: &Path) -> Self {
        Self { db, home: home.to_path_buf() }
    }

    /// Where the small pictures of Files are kept: in Demido's own folder, never beside the person's.
    pub fn small_pictures(&self) -> PathBuf {
        self.home.join("cache").join("pictures")
    }

    /// Where the vaults made in Demido's folder are.
    pub fn vaults_dir(&self) -> PathBuf {
        self.home.join("vaults")
    }

    fn own(&self, path: &Path) -> bool {
        let home = self.home.canonicalize().unwrap_or_else(|_| self.home.clone());
        path.starts_with(&home)
    }

    fn of_row(&self, id: String, kind: String, name: String, path: String, keep_in_step: Option<String>, created_at: i64) -> Place {
        let p = PathBuf::from(&path);
        Place { own: self.own(&p), obsidian: p.join(".obsidian").is_dir(), missing: !p.is_dir(), id, kind, name, path, keep_in_step, created_at, in_step: None }
    }

    /// Every place the person added and every vault, Demido's own first; it is made the first time it is listed.
    pub fn list(&self) -> Result<Vec<Place>> {
        self.own_vault()?;
        let rows = self.db.with(|c| {
            let mut q = c.prepare("SELECT id, kind, name, path, keep_in_step, created_at FROM places ORDER BY CASE id WHEN 'vault' THEN 0 ELSE 1 END, kind DESC, name COLLATE NOCASE")?;
            let rows =
                q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, i64>(5)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        Ok(rows.into_iter().map(|(id, kind, name, path, keep, at)| self.of_row(id, kind, name, path, keep, at)).collect())
    }

    /// One place, by its id.
    pub fn get(&self, id: &str) -> Result<Place> {
        if id == OWN_VAULT {
            return self.own_vault();
        }
        let row = self.db.with(|c| {
            c.query_row("SELECT id, kind, name, path, keep_in_step, created_at FROM places WHERE id = ?1", [id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, i64>(5)?))
            })
            .map(Some)
            .or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(None) } else { Err(e) })
        })?;
        let (id, kind, name, path, keep, at) = row.ok_or_else(|| Error::NotFound("There is no such place in Files.".into()))?;
        Ok(self.of_row(id, kind, name, path, keep, at))
    }

    /// Demido's own vault, made the first time it is needed.
    pub fn own_vault(&self) -> Result<Place> {
        let path = self.home.join("vault");
        std::fs::create_dir_all(&path)?;
        let path = path.canonicalize()?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO places (id, kind, name, path, keep_in_step, created_at) VALUES (?1, 'vault', 'Demido''s vault', ?2, NULL, ?3) ON CONFLICT (id) DO NOTHING",
                rusqlite::params![OWN_VAULT, path.display().to_string(), now_ms()],
            )
        })?;
        let (name, keep, at) = self.db.with(|c| {
            c.query_row("SELECT name, keep_in_step, created_at FROM places WHERE id = ?1", [OWN_VAULT], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?)))
        })?;
        Ok(self.of_row(OWN_VAULT.into(), "vault".into(), name, path.display().to_string(), keep, at))
    }

    /// Adds a folder the person chose, where it is: a place of Files, or a vault (an Obsidian vault opened where it
    /// is). Not Demido's own folder, which holds its database and keys, nor a place already added.
    pub fn add(&self, path: &str, name: Option<&str>, kind: &str) -> Result<Place> {
        if !matches!(kind, "folder" | "vault") {
            return Err(Error::Invalid("A place is a folder or a vault.".into()));
        }
        let given = PathBuf::from(path.trim());
        if !given.is_absolute() {
            return Err(Error::Invalid("Give the folder's whole path, from the top of the computer.".into()));
        }
        let real = given.canonicalize().map_err(|_| Error::NotFound(format!("There is no folder \"{}\" on the computer Demido runs on.", given.display())))?;
        if !real.is_dir() {
            return Err(Error::Invalid(format!("\"{}\" is a file, not a folder.", real.display())));
        }
        let home = self.home.canonicalize().unwrap_or_else(|_| self.home.clone());
        let vaults = self.vaults_dir().canonicalize().ok();
        // A folder that holds Demido's own (the person's home) is a place; Demido's own folder in it is kept out of
        // reach (`outside_demido`).
        if real.starts_with(&home) && !vaults.as_ref().is_some_and(|v| real.starts_with(v)) {
            return Err(Error::Invalid("That is Demido's own folder: its database and keys are there, so it is not a place of Files.".into()));
        }
        let path_text = real.display().to_string();
        if let Some(there) = self.list()?.into_iter().find(|p| p.path == path_text) {
            return Err(Error::Busy(format!("That folder is in Files already, as \"{}\".", there.name)));
        }
        let id = uuid::Uuid::now_v7().to_string();
        let name = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| name_of(&real));
        self.db.with(|c| c.execute("INSERT INTO places (id, kind, name, path, keep_in_step, created_at) VALUES (?1, ?2, ?3, ?4, NULL, ?5)", rusqlite::params![id, kind, name, path_text, now_ms()]))?;
        self.get(&id)
    }

    /// A new vault in Demido's folder, empty.
    pub fn new_vault(&self, name: &str) -> Result<Place> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("Name the vault.".into()));
        }
        let dir = self.vaults_dir();
        std::fs::create_dir_all(&dir)?;
        let base = safe_name(name);
        let mut path = dir.join(&base);
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{base} {n}"));
            n += 1;
        }
        std::fs::create_dir_all(&path)?;
        let real = path.canonicalize()?;
        let id = uuid::Uuid::now_v7().to_string();
        self.db.with(|c| {
            c.execute("INSERT INTO places (id, kind, name, path, keep_in_step, created_at) VALUES (?1, 'vault', ?2, ?3, NULL, ?4)", rusqlite::params![id, name, real.display().to_string(), now_ms()])
        })?;
        self.get(&id)
    }

    /// A new name for a place: what Files shows. The folder keeps its own.
    pub fn rename(&self, id: &str, name: &str) -> Result<Place> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("Give it a name.".into()));
        }
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE places SET name = ?2 WHERE id = ?1", rusqlite::params![id, name]))?;
        self.get(id)
    }

    /// Keeps a vault in Demido's folder in step with an Obsidian vault elsewhere, both ways, or (`None`) stops.
    pub fn keep_in_step(&self, id: &str, with: Option<&str>) -> Result<Place> {
        let place = self.get(id)?;
        let with = match with {
            None => None,
            Some(path) => {
                if place.kind != "vault" || !place.own {
                    return Err(Error::Invalid("Only a vault in Demido's own folder is kept in step with another.".into()));
                }
                let real = PathBuf::from(path.trim()).canonicalize().map_err(|_| Error::NotFound(format!("There is no folder \"{}\".", path.trim())))?;
                if !real.is_dir() {
                    return Err(Error::Invalid(format!("\"{}\" is not a folder.", real.display())));
                }
                let mine = PathBuf::from(&place.path);
                if real.starts_with(&mine) || mine.starts_with(&real) {
                    return Err(Error::Invalid("A vault cannot be kept in step with a folder inside it, or one it is inside.".into()));
                }
                Some(real.display().to_string())
            }
        };
        // What was the same on both sides is so of these two folders only. Kept for another folder, every file that one
        // does not have would look deleted there.
        let anew = with != place.keep_in_step;
        self.db.with(|c| {
            let both = c.unchecked_transaction()?;
            if anew {
                both.execute("DELETE FROM vault_sync WHERE place_id = ?1", [id])?;
            }
            both.execute("UPDATE places SET keep_in_step = ?2 WHERE id = ?1", rusqlite::params![id, with])?;
            both.commit()
        })?;
        self.get(id)
    }

    /// Forgets a place: Files no longer shows it, and nothing in it is touched. Demido's own vault stays.
    pub fn forget(&self, id: &str) -> Result<Place> {
        if id == OWN_VAULT {
            return Err(Error::Invalid("Demido's own vault stays in Files.".into()));
        }
        let place = self.get(id)?;
        self.db.with(|c| {
            c.execute("DELETE FROM places WHERE id = ?1", [id])?;
            c.execute("DELETE FROM vault_sync WHERE place_id = ?1", [id])
        })?;
        Ok(place)
    }

    pub(crate) fn db(&self) -> &Arc<Db> {
        &self.db
    }

    /// Whether a path is out of Demido's own folder (its database, keys, models), or in one of its vaults: a place
    /// that holds Demido's folder (the person's home) never reaches into it.
    pub fn outside_demido(&self, path: &Path) -> bool {
        let home = self.home.canonicalize().unwrap_or_else(|_| self.home.clone());
        let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        !real.starts_with(&home) || in_the_vaults_of(&home, &real)
    }

    /// Whether Demido's own folder is a path, or lies in it.
    pub fn holds_demido(&self, path: &Path) -> bool {
        let home = self.home.canonicalize().unwrap_or_else(|_| self.home.clone());
        home.starts_with(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demidos_own_folder_is_known_wherever_it_is_and_its_vaults_are_the_persons() {
        let dir = crate::testing::TempDir::new("demido-places-own");
        let root = dir.canonicalize().unwrap();
        std::fs::create_dir_all(root.join("share/demido/vaults/Ideas")).unwrap();
        std::fs::create_dir_all(root.join("share/demido/vault")).unwrap();
        std::fs::write(root.join("share/demido/demido.db"), "").unwrap();
        for own in ["share/demido", "share/demido/key", "share/demido/vault-keys.json", "share/demido/models/new.gguf", "share/demido/vaults-of-mine"] {
            assert!(is_demidos_own(&root.join(own)), "{own}");
        }
        for not in ["share", "share/other", "share/demido/vault/a.md", "share/demido/vaults/Ideas/a.md"] {
            assert!(!is_demidos_own(&root.join(not)), "{not}");
        }
    }

    #[test]
    fn what_other_programs_obey_is_told_by_where_it_lies() {
        let home = home_of_the_person().expect("a home to test with");
        let in_home = |folder: &str, file: &str| obeyed_by_place(&home.join(folder), &home.join(folder).join(file));
        assert!(in_home(".config/autostart", "a.desktop") && in_home("work/.git", "config") && in_home("bin", "tool") && in_home("Documents", "PowerShell/profile.ps1"));
        assert!(!in_home("work", "bin/tool") && !in_home("Documents", "letter.txt") && !in_home("work/.claude/worktrees/one", "src/main.rs") && !in_home("work/.worktrees/one", "a.txt"));
        // The person's whole home, and what holds it, are no folder to give a model.
        assert!(holds_the_home(&home) && holds_the_home(home.parent().unwrap()) && !holds_the_home(&home.join("work")));
        assert!(fit_for_a_model(&home).unwrap_err().contains("home folder"));
    }

    #[test]
    fn places_are_only_those_added_and_demidos_own_folder_is_never_one() {
        let home = crate::testing::TempDir::new("demido-places-home");
        let elsewhere = crate::testing::TempDir::new("demido-places-elsewhere");
        std::fs::create_dir_all(elsewhere.join("Notes/.obsidian")).unwrap();
        let places = Places::new(Arc::new(Db::memory().unwrap()), &home);
        let listed = places.list().unwrap();
        assert_eq!(listed.iter().map(|p| (p.id.as_str(), p.kind.as_str(), p.own)).collect::<Vec<_>>(), [("vault", "vault", true)], "Demido's own vault, made when first listed");

        let notes = places.add(&elsewhere.join("Notes").display().to_string(), None, "vault").unwrap();
        assert_eq!((notes.name.as_str(), notes.obsidian, notes.own, notes.missing), ("Notes", true, false, false));
        assert!(matches!(places.add(&elsewhere.join("Notes").display().to_string(), None, "folder"), Err(Error::Busy(_))), "the same folder twice");
        assert!(matches!(places.add(&home.display().to_string(), None, "folder"), Err(Error::Invalid(_))), "Demido's own folder");
        assert!(matches!(places.add("relative/path", None, "folder"), Err(Error::Invalid(_))));
        // A whole path on every system (on Windows one starts with its drive), to a folder that is not there.
        assert!(matches!(places.add(&elsewhere.join("no/such/folder/here").display().to_string(), None, "folder"), Err(Error::NotFound(_))));

        let made = places.new_vault("Ideas: 2026").unwrap();
        assert!(made.own && made.path.ends_with("Ideas- 2026"), "{}", made.path);
        let again = places.new_vault("Ideas: 2026").unwrap();
        assert!(again.path.ends_with("Ideas- 2026 2"), "never over one that is there");
        let stepped = places.keep_in_step(&made.id, Some(&elsewhere.join("Notes").display().to_string())).unwrap();
        assert!(stepped.keep_in_step.is_some());
        assert!(matches!(places.keep_in_step(&notes.id, Some(&made.path)), Err(Error::Invalid(_))), "only a vault in Demido's folder is kept in step");

        let forgotten = places.forget(&notes.id).unwrap();
        assert!(elsewhere.join("Notes/.obsidian").is_dir(), "forgetting touches nothing in it: {}", forgotten.path);
        assert!(places.forget(OWN_VAULT).is_err());
        assert_eq!(places.list().unwrap().len(), 3);
    }
}
