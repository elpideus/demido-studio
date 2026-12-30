//! Tools other people write (DECISIONS C5 to C12; research notes 08 and 34).
//!
//! A tool is a **package**: a `.tar.gz` holding `tool.json` (its manifest), `guidance.md` (what a model reads when
//! it picks the tool) and `tool.wasm` (a WebAssembly component written to `tools/wit/tool.wit`), with a minisign
//! signature beside it (`<package>.minisig`) made with its publisher's key, which the manifest names.
//!
//! - **The signature is checked before anything else**, against the key the package names. The first time a
//!   publisher is seen the person is shown its key and decides (as SSH does with a computer it has not met); an
//!   update must be signed with the same key, or it is refused.
//! - **What a tool asks for is shown before it is installed**: the person's folder (read, or read and write) and
//!   the hosts it may read from. An update that asks for more asks again. Nothing else is there to ask for.
//! - **It runs in Wasmtime with nothing granted** (WASI with no files, no environment, no network, no clock
//!   beyond Wasmtime's own), and reaches the world only through the four calls the interface imports, each
//!   answered only as far as its manifest asks and the person allowed: `fetch` through Demido's own reading
//!   of pages (only the public internet, N), `read-file` and `write-file` inside the session's folder (T1).
//!   It is stopped after 30 s and 256 MB.
//! - **Its guidance is the person's to change** (X2): an edit is kept beside it and survives updates.
//!
//! On disk a tool is `tools/<name>/<version>/` with the package's three files, and `installed.json` beside it, which
//! says which version is the installed one (C6). A version is put beside the one before, whole, and `installed.json` is
//! what changes over to it, in one step: whatever stops an update, the version before is still there and still the
//! one used.

pub mod audit;
pub mod external;
mod http;
pub mod list;
pub mod registry;
pub mod run;
pub mod servers;
pub mod signin;
pub mod skills;
mod switches;
mod talk;

pub use talk::{How, Progress};

use std::cell::Cell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::files;
use crate::tools::{Arg, Kind, Reach, Tool};
use crate::{Error, Result, now_ms};

/// The most a package, and a file in it, may be.
const MOST_BYTES: usize = 20_000_000;

/// One argument of a tool, as its manifest gives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ManifestArg {
    pub name: String,
    /// `text`, `whole` or `list`.
    #[serde(default = "text")]
    pub kind: String,
    #[serde(default)]
    pub optional: bool,
}

fn text() -> String {
    "text".into()
}

/// What a tool asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Asks {
    /// `none`, `read` or `write`: the session's folder.
    #[serde(default = "none")]
    pub folder: String,
    /// The hosts it may read pages from (`api.example.org`); none, none.
    #[serde(default)]
    pub network: Vec<String>,
}

fn none() -> String {
    "none".into()
}

impl Default for Asks {
    fn default() -> Self {
        Self { folder: none(), network: Vec::new() }
    }
}

impl Asks {
    /// What these ask for that `before` did not.
    pub fn more_than(&self, before: &Asks) -> Vec<String> {
        let rank = |f: &str| match f {
            "write" => 2,
            "read" => 1,
            _ => 0,
        };
        let mut more = Vec::new();
        if rank(&self.folder) > rank(&before.folder) {
            more.push(format!("the folder ({})", self.folder));
        }
        more.extend(self.network.iter().filter(|h| !before.network.contains(h)).map(|h| format!("reading from {h}")));
        more
    }

    /// In words, for the person.
    pub fn said(&self) -> String {
        let folder = match self.folder.as_str() {
            "write" => "read and change files in the session's folder",
            "read" => "read files in the session's folder",
            _ => "nothing of the session's folder",
        };
        let network = if self.network.is_empty() { "nothing from the internet".to_string() } else { format!("pages from {}", self.network.join(", ")) };
        format!("It asks for: {folder}; {network}.")
    }
}

/// A package's manifest, `tool.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Manifest {
    /// The tool's name, as a model asks for it: small letters, digits and `_`.
    pub name: String,
    pub version: String,
    /// Who made it, in their words.
    pub publisher: String,
    /// Their minisign public key (the line after "untrusted comment"), which the package is signed with.
    pub publisher_key: String,
    /// What it does, for a person.
    pub about: String,
    /// What it does, for a model: one or two short sentences, saying what the model cannot do without it (L18).
    pub does: String,
    #[serde(default)]
    pub args: Vec<ManifestArg>,
    #[serde(default)]
    pub asks: Asks,
    /// Where a newer version is announced (`latest.json`: version, package, signature), if anywhere.
    #[serde(default)]
    pub updates: Option<String>,
    /// What others may do with it, as its publisher writes it: `Apache-2.0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
}

/// A package looked at before it is installed.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = ToolChecked)]
pub struct Checked {
    pub manifest: Manifest,
    /// The publisher's key's id, as minisign shows it: what the person compares with the publisher's own.
    pub key_id: String,
    /// The version installed now, when this would replace it.
    pub replaces: Option<String>,
    /// What it asks for that the installed version did not.
    pub asks_more: Vec<String>,
    /// The asks, in words.
    pub asks_said: String,
    /// Which package this is, to the byte (SHA-256): the person's yes is to this one.
    pub mark: String,
    /// What else is in the package: Demido does not use it, and does not keep it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
}

impl Checked {
    /// A yes is to the package that was shown. It is fetched again for installing, and may be another by then, which asks
    /// for what nobody was shown.
    pub fn is_what_was_seen(&self, mark: Option<&str>) -> Result<()> {
        match mark {
            Some(mark) if mark != self.mark => Err(Error::Changed(format!("{} is another package now than the one you looked at. Look at it again before you say yes.", self.manifest.name))),
            _ => Ok(()),
        }
    }
}

/// A newer version, as a publisher announces it.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolLatest)]
pub struct Latest {
    pub version: String,
    /// Where the package is.
    pub package: String,
    /// Where its signature is.
    pub signature: String,
    /// Whether it is newer than the version installed. Said by Demido, whatever the announcement says.
    #[serde(default)]
    pub newer: bool,
}

/// An installed tool, as the window shows it.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolInstalled)]
pub struct Installed {
    pub manifest: Manifest,
    pub key_id: String,
    pub installed_at: i64,
    /// What a model reads when it picks it: the package's, or the person's edit of it.
    pub guidance: String,
    /// The person changed the guidance or the line a model sees.
    pub edited: bool,
    /// The line a model sees in the list, as it is now.
    pub does: String,
}

/// What `installed.json` says: which version is installed, whose it is, and since when.
#[derive(Serialize, Deserialize)]
struct Note {
    version: String,
    /// The folder its files are in, when it is not the version's own name: the same version installed again, with
    /// other files, goes beside the one it replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    key_id: String,
    publisher_key: String,
    installed_at: i64,
}

/// A package's files, read out of its archive.
pub(crate) struct Opened {
    pub manifest: Manifest,
    pub guidance: String,
    pub wasm: Vec<u8>,
    /// Files in it that are none of these three.
    pub left_out: Vec<String>,
}

const NOTE: &str = "installed.json";
/// What the folder of a tool that is being removed is called from.
const GONE: &str = ".gone-";

fn name_is_fine(name: &str) -> bool {
    (2..=40).contains(&name.len()) && name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && files::is_plain_name(name)
}

/// A version is a folder's name too: `1.4.0`, `2.0.0-beta.1`, `v3`. It starts with a digit, so it is never the name of
/// something else that is kept beside it.
fn version_is_fine(version: &str) -> bool {
    version.len() <= 40
        && version.strip_prefix('v').unwrap_or(version).starts_with(|c: char| c.is_ascii_digit())
        && version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
        && files::is_plain_name(version)
}

/// The most a .tar.gz may hold, unpacked: a small one can hold more than this computer has room for, and what is beside
/// its files (a name, a folder) is read whole too.
const MOST_UNPACKED: u64 = 80_000_000;

/// A .tar.gz as it is unpacked, no further than that.
struct Unpacking<'a> {
    from: flate2::read::GzDecoder<&'a [u8]>,
    /// How much came of it.
    came: &'a Cell<u64>,
}

impl<'a> Unpacking<'a> {
    fn of(archive: &'a [u8], came: &'a Cell<u64>) -> tar::Archive<Self> {
        tar::Archive::new(Self { from: flate2::read::GzDecoder::new(archive), came })
    }

    /// Why one could not be read.
    fn wrong(came: &Cell<u64>) -> Error {
        Error::Invalid(if came.get() > MOST_UNPACKED { format!("The archive holds more than Demido unpacks ({} MB).", MOST_UNPACKED / 1_000_000) } else { "The archive is damaged.".into() })
    }
}

impl Read for Unpacking<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(into)?;
        self.came.set(self.came.get() + n as u64);
        if self.came.get() > MOST_UNPACKED { Err(std::io::Error::other("it holds too much")) } else { Ok(n) }
    }
}

/// Reads a package's three files out of its archive, with limits on what comes out.
pub(crate) fn open(archive: &[u8]) -> Result<Opened> {
    if archive.len() > MOST_BYTES {
        return Err(Error::Invalid("A package is at most 20 MB.".into()));
    }
    let came = Cell::new(0);
    let mut tar = Unpacking::of(archive, &came);
    let (mut manifest, mut guidance, mut wasm) = (None, None, None);
    let mut left_out: Vec<String> = Vec::new();
    for entry in tar.entries().map_err(|_| Error::Invalid("That is not a package: not a .tar.gz.".into()))? {
        let mut entry = entry.map_err(|_| Unpacking::wrong(&came))?;
        let name = entry.path().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        if !entry.header().entry_type().is_file() {
            continue;
        }
        if !matches!(name.as_str(), "tool.json" | "guidance.md" | "tool.wasm") {
            if left_out.len() < 50 {
                left_out.push(name.chars().filter(|c| !c.is_control()).take(100).collect());
            }
            continue;
        }
        let mut bytes = Vec::new();
        entry.by_ref().take(MOST_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| Unpacking::wrong(&came))?;
        if bytes.len() > MOST_BYTES {
            return Err(Error::Invalid(format!("{name} in the package is larger than 20 MB.")));
        }
        match name.as_str() {
            "tool.json" => {
                manifest = Some(
                    serde_json::from_slice::<Manifest>(&bytes)
                        .map_err(|e| Error::Invalid(crate::refused::logged("The package's tool.json is not written as a tool's is: something in it is missing or of another kind.", &e)))?,
                );
            }
            "guidance.md" => guidance = Some(String::from_utf8_lossy(&bytes).into_owned()),
            "tool.wasm" => wasm = Some(bytes),
            _ => {}
        }
    }
    let manifest = manifest.ok_or_else(|| Error::Invalid("The package has no tool.json.".into()))?;
    if !name_is_fine(&manifest.name) {
        return Err(Error::Invalid(format!("\"{}\" cannot be a tool's name: 2 to 40 small letters, digits and _, starting with a letter.", manifest.name)));
    }
    if !version_is_fine(&manifest.version) {
        return Err(Error::Invalid(format!("\"{}\" cannot be a tool's version: at most 40 letters, digits, dots, - and +, starting with a digit, such as 1.4.0.", manifest.version.escape_debug())));
    }
    let ours = crate::tools::named(&manifest.name).is_some() || [crate::tools::NONE, skills::READ_FILE, skills::RUN_SCRIPT].contains(&manifest.name.as_str());
    // What a server's tools and the skills are offered by: a tool so named could pass for one of them.
    if ours || manifest.name.starts_with("mcp_") || manifest.name.starts_with("skill_") {
        return Err(Error::Invalid(format!("\"{}\" is a name that Demido keeps for tools of its own, servers and skills.", manifest.name)));
    }
    if !matches!(manifest.asks.folder.as_str(), "none" | "read" | "write") {
        return Err(Error::Invalid("A tool asks for the folder as none, read or write.".into()));
    }
    // "com", or nothing at all, would be shown as a site and be half the internet.
    if let Some(site) = manifest.asks.network.iter().find(|s| !crate::apps::is_site(s)) {
        return Err(Error::Invalid(format!(
            "\"{}\" cannot be one of the sites a tool reads from: one is written as api.example.org.",
            site.escape_debug().to_string().chars().take(80).collect::<String>()
        )));
    }
    if manifest.args.iter().any(|a| !matches!(a.kind.as_str(), "text" | "whole" | "list") || !name_is_fine(&a.name)) {
        return Err(Error::Invalid("An argument's kind is text, whole or list, and its name small letters, digits and _.".into()));
    }
    Ok(Opened { manifest, left_out, guidance: guidance.unwrap_or_default(), wasm: wasm.ok_or_else(|| Error::Invalid("The package has no tool.wasm.".into()))? })
}

/// Whether a package was signed by the key its manifest names; that key's id.
pub(crate) fn signed(archive: &[u8], signature: &str, manifest: &Manifest) -> Result<String> {
    let key = minisign_verify::PublicKey::from_base64(manifest.publisher_key.trim()).map_err(|_| Error::Invalid("The publisher's key in tool.json is not a minisign public key.".into()))?;
    let sig = minisign_verify::Signature::decode(signature).map_err(|_| Error::Invalid("The signature is not a minisign signature.".into()))?;
    key.verify(archive, &sig, false).map_err(|_| Error::Invalid("The signature does not match the package: it was not signed with the key it names, or it was changed after.".into()))?;
    Ok(key_id(&manifest.publisher_key))
}

/// A minisign public key's id, as minisign prints it: the eight bytes after its two-byte algorithm, in hex.
fn key_id(public_key: &str) -> String {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(public_key.trim()).unwrap_or_default();
    bytes.get(2..10).map(|id| id.iter().rev().map(|b| format!("{b:02X}")).collect()).unwrap_or_default()
}

/// A tool as the chat offers it, made once per install and kept for as long as Demido runs.
fn as_tool(m: &Manifest, does: &str) -> &'static Tool {
    let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
    let args: Vec<Arg> = m
        .args
        .iter()
        .map(|a| Arg {
            name: leak(&a.name),
            kind: match a.kind.as_str() {
                "whole" => Kind::Whole,
                "list" => Kind::List,
                _ => Kind::Text,
            },
            optional: a.optional,
            later: false,
        })
        .collect();
    let reach = match (m.asks.folder.as_str(), m.asks.network.is_empty()) {
        ("write", _) => Reach::Changes,
        (_, false) => Reach::Network,
        ("read", true) => Reach::Reads,
        _ => Reach::Nothing,
    };
    Box::leak(Box::new(Tool { name: leak(&m.name), does: leak(does), args: Box::leak(args.into_boxed_slice()), reach }))
}

pub struct Packages {
    dir: PathBuf,
    home: PathBuf,
    events: Arc<EventLog>,
    pub(crate) runtime: run::Runtime,
    /// Held while the files of an installed tool are changed or read: one at a time.
    changing: std::sync::Mutex<()>,
    /// What is installed, with the tool the chat offers for each.
    installed: RwLock<Vec<(Installed, &'static Tool)>>,
    /// MCP servers and skills (C14 to C17), each tool with what it came from.
    external: RwLock<Vec<(External, &'static Tool)>>,
    /// The lists of tools the person added (C19).
    pub lists: list::Lists,
    /// The last package downloaded from a list or announced, with its signature, kept for the install that follows
    /// its look (P: downloaded once).
    fetched: std::sync::Mutex<Option<(String, Vec<u8>, String)>>,
    /// The packages a model looked at since Demido started (their SHA-256): with an auditor chosen, only those are
    /// installed (C20).
    audited: std::sync::Mutex<Vec<[u8; 32]>>,
    /// The updates held for the person since Demido started ("name version"): not held again, nor looked at again by
    /// a model, at the next rounds (C21).
    held: std::sync::Mutex<std::collections::HashSet<String>>,
    /// What the person switched off everywhere (C27).
    off: RwLock<Option<std::collections::BTreeSet<String>>>,
    /// How servers at an address are reached (C22), and the sign-ins on their way (C23).
    http: http::Http,
    flows: signin::Flows,
    vault: Option<Arc<crate::vault::Vault>>,
    /// A sign-in is renewed by one request at a time.
    renewing: tokio::sync::Mutex<()>,
    /// What the person has a server do now, by the window's name for it, each with what stops it.
    calls: std::sync::Mutex<std::collections::HashMap<String, Arc<std::sync::atomic::AtomicBool>>>,
    /// A page about Demido on the web that a sign-in service can read (C23), once there is one.
    about_demido: Option<String>,
    /// Where new servers are found (C29).
    pub registry: registry::Registry,
}

/// Addresses on this computer that a development build reaches as if they were on the internet
/// (`DEMIDO_DEV_MCP=127.0.0.1:7440,127.0.0.1:7441`). A release build has no such switch.
fn stand_ins() -> Vec<String> {
    #[cfg(debug_assertions)]
    if let Ok(all) = std::env::var("DEMIDO_DEV_MCP") {
        tracing::warn!("Development build: {all} on this computer are reached as if they were on the internet, for MCP servers.");
        return all.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    Vec::new()
}

/// A package downloaded and checked, before it is installed: what the person is shown, with an audit if one ran.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Looked {
    pub checked: Checked,
    pub audit: Option<crate::themes::audit::Audit>,
}

/// What an external tool came from.
#[derive(Clone, Debug)]
pub enum External {
    Server {
        server: Arc<external::Server>,
        tool: String,
    },
    /// Reading what a server has to read, and using its prompts.
    Reads(Arc<external::Server>),
    Prompts(Arc<external::Server>),
    Skill(Box<skills::Skill>),
    /// Reading a file of a skill, and running one of its programs: one tool each, for all skills.
    SkillFile,
    SkillScript,
}

impl Packages {
    pub fn new(home: &Path, events: Arc<EventLog>) -> Self {
        Self::reaching(home, events, stand_ins())
    }

    /// The same, with addresses on this computer that count as on the internet.
    pub(crate) fn reaching(home: &Path, events: Arc<EventLog>, stand_ins: Vec<String>) -> Self {
        let p = Self {
            dir: home.join("tools"),
            home: home.to_path_buf(),
            events,
            runtime: run::Runtime::new(),
            changing: std::sync::Mutex::default(),
            installed: RwLock::default(),
            external: RwLock::default(),
            lists: list::Lists::new(home),
            fetched: std::sync::Mutex::default(),
            audited: std::sync::Mutex::default(),
            held: std::sync::Mutex::default(),
            off: RwLock::default(),
            http: http::Http::new(stand_ins),
            flows: signin::Flows::default(),
            vault: None,
            renewing: tokio::sync::Mutex::default(),
            calls: std::sync::Mutex::default(),
            about_demido: None,
            registry: registry::Registry::new(home),
        };
        // What a removal that was stopped half way left.
        for left in std::fs::read_dir(&p.dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(GONE)) {
            let _ = std::fs::remove_dir_all(left.path());
        }
        p.reload();
        p.reload_external();
        if let Err(why) = p.reload_off() {
            tracing::error!("{why}");
        }
        p
    }

    fn reload(&self) {
        let mut all = Vec::new();
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if !entry.path().is_dir() || !name.to_str().is_some_and(name_is_fine) {
                continue;
            }
            match self.read_installed(&entry.path()) {
                // A folder holds the tool it is named after, and no other.
                Ok(Some(found)) if name == found.manifest.name.as_str() => {
                    let tool = as_tool(&found.manifest, &found.does);
                    all.push((found, tool));
                }
                Ok(Some(found)) => tracing::warn!("{} holds a tool named {}, so it is not used.", entry.path().display(), found.manifest.name),
                Ok(None) => {}
                Err(why) => tracing::warn!("The tool in {} cannot be used: {why}", entry.path().display()),
            }
        }
        all.sort_by(|a, b| a.0.manifest.name.cmp(&b.0.manifest.name));
        *self.installed.write().unwrap_or_else(|e| e.into_inner()) = all;
    }

    /// The installed version's note, and the folder its files are in. `None`: nothing is installed there.
    fn place_in(dir: &Path) -> Result<Option<(Note, PathBuf)>> {
        let Some(note) = files::read_json::<Note>(&dir.join(NOTE))? else { return Ok(None) };
        let at = files::inside(dir, note.folder.as_deref().unwrap_or(&note.version))?;
        Ok(Some((note, at)))
    }

    /// The folder an installed tool's own files are in.
    fn place_of(&self, name: &str) -> Result<PathBuf> {
        Self::place_in(&files::inside(&self.dir, name)?)?.map(|(_, at)| at).ok_or_else(|| Error::NotFound(format!("There is no tool \"{name}\" installed.")))
    }

    fn read_installed(&self, dir: &Path) -> Result<Option<Installed>> {
        let Some((note, at)) = Self::place_in(dir)? else { return Ok(None) };
        let manifest: Manifest = files::read_json(&at.join("tool.json"))?.ok_or_else(|| Error::NotFound("its files are gone. Install it again.".into()))?;
        let own = std::fs::read_to_string(at.join("guidance.md")).unwrap_or_default();
        // The person's own words, in place of the package's.
        let edited = |file: &str| {
            files::read_text(&dir.join(file)).unwrap_or_else(|why| {
                tracing::warn!("{why}");
                None
            })
        };
        let edited_guidance = edited("guidance.edited.md");
        let edited_does = edited("does.edited.txt").map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
        Ok(Some(Installed {
            edited: edited_guidance.is_some() || edited_does.is_some(),
            guidance: edited_guidance.unwrap_or(own),
            does: edited_does.unwrap_or_else(|| manifest.does.clone()),
            key_id: note.key_id,
            installed_at: note.installed_at,
            manifest,
        }))
    }

    fn reload_external(&self) {
        let mut all = Vec::new();
        // Said once, here; whoever asks for the list, or changes it, is told too.
        let told = |why: Error| tracing::error!("{why}");
        for server in self.servers().map_err(told).unwrap_or_default().into_iter().map(Arc::new) {
            for t in server.tools.iter().filter(|t| !t.held) {
                all.push((External::Server { server: server.clone(), tool: t.name.clone() }, external::server_tool(&server, t, &t.offered_as)));
            }
            if server.models_read && !server.resources.is_empty() {
                all.push((External::Reads(server.clone()), external::reads_tool(&server)));
            }
            if server.models_use_prompts && !server.prompts.is_empty() {
                all.push((External::Prompts(server.clone()), external::prompts_tool(&server)));
            }
        }
        let skills = self.skills().map_err(told).unwrap_or_default();
        for skill in &skills {
            all.push((External::Skill(Box::new(skill.clone())), skills::skill_tool(skill)));
        }
        for (from, tool) in [(External::SkillFile, &skills::FILE_TOOL), (External::SkillScript, &skills::SCRIPT_TOOL)] {
            if skills.iter().any(|s| s.has(tool.name)) {
                all.push((from, tool));
            }
        }
        *self.external.write().unwrap_or_else(|e| e.into_inner()) = all;
    }

    /// The external tool of that name, and what it came from.
    pub fn external(&self, name: &str) -> Option<(External, &'static Tool)> {
        self.external.read().unwrap_or_else(|e| e.into_inner()).iter().find(|(_, t)| t.name == name).cloned()
    }

    /// What stands behind a tool's name now, as a mark that is another one when it is another tool: whose it is, and what a
    /// model or the person reads of it. `None` for a tool that is not from here.
    pub(crate) fn as_it_is(&self, name: &str) -> Option<String> {
        use sha2::Digest as _;
        let what = match self.external(name) {
            Some((External::Server { server, tool }, _)) => {
                let t = server.tools.iter().find(|t| t.name == tool);
                json!([server.added_at, t.map(|t| json!([t.name, t.title, t.description, t.input_schema, t.hints]))])
            }
            Some((External::Reads(server) | External::Prompts(server), _)) => json!(server.added_at),
            Some((External::Skill(skill), _)) => json!(skill.added_at),
            // One tool for the files, or the programs, of every skill there is.
            Some((External::SkillFile | External::SkillScript, _)) => json!(self.skills().ok()?.iter().map(|s| json!([s.name, s.added_at])).collect::<Vec<_>>()),
            None => self.get(name).map(|i| json!([i.manifest.publisher_key, i.manifest.asks.said()]))?,
        };
        Some(sha2::Sha256::digest(what.to_string()).iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Where Demido keeps its files: a server's own folder is in it.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// What is installed.
    pub fn all(&self) -> Vec<Installed> {
        self.installed.read().unwrap_or_else(|e| e.into_inner()).iter().map(|(i, _)| i.clone()).collect()
    }

    /// The tools the chat offers: one for each installed package, each server's tools, each skill.
    pub fn tools(&self) -> Vec<&'static Tool> {
        let mut all: Vec<&'static Tool> = self.installed.read().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, t)| *t).collect();
        all.extend(self.external.read().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, t)| *t));
        all
    }

    /// Those of them a session may be offered: one that uses files needs the session's folder, one that reads from the
    /// internet needs it to be on for models. A package may ask for both, and its `reach` tells only the further.
    pub fn tools_for(&self, folder: bool, internet: bool) -> Vec<&'static Tool> {
        let asks = |t: &Tool| match self.get(t.name) {
            Some(i) => (i.manifest.asks.folder != "none", !i.manifest.asks.network.is_empty()),
            // A skill's program works on the folder's files. A server at an address is on the internet, or on this network,
            // which the person said of it.
            None => (
                matches!(t.reach, Reach::Reads | Reach::Changes) || t.name == skills::RUN_SCRIPT,
                t.reach == Reach::Network
                    || matches!(self.external(t.name), Some((External::Server { server, .. } | External::Reads(server) | External::Prompts(server), _)) if server.address.is_some() && !server.near),
            ),
        };
        self.tools()
            .into_iter()
            .filter(|t| {
                let (files, online) = asks(t);
                (folder || !files) && (internet || !online)
            })
            .collect()
    }

    pub fn tool(&self, name: &str) -> Option<&'static Tool> {
        self.installed.read().unwrap_or_else(|e| e.into_inner()).iter().find(|(i, _)| i.manifest.name == name).map(|(_, t)| *t).or_else(|| self.external(name).map(|(_, t)| t))
    }

    pub fn get(&self, name: &str) -> Option<Installed> {
        self.all().into_iter().find(|i| i.manifest.name == name)
    }

    /// Looks at a package before it is installed: its signature, its manifest, and what it asks for.
    pub fn check(&self, archive: &[u8], signature: &str) -> Result<Checked> {
        let opened = open(archive)?;
        let key_id = signed(archive, signature, &opened.manifest)?;
        let before = self.get(&opened.manifest.name);
        if let Some(before) = &before
            && before.manifest.publisher_key.trim() != opened.manifest.publisher_key.trim()
        {
            return Err(Error::Invalid(format!(
                "{} is installed from the publisher whose key is {}; this package is signed with another key ({key_id}). An update must come from the same publisher: if they changed their key, remove the tool and install it again.",
                before.manifest.name, before.key_id
            )));
        }
        let asks_more = before.as_ref().map(|b| opened.manifest.asks.more_than(&b.manifest.asks)).unwrap_or_default();
        use sha2::Digest as _;
        let mark = sha2::Sha256::digest(archive).iter().map(|b| format!("{b:02x}")).collect();
        Ok(Checked { mark, asks_said: opened.manifest.asks.said(), left_out: opened.left_out, replaces: before.map(|b| b.manifest.version), key_id, asks_more, manifest: opened.manifest })
    }

    /// Installs a package, once it is checked, and once the person said yes to its publisher and to what it asks
    /// for (`agreed`). Its component is compiled first: one that is not a tool of this interface is refused.
    ///
    /// The version before stays the installed one until the new one is all there, and goes only after that.
    pub fn install(&self, archive: &[u8], signature: &str, agreed: bool) -> Result<Installed> {
        let checked = self.check(archive, signature)?;
        if !agreed {
            return Err(Error::Invalid(format!("Installing {} needs your yes: {} Its publisher's key is {}.", checked.manifest.name, checked.asks_said, checked.key_id)));
        }
        let opened = open(archive)?;
        self.runtime.compile(&opened.wasm).map_err(|e| Error::Invalid(format!("tool.wasm is not a tool for Demido: {e}")))?;
        let m = &opened.manifest;
        let one = self.one_at_a_time();
        let dir = files::inside(&self.dir, &m.name)?;
        std::fs::create_dir_all(&dir)?;
        let used = match self.put_beside(&dir, &opened, &checked.key_id) {
            Ok(used) => used,
            Err(why) => {
                // A tool that was not there before leaves nothing: the folder goes only if it is empty.
                let _ = std::fs::remove_dir(&dir);
                let kept = checked.replaces.as_ref().map(|v| format!(" Version {v} is still installed.")).unwrap_or_default();
                return Err(Error::Other(format!("{} could not be installed: {why}.{kept}", m.name)));
            }
        };
        // The versions before go: one is kept. What an install that was stopped half way left goes with them.
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name() != used.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        drop(one);
        self.reload();
        let _ = self.events.append("tool.installed", Some(&m.name), json!({ "version": m.version, "key_id": checked.key_id, "replaced": checked.replaces, "asks": m.asks }));
        self.get(&m.name).ok_or_else(|| Error::Other("the tool was installed but could not be read back".into()))
    }

    /// Puts a package's files into the tool's folder, beside what is there, and makes them the installed version. The
    /// name of the folder they are in. When it fails, what was installed still is, and nothing new is left.
    fn put_beside(&self, dir: &Path, opened: &Opened, key_id: &str) -> std::io::Result<String> {
        let m = &opened.manifest;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let fresh = dir.join(format!(".new-{id}"));
        let folder = match dir.join(&m.version).symlink_metadata() {
            Ok(_) => format!("{}~{}", m.version, &id[..8]),
            Err(_) => m.version.clone(),
        };
        let at = files::inside(dir, &folder).map_err(std::io::Error::other)?;
        let mut placed = false;
        let done = (|| {
            std::fs::create_dir(&fresh)?;
            files::write(&fresh.join("tool.json"), serde_json::to_vec_pretty(m)?)?;
            files::write(&fresh.join("guidance.md"), &opened.guidance)?;
            files::write(&fresh.join("tool.wasm"), &opened.wasm)?;
            std::fs::rename(&fresh, &at)?;
            placed = true;
            files::settle(&at);
            let note =
                Note { folder: (folder != m.version).then(|| folder.clone()), version: m.version.clone(), key_id: key_id.to_string(), publisher_key: m.publisher_key.clone(), installed_at: now_ms() };
            // One that cannot be read is why the tool was not seen as installed: it is kept beside.
            let _ = files::read_json_or_aside::<Note>(&dir.join(NOTE));
            files::write_private(&dir.join(NOTE), serde_json::to_vec_pretty(&note)?)
        })();
        if done.is_err() {
            let _ = std::fs::remove_dir_all(if placed { &at } else { &fresh });
        }
        done.map(|()| folder)
    }

    fn one_at_a_time(&self) -> std::sync::MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Removes a tool, with the person's edits of its guidance.
    pub fn remove(&self, name: &str) -> Result<Installed> {
        let gone = self.get(name).ok_or_else(|| Error::NotFound(format!("There is no tool \"{name}\" installed.")))?;
        {
            let _one = self.one_at_a_time();
            // Out of its place in one step, so that it is never half there, and then away.
            let out = self.dir.join(format!("{GONE}{}", uuid::Uuid::new_v4().simple()));
            std::fs::rename(files::inside(&self.dir, name)?, &out)?;
            if let Err(e) = std::fs::remove_dir_all(&out) {
                tracing::warn!("{} could not be removed whole; it goes at the next start: {e}", out.display());
            }
        }
        self.reload();
        let _ = self.events.append("tool.removed", Some(name), json!({ "version": gone.manifest.version }));
        Ok(gone)
    }

    /// Keeps the person's own guidance and line for a tool, in place of its package's (X2). `None` puts the
    /// package's back. Kept beside the tool, so an update keeps it.
    pub fn edit(&self, name: &str, guidance: Option<&str>, does: Option<&str>) -> Result<Installed> {
        self.get(name).ok_or_else(|| Error::NotFound(format!("There is no tool \"{name}\" installed.")))?;
        let dir = files::inside(&self.dir, name)?;
        let keep = |file: &str, words: Option<String>| -> Result<()> {
            let at = dir.join(file);
            match words {
                Some(words) => {
                    // An edit that is there and cannot be read is not written over.
                    files::read_text(&at)?;
                    files::write(&at, words)?;
                }
                None => {
                    let _ = std::fs::remove_file(&at);
                }
            }
            Ok(())
        };
        {
            let _one = self.one_at_a_time();
            keep("guidance.edited.md", guidance.map(str::to_string))?;
            keep("does.edited.txt", does.map(str::trim).filter(|d| !d.is_empty()).map(|d| d.chars().take(400).collect()))?;
        }
        self.reload();
        let _ = self.events.append("tool.edited", Some(name), json!({ "guidance": guidance.is_some(), "does": does.is_some() }));
        self.get(name).ok_or_else(|| Error::Other("the tool could not be read back".into()))
    }

    /// A package opened, and the installed version it would replace with that one's guidance: what an audit reads.
    pub(crate) fn looked_at(&self, archive: &[u8]) -> Result<(Opened, Option<(Manifest, String)>)> {
        let opened = open(archive)?;
        let before = self.get(&opened.manifest.name).map(|b| {
            let own = self.place_of(&b.manifest.name).ok().and_then(|at| std::fs::read_to_string(at.join("guidance.md")).ok());
            let guidance = own.unwrap_or_else(|| b.guidance.clone());
            (b.manifest, guidance)
        });
        Ok((opened, before))
    }

    /// Notes that an update was held for the person; false when it already was.
    pub fn hold(&self, name: &str, version: &str) -> bool {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).insert(format!("{name} {version}"))
    }

    /// Whether an update was already held for the person.
    pub fn was_held(&self, name: &str, version: &str) -> bool {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).contains(&format!("{name} {version}"))
    }

    /// Notes that a model looked at this package.
    pub fn audited(&self, archive: &[u8]) {
        use sha2::Digest as _;
        let mut all = self.audited.lock().unwrap_or_else(|e| e.into_inner());
        all.push(sha2::Sha256::digest(archive).into());
        let over = all.len().saturating_sub(64);
        all.drain(..over);
    }

    /// Whether a model looked at this package.
    pub fn was_audited(&self, archive: &[u8]) -> bool {
        use sha2::Digest as _;
        let hash: [u8; 32] = sha2::Sha256::digest(archive).into();
        self.audited.lock().unwrap_or_else(|e| e.into_inner()).contains(&hash)
    }

    /// Downloads a package and its signature, or takes them from the last download of the same address.
    async fn download(&self, package: &str, signature: &str, web: &crate::web::Web) -> Result<(Vec<u8>, String)> {
        if let Some((at, bytes, sig)) = self.fetched.lock().unwrap_or_else(|e| e.into_inner()).clone()
            && at == package
        {
            return Ok((bytes, sig));
        }
        let archive = web.fetch_bytes(package, MOST_BYTES).await.map_err(|e| Error::Net(format!("The package could not be downloaded: {e}")))?;
        let sig = String::from_utf8_lossy(&web.fetch_bytes(signature, 10_000).await.map_err(|e| Error::Net(format!("The signature could not be downloaded: {e}")))?).into_owned();
        *self.fetched.lock().unwrap_or_else(|e| e.into_inner()) = Some((package.to_string(), archive.clone(), sig.clone()));
        Ok((archive, sig))
    }

    /// A tool a list offers, downloaded and checked: signed with the key its entry names, and as any package (C7).
    pub async fn from_list(&self, url: &str, name: &str, web: &crate::web::Web) -> Result<(Vec<u8>, String, Checked)> {
        let listed = self.lists.find(url, name)?;
        let (archive, signature) = self.download(&listed.package, &listed.signature, web).await?;
        let checked = self.check(&archive, &signature)?;
        if checked.manifest.name != listed.name {
            return Err(Error::Invalid(format!("The list says {}, but the package is {}.", listed.name, checked.manifest.name)));
        }
        if checked.manifest.publisher_key.trim() != listed.publisher_key.trim() {
            return Err(Error::Invalid(format!("The package is signed with another key ({}) than the one the list names ({}): it is not installed.", checked.key_id, key_id(&listed.publisher_key))));
        }
        Ok((archive, signature, checked))
    }

    /// A tool's announced version, downloaded and checked, before it is installed.
    pub async fn announced(&self, name: &str, web: &crate::web::Web) -> Result<(Vec<u8>, String, Checked)> {
        let latest = self.latest(name, web).await?;
        self.announced_at(name, &latest, web).await
    }

    /// The same, for an announcement already read.
    pub async fn announced_at(&self, name: &str, latest: &Latest, web: &crate::web::Web) -> Result<(Vec<u8>, String, Checked)> {
        let (archive, signature) = self.download(&latest.package, &latest.signature, web).await?;
        let checked = self.check(&archive, &signature)?;
        if checked.manifest.name != name {
            return Err(Error::Invalid(format!("The announced package is {}, not {name}.", checked.manifest.name)));
        }
        // An announcement is not signed: whoever holds that address could otherwise bring back an old version, signed in
        // its day, with a fault that was put right since.
        if let Some(have) = checked.replaces.as_deref().filter(|have| crate::chat::tools_look::newer(have, &checked.manifest.version)) {
            return Err(Error::Invalid(format!("What is announced is version {}, older than the {have} you have. An older version is installed only from its file.", checked.manifest.version)));
        }
        Ok((archive, signature, checked))
    }

    /// What a tool's publisher announces as its newest version, at the address its manifest names (`updates`):
    /// `{"version", "package", "signature"}`, the last two addresses. Only the public internet, never a tool's
    /// own word about where it may read from.
    pub async fn latest(&self, name: &str, web: &crate::web::Web) -> Result<Latest> {
        let i = self.get(name).ok_or_else(|| Error::NotFound(format!("There is no tool \"{name}\" installed.")))?;
        let at = i.manifest.updates.clone().ok_or_else(|| Error::Invalid(format!("{name} says nowhere where its updates are.")))?;
        let bytes = web.fetch_bytes(&at, 200_000).await.map_err(|e| Error::Net(format!("{at} could not be read: {e}")))?;
        let mut latest: Latest = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid(format!("{at} is not an announcement of a version (version, package, signature).")))?;
        latest.newer = latest.version != i.manifest.version && !crate::chat::tools_look::newer(&i.manifest.version, &latest.version);
        Ok(latest)
    }

    /// Downloads an announced version, checks it as any package is checked (the same publisher's key, what it asks
    /// for), and installs it: at once when it asks for nothing more, otherwise only with the person's yes to it (`yes`: the
    /// mark of the package they looked at).
    pub async fn update(&self, name: &str, web: &crate::web::Web, yes: Option<&str>) -> Result<Installed> {
        let (archive, signature, checked) = self.announced(name, web).await?;
        checked.is_what_was_seen(yes)?;
        if !checked.asks_more.is_empty() && yes.is_none() {
            return Err(Error::Invalid(format!("Version {} asks for more: {}. It needs your yes.", checked.manifest.version, checked.asks_more.join(", "))));
        }
        self.install(&archive, &signature, true)
    }

    /// The component of an installed tool.
    pub(crate) fn wasm(&self, name: &str) -> Result<Vec<u8>> {
        let _one = self.one_at_a_time();
        Ok(std::fs::read(self.place_of(name)?.join("tool.wasm"))?)
    }
}

#[cfg(test)]
mod server_tests;
#[cfg(test)]
pub(crate) mod stand_in;
#[cfg(test)]
pub(crate) mod tests;
