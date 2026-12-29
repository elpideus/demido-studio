//! Demido updating itself (DECISIONS F21 to F23; research note 35): a server on its own, with no desktop app to do it.
//!
//! - **Where it looks:** the project's releases on GitHub, as the desktop app does (F10): the newest release's
//!   `latest.json` (Stable), or the newest of every release, pre-releases too, through GitHub's API (Beta). One small
//!   request, once a day while `updates.check` is on, and when the person asks.
//! - **What it installs:** the release's package for this system (the folder a server runs from: the program,
//!   WhatsApp's helper, the window's files), and only once it is checked: its signature against the public half of
//!   the project's key built into Demido (minisign, as Tauri signs the desktop app's), and the version written in
//!   that signature against the version announced, so that an older release cannot pass for a newer one.
//! - **How:** the new files are unpacked beside the old, then put in their place, the old kept in a folder of their
//!   own; anything that fails puts the old back. Then the server starts again as it was started: by the person's
//!   service manager when it started it (systemd, launchd), or by itself.
//! - **Who:** only a server running from such a folder. The desktop app's core is replaced with the app, by the app
//!   (F12); a build from the source is updated with git; a build made without the project's key cannot check what
//!   it would install, so it installs nothing.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::settings::Settings;
use crate::{Error, Result, VERSION};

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
/// Where the new files are unpacked, and where the old ones are kept, inside the folder Demido runs from.
const STAGED: &str = ".demido-update";
const BEFORE: &str = ".demido-before";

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

/// An install under way.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Installing {
    pub version: String,
    /// `downloading`, `checking`, `unpacking`, `replacing` or `restarting`.
    pub step: String,
    pub done: u64,
    pub total: u64,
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
    /// What went wrong the last time it asked or installed.
    pub problem: Option<String>,
    /// The version that was here before this one, kept in the folder until the next update.
    pub before: Option<String>,
    /// Whether a session is being answered now: an update waits for it.
    pub answering: bool,
}

#[derive(Default)]
struct State {
    checking: bool,
    checked_at: Option<i64>,
    offered: Option<Offer>,
    installing: Option<Installing>,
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
    /// It started itself: the new program is started, waiting for this one to stop.
    Itself,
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
    /// Where packages are downloaded to.
    downloads: PathBuf,
    state: Mutex<State>,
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
        Self { settings, events, http, key: key.filter(|k| !k.trim().is_empty()), releases, api, program, downloads: home.join("updates"), state: Mutex::default() }
    }

    /// The same, for a test: its program, its key and a stand-in of the releases.
    #[cfg(test)]
    pub(crate) fn for_a_test(mut self, program: PathBuf, key: &str, at: &str) -> Self {
        (self.program, self.key, self.releases, self.api) = (program, Some(key.to_string()), format!("{at}/releases"), format!("{at}/api/releases"));
        self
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
        if !folder.join("ui").join("index.html").is_file() {
            return ("desktop", Some("The desktop app updates Demido, with itself: from its tray.".into()));
        }
        // It can only replace what it may write.
        let probe = folder.join(format!(".demido-may-write-{}", std::process::id()));
        if std::fs::write(&probe, b"").is_err() {
            return ("itself", Some(format!("Demido cannot write in {}: update it the way it was put there.", folder.display())));
        }
        let _ = std::fs::remove_file(probe);
        ("itself", None)
    }

    /// The version kept from before the last update.
    fn before(&self) -> Option<String> {
        std::fs::read_to_string(self.folder()?.join(BEFORE).join("version")).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }

    pub fn now(&self) -> UpdatesNow {
        let (how, why_not) = self.how();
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
            problem: s.problem.clone(),
            before: self.before(),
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
        let got = asked.send().await.map_err(|e| format!("{} could not be reached ({e})", host(url)))?;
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
                s.problem = Some(format!("Could not look for updates: {why}."));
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

    /// Installs the version offered: downloaded, checked against the project's key and the version it was signed
    /// for, unpacked, and put in place of the files Demido runs from, the old ones kept. Nothing is replaced before
    /// the download is checked; a failure while replacing puts the old files back. The server is not started again
    /// here: `restart` does that.
    pub async fn install(&self) -> Result<String> {
        self.can_install()?;
        let offer = {
            let mut s = self.state();
            if s.installing.is_some() {
                return Err(Error::Invalid("An update is being installed already.".into()));
            }
            let offer = s.offered.clone().ok_or_else(|| Error::Invalid("No newer version is offered: look for one first.".into()))?;
            if offer.package.is_none() {
                return Err(Error::Invalid(format!("Version {} has no package for this system that Demido can install by itself. Its release page: {}", offer.version, offer.page)));
            }
            s.installing = Some(Installing { version: offer.version.clone(), step: "downloading".into(), done: 0, total: 0 });
            offer
        };
        let done = self.install_offer(&offer).await;
        let mut s = self.state();
        s.installing = None;
        match &done {
            Ok(()) => {
                s.offered = None;
                s.problem = None;
                let _ = self.events.append("updates.installed", None, json!({ "from": VERSION, "to": offer.version }));
            }
            Err(e) => {
                s.problem = Some(format!("Version {} was not installed: {e} Nothing was replaced.", offer.version));
                let _ = self.events.append("updates.install_failed", None, json!({ "version": offer.version, "problem": e.to_string() }));
            }
        }
        drop(s);
        self.events.tell("updates.changed", None, json!({}));
        done.map(|()| offer.version)
    }

    async fn install_offer(&self, offer: &Offer) -> Result<()> {
        let (url, signature) = offer.package.clone().expect("checked before");
        let folder = self.folder().ok_or_else(|| Error::Other("Demido cannot tell where it runs from.".into()))?.to_path_buf();
        std::fs::create_dir_all(&self.downloads)?;
        let file = self.downloads.join(url.rsplit('/').next().filter(|n| !n.is_empty() && !n.contains("..")).unwrap_or("package"));
        // Downloaded, a piece at a time, to a file.
        {
            use tokio::io::AsyncWriteExt;
            let mut got = self.http.get(&url).timeout(Duration::from_secs(60 * 60)).send().await.map_err(|e| Error::Net(format!("{} could not be reached ({e}).", host(&url))))?;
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
            while let Some(piece) = got.chunk().await.map_err(|e| Error::Net(format!("The download stopped ({e}).")))? {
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
        let inside = match unpacked {
            Ok(inside) => inside,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staged);
                return Err(e);
            }
        };
        self.step(&offer.version, "replacing", 0, 0);
        let program = self.program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "demido".into());
        let replaced = replace(&folder, &inside, &program);
        let _ = std::fs::remove_dir_all(&staged);
        replaced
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
        use base64::Engine as _;
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.decode(s.trim()).ok().and_then(|b| String::from_utf8(b).ok());
        let key = self.key.as_deref().ok_or_else(|| Error::Invalid("This build holds no release key.".into()))?;
        let key = b64(key).and_then(|k| minisign_verify::PublicKey::decode(&k).ok()).ok_or_else(|| Error::Invalid("The release key this build holds cannot be read.".into()))?;
        let sig = b64(signature).and_then(|s| minisign_verify::Signature::decode(&s).ok()).ok_or_else(|| Error::Invalid("The package's signature cannot be read.".into()))?;
        key.verify(package, &sig, true).map_err(|_| Error::Invalid("The package's signature does not match: it was not signed with the project's key, or it was changed after.".into()))?;
        let signed_for = sig.trusted_comment().split('\t').find_map(|p| p.strip_prefix("version:")).map(str::trim).unwrap_or_default();
        if signed_for != version {
            return Err(Error::Invalid(format!("The package was signed for version {} but announced as {version}.", if signed_for.is_empty() { "(none)" } else { signed_for })));
        }
        Ok(())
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

    /// Starts the server again, after an update or when asked (F30): the service manager is asked, or the program
    /// started, waiting for this one to stop (`serve --after-update`). `Ok(true)`: this server should stop now.
    pub fn restart(&self, args: &[String]) -> Result<bool> {
        match self.restart_plan() {
            Restart::Manager(command) => {
                std::process::Command::new(&command[0])
                    .args(&command[1..])
                    .stdin(std::process::Stdio::null())
                    .spawn()
                    .map_err(|e| Error::Other(format!("{} could not be asked to start Demido again ({e}).", command[0])))?;
                Ok(false)
            }
            Restart::Itself => {
                let mut again = std::process::Command::new(&self.program);
                again
                    .args(args.iter().filter(|a| *a != "--after-update"))
                    .arg("--after-update")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt;
                    again.process_group(0);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
                    again.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
                }
                again.spawn().map_err(|e| Error::Other(format!("Demido could not be started again ({e}).")))?;
                Ok(true)
            }
        }
    }

    /// Whether this Demido would install an offered update by itself now: the person lets it, it can, one is
    /// offered with a package for this system, and nothing is being answered.
    pub fn would_install_by_itself(&self, busy: bool) -> bool {
        let now = self.now();
        now.auto && now.how == "itself" && now.why_not.is_none() && now.installing.is_none() && now.offered.as_ref().is_some_and(|o| o.installable) && !busy
    }

    /// Forgets the old files kept from before the last update, once the new version has started: called when the
    /// server starts. They stay one start, so that a version that does not start leaves the old one to go back to.
    pub fn tidy(&self) {
        if let Some(folder) = self.folder() {
            let _ = std::fs::remove_dir_all(folder.join(STAGED));
        }
        let _ = std::fs::remove_dir_all(&self.downloads);
    }
}

fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| url.to_string())
}

/// Unpacks a release's package into `into`, and gives back the one folder it holds, which must hold the program and
/// the window. Nothing is written outside `into`.
fn unpack(file: &Path, into: &Path, zip: bool) -> Result<PathBuf> {
    std::fs::create_dir_all(into)?;
    if zip {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(file)?).map_err(|e| Error::Invalid(format!("The package is not a zip archive ({e}).")))?;
        archive.extract(into).map_err(|e| Error::Invalid(format!("The package could not be unpacked ({e}).")))?;
    } else {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(file)?));
        for entry in archive.entries().map_err(|e| Error::Invalid(format!("The package could not be read ({e}).")))? {
            let mut entry = entry.map_err(|e| Error::Invalid(format!("The package could not be read ({e}).")))?;
            // Only files and folders, each inside `into` (unpack_in refuses a path that would leave it).
            if !matches!(entry.header().entry_type(), tar::EntryType::Regular | tar::EntryType::Directory) {
                continue;
            }
            entry.unpack_in(into).map_err(|e| Error::Invalid(format!("The package could not be unpacked ({e}).")))?;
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
    Ok(inside.clone())
}

/// Puts the new files in place of the old: each old one moved into a folder of its own (`.demido-before`), then the
/// new one moved in. A failure puts back what was moved. The program running now can be moved on every system: it
/// goes on running from its new name until it stops.
fn replace(folder: &Path, new: &Path, program: &str) -> Result<()> {
    let before = folder.join(BEFORE);
    let _ = std::fs::remove_dir_all(&before);
    std::fs::create_dir_all(&before)?;
    std::fs::write(before.join("version"), VERSION)?;
    let helper = if cfg!(windows) { "demido-whatsapp.exe" } else { "demido-whatsapp" };
    let names: Vec<&str> = [program, helper, "ui", "README.txt", "LICENSE.txt"].into_iter().filter(|n| new.join(n).exists()).collect();
    let mut moved_out: Vec<&str> = Vec::new();
    let mut moved_in: Vec<&str> = Vec::new();
    let undo = |moved_out: &[&str], moved_in: &[&str]| {
        for n in moved_in {
            let _ = std::fs::rename(folder.join(n), new.join(n));
        }
        for n in moved_out {
            let _ = std::fs::rename(before.join(n), folder.join(n));
        }
    };
    for n in &names {
        if folder.join(n).exists() {
            if let Err(e) = std::fs::rename(folder.join(n), before.join(n)) {
                undo(&moved_out, &moved_in);
                return Err(Error::Other(format!("{n} could not be moved aside ({e}).")));
            }
            moved_out.push(n);
        }
        if let Err(e) = std::fs::rename(new.join(n), folder.join(n)) {
            undo(&moved_out, &moved_in);
            return Err(Error::Other(format!("The new {n} could not be put in place ({e}).")));
        }
        moved_in.push(n);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
