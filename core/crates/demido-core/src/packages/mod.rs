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
pub mod list;
pub mod run;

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

/// Reads a package's three files out of its archive, with limits on what comes out.
pub(crate) fn open(archive: &[u8]) -> Result<Opened> {
    if archive.len() > MOST_BYTES {
        return Err(Error::Invalid("A package is at most 20 MB.".into()));
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let (mut manifest, mut guidance, mut wasm) = (None, None, None);
    for entry in tar.entries().map_err(|_| Error::Invalid("That is not a package: not a .tar.gz.".into()))? {
        let mut entry = entry.map_err(|_| Error::Invalid("The package is damaged.".into()))?;
        let name = entry.path().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let mut bytes = Vec::new();
        entry.by_ref().take(MOST_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MOST_BYTES {
            return Err(Error::Invalid(format!("{name} in the package is larger than 20 MB.")));
        }
        match name.as_str() {
            "tool.json" => manifest = Some(serde_json::from_slice::<Manifest>(&bytes).map_err(|e| Error::Invalid(format!("The package's tool.json cannot be read: {e}.")))?),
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
    if crate::tools::named(&manifest.name).is_some() || manifest.name == crate::tools::NONE {
        return Err(Error::Invalid(format!("\"{}\" is the name of one of Demido's own tools.", manifest.name)));
    }
    if !matches!(manifest.asks.folder.as_str(), "none" | "read" | "write") {
        return Err(Error::Invalid("A tool asks for the folder as none, read or write.".into()));
    }
    if manifest.args.iter().any(|a| !matches!(a.kind.as_str(), "text" | "whole" | "list") || !name_is_fine(&a.name)) {
        return Err(Error::Invalid("An argument's kind is text, whole or list, and its name small letters, digits and _.".into()));
    }
    Ok(Opened { manifest, guidance: guidance.unwrap_or_default(), wasm: wasm.ok_or_else(|| Error::Invalid("The package has no tool.wasm.".into()))? })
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
    Server { server: external::Server, tool: String },
    Skill(external::Skill),
}

impl Packages {
    pub fn new(home: &Path, events: Arc<EventLog>) -> Self {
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
        };
        // What a removal that was stopped half way left.
        for left in std::fs::read_dir(&p.dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(GONE)) {
            let _ = std::fs::remove_dir_all(left.path());
        }
        p.reload();
        p.reload_external();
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

    fn servers_file(&self) -> PathBuf {
        self.home.join("mcp-servers.json")
    }
    fn skills_file(&self) -> PathBuf {
        self.home.join("skills.json")
    }

    fn reload_external(&self) {
        let mut all = Vec::new();
        // Said once, here; whoever asks for the list, or changes it, is told too.
        let told = |why: Error| tracing::error!("{why}");
        for server in self.servers().map_err(told).unwrap_or_default() {
            for t in &server.tools {
                all.push((External::Server { server: server.clone(), tool: t.name.clone() }, external::server_tool(&server.name, t)));
            }
        }
        for skill in self.skills().map_err(told).unwrap_or_default() {
            all.push((External::Skill(skill.clone()), external::skill_tool(&skill)));
        }
        *self.external.write().unwrap_or_else(|e| e.into_inner()) = all;
    }

    /// The MCP servers added.
    pub fn servers(&self) -> Result<Vec<external::Server>> {
        Ok(files::read_json(&self.servers_file())?.unwrap_or_default())
    }

    /// The skills brought in.
    pub fn skills(&self) -> Result<Vec<external::Skill>> {
        Ok(files::read_json(&self.skills_file())?.unwrap_or_default())
    }

    /// Adds an MCP server: started once shut in, asked for its tools, and that list kept (C14).
    pub async fn add_server(&self, name: &str, command: &str, sandbox: &crate::sandbox::Sandbox) -> Result<external::Server> {
        let plain: String = name.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if !name_is_fine(&plain) {
            return Err(Error::Invalid("A server's name is 2 to 40 small letters, digits and _.".into()));
        }
        if command.trim().is_empty() {
            return Err(Error::Invalid("Give the command that starts the server.".into()));
        }
        if !sandbox.contains() {
            return Err(Error::Invalid(format!(
                "There is no sandbox on this computer, and an MCP server is a program: Demido runs none outside one. {}",
                sandbox.why_not.as_deref().unwrap_or_default()
            )));
        }
        let folder = external::own_folder(&self.home, &plain);
        std::fs::create_dir_all(&folder)?;
        let (listed, era) = external::ask(sandbox, &folder, command, external::Era::Unknown, "tools/list", json!({})).await?;
        let tools: Vec<external::ServerTool> = listed
            .get("tools")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| {
                Some(external::ServerTool {
                    name: t.get("name")?.as_str()?.to_string(),
                    description: t.get("description").and_then(serde_json::Value::as_str).unwrap_or_default().to_string(),
                    input_schema: t.get("inputSchema").cloned().unwrap_or(json!({})),
                })
            })
            .take(40)
            .collect();
        if tools.is_empty() {
            return Err(Error::Invalid("The server listed no tools.".into()));
        }
        let server = external::Server { name: plain.clone(), command: command.trim().into(), tools, era, added_at: now_ms() };
        let _one = self.one_at_a_time();
        let mut all: Vec<external::Server> = self.servers()?.into_iter().filter(|s| s.name != plain).collect();
        all.push(server.clone());
        files::write(&self.servers_file(), serde_json::to_vec_pretty(&all)?)?;
        self.reload_external();
        let _ = self.events.append("mcp.added", Some(&plain), json!({ "tools": server.tools.len() }));
        Ok(server)
    }

    /// Calls one of a server's tools by hand, shut in as a model's call is, in the server's own folder: for trying
    /// a server out. What it gives back, as text.
    pub async fn try_server(&self, name: &str, tool: &str, args: serde_json::Value, sandbox: &crate::sandbox::Sandbox) -> Result<String> {
        let server = self.servers()?.into_iter().find(|s| s.name == name).ok_or_else(|| Error::NotFound(format!("There is no MCP server called \"{name}\". `demido tools mcp` lists them.")))?;
        if !server.tools.iter().any(|t| t.name == tool) {
            return Err(Error::NotFound(format!("{name} has no tool \"{tool}\".")));
        }
        if !sandbox.contains() {
            return Err(Error::Invalid("There is no sandbox on this computer, and an MCP server is a program: Demido runs none outside one.".into()));
        }
        let folder = external::own_folder(&self.home, &server.name);
        std::fs::create_dir_all(&folder)?;
        let (result, _) = external::ask(sandbox, &folder, &server.command, server.era, "tools/call", json!({ "name": tool, "arguments": args })).await?;
        external::result_text(&result).map_err(|said| Error::Invalid(format!("The tool said it failed: {said}")))
    }

    pub fn remove_server(&self, name: &str) -> Result<()> {
        let _one = self.one_at_a_time();
        let all: Vec<external::Server> = self.servers()?.into_iter().filter(|s| s.name != name).collect();
        files::write(&self.servers_file(), serde_json::to_vec_pretty(&all)?)?;
        self.reload_external();
        let _ = self.events.append("mcp.removed", Some(name), json!({}));
        Ok(())
    }

    /// Brings in a skill from its `SKILL.md` text (C16).
    pub fn add_skill(&self, text: &str) -> Result<external::Skill> {
        let skill = external::read_skill(text)?;
        let _one = self.one_at_a_time();
        let mut all: Vec<external::Skill> = self.skills()?.into_iter().filter(|s| s.name != skill.name).collect();
        all.push(skill.clone());
        files::write(&self.skills_file(), serde_json::to_vec_pretty(&all)?)?;
        self.reload_external();
        let _ = self.events.append("skill.added", None, json!({ "name": skill.name }));
        Ok(skill)
    }

    pub fn remove_skill(&self, name: &str) -> Result<()> {
        let _one = self.one_at_a_time();
        let all: Vec<external::Skill> = self.skills()?.into_iter().filter(|s| s.name != name).collect();
        files::write(&self.skills_file(), serde_json::to_vec_pretty(&all)?)?;
        self.reload_external();
        let _ = self.events.append("skill.removed", None, json!({ "name": name }));
        Ok(())
    }

    /// The external tool of that name, and what it came from.
    pub fn external(&self, name: &str) -> Option<(External, &'static Tool)> {
        self.external.read().unwrap_or_else(|e| e.into_inner()).iter().find(|(_, t)| t.name == name).cloned()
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
            None => (matches!(t.reach, Reach::Reads | Reach::Changes), t.reach == Reach::Network),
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
        Ok(Checked { asks_said: opened.manifest.asks.said(), replaces: before.map(|b| b.manifest.version), key_id, asks_more, manifest: opened.manifest })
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
        Ok((archive, signature, checked))
    }

    /// What a tool's publisher announces as its newest version, at the address its manifest names (`updates`):
    /// `{"version", "package", "signature"}`, the last two addresses. Only the public internet, never a tool's
    /// own word about where it may read from.
    pub async fn latest(&self, name: &str, web: &crate::web::Web) -> Result<Latest> {
        let i = self.get(name).ok_or_else(|| Error::NotFound(format!("There is no tool \"{name}\" installed.")))?;
        let at = i.manifest.updates.clone().ok_or_else(|| Error::Invalid(format!("{name} says nowhere where its updates are.")))?;
        let bytes = web.fetch_bytes(&at, 200_000).await.map_err(|e| Error::Net(format!("{at} could not be read: {e}")))?;
        let latest: Latest = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid(format!("{at} is not an announcement of a version (version, package, signature).")))?;
        Ok(latest)
    }

    /// Downloads an announced version, checks it as any package is checked (the same publisher's key, what it asks
    /// for), and installs it: at once when it asks for nothing more, otherwise only with the person's yes.
    pub async fn update(&self, name: &str, web: &crate::web::Web, agreed: bool) -> Result<Installed> {
        let (archive, signature, checked) = self.announced(name, web).await?;
        if !checked.asks_more.is_empty() && !agreed {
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
pub(crate) mod tests;
