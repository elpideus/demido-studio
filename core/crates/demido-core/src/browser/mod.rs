//! The browser a model drives (DECISIONS Z, research note 31).
//!
//! Demido's own copy of Chrome for Testing's headless shell (`copy`), driven through a pipe (`cdp`), with
//! everything it loads going through Demido's own proxy (`proxy`), which lets through only the public
//! internet. Its profile is empty of anything of the person's; each session that browses has a context of its
//! own, with its own cookies, and one page.
//!
//! What a model is given of a page: its text after its scripts ran, chosen as `read_page` chooses it, and a
//! numbered list of what can be pressed or filled (`look.js`, run in a world of Demido's own, apart from the
//! page's scripts). A picture of the page is taken for the person, never given to the model.
//!
//! When a use asks the person is decided where every tool's is (`permissions`): opening an address as
//! `read_page` does; pressing only at Cautious; typing the model's own words at Balanced (Z7). A password
//! field is never typed in.
//!
//! The person uses the same browser from the window (`live`, DECISIONS Z12 to Z16): a session's place has
//! tabs; the window sees the active one as it changes, and its clicks, keys and addresses go to it. The model's
//! tools act on the active tab too.
//!
//! One browser for every session (DECISIONS Z20, Z21; research note 47): the person's sets of sign-ins
//! (`profiles`) are each a profile folder of their own, kept between restarts, run as a headless shell of its own
//! while something uses it; Private is the empty profile with a context of its own for each session, as before.
//! Each session's tabs are in the profile it uses, and the person's own tabs are a place too (`person:` and a
//! profile), listed with every session's in the Browser window.
//!
//! The page of a server a model started is never in a context with other pages, whatever profile the session uses: it
//! has one of its own, which reaches the servers of its session and nothing else until the person says yes (`served`,
//! T34). A tab stays in its context for as long as it is open, so an address of the other kind opens in another tab.

pub mod bookmark_file;
pub mod boxes;
pub mod cdp;
pub mod copy;
mod follow;
pub mod icons;
pub mod journal;
pub mod kept;
pub mod live;
mod loading;
pub mod paper;
pub mod profiles;
pub mod proxy;
pub mod served;
pub mod site;
mod sound;
mod tabs;
pub mod turns;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::web::{Web, guard};

pub use journal::Download;
pub use loading::Failed;

/// The script that numbers what can be pressed or filled, and gives back the page's HTML.
const LOOK: &str = include_str!("look.js");
/// A page left alone this long is closed, and the browser with the last one.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// How often what is kept for the person is looked through for what is too old.
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a page may take to load before it is read as it is.
const LOADING_TAKES_AT_MOST: Duration = Duration::from_secs(20);
/// How long a check a page's own scripts run first (Cloudflare's "Just a moment", Anubis's) is waited for (N24).
const A_CHECK_TAKES_AT_MOST: Duration = Duration::from_secs(15);
/// Whether the page is such a check now, read in the page as it is.
const ON_A_CHECK: &str = "(() => { const t = (document.title || '').toLowerCase(); return t.startsWith('just a moment') || !!document.querySelector('#anubis_version, #sec-if-cpt-container, script[src*=\"/cdn-cgi/challenge-platform/\"]'); })()";
/// The pictures kept for each session.
const PICTURES_KEPT: usize = 50;
/// How long a model's script may run before it is given up on.
const A_SCRIPT_TAKES_AT_MOST: Duration = Duration::from_secs(15);
/// What a model is given of what its script gave back, at most.
const SCRIPT_GIVES_AT_MOST: usize = 4000;
/// The largest file the person may give a page.
pub const UPLOAD_AT_MOST: usize = 512 * 1024 * 1024;
/// A browser's zoom levels, as Chrome's go.
const ZOOMS: [f64; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];
/// How an object a model's script gave is written out, in the page: as JSON, a part of the page as its HTML.
const WRITTEN: &str = r#"function () {
  const part = (v) => (v.outerHTML || v.textContent || String(v)).slice(0, 2000);
  try {
    if (this instanceof Node) return part(this);
    const seen = new WeakSet();
    const s = JSON.stringify(this, (k, v) => {
      if (v instanceof Node) return part(v);
      if (typeof v === 'object' && v !== null) { if (seen.has(v)) return '(seen above)'; seen.add(v); }
      return v;
    });
    return s === undefined ? String(this) : s;
  } catch (e) { return String(this); }
}"#;
/// What a model is told when its session has no page open.
const NO_PAGE: &str = "no page is open in this session: open one first";
/// The place of a page that is only read (`read_page`'s fallback) begins with this: no session's. Each reading has a
/// place of its own, so that two at once never read, or close, each other's page.
const ONLY_READING: &str = "(reading)";
/// How many pages are only read at once: each takes the memory of a page.
const READS_AT_ONCE: usize = 4;
/// How long a page is waited for that only has to be laid out again: one whose site has not answered yet does it then.
const LAID_OUT_WITHIN: Duration = Duration::from_secs(1);
/// The browser of the person's own tabs in Private, among those that run.
const YOUR_PRIVATE: &str = "private-yours";
/// The person's own tabs are a place too: `person:` and the profile they are in (DECISIONS Z21).
pub const PERSON: &str = "person:";
/// The size of the page as a person's window would be.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
/// The name of Demido's own world on each page, apart from the page's scripts: what it reads and keeps there, no
/// script of the page's can see.
const WORLD: &str = "demido";

/// How a tab's page is laid out and drawn: at the size it is shown, drawn larger or smaller as a browser's zoom
/// does (Z23): laid out as on a screen that much smaller, each of its pixels drawn that much larger.
fn metrics(size: (u32, u32), zoom: f64) -> Value {
    let (width, height) = laid_out(size, zoom);
    json!({ "width": width, "height": height, "deviceScaleFactor": zoom.clamp(0.25, 5.0), "mobile": false })
}

/// How wide and high a page is laid out, in its own measure, where it is shown at a size and drawn larger or smaller.
fn laid_out(size: (u32, u32), zoom: f64) -> (u32, u32) {
    let of = |n: u32| (f64::from(n) / zoom.clamp(0.25, 5.0)).round() as u32;
    (of(size.0), of(size.1))
}

/// Whether a page asks to sign in (Z19): a password box on it, or a box to fill on a page whose address is a sign-in
/// page's (`accounts.google.com/v3/signin/identifier`, `example.com/login`), which asks for a name before the password.
fn asks_to_sign_in(address: &str, items: &[Item]) -> bool {
    if items.iter().any(|i| i.password) {
        return true;
    }
    let Ok(url) = Url::parse(address) else { return false };
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let host_signs_in = ["accounts.", "login.", "signin.", "auth.", "sso."].iter().any(|p| host.starts_with(p));
    let path_signs_in = url
        .path()
        .to_ascii_lowercase()
        .split('/')
        .any(|part| matches!(part, "auth" | "sso" | "oauth") || ["login", "log-in", "logon", "signin", "sign-in", "sign_in", "servicelogin"].iter().any(|w| part.starts_with(w)));
    (host_signs_in || path_signs_in) && items.iter().any(|i| i.kind == "field")
}

/// One thing on a page that can be pressed or filled, as the model is shown it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Item {
    pub n: u32,
    /// `link`, `button`, `field`, `checkbox`, `radio` or `choice`.
    pub kind: String,
    /// Its words: its label, its text, what it says inside.
    pub words: String,
    #[serde(default)]
    pub href: Option<String>,
    /// A password field: never typed in (Z7).
    #[serde(default)]
    pub password: bool,
    /// The one text field of its form: typing in it sends the form, as Enter would.
    #[serde(default)]
    pub alone: bool,
    /// What a choice offers.
    #[serde(default)]
    pub choices: Vec<String>,
}

/// What the model was given of a page, and the picture taken for the person.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub address: String,
    pub title: String,
    /// The text and the numbered list, as the model is given them.
    pub gave: String,
    /// The picture's name, in the session's pictures.
    pub picture: Option<String>,
}

/// The browser as the window shows it.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = BrowserStatus)]
pub struct Status {
    /// Whether it is offered on this system at all.
    pub offered: bool,
    pub kept: Option<copy::Kept>,
    pub downloading: Option<copy::Downloading>,
    pub running: bool,
    /// The pages open now, by session.
    pub pages: Vec<OpenPage>,
    /// What its proxy let through and refused since it started.
    pub through: u64,
    pub refused: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct OpenPage {
    pub session: String,
    /// The set of sign-ins it is in, or `private`.
    pub profile: String,
    pub address: String,
    pub title: String,
    pub picture: Option<String>,
    /// Milliseconds since it was last used.
    pub idle_ms: u64,
}

/// One tab of a session's place.
struct Tab {
    /// The browser's own name for the page (its target).
    target: String,
    /// The browser's own name for the page's session (the protocol's).
    session: String,
    items: Vec<Item>,
    address: String,
    title: String,
    picture: Option<String>,
    /// The session whose servers' pages it is for (T34); no other page loads in it, and theirs load in no other.
    of_servers: Option<String>,
    /// How large its page is drawn, as a browser's zoom: 1 is as the site made it (Z23). Each site has its own (Z32).
    zoom: f64,
    /// The site its page is of, whose size and picture it has, and the picture's name (Z30).
    site: String,
    icon: Option<String>,
    /// It stands before the others, and stays when they are closed together.
    pinned: bool,
    /// Where it was before Demido was started again: it goes there once it is looked at.
    waiting: Option<Url>,
    /// The page the person was last counted to be on in it, and one they may be on now (Z29).
    counted: String,
    counting: String,
}

impl Tab {
    fn empty(target: &str, session: &str, of_servers: Option<String>) -> Tab {
        Tab {
            target: target.to_string(),
            session: session.to_string(),
            items: Vec::new(),
            address: String::new(),
            title: String::new(),
            picture: None,
            of_servers,
            zoom: 1.0,
            site: String::new(),
            icon: None,
            pinned: false,
            waiting: None,
            counted: String::new(),
            counting: String::new(),
        }
    }
}

/// The context the pages of a session's servers are in, and the proxy all they load goes through.
struct Served {
    context: String,
    proxy: proxy::Proxy,
}

/// A place in a browser: a session's tabs, or the person's own; in Private a context of its own (its cookies), in a
/// set of sign-ins none (the profile's own, where they are); and which tab is in front.
struct Place {
    context: Option<String>,
    /// Beside it, a context for the pages of each session's servers opened here (T34).
    served: HashMap<String, Served>,
    tabs: Vec<Tab>,
    active: usize,
    used: Instant,
    /// The size its pages are laid out at: the window's view of them, or a person's window's.
    size: (u32, u32),
    /// How large each site is drawn here, in Private and for a session: gone with the place (Z32).
    zooms: HashMap<String, f64>,
}

impl Place {
    fn front(&mut self) -> Option<&mut Tab> {
        let at = self.active.min(self.tabs.len().saturating_sub(1));
        self.tabs.get_mut(at)
    }
}

/// The name, the client hints and the languages an ordinary Chrome of the browser's version sends on this
/// system (the owner's decision, DECISIONS Z18): what the headless shell would say of itself, with nothing that
/// says it is headless or that a program drives it.
#[derive(Clone, Debug)]
pub(crate) struct Ordinary {
    pub(crate) agent: String,
    platform: &'static str,
    navigator_platform: &'static str,
    brands: Vec<(String, String)>,
    full: Vec<(String, String)>,
    pub(crate) languages: String,
}

/// Why a browser that ended as soon as it was started cannot run on this computer, where that is something a person can put
/// right: a library of the system's is missing, or the system lets only programs it knows make the walls a browser needs.
async fn cannot_run(program: &std::path::Path) -> Option<String> {
    let asked = tokio::process::Command::new(program).arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let said = tokio::time::timeout(std::time::Duration::from_secs(10), asked).await.ok().and_then(Result::ok);
    if let Some(library) = said.as_ref().and_then(|out| missing_library(&String::from_utf8_lossy(&out.stderr)).map(str::to_string)) {
        return Some(format!(
            "the browser cannot start: this computer has no {library}. A Chrome needs some libraries that a system without a desktop leaves out; docs/INSTALL.md has the line that installs them"
        ));
    }
    #[cfg(target_os = "linux")]
    if crate::sandbox::known::asks_for_a_profile() {
        return Some(format!("the browser cannot start: it keeps pages in a sandbox, and this system lets only programs it knows make one. {}", crate::sandbox::known::how_to_allow()));
    }
    None
}

/// The library Linux says it did not find, as it says it of the first one missing.
fn missing_library(said: &str) -> Option<&str> {
    let (library, _) = said.split_once("error while loading shared libraries: ")?.1.split_once(": ")?;
    (!library.is_empty() && !library.contains(char::is_whitespace)).then_some(library)
}

impl Ordinary {
    /// For a version of the browser (`158.0.8127.88`).
    pub(crate) fn of(full: &str) -> Ordinary {
        let full = full.to_string();
        let major: usize = full.split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
        // Chrome's name is reduced: the system frozen to one string for each, the major version and zeros.
        let (system, platform, navigator_platform) = if cfg!(windows) {
            ("Windows NT 10.0; Win64; x64", "Windows", "Win32")
        } else if cfg!(target_os = "macos") {
            ("Macintosh; Intel Mac OS X 10_15_7", "macOS", "MacIntel")
        } else {
            ("X11; Linux x86_64", "Linux", "Linux x86_64")
        };
        let agent = format!("Mozilla/5.0 ({system}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36");
        let (grease, grease_version) = Self::grease(major);
        let named = |v: &str| {
            vec![
                (grease.clone(), if v == "full" { format!("{grease_version}.0.0.0") } else { grease_version.to_string() }),
                ("Chromium".to_string(), if v == "full" { full.clone() } else { major.to_string() }),
                ("Google Chrome".to_string(), if v == "full" { full.clone() } else { major.to_string() }),
            ]
        };
        Ordinary { agent, platform, navigator_platform, brands: Self::shuffled(named("major"), major), full: Self::shuffled(named("full"), major), languages: languages() }
    }

    /// The version a browser program says it is (`--version`: "Google Chrome for Testing 158.0.8127.88").
    async fn version_of(program: &std::path::Path) -> Option<String> {
        let run = tokio::process::Command::new(program).arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true).output();
        let out = tokio::time::timeout(std::time::Duration::from_secs(10), run).await.ok()?.ok()?;
        let said = String::from_utf8_lossy(&out.stdout);
        said.split_whitespace().last().filter(|v| v.split('.').count() == 4 && v.chars().all(|c| c.is_ascii_digit() || c == '.')).map(str::to_string)
    }

    /// The made-up brand Chrome puts among its own, so that sites do not match brand lists exactly; chosen from
    /// the major version as Chromium chooses it (measured: Chromium 158 says `Not.A/Brand`, version 24).
    fn grease(major: usize) -> (String, &'static str) {
        const CHARS: [&str; 11] = [" ", "(", ":", "-", ".", "/", ")", ";", "=", "?", "_"];
        const VERSIONS: [&str; 3] = ["8", "99", "24"];
        (format!("Not{}A{}Brand", CHARS[major % 11], CHARS[(major + 1) % 11]), VERSIONS[major % 3])
    }

    /// The made-up brand, Chromium and the product, in the order Chromium gives them for the major version.
    fn shuffled(brands: Vec<(String, String)>, major: usize) -> Vec<(String, String)> {
        const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
        let order = ORDERS[major % 6];
        let mut out = brands.clone();
        for (i, brand) in brands.into_iter().enumerate() {
            out[order[i]] = brand;
        }
        out
    }

    /// What `Emulation.setUserAgentOverride` is given for a page.
    pub(crate) fn override_params(&self) -> Value {
        let list = |l: &[(String, String)]| l.iter().map(|(b, v)| json!({ "brand": b, "version": v })).collect::<Vec<_>>();
        let architecture = match std::env::consts::ARCH {
            "aarch64" | "arm" => "arm",
            _ => "x86",
        };
        json!({
            "userAgent": self.agent,
            "acceptLanguage": self.languages,
            "platform": self.navigator_platform,
            "userAgentMetadata": {
                "brands": list(&self.brands),
                "fullVersionList": list(&self.full),
                "platform": self.platform,
                "platformVersion": "",
                "architecture": architecture,
                "model": "",
                "mobile": false,
                "bitness": "64",
                "wow64": false,
            },
        })
    }
}

/// The person's languages as a browser sends them in `Accept-Language` (`it-IT,it;q=0.9`): for a page Demido reads
/// as Safari does (N24).
pub(crate) fn accept_language() -> String {
    accept_language_of(&languages())
}

/// Languages as `Accept-Language` gives them: the first as it is, each next one a tenth less wanted.
fn accept_language_of(languages: &str) -> String {
    languages.split(',').enumerate().map(|(i, l)| if i == 0 { l.to_string() } else { format!("{l};q={:.1}", (10usize.saturating_sub(i)).max(1) as f64 / 10.0) }).collect::<Vec<_>>().join(",")
}

/// The person's languages, as their system names them (`LC_ALL`, `LC_MESSAGES`, `LANG`), for the
/// `Accept-Language` a browser sends: `en_US.UTF-8` is `en-US,en`. English when the system names none.
fn languages() -> String {
    languages_of(["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C.")).as_deref())
}

fn languages_of(named: Option<&str>) -> String {
    let tag = named.and_then(|v| v.split(['.', '@']).next()).map(|t| t.replace('_', "-")).filter(|t| t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    match tag {
        Some(t) => match t.split_once('-') {
            Some((language, _)) => format!("{t},{language}"),
            None => t,
        },
        None => "en-US,en".to_string(),
    }
}

/// A tab to act on. What is done with it takes as long as its page does, so it is done with the lock on every browser
/// (`Browser::running`) let go: that one is held only to find a tab, and to keep what was read of it.
struct Page {
    cdp: Arc<cdp::Cdp>,
    record: Arc<journal::Record>,
    /// The browser's own name for the page's session.
    id: String,
    of_servers: bool,
}

impl Page {
    /// Sends it to an address, and waits until the site answered. What came of it, its tab says too.
    async fn go(&self, url: &Url) -> Result<(), String> {
        self.record.tell(&self.id, |j| j.loading.sends(url.as_str()));
        let went = match self.cdp.call("Page.navigate", json!({ "url": url.as_str() }), Some(&self.id)).await {
            Ok(went) => went,
            // It goes on loading all the same.
            Err(why) if why.ends_with("in time") => return Err("the site did not answer in time".into()),
            Err(why) => {
                self.record.tell(&self.id, |j| j.loading.did_not_go(url.as_str(), &why));
                return Err(why);
            }
        };
        match went.get("errorText").and_then(Value::as_str).filter(|e| !e.is_empty()) {
            Some(error) => {
                // A tab that is closed breaks off what it loads first, and says so before it says that it is gone.
                if error.contains("ERR_ABORTED")
                    && let Err(why) = self.cdp.call("Page.getFrameTree", json!({}), Some(&self.id)).await
                    && why == cdp::TAB_CLOSED
                {
                    return Err(why);
                }
                let why = why_not_loaded(error, self.of_servers);
                self.record.tell(&self.id, |j| {
                    // Stopped, sent elsewhere meanwhile, or a file: nothing went wrong, and the page before is still there.
                    if loading::is_given_up(error) { j.loading.not_begun(url.as_str()) } else { j.loading.did_not_go(url.as_str(), &why) }
                });
                Err(why)
            }
            None => {
                // A part of the page that is there: no other is asked for.
                if went.get("loaderId").is_none() {
                    self.record.tell(&self.id, |j| j.loading.not_begun(url.as_str()));
                }
                Ok(())
            }
        }
    }
}

/// A tab on its way to an address the person gave.
struct Going {
    page: Page,
    url: Url,
}

impl Going {
    /// Goes there, with nobody waiting for it: the tab itself says what came of it.
    fn on_its_own(self) {
        // What the page before asked for is over, and so is what the person did not want to be asked by it (Z31).
        self.page.record.tell(&self.page.id, |j| {
            j.loading.sends(self.url.as_str());
            j.boxes.person_went();
        });
        tokio::spawn(async move { self.page.go(&self.url).await });
    }
}

struct Running {
    cdp: Arc<cdp::Cdp>,
    proxy: proxy::Proxy,
    agent: Ordinary,
    places: HashMap<String, Place>,
    /// What its tabs do, heard as it happens, and whose each is (Z22, Z23).
    record: Arc<journal::Record>,
}

/// A tab, as the window lists it.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct TabFacts {
    pub id: String,
    pub address: String,
    pub title: String,
    /// It loads now (Z28).
    pub loading: bool,
    /// Where the person sent it, for as long as it is on its way there.
    pub to: Option<String>,
    /// Its page did not open.
    pub failed: Option<Failed>,
    /// Its site's own picture, by its name (`/browser/icons/{icon}`).
    pub icon: Option<String>,
    pub pinned: bool,
    /// It loads once it is looked at: it was open before Demido was started again.
    pub waiting: bool,
    /// Its page has a box open that waits for an answer (Z31).
    pub asks: bool,
    /// Something in it plays that can be heard, or could be if there were sound here (Z34).
    pub plays: bool,
    /// The person muted it.
    pub muted: bool,
}

/// A place's tabs, as the Browser window lists them (DECISIONS Z21): whose they are (a session's id, or `person:`
/// and a profile for the person's own), the profile they are in, and which is in front.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = TabGroup)]
pub struct Group {
    pub owner: String,
    pub profile: String,
    pub tabs: Vec<TabFacts>,
    pub front: Option<String>,
}

pub struct Browser {
    /// Itself, for what goes on beside whoever asked for it (`follow`).
    me: Weak<Browser>,
    copy: copy::Copy,
    web: Arc<Web>,
    events: Arc<EventLog>,
    pictures: PathBuf,
    /// A browser for each profile in use (Private's, and each set of sign-ins'), by the profile's id. Every tab of every
    /// session, and the person's, waits for this one lock: it is never held while a page loads, runs or is read (`Page`).
    running: tokio::sync::Mutex<HashMap<String, Option<Running>>>,
    /// Readings of pages under way (`read`), and the number the next one's place is named by.
    reading: tokio::sync::Semaphore,
    readings: AtomicU64,
    /// The person's sets of sign-ins (Z20), and the setting that names the one new sessions use. Without them (a
    /// test), every place is Private.
    profiles: Option<Arc<profiles::Profiles>>,
    settings: Option<Arc<crate::settings::Settings>>,
    /// Addresses on this computer that count as the public internet. Only a test fills this.
    stand_ins: Vec<String>,
    /// The addresses of servers models started (DECISIONS T34): open while their server runs; and what their pages may
    /// load besides.
    servers: crate::servers::Open,
    beyond: served::Beyond,
    /// A program to run in place of the downloaded copy: a test's, or a development build's
    /// (`DEMIDO_DEV_BROWSER`).
    program: Option<PathBuf>,
    /// What pages downloaded (Z23), kept until the person saves or forgets each, or Demido restarts; and where.
    downloads: Arc<std::sync::Mutex<Vec<Download>>>,
    downloads_dir: PathBuf,
    /// The files the person gave pages to upload, for as long as the tab that has them is open.
    uploads_dir: PathBuf,
    /// Who has each place's browser now: the model, or the person (Z23).
    turns: turns::Turns,
    /// What is kept for the person (Z29, Z30): bookmarks, the pages they were on, and what goes with their sites.
    kept: Option<Arc<kept::Kept>>,
    icons: icons::Seen,
    /// When what is kept was last looked through for what is too old.
    swept: std::sync::Mutex<Option<Instant>>,
    /// Which places are looked at, and from where (Z34).
    looking: std::sync::Mutex<HashMap<String, sound::Looking>>,
    /// The places whose tabs changed, for the views of them.
    views: tokio::sync::broadcast::Sender<String>,
}

fn stopped(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) { Err("it was stopped".into()) } else { Ok(()) }
}

/// What the browser said when a page did not load, in words a model can pass on.
fn why_not_loaded(error: &str, of_servers: bool) -> String {
    if of_servers && (error.contains("TUNNEL") || error.contains("PROXY")) {
        "the server sent the browser on to an address that is not its own, and a server's page is not let there".into()
    } else if error.contains("TUNNEL") || error.contains("PROXY") || error.contains("NAME_NOT_RESOLVED") {
        format!("the page could not be opened: its address {} or could not be reached ({error})", guard::NOT_PUBLIC)
    } else if error.contains("TIMED_OUT") {
        "the site did not answer in time".into()
    } else {
        format!("the page could not be opened ({error})")
    }
}

/// The numbered list, as the model is given it.
fn listed(items: &[Item]) -> String {
    if items.is_empty() {
        return "Nothing on the page can be pressed or filled.".into();
    }
    let mut out = String::from("On the page, what can be pressed (press with its number) or filled (type_text with its number):\n");
    for item in items {
        let words = if item.words.is_empty() { "(no words)".to_string() } else { format!("\"{}\"", item.words) };
        out.push_str(&format!("{}. {} {words}", item.n, item.kind));
        if let Some(href) = &item.href {
            out.push_str(&format!(" → {href}"));
        }
        if item.password {
            out.push_str(" (a password: never typed in)");
        }
        if !item.choices.is_empty() {
            out.push_str(&format!(" (choices: {})", item.choices.join(", ")));
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Whether a place is the person's own tabs, rather than a session's.
pub fn is_person(owner: &str) -> bool {
    owner.starts_with(PERSON)
}

/// Whether a place is of a page that is only read.
fn is_reading(owner: &str) -> bool {
    owner.starts_with(ONLY_READING)
}

fn blank_address(address: &str) -> bool {
    address.is_empty() || address == "about:blank"
}

impl Browser {
    pub fn new(home: &std::path::Path, web: Arc<Web>, events: Arc<EventLog>) -> Self {
        #[allow(unused_mut)]
        let mut program = None;
        #[cfg(debug_assertions)]
        if let Ok(path) = std::env::var("DEMIDO_DEV_BROWSER") {
            program = Some(PathBuf::from(path));
        }
        // What was downloaded or given to upload before Demido last stopped is not kept.
        let (downloads_dir, uploads_dir) = (home.join("browser-downloads"), home.join("browser-uploads"));
        for dir in [&downloads_dir, &uploads_dir] {
            let _ = std::fs::remove_dir_all(dir);
        }
        Self {
            me: Weak::new(),
            copy: copy::Copy::new(home, events.clone()),
            web,
            events,
            pictures: home.join("browser-pictures"),
            running: tokio::sync::Mutex::new(HashMap::new()),
            reading: tokio::sync::Semaphore::new(READS_AT_ONCE),
            readings: AtomicU64::new(1),
            profiles: None,
            settings: None,
            stand_ins: Vec::new(),
            servers: crate::servers::Open::default(),
            beyond: served::Beyond::default(),
            program,
            downloads: Arc::default(),
            downloads_dir,
            uploads_dir,
            turns: turns::Turns::default(),
            kept: None,
            icons: icons::Seen::default(),
            swept: std::sync::Mutex::default(),
            looking: std::sync::Mutex::default(),
            views: tokio::sync::broadcast::channel(256).0,
        }
    }

    /// To be used from everywhere. From here on it goes after what happens in its tabs by itself.
    pub fn shared(mut self) -> Arc<Self> {
        Arc::new_cyclic(|me| {
            self.me = me.clone();
            self
        })
    }

    /// The same, with the person's sets of sign-ins (Z20): each session's browser in the one it uses.
    pub fn with_profiles(mut self, db: Arc<crate::db::Db>, settings: Arc<crate::settings::Settings>) -> Self {
        self.profiles = Some(Arc::new(profiles::Profiles::new(db.clone(), self.copy.profiles_dir())));
        self.kept = Some(Arc::new(kept::Kept::new(db, self.events.clone())));
        self.settings = Some(settings);
        self
    }

    pub fn profiles(&self) -> Option<&Arc<profiles::Profiles>> {
        self.profiles.as_ref()
    }

    pub fn kept(&self) -> Option<&Arc<kept::Kept>> {
        self.kept.as_ref()
    }

    /// The same, with a program of the test's and a stand-in site that counts as public. For tests.
    #[cfg(test)]
    pub(crate) fn for_a_test(mut self, program: PathBuf, stand_ins: Vec<String>) -> Self {
        (self.program, self.stand_ins) = (Some(program), stand_ins);
        self
    }

    pub fn copy(&self) -> &copy::Copy {
        &self.copy
    }

    /// The program that is run: the downloaded copy, or a test's.
    fn program(&self) -> Option<PathBuf> {
        self.program.clone().or_else(|| self.copy.kept().map(|k| PathBuf::from(k.path)))
    }

    /// Whether the browser can be used here: offered on this system, and downloaded.
    pub fn ready(&self) -> bool {
        self.program().is_some()
    }

    /// The profile new sessions use, as Settings names it.
    fn default_profile(&self) -> String {
        self.settings.as_ref().and_then(|s| s.value::<String>("browser.profile").ok()).filter(|p| !p.trim().is_empty()).unwrap_or_else(|| profiles::MINE.to_string())
    }

    /// The browser a place is in, by its name in `running`: that of its set of sign-ins. The person's own Private has one
    /// apart from the sessions', so that nothing a model does is in the same browser as they are.
    fn runs_in(&self, owner: &str) -> String {
        if follow::is_private(owner) { YOUR_PRIVATE.into() } else { self.profile_of(owner) }
    }

    /// The set of sign-ins of a browser in `running`.
    fn profile_in(key: &str) -> String {
        if key == YOUR_PRIVATE { profiles::PRIVATE.into() } else { key.to_string() }
    }

    /// The profile a place is in: Private for a page only read; the person's own tabs in the profile they are of; a
    /// session's in the one it uses.
    pub fn profile_of(&self, owner: &str) -> String {
        if is_reading(owner) {
            return profiles::PRIVATE.into();
        }
        if let Some(p) = owner.strip_prefix(PERSON) {
            return p.to_string();
        }
        match &self.profiles {
            Some(p) => p.of(owner, &self.default_profile()),
            None => profiles::PRIVATE.into(),
        }
    }

    pub async fn status(&self) -> Status {
        let all = self.running.lock().await;
        let mut pages = Vec::new();
        let (mut through, mut refused, mut running) = (0, 0, false);
        for (profile, r) in all.iter() {
            let Some(r) = r else { continue };
            running |= r.cdp.running();
            for proxy in std::iter::once(&r.proxy).chain(r.places.values().flat_map(|p| p.served.values().map(|s| &s.proxy))) {
                through += proxy.counts.through.load(Ordering::Relaxed);
                refused += proxy.counts.refused.load(Ordering::Relaxed);
            }
            for (s, p) in r.places.iter().filter(|(s, _)| !is_reading(s)) {
                if let Some(t) = p.tabs.get(p.active.min(p.tabs.len().saturating_sub(1))) {
                    pages.push(OpenPage {
                        session: s.clone(),
                        profile: Self::profile_in(profile),
                        address: t.address.clone(),
                        title: t.title.clone(),
                        picture: t.picture.clone(),
                        idle_ms: p.used.elapsed().as_millis() as u64,
                    });
                }
            }
        }
        Status { offered: copy::platform().is_some(), kept: self.copy.kept(), downloading: self.copy.downloading(), running, pages, through, refused }
    }

    /// Starts a profile's browser if it is not running: Private's on its empty profile, a set of sign-ins' on its
    /// own folder, where its cookies and storage are kept between restarts (measured, research note 47).
    async fn start(&self, running: &mut Option<Running>, key: &str) -> Result<(), String> {
        if running.as_ref().is_some_and(|r| r.cdp.running()) {
            return Ok(());
        }
        *running = None;
        let program = self.program().ok_or("Demido's browser is not downloaded. It can be downloaded on the Browser screen (about 130 MB), or with: demido browser install")?;
        let proxy = proxy::Proxy::start(self.stand_ins.clone(), proxy::Goes::Public).await.map_err(|e| format!("the browser's proxy could not start ({e})"))?;
        let profile = match (&self.profiles, key) {
            (_, YOUR_PRIVATE) => self.copy.profile().with_file_name("profile-yours"),
            (Some(p), k) if k != profiles::PRIVATE => p.folder(k),
            _ => self.copy.profile(),
        };
        std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
        // The name an ordinary Chrome of this version sends, for everything the browser asks for itself (a
        // service worker's script and requests too); a page's client hints are set as it is opened (Z18).
        let ordinary = Ordinary::version_of(&program).await.map(|v| Ordinary::of(&v));
        let mut args: Vec<String> = [
            "--remote-debugging-pipe".to_string(),
            "--no-first-run".into(),
            "--no-default-browser-check".into(),
            format!("--user-data-dir={}", profile.display()),
            // Everything through Demido's proxy, this computer's own addresses too; the browser looks no name up.
            format!("--proxy-server=http://127.0.0.1:{}", proxy.port),
            "--proxy-bypass-list=<-loopback>".into(),
            // The proxy is reached by its number, which the rule would otherwise map to nothing too.
            "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1".into(),
            // WebRTC: no UDP, and TCP only through the proxy (measured, research note 31).
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
            // Nothing of its own sent to Google, nothing kept that a person would have.
            "--disable-background-networking".into(),
            "--disable-component-update".into(),
            "--disable-sync".into(),
            "--disable-extensions".into(),
            "--disable-default-apps".into(),
            "--disable-domain-reliability".into(),
            "--no-pings".into(),
            "--password-store=basic".into(),
            "--use-mock-keychain".into(),
            "--disable-features=Translate,OptimizationHints,MediaRouter,AutofillServerCommunication,InterestFeedContentSuggestions".into(),
            format!("--window-size={WIDTH},{HEIGHT}"),
            "--hide-scrollbars".into(),
            // Pages are not told a program drives it: `navigator.webdriver` is false, as in an ordinary Chrome (Z18).
            "--disable-blink-features=AutomationControlled".into(),
        ]
        .into();
        if let Some(o) = &ordinary {
            args.push(format!("--user-agent={}", o.agent));
        }
        // Heard only where the person alone is, on this computer (Z34).
        let loud = self.starts_with_sound(key);
        if !loud {
            args.push("--mute-audio".into());
        }
        args.push("about:blank".into());
        let cdp = cdp::Cdp::start(&program, &args).map_err(|e| format!("the browser could not start ({e})"))?;
        let version = match cdp.call("Browser.getVersion", json!({}), None).await {
            Ok(version) => version,
            Err(why) if why == cdp::STOPPED => return Err(cannot_run(&program).await.unwrap_or_else(|| "the browser ended as soon as it was started".into())),
            Err(why) => return Err(why),
        };
        // What an ordinary Chrome of this version says and sends here (the owner's decision, Z18).
        let agent = ordinary.unwrap_or_else(|| Ordinary::of(version.get("product").and_then(Value::as_str).and_then(|p| p.split('/').nth(1)).unwrap_or("0.0.0.0")));
        let _ = self.events.append("browser.started", None, json!({ "product": version.get("product"), "profile": Self::profile_in(key) }));
        // News of every tab: its address and title as they change, and the tabs a page opens itself.
        let _ = cdp.call("Target.setDiscoverTargets", json!({ "discover": true }), None).await;
        // The tab a browser opens by itself on a profile of its own is not a place's: closed.
        if let Ok(targets) = cdp.call("Target.getTargets", json!({}), None).await {
            for t in targets.get("targetInfos").and_then(Value::as_array).into_iter().flatten() {
                if t.get("type").and_then(Value::as_str) == Some("page") {
                    let _ = cdp.call("Target.closeTarget", json!({ "targetId": t.get("targetId") }), None).await;
                }
            }
        }
        // What its tabs do, heard from now on; and what they download, into Demido's own folder (Z22, Z23).
        let record = Arc::new(journal::Record::of_one(loud));
        tokio::spawn(journal::hear(cdp.listen(), record.clone(), self.downloads.clone(), self.events.clone(), Arc::downgrade(&cdp)));
        tokio::spawn(Self::follow(self.me.clone(), key.to_string(), Arc::downgrade(&cdp), record.clone()));
        self.download_into(&cdp, None).await;
        *running = Some(Running { cdp, proxy, agent, places: HashMap::new(), record });
        Ok(())
    }

    /// Where a browser context's downloads go (Private's each has its own; `None`: the profile's own).
    async fn download_into(&self, cdp: &cdp::Cdp, context: Option<&str>) {
        let _ = std::fs::create_dir_all(&self.downloads_dir);
        let mut asked = json!({ "behavior": "allowAndName", "downloadPath": self.downloads_dir.to_string_lossy(), "eventsEnabled": true });
        if let Some(c) = context {
            asked["browserContextId"] = json!(c);
        }
        let _ = cdp.call("Browser.setDownloadBehavior", asked, None).await;
    }

    /// A tab of the browser's own, attached and set up as Demido's: its name, its size, whose it is, and what it does
    /// heard (only what a page cannot notice: Z22).
    /// `loads`: it is on its way to a page already. Whose servers it shows is for the caller to say.
    async fn set_up(cdp: &cdp::Cdp, record: &journal::Record, agent: &Ordinary, owner: &str, target: &str, laid_out: Value, loads: bool) -> Result<Tab, String> {
        let attached = cdp.call("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), None).await?;
        let page = attached.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_string();
        record.begins(&page, target, owner, loads);
        cdp.call("Page.enable", json!({}), Some(&page)).await?;
        cdp.call("Emulation.setUserAgentOverride", agent.override_params(), Some(&page)).await?;
        cdp.call("Emulation.setDeviceMetricsOverride", laid_out, Some(&page)).await?;
        let _ = cdp.call("Network.enable", json!({}), Some(&page)).await;
        let _ = cdp.call("Log.enable", json!({}), Some(&page)).await;
        // A page's file chooser is held for Demido: only the person chooses files (Z23).
        let _ = cdp.call("Page.setInterceptFileChooserDialog", json!({ "enabled": true }), Some(&page)).await;
        let _ = cdp.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": journal::WATCH, "worldName": WORLD, "runImmediately": true }), Some(&page)).await;
        Self::hear_sound(cdp, record, owner, &page).await;
        Ok(Tab::empty(target, &page, None))
    }

    /// The context for the pages of a session's servers in a place, made when it has none.
    async fn served_in(&self, r: &mut Running, owner: &str, of: &str) -> Result<String, String> {
        if let Some(s) = r.places.get(owner).and_then(|p| p.served.get(of)) {
            return Ok(s.context.clone());
        }
        let goes = proxy::Goes::Servers { of: of.to_string(), open: self.servers.clone(), beyond: self.beyond.clone() };
        let proxy = proxy::Proxy::start(self.stand_ins.clone(), goes).await.map_err(|e| format!("the browser's proxy could not start ({e})"))?;
        let asked = json!({ "disposeOnDetach": true, "proxyServer": format!("http://127.0.0.1:{}", proxy.port), "proxyBypassList": "<-loopback>" });
        let made = r.cdp.call("Target.createBrowserContext", asked, None).await?;
        // Without one of its own, the page would load through the proxy of every other page.
        let context = made.get("browserContextId").and_then(Value::as_str).filter(|c| !c.is_empty()).ok_or("the browser made no place of its own for the server's page")?.to_string();
        self.download_into(&r.cdp, Some(&context)).await;
        r.places.get_mut(owner).ok_or("no place")?.served.insert(of.to_string(), Served { context: context.clone(), proxy });
        Ok(context)
    }

    /// The tab in front of a place that is open, to act on. That is a use of it.
    fn page_in(running: Option<&mut Running>, owner: &str) -> Option<Page> {
        let r = running?;
        let place = r.places.get_mut(owner)?;
        place.used = Instant::now();
        let tab = place.front()?;
        Some(Page { cdp: r.cdp.clone(), record: r.record.clone(), id: tab.session.clone(), of_servers: tab.of_servers.is_some() })
    }

    /// The same, for a session that has a page open.
    async fn page_of(&self, session: &str) -> Result<Page, String> {
        let key = self.runs_in(session);
        let mut all = self.running.lock().await;
        Self::page_in(all.get_mut(&key).and_then(|r| r.as_mut()), session).ok_or_else(|| NO_PAGE.to_string())
    }

    /// The tab of a place that a page is in, while it is open.
    fn tab_with<'a>(all: &'a mut HashMap<String, Option<Running>>, owner: &str, page: &str) -> Option<&'a mut Tab> {
        all.values_mut().flatten().find_map(|r| r.places.get_mut(owner)?.tabs.iter_mut().find(|t| t.session == page))
    }

    /// A tab for an address, in front: the empty one there (a place comes up with one), or a new one. It is known by the
    /// address from now on, until the page says where it is; going there is for the caller, once the lock is let go.
    async fn tab_at(&self, r: &mut Running, owner: &str, url: &Url) -> Result<Page, String> {
        let of_servers = self.servers.session_at(url);
        let empty = r.places.get_mut(owner).and_then(Place::front).is_some_and(|t| blank_address(&t.address) && t.of_servers == of_servers);
        if !empty {
            self.new_tab(r, owner, of_servers).await?;
        }
        if let Some(t) = r.places.get_mut(owner).and_then(Place::front) {
            t.address = url.to_string();
        }
        Self::page_in(Some(r), owner).ok_or_else(|| "the session has no tab".to_string())
    }

    /// A new, empty tab in a place, in front: in the context of a session's servers, for a page of theirs, or in the
    /// place's own. An empty tab that was in front, of the other kind, makes way for it. Never made at an address: until
    /// its site answers, a page answers nothing, and all of Demido's browser would wait for it.
    async fn new_tab(&self, r: &mut Running, owner: &str, of_servers: Option<String>) -> Result<(), String> {
        let context = match &of_servers {
            Some(of) => Some(self.served_in(r, owner, of).await?),
            None => r.places.get(owner).ok_or("no place")?.context.clone(),
        };
        let place = r.places.get(owner).ok_or("no place")?;
        let laid_out = metrics(place.size, 1.0);
        let mut asked = json!({ "url": "about:blank" });
        if let Some(context) = &context {
            asked["browserContextId"] = json!(context);
        }
        let target = r.cdp.call("Target.createTarget", asked, None).await?;
        let target = target.get("targetId").and_then(Value::as_str).unwrap_or_default().to_string();
        let tab = Tab { of_servers, ..Self::set_up(&r.cdp, &r.record, &r.agent, owner, &target, laid_out, false).await? };
        let place = r.places.get_mut(owner).ok_or("no place")?;
        let empty = place.front().filter(|t| blank_address(&t.address) && t.of_servers != tab.of_servers).map(|t| t.target.clone());
        place.tabs.push(tab);
        if let Some(at) = empty.as_ref().and_then(|e| place.tabs.iter().position(|t| t.target == *e)) {
            let gone = place.tabs.remove(at);
            r.record.forget(&gone.session, &gone.target);
            let _ = r.cdp.call("Target.closeTarget", json!({ "targetId": gone.target }), None).await;
        }
        let place = r.places.get_mut(owner).ok_or("no place")?;
        place.active = place.tabs.len() - 1;
        Ok(())
    }

    /// The tab an address is opened in, in front: the one in front, when it is of the address's kind (a server's page,
    /// or any other); else the last that is; else a new, empty one of that kind.
    async fn tab_for<'a>(&self, running: &'a mut Option<Running>, key: &str, owner: &str, url: &Url) -> Result<&'a mut Tab, String> {
        self.place(running, key, owner).await?;
        let r = running.as_mut().expect("a place means it runs");
        let of_servers = self.servers.session_at(url);
        let place = r.places.get_mut(owner).expect("just made");
        if place.front().is_none_or(|t| t.of_servers != of_servers) {
            match place.tabs.iter().rposition(|t| t.of_servers == of_servers) {
                Some(at) => place.active = at,
                None => self.new_tab(r, owner, of_servers).await?,
            }
        }
        r.places.get_mut(owner).and_then(Place::front).ok_or_else(|| "the session has no tab".to_string())
    }

    /// A place, made with one empty tab when it has none: in Private, a context of its own (its cookies gone with it);
    /// in a set of sign-ins, the profile's own, where they are. The person's own tabs come back as they were left.
    async fn place<'a>(&self, running: &'a mut Option<Running>, key: &str, owner: &str) -> Result<&'a mut Place, String> {
        // A session that was on its way into a set of sign-ins as it was made the person's alone goes elsewhere.
        if self.runs_in(owner) != key {
            return Err("this session's sign-ins were just changed: try it again".into());
        }
        self.start(running, key).await?;
        let r = running.as_mut().expect("just started");
        if !r.places.contains_key(owner) {
            let context = if Self::profile_in(key) == profiles::PRIVATE {
                let made = r.cdp.call("Target.createBrowserContext", json!({ "disposeOnDetach": true }), None).await?;
                let context = made.get("browserContextId").and_then(Value::as_str).unwrap_or_default().to_string();
                self.download_into(&r.cdp, Some(&context)).await;
                Some(context)
            } else {
                None
            };
            r.places.insert(owner.to_string(), Place { context, served: HashMap::new(), tabs: Vec::new(), active: 0, used: Instant::now(), size: (WIDTH, HEIGHT), zooms: HashMap::new() });
            if let Err(why) = self.bring_back(r, owner).await {
                r.places.remove(owner);
                return Err(why);
            }
        }
        if r.places.get(owner).is_some_and(|p| p.tabs.is_empty()) {
            self.new_tab(r, owner, None).await?;
            self.changed(owner);
        }
        let place = r.places.get_mut(owner).expect("just made");
        place.used = Instant::now();
        Ok(place)
    }

    /// Waits until the page has loaded and its scripts had a moment, or until it has taken long enough. A check its own
    /// scripts run first (N24) is waited for too: one that lets a browser through goes on to the page by itself, as it
    /// would for the person. Nothing in it is answered or pressed; a puzzle for a person stays as it is.
    async fn settle(cdp: &cdp::Cdp, page: &str, stop: &AtomicBool) -> Result<(), String> {
        Self::loaded(cdp, page, stop).await?;
        let started = Instant::now();
        let mut waited = false;
        while started.elapsed() < A_CHECK_TAKES_AT_MOST {
            stopped(stop)?;
            let on = cdp.call("Runtime.evaluate", json!({ "expression": ON_A_CHECK, "returnByValue": true }), Some(page)).await;
            if on.ok().and_then(|v| v.pointer("/result/value").and_then(Value::as_bool)) != Some(true) {
                break;
            }
            waited = true;
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        if waited {
            Self::loaded(cdp, page, stop).await?;
        }
        Ok(())
    }

    /// Waits until the page has loaded and its scripts had a moment, or until it has taken long enough.
    async fn loaded(cdp: &cdp::Cdp, page: &str, stop: &AtomicBool) -> Result<(), String> {
        let started = Instant::now();
        tokio::time::sleep(Duration::from_millis(300)).await;
        while started.elapsed() < LOADING_TAKES_AT_MOST {
            stopped(stop)?;
            match cdp.call("Runtime.evaluate", json!({ "expression": "document.readyState", "returnByValue": true }), Some(page)).await {
                Ok(state) if state.pointer("/result/value").and_then(Value::as_str) == Some("complete") => break,
                // Its tab was closed, or the browser with it: there is nothing to wait for.
                Err(why) if why == cdp::TAB_CLOSED || why == cdp::STOPPED => return Err(why),
                _ => {}
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        // What a page's scripts write after it loaded.
        tokio::time::sleep(Duration::from_millis(700)).await;
        Ok(())
    }

    /// Runs a script in a world of Demido's own on the page, apart from the page's scripts.
    async fn in_our_world(cdp: &cdp::Cdp, page: &str, script: &str) -> Result<Value, String> {
        let frames = cdp.call("Page.getFrameTree", json!({}), Some(page)).await?;
        let frame = frames.pointer("/frameTree/frame/id").and_then(Value::as_str).unwrap_or_default();
        let world = cdp.call("Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": WORLD }), Some(page)).await?;
        let context = world.get("executionContextId").cloned().unwrap_or(Value::Null);
        let got = cdp.call("Runtime.evaluate", json!({ "expression": script, "contextId": context, "returnByValue": true, "awaitPromise": true }), Some(page)).await?;
        if let Some(e) = got.get("exceptionDetails") {
            return Err(format!("the page could not be read ({})", e.pointer("/exception/description").and_then(Value::as_str).unwrap_or("a script failed")));
        }
        Ok(got.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    /// Reads the page as it is now, takes its picture, and remembers what it lists, which is given beside.
    async fn look(&self, page: &Page, session: &str, about: &str, picture: bool) -> Result<(Seen, Vec<Item>), String> {
        let seen = Self::in_our_world(&page.cdp, &page.id, LOOK).await?;
        let items: Vec<Item> = serde_json::from_value(seen.get("items").cloned().unwrap_or(Value::Null)).unwrap_or_default();
        let address = seen.get("address").and_then(Value::as_str).unwrap_or_default().to_string();
        let html = seen.get("html").and_then(Value::as_str).unwrap_or_default().to_string();
        let (title, text) = self.web.told_html(&html, &address, about).await;
        let title = if title.is_empty() { seen.get("title").and_then(Value::as_str).unwrap_or_default().to_string() } else { title };
        let mut shot = None;
        if picture && let Ok(taken) = page.cdp.call("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 60 }), Some(&page.id)).await {
            shot = self.keep_picture(session, taken.get("data").and_then(Value::as_str).unwrap_or_default());
        }
        let mut gave = format!("{text}\n\n{}", listed(&items));
        // A sign-in in the way: the model is told to tell the person, who signs in themselves (Z19).
        let signing_in = !is_reading(session) && asks_to_sign_in(&address, &items);
        {
            let mut all = self.running.lock().await;
            let tab = Self::tab_with(&mut all, session, &page.id).ok_or(cdp::TAB_CLOSED)?;
            (tab.items, tab.address, tab.title, tab.picture) = (items.clone(), address.clone(), title.clone(), shot.clone());
        }
        if signing_in {
            let (note, site, set) = self.sign_in_note(session, &address);
            gave = format!("{note}\n\n{gave}");
            // The window puts the session's browser beside the conversation, and tells the person.
            let _ = self.events.append("browser.sign_in_asked", Some(session), json!({ "address": address, "site": site, "set": set, "profile": self.profile_of(session) }));
        }
        Ok((Seen { address, title, gave, picture: shot }, items))
    }

    /// What a model is told of a page that asks to sign in (Z19), for the set of sign-ins its session uses; and the
    /// site and the set's name, for the person. The page is put in front of the person by Demido itself (the window
    /// opens the session's browser beside the conversation and says why): a small model does not do that reliably.
    fn sign_in_note(&self, session: &str, address: &str) -> (String, String, String) {
        let site = Url::parse(address).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).unwrap_or_else(|| "this site".into());
        let id = self.profile_of(session);
        if id == profiles::PRIVATE {
            let note = format!(
                "This page asks to sign in to {site}. This session's browser uses Private, which holds none of the person's sign-ins. Demido has put the page in front of the person, beside the conversation, and never types a password. End your answer by telling them that {site} needs them to sign in there, for this session only, and to say when they have; or that they can let you use their own sign-ins (use_sign_ins). Once they say so, open the page again."
            );
            return (note, site, "Private".into());
        }
        let name = self.profiles.as_ref().and_then(|p| p.get(&id).ok()).map(|p| p.name).unwrap_or(id);
        let note = format!(
            "This page asks to sign in to {site}: the person is not signed in to it in \"{name}\", the sign-ins this session uses, or has been signed out. Demido has put the page in front of the person, beside the conversation, and never types a password. End your answer by telling them that {site} needs them to sign in there, and to say when they have (it is kept in \"{name}\" for next time). Once they say so, open the page again."
        );
        (note, site, name)
    }

    /// Writes a picture into the session's pictures, keeping the newest only.
    fn keep_picture(&self, session: &str, base64: &str) -> Option<String> {
        let bytes = base64::engine::general_purpose::STANDARD.decode(base64).ok()?;
        let dir = self.pictures.join(session);
        std::fs::create_dir_all(&dir).ok()?;
        let name = format!("{}.jpg", uuid::Uuid::now_v7());
        std::fs::write(dir.join(&name), bytes).ok()?;
        let mut all: Vec<PathBuf> = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).collect();
        all.sort();
        let over = all.len().saturating_sub(PICTURES_KEPT);
        for old in all.into_iter().take(over) {
            let _ = std::fs::remove_file(old);
        }
        Some(name)
    }

    /// A picture of a session's, by its name: only one Demido took.
    pub fn picture(&self, session: &str, name: &str) -> Option<Vec<u8>> {
        let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !s.contains("..");
        (plain(session) && plain(name) && name.ends_with(".jpg")).then(|| std::fs::read(self.pictures.join(session).join(name)).ok()).flatten()
    }

    /// The same, opening the addresses of servers models started (T34).
    pub fn with_servers(mut self, servers: crate::servers::Open) -> Self {
        self.servers = servers;
        self
    }

    /// Whether an address on this computer may be opened all the same: a test's stand-in, or a running server's. A model
    /// opens its own session's servers (`session`); the person, any.
    fn may_open_here(&self, url: &Url, session: Option<&str>) -> bool {
        let (host, port) = (url.host_str().unwrap_or_default(), url.port_or_known_default().unwrap_or(0));
        self.stand_ins.contains(&format!("{host}:{port}")) || self.servers.session_at(url).is_some_and(|of| session.is_none_or(|s| s == of))
    }

    /// The sessions whose servers' pages were opened in a place.
    async fn served_sessions(&self, owner: &str) -> Vec<String> {
        let key = self.runs_in(owner);
        let all = self.running.lock().await;
        all.get(&key).and_then(|r| r.as_ref()).and_then(|r| r.places.get(owner)).map(|p| p.served.keys().cloned().collect()).unwrap_or_default()
    }

    /// The hosts the page of a server open in this place wanted to load from and was not let, which nobody asked the
    /// person about yet: for the window to ask (T34).
    pub async fn wants(&self, owner: &str) -> Vec<String> {
        self.served_sessions(owner).await.iter().flat_map(|of| self.beyond.wanted(of)).collect()
    }

    /// The same, taken to ask the person about in the session's conversation: `may_load` is to follow.
    pub async fn take_wants(&self, session: &str) -> Vec<String> {
        self.served_sessions(session).await.iter().flat_map(|of| self.beyond.take(of)).collect()
    }

    /// What the person said of hosts the page of a server here wants to load from. It holds for the servers of that
    /// session while Demido runs.
    pub async fn may_load(&self, owner: &str, hosts: &[String], yes: bool) {
        for of in self.served_sessions(owner).await {
            self.beyond.answered(&of, hosts, yes);
            let _ = self.events.append("browser.server_page", Some(&of), json!({ "hosts": hosts, "yes": yes }));
        }
    }

    /// The person loads a page again themselves: what they did not let a server's page load may be asked once more.
    pub async fn ask_again(&self, owner: &str) {
        for of in self.served_sessions(owner).await {
            self.beyond.ask_again(&of);
        }
    }

    /// The model's turn on a session's page (Z23). A box that waits there for the person is closed first: the page answers
    /// nothing as long as it is open, and the model is told what it asked (Z31).
    async fn takes(&self, session: &str, tool: &str, stop: &AtomicBool) -> Result<turns::Acting<'_>, String> {
        let acting = self.turns.take(session, tool, stop).await?;
        if let Ok(page) = self.page_of(session).await {
            self.put_box_aside(&page).await;
        }
        Ok(acting)
    }

    /// Loads the page in front of a session's browser again, and reads it: after the person said what it may load.
    pub async fn again(&self, session: &str, about: &str, stop: &AtomicBool) -> Result<Seen, String> {
        let _acting = self.takes(session, "open_page", stop).await?;
        let page = self.page_of(session).await?;
        page.cdp.call("Page.reload", json!({}), Some(&page.id)).await?;
        Self::settle(&page.cdp, &page.id, stop).await?;
        let (seen, _) = self.look(&page, session, about, true).await?;
        self.changed(session);
        Ok(seen)
    }

    /// Opens an address in the session's page. Whether it may be opened at all was decided before (N2, N3);
    /// the proxy holds the browser to the public internet whatever the page then loads.
    pub async fn open(&self, session: &str, written: &str, about: &str, stop: &AtomicBool) -> Result<Seen, String> {
        let mut url = guard::address(written)?;
        url.set_fragment(None);
        if guard::is_local(&url) && !self.may_open_here(&url, Some(session)) {
            return Err(format!("{} {}, and Demido's browser does not go there", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
        }
        if self.follows_robots(session) && !self.web.allowed(&url, stop).await {
            return Err("the site asks programs not to read this page (its robots.txt), so it was not opened".into());
        }
        // The model's turn on the page (Z23); a page only read is nobody's.
        let _acting = if is_reading(session) { None } else { Some(self.takes(session, "open_page", stop).await?) };
        let key = self.runs_in(session);
        let page = {
            let mut all = self.running.lock().await;
            let running = all.entry(key.clone()).or_default();
            self.tab_for(running, &key, session, &url).await?;
            Self::page_in(running.as_mut(), session).ok_or(NO_PAGE)?
        };
        if let Err(why) = page.go(&url).await {
            let asked = page.record.with(&page.id, |j| j.boxes.told());
            return Err(if asked.iter().any(|a| a == boxes::LEAVING) { boxes::LEAVING.into() } else { why });
        }
        Self::settle(&page.cdp, &page.id, stop).await?;
        let (mut seen, _) = self.look(&page, session, about, !is_reading(session)).await?;
        seen.gave = Self::asked_there(&page, seen.gave);
        let _ = self.events.append("browser.opened", Some(session), json!({ "address": seen.address, "profile": Self::profile_in(&key) }));
        self.changed(session);
        Ok(seen)
    }

    /// A page opened for the person by a session's model (`show_page`, DECISIONS Z21), in a tab of the session's
    /// own, in front, for them to look at or sign in to; not read for the model.
    pub async fn show(&self, session: &str, written: &str) -> Result<String, String> {
        let url = self.person_may_go(written)?;
        let key = self.runs_in(session);
        let page = {
            let mut all = self.running.lock().await;
            let running = all.entry(key.clone()).or_default();
            self.place(running, &key, session).await?;
            self.tab_at(running.as_mut().expect("a place means it runs"), session, &url).await?
        };
        let shown = url.to_string();
        Going { page, url }.on_its_own();
        let _ = self.events.append("browser.shown", Some(session), json!({ "address": shown, "profile": Self::profile_in(&key) }));
        self.changed(session);
        Ok(shown)
    }

    /// The page in front of a place (a session's, or the person's own: `person:<set>`), as text: its title, its address
    /// and its readable text, for a model the person shows it to (I26). Read in Demido's own world; nothing on the
    /// page is changed.
    pub async fn page_text(&self, owner: &str) -> Result<(String, String, String), String> {
        let page = self.page_of(owner).await.map_err(|_| "no page is open there")?;
        let seen = Self::in_our_world(&page.cdp, &page.id, "({ address: location.href, title: document.title, html: document.documentElement.outerHTML })").await?;
        let text = |name: &str| seen.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
        let (address, html) = (text("address"), text("html"));
        let at = address.clone();
        let readable = tokio::task::spawn_blocking(move || crate::web::page::readable(&html, &at)).await.map_err(|_| "the page could not be taken apart".to_string())?;
        let title = if readable.title.is_empty() { text("title") } else { readable.title };
        Ok((title, address, readable.text))
    }

    /// The place's tab in front, as it was last read, by its number.
    pub async fn item(&self, session: &str, n: u32) -> Option<Item> {
        let key = self.runs_in(session);
        self.running.lock().await.get_mut(&key)?.as_mut()?.places.get_mut(session)?.front()?.items.iter().find(|i| i.n == n).cloned()
    }

    /// The numbered thing, found again on the page as it is now, scrolled into view: its middle, to press.
    async fn middle_of(cdp: &cdp::Cdp, page: &str, n: u32) -> Result<(f64, f64), String> {
        let at = Self::in_our_world(
            cdp,
            page,
            &format!("(() => {{ const el = document.querySelector('[data-demido-n=\"{n}\"]'); if (!el) return null; el.scrollIntoView({{ block: 'center', inline: 'center' }}); const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }})()"),
        )
        .await?;
        let x = at.get(0).and_then(Value::as_f64);
        let y = at.get(1).and_then(Value::as_f64);
        x.zip(y).ok_or_else(|| format!("number {n} is no longer on the page"))
    }

    fn no_such(&self, n: u32, tab: &Tab) -> String {
        if tab.items.is_empty() {
            format!("there is no number {n}: nothing on the page can be pressed or filled")
        } else {
            format!("there is no number {n} on the page: it lists 1 to {}", tab.items.len())
        }
    }

    /// The page in front of a session's browser, and the thing it was last read to have by this number.
    async fn numbered(&self, session: &str, n: u32) -> Result<(Page, Item), String> {
        let key = self.runs_in(session);
        let mut all = self.running.lock().await;
        let page = Self::page_in(all.get_mut(&key).and_then(|r| r.as_mut()), session).ok_or(NO_PAGE)?;
        let tab = Self::tab_with(&mut all, session, &page.id).ok_or(NO_PAGE)?;
        let Some(item) = tab.items.iter().find(|i| i.n == n).cloned() else { return Err(self.no_such(n, tab)) };
        Ok((page, item))
    }

    /// Presses the numbered thing on the session's page, as a person's click would, and reads the page after.
    pub async fn press(&self, session: &str, n: u32, about: &str, stop: &AtomicBool) -> Result<Seen, String> {
        let _acting = self.takes(session, "press", stop).await?;
        let (page, item) = self.numbered(session, n).await?;
        // A link leads to a page of its own: the site's rules for programs hold for it as for any, when they are followed.
        if self.follows_robots(session)
            && let Some(href) = item.href.as_deref().and_then(|h| Url::parse(h).ok())
            && matches!(href.scheme(), "http" | "https")
            && !self.web.allowed(&href, stop).await
        {
            return Err("that link leads to a page its site asks programs not to read (its robots.txt), so it was not pressed".into());
        }
        let (x, y) = Self::middle_of(&page.cdp, &page.id, n).await?;
        page.record.with(&page.id, |j| j.touch());
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            page.cdp.call("Input.dispatchMouseEvent", json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }), Some(&page.id)).await?;
        }
        let downloads_before = self.downloads(Some(session)).len();
        Self::settle(&page.cdp, &page.id, stop).await?;
        let (mut seen, _) = self.look(&page, session, about, true).await?;
        let _ = self.events.append("browser.pressed", Some(session), json!({ "n": n, "kind": item.kind, "address": seen.address }));
        seen.gave = self.what_came(&page, session, downloads_before, seen.gave);
        self.changed(session);
        Ok(seen)
    }

    /// Types into the numbered field of the session's page, in place of what it held, and reads the page
    /// after. The one text field of a form is sent, as Enter would send it. A choice is set to the choice
    /// whose words are given. Never a password field.
    pub async fn type_text(&self, session: &str, n: u32, text: &str, about: &str, stop: &AtomicBool) -> Result<Seen, String> {
        let _acting = self.takes(session, "type_text", stop).await?;
        let (page, item) = self.numbered(session, n).await?;
        if item.password {
            return Err(format!("number {n} is a password field, and Demido never types into one: nothing of the person's is kept for this, and a page that asks a model for a password is a trick"));
        }
        if !matches!(item.kind.as_str(), "field" | "choice") {
            return Err(format!("number {n} is a {} and cannot be typed into; press it instead", item.kind));
        }
        let quoted = serde_json::to_string(text).map_err(|e| e.to_string())?;
        if item.kind == "choice" {
            let chosen = Self::in_our_world(
                &page.cdp,
                &page.id,
                &format!("(() => {{ const el = document.querySelector('[data-demido-n=\"{n}\"]'); if (!el) return null; const want = {quoted}.trim().toLowerCase(); const o = [...el.options].find((o) => o.text.trim().toLowerCase() === want) || [...el.options].find((o) => o.text.trim().toLowerCase().includes(want)); if (!o) return false; el.value = o.value; el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); return o.text; }})()"),
            )
            .await?;
            if chosen == Value::Bool(false) {
                return Err(format!("number {n} has no choice \"{text}\"; it offers: {}", item.choices.join(", ")));
            }
        } else {
            let focused = Self::in_our_world(
                &page.cdp,
                &page.id,
                &format!("(() => {{ const el = document.querySelector('[data-demido-n=\"{n}\"]'); if (!el) return false; el.scrollIntoView({{ block: 'center' }}); el.focus(); if (el.select) el.select(); else if (el.isContentEditable) document.execCommand('selectAll'); return document.activeElement === el; }})()"),
            )
            .await?;
            if focused != Value::Bool(true) {
                return Err(format!("number {n} could not be typed into"));
            }
            page.record.with(&page.id, |j| j.touch());
            page.cdp.call("Input.insertText", json!({ "text": text }), Some(&page.id)).await?;
            if item.alone {
                for kind in ["keyDown", "keyUp"] {
                    let enter = json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": if kind == "keyDown" { "\r" } else { "" } });
                    page.cdp.call("Input.dispatchKeyEvent", enter, Some(&page.id)).await?;
                }
            }
        }
        Self::settle(&page.cdp, &page.id, stop).await?;
        let (mut seen, _) = self.look(&page, session, about, true).await?;
        seen.gave = Self::asked_there(&page, seen.gave);
        let _ = self.events.append("browser.typed", Some(session), json!({ "n": n, "characters": text.chars().count(), "sent": item.alone, "address": seen.address }));
        self.changed(session);
        Ok(seen)
    }

    /// Reads a page whose text only shows after its scripts ran: `read_page`'s fallback (Z9). In a context of
    /// its own that is closed after, with no picture: always Private, whatever profile the session uses.
    pub async fn read(&self, address: &str, about: &str, stop: &AtomicBool) -> Result<Seen, String> {
        let _one_of_a_few = self.reading.acquire().await.map_err(|e| e.to_string())?;
        let place = format!("{ONLY_READING}{}", self.readings.fetch_add(1, Ordering::Relaxed));
        let seen = self.open(&place, address, about, stop).await;
        self.close(&place).await;
        seen
    }

    /// Runs a script of the model's own on the session's page, in the page's own world as its scripts run (Z22):
    /// what its last expression gives (or what it returns) comes back, with the page's list as it is after.
    pub async fn run_script(&self, session: &str, script: &str, about: &str, stop: &AtomicBool) -> Result<Seen, String> {
        let _acting = self.takes(session, "run_script", stop).await?;
        let page = self.page_of(session).await?;
        let downloads_before = self.downloads(Some(session)).len();
        page.record.with(&page.id, |j| j.touch());
        let gave = Self::evaluate(&page.cdp, &page.id, script).await?;
        // What the script set going (a page it opened, a form it sent) has a moment to happen.
        tokio::time::sleep(Duration::from_millis(400)).await;
        Self::settle(&page.cdp, &page.id, stop).await?;
        let (seen, items) = self.look(&page, session, about, true).await?;
        let _ = self.events.append("browser.script", Some(session), json!({ "characters": script.chars().count(), "address": seen.address }));
        let told = self.what_came(&page, session, downloads_before, format!("The script gave: {gave}\n\nThe page is now \"{}\", at {}.\n{}", seen.title, seen.address, listed(&items)));
        self.changed(session);
        Ok(Seen { gave: told, ..seen })
    }

    /// The boxes the page put up while a model used it, which nobody answered (Z31), before what the model is given.
    fn asked_there(page: &Page, gave: String) -> String {
        let asked = page.record.with(&page.id, |j| j.boxes.told());
        if asked.is_empty() { gave } else { format!("{}\n\n{gave}", asked.join("\n")) }
    }

    /// What a model's use of the page set going that only the person can finish, or that came of it besides the page
    /// (Z23), put before what the model is given: a file the page asks for, and what it downloaded.
    fn what_came(&self, page: &Page, session: &str, downloads_before: usize, gave: String) -> String {
        let mut gave = Self::asked_there(page, gave);
        let came: Vec<String> = self.downloads(Some(session)).into_iter().rev().skip(downloads_before).map(|d| format!("\"{}\"", d.name)).collect();
        if !came.is_empty() {
            gave = format!("It downloaded {}: the person can save it from this session's browser; you are not given it.\n\n{gave}", came.join(", "));
        }
        if page.record.with(&page.id, |j| j.chooser.is_some()) {
            gave = format!(
                "The page asks for a file to upload. Only the person can choose one: tell them, and they choose it in this session's browser beside the conversation (show_page opens it for them if it is not open).\n\n{gave}"
            );
        }
        gave
    }

    /// A script, run in the page's own world: what its last expression gives, as text (an object as JSON, a part of
    /// the page as its HTML). It runs in a block of its own, so that what it declares is not left behind for the
    /// next; one that returns or waits (`await`) at the top runs as the body of an async function instead.
    async fn evaluate(cdp: &cdp::Cdp, page: &str, script: &str) -> Result<String, String> {
        let run = |expression: String| async move {
            let asked = json!({ "expression": expression, "awaitPromise": true, "userGesture": true, "timeout": 10_000, "objectGroup": WORLD });
            tokio::time::timeout(A_SCRIPT_TAKES_AT_MOST, cdp.call("Runtime.evaluate", asked, Some(page)))
                .await
                .map_err(|_| format!("the script ran longer than {} seconds and was given up on", A_SCRIPT_TAKES_AT_MOST.as_secs()))?
        };
        let failed = |got: &Value| {
            got.get("exceptionDetails").map(|e| e.pointer("/exception/description").and_then(Value::as_str).or_else(|| e.get("text").and_then(Value::as_str)).unwrap_or("it failed").to_string())
        };
        let mut got = run(format!("{{\n{script}\n}}")).await?;
        if failed(&got).is_some_and(|why| why.contains("Illegal return") || why.contains("await is only valid")) {
            got = run(format!("(async () => {{\n{script}\n}})()")).await?;
        }
        if let Some(why) = failed(&got) {
            let _ = cdp.call("Runtime.releaseObjectGroup", json!({ "objectGroup": WORLD }), Some(page)).await;
            return Err(format!("the script failed: {}", why.lines().take(6).collect::<Vec<_>>().join("\n")));
        }
        let result = &got["result"];
        let text = match (result.get("objectId").and_then(Value::as_str), result.get("value")) {
            // An object is written out where it is, in the page.
            (Some(id), _) => {
                let written = cdp
                    .call("Runtime.callFunctionOn", json!({ "objectId": id, "functionDeclaration": WRITTEN, "returnByValue": true }), Some(page))
                    .await
                    .ok()
                    .and_then(|w| w.pointer("/result/value").and_then(Value::as_str).map(str::to_string));
                written.unwrap_or_else(|| result.get("description").and_then(Value::as_str).unwrap_or("an object").to_string())
            }
            (None, Some(Value::String(s))) => s.clone(),
            (None, Some(v)) => v.to_string(),
            (None, None) if result.get("type").and_then(Value::as_str) == Some("undefined") => {
                "nothing (undefined): end the script with the value you want back (return it, in a script that uses await)".into()
            }
            (None, None) => result.get("unserializableValue").or_else(|| result.get("description")).and_then(Value::as_str).unwrap_or("a value that cannot be written out").to_string(),
        };
        let _ = cdp.call("Runtime.releaseObjectGroup", json!({ "objectGroup": WORLD }), Some(page)).await;
        let count = text.chars().count();
        Ok(if count > SCRIPT_GIVES_AT_MOST { format!("{}… ({count} characters in all)", text.chars().take(SCRIPT_GIVES_AT_MOST).collect::<String>()) } else { text })
    }

    /// What the session's tab did (Z22): its requests, what the browser logged of it, and its console and the errors
    /// its scripts threw, heard from the first time a model asks in that tab (with what they said before it). `words`:
    /// only what holds them.
    pub async fn page_log(&self, session: &str, words: Option<&str>) -> Result<String, String> {
        let page = self.page_of(session).await?;
        let first = Self::hear_console(&page).await;
        let mut told = page.record.told(&page.id, words);
        if first {
            told.push_str("\n\nIts console was turned on now, for this tab: what it said before is above, and what comes next will be in the next page_log. (It is turned on only when asked: some sites' scripts can tell when it is.)");
        }
        Ok(told)
    }

    /// Where the files the person gives an owner's pages are kept.
    fn uploads_of(&self, owner: &str) -> PathBuf {
        self.uploads_dir.join(owner.replace([':', '/', '\\', '.'], "-"))
    }

    /// Keeps a file the person gives a page, until its tab closes: its id, to give it with.
    pub fn keep_upload(&self, owner: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        let name: String = std::path::Path::new(name).file_name().and_then(|n| n.to_str()).unwrap_or("file").chars().filter(|c| !c.is_control()).collect();
        let name = if name.trim().is_empty() || name.starts_with('.') { format!("file{name}") } else { name };
        let id = uuid::Uuid::now_v7().simple().to_string();
        let dir = self.uploads_of(owner).join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(&name), bytes).map_err(|e| e.to_string())?;
        Ok(id)
    }

    /// Gives the page in front files the person chose (Z23): to the file field the page asked with, or dropped on
    /// the page at a point, as a person's drag would.
    pub async fn give_files(&self, owner: &str, ids: &[String], at: Option<(f64, f64)>) -> Result<(), String> {
        let files: Vec<String> = ids
            .iter()
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()))
            .filter_map(|id| std::fs::read_dir(self.uploads_of(owner).join(id)).ok()?.flatten().next().map(|e| e.path().to_string_lossy().into_owned()))
            .collect();
        if files.is_empty() {
            return Err("those files are no longer kept: choose them again".into());
        }
        let key = self.runs_in(owner);
        let (cdp, page, record) = {
            let mut all = self.running.lock().await;
            let r = all.get_mut(&key).and_then(|r| r.as_mut()).ok_or("the browser has stopped")?;
            let record = r.record.clone();
            let tab = r.places.get_mut(owner).and_then(Place::front).ok_or("the tab is closed")?;
            (r.cdp.clone(), tab.session.clone(), record)
        };
        match at {
            Some((x, y)) => {
                let data = json!({ "items": [], "files": files, "dragOperationsMask": 1 });
                for kind in ["dragEnter", "dragOver", "drop"] {
                    cdp.call("Input.dispatchDragEvent", json!({ "type": kind, "x": x, "y": y, "data": data }), Some(&page)).await?;
                }
            }
            None => {
                let (mode, node) = record.with(&page, |j| j.chooser.take()).ok_or("the page is not asking for a file now")?;
                let files = if mode == "selectSingle" { files.into_iter().take(1).collect() } else { files };
                cdp.call("DOM.setFileInputFiles", json!({ "files": files, "backendNodeId": node }), Some(&page)).await?;
            }
        }
        let _ = self.events.append("browser.files_given", Some(owner), json!({ "count": ids.len(), "dropped": at.is_some() }));
        Ok(())
    }

    /// Whether the page in front of a place is asking for a file, and for one or several.
    pub async fn asks_for_files(&self, owner: &str) -> Option<String> {
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        let r = all.get_mut(&key)?.as_mut()?;
        let record = r.record.clone();
        let page = r.places.get_mut(owner)?.front()?.session.clone();
        record.with(&page, |j| j.chooser.as_ref().map(|(mode, _)| mode.clone()))
    }

    /// The person chose no file for what the page asked.
    pub async fn no_files(&self, owner: &str) {
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        let Some(r) = all.get_mut(&key).and_then(|r| r.as_mut()) else { return };
        let record = r.record.clone();
        if let Some(page) = r.places.get_mut(owner).and_then(Place::front).map(|t| t.session.clone()) {
            record.with(&page, |j| j.chooser = None);
        }
    }

    /// What pages downloaded, newest first: an owner's, or every one.
    pub fn downloads(&self, owner: Option<&str>) -> Vec<Download> {
        let all = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<Download> = all.iter().filter(|d| owner.is_none_or(|o| d.owner == o)).cloned().collect();
        out.reverse();
        out
    }

    /// A download that finished, and its file.
    pub fn download(&self, id: &str) -> Option<(Download, PathBuf)> {
        let d = self.downloads.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|d| d.id == id && d.state == "done").cloned()?;
        let file = journal::download_file(&self.downloads_dir, id)?;
        file.is_file().then_some((d, file))
    }

    /// A download that finished, for a test.
    #[cfg(test)]
    pub(crate) fn has_downloaded(&self, name: &str, bytes: &[u8]) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        std::fs::create_dir_all(&self.downloads_dir).unwrap();
        std::fs::write(journal::download_file(&self.downloads_dir, &id).unwrap(), bytes).unwrap();
        self.downloads.lock().unwrap().push(Download::done(&id, name, bytes.len() as u64));
        id
    }

    /// Forgets a download, and deletes its file; one still coming is stopped first.
    pub async fn forget_download(&self, id: &str) -> bool {
        let Some(d) = self.downloads.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|d| d.id == id).cloned() else { return false };
        if d.state == "downloading" {
            for r in self.running.lock().await.values().flatten() {
                let _ = r.cdp.call("Browser.cancelDownload", json!({ "guid": id }), None).await;
            }
        }
        self.downloads.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| x.id != id);
        if let Some(file) = journal::download_file(&self.downloads_dir, id) {
            let _ = std::fs::remove_file(file);
        }
        true
    }

    /// The site in front drawn one step larger (`1`), smaller (`-1`), or as it was made (`0`), as a browser's zoom goes
    /// (Z23): in every tab of the place that shows it, and whenever the person comes back to it (Z32). The zoom it is at
    /// now.
    pub async fn zoom(&self, owner: &str, by: i32) -> f64 {
        let mut now = 1.0;
        self.lay_out(owner, |place| {
            let Some((site, before)) = place.front().map(|t| (t.site.clone(), t.zoom)) else { return };
            let at = ZOOMS.iter().position(|z| (z - before).abs() < 0.01).unwrap_or(7) as i32;
            now = if by == 0 { 1.0 } else { ZOOMS[(at + by.signum()).clamp(0, ZOOMS.len() as i32 - 1) as usize] };
            match (follow::is_kept(owner).then(|| owner.strip_prefix(PERSON)).flatten(), &self.kept) {
                (Some(set), Some(kept)) if !site.is_empty() => {
                    let _ = kept.set_zoom(set, &site, now);
                }
                _ => {
                    place.zooms.insert(site.clone(), now);
                }
            }
            let front = place.front().map(|t| t.target.clone());
            for t in place.tabs.iter_mut().filter(|t| Some(&t.target) == front.as_ref() || (!site.is_empty() && t.site == site)) {
                t.zoom = now;
            }
        })
        .await;
        now
    }

    /// Changes how a place's pages are laid out, and lays them out again.
    async fn lay_out(&self, owner: &str, change: impl FnOnce(&mut Place)) {
        let key = self.runs_in(owner);
        let (cdp, pages, size) = {
            let mut all = self.running.lock().await;
            let Some(r) = all.get_mut(&key).and_then(Option::as_mut) else { return };
            let Some(place) = r.places.get_mut(owner) else { return };
            change(place);
            (r.cdp.clone(), place.tabs.iter().map(|t| (t.session.clone(), t.zoom)).collect::<Vec<_>>(), place.size)
        };
        let told = pages.into_iter().map(|(page, zoom)| {
            let cdp = cdp.clone();
            async move { cdp.call("Emulation.setDeviceMetricsOverride", metrics(size, zoom), Some(&page)).await }
        });
        let _ = tokio::time::timeout(LAID_OUT_WITHIN, futures_util::future::join_all(told)).await;
        // Every window that shows the place has it drawn anew.
        let _ = self.views.send(owner.to_string());
    }

    /// How large the page in front of a place is drawn now.
    pub async fn zoom_of(&self, owner: &str) -> f64 {
        let key = self.runs_in(owner);
        self.running.lock().await.get_mut(&key).and_then(Option::as_mut).and_then(|r| r.places.get_mut(owner)).and_then(Place::front).map_or(1.0, |t| t.zoom)
    }

    /// Who has a place's browser now (Z23).
    pub fn turns(&self) -> &turns::Turns {
        &self.turns
    }

    // ───────── what the person does, from the window (live) ─────────

    /// Every place's tabs, every profile's: what the Browser window lists, grouped by whose they are (Z21).
    pub async fn groups(&self) -> Vec<Group> {
        let mut all = self.running.lock().await;
        let mut out = Vec::new();
        for (profile, r) in all.iter_mut() {
            let Some(r) = r else { continue };
            for owner in r.places.keys().filter(|o| !is_reading(o)).cloned().collect::<Vec<_>>() {
                if let Some((tabs, front)) = Self::listed_in(r, &owner) {
                    out.push(Group { owner, profile: Self::profile_in(profile), tabs, front });
                }
            }
        }
        out.sort_by(|a, b| is_person(&b.owner).cmp(&is_person(&a.owner)).then_with(|| a.owner.cmp(&b.owner)));
        out
    }

    /// A new tab, in front, sent on its way to an address the person typed if there is one. The site is not waited for.
    pub async fn open_tab(&self, owner: &str, address: Option<&str>) -> Result<(), String> {
        let url = address.map(|a| self.person_may_go(a)).transpose()?;
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        let running = all.entry(key.clone()).or_default();
        let there = running.as_ref().is_some_and(|r| r.places.contains_key(owner));
        self.place(running, &key, owner).await?;
        let r = running.as_mut().expect("a place means it runs");
        match url {
            Some(url) => Going { page: self.tab_at(r, owner, &url).await?, url }.on_its_own(),
            // A place just made came up with an empty tab: that is the new tab.
            None if !there && r.places.get_mut(owner).and_then(Place::front).is_some_and(|t| blank_address(&t.address)) => {}
            None => self.new_tab(r, owner, None).await?,
        }
        if follow::is_kept(owner) {
            self.keep_tabs(&all);
        }
        self.changed(owner);
        Ok(())
    }

    /// A tab a page of the place's opened itself (a link to a new window): taken in, and put in front.
    /// `context`: the one it opened in, which is that of the page that opened it.
    pub async fn adopt(&self, owner: &str, target: &str, context: Option<&str>) -> Result<(), String> {
        let key = self.runs_in(owner);
        let (cdp, record, agent, laid_out, of_servers) = {
            let all = self.running.lock().await;
            let r = all.get(&key).and_then(|r| r.as_ref()).ok_or("the browser has stopped")?;
            let place = r.places.get(owner).ok_or("no place")?;
            if place.tabs.iter().any(|t| t.target == target) {
                return Ok(());
            }
            let of_servers = place.served.iter().find(|(_, s)| context == Some(s.context.as_str())).map(|(of, _)| of.clone());
            (r.cdp.clone(), r.record.clone(), r.agent.clone(), metrics(place.size, 1.0), of_servers)
        };
        // It is on its way to its address already, and answers nothing until the site does: the lock is not held for it.
        let tab = match Self::set_up(&cdp, &record, &agent, owner, target, laid_out, true).await {
            Ok(tab) => Tab { of_servers, ..tab },
            Err(why) => {
                // Not left open where nobody sees it.
                let _ = cdp.call("Target.closeTarget", json!({ "targetId": target }), None).await;
                return Err(why);
            }
        };
        record.change(|c| {
            c.came.insert(tab.session.clone());
        });
        let twice = {
            let mut all = self.running.lock().await;
            let place = all.get_mut(&key).and_then(|r| r.as_mut()).and_then(|r| r.places.get_mut(owner)).ok_or("no place")?;
            if place.tabs.iter().any(|t| t.target == target) {
                Some(tab.session)
            } else {
                place.tabs.push(tab);
                place.active = place.tabs.len() - 1;
                None
            }
        };
        // Another view of the same place took it in meanwhile: that one's hold on it is the one that counts.
        if let Some(page) = twice {
            record.forget(&page, &page);
            let _ = cdp.call("Target.detachFromTarget", json!({ "sessionId": page }), None).await;
        }
        self.changed(owner);
        Ok(())
    }

    /// The size the place's pages are laid out at: set by the window's view of them.
    pub async fn resize(&self, owner: &str, width: u32, height: u32) {
        self.lay_out(owner, |place| place.size = (width.clamp(320, 3840), height.clamp(240, 2400))).await;
    }

    /// Whether a page a model opens, or a link it presses, is held to its site's rules for programs (`robots.txt`).
    /// Not by default (DECISIONS Z26, the owner's choice): a model drives a browser as a person does, pressing and
    /// typing, which is not what those rules are about; "Follow sites' rules for programs" in Settings holds it to
    /// them again. A page read with its scripts for `read_page` is reading, and always held to them.
    fn follows_robots(&self, session: &str) -> bool {
        is_reading(session) || self.settings.as_ref().and_then(|s| s.value::<bool>("browser.robots").ok()).unwrap_or(false)
    }

    /// Where the person may send a tab: an address of the public internet (N3), as the proxy holds it to anyway.
    /// No robots.txt: the person is browsing, not a program reading.
    pub fn person_may_go(&self, written: &str) -> Result<Url, String> {
        let written = written.trim();
        // Words that are not an address are a search, on the search engine Demido asks without a key.
        let an_address = written.contains("://") || (!written.contains(char::is_whitespace) && (written.contains('.') || written.contains(':') || written.eq_ignore_ascii_case("localhost")));
        if !an_address {
            return Url::parse_with_params("https://duckduckgo.com/", &[("q", written)]).map_err(|e| e.to_string());
        }
        let with_scheme = if written.contains("://") { written.to_string() } else { format!("https://{written}") };
        let url = guard::address(&with_scheme)?;
        if guard::is_local(&url) && !self.may_open_here(&url, None) {
            return Err(format!("{} {}, and Demido's browser does not go there", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
        }
        Ok(url)
    }

    /// The person sends the tab in front to an address, as its address bar does; a server's page and any other never
    /// share a tab, so an address of the other kind goes to one of its own, in front. The site is not waited for.
    pub async fn go_to(&self, owner: &str, written: &str) -> Result<(), String> {
        let url = self.person_may_go(written)?;
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        let running = all.entry(key.clone()).or_default();
        let tab = self.tab_for(running, &key, owner, &url).await?;
        tab.waiting = None;
        if blank_address(&tab.address) {
            tab.address = url.to_string();
        }
        if let Some(of) = &tab.of_servers {
            self.beyond.ask_again(of);
        }
        let page = Self::page_in(running.as_mut(), owner).ok_or("the tab is closed")?;
        Going { page, url }.on_its_own();
        self.changed(owner);
        Ok(())
    }

    /// Describes what is on the page at a point, or the smallest thing that holds a box: for the person's
    /// marks, sent to the conversation as words.
    pub async fn describe(cdp: &cdp::Cdp, page: &str, x: f64, y: f64, w: f64, h: f64) -> Result<Value, String> {
        Self::in_our_world(cdp, page, &format!("({})({x}, {y}, {w}, {h})", live::DESCRIBE)).await
    }

    /// Closes a place's tabs; in Private, its context too, with its cookies. A set of sign-ins keeps them.
    pub async fn close(&self, owner: &str) {
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        Self::close_in(all.get_mut(&key).and_then(|r| r.as_mut()), owner).await;
        let _ = std::fs::remove_dir_all(self.uploads_of(owner));
        self.turns.forget(owner);
        self.changed(owner);
    }

    async fn close_in(r: Option<&mut Running>, owner: &str) {
        let Some(r) = r else { return };
        let Some(place) = r.places.remove(owner) else { return };
        r.record.forget_owner(owner, &place.tabs.iter().map(|t| t.session.clone()).collect::<Vec<_>>());
        for served in place.served.values() {
            let _ = r.cdp.call("Target.disposeBrowserContext", json!({ "browserContextId": served.context }), None).await;
        }
        match &place.context {
            Some(context) => {
                let _ = r.cdp.call("Target.disposeBrowserContext", json!({ "browserContextId": context }), None).await;
            }
            None => {
                for t in place.tabs.iter().filter(|t| t.of_servers.is_none()) {
                    let _ = r.cdp.call("Target.closeTarget", json!({ "targetId": t.target }), None).await;
                }
            }
        }
    }

    /// Moves a session to another set of sign-ins (or Private): its browser in the one it used is closed, and it
    /// uses the other from its next page.
    pub async fn use_profile(&self, session: &str, profile: &str) -> Result<(), String> {
        let profiles = self.profiles.as_ref().ok_or("there are no sets of sign-ins here")?;
        profiles.for_a_session(profile).map_err(|e| e.to_string())?;
        let before = self.profile_of(session);
        if before == profile {
            return Ok(());
        }
        {
            let mut all = self.running.lock().await;
            Self::close_in(all.get_mut(&before).and_then(|r| r.as_mut()), session).await;
        }
        profiles.choose(session, profile).map_err(|e| e.to_string())?;
        let _ = self.events.append("browser.profile", Some(session), json!({ "from": before, "to": profile }));
        self.changed(session);
        Ok(())
    }

    /// Stops a profile's browser: before its sign-ins are deleted.
    pub async fn stop_profile(&self, profile: &str) {
        let r = self.running.lock().await.remove(profile).flatten();
        if let Some(r) = r {
            r.cdp.end().await;
        }
        self.changed("");
    }

    /// Closes what was left alone too long, and a browser when nothing is open in it: called now and then. The
    /// person's own tabs stay until they close them.
    pub async fn tidy(&self) {
        // What the person was on more than a year ago, and what no list tells of any more: once a day (Z29).
        if let Some(kept) = &self.kept {
            let due = {
                let mut swept = self.swept.lock().unwrap_or_else(|e| e.into_inner());
                let due = swept.is_none_or(|at| at.elapsed() > A_DAY);
                if due {
                    *swept = Some(Instant::now());
                }
                due
            };
            if due {
                let _ = kept.sweep();
            }
        }
        let mut all = self.running.lock().await;
        let mut changed = false;
        for (profile, running) in all.iter_mut() {
            let Some(r) = running.as_mut() else { continue };
            let old: Vec<String> = r.places.iter().filter(|(o, p)| !is_person(o) && p.used.elapsed() > IDLE).map(|(s, _)| s.clone()).collect();
            for owner in old {
                Self::close_in(Some(r), &owner).await;
                changed = true;
            }
            if r.places.is_empty() || !r.cdp.running() {
                let r = running.take().expect("just looked");
                r.cdp.end().await;
                let _ = self.events.append("browser.stopped", None, json!({ "profile": Self::profile_in(profile) }));
                changed = true;
            }
        }
        all.retain(|_, r| r.is_some());
        if changed {
            self.changed("");
        }
    }

    /// Ends every browser: when Demido stops. Each closes as a browser does, so that what a set of sign-ins holds is
    /// written to its folder.
    pub async fn end(&self) {
        let all: Vec<Running> = {
            let mut running = self.running.lock().await;
            self.keep_tabs(&running);
            running.drain().filter_map(|(_, r)| r).collect()
        };
        for r in all {
            r.cdp.end().await;
        }
    }

    /// Forgets a session's pictures, and what it chose: when the session is deleted.
    pub async fn forget(&self, session: &str) {
        self.close(session).await;
        self.beyond.forget(session);
        if let Some(p) = &self.profiles {
            p.forget_session(session);
        }
        crate::aside::remove(vec![self.pictures.join(session)]).await;
    }
}

#[cfg(test)]
mod person_tests;
#[cfg(test)]
mod tests;
