//! What the tabs of a running browser do, heard as it happens (DECISIONS Z22, Z23): each tab's requests, what the
//! browser logged of it, and its console and the errors its scripts threw once a model asked for them; the files a
//! page asks for; and what it downloads.
//!
//! Only what pages cannot notice is turned on for every tab: the network (`Network.enable`), the browser's own log
//! (`Log.enable`), and the file chooser held for Demido (`Page.setInterceptFileChooserDialog`). The console and the
//! errors need the `Runtime` domain, which some sites' scripts look for to tell a program from a person (the owner's
//! decision, Z18: Demido's browser does not say it is automated): it is turned on for a tab only when a model asks
//! what that tab did, and then gives back what its console said before too (measured: Chromium 158 says again
//! what it kept). A page's errors cannot be heard from a world of Demido's own: Blink gives them only to the page's.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use utoipa::ToSchema;

use super::boxes::Boxes;
use super::cdp::{self, Cdp, News};
use super::loading::Loading;
use super::sound::Sound;
use crate::events::EventLog;

/// The requests kept for each tab, the newest.
const REQUESTS_KEPT: usize = 300;
/// The lines kept for each tab (console, errors, the browser's log), the newest.
const LINES_KEPT: usize = 200;
/// What the model is given of each, at most.
const REQUESTS_GIVEN: usize = 40;
const LINES_GIVEN: usize = 40;
/// How long after the person's own press, or a model's, a page may open a window: as long as browsers let it.
const OPENS_WITHIN: Duration = Duration::from_secs(5);
/// The windows pages may open at once before they are looked through all together.
const WINDOWS_AT_ONCE: usize = 50;
/// The longest address a tab is sent to, or a page is kept by.
pub(super) const AN_ADDRESS_AT_MOST: usize = 8192;
/// The most of a page's title that is kept.
pub(super) const TITLE_AT_MOST: usize = 300;
/// The largest file a page may download: past it the download is stopped.
pub(super) const DOWNLOAD_AT_MOST: u64 = 2 * 1024 * 1024 * 1024;

/// Run in Demido's own world on each page as it starts, for the person's hands (Z23): whether the page answered a
/// right-click with a menu of its own, and what it put on the clipboard when the person copied. No script of the
/// page's can see or change what it keeps.
pub(super) const WATCH: &str = r#"(() => {
  if (window.__demidoWatching) return;
  window.__demidoWatching = true;
  window.addEventListener('contextmenu', (e) => { window.__demidoMenu = { prevented: e.defaultPrevented, at: Date.now() }; });
  const copied = (e) => {
    let set = '';
    try { set = e.clipboardData ? e.clipboardData.getData('text/plain') : ''; } catch (_) {}
    window.__demidoCopied = { set, prevented: e.defaultPrevented };
  };
  window.addEventListener('copy', copied);
  window.addEventListener('cut', copied);
})()"#;

/// What a page tells Demido that its title changed with, known in Demido's own world alone; and what watches for it there,
/// once for each page: the browser itself says so only now and then. Run where that name is known.
pub(super) const TOLD: &str = "demidoTold";
pub(super) const TITLES: &str = r#"(() => {
  if (window.__demidoTitles) return;
  window.__demidoTitles = true;
  let last = document.title, due = 0;
  const tell = () => { due = 0; if (document.title !== last) { last = document.title; demidoTold(''); } };
  new MutationObserver(() => { due ||= setTimeout(tell, 200); }).observe(document.head || document.documentElement || document, { childList: true, subtree: true, characterData: true });
})()"#;

/// A page's title, when it has one: until it does, the browser calls it by its address.
fn title_of<'a>(title: &'a str, address: &str) -> &'a str {
    let at = url::Url::parse(address).ok();
    let rest = title.strip_prefix("https://").or_else(|| title.strip_prefix("http://")).unwrap_or(title);
    let same = title == address || at.is_some_and(|at| url::Url::parse(&format!("{}://{rest}", at.scheme())).is_ok_and(|t| t == at));
    if same { "" } else { title }
}

/// One request a tab made.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = PageRequest)]
pub struct Request {
    #[serde(skip)]
    id: String,
    method: String,
    address: String,
    /// What it was for, as the browser says: Document, Script, XHR, Fetch, Image…
    kind: String,
    /// What the site answered; `null` while it has not, and when nothing came.
    status: Option<i64>,
    mime: String,
    size: u64,
    /// Why nothing came of it.
    failed: Option<String>,
}

/// What a tab did, for the person: the newest last.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct PageLog {
    pub requests: Vec<Request>,
    /// What the browser said of the page; and its console and the errors of its scripts, once those are heard.
    pub lines: Vec<String>,
    /// Whether its console is heard.
    pub console: bool,
}

/// A tab's journal.
#[derive(Default)]
pub(super) struct Journal {
    requests: VecDeque<Request>,
    /// What the console said, what the page's scripts threw, and what the browser logged, as lines.
    lines: VecDeque<String>,
    /// Whether its page tells of its title (`TITLES`).
    pub(super) titled: bool,
    /// Whether its console is heard (`Runtime` turned on for it).
    pub(super) console: bool,
    /// A file chooser the page opened and nobody answered: its mode, and the field.
    pub(super) chooser: Option<(String, i64)>,
    /// The tab's own frame, and the address of the page in it.
    own: String,
    at: String,
    pub(super) loading: Loading,
    pub(super) boxes: Boxes,
    pub(super) sound: Sound,
    /// What was heard of its loading may not be all: the page is to say itself whether it is there.
    pub(super) unsure: bool,
    /// When the person, or a model, last did something on the page: a page may open one window for it.
    touched: Option<Instant>,
    /// Whether anything was ever done on the page that is there: one that was only looked at asks nothing when it is left.
    pub(super) used: bool,
    /// Where the window goes that the page is opening now; and one it was not let open, for the person to say.
    opening: Option<String>,
    pub(super) not_opened: Option<String>,
    /// When a window was closed before it was heard where it was to go.
    closed_unheard: Option<Instant>,
}

impl Journal {
    fn keep_line(&mut self, line: String) {
        let line: String = line.chars().take(600).collect();
        self.lines.push_back(line);
        while self.lines.len() > LINES_KEPT {
            self.lines.pop_front();
        }
    }

    /// The person, or a model, did something on the page.
    pub(super) fn touch(&mut self) {
        (self.touched, self.used) = (Some(Instant::now()), true);
    }

    pub(super) fn own_frame(&self) -> Option<String> {
        Some(self.own.clone()).filter(|o| !o.is_empty())
    }

    /// Whether the page may open a window now: once for each thing done on it, as browsers have it.
    pub(super) fn may_open_a_window(&mut self) -> bool {
        let may = self.touched.take().is_some_and(|t| t.elapsed() < OPENS_WITHIN);
        if may {
            self.opening = None;
        }
        may
    }

    /// The page opens a window to an address. Whether that window was closed already.
    fn opens(&mut self, address: &str) -> bool {
        self.opening = Some(address.to_string()).filter(|a| a.len() <= AN_ADDRESS_AT_MOST && (a.starts_with("https://") || a.starts_with("http://")));
        let closed = self.closed_unheard.take().is_some_and(|t| t.elapsed() < OPENS_WITHIN);
        if closed {
            self.kept_from_opening();
        }
        closed
    }

    /// A window the page opened by itself was closed: where it was to go, for the person to open it if they want it.
    pub(super) fn kept_from_opening(&mut self) {
        match self.opening.take() {
            Some(address) => self.not_opened = Some(address),
            None => self.closed_unheard = Some(Instant::now()),
        }
    }

    /// Another page is in the tab: what the one before asked for is not asked any more.
    fn another_page(&mut self, at: String) {
        self.at = at;
        self.boxes.gone();
        (self.chooser, self.not_opened, self.used) = (None, None, false);
        self.sound.another_page();
        self.titled = false;
    }

    fn request(&mut self, id: &str) -> Option<&mut Request> {
        self.requests.iter_mut().rev().find(|r| r.id == id)
    }
}

/// A file a page downloaded, or is downloading.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = PageDownload)]
pub struct Download {
    /// The browser's own name for it.
    pub id: String,
    /// Whose tab it came from: a session's id, or `person:` and a profile; empty when that is not known.
    pub owner: String,
    /// The name the site gave it.
    pub name: String,
    pub address: String,
    pub received: u64,
    /// Its size, when the site says it.
    pub total: u64,
    /// `downloading`, `done` or `stopped`.
    pub state: String,
    /// Why it stopped, when it did.
    pub why: Option<String>,
    /// When it started, in milliseconds since 1970.
    pub at: i64,
    /// The tenth of it the window was last told of.
    #[serde(skip)]
    told: u64,
}

#[cfg(test)]
impl Download {
    pub(super) fn done(id: &str, name: &str, size: u64) -> Self {
        Self { id: id.into(), owner: String::new(), name: name.into(), address: String::new(), received: size, total: size, state: "done".into(), why: None, at: crate::now_ms(), told: 10 }
    }
}

/// A window a page opened.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Opened {
    pub(super) target: String,
    /// The tab whose page opened it.
    pub(super) by: String,
    pub(super) context: Option<String>,
}

/// What happened to the tabs since it was last looked at (`follow`): each thing once, however often it changed, so that
/// a page that changes its title without end costs no more than one that does it now and then.
#[derive(Default)]
pub(super) struct Changes {
    /// Tabs with another address or title, by their targets: the newest.
    pub(super) named: HashMap<String, (String, String)>,
    pub(super) opened: Vec<Opened>,
    /// The targets of tabs that are there no more.
    pub(super) gone: Vec<String>,
    /// Pages that came or loaded: they are asked what they are called, and for their icon.
    pub(super) came: HashSet<String>,
    /// Pages with something new for the window: how they load, what they ask.
    pub(super) told: HashSet<String>,
    /// Pages whose sound changed.
    pub(super) sounds: HashSet<String>,
    /// Pages that put a box up; and those of them that the person wants no more of.
    pub(super) boxes: HashMap<String, bool>,
    /// Some of the news was missed: all tabs are to be looked at.
    pub(super) missed: bool,
    /// The browser ended by itself.
    pub(super) ended: bool,
}

/// What every tab of a running browser did, and whose each is.
#[derive(Default)]
pub(super) struct Record {
    /// Each tab's journal, by its page's session.
    pub(super) journals: Mutex<HashMap<String, Journal>>,
    /// Whose a target, a page's session or a frame is: its place's owner.
    pub(super) owners: Mutex<HashMap<String, String>>,
    changes: Mutex<Changes>,
    /// Woken when there are changes.
    pub(super) wake: tokio::sync::Notify,
    boxes: AtomicU64,
    /// Whether this browser was started with sound (Z34).
    pub(super) loud: bool,
}

impl Record {
    pub(super) fn of_one(loud: bool) -> Record {
        Record { loud, ..Record::default() }
    }

    /// Something changed, for `follow` to look at.
    pub(super) fn change(&self, f: impl FnOnce(&mut Changes)) {
        f(&mut self.changes.lock().unwrap_or_else(|e| e.into_inner()));
        self.wake.notify_one();
    }

    pub(super) fn take_changes(&self) -> Changes {
        std::mem::take(&mut self.changes.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// A tab is there: its page's session, its own frame, and whose it is. `loads`: its page was on its way before anything
    /// of it was heard.
    pub(super) fn begins(&self, page: &str, target: &str, owner: &str, loads: bool) {
        self.belongs(&[target, page], owner);
        self.with(page, |j| {
            j.own = target.to_string();
            if loads {
                j.loading.is_as(false);
                j.unsure = true;
            }
        });
    }

    /// The page of a tab, by its target.
    pub(super) fn page_of(&self, target: &str) -> Option<String> {
        self.journals.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(_, j)| !target.is_empty() && j.own == target).map(|(page, _)| page.clone())
    }

    /// Changes how a page's tab stands, and has the window told of it.
    pub(super) fn tell<T>(&self, page: &str, f: impl FnOnce(&mut Journal) -> T) -> T {
        let got = self.with(page, f);
        self.change(|c| {
            c.told.insert(page.to_string());
        });
        got
    }

    /// What happened in a page, as far as its tab's loading goes.
    fn loads(&self, page: &str, method: &str, p: &Value) {
        let changed = self.with(page, |j| {
            let own = std::mem::take(&mut j.own);
            let changed = j.loading.heard(method, p, &own);
            j.own = own;
            changed
        });
        if changed {
            self.change(|c| {
                c.told.insert(page.to_string());
            });
        }
    }

    pub(super) fn owner_of(&self, name: &str) -> Option<String> {
        self.owners.lock().unwrap_or_else(|e| e.into_inner()).get(name).cloned()
    }

    pub(super) fn belongs(&self, names: &[&str], owner: &str) {
        let mut owners = self.owners.lock().unwrap_or_else(|e| e.into_inner());
        for n in names {
            owners.insert(n.to_string(), owner.to_string());
        }
    }

    /// Forgets a tab: its journal, and whose its names were.
    pub(super) fn forget(&self, page: &str, target: &str) {
        self.journals.lock().unwrap_or_else(|e| e.into_inner()).remove(page);
        self.owners.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| k != page && k != target);
    }

    /// Forgets a place: every name that was its, its frames' too.
    pub(super) fn forget_owner(&self, owner: &str, pages: &[String]) {
        let mut journals = self.journals.lock().unwrap_or_else(|e| e.into_inner());
        for p in pages {
            journals.remove(p);
        }
        self.owners.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, v| v != owner);
    }

    pub(super) fn with<T>(&self, page: &str, f: impl FnOnce(&mut Journal) -> T) -> T {
        let mut all = self.journals.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(page.to_string()).or_default())
    }

    /// What a tab did, as the person is given it.
    pub(super) fn log_of(&self, page: &str) -> PageLog {
        self.with(page, |j| PageLog { requests: j.requests.iter().cloned().collect(), lines: j.lines.iter().cloned().collect(), console: j.console })
    }

    /// What a tab did, as the model is given it: the newest requests, then the lines. `words`: only those that hold
    /// them.
    pub(super) fn told(&self, page: &str, words: Option<&str>) -> String {
        let all = self.journals.lock().unwrap_or_else(|e| e.into_inner());
        let empty = Journal::default();
        let j = all.get(page).unwrap_or(&empty);
        let words = words.map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty());
        let holds = |s: &str| words.as_deref().is_none_or(|w| s.to_lowercase().contains(w));
        let requests: Vec<&Request> = j.requests.iter().filter(|r| holds(&r.address) || holds(&r.kind) || r.failed.as_deref().is_some_and(holds)).collect();
        let mut out = String::new();
        if requests.is_empty() {
            out.push_str(if words.is_some() { "No request of this tab holds those words." } else { "This tab has made no request since it opened." });
        } else {
            let shown = &requests[requests.len().saturating_sub(REQUESTS_GIVEN)..];
            out.push_str(&format!("Requests of this tab, the newest {} of {} (method, what came back, kind, size, address):\n", shown.len(), requests.len()));
            for r in shown {
                let came = match (&r.failed, r.status) {
                    (Some(why), _) => format!("failed: {why}"),
                    (None, Some(s)) => s.to_string(),
                    (None, None) => "waiting".into(),
                };
                let size = if r.size > 0 { format!(", {}", crate::tools::files::sized(r.size)) } else { String::new() };
                let mime = if r.mime.is_empty() { String::new() } else { format!(" {}", r.mime) };
                out.push_str(&format!("- {} {came} {}{mime}{size} {}\n", r.method, r.kind, r.address));
            }
        }
        let lines: Vec<&String> = j.lines.iter().filter(|l| holds(l)).collect();
        out.push('\n');
        if lines.is_empty() {
            out.push_str(if words.is_some() { "Nothing in its console or the browser's log holds those words." } else { "Nothing in its console, no error, and nothing in the browser's log." });
        } else {
            let shown = &lines[lines.len().saturating_sub(LINES_GIVEN)..];
            out.push_str(&format!("Its console, the errors its scripts threw, and the browser's log, the newest {} of {}:\n", shown.len(), lines.len()));
            for l in shown {
                out.push_str(&format!("- {l}\n"));
            }
        }
        out.trim_end().to_string()
    }
}

/// An address as it is kept: a `data:` address by its kind alone, anything else cut short.
fn kept_address(address: &str) -> String {
    if let Some(rest) = address.strip_prefix("data:") {
        return format!("data:{}… ({} characters)", rest.split([';', ',']).next().unwrap_or_default(), address.len());
    }
    if address.chars().count() > 300 { format!("{}…", address.chars().take(300).collect::<String>()) } else { address.to_string() }
}

/// A console message's words, from what the console was given.
fn said(args: &Value) -> String {
    args.as_array()
        .map(|all| {
            all.iter()
                .map(|a| match a.get("value") {
                    Some(Value::String(s)) => s.clone(),
                    Some(v) if !v.is_null() => v.to_string(),
                    _ => a.get("description").or_else(|| a.get("unserializableValue")).and_then(Value::as_str).unwrap_or_else(|| a.get("type").and_then(Value::as_str).unwrap_or("?")).to_string(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

/// What there is to know of the tabs themselves: how they load, where they are, which came and went, and what they ask.
fn hear_tabs(record: &Record, page: &str, method: &str, p: &Value) {
    let text = |at: &str| p.pointer(at).and_then(Value::as_str).unwrap_or_default();
    match method {
        "Page.frameStartedNavigating" | "Page.frameStartedLoading" | "Network.loadingFailed" => record.loads(page, method, p),
        "Page.frameNavigated" => {
            // A frame in the page is none of the tab's.
            if record.with(page, |j| (j.own == text("/frame/id")).then(|| j.another_page(text("/frame/url").to_string()))).is_some() {
                record.loads(page, method, p);
                record.change(|c| {
                    c.came.insert(page.to_string());
                    c.told.insert(page.to_string());
                    if record.loud {
                        c.sounds.insert(page.to_string());
                    }
                });
            } else if record.with(page, |j| j.sound.a_frame_went()) {
                record.change(|c| {
                    c.sounds.insert(page.to_string());
                });
            }
        }
        "Page.frameDetached" if record.with(page, |j| j.sound.a_frame_went()) => record.change(|c| {
            c.sounds.insert(page.to_string());
        }),
        m if (m.starts_with("Media.") || m.starts_with("WebAudio.")) && record.with(page, |j| j.sound.hears(m, p)) => record.change(|c| {
            c.sounds.insert(page.to_string());
        }),
        "Page.frameStoppedLoading" => {
            record.loads(page, method, p);
            if record.with(page, |j| j.own == text("/frameId")) {
                record.change(|c| {
                    c.came.insert(page.to_string());
                });
            }
        }
        // It says its title then, which its tab's news does not always carry.
        "Page.domContentEventFired" | "Page.loadEventFired" | "Page.navigatedWithinDocument" if !page.is_empty() => record.change(|c| {
            c.came.insert(page.to_string());
        }),
        "Runtime.bindingCalled" if text("/name") == TOLD => record.change(|c| {
            c.came.insert(page.to_string());
        }),
        "Browser.downloadWillBegin" | "Target.targetCrashed" => {
            let own = text(if method == "Target.targetCrashed" { "/targetId" } else { "/frameId" });
            if let Some(page) = record.page_of(own) {
                record.loads(&page, method, p);
            }
        }
        "Page.windowOpen" => {
            if record.with(page, |j| j.opens(text("/url"))) {
                record.change(|c| {
                    c.told.insert(page.to_string());
                });
            }
        }
        "Page.javascriptDialogOpening" => {
            let id = record.boxes.fetch_add(1, Ordering::Relaxed) + 1;
            let wanted = record.with(page, |j| {
                let at = std::mem::take(&mut j.at);
                let wanted = j.boxes.opens(id, p, &at);
                j.at = at;
                wanted
            });
            record.change(|c| {
                c.boxes.insert(page.to_string(), wanted);
            });
        }
        "Page.javascriptDialogClosed" => record.tell(page, |j| j.boxes.gone()),
        "Target.targetInfoChanged" => {
            // One that is nobody's yet is asked itself, once it is.
            let target = text("/targetInfo/targetId");
            if record.owner_of(target).is_some() {
                record.change(|c| {
                    let address = text("/targetInfo/url");
                    c.named.insert(target.to_string(), (address.to_string(), title_of(text("/targetInfo/title"), address).chars().take(TITLE_AT_MOST).collect()));
                });
            }
        }
        "Target.targetCreated" if text("/targetInfo/type") == "page" && !text("/targetInfo/openerId").is_empty() => record.change(|c| {
            if c.opened.len() >= WINDOWS_AT_ONCE {
                c.missed = true;
                return;
            }
            c.opened.push(Opened {
                target: text("/targetInfo/targetId").to_string(),
                by: text("/targetInfo/openerId").to_string(),
                context: p.pointer("/targetInfo/browserContextId").and_then(Value::as_str).map(str::to_string),
            });
        }),
        "Target.targetDestroyed" if record.owner_of(text("/targetId")).is_some() => record.change(|c| c.gone.push(text("/targetId").to_string())),
        cdp::ENDED => record.change(|c| c.ended = true),
        _ => {}
    }
}

/// Listens to a browser for as long as it runs, keeping what its tabs do and what they download. `cdp`: to stop a
/// download that grows past what Demido keeps.
pub(super) async fn hear(mut news: broadcast::Receiver<News>, record: Arc<Record>, downloads: Arc<Mutex<Vec<Download>>>, events: Arc<EventLog>, cdp: Weak<Cdp>) {
    loop {
        let heard = match news.recv().await {
            Ok(heard) => heard,
            Err(broadcast::error::RecvError::Lagged(_)) => {
                record.change(|c| c.missed = true);
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => return record.change(|c| c.ended = true),
        };
        let page = heard.session.clone().unwrap_or_default();
        let p = &heard.params;
        let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        hear_tabs(&record, &page, &heard.method, p);
        match heard.method.as_str() {
            "Network.requestWillBeSent" => record.with(&page, |j| {
                let id = text("requestId");
                // A redirect is the same request going on: the one before is kept as it ended.
                if let Some(before) = j.request(&id).filter(|_| p.get("redirectResponse").is_some()) {
                    before.status = p.pointer("/redirectResponse/status").and_then(Value::as_i64);
                    before.id = format!("{id} (redirected)");
                }
                j.requests.push_back(Request {
                    id,
                    method: p.pointer("/request/method").and_then(Value::as_str).unwrap_or("GET").to_string(),
                    address: kept_address(p.pointer("/request/url").and_then(Value::as_str).unwrap_or_default()),
                    kind: text("type"),
                    status: None,
                    mime: String::new(),
                    size: 0,
                    failed: None,
                });
                while j.requests.len() > REQUESTS_KEPT {
                    j.requests.pop_front();
                }
            }),
            "Network.responseReceived" => record.with(&page, |j| {
                if let Some(r) = j.request(&text("requestId")) {
                    r.status = p.pointer("/response/status").and_then(Value::as_i64);
                    r.mime = p.pointer("/response/mimeType").and_then(Value::as_str).unwrap_or_default().to_string();
                }
            }),
            "Network.loadingFinished" => record.with(&page, |j| {
                if let Some(r) = j.request(&text("requestId")) {
                    r.size = p.get("encodedDataLength").and_then(Value::as_f64).unwrap_or(0.0) as u64;
                }
            }),
            "Network.loadingFailed" => record.with(&page, |j| {
                if let Some(r) = j.request(&text("requestId")) {
                    let why = p.get("blockedReason").and_then(Value::as_str).map(|b| format!("blocked ({b})")).unwrap_or_else(|| text("errorText"));
                    r.failed = Some(if p.get("canceled").and_then(Value::as_bool) == Some(true) { "cancelled".into() } else { why });
                }
            }),
            "Log.entryAdded" => record.with(&page, |j| {
                let entry = &p["entry"];
                let (level, source, words) = (entry["level"].as_str().unwrap_or("info"), entry["source"].as_str().unwrap_or("other"), entry["text"].as_str().unwrap_or_default());
                let at = entry["url"].as_str().filter(|u| !u.is_empty()).map(|u| format!(" ({})", kept_address(u))).unwrap_or_default();
                j.keep_line(format!("browser, {source} {level}: {words}{at}"));
            }),
            "Runtime.consoleAPICalled" => record.with(&page, |j| {
                j.keep_line(format!("console.{}: {}", text("type"), said(&p["args"])));
            }),
            "Runtime.exceptionThrown" => record.with(&page, |j| {
                let d = &p["exceptionDetails"];
                let what = d.pointer("/exception/description").and_then(Value::as_str).or_else(|| d["text"].as_str()).unwrap_or("an error");
                j.keep_line(format!("thrown: {what}"));
            }),
            // Asked for a file to upload: only the person chooses one (Z23).
            "Page.fileChooserOpened" => {
                let node = p.get("backendNodeId").and_then(Value::as_i64).unwrap_or(0);
                record.tell(&page, |j| j.chooser = Some((text("mode"), node)));
                if let Some(owner) = record.owner_of(&page) {
                    events.tell("browser.files", Some(&owner), json!({ "mode": text("mode") }));
                }
            }
            "Page.frameAttached" => {
                if let Some(owner) = record.owner_of(&page) {
                    record.belongs(&[&text("frameId")], &owner);
                }
            }
            "Browser.downloadWillBegin" => {
                let owner = record.owner_of(&text("frameId")).unwrap_or_default();
                let name = text("suggestedFilename");
                let d = Download {
                    id: text("guid"),
                    owner: owner.clone(),
                    name: if name.trim().is_empty() { "download".into() } else { name },
                    address: kept_address(&text("url")),
                    received: 0,
                    total: 0,
                    state: "downloading".into(),
                    why: None,
                    at: crate::now_ms(),
                    told: 0,
                };
                events.tell("browser.page_download", Some(&owner), json!({ "download": d }));
                if !super::follow::is_private(&owner) {
                    let _ = events.append("browser.page_downloaded", (!owner.is_empty()).then_some(owner.as_str()), json!({ "name": d.name, "address": d.address }));
                }
                downloads.lock().unwrap_or_else(|e| e.into_inner()).push(d);
            }
            "Browser.downloadProgress" => {
                let id = text("guid");
                // Each change goes to the window, but not a word for each piece of a large file: every tenth of it,
                // and the end.
                let changed = {
                    let mut all = downloads.lock().unwrap_or_else(|e| e.into_inner());
                    all.iter_mut().find(|d| d.id == id).map(|d| {
                        d.received = p.get("receivedBytes").and_then(Value::as_f64).unwrap_or(0.0) as u64;
                        d.total = p.get("totalBytes").and_then(Value::as_f64).unwrap_or(0.0) as u64;
                        match text("state").as_str() {
                            "completed" => d.state = "done".into(),
                            "canceled" if d.why.is_none() => (d.state, d.why) = ("stopped".into(), Some("it was stopped".into())),
                            "canceled" => d.state = "stopped".into(),
                            _ => {}
                        }
                        let tenth = (d.received * 10).checked_div(d.total).unwrap_or(d.received / (10 * 1024 * 1024));
                        let tell = d.state != "downloading" || tenth != d.told;
                        d.told = tenth;
                        (d.clone(), tell)
                    })
                };
                let Some((d, tell)) = changed else { continue };
                if d.state == "downloading" && d.received > DOWNLOAD_AT_MOST {
                    downloads
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .iter_mut()
                        .filter(|x| x.id == id)
                        .for_each(|x| x.why = Some(format!("it was larger than Demido keeps ({})", crate::tools::files::sized(DOWNLOAD_AT_MOST))));
                    if let Some(cdp) = cdp.upgrade() {
                        let _ = cdp.call("Browser.cancelDownload", json!({ "guid": id }), None).await;
                    }
                }
                if tell {
                    events.tell("browser.page_download", Some(&d.owner), json!({ "download": d }));
                }
            }
            _ => {}
        }
    }
}

/// Where downloads are kept, and the file of one. A name that is not the browser's own (a GUID) is refused.
pub(super) fn download_file(dir: &std::path::Path, id: &str) -> Option<PathBuf> {
    (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| dir.join(id))
}

#[cfg(test)]
mod tests {
    use super::title_of;

    #[test]
    fn a_page_without_a_title_is_not_called_by_its_address() {
        for (title, address) in [
            ("boats.example/times", "http://boats.example/times"),
            ("https://boats.example", "https://boats.example/"),
            ("https://boats.example/a b", "https://boats.example/a%20b"),
            ("https://bücher.example/x", "https://xn--bcher-kva.example/x"),
            ("about:blank", "about:blank"),
        ] {
            assert_eq!(title_of(title, address), "", "{title}");
        }
        for (title, address) in
            [("Ferry times", "https://boats.example/times"), ("boats.example", "https://boats.example/times"), ("", "https://boats.example/"), ("https://bank.example", "https://boats.example/")]
        {
            assert_eq!(title_of(title, address), title);
        }
    }
}
