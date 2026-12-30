//! What can go wrong, said in words a person can act on. What the system said of a file or the database is kept inside
//! (`source`), for the log.

use std::io::ErrorKind;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Demido's database could not be used: {}.", of_the_database(.0))]
    Db(#[from] rusqlite::Error),
    #[error("A file could not be read or written: {}.", of_a_file(.0))]
    Io(#[from] std::io::Error),
    #[error("That is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("There is no setting called \"{0}\".")]
    UnknownSetting(String),
    /// Something by that name does not exist. The text says what was looked for.
    #[error("{0}")]
    NotFound(String),
    /// It cannot be done right now because something else is under way. The text says what.
    #[error("{0}")]
    Busy(String),
    /// Another computer did not answer, or answered with a refusal. The text says which and what to try.
    #[error("{0}")]
    Net(String),
    /// The person stopped it.
    #[error("{0}")]
    Stopped(String),
    /// The caller asked for something that cannot be done as asked. The text says what to change.
    #[error("{0}")]
    Invalid(String),
    /// The conversation does not fit in what the model can hold: the runtime or the provider said so. A turn makes
    /// the conversation shorter once, by itself, and tries again (research note 42, from pi).
    #[error("{0}")]
    TooLong(String),
    /// The vault is locked (DECISIONS U41): what needs one of its keys waits until the person unlocks it.
    #[error("{0}")]
    Locked(String),
    /// The system's keyring does not give a key now: it is locked, its prompt was dismissed, or it does not answer yet.
    /// It may a minute later, so what needs the key tries again; a key that is gone is `Invalid`.
    #[error("{0}")]
    Keyring(String),
    /// It was asked of another computer, and nobody can say whether it was done: the answer never came. What was sent
    /// may have arrived; every other error of a sending says for certain that it did not.
    #[error("{0}")]
    Unsure(String),
    /// A service says this was too fast, and how long it is to be left alone: what was asked was not done, and nothing is
    /// asked of it by itself before then.
    #[error("{why}")]
    TooFast { why: String, wait: std::time::Duration },
    /// What was to be changed is no longer what the change was made to: a file written since it was opened.
    #[error("{0}")]
    Changed(String),
    #[error("{0}")]
    Other(String),
}

/// Why a file could not be read or written, to go into a sentence.
pub(crate) fn of_a_file(e: &std::io::Error) -> String {
    // Written by a program, not by the system: words already.
    if e.get_ref().is_some() {
        return e.to_string().trim_end_matches('.').to_string();
    }
    match e.kind() {
        ErrorKind::NotFound => "it is not there".into(),
        ErrorKind::PermissionDenied => "Demido is not allowed to".into(),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full".into(),
        ErrorKind::ReadOnlyFilesystem => "its disk can only be read".into(),
        ErrorKind::AlreadyExists => "there is one by that name already".into(),
        ErrorKind::IsADirectory => "it is a folder".into(),
        ErrorKind::NotADirectory => "what should be a folder is a file".into(),
        ErrorKind::DirectoryNotEmpty => "the folder is not empty".into(),
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => "another program is using it".into(),
        ErrorKind::InvalidFilename => "its name cannot be used on this disk".into(),
        ErrorKind::FileTooLarge => "it is too large for its disk".into(),
        ErrorKind::CrossesDevices => "it cannot be moved to another disk like that".into(),
        // On Windows a file that is open elsewhere has no kind of its own.
        _ if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => "another program is using it".into(),
        _ => without_number(&e.to_string()),
    }
}

/// What the system said, without its number for it.
pub(crate) fn without_number(said: &str) -> String {
    said.split(" (os error ").next().unwrap_or(said).trim().trim_end_matches('.').to_string()
}

fn of_the_database(e: &rusqlite::Error) -> String {
    use rusqlite::ErrorCode as C;
    match e.sqlite_error_code() {
        Some(C::DiskFull) => "the disk is full".into(),
        Some(C::DatabaseBusy | C::DatabaseLocked) => "it is busy. Try again in a moment".into(),
        Some(C::ReadOnly | C::PermissionDenied | C::CannotOpen) => "Demido may not read or write it. Its folder has to be yours".into(),
        Some(C::SystemIoFailure) => "the disk gave an error".into(),
        Some(C::DatabaseCorrupt | C::NotADatabase) => "it is damaged".into(),
        _ => e.to_string().trim_end_matches('.').to_string(),
    }
}

impl Error {
    /// A service was asked too fast: who says so, and for how long it is to be left alone.
    pub fn too_fast(who: &str, wait: std::time::Duration) -> Self {
        let (s, of) = (wait.as_secs_f64().ceil().max(1.0) as u64, |n: u64, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") });
        let long = match s {
            0..60 => of(s, "second"),
            60..3600 => of(s.div_ceil(60), "minute"),
            _ => of(s.div_ceil(3600), "hour"),
        };
        Self::TooFast { why: format!("{who} says this was too fast, so it was not done. Try again in {long}."), wait }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_fails_is_said_in_words() {
        use std::io::Error as Io;
        for (e, words) in [
            (Io::from(ErrorKind::NotFound), "A file could not be read or written: it is not there."),
            (Io::from(ErrorKind::StorageFull), "A file could not be read or written: the disk is full."),
            (Io::other("Two folders have that name."), "A file could not be read or written: Two folders have that name."),
        ] {
            assert_eq!(Error::from(e).to_string(), words);
        }
        // Whatever the system says, its number is not for a person.
        for number in 1..135 {
            let said = Error::from(Io::from_raw_os_error(number)).to_string();
            assert!(!said.contains("os error") && said.len() > 40, "{number}: {said}");
        }
        let full = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), Some("database or disk is full".into()));
        let e = Error::from(full);
        assert_eq!(e.to_string(), "Demido's database could not be used: the disk is full.");
        assert!(std::error::Error::source(&e).is_some_and(|s| s.to_string().contains("disk")), "what it was is still there for the log");
    }
}
