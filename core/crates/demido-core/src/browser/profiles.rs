//! The person's sets of sign-ins (DECISIONS Z20, research note 47): each a profile folder of Chrome's in Demido's own,
//! run as a headless shell of its own when something uses it. Demido makes "Mine" first; the person may make more,
//! rename them, and delete one, which deletes its sign-ins. Beside them is Private: an empty profile with a context of
//! its own for each session, as Demido's browser was before (Z3). Each session uses one: the one the person chose for
//! it, or the one Settings names for new sessions.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::db::Db;
use crate::{Error, Result, now_ms};

/// The profile with nothing of the person's: each session's cookies its own, gone when its browser closes.
pub const PRIVATE: &str = "private";
/// The profile Demido makes first.
pub const MINE: &str = "mine";

/// A set of sign-ins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Private: nothing kept, a context of its own for each session.
    pub private: bool,
    /// The person's alone: no session uses it, nor is told of it (Z34).
    pub alone: bool,
    /// How much its folder holds, in bytes: its sign-ins, its storage, its cache.
    pub size: u64,
    pub created_at: i64,
}

pub struct Profiles {
    db: Arc<Db>,
    /// Where each profile's folder is.
    dir: PathBuf,
}

fn size_of(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

impl Profiles {
    pub fn new(db: Arc<Db>, dir: PathBuf) -> Self {
        Self { db, dir }
    }

    /// A profile's folder (Chrome's `--user-data-dir`).
    pub fn folder(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    fn private(&self) -> Profile {
        Profile { id: PRIVATE.into(), name: "Private".into(), private: true, alone: false, size: 0, created_at: 0 }
    }

    fn mine(&self) -> Result<()> {
        self.db.with(|c| c.execute("INSERT INTO browser_profiles (id, name, created_at) VALUES (?1, 'Mine', ?2) ON CONFLICT (id) DO NOTHING", rusqlite::params![MINE, now_ms()]))?;
        Ok(())
    }

    /// Every profile: the person's, Mine first, then Private.
    pub fn list(&self) -> Result<Vec<Profile>> {
        self.mine()?;
        let rows = self.db.with(|c| {
            let mut q = c.prepare("SELECT id, name, created_at, alone FROM browser_profiles ORDER BY CASE id WHEN 'mine' THEN 0 ELSE 1 END, created_at")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        let mut out: Vec<Profile> = rows.into_iter().map(|(id, name, created_at, alone)| Profile { size: size_of(&self.folder(&id)), id, name, private: false, alone, created_at }).collect();
        out.push(self.private());
        Ok(out)
    }

    pub fn get(&self, id: &str) -> Result<Profile> {
        if id == PRIVATE {
            return Ok(self.private());
        }
        self.list()?.into_iter().find(|p| p.id == id).ok_or_else(|| Error::NotFound("There is no such set of sign-ins.".into()))
    }

    /// A new set of sign-ins, empty.
    pub fn add(&self, name: &str) -> Result<Profile> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(Error::Invalid("Name it, in at most 40 characters.".into()));
        }
        if self.list()?.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
            return Err(Error::Busy(format!("There is a \"{name}\" already.")));
        }
        let id = uuid::Uuid::now_v7().simple().to_string();
        self.db.with(|c| c.execute("INSERT INTO browser_profiles (id, name, created_at) VALUES (?1, ?2, ?3)", rusqlite::params![id, name, now_ms()]))?;
        self.get(&id)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<Profile> {
        let name = name.trim();
        if id == PRIVATE {
            return Err(Error::Invalid("Private keeps its name.".into()));
        }
        if name.is_empty() || name.chars().count() > 40 {
            return Err(Error::Invalid("Name it, in at most 40 characters.".into()));
        }
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE browser_profiles SET name = ?2 WHERE id = ?1", rusqlite::params![id, name]))?;
        self.get(id)
    }

    /// Makes a set the person's alone, or lets sessions use it again. Those that did use another meanwhile.
    pub fn set_alone(&self, id: &str, on: bool) -> Result<Profile> {
        if id == PRIVATE {
            return Err(Error::Invalid("Your own tabs in Private are yours alone already.".into()));
        }
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE browser_profiles SET alone = ?2 WHERE id = ?1", rusqlite::params![id, on]))?;
        self.get(id)
    }

    /// Whether a set is the person's alone.
    pub fn is_alone(&self, id: &str) -> bool {
        self.db.with(|c| c.query_row("SELECT alone FROM browser_profiles WHERE id = ?1", [id], |r| r.get(0))).unwrap_or(false)
    }

    /// Those a session may use, and a model is told of.
    pub fn for_sessions(&self) -> Result<Vec<Profile>> {
        Ok(self.list()?.into_iter().filter(|p| !p.alone).collect())
    }

    /// The same, for one of them.
    pub fn for_a_session(&self, id: &str) -> Result<Profile> {
        match self.get(id)? {
            p if p.alone => Err(Error::Invalid(format!("{} is yours alone: no session uses it.", p.name))),
            p => Ok(p),
        }
    }

    /// Forgets a set of sign-ins and deletes its folder: its cookies, storage and history, for good. Its browser
    /// must be stopped first. The sessions that used it use the one Settings names from then on.
    pub fn remove(&self, id: &str) -> Result<Profile> {
        if id == PRIVATE {
            return Err(Error::Invalid("Private keeps nothing, and is not deleted.".into()));
        }
        let profile = self.get(id)?;
        self.db.with(|c| {
            c.execute("DELETE FROM browser_profiles WHERE id = ?1", [id])?;
            c.execute("DELETE FROM browser_choices WHERE profile = ?1", [id])
        })?;
        let _ = std::fs::remove_dir_all(self.folder(id));
        // Demido's own first one is made again, empty, when it is next needed.
        Ok(profile)
    }

    /// The profile a session uses: the one chosen for it, if it is still there and not the person's alone; else `default`;
    /// else Mine, or Private when that is theirs alone too.
    pub fn of(&self, session: &str, default: &str) -> String {
        let chosen: Option<String> = self
            .db
            .with(|c| {
                c.query_row("SELECT profile FROM browser_choices WHERE session_id = ?1", [session], |r| r.get(0))
                    .map(Some)
                    .or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(None) } else { Err(e) })
            })
            .ok()
            .flatten();
        // Asked each time a place is looked for: without going through the folders, as the list does.
        let _ = self.mine();
        let valid = |id: &str| id == PRIVATE || self.db.with(|c| c.query_row("SELECT alone FROM browser_profiles WHERE id = ?1", [id], |r| r.get::<_, bool>(0))).is_ok_and(|alone| !alone);
        match chosen {
            Some(id) if valid(&id) => id,
            _ if valid(default) => default.to_string(),
            _ if !self.is_alone(MINE) => MINE.to_string(),
            _ => PRIVATE.to_string(),
        }
    }

    /// Chooses the profile a session uses.
    pub fn choose(&self, session: &str, profile: &str) -> Result<()> {
        self.for_a_session(profile)?;
        self.db.with(|c| c.execute("INSERT INTO browser_choices (session_id, profile) VALUES (?1, ?2) ON CONFLICT (session_id) DO UPDATE SET profile = ?2", rusqlite::params![session, profile]))?;
        Ok(())
    }

    /// Forgets what a deleted session chose.
    pub fn forget_session(&self, session: &str) {
        let _ = self.db.with(|c| c.execute("DELETE FROM browser_choices WHERE session_id = ?1", [session]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_of_sign_ins_are_made_chosen_and_deleted_with_their_folders() {
        let home = crate::testing::TempDir::new("demido-profiles");
        let profiles = Profiles::new(Arc::new(Db::memory().unwrap()), home.join("profiles"));
        let listed: Vec<(String, bool)> = profiles.list().unwrap().into_iter().map(|p| (p.name, p.private)).collect();
        assert_eq!(listed, [("Mine".to_string(), false), ("Private".to_string(), true)], "Mine first, made when first listed; Private last");
        let work = profiles.add("Work").unwrap();
        assert!(matches!(profiles.add("work"), Err(Error::Busy(_))), "the same name twice, whatever its capitals");
        assert!(matches!(profiles.rename(PRIVATE, "Mine too"), Err(Error::Invalid(_))));
        // A session uses Mine, or what Settings names, until another is chosen for it.
        assert_eq!(profiles.of("s1", MINE), MINE);
        assert_eq!(profiles.of("s1", PRIVATE), PRIVATE);
        profiles.choose("s1", &work.id).unwrap();
        assert_eq!(profiles.of("s1", MINE), work.id);
        assert!(profiles.choose("s1", "nothing-like-it").is_err());
        // The person's alone: no session is in it, may choose it, or is told of it.
        assert!(!work.alone && profiles.set_alone(&work.id, true).unwrap().alone && profiles.is_alone(&work.id));
        assert_eq!((profiles.of("s1", MINE).as_str(), profiles.of("s2", &work.id).as_str()), (MINE, MINE));
        assert!(matches!(profiles.choose("s2", &work.id), Err(Error::Invalid(_))));
        assert!(profiles.for_sessions().unwrap().iter().all(|p| p.id != work.id) && profiles.get(&work.id).is_ok());
        profiles.set_alone(MINE, true).unwrap();
        assert_eq!(profiles.of("s2", MINE), PRIVATE, "with every set the person's alone, a session has Private");
        assert!(profiles.set_alone(PRIVATE, true).is_err());
        profiles.set_alone(MINE, false).unwrap();
        profiles.set_alone(&work.id, false).unwrap();
        assert_eq!(profiles.of("s1", MINE), work.id, "what was chosen before holds again");
        // Deleted: its folder with it, and the sessions that used it back to the default.
        std::fs::create_dir_all(profiles.folder(&work.id).join("Default")).unwrap();
        std::fs::write(profiles.folder(&work.id).join("Default/Cookies"), b"signed in").unwrap();
        assert!(profiles.list().unwrap().iter().any(|p| p.id == work.id && p.size == 9));
        profiles.remove(&work.id).unwrap();
        assert!(!profiles.folder(&work.id).exists());
        assert_eq!(profiles.of("s1", MINE), MINE);
        assert!(profiles.remove(PRIVATE).is_err());
    }
}
