//! Reading from the internet: one page by its address, and searching.
//!
//! This is the only part of Demido through which a model reaches the network, and it can only read. It
//! sends a `GET` and nothing else: no form, no body, no cookie, no password, no header that says who the
//! person is. What can leave the computer through it is therefore exactly this: the address itself (and
//! the address can carry text, which is why `guard` decides which addresses a model may open unasked), and
//! the words of a search.
//!
//! What it does for every request:
//!
//! - says who it is: `DemidoStudio/<version>` with the project's address; or, for a page and for the search pages
//!   made for people (DuckDuckGo's, and Bing's, Yahoo's and Brave's), when the person chose a browser's name
//!   (`web.name`, DECISIONS N22), as Safari asks for a page (N24): Safari's own TLS and HTTP/2 handshake and its
//!   headers, with the person's languages, on a client of its own (`wreq`, on BoringSSL). Interfaces made for
//!   programs (Wikipedia's, Mwmbl's, Exa's, the services with a key), every `robots.txt`, and an address on this
//!   computer or its network are always asked under Demido's name;
//! - goes only to the public internet (`guard`), checked again at every redirect;
//! - follows the site's `robots.txt` (`robots`);
//! - asks a site one thing at a time, with a pause between;
//! - keeps what it got (the caching rule, DECISIONS P): a page for a quarter of an hour before it asks the
//!   site whether it changed, a search for an hour, a `robots.txt` for a day;
//! - stops reading at two megabytes, and after twenty-five seconds.
//!
//! A PDF is read for its text, in a process of its own (`pdf`).
//!
//! A search may also go to a service the person gave a key for (`search`, DECISIONS N17): the one request here
//! that carries a secret, the person's own key, in that service's own header and to that service alone.
//!
//! A page that shows its text only after running scripts is read with the browser instead (`browser`).

mod engines;
pub mod guard;
pub mod page;
pub mod pdf;
pub mod robots;
mod search;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use url::Url;

pub use search::{Found, Hit, Keyed, Paid, Which, WithKey};

/// Said of a page that shows almost nothing until its scripts have run.
const NEEDS_SCRIPTS: &str = "This page shows almost nothing until its scripts have run, and Demido's browser was not used for it.";
/// Said of a page that answered with a check its own scripts run first (N24).
const SCRIPT_CHECK: &str = "The site answered with a check that its own scripts run before the page (as Cloudflare's \"Just a moment\" does).";

/// Whether a site answered with a check its own scripts run before the page: Cloudflare's "Just a moment", Anubis's,
/// Akamai's (N24). Demido's browser runs them as any browser does, so the page is read there; a puzzle for a person is
/// not this, and is never solved.
fn a_script_check(status: u16, kind: &str, body: &[u8]) -> bool {
    if !kind.contains("html") || !matches!(status, 200 | 202 | 403 | 429 | 503) {
        return false;
    }
    let start = String::from_utf8_lossy(&body[..body.len().min(200_000)]).to_lowercase();
    start.contains("<script") && ["<title>just a moment", "/cdn-cgi/challenge-platform/", "id=\"anubis_version\"", "sec-if-cpt-container"].iter().any(|mark| start.contains(mark))
}

/// How many characters of a page a model is given. About 1,300 tokens: a small model has few to spare.
pub const MOST_OF_A_PAGE: usize = 5_000;
/// No more of a page than this is downloaded.
const MOST_BYTES: usize = 2_000_000;
/// A PDF may be larger: one cut short cannot be read at all (its table of where everything is comes last).
const MOST_PDF_BYTES: usize = 20_000_000;
/// A picture (a wallpaper, I12) may be as large as Demido keeps one.
const MOST_PICTURE_BYTES: usize = crate::wallpaper::LARGEST_PICTURE;
/// No more of a page's text than this is kept.
const MOST_TEXT: usize = 400_000;
const PAGE_IS_FRESH: Duration = Duration::from_secs(15 * 60);
const SEARCH_IS_FRESH: Duration = Duration::from_secs(60 * 60);
const ROBOTS_ARE_FRESH: Duration = Duration::from_secs(24 * 60 * 60);
/// What is kept on disk never grows past this; the oldest goes first.
const KEPT_AT_MOST: u64 = 200_000_000;
/// The pause between two requests to one site.
const BETWEEN_TWO: Duration = Duration::from_millis(500);
/// The browser a page made for people is asked for as (N24): Safari 26.1 on macOS, as measured on 2026-12-11 (research
/// note 60). Under its handshake Bing, Yahoo and Brave answered with results; under Chrome's, Brave refused.
fn as_safari() -> wreq_util::Emulation {
    wreq_util::Emulation::builder().profile(wreq_util::Profile::Safari26_1).platform(wreq_util::Platform::MacOS).build()
}

/// Who Demido says it is, to every site.
pub fn name() -> String {
    format!("DemidoStudio/{} (+https://github.com/elpideus/demido-studio)", crate::VERSION)
}

/// Where the built-in search sources are. A test points them at a stand-in.
#[derive(Clone, Debug)]
pub struct Sources {
    /// With `{lang}` where the language goes.
    pub wikipedia: String,
    pub mwmbl: String,
    /// Exa's service for assistants: the whole address.
    pub exa: String,
    /// DuckDuckGo's page for browsers without scripts, and its lighter one.
    pub duckduckgo: String,
    pub duckduckgo_lite: String,
    /// The search engines' own result pages (N24): Bing's, Yahoo's and Brave's.
    pub bing_page: String,
    pub yahoo_page: String,
    pub brave_page: String,
    /// The services asked with the person's key (DECISIONS N17).
    pub brave: String,
    pub exa_api: String,
    pub tavily: String,
    /// The keyed services are stand-ins on this computer: a development build's trial (`DEMIDO_DEV_PROVIDERS`).
    pub keyed_open: bool,
}

impl Default for Sources {
    fn default() -> Self {
        #[allow(unused_mut)]
        let mut sources = Self {
            wikipedia: "https://{lang}.wikipedia.org".into(),
            mwmbl: "https://api.mwmbl.org".into(),
            exa: "https://mcp.exa.ai/mcp".into(),
            duckduckgo: "https://html.duckduckgo.com".into(),
            duckduckgo_lite: "https://lite.duckduckgo.com".into(),
            bing_page: "https://www.bing.com".into(),
            yahoo_page: "https://search.yahoo.com".into(),
            brave_page: "https://search.brave.com".into(),
            brave: "https://api.search.brave.com".into(),
            exa_api: "https://api.exa.ai".into(),
            tavily: "https://api.tavily.com".into(),
            keyed_open: false,
        };
        // A development build can send the searches with a key to the providers' stand-in on this computer
        // (`core/dev/providers-stand-in.py`), to try them without a key or money. A release build has no such
        // switch: where a key is sent is not something to leave open.
        #[cfg(debug_assertions)]
        if let Ok(base) = std::env::var("DEMIDO_DEV_PROVIDERS") {
            let base = base.trim_end_matches('/');
            tracing::warn!("Development build: search services with a key are stand-ins at {base}, not the real ones.");
            (sources.brave, sources.exa_api, sources.tavily, sources.keyed_open) = (format!("{base}/brave"), format!("{base}/exa"), format!("{base}/tavily"), true);
        }
        sources
    }
}

/// Which of the clients a request goes out on.
#[derive(Clone, Copy, PartialEq)]
enum Through {
    /// Only to the public internet.
    Strict,
    /// Also to this computer and its network: for what the person named themselves.
    Open,
    /// Only to the public internet, and only over IPv4: Exa's free service asks for that.
    StrictV4,
    /// Only to the servers a model started in one session (T34), the one the address is of, at every redirect.
    Servers,
}

/// What is sent with a request that is not a plain `GET`.
enum Sent {
    /// A form, as a page's own form would send it. `from` is the page the form stands on.
    Form {
        fields: Vec<(String, String)>,
        from: String,
    },
    Json(String),
}

/// One request.
struct Ask<'a> {
    url: &'a Url,
    through: Through,
    /// What the site said last time, so that it can answer "unchanged".
    if_changed: Option<(&'a Option<String>, &'a Option<String>)>,
    /// The pause between two requests to this site.
    gap: Duration,
    sent: Option<Sent>,
    accept: &'static str,
    /// The person's key for a search service, and the header it goes in. Sent to that service only.
    key: Option<(&'static str, String)>,
}

const ACCEPT_A_PAGE: &str = "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5";

/// What a site sent back.
struct Got {
    status: u16,
    address: Url,
    kind: String,
    etag: Option<String>,
    changed: Option<String>,
    body: Vec<u8>,
    /// The site sent more than is read.
    cut: bool,
}

/// A page as it is kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptPage {
    address: String,
    title: String,
    text: String,
    etag: Option<String>,
    changed: Option<String>,
    /// Said under the text: "the site sent more than is read", "almost nothing without scripts".
    notes: Vec<String>,
    /// The shop's own description of what the page sells, from its product data (`page::product_data`).
    #[serde(default)]
    product: Vec<String>,
    /// The same, with each price as a number: what a monitor compares (`page::offers`).
    #[serde(default)]
    offers: Vec<page::Offer>,
}

/// A page as a model is given it.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    /// Where the page really was, after redirects.
    pub address: String,
    pub title: String,
    /// The words handed to the model.
    pub gave: String,
    /// Nothing was asked of the site: the page was kept from before.
    pub kept: bool,
    /// The page shows almost nothing until its scripts have run: Demido's browser can read it (Z9).
    pub needs_scripts: bool,
}

pub struct Web {
    strict: reqwest::Client,
    /// Also reaches this computer and its network. Used only for an address the person wrote, and only
    /// when the person turned that on.
    open: reqwest::Client,
    /// As `strict`, over IPv4 only.
    strict_v4: reqwest::Client,
    /// Reaches the running servers models started, and nothing else.
    to_servers: reqwest::Client,
    /// Those servers' addresses.
    servers: crate::servers::Open,
    kept_in: Option<PathBuf>,
    /// When each site may next be asked.
    next: Mutex<HashMap<String, Instant>>,
    /// A search source that said it is being asked too much: until when it is left alone, and what it said.
    paused: Mutex<HashMap<&'static str, (Instant, String)>>,
    pub(crate) sources: Sources,
    /// Addresses on this computer that count as the public internet. Only a test fills this, for its stand-in.
    stand_ins: Arc<Vec<String>>,
    /// Where a PDF's text is taken out.
    pdf: pdf::Reader,
    puts: AtomicUsize,
    /// The person's settings, for the name a page is read under (`web.name`). Without them, Demido's.
    settings: Option<Arc<crate::settings::Settings>>,
    /// Asks as Safari does (N24): only the public internet, checked at every redirect, as `strict`; no cookie kept.
    safari: wreq::Client,
}

fn authority(url: &Url) -> String {
    format!("{}:{}", url.host_str().unwrap_or_default(), url.port_or_known_default().unwrap_or(0))
}

/// Why a request on the Safari client failed, in words a model can pass on.
fn why_as_safari(error: &wreq::Error) -> String {
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(e) = source {
        let said = e.to_string();
        if said.contains(guard::NOT_PUBLIC) || said.contains("redirect") && said.contains("not followed") {
            return said;
        }
        source = e.source();
    }
    if error.is_timeout() {
        "the site did not answer in time".into()
    } else if error.is_connect() {
        "the site could not be reached".into()
    } else if error.is_redirect() {
        "the site sent the request round in circles".into()
    } else {
        "the page could not be read".into()
    }
}

/// Why a request failed, in words a model can pass on.
fn why(error: &reqwest::Error) -> String {
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(e) = source {
        let said = e.to_string();
        if said.contains(guard::NOT_PUBLIC) || said.contains("redirect") && said.contains("not followed") {
            return said;
        }
        source = e.source();
    }
    if error.is_timeout() {
        "the site did not answer in time".into()
    } else if error.is_connect() {
        "the site could not be reached".into()
    } else if error.is_redirect() {
        "the site sent the request round in circles".into()
    } else {
        format!("the page could not be read ({})", error.without_url_ref())
    }
}

trait WithoutUrl {
    fn without_url_ref(&self) -> String;
}
impl WithoutUrl for reqwest::Error {
    /// The error's words without the address in them: an address can be long, and it is already known.
    fn without_url_ref(&self) -> String {
        let said = self.to_string();
        match self.url() {
            Some(url) => said.replace(&format!(" for url ({url})"), "").replace(url.as_str(), "the address"),
            None => said,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Web {
    /// `kept_in`: where pages and searches are kept. `None` keeps nothing.
    pub fn new(kept_in: Option<PathBuf>) -> Self {
        #[allow(unused_mut)]
        let mut stand_ins = Vec::new();
        // A development build can read lists of tools and their packages from a stand-in on this computer
        // (`DEMIDO_DEV_TOOLS=127.0.0.1:PORT`, `core/dev/tool-list-trial.sh`). A release build has no such switch.
        #[cfg(debug_assertions)]
        if let Ok(at) = std::env::var("DEMIDO_DEV_TOOLS") {
            tracing::warn!("Development build: {at} on this computer is read as if it were on the internet.");
            stand_ins.push(at);
        }
        Self::with(kept_in, Sources::default(), stand_ins)
    }

    /// The same, taking a PDF's text out in a process of its own, `<program> pdf-text`, when `program` is
    /// Demido's own (in a test it is the test, and stays here).
    pub fn reading_pdfs_apart(mut self, program: Option<PathBuf>) -> Self {
        if let Some(program) = program.filter(|p| p.file_stem().is_some_and(|s| s == "demido")) {
            self.pdf = pdf::Reader::Apart(program);
        }
        self
    }

    /// With the search sources somewhere else, and with addresses on this computer that count as public: for
    /// a test and its stand-in.
    pub fn with(kept_in: Option<PathBuf>, sources: Sources, stand_ins: Vec<String>) -> Self {
        let stand_ins = Arc::new(stand_ins);
        let checked = stand_ins.clone();
        let builder = || reqwest::Client::builder().user_agent(name()).connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(25)).referer(false);
        // The same rules for both strict clients: every redirect is checked like a first address.
        let checking = |checked: Arc<Vec<String>>| {
            reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= 5 {
                    return attempt.error("a redirect was not followed: the site sent the request on more than five times");
                }
                let next = attempt.url();
                if !matches!(next.scheme(), "http" | "https") || !next.username().is_empty() || next.password().is_some() {
                    return attempt.error("a redirect was not followed: it led to an address that is not read");
                }
                if guard::is_local(next) && !checked.contains(&authority(next)) {
                    let said = format!("a redirect was not followed: it led to {}, which {}", next.host_str().unwrap_or_default(), guard::NOT_PUBLIC);
                    return attempt.error(said);
                }
                // A test stays with its stand-in.
                if !checked.is_empty() && !checked.contains(&authority(next)) {
                    return attempt.error("a redirect was not followed: a test does not reach the internet");
                }
                attempt.follow()
            })
        };
        // A name is looked up into public numbers only. The stand-in of a test is on this computer, so a
        // test's client looks names up as usual; every other check stays.
        let public_only = |client: reqwest::ClientBuilder| if stand_ins.is_empty() { client.dns_resolver(Arc::new(guard::PublicOnly)) } else { client };
        // The Safari client holds to the same rules at every redirect.
        let checking_as_safari = |checked: Arc<Vec<String>>| {
            wreq::redirect::Policy::custom(move |attempt| {
                if attempt.previous.len() > 5 {
                    return attempt.error("a redirect was not followed: the site sent the request on more than five times");
                }
                let Ok(next) = Url::parse(&attempt.uri.to_string()) else {
                    return attempt.error("a redirect was not followed: it led to an address that is not read");
                };
                if !matches!(next.scheme(), "http" | "https") || !next.username().is_empty() || next.password().is_some() {
                    return attempt.error("a redirect was not followed: it led to an address that is not read");
                }
                if guard::is_local(&next) && !checked.contains(&authority(&next)) {
                    let said = format!("a redirect was not followed: it led to {}, which {}", next.host_str().unwrap_or_default(), guard::NOT_PUBLIC);
                    return attempt.error(said);
                }
                if !checked.is_empty() && !checked.contains(&authority(&next)) {
                    return attempt.error("a redirect was not followed: a test does not reach the internet");
                }
                attempt.follow()
            })
        };
        let safari = wreq::Client::builder().emulation(as_safari()).connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(25)).redirect(checking_as_safari(checked.clone()));
        let safari = if stand_ins.is_empty() { safari.dns_resolver(Arc::new(guard::PublicOnlyForSafari)) } else { safari };
        let strict = public_only(builder().redirect(checking(checked.clone())));
        let strict_v4 = public_only(builder().redirect(checking(checked)).local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)));
        let open = builder().redirect(reqwest::redirect::Policy::limited(5));
        let web = Self {
            strict: strict.build().expect("a client can be made"),
            open: open.build().expect("a client can be made"),
            strict_v4: strict_v4.build().expect("a client can be made"),
            to_servers: Self::to_servers(crate::servers::Open::default()),
            servers: crate::servers::Open::default(),
            kept_in,
            next: Mutex::default(),
            paused: Mutex::default(),
            sources,
            stand_ins,
            pdf: pdf::Reader::Here,
            puts: AtomicUsize::new(0),
            settings: None,
            safari: safari.build().expect("a client can be made"),
        };
        web.sweep();
        web
    }

    /// The same, reading the running servers models started (T34).
    pub fn with_servers(mut self, servers: crate::servers::Open) -> Self {
        self.to_servers = Self::to_servers(servers.clone());
        self.servers = servers;
        self
    }

    /// The client that reads them. A server can read the whole folder, and could send whoever reads its page on to an
    /// address with what it read in it: so a redirect is followed only to a server of the same session.
    fn to_servers(servers: crate::servers::Open) -> reqwest::Client {
        let checked = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("a redirect was not followed: the server sent the request on more than five times");
            }
            let of = attempt.previous().first().and_then(|first| servers.session_at(first));
            if of.is_some() && servers.session_at(attempt.url()) == of {
                return attempt.follow();
            }
            let said = format!("a redirect was not followed: the server sent it on to {}, which is not one of this session's servers", attempt.url().host_str().unwrap_or_default());
            attempt.error(said)
        });
        reqwest::Client::builder()
            .user_agent(name())
            .no_proxy()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(25))
            .referer(false)
            .redirect(checked)
            .dns_resolver(Arc::new(guard::OnlyHere))
            .build()
            .expect("a client can be made")
    }

    /// With the person's settings, for the name pages are read under (DECISIONS N22, N24).
    pub fn with_settings(mut self, settings: Arc<crate::settings::Settings>) -> Self {
        self.settings = Some(settings);
        self
    }

    /// Whether a page is read under a browser's name: the person's choice (`web.name`).
    fn as_a_browser(&self) -> bool {
        self.settings.as_ref().is_some_and(|s| s.value::<String>("web.name").is_ok_and(|v| v == "browser"))
    }

    /// Forgets that a service with a key refused, so that a new key is tried at once.
    pub fn fresh_key(&self, service: Keyed) {
        self.paused.lock().expect("not poisoned").retain(|name, _| !name.starts_with(service.name()));
    }

    /// Whether an address is refused for being on this computer or its network.
    fn is_local(&self, url: &Url) -> bool {
        guard::is_local(url) && !self.stand_ins.contains(&authority(url))
    }

    // ----- what is kept ---------------------------------------------------------------------------------

    fn file_of(&self, kind: &str, key: &str) -> Option<PathBuf> {
        let name = hex(&Sha256::digest(key.as_bytes())[..16]);
        self.kept_in.as_ref().map(|dir| dir.join(format!("{kind}-{name}.json")))
    }

    /// What was kept under a key, and how old it is.
    fn kept<T: DeserializeOwned>(&self, kind: &str, key: &str) -> Option<(Duration, T)> {
        let file = self.file_of(kind, key)?;
        let age = std::fs::metadata(&file).ok()?.modified().ok().and_then(|at| SystemTime::now().duration_since(at).ok()).unwrap_or(Duration::MAX);
        Some((age, serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?))
    }

    fn keep<T: Serialize>(&self, kind: &str, key: &str, value: &T) {
        let Some(file) = self.file_of(kind, key) else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Written beside and then moved into place, so that a half-written file is never read.
        let beside = file.with_extension("part");
        if serde_json::to_vec(value).ok().and_then(|bytes| std::fs::write(&beside, bytes).ok()).is_some() {
            let _ = std::fs::rename(&beside, &file);
        }
        if self.puts.fetch_add(1, Ordering::Relaxed) % 100 == 99 {
            self.sweep();
        }
    }

    /// Removes the oldest of what is kept until it is well under the limit.
    fn sweep(&self) {
        let Some(dir) = &self.kept_in else { return };
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut files: Vec<(SystemTime, u64, PathBuf)> =
            entries.filter_map(|e| e.ok()).filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path()))).collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= KEPT_AT_MOST {
            return;
        }
        files.sort();
        for (_, size, path) in files {
            if total <= KEPT_AT_MOST * 3 / 4 {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }

    // ----- asking a site --------------------------------------------------------------------------------

    /// Waits until this site may be asked again, and books the next turn.
    async fn turn_for(&self, url: &Url, gap: Duration) {
        let at = {
            let mut next = self.next.lock().expect("not poisoned");
            let now = Instant::now();
            let at = next.get(&authority(url)).copied().filter(|at| *at > now).unwrap_or(now);
            next.insert(authority(url), at + gap);
            at
        };
        tokio::time::sleep_until(at.into()).await;
    }

    /// One `GET` of a page made for people: under a browser's name when the person chose that (N22).
    async fn get_page(&self, url: &Url, through: Through, if_changed: Option<(&Option<String>, &Option<String>)>, gap: Duration, stop: &AtomicBool) -> Result<Got, String> {
        let ask = Ask { url, through, if_changed, gap, sent: None, accept: ACCEPT_A_PAGE, key: None };
        self.send_as(ask, self.as_a_browser(), stop).await
    }

    /// One `GET`, under Demido's name. `if_changed`: what the site said last time, so that it can answer "unchanged".
    async fn get(&self, url: &Url, open: bool, if_changed: Option<(&Option<String>, &Option<String>)>, gap: Duration, stop: &AtomicBool) -> Result<Got, String> {
        self.send(Ask { url, through: if open { Through::Open } else { Through::Strict }, if_changed, gap, sent: None, accept: ACCEPT_A_PAGE, key: None }, stop).await
    }

    /// One request, of whatever kind, under Demido's name, and what came back.
    async fn send(&self, ask: Ask<'_>, stop: &AtomicBool) -> Result<Got, String> {
        self.send_as(ask, false, stop).await
    }

    /// One request on the Safari client (N24), and what came back: a page made for people, a form sent from one, or a
    /// search engine's result page. `jar`: cookies for this one search only (Yahoo sets one on a redirect before its
    /// results, as it does for a browser), dropped after; else none is sent or kept. `follow`: whether a redirect is
    /// followed, or its address handed back (Brave's links to its results).
    async fn send_as_safari(&self, ask: Ask<'_>, jar: Option<Arc<wreq::cookie::Jar>>, follow: bool, stop: &AtomicBool) -> Result<Got, String> {
        use futures_util::StreamExt;
        let url = ask.url;
        if !self.stand_ins.is_empty() && !self.stand_ins.contains(&authority(url)) {
            return Err("a test does not reach the internet".into());
        }
        self.turn_for(url, ask.gap).await;
        let mut request = match ask.sent {
            None => self.safari.get(url.as_str()),
            Some(Sent::Json(body)) => self.safari.post(url.as_str()).header("content-type", "application/json").body(body),
            Some(Sent::Form { fields, from }) => {
                let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish();
                self.safari.post(url.as_str()).header("content-type", "application/x-www-form-urlencoded").header("referer", from).header("origin", url.origin().ascii_serialization()).body(body)
            }
        };
        request = request.header("accept-language", crate::browser::accept_language());
        if let Some(jar) = jar {
            request = request.cookie_provider(jar);
        }
        if !follow {
            request = request.redirect(wreq::redirect::Policy::none());
        }
        if let Some((etag, changed)) = ask.if_changed {
            if let Some(etag) = etag {
                request = request.header("if-none-match", etag.as_str());
            }
            if let Some(changed) = changed {
                request = request.header("if-modified-since", changed.as_str());
            }
        }
        let stopped = async {
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let read = async {
            let response = request.send().await.map_err(|e| why_as_safari(&e))?;
            let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
            let address = Url::parse(&response.uri().to_string()).map_err(|_| "the page's address could not be read".to_string())?;
            let (status, kind, etag, changed) = (response.status().as_u16(), header("content-type").unwrap_or_default().to_ascii_lowercase(), header("etag"), header("last-modified"));
            // Where a redirect that was not followed leads: kept as the address it gave.
            let address = match (follow, header("location")) {
                (false, Some(location)) if (300..400).contains(&status) => address.join(&location).unwrap_or(address),
                _ => address,
            };
            let most = if kind.starts_with("application/pdf") { MOST_PDF_BYTES } else { MOST_BYTES };
            let (mut body, mut cut) = (Vec::new(), false);
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| why_as_safari(&e))?;
                let room = most - body.len();
                if chunk.len() > room {
                    body.extend_from_slice(&chunk[..room]);
                    cut = true;
                    break;
                }
                body.extend_from_slice(&chunk);
            }
            Ok(Got { status, address, kind, etag, changed, body, cut })
        };
        tokio::select! {
            got = read => got,
            _ = stopped => Err("it was stopped".into()),
        }
    }

    /// One request, and what came back. `as_a_browser`: as Safari asks for a page it is told to open, or sends a form
    /// from a page (N24): on the Safari client, with the person's languages. Never with a key, and never to this
    /// computer or its network (`Through::Open`, `Through::Servers`), which are asked under Demido's name.
    async fn send_as(&self, ask: Ask<'_>, as_a_browser: bool, stop: &AtomicBool) -> Result<Got, String> {
        let url = ask.url;
        // A test stays with its stand-in, whatever address turns up in what it reads.
        if !matches!(ask.through, Through::Open | Through::Servers) && !self.stand_ins.is_empty() && !self.stand_ins.contains(&authority(url)) {
            return Err("a test does not reach the internet".into());
        }
        if as_a_browser && ask.key.is_none() && ask.through == Through::Strict {
            return self.send_as_safari(ask, None, true, stop).await;
        }
        self.turn_for(url, ask.gap).await;
        let client = match ask.through {
            Through::Strict => &self.strict,
            Through::Open => &self.open,
            Through::StrictV4 => &self.strict_v4,
            Through::Servers => &self.to_servers,
        };
        let mut request = match ask.sent {
            None => client.get(url.clone()),
            Some(Sent::Json(body)) => client.post(url.clone()).header("content-type", "application/json").body(body),
            Some(Sent::Form { fields, from }) => {
                let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish();
                client.post(url.clone()).header("content-type", "application/x-www-form-urlencoded").header("referer", from).body(body)
            }
        };
        request = request.header("accept", ask.accept);
        if let Some((name, value)) = ask.key {
            let mut value = reqwest::header::HeaderValue::from_str(&value).map_err(|_| "the key has characters a request cannot carry".to_string())?;
            value.set_sensitive(true);
            request = request.header(name, value);
        }
        if let Some((etag, changed)) = ask.if_changed {
            if let Some(etag) = etag {
                request = request.header("if-none-match", etag);
            }
            if let Some(changed) = changed {
                request = request.header("if-modified-since", changed);
            }
        }
        let stopped = async {
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let read = async {
            let mut response = request.send().await.map_err(|e| why(&e))?;
            let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
            let (status, address, kind, etag, changed) =
                (response.status().as_u16(), response.url().clone(), header("content-type").unwrap_or_default().to_ascii_lowercase(), header("etag"), header("last-modified"));
            let (mut body, mut cut) = (Vec::new(), false);
            let most = if kind.starts_with("application/pdf") {
                MOST_PDF_BYTES
            } else if kind.starts_with("image/") {
                MOST_PICTURE_BYTES
            } else {
                MOST_BYTES
            };
            while let Some(chunk) = response.chunk().await.map_err(|e| why(&e))? {
                let room = most - body.len();
                if chunk.len() > room {
                    body.extend_from_slice(&chunk[..room]);
                    cut = true;
                    break;
                }
                body.extend_from_slice(&chunk);
            }
            Ok(Got { status, address, kind, etag, changed, body, cut })
        };
        tokio::select! {
            got = read => got,
            _ = stopped => Err("it was stopped".into()),
        }
    }

    /// Whether the site lets programs read this page. A site whose `robots.txt` cannot be had does not
    /// keep one page from being read for a person who asked for it.
    async fn allowed_by_site(&self, url: &Url, open: bool, stop: &AtomicBool) -> bool {
        let Ok(at) = url.join("/robots.txt") else { return true };
        let rules = match self.kept::<String>("robots", at.as_str()) {
            Some((age, text)) if age < ROBOTS_ARE_FRESH => text,
            _ => {
                let text = match self.get(&at, open, None, BETWEEN_TWO, stop).await {
                    Ok(got) if got.status == 200 && !got.kind.contains("html") => String::from_utf8_lossy(&got.body).into_owned(),
                    // No such file, or no answer: no rules.
                    _ => String::new(),
                };
                self.keep("robots", at.as_str(), &text);
                text
            }
        };
        let path = match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_string(),
        };
        robots::Robots::read(&rules).allows(&path)
    }

    /// A PDF's text, taken out as a page's is (N15): for a file the person shows a model (I26).
    pub(crate) async fn pdf_text(&self, bytes: Vec<u8>) -> Result<String, String> {
        pdf::read(bytes, &self.pdf).await
    }

    /// The bytes at an address, of any kind, at most `most`: for a tool's update (C11), a wallpaper's picture (I12).
    /// Only the public internet, under Demido's name, as every request.
    pub(crate) async fn fetch_bytes(&self, written: &str, most: usize) -> Result<Vec<u8>, String> {
        let url = guard::address(written)?;
        if self.is_local(&url) {
            return Err(format!("{} {}", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
        }
        let stop = AtomicBool::new(false);
        let got = self.send(Ask { url: &url, through: Through::Strict, if_changed: None, gap: BETWEEN_TWO, sent: None, accept: "*/*", key: None }, &stop).await?;
        if got.status != 200 {
            return Err(format!("the server answered {}", got.status));
        }
        if got.cut || got.body.len() > most {
            return Err(format!("it is larger than {} MB", most / 1_000_000));
        }
        Ok(got.body)
    }

    /// As `fetch_bytes`, asking the server whether it changed since `etag`: `None` when it said it did not; else the
    /// bytes and the server's new ETag (a list of tools, C19, kept between reads).
    pub(crate) async fn fetch_if_changed(&self, written: &str, etag: Option<&str>, most: usize) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let url = guard::address(written)?;
        if self.is_local(&url) {
            return Err(format!("{} {}", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
        }
        let stop = AtomicBool::new(false);
        let (tag, none) = (etag.map(str::to_string), None);
        let got = self.send(Ask { url: &url, through: Through::Strict, if_changed: Some((&tag, &none)), gap: BETWEEN_TWO, sent: None, accept: "*/*", key: None }, &stop).await?;
        if got.status == 304 && etag.is_some() {
            return Ok(None);
        }
        if got.status != 200 {
            return Err(format!("the server answered {}", got.status));
        }
        if got.cut || got.body.len() > most {
            return Err(format!("it is larger than {} MB", most / 1_000_000));
        }
        Ok(Some((got.body, got.etag)))
    }

    /// A request an app makes to one of the sites the person let it reach (DECISIONS I16): the public internet only,
    /// through the same client as every request, with no cookie and none of the person's keys; only the headers an API
    /// needs. Its answer, at most `most` bytes: the status, its type, and its bytes.
    pub(crate) async fn for_an_app(&self, url: &Url, method: &str, headers: &[(String, String)], body: Option<String>, most: usize) -> Result<(u16, String, Vec<u8>), String> {
        if self.is_local(url) {
            return Err(format!("{} {}", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
        }
        if !self.stand_ins.is_empty() && !self.stand_ins.contains(&authority(url)) {
            return Err("a test does not reach the internet".into());
        }
        let method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
            .ok()
            .filter(|m| matches!(m.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE"))
            .ok_or("an app may GET, POST, PUT, PATCH or DELETE")?;
        self.turn_for(url, Duration::from_millis(200)).await;
        let mut request = self.strict.request(method, url.clone());
        for (name, value) in headers.iter().take(12) {
            let lower = name.to_ascii_lowercase();
            let refused = matches!(lower.as_str(), "cookie" | "host" | "origin" | "referer" | "connection" | "content-length" | "transfer-encoding" | "user-agent")
                || lower.starts_with("proxy-")
                || lower.starts_with("sec-")
                || !lower.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            if refused {
                return Err(format!("an app does not set the header \"{name}\""));
            }
            request = request.header(lower, reqwest::header::HeaderValue::from_str(value).map_err(|_| format!("the header \"{name}\" has characters a request cannot carry"))?);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        let mut response = request.send().await.map_err(|e| why(&e))?;
        if response.url().host_str() != url.host_str() {
            return Err(format!("{} sent the request on to {}, which this app may not reach", url.host_str().unwrap_or_default(), response.url().host_str().unwrap_or("another site")));
        }
        let status = response.status().as_u16();
        let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| why(&e))? {
            if bytes.len() + chunk.len() > most {
                return Err(format!("the answer is larger than {} MB", most / 1_000_000));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((status, kind, bytes))
    }

    /// Whether the site lets programs read this page (its `robots.txt`): for Demido's browser too (Z4).
    pub(crate) async fn allowed(&self, url: &Url, stop: &AtomicBool) -> bool {
        self.is_local(url) || self.allowed_by_site(url, false, stop).await
    }

    /// A page's HTML as Demido's browser has it after the page's scripts ran, as a model is given a page:
    /// its title, and the parts of its text that match what was asked (Z5).
    pub(crate) async fn told_html(&self, html: &str, address: &str, about: &str) -> (String, String) {
        let (raw, for_page) = (html.to_string(), address.to_string());
        let Ok((found, product)) = tokio::task::spawn_blocking(move || (page::readable(&raw, &for_page), page::product_data(&raw))).await else {
            return (String::new(), format!("Address: {address}\n\n(The page could not be taken apart.)"));
        };
        let mut text = found.text;
        if let Some((at, _)) = text.char_indices().nth(MOST_TEXT) {
            text.truncate(at);
        }
        let page = KeptPage { address: address.into(), title: found.title.clone(), text, etag: None, changed: None, notes: Vec::new(), product, offers: Vec::new() };
        (found.title, told(&page, about, false).gave)
    }

    // ----- reading a page -------------------------------------------------------------------------------

    /// The text of the page at an address, cut to what was asked `about`. `may_be_local`: the person wrote
    /// this address and turned on reading from this computer and its network, or it is a server's of the session.
    pub async fn read(&self, written: &str, about: &str, may_be_local: bool, stop: &AtomicBool) -> Result<Read, String> {
        let (page, kept) = self.page(written, may_be_local, stop).await?;
        Ok(told(&page, about, kept))
    }

    /// The whole readable text of the page at an address, from what is kept or from the site. The second
    /// value says that the site was not asked for the page itself.
    async fn page(&self, written: &str, may_be_local: bool, stop: &AtomicBool) -> Result<(KeptPage, bool), String> {
        let mut url = guard::address(written)?;
        url.set_fragment(None);
        let local = self.is_local(&url);
        if local && !may_be_local {
            return Err(format!("{} {}, and that is not read", url.host_str().unwrap_or_default(), guard::NOT_PUBLIC));
        }
        let key = url.as_str().to_string();
        let before = self.kept::<KeptPage>("page", &key);
        // A page on this computer is always asked for again: it is often a server being worked on (T34).
        if let Some((age, page)) = &before
            && *age < PAGE_IS_FRESH
            && !local
        {
            return Ok((page.clone(), true));
        }
        if !local && !self.allowed_by_site(&url, false, stop).await {
            return Err("the site asks programs not to read this page (its robots.txt), so it was not read".into());
        }
        let if_changed = before.as_ref().map(|(_, page)| (&page.etag, &page.changed)).filter(|(etag, changed)| etag.is_some() || changed.is_some());
        let through = match local {
            true if self.servers.session_at(&url).is_some() => Through::Servers,
            true => Through::Open,
            false => Through::Strict,
        };
        let got = self.get_page(&url, through, if_changed, BETWEEN_TWO, stop).await?;
        if got.status == 304
            && let Some((_, page)) = before
        {
            // Unchanged: what was kept is as good as new.
            self.keep("page", &key, &page);
            return Ok((page, true));
        }
        // A check its scripts run first: for Demido's browser, which runs them (N24). Not kept: the page is what counts.
        if a_script_check(got.status, &got.kind, &got.body) {
            let page = KeptPage {
                address: got.address.to_string(),
                title: String::new(),
                text: String::new(),
                etag: None,
                changed: None,
                notes: vec![SCRIPT_CHECK.into(), NEEDS_SCRIPTS.into()],
                product: Vec::new(),
                offers: Vec::new(),
            };
            return Ok((page, false));
        }
        if !(200..300).contains(&got.status) {
            return Err(match got.status {
                401 | 403 => format!("the site refused ({}): the page is not open to programs, or needs signing in", got.status),
                404 | 410 => format!("there is no page at that address ({})", got.status),
                429 => "the site says it is being asked too often (429)".into(),
                500..=599 => format!("the site has a problem of its own ({})", got.status),
                other => format!("the site answered {other}"),
            });
        }
        let page = self.as_text(got).await?;
        self.keep("page", &key, &page);
        Ok((page, false))
    }

    /// What a site sent, as a page of text. `Err` for what is not text.
    async fn as_text(&self, got: Got) -> Result<KeptPage, String> {
        let kind = got.kind.split(';').next().unwrap_or_default().trim().to_string();
        let looks_like_html = || got.body.iter().take(600).copied().skip_while(u8::is_ascii_whitespace).take(15).collect::<Vec<u8>>().to_ascii_lowercase().starts_with(b"<");
        let is_html = kind.contains("html") || (kind.is_empty() && looks_like_html());
        let is_text = kind.starts_with("text/")
            || kind.is_empty()
            || ["application/json", "application/xml", "application/ld+json", "application/javascript"].contains(&kind.as_str())
            || kind.ends_with("+json")
            || kind.ends_with("+xml");
        if kind == "application/pdf" || got.body.starts_with(b"%PDF-") {
            if got.cut {
                return Err(format!("the PDF is larger than {} MB, the most read", MOST_PDF_BYTES / 1_000_000));
            }
            let text = pdf::read(got.body, &self.pdf).await?;
            let address = got.address.to_string();
            let title = got.address.path_segments().and_then(|mut s| s.next_back().map(str::to_string)).filter(|s| !s.is_empty()).unwrap_or_default();
            let mut text = text;
            if let Some((at, _)) = text.char_indices().nth(MOST_TEXT) {
                text.truncate(at);
            }
            // Said as Demido's, not the file's: told "A PDF: its text only", a real model (Qwen3 4B) passed it
            // on as something the PDF said.
            let notes = vec!["Demido's note: this is a PDF, and only its text was read, without its pictures or its layout.".to_string()];
            return Ok(KeptPage { address, title, text, etag: got.etag, changed: got.changed, notes, product: Vec::new(), offers: Vec::new() });
        }
        if !is_html && !is_text {
            return Err(format!("this is not a page of text (it is {kind})"));
        }
        // The page says how it is written: in the header, or for HTML near its top. Otherwise UTF-8.
        let labelled = got.kind.split("charset=").nth(1).map(|c| c.trim_matches(['"', '\'', ' ', ';']).to_string()).or_else(|| {
            let top = String::from_utf8_lossy(&got.body[..got.body.len().min(2048)]).to_ascii_lowercase();
            top.split("charset=").nth(1).map(|c| c.trim_start_matches(['"', '\'']).chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect())
        });
        let encoding = labelled.and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes())).unwrap_or(encoding_rs::UTF_8);
        let (raw, _, _) = encoding.decode(&got.body);
        let (raw, address) = (raw.into_owned(), got.address.to_string());
        let mut notes = Vec::new();
        if got.cut {
            notes.push(format!("The site sent more than {} MB; only the first {} MB were read.", MOST_BYTES / 1_000_000, MOST_BYTES / 1_000_000));
        }
        let (mut product, mut offers) = (Vec::new(), Vec::new());
        let (title, mut text) = if is_html {
            let scripts = raw.matches("<script").count();
            let for_page = address.clone();
            // Taking a page apart is work for a thread of its own.
            let (found, data, priced) = tokio::task::spawn_blocking(move || (page::readable(&raw, &for_page), page::product_data(&raw), page::offers(&raw)))
                .await
                .map_err(|_| "the page could not be taken apart".to_string())?;
            (product, offers) = (data, priced);
            if found.text.chars().count() < 200 && scripts >= 3 {
                notes.push(NEEDS_SCRIPTS.into());
            }
            (found.title, found.text)
        } else {
            (String::new(), raw.replace('\r', ""))
        };
        if let Some((at, _)) = text.char_indices().nth(MOST_TEXT) {
            text.truncate(at);
        }
        Ok(KeptPage { address, title, text, etag: got.etag, changed: got.changed, notes, product, offers })
    }

    /// The whole text at an address, as it was sent, when it is not a page of HTML (a theme file, a JSON file): read as
    /// `read` reads a page, the public internet only, the site's rules, the cache. The first value is where it really was.
    pub async fn whole(&self, written: &str, may_be_local: bool, stop: &AtomicBool) -> Result<(String, String), String> {
        let (page, _) = self.page(written, may_be_local, stop).await?;
        Ok((page.address, page.text))
    }

    /// The shop's own offers on the page at an address, with their prices as numbers, for a monitor (J5):
    /// read by code from the product data the page publishes, never by a model. The page is read as
    /// `read` reads it: the public internet only, the site's rules, the cache. Also where it really was.
    pub async fn offers(&self, written: &str, may_be_local: bool, stop: &AtomicBool) -> Result<(Vec<page::Offer>, String), String> {
        let (page, _) = self.page(written, may_be_local, stop).await?;
        Ok((page.offers, page.address))
    }
}

/// A kept page as a model is given it: where it is, its title, the parts that matter, and what was left out.
fn told(page: &KeptPage, about: &str, kept: bool) -> Read {
    let given = page::passages(&page.text, about, MOST_OF_A_PAGE);
    let mut gave = String::new();
    if !page.title.is_empty() {
        gave.push_str(&format!("Page: {}\n", page.title));
    }
    gave.push_str(&format!("Address: {}\n\n", page.address));
    // Always given, whatever was asked: the price and the stock the shop itself publishes.
    if !page.product.is_empty() {
        gave.push_str(&format!("The shop's own product data, from the page's description for search engines:\n{}\n\n", page.product.join("\n")));
    }
    gave.push_str(if given.text.is_empty() { "(The page has no text.)" } else { &given.text });
    if given.cut {
        let all = page.text.chars().count();
        gave.push_str(&if given.chosen {
            format!("\n\n(The page is longer: {all} characters. These are the parts that match what was asked.)")
        } else {
            format!("\n\n(The page is longer: {all} characters. This is its start.)")
        });
    }
    for note in &page.notes {
        gave.push_str(&format!("\n\n({note})"));
    }
    Read { address: page.address.clone(), title: page.title.clone(), gave, kept, needs_scripts: page.notes.iter().any(|n| n == NEEDS_SCRIPTS) }
}

#[cfg(test)]
pub(crate) mod tests;
