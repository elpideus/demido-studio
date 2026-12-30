//! Demido updating itself (DECISIONS F21 to F23; research note 35): a server on its own, with no desktop app to do it.
//!
//! - **Where it looks:** the project's releases on GitHub, as the desktop app does (F10): the newest release's
//!   `latest.json` (Stable), or the newest of every release, pre-releases too, through GitHub's API (Beta). One small
//!   request, once a day while `updates.check` is on, and when the person asks.
//! - **What it installs:** the release's package for this system (the folder a server runs from: the program,
//!   WhatsApp's helper, the window's files), and only once it is checked: its signature against the public half of
//!   the project's key built into Demido (minisign, as Tauri signs the desktop app's), and the version written in
//!   that signature against the version announced, so that an older release cannot pass for a newer one.
//! - **How:** the new files are unpacked beside the old, and the new program is tried on a copy of the database. Then
//!   it waits until nothing is being answered. Only then are the files put in place of the old, which are kept
//!   (`change`), and the server starts again as it was started: by the person's service manager when it started it
//!   (systemd, launchd), or by the version before, which follows it (`watch`). A new version that does not answer
//!   gives its place back, with the database as it was (DECISIONS F41 to F43).
//! - **Who:** only a server running from such a folder. The desktop app's core is replaced with the app, by the app
//!   (F12); a build from the source is updated with git; a build made without the project's key cannot check what
//!   it would install, so it installs nothing.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::api::stop::Why;
use crate::error::of_a_file;
use crate::events::EventLog;
use crate::settings::Settings;
use crate::{Error, Result, VERSION, refused};

pub mod change;
#[cfg(target_os = "linux")]
pub mod package;
pub mod watch;

use change::{AtStart, Last, Place, STAGED};

/// Where the project's releases are.
pub const RELEASES: &str = "https://github.com/elpideus/demido-studio/releases";
/// Every release, the newest first, as GitHub's API lists them: for the Beta channel.
const API: &str = "https://api.github.com/repos/elpideus/demido-studio/releases?per_page=20";
/// The public half of the project's release key, given when a release is built (`DEMIDO_UPDATE_KEY`, F11): the same
/// key the desktop app holds, in Tauri's form (the minisign public key file, in base64).
pub const KEY: Option<&str> = option_env!("DEMIDO_UPDATE_KEY");
/// The largest announcement read, and the largest package downloaded.
const ANNOUNCEMENT_AT_MOST: usize = 1_000_000;
const PACKAGE_AT_MOST: u64 = 400 * 1024 * 1024;
/// When the server looks by itself: a while after it starts, then once a day.
pub const FIRST_LOOK_AFTER: Duration = Duration::from_secs(10 * 60);
pub const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a new version may take to try itself on a copy of the database.
const TRIAL_AT_MOST: Duration = Duration::from_secs(10 * 60);
/// How long a new version gets to answer after it was started: at least this, and ten times what its trial took.
const COMES_UP_WITHIN: Duration = Duration::from_secs(120);
/// How often it is asked whether anything is still being answered, before the server goes down.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// How long a server that was asked to start again may go on before that counts as failed.
const STOPS_WITHIN: Duration = Duration::from_secs(60);

/// This system, as the release names its packages (`linux-x64`) and as the updater names them (`linux-x86_64`).
pub fn platform() -> Option<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some(("linux-x64", "linux-x86_64")),
        ("linux", "aarch64") => Some(("linux-arm64", "linux-aarch64")),
        ("windows", "x86_64") => Some(("windows-x64", "windows-x86_64")),
        ("windows", "aarch64") => Some(("windows-arm64", "windows-aarch64")),
        ("macos", "aarch64") => Some(("macos-arm64", "darwin-aarch64")),
        ("macos", "x86_64") => Some(("macos-x64", "darwin-x86_64")),
        _ => None,
    }
}

/// A version, as semantic versioning orders them: its numbers, then whether it is a pre-release and what kind.
fn parsed(version: &str) -> Option<(Vec<u64>, Vec<String>)> {
    let version = version.trim().trim_start_matches('v');
    let version = version.split('+').next()?;
    let (numbers, pre) = match version.split_once('-') {
        Some((n, p)) => (n, p.split('.').map(str::to_string).collect()),
        None => (version, Vec::new()),
    };
    let numbers: Vec<u64> = numbers.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    (numbers.len() == 3).then_some((numbers, pre))
}

/// Whether `a` is a newer version than `b`. A version that cannot be read is newer than nothing.
pub fn newer(a: &str, b: &str) -> bool {
    let (Some((an, ap)), Some((bn, bp))) = (parsed(a), parsed(b)) else { return false };
    if an != bn {
        return an > bn;
    }
    // A release is newer than any of its pre-releases; between pre-releases, part by part.
    match (ap.is_empty(), bp.is_empty()) {
        (true, true) => false,
        (true, false) => true,
        (false, true) => false,
        (false, false) => {
            for (x, y) in ap.iter().zip(&bp) {
                let ordered = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ordered != std::cmp::Ordering::Equal {
                    return ordered == std::cmp::Ordering::Greater;
                }
            }
            ap.len() > bp.len()
        }
    }
}

/// Whether a package was signed with `key`, for this version ([`Updates::signed`]).
fn signed(key: Option<&str>, package: &[u8], signature: &str, version: &str) -> Result<()> {
    use base64::Engine as _;
    let b64 = |s: &str| base64::engine::general_purpose::STANDARD.decode(s.trim()).ok().and_then(|b| String::from_utf8(b).ok());
    let key = key.ok_or_else(|| Error::Invalid("This build holds no release key.".into()))?;
    let key = b64(key).and_then(|k| minisign_verify::PublicKey::decode(&k).ok()).ok_or_else(|| Error::Invalid("The release key this build holds cannot be read.".into()))?;
    let sig = b64(signature).and_then(|s| minisign_verify::Signature::decode(&s).ok()).ok_or_else(|| Error::Invalid("The package's signature cannot be read.".into()))?;
    key.verify(package, &sig, true).map_err(|_| Error::Invalid("The package's signature does not match: it was not signed with the project's key, or it was changed after.".into()))?;
    let signed_for = sig.trusted_comment().split('\t').find_map(|p| p.strip_prefix("version:")).map(str::trim).unwrap_or_default();
    if signed_for != version {
        return Err(Error::Invalid(format!("The package was signed for version {} but announced as {version}.", if signed_for.is_empty() { "(none)" } else { signed_for })));
    }
    Ok(())
}

/// A newer version, as its release announces it.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = UpdateOffer)]
pub struct Offer {
    pub version: String,
    /// What the release says is new.
    pub notes: String,
    pub date: Option<String>,
    /// A pre-release (the Beta channel).
    pub prerelease: bool,
    /// The release's page.
    pub page: String,
    /// Whether the release has a package for this system that this Demido can install by itself.
    pub installable: bool,
    /// The package and its signature.
    #[serde(skip)]
    package: Option<(String, String)>,
}

/// An install under way, or the way back to the version before.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Installing {
    pub version: String,
    /// `downloading`, `checking`, `unpacking`, `trying` (the new version, on a copy of the database), `waiting` (for
    /// what is being answered), `replacing` or `restarting`.
    pub step: String,
    pub done: u64,
    pub total: u64,
}

/// The version before, that this Demido can go back to.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = VersionBefore)]
pub struct Before {
    pub version: String,
    /// Going back, what was written since then is not in the database any more, in milliseconds since 1970: the version
    /// before cannot read it as it is now, and gets the copy made before the update. `null`: nothing is lost.
    pub loses_since: Option<i64>,
}

/// Demido's own updates, as the window shows them.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct UpdatesNow {
    /// This build's version.
    pub version: String,
    /// `stable` or `beta`.
    pub channel: String,
    pub check: bool,
    pub auto: bool,
    /// How this Demido is updated: `itself` (a server's own folder), `desktop` (by the desktop app), `development`
    /// (a build from the source), `unsigned` (built without the project's key) or `elsewhere` (no release for
    /// this system).
    pub how: String,
    /// Why it does not install updates by itself, in words.
    pub why_not: Option<String>,
    pub checking: bool,
    /// When it last asked, in milliseconds since 1970.
    pub checked_at: Option<i64>,
    pub offered: Option<Offer>,
    pub installing: Option<Installing>,
    /// What went wrong the last time it asked or installed. That a version could not be installed or did not come up
    /// stays until another is installed.
    pub problem: Option<String>,
    /// The version that was here before this one, kept in the folder until the next update. `null` when there is none
    /// to go back to.
    pub before: Option<Before>,
    /// Whether a session is being answered now: an update waits for it.
    pub answering: bool,
}

#[derive(Default)]
struct State {
    checking: bool,
    checked_at: Option<i64>,
    offered: Option<Offer>,
    installing: Option<Installing>,
    /// The person would rather not wait for what is being answered.
    now: bool,
    problem: Option<String>,
}

/// A release's announcement (`latest.json`, as the release workflow writes it for Tauri's updater, with the
/// server's packages beside the desktop app's installers: `server-<os>-<arch>`).
#[derive(Deserialize)]
struct Announcement {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    pub_date: Option<String>,
    #[serde(default)]
    platforms: std::collections::HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    signature: String,
    url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// What a look finds when no release announces anything yet: the project's first releases, or a channel with none.
const NOTHING_ANNOUNCED: &str = "no release announces an update yet";

/// How the server should start again after an update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restart {
    /// The person's service manager started it: it is asked to start it again (systemd's unit, launchd's agent).
    Manager(Vec<String>),
    /// It started itself: the program is started again, waiting for this one to stop.
    Itself,
}

/// What an update needs of the server it runs in.
pub trait Server: Send + Sync {
    /// Lets no answer begin any more when none is being written now. Whether that is so.
    fn shut_when_idle(&self) -> bool;
    /// The server goes on after all: answers may begin again.
    fn open_again(&self);
    /// Has the server started again, for this reason. It stops soon after.
    fn start_again(&self, why: Why) -> Result<()>;
    /// Whether it stops by now.
    fn stopping(&self) -> bool;
}

/// No server runs: `demido update` on its own. Whoever starts Demido next starts the new version.
pub struct NoServer;

impl Server for NoServer {
    fn shut_when_idle(&self) -> bool {
        true
    }
    fn open_again(&self) {}
    fn start_again(&self, _: Why) -> Result<()> {
        Ok(())
    }
    fn stopping(&self) -> bool {
        true
    }
}

/// The file beside a core the desktop app put in Demido's folder (out of an AppImage, which is gone once the app is closed):
/// it is the app's, and updated with it.
pub const OF_THE_APP: &str = "of-the-desktop-app";

/// What a version says of itself when it is tried. An interface between versions: every later Demido answers `update
/// --trial` with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tried {
    pub version: String,
    /// How many changes the database has had with it.
    pub database: i64,
}

/// `demido update --trial <copy>`: this version tried on a copy of the database, which is thrown away after.
pub fn tried_on(copy: &Path) -> Result<Tried> {
    Ok(Tried { version: VERSION.to_string(), database: crate::db::try_on(copy)? })
}

/// How a program just unpacked is asked to try itself.
type Asks = Arc<dyn Fn(PathBuf, PathBuf) -> BoxFuture<'static, Result<Tried>> + Send + Sync>;

async fn ask_to_try(program: PathBuf, copy: PathBuf) -> Result<Tried> {
    let mut command = tokio::process::Command::new(&program);
    command.args(["update", "--trial"]).arg(&copy).stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let ended = tokio::time::timeout(TRIAL_AT_MOST, crate::spawn::output_when_free(&mut command))
        .await
        .map_err(|_| Error::Other(format!("it was not done after {} minutes.", TRIAL_AT_MOST.as_secs() / 60)))?
        .map_err(|e| Error::Other(format!("it could not be started: {}.", of_a_file(&e))))?;
    if !ended.status.success() {
        let said = String::from_utf8_lossy(&ended.stderr);
        let said = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it said nothing").trim_start_matches("demido: ").to_string();
        return Err(Error::Other(format!("{said} ({}).", ended.status)));
    }
    serde_json::from_slice(&ended.stdout).map_err(|_| Error::Other("it did not say which version it is.".into()))
}

/// Why a version was not installed.
struct NotInstalled {
    why: Error,
    /// How things are now, in words.
    now: String,
    /// Whether it would be the same tomorrow: such a version is not tried again by itself.
    lasting: bool,
}

pub struct Updates {
    settings: Arc<Settings>,
    events: Arc<EventLog>,
    http: reqwest::Client,
    key: Option<String>,
    releases: String,
    api: String,
    /// The program running now.
    program: PathBuf,
    /// Demido's data folder.
    home: PathBuf,
    asks: Asks,
    state: Mutex<State>,
    /// The program as it was when this Demido started, by when it was changed and its size.
    as_started: Option<(std::time::SystemTime, u64)>,
    /// The folder, held once a new version is in it, until this process has ended.
    held: Mutex<Option<std::fs::File>>,
}

fn stamp(program: &Path) -> Option<(std::time::SystemTime, u64)> {
    let there = std::fs::metadata(program).ok()?;
    Some((there.modified().ok()?, there.len()))
}

impl Updates {
    pub fn new(home: &Path, settings: Arc<Settings>, events: Arc<EventLog>) -> Self {
        let http = reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(Duration::from_secs(15)).build().expect("a client can be made");
        #[allow(unused_mut)]
        let (mut key, mut releases, mut api) = (KEY.map(str::to_string), RELEASES.to_string(), API.to_string());
        // A development build may be pointed at a stand-in of the releases, with a development key
        // (core/dev/server-update-trial.sh). A release reads neither.
        #[cfg(debug_assertions)]
        {
            if let Ok(at) = std::env::var("DEMIDO_DEV_UPDATES_AT") {
                (releases, api) = (format!("{at}/releases"), format!("{at}/api/releases"));
            }
            if let Ok(k) = std::env::var("DEMIDO_DEV_UPDATE_KEY") {
                key = Some(k);
            }
        }
        let program = std::env::current_exe().unwrap_or_default();
        Self {
            settings,
            events,
            http,
            key: key.filter(|k| !k.trim().is_empty()),
            releases,
            api,
            as_started: stamp(&program),
            program,
            home: home.to_path_buf(),
            asks: Arc::new(|program, copy| Box::pin(ask_to_try(program, copy))),
            state: Mutex::default(),
            held: Mutex::default(),
        }
    }

    /// The same, for a test: its program, its key and a stand-in of the releases.
    #[cfg(test)]
    pub(crate) fn for_a_test(mut self, program: PathBuf, key: &str, at: &str) -> Self {
        (self.program, self.key, self.releases, self.api) = (program, Some(key.to_string()), format!("{at}/releases"), format!("{at}/api/releases"));
        self.as_started = stamp(&self.program);
        self
    }

    /// The same, for a test whose new programs are no programs: what one says when it is tried.
    #[cfg(test)]
    pub(crate) fn trying(mut self, says: impl Fn(&Path, &Path) -> Result<Tried> + Send + Sync + 'static) -> Self {
        self.asks = Arc::new(move |program, copy| {
            let said = says(&program, &copy);
            Box::pin(async move { said })
        });
        self
    }

    fn place(&self) -> Result<Place> {
        Place::new(&self.program, &self.home).ok_or_else(|| Error::Other("Demido cannot tell where it runs from.".into()))
    }

    /// Where packages are downloaded to, and the copy of the database a new version is tried on.
    fn downloads(&self) -> PathBuf {
        self.home.join("updates").join("download")
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The folder Demido runs from.
    fn folder(&self) -> Option<&Path> {
        self.program.parent()
    }

    /// How this Demido is updated, and why not by itself when it is not.
    pub fn how(&self) -> (&'static str, Option<String>) {
        if platform().is_none() {
            return ("elsewhere", Some("The project makes no release for this system.".into()));
        }
        let Some(folder) = self.folder() else { return ("elsewhere", Some("Demido cannot tell where it runs from.".into())) };
        // Built from the source: core/target/<profile>/demido.
        if self.program.parent().and_then(Path::parent).and_then(Path::file_name).is_some_and(|n| n == "target" || n == "work") || folder.components().any(|c| c.as_os_str() == "target") {
            return ("development", Some("This is a build from the source: update it with git and build it again.".into()));
        }
        if self.key.is_none() {
            return ("unsigned", Some("This build was made without the project's release key, so it cannot check what it would install, and installs nothing.".into()));
        }
        // On Windows the window's files are beside the app's core too, as they are beside a server of its own.
        let app = folder.join(if cfg!(windows) { "demido-desktop.exe" } else { "demido-desktop" });
        if app.is_file() || folder.join(OF_THE_APP).is_file() || !folder.join("ui").join("index.html").is_file() {
            return ("desktop", Some("The desktop app updates Demido, with itself: from its tray.".into()));
        }
        // Another Demido that runs from here put a new version in place, or a person did: what is there is not this one any
        // more, and would be kept as the version before.
        if self.state().installing.is_none() && self.as_started.is_some() && stamp(&self.program) != self.as_started {
            return ("itself", Some("Another version is in this one's place already: start Demido again to use it.".into()));
        }
        // It can only replace what it may write.
        let probe = folder.join(format!(".demido-may-write-{}", std::process::id()));
        if std::fs::write(&probe, b"").is_err() {
            return ("itself", Some(format!("Demido cannot write in {}: update it the way it was put there.", folder.display())));
        }
        let _ = std::fs::remove_file(probe);
        ("itself", None)
    }

    /// The version kept from before the last update, when this Demido can go back to it.
    fn before(&self) -> Option<Before> {
        let place = self.place().ok()?;
        let kept = place.before()?;
        // It reads the database as it is, or gets the copy made before the update: without one there is no way back.
        let loses_since = if crate::db::known() > kept.database { Some(crate::db::copy_for(&place.database, kept.database)?.1) } else { None };
        Some(Before { version: kept.from, loses_since })
    }

    /// How the last change ended, when it ended with the version before.
    fn last(&self) -> Option<Last> {
        self.place().ok()?.last()
    }

    pub fn now(&self) -> UpdatesNow {
        let (how, why_not) = self.how();
        let (before, last) = (self.before(), self.last().and_then(|l| l.problem));
        let s = self.state();
        UpdatesNow {
            version: VERSION.to_string(),
            channel: self.channel(),
            check: self.settings.value::<bool>("updates.check").unwrap_or(true),
            auto: self.settings.value::<bool>("updates.auto").unwrap_or(false),
            how: how.to_string(),
            why_not,
            checking: s.checking,
            checked_at: s.checked_at,
            offered: s.offered.clone(),
            installing: s.installing.clone(),
            problem: last.or_else(|| s.problem.clone()),
            before,
            answering: false,
        }
    }

    fn channel(&self) -> String {
        self.settings.value::<String>("updates.channel").ok().filter(|c| c == "beta").unwrap_or_else(|| "stable".into())
    }

    async fn get(&self, url: &str, api: bool) -> std::result::Result<Vec<u8>, String> {
        let mut asked = self.http.get(url).timeout(Duration::from_secs(30));
        if api {
            asked = asked.header("accept", "application/vnd.github+json").header("x-github-api-version", "2022-11-28");
        }
        let got = asked.send().await.map_err(|e| refused::not_reached(&host(url), &e).to_string())?;
        if got.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(NOTHING_ANNOUNCED.into());
        }
        if !got.status().is_success() {
            return Err(format!("{} answered {}", host(url), got.status().as_u16()));
        }
        let bytes = got.bytes().await.map_err(|e| e.to_string())?;
        if bytes.len() > ANNOUNCEMENT_AT_MOST {
            return Err("the announcement is larger than Demido reads".into());
        }
        Ok(bytes.to_vec())
    }

    /// The channel's announcement: its address, the release's page, and whether it is a pre-release.
    async fn announcement_of(&self, channel: &str) -> std::result::Result<(String, String, bool), String> {
        if channel != "beta" {
            return Ok((format!("{}/latest/download/latest.json", self.releases), format!("{}/latest", self.releases), false));
        }
        let listed: Vec<Release> = serde_json::from_slice(&self.get(&self.api, true).await?).map_err(|_| "GitHub's list of releases could not be read".to_string())?;
        listed
            .into_iter()
            .filter(|r| !r.draft && parsed(&r.tag_name).is_some())
            .filter_map(|r| r.assets.iter().find(|a| a.name == "latest.json").map(|a| (a.browser_download_url.clone(), r.html_url.clone(), r.prerelease, r.tag_name.clone())))
            .reduce(|best, next| if newer(&next.3, &best.3) { next } else { best })
            .map(|(at, page, pre, _)| (at, page, pre))
            .ok_or_else(|| NOTHING_ANNOUNCED.into())
    }

    /// The address of the channel's announcement: what the desktop app's updater reads, so that it follows the
    /// channel too.
    pub async fn announcement_address(&self) -> Result<String> {
        self.announcement_of(&self.channel()).await.map(|(at, _, _)| at).map_err(Error::Net)
    }

    /// Asks the project's releases what the newest version is, on the person's channel.
    pub async fn check(&self) -> Result<UpdatesNow> {
        {
            let mut s = self.state();
            if s.checking || s.installing.is_some() {
                drop(s);
                return Ok(self.now());
            }
            s.checking = true;
        }
        let channel = self.channel();
        let found = async {
            let (at, page, prerelease) = match self.announcement_of(&channel).await {
                Err(why) if why == NOTHING_ANNOUNCED => return Ok(None),
                other => other?,
            };
            // A release with no announcement (made without the release key) offers nothing.
            let said = match self.get(&at, false).await {
                Err(why) if why == NOTHING_ANNOUNCED => return Ok(None),
                other => other?,
            };
            let said: Announcement = serde_json::from_slice(&said).map_err(|_| "the release's announcement (latest.json) could not be read".to_string())?;
            if !newer(&said.version, VERSION) {
                return Ok(None);
            }
            let package = platform().and_then(|(_, target)| said.platforms.get(&format!("server-{target}"))).map(|p| (p.url.clone(), p.signature.clone()));
            Ok::<_, String>(Some(Offer {
                version: said.version.trim_start_matches('v').to_string(),
                notes: said.notes,
                date: said.pub_date,
                prerelease,
                page,
                installable: package.is_some(),
                package,
            }))
        }
        .await;
        let mut s = self.state();
        s.checking = false;
        s.checked_at = Some(crate::now_ms());
        match found {
            Ok(offered) => {
                let _ = self.events.append("updates.checked", None, json!({ "channel": channel, "offered": offered.as_ref().map(|o| o.version.clone()) }));
                s.offered = offered;
                s.problem = None;
            }
            Err(why) => {
                let _ = self.events.append("updates.check_failed", None, json!({ "channel": channel, "problem": why }));
                s.problem = Some(format!("Could not look for updates: {}.", why.trim_end_matches('.')));
            }
        }
        drop(s);
        self.events.tell("updates.changed", None, json!({}));
        Ok(self.now())
    }

    fn step(&self, version: &str, step: &str, done: u64, total: u64) {
        self.state().installing = Some(Installing { version: version.into(), step: step.into(), done, total });
        self.events.tell("updates.changed", None, json!({}));
    }

    /// Installs the version offered and has the server started again with it: downloaded, checked against the project's
    /// key and the version it was signed for, unpacked, and tried on a copy of the database. Then it waits until
    /// nothing is being answered, unless the person said `now`, here or since (`hurry`). Only then are the files put in
    /// place of those Demido runs from. A failure at any step leaves this version in its place, and the server going on.
    pub async fn install(&self, server: &dyn Server, now: bool) -> Result<String> {
        self.can_install()?;
        let place = self.place()?;
        let alone = Self::alone(&place)?;
        let offer = {
            let mut s = self.state();
            if s.installing.is_some() {
                return Err(Error::Invalid("An update is being installed already.".into()));
            }
            let offer = s.offered.clone().ok_or_else(|| Error::Invalid("No newer version is offered: look for one first.".into()))?;
            s.installing = Some(Installing { version: offer.version.clone(), step: "downloading".into(), done: 0, total: 0 });
            (s.now, s.problem) = (now, None);
            offer
        };
        place.keep_last(None);
        let done = self.install_offer(&offer, &place, server).await;
        let mut s = self.state();
        match &done {
            // The rest is said by the new version: `came_up`, or the one before, back in its place.
            Ok(()) => {
                s.offered = None;
                *self.held.lock().unwrap_or_else(|e| e.into_inner()) = Some(alone);
            }
            Err(NotInstalled { why, now, lasting }) => {
                let _ = std::fs::remove_dir_all(place.folder.join(STAGED));
                let problem = format!("Version {} was not installed: {} {now}", offer.version, sentence(why));
                s.installing = None;
                let _ = self.events.append("updates.install_failed", None, json!({ "version": offer.version, "problem": why.to_string() }));
                if *lasting {
                    place.keep_last(Some(&Last {
                        version: offer.version.clone(),
                        folder: place.folder.clone(),
                        problem: Some(problem.clone()),
                        kept: None,
                        at: crate::now_ms(),
                        went_back: false,
                        told: true,
                    }));
                }
                s.problem = Some(problem);
            }
        }
        drop(s);
        self.events.tell("updates.changed", None, json!({}));
        done.map(|()| offer.version).map_err(|e| e.why)
    }

    /// The folder Demido runs from, for this one alone.
    fn alone(place: &Place) -> Result<std::fs::File> {
        place.alone()?.ok_or_else(|| Error::Invalid("Another Demido that runs from the same folder is changing its version now: try again when it is done.".into()))
    }

    async fn install_offer(&self, offer: &Offer, place: &Place, server: &dyn Server) -> std::result::Result<(), NotInstalled> {
        let failed = |lasting: bool| move |why: Error| NotInstalled { why, now: "Nothing was replaced.".into(), lasting };
        let new = self.fetch(offer, &place.folder).await.map_err(failed(false))?;
        let within = self.try_out(&new, &offer.version, place).await.map_err(failed(true))?;
        self.until_idle(&offer.version, server).await;
        self.step(&offer.version, "replacing", 0, 0);
        let put = {
            let (place, version) = (place.clone(), offer.version.clone());
            tokio::task::spawn_blocking(move || place.put(&new, VERSION, &version, within.as_secs())).await.unwrap_or_else(|e| Err(Error::Other(e.to_string())))
        };
        let _ = std::fs::remove_dir_all(place.folder.join(STAGED));
        let started = match put {
            Ok(()) => self.start_again(&offer.version, server, Why::Update).await.inspect_err(|_| {
                if let Some(note) = place.note()
                    && let Err(e) = place.undo(&note)
                {
                    tracing::error!("The files of this version could not be put back: {e} That is done when Demido starts next.");
                }
            }),
            put => put,
        };
        started.map_err(|why| {
            server.open_again();
            NotInstalled { why, now: format!("Version {VERSION} goes on, in its place."), lasting: true }
        })
    }

    /// Goes back to the version before, as the person asked: written down, and done at the next start, by the version
    /// that leaves, before it opens the database. Waits for what is being answered, as an install does.
    pub async fn go_back(&self, server: &dyn Server, now: bool) -> Result<String> {
        let to = self.can_go_back()?;
        let place = self.place()?;
        let alone = Self::alone(&place)?;
        let kept = place.before().ok_or_else(|| Error::Invalid("The version before is not kept any more.".into()))?;
        {
            let mut s = self.state();
            if s.installing.is_some() {
                return Err(Error::Invalid("An update is being installed already.".into()));
            }
            s.installing = Some(Installing { version: to.clone(), step: "waiting".into(), done: 0, total: 0 });
            (s.now, s.problem) = (now, None);
        }
        self.until_idle(&to, server).await;
        let done = match place.ask_back(kept, VERSION) {
            Ok(()) => self.start_again(&to, server, Why::Back).await.inspect_err(|_| place.stay()),
            Err(e) => Err(e),
        };
        if done.is_ok() {
            *self.held.lock().unwrap_or_else(|e| e.into_inner()) = Some(alone);
        }
        if let Err(e) = &done {
            server.open_again();
            let mut s = self.state();
            s.installing = None;
            s.problem = Some(format!("Demido did not go back to version {to}: {} Version {VERSION} goes on.", sentence(e)));
            drop(s);
            self.events.tell("updates.changed", None, json!({}));
        }
        done.map(|()| to)
    }

    /// Whether this Demido can go back to the version before, and to which.
    pub fn can_go_back(&self) -> Result<String> {
        let (how, why_not) = self.how();
        if how != "itself" || why_not.is_some() {
            return Err(Error::Invalid(why_not.unwrap_or_else(|| "This Demido does not update itself.".into())));
        }
        if self.state().installing.is_some() {
            return Err(Error::Invalid("An update is being installed already.".into()));
        }
        self.before().map(|b| b.version).ok_or_else(|| Error::Invalid("There is no version to go back to: the one before is kept from one update to the next.".into()))
    }

    /// The version being put in this one's place.
    pub fn coming(&self) -> Option<String> {
        self.state().installing.as_ref().map(|i| i.version.clone())
    }

    /// The person would rather not wait. Whether something was under way that now goes on at once.
    pub fn hurry(&self) -> bool {
        let mut s = self.state();
        s.now |= s.installing.is_some();
        s.installing.is_some()
    }

    /// Waits until nothing is being answered, and from then on lets nothing begin. Cut short when the person says so:
    /// what is being answered then is stopped with the server, and what was written of it is kept.
    async fn until_idle(&self, version: &str, server: &dyn Server) {
        let mut told = false;
        while !server.shut_when_idle() && !self.state().now {
            if !std::mem::replace(&mut told, true) {
                self.step(version, "waiting", 0, 0);
            }
            tokio::time::sleep(ASK_EVERY).await;
        }
    }

    /// Has the server started again and waits until it stops: whoever was asked may say yes and then not do it.
    async fn start_again(&self, version: &str, server: &dyn Server, why: Why) -> Result<()> {
        self.step(version, "restarting", 0, 0);
        server.start_again(why)?;
        let asked = std::time::Instant::now();
        while !server.stopping() {
            if asked.elapsed() > STOPS_WITHIN {
                return Err(Error::Other(format!("The server was to be started again, and was not within {} seconds.", STOPS_WITHIN.as_secs())));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }

    /// Asks the new version to try itself on a copy of the database, before anything is replaced: that it runs on this
    /// computer at all, is the version announced, and can go on with what the person has. How long it may take to come
    /// up afterwards, by how long that took.
    async fn try_out(&self, new: &Path, version: &str, place: &Place) -> Result<Duration> {
        self.step(version, "trying", 0, 0);
        let copy = self.downloads().join("trial.db");
        let began = std::time::Instant::now();
        let said = async {
            let (from, to) = (place.database.clone(), copy.clone());
            tokio::task::spawn_blocking(move || match crate::db::version_of(&from)? {
                Some(has) => crate::db::copy_whole(&from, &to, has),
                None => Ok(()),
            })
            .await
            .unwrap_or_else(|e| Err(Error::Other(e.to_string())))
            .map_err(|e| Error::Other(format!("The database could not be copied to try the new version on it: {e}")))?;
            (self.asks)(new.join(&place.program), copy.clone()).await.map_err(|e| Error::Other(format!("It was tried on a copy of the database first, and did not work: {e}")))
        }
        .await;
        for end in ["", "-wal", "-shm", "-journal"] {
            let _ = std::fs::remove_file(copy.with_file_name(format!("trial.db{end}")));
        }
        let said = said?;
        if said.version != version {
            return Err(Error::Invalid(format!("The program in the package says it is version {}.", said.version)));
        }
        Ok(COMES_UP_WITHIN.max(began.elapsed() * 10))
    }

    /// Downloads the package of a version, checks it and unpacks it: the folder with its files.
    async fn fetch(&self, offer: &Offer, folder: &Path) -> Result<PathBuf> {
        let (url, signature) = offer.package.clone().ok_or_else(|| Error::Invalid("Its release has no package for this system.".into()))?;
        let downloads = self.downloads();
        std::fs::create_dir_all(&downloads)?;
        let file = downloads.join(url.rsplit('/').next().filter(|n| !n.is_empty() && !n.contains("..")).unwrap_or("package"));
        // Downloaded, a piece at a time, to a file.
        {
            use tokio::io::AsyncWriteExt;
            let mut got = self.http.get(&url).timeout(Duration::from_secs(60 * 60)).send().await.map_err(|e| refused::not_reached(&host(&url), &e))?;
            if !got.status().is_success() {
                return Err(Error::Net(format!("{} answered {}.", host(&url), got.status().as_u16())));
            }
            let total = got.content_length().unwrap_or(0);
            if total > PACKAGE_AT_MOST {
                return Err(Error::Invalid("The package is larger than Demido downloads.".into()));
            }
            let mut out = tokio::fs::File::create(&file).await?;
            let mut done = 0u64;
            let mut told = 0u64;
            while let Some(piece) = got.chunk().await.map_err(|e| Error::Net(refused::logged("The download broke off. Try again.", &e)))? {
                done += piece.len() as u64;
                if done > PACKAGE_AT_MOST {
                    return Err(Error::Invalid("The package is larger than Demido downloads.".into()));
                }
                out.write_all(&piece).await?;
                if done - told > 1024 * 1024 {
                    told = done;
                    self.step(&offer.version, "downloading", done, total);
                }
            }
            out.flush().await?;
        }
        self.step(&offer.version, "checking", 0, 0);
        let bytes = tokio::fs::read(&file).await?;
        let checked = self.signed(&bytes, &signature, &offer.version);
        if let Err(e) = checked {
            let _ = std::fs::remove_file(&file);
            return Err(e);
        }
        self.step(&offer.version, "unpacking", 0, 0);
        let staged = folder.join(STAGED);
        let _ = std::fs::remove_dir_all(&staged);
        let zip = file.extension().is_some_and(|e| e == "zip");
        let unpacked = {
            let (file, staged) = (file.clone(), staged.clone());
            tokio::task::spawn_blocking(move || unpack(&file, &staged, zip)).await.map_err(|e| Error::Other(e.to_string()))?
        };
        let _ = std::fs::remove_file(&file);
        unpacked.inspect_err(|_| drop(std::fs::remove_dir_all(&staged)))
    }

    /// Whether this Demido would install the version offered now, and why not in words.
    pub fn can_install(&self) -> Result<()> {
        let (how, why_not) = self.how();
        if how != "itself" || why_not.is_some() {
            return Err(Error::Invalid(why_not.unwrap_or_else(|| "This Demido does not update itself.".into())));
        }
        let s = self.state();
        if s.installing.is_some() {
            return Err(Error::Invalid("An update is being installed already.".into()));
        }
        match &s.offered {
            None => Err(Error::Invalid("No newer version is offered: look for one first.".into())),
            Some(o) if o.package.is_none() => Err(Error::Invalid(format!("Version {} has no package for this system that Demido can install by itself. Its release page: {}", o.version, o.page))),
            Some(_) => Ok(()),
        }
    }

    /// Whether a package was signed with the project's key, for the version announced: as Tauri's updater checks
    /// the desktop app's (`requireSignedVersion`), its signature given in base64, its version in the trusted comment.
    pub(crate) fn signed(&self, package: &[u8], signature: &str, version: &str) -> Result<()> {
        signed(self.key.as_deref(), package, signature, version)
    }

    /// How this server should start again, as it was started.
    pub fn restart_plan(&self) -> Restart {
        // Started by the person's own systemd as the unit Demido writes (F20): its control group says so.
        #[cfg(target_os = "linux")]
        if std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|c| c.lines().any(|l| l.ends_with("/demido.service"))) {
            return Restart::Manager(vec!["systemctl".into(), "--user".into(), "--no-block".into(), "restart".into(), "demido.service".into()]);
        }
        #[cfg(target_os = "macos")]
        if let Ok(label) = std::env::var("XPC_SERVICE_NAME")
            && label == crate::startup::LABEL
        {
            // SAFETY: getuid cannot fail.
            let uid = unsafe { libc::getuid() };
            return Restart::Manager(vec!["launchctl".into(), "kickstart".into(), "-k".into(), format!("gui/{uid}/{label}")]);
        }
        Restart::Itself
    }

    /// Starts the server again, for an update, the way back, or when asked (F30): the service manager is asked, or a
    /// program started that waits for this one to stop. After an update that is the version before, which follows the
    /// new one (`watch`). `Ok(true)`: this server should stop now. `Ok(false)`: the service manager stops it.
    pub fn restart(&self, args: &[String], why: Why) -> Result<bool> {
        let manager = match self.restart_plan() {
            Restart::Manager(command) => command,
            Restart::Itself => {
                let as_before = args.iter().filter(|a| *a != "--after-update").cloned().chain(["--after-update".to_string()]);
                let (program, args): (PathBuf, Vec<String>) = if why == Why::Update {
                    let watch = ["update".to_string(), "--watch".into(), std::process::id().to_string(), "--".into()];
                    (self.place()?.program_before(), watch.into_iter().chain(as_before).collect())
                } else {
                    (self.program.clone(), as_before.collect())
                };
                crate::spawn::when_free(&mut watch::on_its_own(&program, &args)).map_err(|e| Error::Other(format!("Demido could not be started again: {}.", of_a_file(&e))))?;
                return Ok(true);
            }
        };
        let refused = |why: String| Error::Other(format!("{} could not have Demido started again ({why}).", manager[0]));
        let mut asked = std::process::Command::new(&manager[0])
            .args(&manager[1..])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| refused(e.to_string()))?;
        // A refusal comes at once. launchctl may take as long as this server does to stop: it is not waited for.
        for _ in 0..40 {
            match asked.try_wait()? {
                Some(done) if done.success() => return Ok(false),
                Some(done) => {
                    let mut said = String::new();
                    if let Some(mut from) = asked.stderr.take() {
                        let _ = std::io::Read::read_to_string(&mut from, &mut said);
                    }
                    return Err(refused(if said.trim().is_empty() { done.to_string() } else { said.trim().to_string() }));
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        Ok(false)
    }

    /// Whether this Demido would install an offered update by itself: the person lets it, it can, and one is offered
    /// with a package for this system. Not one that did not work here, or that the person went back from.
    pub fn would_install_by_itself(&self) -> bool {
        let (now, left) = (self.now(), self.last().map(|l| l.version));
        now.auto && now.how == "itself" && now.why_not.is_none() && now.installing.is_none() && now.offered.is_some_and(|o| o.installable && left.as_ref() != Some(&o.version))
    }

    /// Takes away what an install that did not end left behind: called when the server starts. Not what another Demido that
    /// runs from the same folder is installing now.
    pub fn tidy(&self) {
        let left: Vec<PathBuf> = self.folder().map(|f| f.join(STAGED)).into_iter().chain([self.downloads()]).filter(|p| p.exists()).collect();
        if left.is_empty() {
            return;
        }
        // Kept until all is gone, so that no install begins meanwhile.
        let alone = self.place().ok().map(|place| place.alone());
        if matches!(alone, Some(Ok(None))) {
            return;
        }
        for path in left {
            let _ = std::fs::remove_dir_all(path);
        }
    }

    /// Asks this server whether it answers, as anyone would, until it does: then this version stays (F42).
    pub async fn comes_up(&self, at: std::net::SocketAddr) {
        // Without the proxy the environment may name: this never leaves the computer.
        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().expect("a client can be made");
        loop {
            // First after a moment: what goes wrong right after a start has gone wrong by then.
            tokio::time::sleep(Duration::from_secs(3)).await;
            if let Ok(said) = http.get(format!("http://{at}/api/v1/health")).send().await
                && let Ok(said) = said.bytes().await
                && serde_json::from_slice::<serde_json::Value>(&said).is_ok_and(|h| h["version"] == VERSION)
            {
                return self.came_up();
            }
        }
    }

    /// This version answers: when it was on trial, it stays, and the one before is kept to go back to.
    pub fn came_up(&self) {
        let Ok(place) = self.place() else { return };
        let Some(note) = place.note().filter(|n| n.to == VERSION && !n.back) else { return };
        place.came_up();
        let _ = self.events.append("updates.installed", None, json!({ "from": note.from, "to": note.to }));
        self.events.tell("updates.changed", None, json!({}));
    }

    /// Says in the log, once, how a change ended that ended while no server ran.
    pub fn say_how_it_ended(&self) {
        let Ok(place) = self.place() else { return };
        let Some(last) = place.last().filter(|l| !l.told) else { return };
        if let Some(problem) = &last.problem {
            tracing::warn!("{problem}");
        }
        let kind = if last.went_back { "updates.went_back" } else { "updates.install_failed" };
        let _ = self.events.append(kind, None, json!({ "version": last.version, "problem": last.problem, "kept": last.kept }));
        place.keep_last(Some(&Last { told: true, ..last }));
    }
}

/// Where this program runs from. Asked for before anything is moved: the system names a program by where it was.
pub fn here(home: &Path) -> Option<Place> {
    Place::new(&std::env::current_exe().ok()?, home)
}

/// What a server that starts finds of a change of version, before it opens the database. Whoever still has that open
/// gets a minute to end.
pub async fn begins(place: &Place) -> Result<AtStart> {
    let asked = std::time::Instant::now();
    loop {
        match place.at_start(VERSION) {
            Err(Error::Busy(_)) if asked.elapsed() < Duration::from_secs(60) => tokio::time::sleep(Duration::from_millis(500)).await,
            found => return found,
        }
    }
}

/// Ends this server when it has not answered in time: a new version on trial that hangs. Whoever started it starts it
/// again, or the version before, and that gives the place back.
pub fn give_up_after(place: &Place, within_s: u64) {
    let place = place.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(within_s));
        // Not one that is about another version by now.
        if place.note().is_some_and(|n| n.to == VERSION && !n.back) {
            place.failed(&format!("It did not answer within {within_s} seconds."));
            tracing::error!("Version {VERSION} did not answer within {within_s} seconds: the version before comes back.");
            std::process::exit(1);
        }
    });
}

/// This version gave its place back: the one before goes on from here, with the same options. As this very process where
/// the system can do that, so that whoever started it still has it.
pub fn hand_over(place: &Place, args: &[String]) -> Result<()> {
    let program = place.program();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = std::process::Command::new(&program).args(args).exec();
        Err(Error::Other(format!("The version before is back in its place and could not be started, {}: start it with \"{}\" serve", of_a_file(&e), program.display())))
    }
    #[cfg(not(unix))]
    {
        watch::on_its_own(&program, args).spawn().map_err(|e| Error::Other(format!("The version before is back in its place and could not be started: {}.", of_a_file(&e))))?;
        Ok(())
    }
}

/// What went wrong, so that another sentence can follow it.
fn sentence(e: &Error) -> String {
    let said = e.to_string();
    if said.ends_with(['.', '!', '?']) { said } else { format!("{said}.") }
}

fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| url.to_string())
}

/// Unpacks a release's package into `into`, and gives back the one folder it holds, which must hold the program and
/// the window. Nothing is written outside `into`.
fn unpack(file: &Path, into: &Path, zip: bool) -> Result<PathBuf> {
    std::fs::create_dir_all(into)?;
    if zip {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(file)?).map_err(|e| Error::Invalid(refused::logged("The package is damaged.", &e)))?;
        archive.extract(into).map_err(|e| Error::Invalid(refused::logged("The package could not be unpacked. The disk may be full.", &e)))?;
    } else {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(file)?));
        for entry in archive.entries().map_err(|e| Error::Invalid(refused::logged("The package is damaged.", &e)))? {
            let mut entry = entry.map_err(|e| Error::Invalid(refused::logged("The package is damaged.", &e)))?;
            // Only files and folders, each inside `into` (unpack_in refuses a path that would leave it).
            if !matches!(entry.header().entry_type(), tar::EntryType::Regular | tar::EntryType::Directory) {
                continue;
            }
            entry.unpack_in(into).map_err(|e| Error::Invalid(refused::logged("The package could not be unpacked. The disk may be full.", &e)))?;
        }
    }
    let folders: Vec<PathBuf> = std::fs::read_dir(into)?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    let [inside] = folders.as_slice() else { return Err(Error::Invalid("The package does not hold one folder.".into())) };
    let program = if cfg!(windows) { "demido.exe" } else { "demido" };
    if !inside.join(program).is_file() || !inside.join("ui").join("index.html").is_file() {
        return Err(Error::Invalid("The package does not hold Demido's program and its window.".into()));
    }
    #[cfg(unix)]
    for name in ["demido", "demido-whatsapp"] {
        use std::os::unix::fs::PermissionsExt;
        let path = inside.join(name);
        if path.is_file() {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    // Put in place by moving them: what a power cut leaves then are these files, and not empty ones by their names.
    on_the_disk(inside)?;
    Ok(inside.clone())
}

fn on_the_disk(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            on_the_disk(&path)?;
        } else {
            // Windows flushes only a file that is open to be written.
            std::fs::OpenOptions::new().read(true).write(cfg!(windows)).open(&path)?.sync_all()?;
        }
    }
    crate::files::settle(&folder.join("all of it"));
    Ok(())
}

#[cfg(test)]
mod tests;
