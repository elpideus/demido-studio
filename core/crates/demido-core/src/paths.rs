//! Where Demido keeps its files.
//!
//! One folder holds everything: the system's data folder for the user (`~/.local/share/demido` on Linux,
//! `~/Library/Application Support/demido` on macOS, `%LOCALAPPDATA%\demido\data` on Windows), or whatever `DEMIDO_HOME`
//! names. Nothing is written anywhere else.

use std::path::{Path, PathBuf};

use crate::{Error, Result};

#[derive(Clone, Debug)]
pub struct Paths {
    pub home: PathBuf,
}

impl Paths {
    /// `DEMIDO_HOME` if set, otherwise the system's data folder for this user.
    pub fn resolve() -> Result<Self> {
        if let Some(home) = std::env::var_os("DEMIDO_HOME").filter(|h| !h.is_empty()) {
            return Ok(Self::at(PathBuf::from(home)));
        }
        directories::ProjectDirs::from("", "", "demido")
            // The part of a Windows profile that stays on this computer: a company's network copies the other at every sign-in,
            // and models are gigabytes (DECISIONS F52). Elsewhere there is one folder for both.
            .map(|d| Self::at(d.data_local_dir().to_path_buf()))
            .ok_or_else(|| Error::Other("Could not find your home folder. Set DEMIDO_HOME to a folder Demido may use.".into()))
    }

    pub fn at(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    /// Makes the folder if it is not there yet.
    pub fn ensure(&self) -> Result<&Self> {
        std::fs::create_dir_all(&self.home)?;
        Ok(self)
    }

    /// Whether Demido can write in its folder: without that, nothing of it works. Why not is said in words.
    pub fn writable(&self) -> Result<()> {
        let tried = self.home.join(".demido-tried");
        std::fs::create_dir_all(&self.home)
            .and_then(|()| std::fs::write(&tried, b""))
            .and_then(|()| std::fs::remove_file(&tried))
            .map_err(|e| Error::Other(format!("Demido cannot write in its folder, {}: {e}. The folder has to be yours, on a disk with room. DEMIDO_HOME names another one.", self.home.display())))
    }

    pub fn db(&self) -> PathBuf {
        self.home.join("demido.db")
    }
    /// The key every request needs. Readable by the user only.
    pub fn key(&self) -> PathBuf {
        self.home.join("key")
    }
    /// Written while a server runs: where it listens. The command line reads it to find the server.
    pub fn running(&self) -> PathBuf {
        self.home.join("running.json")
    }
    pub fn home(&self) -> &Path {
        &self.home
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_cannot_be_written_is_said_by_its_name() {
        let home = crate::testing::TempDir::new("paths");
        Paths::at(home.join("new")).writable().unwrap();
        assert_eq!(std::fs::read_dir(home.join("new")).unwrap().count(), 0, "nothing is left of the try");
        std::fs::write(home.join("a file"), b"").unwrap();
        let why = Paths::at(home.join("a file")).writable().unwrap_err().to_string();
        assert!(why.contains("a file") && why.contains("DEMIDO_HOME"), "{why}");
    }
}
