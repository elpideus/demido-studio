//! What can go wrong, said in words a person can act on.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Storage failed: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("A file could not be read or written: {0}")]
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
