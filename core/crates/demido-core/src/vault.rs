//! Where keys are kept: the vault.
//!
//! A provider's key is the person's money, so (DECISIONS U1–U3, research note 05 §4.6):
//!
//! - **Its value is kept in the system's own keyring** when this computer has one: the Keychain on macOS,
//!   the Credential Manager on Windows, the Secret Service on Linux (KWallet, GNOME Keyring). Where there is
//!   none, as on a server without a desktop, it is kept in a file only the person's user can read
//!   (`vault-keys.json`, mode 0600 on Linux and macOS), and the Providers screen says which. Each key
//!   remembers where it went, so a computer that has a keyring one day and not the next still finds it.
//! - **A value goes in and never comes out.** The API, the command line, the log and the events give a
//!   key's name, where it is kept and its last four characters. Only the core reads a value, at the moment
//!   it calls the provider.
//! - **A model never sees one.** What a tool gives back has every kept value taken out before a model or
//!   the person reads it (`hide_in`), and a tool asked for with a kept value in it is not run (`holds_one`).
//!   A program that reads the file, or a page that echoes a key, gives back `[a key Demido keeps]`.
//!
//! What is written down about the keys, without their values, is `vault.json`.
//!
//! A key is named for its provider and the person's account there, `<provider>.<account>`: a provider may
//! hold several (DECISIONS U32).
//!
//! **The file can be locked** (DECISIONS U41 to U43; note 05 §4.6), for a server with no keyring: its values are
//! then sealed in `vault-keys.locked` (`locked`), opened with a passphrase, and, when the person turns it on, by
//! systemd when the server starts (a credential sealed to this computer). While it is locked, what needs one of its
//! keys waits (`Error::Locked`, `until_unlocked`). The Hugging Face token for gated models is kept here too
//! (`huggingface.main`, DECISIONS H8), and the person's keys for search services (`brave.main`, `exa.main`,
//! `tavily.main`, DECISIONS N17).

mod locked;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::files::{read_json, write_private};
use crate::{Error, Result, now_ms};

/// The keys there can be: a name, and what it is for.
pub const KNOWN: &[(&str, &str)] = &[
    ("anthropic", "Anthropic API key"),
    ("gemini", "Gemini API key (Google AI Studio)"),
    ("openrouter", "OpenRouter API key"),
    ("huggingface", "Hugging Face token, for gated models"),
    ("brave", "Brave Search API key"),
    ("exa", "Exa API key"),
    ("tavily", "Tavily API key"),
    ("tiingo", "Tiingo API token, for stock prices"),
    ("email", "Email password, or a Gmail app password"),
    ("bot", "A Telegram or Discord bot's token"),
    ("linked", "The sign-in of your own WhatsApp, Telegram or Discord account: a token or a session"),
    ("own", "The key of a model server of your own"),
    ("mcp", "Your sign-in or key at an MCP server"),
];

/// What a kept value is replaced with, wherever it would otherwise be shown.
pub const HIDDEN: &str = "[a key Demido keeps]";

/// A value shorter than this is not looked for in text: it would match ordinary words. No provider's key is.
const SHORTEST_LOOKED_FOR: usize = 8;

/// The name the keyring shows for Demido's keys.
const SERVICE: &str = "Demido Studio";

/// What is known about a kept key. Never its value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct KeyFacts {
    /// For example `anthropic`.
    pub name: String,
    /// What it is for, for a person.
    pub label: String,
    /// `keyring` (the system's own), `file` (`vault-keys.json`, readable only by this user) or `locked` (the file,
    /// locked: `vault-keys.locked`).
    pub kept_in: String,
    /// Its last four characters, so the person can tell which key it is. Empty for a password, whose end nobody needs to see.
    pub ends_with: String,
    /// Milliseconds since 1970.
    pub added_at: i64,
}

/// The vault as the person may see it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct VaultView {
    /// Where a key added now goes: `keyring`, `file` or `locked`.
    pub new_keys_go_to: String,
    /// The same in words, with the reason when it is the file.
    pub where_words: String,
    /// The file's lock (U41).
    pub lock: LockFacts,
    pub keys: Vec<KeyFacts>,
    /// The keys there can be, by name, with what each is for.
    pub known: Vec<KnownKey>,
}

/// How the file's lock stands (U41, U42).
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct LockFacts {
    /// The keys kept in a file are locked (`vault-keys.locked`), rather than kept plain.
    pub set_up: bool,
    /// What unlocks it: `passphrase`, and `systemd` when the server unlocks it by itself as it starts.
    pub by: Vec<String>,
    /// It is unlocked now: its keys can be read.
    pub unlocked: bool,
    /// Whether systemd can unlock it here (Linux, with systemd 256 or newer).
    pub systemd_possible: bool,
    /// The name of systemd's credential for it.
    pub credential: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct KnownKey {
    pub name: String,
    pub label: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    keys: Vec<KeyFacts>,
}

/// The system's keyring, or why Demido does not use one.
enum Keyring {
    Usable(Arc<keyring_core::CredentialStore>, &'static str),
    None(String),
}

pub struct Vault {
    /// `vault.json`: what is known about each key, without its value.
    index: PathBuf,
    /// `vault-keys.json`: the values of the keys that are kept in a file.
    file: PathBuf,
    /// Tells these keys apart from those of another Demido on the same computer (another `DEMIDO_HOME`).
    tag: String,
    keyring: Keyring,
    /// The keyring, when there was none as Demido started and one answered later (a desktop still signing in).
    later: std::sync::OnceLock<Keyring>,
    /// How to look for the keyring; `None` where keys are kept in the file on purpose.
    look: Option<fn() -> Keyring>,
    /// A look the keyring has not answered yet: whoever looks next waits for this one, and starts no other beside it.
    looking: Mutex<Option<std::sync::mpsc::Receiver<Keyring>>>,
    /// How long one look is waited for.
    patience: Duration,
    /// One reading at a time, away from the server's threads (`read`), and what the keyring last said no with.
    turn: tokio::sync::Mutex<Option<(std::time::Instant, String)>>,
    /// Values already read while Demido runs, by name, with the moment the key was added (a key replaced
    /// by the command line has another moment, and is read again).
    read: Mutex<HashMap<String, (i64, String)>>,
    /// One change at a time.
    writing: Mutex<()>,
    /// `vault-keys.locked`: the values kept in a file, locked (U41), once the lock is set up.
    locked: PathBuf,
    /// The locked file's own key while it is unlocked.
    open_key: Mutex<Option<locked::Key>>,
    /// Says whether the locked file is unlocked: what waits for one of its keys goes on when it is (U43).
    unlocked: tokio::sync::watch::Sender<bool>,
}

/// The name of systemd's credential that unlocks the vault of the Demido whose folder is `home` (U42): what its unit
/// asks for (`LoadCredentialEncrypted=`), and what is written in the person's credential store.
pub fn credential_name(home: &Path) -> String {
    format!("demido-vault-{}", home_tag(home))
}

fn home_tag(home: &Path) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(home.to_string_lossy().as_bytes());
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// Where the person's own systemd looks for an encrypted credential: `$XDG_CONFIG_HOME/credstore.encrypted`.
fn credstore() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("credstore.encrypted"))
}

/// Whether this computer's systemd can keep a credential for the person's own services: Linux, systemd 256 or newer
/// (`systemd-creds --user`).
fn systemd_possible() -> bool {
    if !cfg!(target_os = "linux") || cfg!(test) {
        return false;
    }
    std::process::Command::new("systemd-creds")
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(1).and_then(|v| v.parse::<u32>().ok()))
        .is_some_and(|v| v >= 256)
}

/// How long the keyring may take to answer that it is there. Demido opens without it after that, and looks again when a key
/// that is in it is asked for: a keyring that says nothing must not keep Demido from opening (U55).
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

const LOCKED_WORDS: &str = "The vault is locked: unlock it with its passphrase (in Demido's window, under Providers, or `demido keys unlock`), and what waits for a key goes on.";

/// Runs `f` on a thread of its own. The keyrings' libraries may start their own async runtime, which must
/// not happen on one of the server's threads.
fn apart<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join()).unwrap_or_else(|_| panic!("the keyring's thread stopped unexpectedly"))
}

impl Drop for Vault {
    /// The keyring is let go of apart too: the Secret Service's store closes its connection by blocking on an async
    /// runtime of its own, which panics on one of the server's threads (it did as the server stopped, PLAN's "Known and
    /// not yet explained" until a backtrace showed it).
    fn drop(&mut self) {
        let later = self.later.take().unwrap_or(Keyring::None(String::new()));
        for keyring in [std::mem::replace(&mut self.keyring, Keyring::None(String::new())), later] {
            if let Keyring::Usable(store, words) = keyring {
                apart(move || drop((store, words)));
            }
        }
    }
}

/// This system's keyring. Called on a thread of its own (`Vault::look_for_it`), which may wait.
fn platform_keyring() -> Keyring {
    #[cfg(target_os = "linux")]
    {
        match zbus_secret_service_keyring_store::Store::new() {
            Ok(store) => Keyring::Usable(store, "the Secret Service, your desktop's keyring (KWallet or GNOME Keyring)"),
            Err(e) => Keyring::None(crate::refused::logged("this session has no Secret Service", &e)),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match apple_native_keyring_store::keychain::Store::new() {
            Ok(store) => Keyring::Usable(store, "the macOS Keychain"),
            Err(e) => Keyring::None(crate::refused::logged("the Keychain could not be opened", &e)),
        }
    }
    #[cfg(windows)]
    {
        match windows_native_keyring_store::Store::new() {
            Ok(store) => Keyring::Usable(store, "the Windows Credential Manager"),
            Err(e) => Keyring::None(crate::refused::logged("the Credential Manager could not be opened", &e)),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Keyring::None("Demido does not know this system's keyring".into())
    }
}

/// What a key is for. A key is named `<provider>.<account>`: which provider, and which of the person's
/// accounts there (DECISIONS U32).
fn label_of(name: &str) -> Option<&'static str> {
    let (provider, account) = name.split_once('.')?;
    if account.is_empty() || !account.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    KNOWN.iter().find(|(n, _)| *n == provider).map(|(_, label)| *label)
}

/// The last four characters of a value.
fn last_four(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

impl Vault {
    /// The vault of the Demido whose data folder is `home`. Uses the system's keyring when there is one,
    /// unless `DEMIDO_VAULT=file` says to keep keys in the file (a server, or a trial that must not touch
    /// the person's keyring). Tests never touch a keyring.
    pub fn open(home: &Path) -> Self {
        let mut vault = Self::with(home, Keyring::None("tests keep keys in the file".into()));
        if std::env::var("DEMIDO_VAULT").is_ok_and(|v| v.trim() == "file") {
            vault.keyring = Keyring::None("DEMIDO_VAULT=file says to keep keys in the file".into());
        } else if !cfg!(test) {
            // Demido can start with the computer, before the desktop's keyring answers: it is looked for again then.
            vault.look = Some(platform_keyring);
            vault.keyring = vault.look_for_it();
        }
        // Started by systemd with the vault's credential (U42): unlocked by itself.
        if let Some(dir) = std::env::var_os("CREDENTIALS_DIRECTORY") {
            vault.unlock_with_credentials(Path::new(&dir));
        }
        vault
    }

    /// The same, with keys only ever kept in the file. For tests.
    pub fn in_file(home: &Path) -> Self {
        Self::with(home, Keyring::None("tests keep keys in the file".into()))
    }

    fn with(home: &Path, keyring: Keyring) -> Self {
        Self {
            index: home.join("vault.json"),
            file: home.join("vault-keys.json"),
            tag: home_tag(home),
            keyring,
            later: std::sync::OnceLock::new(),
            look: None,
            looking: Mutex::default(),
            patience: ANSWERS_WITHIN,
            turn: tokio::sync::Mutex::default(),
            read: Mutex::default(),
            writing: Mutex::default(),
            locked: home.join("vault-keys.locked"),
            open_key: Mutex::default(),
            unlocked: tokio::sync::watch::Sender::new(false),
        }
    }

    /// The keyring Demido uses: the one it started with, or the one that answered later.
    fn keyring(&self) -> &Keyring {
        self.later.get().unwrap_or(&self.keyring)
    }

    /// Looks for the keyring, for as long as that is waited for. One that has not answered by then is still listened to.
    fn look_for_it(&self) -> Keyring {
        let Some(look) = self.look else { return Keyring::None("keys are kept in the file".into()) };
        let mut looking = self.looking.lock().unwrap_or_else(|e| e.into_inner());
        let said = looking.take().unwrap_or_else(|| {
            // Handed from one thread to the other, never left lying between them: found when nobody waits any more, the
            // keyring is let go of on its own thread, as `drop` does.
            let (say, said) = std::sync::mpsc::sync_channel(0);
            std::thread::spawn(move || say.send(look()).is_ok());
            said
        });
        match said.recv_timeout(self.patience) {
            Ok(found) => found,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                tracing::warn!("The system's keyring has not answered for {} seconds: Demido goes on without it, and looks again when a key in it is needed", self.patience.as_secs());
                *looking = Some(said);
                Keyring::None("the system's keyring did not answer".into())
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Keyring::None("the system's keyring could not be asked".into()),
        }
    }

    /// Looks for the keyring again where there was none.
    fn look_again(&self) {
        if let (Keyring::None(_), Some(_)) = (self.keyring(), self.look)
            && let found @ Keyring::Usable(..) = self.look_for_it()
            && let Err(Keyring::Usable(store, words)) = self.later.set(found)
        {
            // Another thread found it first: this one is let go of, apart, as `drop` does.
            apart(move || drop((store, words)));
        }
    }

    /// A key's value, for async code: `get` on a thread that may wait. The keyring may ask the person for its
    /// password, and waits for them, which must not hold one of the server's threads. One at a time, and those that
    /// waited while the keyring said no get the same answer: five accounts starting together are one prompt, not five.
    pub(crate) async fn read(self: &Arc<Self>, name: &str) -> Result<Option<String>> {
        let Some(facts) = self.facts(name) else { return Ok(None) };
        // Read already, or kept in a file: nobody is asked for anything.
        let known = self.reading().get(name).is_some_and(|(added, _)| *added == facts.added_at);
        if known || facts.kept_in != "keyring" {
            return self.get(name);
        }
        let asked = std::time::Instant::now();
        let mut turn = self.turn.lock().await;
        if let Some((at, why)) = turn.as_ref()
            && *at >= asked
        {
            return Err(Error::Keyring(why.clone()));
        }
        let (me, key) = (self.clone(), name.to_string());
        let got = tokio::task::spawn_blocking(move || me.get(&key)).await.map_err(|e| Error::Other(e.to_string()))?;
        *turn = match &got {
            Err(Error::Keyring(why)) => Some((std::time::Instant::now(), why.clone())),
            _ => None,
        };
        got
    }

    /// `put`, for async code: on a thread that may wait, in turn with `read`.
    pub(crate) async fn keep(self: &Arc<Self>, name: &str, value: &str) -> Result<KeyFacts> {
        let _turn = self.turn.lock().await;
        let (me, name, value) = (self.clone(), name.to_string(), value.to_string());
        tokio::task::spawn_blocking(move || me.put(&name, &value)).await.map_err(|e| Error::Other(e.to_string()))?
    }

    /// `remove`, for async code, the same way. A key that is not kept is gone already.
    pub(crate) async fn forget(self: &Arc<Self>, name: &str) -> Result<()> {
        if self.facts(name).is_none() {
            return Ok(());
        }
        let _turn = self.turn.lock().await;
        let (me, name) = (self.clone(), name.to_string());
        match tokio::task::spawn_blocking(move || me.remove(&name)).await.map_err(|e| Error::Other(e.to_string()))? {
            Ok(_) | Err(Error::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// How a key is named in the keyring: `anthropic (1a2b3c4d)`, the second part telling this Demido's
    /// data folder from another's.
    fn account(&self, name: &str) -> String {
        format!("{name} ({})", self.tag)
    }

    /// Which keys are kept, and where. A list that is there and cannot be read is an error, not an empty list: saved
    /// over, it would leave the keys in the keyring with nobody knowing their names.
    fn index(&self) -> Result<Index> {
        Ok(read_json(&self.index)?.unwrap_or_default())
    }

    fn file_values(&self) -> Result<HashMap<String, String>> {
        Ok(read_json(&self.file)?.unwrap_or_default())
    }

    fn reading(&self) -> std::sync::MutexGuard<'_, HashMap<String, (i64, String)>> {
        self.read.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The keys, without their values, and where a new one would go.
    pub fn view(&self) -> VaultView {
        let lock = self.lock_facts();
        let (new_keys_go_to, where_words) = match self.keyring() {
            Keyring::Usable(_, words) => ("keyring", format!("Keys are kept in {words}.")),
            Keyring::None(why) if lock.set_up => (
                "locked",
                format!(
                    "Keys are kept in {}, locked with a passphrase{}: {why}.{}",
                    self.locked.display(),
                    if lock.by.iter().any(|b| b == "systemd") { ", and unlocked by systemd when the server starts" } else { "" },
                    if lock.unlocked { "" } else { " It is locked now: unlock it to use them." }
                ),
            ),
            Keyring::None(why) => ("file", format!("Keys are kept in {}, which only your user can read: {why}. A passphrase can lock it.", self.file.display())),
        };
        // A list of keys that cannot be read is said to be so, where the person looks for them.
        let (keys, where_words) = match self.index() {
            Ok(index) => (index.keys, where_words),
            Err(why) => (Vec::new(), why.to_string()),
        };
        VaultView { new_keys_go_to: new_keys_go_to.into(), where_words, lock, keys, known: KNOWN.iter().map(|(name, label)| KnownKey { name: name.to_string(), label: label.to_string() }).collect() }
    }

    /// What is known about one key, if it is kept.
    pub fn facts(&self, name: &str) -> Option<KeyFacts> {
        let index = self.index().map_err(|why| tracing::error!("{why}")).ok()?;
        index.keys.into_iter().find(|k| k.name == name)
    }

    /// Keeps a key, in place of the one of that name if there was one. Returns what is known about it now.
    pub fn put(&self, name: &str, value: &str) -> Result<KeyFacts> {
        let Some(label) = label_of(name) else {
            return Err(Error::NotFound(format!(
                "Demido keeps no key called \"{name}\". A key is named after its provider and account, as <provider>.<account>, for one of: {}.",
                KNOWN.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
            )));
        };
        let value = value.trim();
        // A mail account's password is whatever its provider takes: short, with spaces, in any letters.
        let password = name.starts_with("email.") && !value.is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control);
        // A server's sign-in can be long, and what goes in a header may have a space in it: "Bearer …".
        let password = password || (name.starts_with("mcp.") && !value.is_empty() && value.len() <= 16_384 && value.chars().all(|c| c.is_ascii_graphic() || c == ' '));
        if !password && value.chars().count() < SHORTEST_LOOKED_FOR {
            return Err(Error::Invalid(format!("That is too short to be a key: a key is at least {SHORTEST_LOOKED_FOR} characters.")));
        }
        if !password && (value.len() > 4096 || !value.chars().all(|c| c.is_ascii_graphic())) {
            return Err(Error::Invalid("That is not a key: a key is one word of letters, digits and signs, with no spaces.".into()));
        }
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        // Both read before anything is changed: when one cannot be, nothing is.
        let (mut index, mut in_file) = (self.index()?, self.file_values()?);
        let before = index.keys.iter().find(|k| k.name == name).cloned();
        // Into the keyring when there is one. When it says no, into the file, and the person is told where it went.
        let kept_in = match self.keyring() {
            Keyring::Usable(store, _) => {
                let (store, account, secret) = (store.clone(), self.account(name), value.to_string());
                match apart(move || keyring_core::Entry::new_in_store(&store, SERVICE, &account).and_then(|entry| entry.set_password(&secret))) {
                    Ok(()) => "keyring",
                    Err(e) => {
                        tracing::warn!("The keyring did not take the {name} key, so it goes to the file: {e}");
                        "file"
                    }
                }
            }
            Keyring::None(_) => "file",
        };
        // The file, locked when its lock is set up (U41): then it must be unlocked to take a key.
        let kept_in = if kept_in == "file" && self.locked.exists() { "locked" } else { kept_in };
        if kept_in == "locked" || before.as_ref().is_some_and(|b| b.kept_in == "locked") {
            let (sealed, key) = self.opened()?;
            let mut values = sealed.values(&key)?;
            if kept_in == "locked" {
                values.insert(name.to_string(), value.to_string());
            } else {
                values.remove(name);
            }
            write_private(&self.locked, &serde_json::to_string_pretty(&sealed.with_values(&key, &values)?)?)?;
        }
        if kept_in == "file" {
            in_file.insert(name.to_string(), value.to_string());
            write_private(&self.file, &serde_json::to_string_pretty(&in_file)?)?;
        } else if in_file.remove(name).is_some() {
            // It was in the file before: it is not there any more.
            write_private(&self.file, &serde_json::to_string_pretty(&in_file)?)?;
        }
        // It was in the keyring before and is in a file now: the old one goes.
        if kept_in != "keyring" && before.as_ref().is_some_and(|b| b.kept_in == "keyring") {
            self.forget_in_keyring(name);
        }
        let facts = KeyFacts {
            name: name.into(),
            label: label.into(),
            kept_in: kept_in.into(),
            ends_with: if name.starts_with("email.") || name.starts_with("mcp.") { String::new() } else { last_four(value) },
            added_at: now_ms(),
        };
        index.keys.retain(|k| k.name != name);
        index.keys.push(facts.clone());
        index.keys.sort_by(|a, b| a.name.cmp(&b.name));
        write_private(&self.index, &serde_json::to_string_pretty(&index)?)?;
        self.reading().insert(name.to_string(), (facts.added_at, value.to_string()));
        Ok(facts)
    }

    fn forget_in_keyring(&self, name: &str) {
        if let Keyring::Usable(store, _) = self.keyring() {
            let (store, account) = (store.clone(), self.account(name));
            let gone = apart(move || keyring_core::Entry::new_in_store(&store, SERVICE, &account).and_then(|entry| entry.delete_credential()));
            if let Err(e) = gone
                && !matches!(e, keyring_core::Error::NoEntry)
            {
                tracing::warn!("The {name} key could not be taken out of the keyring: {e}");
            }
        }
    }

    /// Lets a key go: it is deleted from wherever it was kept.
    pub fn remove(&self, name: &str) -> Result<KeyFacts> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let (mut index, mut in_file) = (self.index()?, self.file_values()?);
        let Some(gone) = index.keys.iter().find(|k| k.name == name).cloned() else {
            return Err(Error::NotFound(format!("No \"{name}\" key is kept.")));
        };
        if gone.kept_in == "locked" {
            let (sealed, key) = self.opened()?;
            let mut values = sealed.values(&key)?;
            values.remove(name);
            write_private(&self.locked, &serde_json::to_string_pretty(&sealed.with_values(&key, &values)?)?)?;
        }
        if gone.kept_in == "keyring" {
            self.forget_in_keyring(name);
        }
        if in_file.remove(name).is_some() {
            write_private(&self.file, &serde_json::to_string_pretty(&in_file)?)?;
        }
        index.keys.retain(|k| k.name != name);
        write_private(&self.index, &serde_json::to_string_pretty(&index)?)?;
        self.reading().remove(name);
        Ok(gone)
    }

    /// The value of a key, for the core to send to its provider. `None` when no such key is kept.
    pub(crate) fn get(&self, name: &str) -> Result<Option<String>> {
        let Some(facts) = self.index()?.keys.into_iter().find(|k| k.name == name) else { return Ok(None) };
        if let Some((added, value)) = self.reading().get(name)
            && *added == facts.added_at
        {
            return Ok(Some(value.clone()));
        }
        let value = match facts.kept_in.as_str() {
            "keyring" => {
                self.look_again();
                let Keyring::Usable(store, words) = self.keyring() else {
                    return Err(Error::Keyring(format!(
                        "The {} is kept in the system's keyring, and Demido cannot reach the keyring now. Start Demido from your desktop session, or add the key again.",
                        facts.label
                    )));
                };
                let (store, account) = (store.clone(), self.account(name));
                match apart(move || keyring_core::Entry::new_in_store(&store, SERVICE, &account).and_then(|entry| entry.get_password())) {
                    Ok(value) => value,
                    Err(keyring_core::Error::NoEntry) => return Err(Error::Invalid(format!("The {} is no longer in {words}: it was deleted there. Add it again.", facts.label))),
                    Err(e) => return Err(Error::Keyring(format!("{words} did not give the {}: {e}. If the keyring is locked, unlock it.", facts.label))),
                }
            }
            "locked" => {
                let (sealed, key) = self.opened()?;
                match sealed.values(&key)?.remove(name) {
                    Some(value) => value,
                    None => return Err(Error::Invalid(format!("The {} should be in {}, and it is not there. Add it again.", facts.label, self.locked.display()))),
                }
            }
            _ => match self.file_values()?.remove(name) {
                Some(value) => value,
                None => return Err(Error::Invalid(format!("The {} should be in {}, and it is not there. Add it again.", facts.label, self.file.display()))),
            },
        };
        self.reading().insert(name.to_string(), (facts.added_at, value.clone()));
        Ok(Some(value))
    }

    // ───────── the locked file (U41 to U43) ─────────

    fn sealed(&self) -> Result<Option<locked::Sealed>> {
        match read_json::<locked::Sealed>(&self.locked)? {
            Some(sealed) if sealed.format != locked::FORMAT => Err(Error::Other(format!("{} is of another kind ({}): a newer Demido made it.", self.locked.display(), sealed.format))),
            sealed => Ok(sealed),
        }
    }

    fn open_key(&self) -> std::sync::MutexGuard<'_, Option<locked::Key>> {
        self.open_key.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The locked file and its key, when it is unlocked.
    fn opened(&self) -> Result<(locked::Sealed, locked::Key)> {
        let sealed = self.sealed()?.ok_or_else(|| Error::Other("The vault's locked file is gone.".into()))?;
        let key = self.open_key().clone().ok_or_else(|| Error::Locked(LOCKED_WORDS.into()))?;
        Ok((sealed, key))
    }

    fn opened_with(&self, key: locked::Key) {
        *self.open_key() = Some(key);
        self.unlocked.send_replace(true);
    }

    /// How the lock stands.
    pub fn lock_facts(&self) -> LockFacts {
        let sealed = self.sealed().ok().flatten();
        LockFacts {
            // Also when it cannot be read: what is locked is still locked.
            set_up: self.locked.exists(),
            by: sealed.map(|s| s.locks.into_iter().map(|l| l.by).collect()).unwrap_or_default(),
            unlocked: self.open_key().is_some(),
            systemd_possible: systemd_possible(),
            credential: format!("demido-vault-{}", self.tag),
        }
    }

    /// Whether what needs a key may have to wait: the file is locked, and holds keys.
    pub fn is_locked(&self) -> bool {
        self.locked.exists() && self.open_key().is_none()
    }

    /// Waits until the locked file is unlocked; at once when there is no lock, or it is open (U43).
    pub async fn until_unlocked(&self) {
        let mut told = self.unlocked.subscribe();
        while self.is_locked() {
            if told.changed().await.is_err() {
                return;
            }
        }
    }

    /// Locks the keys kept in a file with a passphrase (U41), or changes it. The first time, the keys in the plain
    /// file move into the locked one, and the plain file is deleted. To change it, the vault must be unlocked and the
    /// passphrase it has now given.
    pub fn set_passphrase(&self, passphrase: &str, now: Option<&str>) -> Result<LockFacts> {
        if passphrase.chars().count() < 12 {
            return Err(Error::Invalid("A passphrase is at least 12 characters: a few words are easier to remember than a long word.".into()));
        }
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        match self.sealed()? {
            None => {
                let key = locked::random_key()?;
                let mut index = self.index()?;
                let mut plain = self.file_values()?;
                let moving: HashMap<String, String> = index.keys.iter().filter(|k| k.kept_in == "file").filter_map(|k| plain.remove(&k.name).map(|v| (k.name.clone(), v))).collect();
                let sealed = locked::Sealed::new(&key, vec![locked::Lock::passphrase(&key, passphrase)?], &moving)?;
                write_private(&self.locked, &serde_json::to_string_pretty(&sealed)?)?;
                for k in index.keys.iter_mut().filter(|k| moving.contains_key(&k.name)) {
                    k.kept_in = "locked".into();
                }
                write_private(&self.index, &serde_json::to_string_pretty(&index)?)?;
                // What was in the plain file and is not a kept key is not carried; the plain file goes.
                if self.file.exists() {
                    write_private(&self.file, "{}")?;
                    std::fs::remove_file(&self.file)?;
                }
                self.opened_with(key);
            }
            Some(mut sealed) => {
                let (_, key) = self.opened()?;
                if let Some(lock) = sealed.lock("passphrase")
                    && lock.open_with_passphrase(now.unwrap_or_default())?.is_none()
                {
                    return Err(Error::Invalid("That is not the vault's passphrase now: give it to change it.".into()));
                }
                sealed.locks.retain(|l| l.by != "passphrase");
                sealed.locks.insert(0, locked::Lock::passphrase(&key, passphrase)?);
                write_private(&self.locked, &serde_json::to_string_pretty(&sealed)?)?;
            }
        }
        Ok(self.lock_facts())
    }

    /// Takes the lock away (with its passphrase): the keys go back to the plain file only this user can read, and
    /// systemd's credential is deleted.
    pub fn remove_lock(&self, passphrase: &str) -> Result<LockFacts> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let Some(sealed) = self.sealed()? else { return Ok(self.lock_facts()) };
        let key =
            sealed.lock("passphrase").map(|l| l.open_with_passphrase(passphrase)).transpose()?.flatten().ok_or_else(|| Error::Invalid("That is not the vault's passphrase: the lock stays.".into()))?;
        let values = sealed.values(&key)?;
        let (mut index, mut plain) = (self.index()?, self.file_values()?);
        plain.extend(values);
        write_private(&self.file, &serde_json::to_string_pretty(&plain)?)?;
        for k in index.keys.iter_mut().filter(|k| k.kept_in == "locked") {
            k.kept_in = "file".into();
        }
        write_private(&self.index, &serde_json::to_string_pretty(&index)?)?;
        std::fs::remove_file(&self.locked)?;
        self.forget_credential();
        *self.open_key() = None;
        self.unlocked.send_replace(true);
        Ok(self.lock_facts())
    }

    /// Unlocks the locked file with its passphrase: its keys can be read until it is locked again, or the server stops.
    pub fn unlock(&self, passphrase: &str) -> Result<LockFacts> {
        let sealed = self.sealed()?.ok_or_else(|| Error::Invalid("The vault has no lock: its keys are not locked.".into()))?;
        if self.open_key().is_none() {
            let lock = sealed.lock("passphrase").ok_or_else(|| Error::Invalid("The vault has no passphrase.".into()))?;
            let key = lock.open_with_passphrase(passphrase)?.ok_or_else(|| Error::Invalid("That is not the vault's passphrase.".into()))?;
            // The key is right only if it opens the values.
            sealed.values(&key)?;
            self.opened_with(key);
        }
        Ok(self.lock_facts())
    }

    /// Locks it again: its key, and the values read from it, are let go.
    pub fn lock(&self) -> LockFacts {
        if self.locked.exists() {
            *self.open_key() = None;
            // Which were read from it: all of them, when that cannot be told.
            match self.index() {
                Ok(index) => self.reading().retain(|name, _| !index.keys.iter().any(|k| k.name == *name && k.kept_in == "locked")),
                Err(_) => self.reading().clear(),
            }
            self.unlocked.send_replace(false);
        }
        self.lock_facts()
    }

    /// Unlocks it with systemd's credential, when systemd gave one (the server started by its unit, U42).
    pub(crate) fn unlock_with_credentials(&self, dir: &Path) {
        let name = format!("demido-vault-{}", self.tag);
        let Ok(text) = std::fs::read_to_string(dir.join(&name)) else { return };
        let text = zeroize::Zeroizing::new(text);
        let opened = (|| {
            let sealed = self.sealed().ok()??;
            let key = sealed.lock("systemd")?.open_with(&locked::key_of_credential(&text)?)?;
            sealed.values(&key).ok()?;
            Some(key)
        })();
        match opened {
            Some(key) => {
                self.opened_with(key);
                tracing::info!("The vault was unlocked by systemd's credential {name}.");
            }
            None => tracing::warn!("systemd gave the credential {name}, and it does not unlock the vault: unlock it with its passphrase."),
        }
    }

    /// Lets systemd unlock the vault when the server starts (U42): a key made at random seals the vault's key once
    /// more, and is given to `systemd-creds` to keep, sealed to this computer (its TPM and its own secret), in the
    /// person's credential store. The server's unit asks for it (`LoadCredentialEncrypted=`). The vault must be
    /// unlocked, and its passphrase stays the way back in.
    pub fn systemd_on(&self) -> Result<LockFacts> {
        if !systemd_possible() {
            return Err(Error::Invalid("This computer's systemd cannot keep a credential for your own services: it needs Linux with systemd 256 or newer.".into()));
        }
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let (mut sealed, key) = self.opened()?;
        let store = credstore().ok_or_else(|| Error::Other("There is no folder for your credentials (no HOME).".into()))?;
        std::fs::create_dir_all(&store)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o700))?;
        }
        let name = format!("demido-vault-{}", self.tag);
        let unlock = locked::random_key()?;
        let given = locked::credential_text(&unlock);
        let mut sealing = std::process::Command::new("systemd-creds")
            .args(["--user", "encrypt", &format!("--name={name}"), "-"])
            .arg(store.join(&name))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| Error::Other(format!("systemd-creds could not be started: {}.", crate::error::of_a_file(&e))))?;
        {
            use std::io::Write;
            let mut input = sealing.stdin.take().ok_or_else(|| Error::Other("systemd-creds took nothing.".into()))?;
            input.write_all(given.as_bytes())?;
        }
        let done = sealing.wait_with_output()?;
        if !done.status.success() {
            return Err(Error::Invalid(format!("systemd-creds could not keep the credential: {}", String::from_utf8_lossy(&done.stderr).trim())));
        }
        sealed.locks.retain(|l| l.by != "systemd");
        sealed.locks.push(locked::Lock::systemd(&key, &unlock)?);
        write_private(&self.locked, &serde_json::to_string_pretty(&sealed)?)?;
        Ok(self.lock_facts())
    }

    /// systemd unlocks it no more: its seal is taken out, and its credential deleted.
    pub fn systemd_off(&self) -> Result<LockFacts> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut sealed) = self.sealed()? {
            sealed.locks.retain(|l| l.by != "systemd");
            write_private(&self.locked, &serde_json::to_string_pretty(&sealed)?)?;
        }
        self.forget_credential();
        Ok(self.lock_facts())
    }

    /// Tests: systemd's lock, as `systemd_on` makes it, without asking systemd; the key its credential would hold.
    #[cfg(test)]
    fn systemd_lock_for_a_test(&self) -> locked::Key {
        let (mut sealed, key) = self.opened().unwrap();
        let unlock = locked::random_key().unwrap();
        sealed.locks.push(locked::Lock::systemd(&key, &unlock).unwrap());
        write_private(&self.locked, serde_json::to_string_pretty(&sealed).unwrap()).unwrap();
        unlock
    }

    fn forget_credential(&self) {
        if let Some(store) = credstore() {
            let _ = std::fs::remove_file(store.join(format!("demido-vault-{}", self.tag)));
        }
    }

    /// Every kept value that can be read now.
    fn values(&self) -> Vec<String> {
        let known: Vec<String> = match self.index() {
            Ok(index) => index.keys.iter().filter_map(|k| self.get(&k.name).ok().flatten()).collect(),
            // Without the list, those read before and those in the plain file are still hidden.
            Err(_) => self.reading().values().map(|(_, value)| value.clone()).chain(self.file_values().unwrap_or_default().into_values()).collect(),
        };
        known.into_iter().filter(|v| v.chars().count() >= SHORTEST_LOOKED_FOR).collect()
    }

    /// The text with every kept value taken out.
    pub fn hide_in(&self, text: &str) -> String {
        let mut out = text.to_string();
        for value in self.values() {
            if out.contains(&value) {
                out = out.replace(&value, HIDDEN);
            }
        }
        out
    }

    /// Whether the text holds a kept value.
    pub fn holds_one(&self, text: &str) -> bool {
        self.values().iter().any(|value| text.contains(value.as_str()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A vault with one key in a keyring that asks somebody first, who takes half a second to answer.
    pub(crate) fn asking_first(dir: &Path, name: &str, value: &str) -> Arc<Vault> {
        struct Asking(Arc<keyring_core::mock::Store>);
        impl keyring_core::api::CredentialStoreApi for Asking {
            fn vendor(&self) -> String {
                "a test".into()
            }
            fn id(&self) -> String {
                "a test".into()
            }
            fn build(&self, service: &str, user: &str, more: Option<&HashMap<&str, &str>>) -> keyring_core::Result<keyring_core::Entry> {
                std::thread::sleep(std::time::Duration::from_millis(500));
                self.0.build(service, user, more)
            }
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
        }
        let store = keyring_core::mock::Store::new().unwrap();
        Vault::with(dir, Keyring::Usable(store.clone(), "the test's keyring")).put(name, value).unwrap();
        Arc::new(Vault::with(dir, Keyring::Usable(Arc::new(Asking(store)), "the test's keyring")))
    }

    /// How often another task had its turn while this one went: none, when it held the only thread.
    pub(crate) async fn turns_beside<T>(what: impl Future<Output = T>) -> (T, usize) {
        let turns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let beside = tokio::spawn({
            let turns = turns.clone();
            async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
        tokio::task::yield_now().await;
        let got = what.await;
        beside.abort();
        (got, turns.load(std::sync::atomic::Ordering::SeqCst))
    }

    fn home() -> crate::testing::TempDir {
        crate::testing::TempDir::new("demido-vault")
    }

    #[test]
    fn a_list_of_keys_that_cannot_be_read_is_not_written_over() {
        let dir = home();
        let vault = Vault::in_file(&dir);
        vault.put("anthropic.a1", "sk-ant-test-0123456789abcdWXYZ").unwrap();
        vault.put("gemini.a1", "AIza-test-0123456789abcdWXYZ").unwrap();
        for file in ["vault.json", "vault-keys.json"] {
            let whole = std::fs::read(dir.join(file)).unwrap();
            std::fs::write(dir.join(file), &whole[..whole.len() / 2]).unwrap();
            let again = Vault::in_file(&dir);
            assert!(again.get("anthropic.a1").is_err(), "{file}: said, not taken for no key");
            assert!(again.put("openrouter.a1", "sk-or-test-0123456789abcdWXYZ").is_err());
            assert!(again.remove("gemini.a1").is_err());
            assert!(again.set_passphrase("four plain words here", None).is_err());
            assert_eq!(std::fs::read(dir.join(file)).unwrap(), &whole[..whole.len() / 2], "{file} is as it was");
            std::fs::write(dir.join(file), &whole).unwrap();
        }
        assert!(!dir.join("vault-keys.locked").exists());
        // The list alone broken: a key is still kept out of what is shown and sent.
        let whole = std::fs::read(dir.join("vault.json")).unwrap();
        std::fs::write(dir.join("vault.json"), "{").unwrap();
        let again = Vault::in_file(&dir);
        assert!(!again.hide_in("it is AIza-test-0123456789abcdWXYZ").contains("AIza"));
        assert!(again.view().where_words.contains("vault.json"));
        std::fs::write(dir.join("vault.json"), whole).unwrap();
        assert_eq!(Vault::in_file(&dir).get("gemini.a1").unwrap().as_deref(), Some("AIza-test-0123456789abcdWXYZ"));
    }

    #[test]
    fn a_key_goes_in_and_only_its_last_four_characters_come_out() {
        let dir = home();
        let vault = Vault::in_file(&dir);
        let facts = vault.put("anthropic.a1", "  sk-ant-test-0123456789abcdWXYZ \n").unwrap();
        assert_eq!((facts.name.as_str(), facts.kept_in.as_str(), facts.ends_with.as_str()), ("anthropic.a1", "file", "WXYZ"));
        // What the person and the API see holds no value.
        let shown = serde_json::to_string(&vault.view()).unwrap();
        assert!(!shown.contains("0123456789") && shown.contains("WXYZ"), "{shown}");
        assert_eq!(vault.view().new_keys_go_to, "file");
        // The index file holds no value either; the file of values does, readable only by this user.
        assert!(!std::fs::read_to_string(dir.join("vault.json")).unwrap().contains("0123456789"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for file in ["vault.json", "vault-keys.json"] {
                assert_eq!(std::fs::metadata(dir.join(file)).unwrap().permissions().mode() & 0o777, 0o600, "{file}");
            }
        }
        // Another Demido on the same folder (the command line) reads the same key.
        assert_eq!(Vault::in_file(&dir).get("anthropic.a1").unwrap().as_deref(), Some("sk-ant-test-0123456789abcdWXYZ"));
        assert_eq!(vault.get("gemini.a1").unwrap(), None);
    }

    #[test]
    fn only_known_keys_are_kept_and_only_what_looks_like_a_key() {
        let home = home();
        let vault = Vault::in_file(&home);
        assert!(matches!(vault.put("my-bank.a1", "0123456789abcdef"), Err(Error::NotFound(_))));
        // A key is named for its provider and its account.
        assert!(matches!(vault.put("gemini", "0123456789abcdef"), Err(Error::NotFound(_))));
        assert!(matches!(vault.put("gemini.a b", "0123456789abcdef"), Err(Error::NotFound(_))));
        assert!(matches!(vault.put("gemini.a1", "short"), Err(Error::Invalid(_))));
        assert!(matches!(vault.put("gemini.a1", "two words here, not a key"), Err(Error::Invalid(_))));
        assert!(vault.view().keys.is_empty());
    }

    #[test]
    fn a_key_replaced_or_removed_is_gone() {
        let dir = home();
        let vault = Vault::in_file(&dir);
        vault.put("openrouter.a1", "sk-or-v1-first-key-aaaa").unwrap();
        vault.put("openrouter.a1", "sk-or-v1-second-key-bbbb").unwrap();
        // Another account's key is another key.
        vault.put("openrouter.b2", "sk-or-v1-other-key-cccc").unwrap();
        assert_eq!(vault.view().keys.len(), 2);
        assert_eq!(vault.get("openrouter.a1").unwrap().as_deref(), Some("sk-or-v1-second-key-bbbb"));
        let gone = vault.remove("openrouter.a1").unwrap();
        assert_eq!(gone.ends_with, "bbbb");
        assert_eq!(vault.get("openrouter.a1").unwrap(), None);
        assert_eq!(vault.get("openrouter.b2").unwrap().as_deref(), Some("sk-or-v1-other-key-cccc"));
        assert!(!std::fs::read_to_string(dir.join("vault-keys.json")).unwrap().contains("second-key"));
        assert!(matches!(vault.remove("openrouter.a1"), Err(Error::NotFound(_))));
    }

    #[test]
    fn the_file_locked_with_a_passphrase_gives_nothing_until_it_is_unlocked() {
        let dir = home();
        let vault = Vault::in_file(&dir);
        vault.put("gemini.a1", "AIzaSyTEST-first-key-0001").unwrap();
        assert_eq!(vault.view().new_keys_go_to, "file");
        assert!(matches!(vault.set_passphrase("too short", None), Err(Error::Invalid(_))));
        let facts = vault.set_passphrase("grey herons wade at dawn", None).unwrap();
        assert!(facts.set_up && facts.unlocked && facts.by == ["passphrase"], "{facts:?}");
        // The key moved into the locked file; the plain file is gone, and nothing on disk shows the key or the passphrase.
        assert!(!dir.join("vault-keys.json").exists());
        let on_disk = std::fs::read_to_string(dir.join("vault-keys.locked")).unwrap();
        assert!(!on_disk.contains("AIzaSy") && !on_disk.contains("herons"), "{on_disk}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("vault-keys.locked")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(vault.facts("gemini.a1").unwrap().kept_in, "locked");
        assert_eq!(vault.view().new_keys_go_to, "locked");
        // Unlocked, it is read and written as before.
        vault.put("openrouter.b2", "sk-or-v1-second-key-0002").unwrap();
        assert_eq!(vault.get("gemini.a1").unwrap().as_deref(), Some("AIzaSyTEST-first-key-0001"));
        // Another Demido on the same folder (the server started again) finds it locked.
        let again = Vault::in_file(&dir);
        assert!(again.is_locked());
        assert!(matches!(again.get("openrouter.b2"), Err(Error::Locked(_))));
        assert!(matches!(again.put("anthropic.c3", "sk-ant-third-key-0003"), Err(Error::Locked(_))));
        assert!(matches!(again.remove("gemini.a1"), Err(Error::Locked(_))));
        assert_eq!(again.hide_in("nothing to hide"), "nothing to hide");
        assert!(matches!(again.unlock("grey herons wade at dusk"), Err(Error::Invalid(_))));
        again.unlock("grey herons wade at dawn").unwrap();
        assert_eq!(again.get("openrouter.b2").unwrap().as_deref(), Some("sk-or-v1-second-key-0002"));
        // Locked again: what was read from it is let go too.
        again.lock();
        assert!(matches!(again.get("openrouter.b2"), Err(Error::Locked(_))));
        // A new passphrase needs the one it has now, and the vault unlocked.
        assert!(matches!(again.set_passphrase("a brand new passphrase", Some("grey herons wade at dawn")), Err(Error::Locked(_))));
        again.unlock("grey herons wade at dawn").unwrap();
        assert!(matches!(again.set_passphrase("a brand new passphrase", Some("wrong")), Err(Error::Invalid(_))));
        again.set_passphrase("a brand new passphrase", Some("grey herons wade at dawn")).unwrap();
        let third = Vault::in_file(&dir);
        assert!(matches!(third.unlock("grey herons wade at dawn"), Err(Error::Invalid(_))));
        third.unlock("a brand new passphrase").unwrap();
        assert_eq!(third.get("gemini.a1").unwrap().as_deref(), Some("AIzaSyTEST-first-key-0001"));
        // The lock taken away: the keys are in the plain file again.
        assert!(matches!(third.remove_lock("wrong"), Err(Error::Invalid(_))));
        let facts = third.remove_lock("a brand new passphrase").unwrap();
        assert!(!facts.set_up && !dir.join("vault-keys.locked").exists());
        let plain = Vault::in_file(&dir);
        assert!(!plain.is_locked());
        assert_eq!(plain.facts("openrouter.b2").unwrap().kept_in, "file");
        assert_eq!(plain.get("openrouter.b2").unwrap().as_deref(), Some("sk-or-v1-second-key-0002"));
    }

    /// A keyring's store that, as the Secret Service's does, cannot be let go of on a thread of an async runtime.
    struct BlockingStore;

    impl Drop for BlockingStore {
        fn drop(&mut self) {
            assert!(tokio::runtime::Handle::try_current().is_err(), "let go of on one of the server's threads");
        }
    }

    impl keyring_core::api::CredentialStoreApi for BlockingStore {
        fn vendor(&self) -> String {
            "a test".into()
        }
        fn id(&self) -> String {
            "a test".into()
        }
        fn build(&self, _: &str, _: &str, _: Option<&HashMap<&str, &str>>) -> keyring_core::Result<keyring_core::Entry> {
            Err(keyring_core::Error::NotSupportedByStore("a test".into()))
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_keyring_is_let_go_of_apart_from_the_servers_threads() {
        let dir = home();
        let vault = Arc::new(Vault::with(&dir, Keyring::Usable(Arc::new(BlockingStore), "a test")));
        // The last holder goes on one of the runtime's threads, as the server's own tasks do when it stops.
        tokio::spawn(async move { drop(vault) }).await.unwrap();
    }

    /// A keyring that refuses as many times as it is told to, then gives what it holds; and how often it was asked.
    struct Refusing {
        held: Arc<keyring_core::mock::Store>,
        refuse: std::sync::atomic::AtomicUsize,
        asked: std::sync::atomic::AtomicUsize,
    }

    impl keyring_core::api::CredentialStoreApi for Refusing {
        fn vendor(&self) -> String {
            "a test".into()
        }
        fn id(&self) -> String {
            "a test".into()
        }
        fn build(&self, service: &str, user: &str, more: Option<&HashMap<&str, &str>>) -> keyring_core::Result<keyring_core::Entry> {
            use std::sync::atomic::Ordering::SeqCst;
            self.asked.fetch_add(1, SeqCst);
            // As long as a prompt that somebody has to answer.
            std::thread::sleep(std::time::Duration::from_millis(60));
            if self.refuse.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok() {
                return Err(keyring_core::Error::NoStorageAccess("the prompt was dismissed".into()));
            }
            self.held.build(service, user, more)
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    /// A vault whose keys `bot.b1` to `bot.b4` are in a keyring that then refuses `times`.
    fn refusing(dir: &Path, times: usize) -> (Arc<Vault>, Arc<Refusing>) {
        let store = Arc::new(Refusing { held: keyring_core::mock::Store::new().unwrap(), refuse: 0.into(), asked: 0.into() });
        let first = Vault::with(dir, Keyring::Usable(store.clone(), "the test's keyring"));
        for n in 1..=4 {
            first.put(&format!("bot.b{n}"), &format!("123456:telegram-bot-token-{n}")).unwrap();
        }
        assert_eq!(first.facts("bot.b1").unwrap().kept_in, "keyring");
        store.refuse.store(times, std::sync::atomic::Ordering::SeqCst);
        store.asked.store(0, std::sync::atomic::Ordering::SeqCst);
        // Opened again: nothing read before is in memory.
        (Arc::new(Vault::with(dir, Keyring::Usable(store.clone(), "the test's keyring"))), store)
    }

    #[tokio::test]
    async fn a_keyring_that_says_no_is_not_a_key_that_is_gone_and_is_asked_once_for_many() {
        let dir = home();
        let (vault, store) = refusing(&dir, 1);
        // The server's one thread goes on while the keyring's prompt waits for the person.
        let ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let ticking = tokio::spawn({
            let ticks = ticks.clone();
            async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    ticks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
        let all = futures_util::future::join_all((1..=4).map(|n| {
            let vault = vault.clone();
            async move { vault.read(&format!("bot.b{n}")).await }
        }))
        .await;
        ticking.abort();
        assert!(all.iter().all(|r| matches!(r, Err(Error::Keyring(_)))), "{all:?}");
        assert_eq!(store.asked.load(std::sync::atomic::Ordering::SeqCst), 1, "one prompt for the four of them");
        assert!(ticks.load(std::sync::atomic::Ordering::SeqCst) >= 3, "nothing else stood still");
        // Asked again later, it answers.
        assert_eq!(vault.read("bot.b2").await.unwrap().as_deref(), Some("123456:telegram-bot-token-2"));
        // A key taken out of the keyring is gone, which is another thing.
        vault.forget_in_keyring("bot.b3");
        assert!(matches!(vault.read("bot.b3").await, Err(Error::Invalid(_))));
    }

    #[tokio::test]
    async fn a_keyring_that_answers_only_after_demido_started_is_found() {
        static LATE: Mutex<Option<Arc<Refusing>>> = Mutex::new(None);
        let dir = home();
        let (_, store) = refusing(&dir, 0);
        let mut vault = Vault::with(&dir, Keyring::None("this session has no Secret Service yet".into()));
        vault.look = Some(|| match LATE.lock().unwrap().clone() {
            Some(store) => Keyring::Usable(store, "the test's keyring"),
            None => Keyring::None("not yet".into()),
        });
        let vault = Arc::new(vault);
        assert!(matches!(vault.read("bot.b1").await, Err(Error::Keyring(_))));
        *LATE.lock().unwrap() = Some(store);
        assert_eq!(vault.read("bot.b1").await.unwrap().as_deref(), Some("123456:telegram-bot-token-1"));
        assert_eq!(vault.view().new_keys_go_to, "keyring", "new keys go there too from now on");
    }

    /// It once waited for ever (2026-12-30): with a desktop's bus and no keyring on it, Demido did not open.
    #[tokio::test]
    async fn a_keyring_that_does_not_answer_holds_nothing_up_and_is_used_once_it_does() {
        static LATE: Mutex<Option<Arc<Refusing>>> = Mutex::new(None);
        static LOOKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = home();
        let (_, store) = refusing(&dir, 0);
        let mut vault = Vault::with(&dir, Keyring::None("not looked for yet".into()));
        vault.patience = Duration::from_millis(50);
        vault.look = Some(|| {
            LOOKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            loop {
                if let Some(store) = LATE.lock().unwrap().clone() {
                    return Keyring::Usable(store, "the test's keyring");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let began = std::time::Instant::now();
        vault.keyring = vault.look_for_it();
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
        assert!(vault.view().where_words.contains("did not answer"), "{}", vault.view().where_words);
        let vault = Arc::new(vault);
        assert!(matches!(vault.read("bot.b1").await, Err(Error::Keyring(_))));
        assert_eq!(vault.put("bot.b9", "123456:telegram-bot-token-9").unwrap().kept_in, "file", "a key added meanwhile is kept all the same");
        *LATE.lock().unwrap() = Some(store);
        assert_eq!(vault.read("bot.b1").await.unwrap().as_deref(), Some("123456:telegram-bot-token-1"));
        assert_eq!(LOOKS.load(std::sync::atomic::Ordering::SeqCst), 1, "it is asked once, not again beside a look that still waits");
    }

    #[tokio::test]
    async fn what_needs_a_key_waits_for_the_unlock_and_systemds_credential_unlocks_it() {
        let dir = home();
        let vault = Arc::new(Vault::in_file(&dir));
        // No lock: nothing waits.
        tokio::time::timeout(std::time::Duration::from_secs(1), vault.until_unlocked()).await.unwrap();
        vault.put("bot.b1", "123456:telegram-bot-token").unwrap();
        vault.set_passphrase("grey herons wade at dawn", None).unwrap();
        let unlock = vault.systemd_lock_for_a_test();
        assert_eq!(vault.lock_facts().by, ["passphrase", "systemd"]);
        vault.lock();
        let waiting = tokio::spawn({
            let vault = vault.clone();
            async move {
                vault.until_unlocked().await;
                vault.get("bot.b1").unwrap()
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(!waiting.is_finished(), "it waits while the vault is locked");
        vault.unlock("grey herons wade at dawn").unwrap();
        assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5), waiting).await.unwrap().unwrap().as_deref(), Some("123456:telegram-bot-token"));
        // The server started by systemd, which gives it the credential: unlocked by itself.
        let credentials = dir.join("credentials");
        std::fs::create_dir_all(&credentials).unwrap();
        let started = Vault::in_file(&dir);
        std::fs::write(credentials.join(started.lock_facts().credential), locked::credential_text(&unlock).as_bytes()).unwrap();
        started.unlock_with_credentials(&credentials);
        assert_eq!(started.get("bot.b1").unwrap().as_deref(), Some("123456:telegram-bot-token"));
        // Another credential does not.
        std::fs::write(credentials.join(started.lock_facts().credential), locked::credential_text(&locked::random_key().unwrap()).as_bytes()).unwrap();
        let other = Vault::in_file(&dir);
        other.unlock_with_credentials(&credentials);
        assert!(other.is_locked());
        assert_eq!(credential_name(&dir), other.lock_facts().credential);
    }

    #[test]
    fn a_kept_value_is_taken_out_of_text_and_found_in_it() {
        let home = home();
        let vault = Vault::in_file(&home);
        vault.put("gemini.a1", "AIzaSyTEST-not-a-real-key-42").unwrap();
        let printed = "export GEMINI_API_KEY=AIzaSyTEST-not-a-real-key-42\nok";
        assert_eq!(vault.hide_in(printed), format!("export GEMINI_API_KEY={HIDDEN}\nok"));
        assert!(vault.holds_one("https://example.com/?k=AIzaSyTEST-not-a-real-key-42"));
        assert!(!vault.holds_one("https://example.com/?k=AIzaSy"));
        assert_eq!(vault.hide_in("nothing here"), "nothing here");
    }
}
