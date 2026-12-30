//! Apps: windows a model makes when the person asks, or the person adds from a file (DECISIONS I14 to I16; research
//! note 48, wave F). An app is a page and what it asks of Demido, nothing more: it runs in a frame of no origin of its
//! own, under a policy that lets it reach nothing by itself, and it asks Demido for what it needs through Demido's own
//! messages (`demido.use(name)`), never MCP's: what an app needs is Demido's (its own data, the person's models, their
//! sessions, chosen sites), not a tool server's.
//!
//! What it may ask for:
//! - `storage`: data of its own, kept by the core (at most `MOST_DATA`);
//! - `models`: one of the person's models, asked a question;
//! - `sessions`: the titles of the person's sessions, to open one, or to start one with words in its message box (never
//!   sent by the app);
//! - `notify`: a notice in Demido's window;
//! - `network`, with the sites it names: requests to those sites only, through Demido, on the public internet only.
//!
//! Each is granted by the person when the app is added, and may be taken back. A version that asks for more is asked
//! for again. Every version is kept, so that any can be gone back to. Kept in `apps/<id>/`: `app.json` (which version,
//! what is granted), `v<n>.json` (each version, checked), `data.json` (its storage).

pub mod review;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::{Error, Result, files, now_ms};

pub const FORMAT: &str = "demido-app/1";
/// The largest page an app may be.
pub const MOST_PAGE: usize = 400 * 1024;
/// The longest name.
const MOST_NAME: usize = 40;
/// The most data an app may keep.
pub const MOST_DATA: usize = 5_000_000;

/// What an app may ask for, each with what it means for the person.
pub const ASKS: [(&str, &str); 5] = [
    ("storage", "Keep data of its own in Demido"),
    ("models", "Ask your models questions (a model at a provider costs money)"),
    ("sessions", "See the titles of your sessions, open one, or start one with words in its message box"),
    ("notify", "Show notices in Demido's window"),
    ("network", "Reach the sites it names, through Demido"),
];

/// The icons an app may have in the dock: Lucide's, by name.
pub const ICONS: [&str; 72] = [
    "app-window",
    "layout-grid",
    "layout-dashboard",
    "calendar",
    "calendar-check",
    "square-check",
    "list-todo",
    "list",
    "notebook",
    "notebook-pen",
    "book-open",
    "calculator",
    "timer",
    "clock",
    "alarm-clock",
    "chart-line",
    "chart-bar",
    "chart-pie",
    "music",
    "image",
    "camera",
    "map",
    "map-pin",
    "globe",
    "compass",
    "gamepad-2",
    "dice-5",
    "puzzle",
    "heart",
    "star",
    "sparkles",
    "wallet",
    "piggy-bank",
    "shopping-cart",
    "receipt",
    "cloud",
    "cloud-sun",
    "sun",
    "moon",
    "leaf",
    "flower-2",
    "dumbbell",
    "utensils",
    "coffee",
    "plane",
    "car",
    "bike",
    "message-square",
    "mail",
    "terminal",
    "code",
    "database",
    "folder",
    "file-text",
    "pen-tool",
    "palette",
    "brain",
    "bot",
    "rocket",
    "trophy",
    "flag",
    "bell",
    "graduation-cap",
    "briefcase",
    "house",
    "users",
    "kanban",
    "table",
    "languages",
    "newspaper",
    "lightbulb",
    "target",
];

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !s.starts_with('-')
}

/// An id made from a name: `Habit tracker` → `habit-tracker`.
pub fn id_from(name: &str) -> String {
    let mut id = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.ends_with('-') && !id.is_empty() {
            id.push('-');
        }
    }
    let id: String = id.trim_end_matches('-').chars().take(40).collect();
    if id.is_empty() { "app".into() } else { id }
}

fn text(v: &Value, key: &str, most: usize, needed: bool) -> Result<String> {
    match v.get(key) {
        Some(Value::String(s)) if s.trim().chars().count() <= most && (!needed || !s.trim().is_empty()) => Ok(s.trim().to_string()),
        None | Some(Value::Null) if !needed => Ok(String::new()),
        None | Some(Value::Null) => Err(Error::Invalid(format!("The app has no {key}."))),
        Some(Value::String(s)) if s.trim().is_empty() => Err(Error::Invalid(format!("The app's {key} is empty."))),
        Some(Value::String(_)) => Err(Error::Invalid(format!("The app's {key} is too long: it may have {most} characters at most."))),
        Some(_) => Err(Error::Invalid(format!("The app's {key} is not written as text."))),
    }
}

/// A list of short texts in an app's file, if it has it. One that is something else is said, not passed over: it may be
/// what the app needs.
fn list<'a>(v: &'a Value, key: &str) -> Result<Vec<&'a str>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(all)) if all.iter().all(Value::is_string) => Ok(all.iter().filter_map(Value::as_str).collect()),
        Some(_) => Err(Error::Invalid(format!("What the app's file says it needs (\"{key}\") is not a list of texts, so Demido cannot read it."))),
    }
}

/// A site an app may reach: a name on the public internet, never a number or this computer.
pub(crate) fn is_site(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|part| !part.is_empty() && part.len() <= 63 && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        && !s.split('.').all(|p| p.chars().all(|c| c.is_ascii_digit()))
        && !matches!(s, "localhost" | "localhost.localdomain")
        && !s.ends_with(".local")
        && !s.ends_with(".localhost")
        && !s.ends_with(".internal")
}

/// An app as given, checked, and kept only in what Demido reads of it.
pub fn check(v: &Value) -> Result<Value> {
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) {
        let newer = v.get("format").and_then(Value::as_str).is_some_and(|f| f.starts_with("demido-app/"));
        return Err(Error::Invalid(if newer {
            "This app was made for a newer Demido. Update Demido, then add it again.".into()
        } else {
            "This file is not a Demido app. An app's file is one that Demido saved: open the app's page in Apps and choose \"Save as a file\".".into()
        }));
    }
    let name = text(v, "name", MOST_NAME, true)?;
    let id = match v.get("id").and_then(Value::as_str) {
        Some(id) if is_id(id) => id.to_string(),
        Some(_) => return Err(Error::Invalid("The app's file gives it an id that cannot be used: one has small letters, digits and -, at most 40 of them.".into())),
        None => id_from(&name),
    };
    let icon = v.get("icon").and_then(Value::as_str).filter(|i| ICONS.contains(i)).unwrap_or("app-window");
    let mut asks: Vec<String> = Vec::new();
    for a in list(v, "asks")? {
        let a = a.trim().to_lowercase();
        if !ASKS.iter().any(|(k, _)| *k == a) {
            return Err(Error::Invalid(format!(
                "The app asks for \"{}\", which Demido does not have. An app may ask for: {}.",
                a.chars().take(60).collect::<String>(),
                ASKS.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")
            )));
        }
        if !asks.contains(&a) {
            asks.push(a);
        }
    }
    let mut sites: Vec<String> = Vec::new();
    for s in list(v, "sites")? {
        let s = s.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_lowercase();
        if !is_site(&s) {
            return Err(Error::Invalid(format!(
                "The app wants to reach \"{}\". An app may reach only sites on the internet, each by its name, such as api.example.org.",
                s.chars().take(80).collect::<String>()
            )));
        }
        if !sites.contains(&s) {
            sites.push(s);
        }
    }
    if sites.len() > 10 {
        return Err(Error::Invalid("The app wants to reach more than 10 sites, the most an app may.".into()));
    }
    if !asks.iter().any(|a| a == "storage") && v.get("page").and_then(Value::as_str).is_some_and(|p| p.contains("localStorage")) {
        asks.push("storage".into());
    }
    match (asks.iter().any(|a| a == "network"), sites.is_empty()) {
        (true, true) => return Err(Error::Invalid("The app wants to use the internet, and its \"sites\" do not say where: it must name each site it reaches.".into())),
        (false, false) => asks.push("network".into()),
        _ => {}
    }
    let page = match v.get("page") {
        Some(Value::String(p)) if !p.trim().is_empty() && p.len() <= MOST_PAGE => p.clone(),
        Some(Value::String(p)) if p.len() > MOST_PAGE => {
            return Err(Error::Invalid(format!("The app's page is too large: it may have {} kB at most, and this one has {}.", MOST_PAGE / 1024, p.len().div_ceil(1024))));
        }
        _ => return Err(Error::Invalid("The app has no page: there is nothing in it to show.".into())),
    };
    let size = |k: &str, lo: u64, hi: u64| v.get(k).and_then(Value::as_u64).map(|n| n.clamp(lo, hi));
    Ok(json!({
        "format": FORMAT,
        "id": id,
        "name": name,
        "description": text(v, "description", 300, false)?,
        "icon": icon,
        "asks": asks,
        "sites": sites,
        "width": size("width", 320, 2400),
        "height": size("height", 240, 1600),
        "page": page,
    }))
}

/// What an app needs granted, one by one: each of its asks, and `network:<site>` for each site in place of `network`.
pub fn needs(app: &Value) -> Vec<String> {
    let mut out: Vec<String> = app["asks"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|a| *a != "network").map(str::to_string).collect();
    out.extend(app["sites"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|s| format!("network:{s}")));
    out
}

/// Each need, in the person's words.
pub fn said(need: &str) -> String {
    match need.strip_prefix("network:") {
        Some(site) => format!("Reach {site}, through Demido"),
        None => ASKS.iter().find(|(k, _)| *k == need).map(|(_, s)| (*s).to_string()).unwrap_or_else(|| need.to_string()),
    }
}

/// The page as the frame is given it: Demido's bridge first, so that `demido.use` is there before the app's own scripts.
/// `kept`: the app's own data, where it may keep any; its `localStorage` begins with that.
pub fn served(page: &str, kept: Option<&BTreeMap<String, Value>>) -> String {
    let lower = page.to_ascii_lowercase();
    let after = |tag: &str| lower.find(tag).and_then(|at| lower[at..].find('>').map(|end| at + end + 1));
    let at = after("<head").or_else(|| after("<html")).or_else(|| after("<!doctype")).unwrap_or(0);
    let texts = kept.map(|all| all.iter().filter_map(|(k, v)| v.as_str().map(|v| [k.as_str(), v])).collect::<Vec<_>>());
    // Inside a script, where only `<` could end it.
    let bridge = format!("<script>{}</script>", BRIDGE.replacen("__BOX__", BOX, 1).replacen("__FAULTS__", FAULTS, 1).replacen("__KEPT__", &json!(texts).to_string().replace('<', "\\u003c"), 1));
    format!("{}{bridge}{}", &page[..at], &page[at..])
}

/// A store as a browser's own `localStorage` is, for a page in a frame of no origin, which has none and stops where it
/// touches it. Pages are written with it all the same, by models above all (DECISIONS I64). `first`: what is in it at
/// first; `changed`: hears each key that changed.
pub const BOX: &str = r#"const box = (first, changed) => {
  const all = new Map(first);
  const own = {
    getItem: (k) => all.get(String(k)) ?? null,
    setItem: (k, v) => { k = String(k); all.set(k, String(v)); changed(k, all); },
    removeItem: (k) => { k = String(k); if (all.delete(k)) changed(k, all); },
    clear: () => { for (const k of [...all.keys()]) own.removeItem(k); },
    key: (i) => [...all.keys()][i] ?? null,
  };
  return new Proxy(own, {
    get: (_, k) => k === "length" ? all.size : k in own ? own[k] : all.get(k),
    set: (_, k, v) => { own.setItem(k, v); return true; },
    has: (_, k) => k === "length" || k in own || all.has(k),
    deleteProperty: (_, k) => { own.removeItem(k); return true; },
    ownKeys: () => [...all.keys()],
    getOwnPropertyDescriptor: (_, k) => all.has(k) ? { value: all.get(k), writable: true, enumerable: true, configurable: true } : undefined,
  });
};"#;

/// What a page does not catch, told to the window that holds it: the first five, as the browser words them.
pub const FAULTS: &str = r#"let faults = 0;
const fault = (why) => { const text = String(why ?? "").replace(/^Uncaught /, "").slice(0, 300); if (text && !text.startsWith("ResizeObserver loop") && faults++ < 5) parent.postMessage({ demido: 1, fault: text }, "*"); };
addEventListener("error", (e) => fault(e.message));
addEventListener("unhandledrejection", (e) => fault(e.reason?.message ?? e.reason));"#;

/// What an app's page is given: `demido.use(name)`, which answers with that part of Demido when it was granted, or
/// `null`. Messages go to the window that holds the frame, which checks each against what was granted; the core checks
/// again. Demido's colours come with the first answer, and again when they change, as CSS variables of Demido's own
/// names (`--d-color-bg-canvas`, …). The keys that are Demido's own (its search, asking, its windows) are Demido's in
/// an app too: they are passed on, and the app does not hear them.
///
/// Its `localStorage` (`BOX`) begins with what the app keeps, and each change is passed on as the app's own data. What a
/// page does not catch is told to the window, which shows it.
pub const BRIDGE: &str = r#"(() => {
"use strict";
const waiting = new Map(); let n = 0, keys = null;
const call = (method, params) => new Promise((resolve, reject) => { const id = ++n; waiting.set(id, { resolve, reject }); parent.postMessage({ demido: 1, id, method, params: params ?? {} }, "*"); });
const paint = (look) => { if (!look) return; const root = document.documentElement; for (const [k, v] of Object.entries(look.tokens || {})) root.style.setProperty(k, v); root.dataset.mode = look.mode; root.style.colorScheme = look.mode; };
addEventListener("message", (e) => {
  if (e.source !== parent || !e.data || e.data.demido !== 1) return;
  if (e.data.look) paint(e.data.look);
  const w = waiting.get(e.data.id); if (!w) return; waiting.delete(e.data.id);
  if (e.data.error) w.reject(new Error(e.data.error)); else w.resolve(e.data.result);
});
addEventListener("keydown", (e) => {
  if (!e.isTrusted || !(e.ctrlKey || e.metaKey) || e.getModifierState("AltGraph") || !(keys?.[e.altKey ? "alt" : e.shiftKey ? "shift" : "alone"] || []).includes(e.key.toLowerCase())) return;
  e.preventDefault(); e.stopImmediatePropagation();
  parent.postMessage({ demido: 1, key: { key: e.key, ctrlKey: e.ctrlKey, metaKey: e.metaKey, altKey: e.altKey, shiftKey: e.shiftKey } }, "*");
}, true);
__BOX__
const kept = __KEPT__;
const keep = (k, all) => { if (kept) all.has(k) ? call("storage.set", { key: k, value: all.get(k) }) : call("storage.remove", { key: k }); };
Object.defineProperty(window, "localStorage", { value: box(kept ?? [], keep) });
Object.defineProperty(window, "sessionStorage", { value: box([], () => {}) });
__FAULTS__
const parts = {
  storage: Object.freeze({ get: (key) => call("storage.get", { key }), set: (key, value) => call("storage.set", { key, value }), remove: (key) => call("storage.remove", { key }), keys: () => call("storage.keys") }),
  models: Object.freeze({ ask: (prompt, options) => call("models.ask", Object.assign({ prompt }, options || {})) }),
  sessions: Object.freeze({ list: () => call("sessions.list"), open: (id) => call("sessions.open", { id }), start: (text) => call("sessions.start", { text }) }),
  notify: Object.freeze({ show: (text) => call("notify.show", { text: String(text) }) }),
  network: Object.freeze({ fetch: (url, init) => call("network.fetch", { url: String(url), method: init && init.method, headers: init && init.headers, body: init && init.body }) }),
};
const hello = call("hello").then((h) => { paint(h.look); keys = h.keys; return h; });
Object.defineProperty(window, "demido", { value: Object.freeze({
  use: async (name) => ((await hello).granted || []).some((g) => g === name || g.startsWith(name + ":")) ? (parts[name] || null) : null,
  app: hello.then((h) => h.app),
}), writable: false, configurable: false });
})();"#;

/// An app, as listed.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct AppSummary {
    pub id: String,
    pub name: String,
    /// What it calls itself, where the person gave it another name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_name: Option<String>,
    pub description: String,
    pub icon: String,
    pub version: u32,
    pub versions: u32,
    /// What it needs: its asks, with `network:<site>` for each site.
    pub needs: Vec<String>,
    /// What the person granted of those.
    pub granted: Vec<String>,
    pub in_dock: bool,
    /// Where it came from, in words: a model's session, a file.
    pub from: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub added_at: i64,
    pub changed_at: i64,
}

/// What Demido keeps of an app beside its versions.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    current: u32,
    latest: u32,
    granted: Vec<String>,
    in_dock: bool,
    from: String,
    added_at: i64,
    changed_at: i64,
    /// The name the person gave it. It stays when the app changes, until something gives it a name again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    called: Option<String>,
}

pub struct Apps {
    dir: PathBuf,
    /// One change at a time to what is kept of an app, and to its data.
    writing: Mutex<()>,
}

impl Apps {
    pub fn new(home: &Path) -> Self {
        Self { dir: home.join("apps"), writing: Mutex::new(()) }
    }

    fn at(&self, id: &str) -> Result<PathBuf> {
        if !is_id(id) {
            return Err(Error::NotFound("There is no app by that name.".into()));
        }
        Ok(self.dir.join(id))
    }

    fn kept(&self, id: &str) -> Result<Kept> {
        let dir = self.at(id)?;
        let file = dir.join("app.json");
        if let Some(kept) = files::read_json_or_aside(&file) {
            return Ok(kept);
        }
        // Without it, or with one that was cut short: what the app is made of is all in its versions, so it is not
        // lost. Only what it was granted is, and the person grants that again.
        let of = |name: &str| name.strip_prefix('v')?.strip_suffix(".json")?.parse::<u32>().ok();
        let versions: Vec<u32> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| of(&e.file_name().to_string_lossy())).collect();
        let latest = versions.into_iter().max().ok_or_else(|| Error::NotFound("There is no app by that name.".into()))?;
        let at = std::fs::metadata(dir.join(format!("v{latest}.json"))).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        let kept = Kept { current: latest, latest, granted: Vec::new(), in_dock: true, from: String::new(), added_at: at, changed_at: at, called: None };
        self.keep(id, &kept)?;
        Ok(kept)
    }

    fn keep(&self, id: &str, kept: &Kept) -> Result<()> {
        files::write(&self.at(id)?.join("app.json"), serde_json::to_vec_pretty(kept)?)?;
        Ok(())
    }

    fn one_at_a_time(&self) -> std::sync::MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A version of an app, whole.
    pub fn version(&self, id: &str, n: u32) -> Result<Value> {
        let app: Value = files::read_json(&self.at(id)?.join(format!("v{n}.json")))?.ok_or_else(|| Error::NotFound(format!("The app has no version {n}.")))?;
        check(&app)
    }

    /// The version in use, whole. When its file is damaged, the newest that can be read is in use instead: an app that was
    /// not shown at all would seem lost, with all that the person keeps in it, and nobody could take it back a version.
    fn in_use(&self, id: &str, kept: &mut Kept) -> Result<Value> {
        let why = match self.version(id, kept.current) {
            Ok(app) => return Ok(app),
            Err(why) => why,
        };
        let Some((n, app)) = (1..=kept.latest).rev().find_map(|n| Some((n, self.version(id, n).ok()?))) else { return Err(why) };
        tracing::warn!("{id} is used as its version {n} was: {why}");
        kept.current = n;
        Ok(app)
    }

    /// The version in use, whole, under the name the person gave it.
    pub fn get(&self, id: &str) -> Result<Value> {
        let mut kept = self.kept(id)?;
        let mut app = self.in_use(id, &mut kept)?;
        if let Some(name) = kept.called {
            app["name"] = json!(name);
        }
        Ok(app)
    }

    pub fn summary(&self, id: &str) -> Result<AppSummary> {
        let mut kept = self.kept(id)?;
        let app = self.in_use(id, &mut kept)?;
        let needs = needs(&app);
        let s = |k: &str| app[k].as_str().unwrap_or_default().to_string();
        let size = |k: &str| app[k].as_u64().map(|n| n as u32);
        Ok(AppSummary {
            id: id.to_string(),
            own_name: kept.called.is_some().then(|| s("name")),
            name: kept.called.clone().unwrap_or_else(|| s("name")),
            description: s("description"),
            icon: s("icon"),
            version: kept.current,
            versions: kept.latest,
            granted: kept.granted.iter().filter(|g| needs.contains(g)).cloned().collect(),
            needs,
            in_dock: kept.in_dock,
            from: kept.from.clone(),
            width: size("width"),
            height: size("height"),
            added_at: kept.added_at,
            changed_at: kept.changed_at,
        })
    }

    pub fn list(&self) -> Vec<AppSummary> {
        let mut all: Vec<AppSummary> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(|e| self.summary(&e.file_name().to_string_lossy()).ok()).collect();
        all.sort_by_key(|a| a.name.to_lowercase());
        all
    }

    /// An id for a new app: its own, or one made from its name, with a number when taken.
    pub fn free_id(&self, wanted: &str) -> String {
        let base = if is_id(wanted) { wanted.to_string() } else { id_from(wanted) };
        let mut id = base.clone();
        let mut n = 2;
        while self.dir.join(&id).exists() {
            id = format!("{}-{n}", base.chars().take(36).collect::<String>());
            n += 1;
        }
        id
    }

    /// Adds an app (a new one, under an id of its own), with what the person granted of what it needs.
    pub fn add(&self, given: &Value, granted: &[String], from: &str) -> Result<AppSummary> {
        let mut app = check(given)?;
        let _one = self.one_at_a_time();
        let id = self.free_id(app["id"].as_str().unwrap_or_default());
        app["id"] = json!(id);
        let dir = self.at(&id)?;
        std::fs::create_dir_all(&dir)?;
        files::write(&dir.join("v1.json"), serde_json::to_vec_pretty(&app)?)?;
        let needs = needs(&app);
        let now = now_ms();
        self.keep(
            &id,
            &Kept {
                current: 1,
                latest: 1,
                granted: granted.iter().filter(|g| needs.contains(g)).cloned().collect(),
                in_dock: true,
                from: from.chars().take(200).collect(),
                added_at: now,
                changed_at: now,
                called: None,
            },
        )?;
        self.summary(&id)
    }

    /// A new version of an app, in use at once. What it needs that was granted stays granted; `more` is what the person
    /// granted of the rest.
    pub fn change(&self, id: &str, given: &Value, more: &[String]) -> Result<AppSummary> {
        let _one = self.one_at_a_time();
        let mut kept = self.kept(id)?;
        let mut app = check(given)?;
        app["id"] = json!(id);
        // Changed under the name the person gave it: the version keeps the app's own, and the person's stays over it. Given
        // another one, it is called that.
        if kept.called.as_deref() == app["name"].as_str() {
            app["name"] = self.in_use(id, &mut kept)?["name"].clone();
        } else {
            kept.called = None;
        }
        let n = kept.latest + 1;
        files::write(&self.at(id)?.join(format!("v{n}.json")), serde_json::to_vec_pretty(&app)?)?;
        let needs = needs(&app);
        let mut granted: Vec<String> = Vec::new();
        for g in kept.granted.iter().chain(more).filter(|g| needs.contains(g)) {
            if !granted.contains(g) {
                granted.push(g.clone());
            }
        }
        (kept.current, kept.latest, kept.granted, kept.changed_at) = (n, n, granted, now_ms());
        self.keep(id, &kept)?;
        self.summary(id)
    }

    /// Back (or forward) to a version kept; what it needs that is not granted stays not granted.
    pub fn use_version(&self, id: &str, n: u32) -> Result<AppSummary> {
        let _one = self.one_at_a_time();
        let mut kept = self.kept(id)?;
        let app = self.version(id, n)?;
        let needs = needs(&app);
        kept.granted.retain(|g| needs.contains(g));
        (kept.current, kept.changed_at) = (n, now_ms());
        self.keep(id, &kept)?;
        self.summary(id)
    }

    /// Changes what is granted (only among what it needs), whether it is in the dock, or what it is called (nothing: what
    /// it calls itself).
    pub fn set(&self, id: &str, granted: Option<&[String]>, in_dock: Option<bool>, name: Option<&str>) -> Result<AppSummary> {
        let _one = self.one_at_a_time();
        let mut kept = self.kept(id)?;
        let app = self.in_use(id, &mut kept)?;
        let needs = needs(&app);
        if let Some(name) = name.map(str::trim) {
            if name.chars().count() > MOST_NAME || name.chars().any(char::is_control) {
                return Err(Error::Invalid(format!("An app's name is one line of {MOST_NAME} characters at most.")));
            }
            kept.called = (!name.is_empty() && app["name"] != name).then(|| name.to_string());
        }
        if let Some(g) = granted {
            kept.granted = g.iter().filter(|x| needs.contains(x)).cloned().collect();
        }
        if let Some(d) = in_dock {
            kept.in_dock = d;
        }
        self.keep(id, &kept)?;
        self.summary(id)
    }

    /// Deletes an app: every version, and its data.
    pub fn remove(&self, id: &str) -> Result<AppSummary> {
        let _one = self.one_at_a_time();
        let gone = self.summary(id)?;
        std::fs::remove_dir_all(self.at(id)?)?;
        Ok(gone)
    }

    /// Whether the person granted an app this (`storage`, `models`, `network:<site>`…).
    pub fn granted(&self, id: &str, need: &str) -> bool {
        self.kept(id).is_ok_and(|k| k.granted.iter().any(|g| g == need))
    }

    /// What an app keeps. Data that is there but cannot be read is an error, never no data: an app told it has none
    /// starts afresh, and its first change would be saved over everything the person put in it.
    fn data(&self, id: &str) -> Result<BTreeMap<String, Value>> {
        Ok(files::read_json(&self.at(id)?.join("data.json"))?.unwrap_or_default())
    }

    pub fn data_keys(&self, id: &str) -> Result<Vec<String>> {
        Ok(self.data(id)?.into_keys().collect())
    }

    pub fn data_get(&self, id: &str, key: &str) -> Result<Option<Value>> {
        Ok(self.data(id)?.remove(key))
    }

    /// An app's page as its frame loads it, with what it keeps where it may keep anything. Data that cannot be read is not
    /// there for it, and is never written over (`data_set`).
    pub fn page(&self, id: &str) -> Result<String> {
        let page = self.get(id)?;
        let kept = self.granted(id, "storage").then(|| self.data(id).unwrap_or_default());
        Ok(served(page["page"].as_str().unwrap_or_default(), kept.as_ref()))
    }

    /// Keeps a value, or forgets it (`None`). Refused past `MOST_DATA` in all.
    pub fn data_set(&self, id: &str, key: &str, value: Option<Value>) -> Result<()> {
        if key.is_empty() || key.chars().count() > 200 {
            return Err(Error::Invalid("A key is text of 1 to 200 characters.".into()));
        }
        let _one = self.one_at_a_time();
        let mut data = self.data(id)?;
        match value {
            Some(v) => {
                data.insert(key.to_string(), v);
            }
            None => {
                data.remove(key);
            }
        }
        let bytes = serde_json::to_vec(&data)?;
        if bytes.len() > MOST_DATA {
            return Err(Error::Invalid(format!("An app keeps at most {} MB of data.", MOST_DATA / 1_000_000)));
        }
        files::write(&self.at(id)?.join("data.json"), bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(page: &str, asks: Value, sites: Value) -> Value {
        json!({ "format": FORMAT, "name": "Habit tracker", "icon": "square-check", "asks": asks, "sites": sites, "page": page })
    }

    #[test]
    fn an_app_is_checked_and_what_it_needs_is_said_one_by_one() {
        let ok = check(&app("<p>hi</p>", json!(["storage", "network"]), json!(["https://api.open-meteo.com/"]))).unwrap();
        assert_eq!(ok["id"], "habit-tracker");
        assert_eq!(needs(&ok), ["storage", "network:api.open-meteo.com"]);
        assert!(check(&app("<p>hi</p>", json!(["network"]), json!([]))).is_err(), "network without sites");
        assert!(check(&app("<p>hi</p>", json!(["files"]), json!([]))).is_err(), "not something an app may ask for");
        for site in ["127.0.0.1", "localhost", "printer.local", "x.internal", "a b.org"] {
            assert!(check(&app("<p>hi</p>", json!([]), json!([site]))).is_err(), "{site}");
        }
        assert!(check(&app("", json!([]), json!([]))).is_err(), "a page");
        assert_eq!(check(&json!({ "format": FORMAT, "name": "X", "icon": "<svg>", "page": "x" })).unwrap()["icon"], "app-window", "an icon of the list, or the window");
        assert_eq!(id_from("Mood — & Sleep log!"), "mood-sleep-log");
    }

    #[test]
    fn the_bridge_comes_before_the_apps_own_scripts() {
        let page = served("<!doctype html><html><head><title>A</title><script>go()</script></head><body></body></html>", None);
        let bridge = page.find("Object.defineProperty(window, \"demido\"").unwrap();
        assert!(page.starts_with("<!doctype html><html><head><script>") && bridge < page.find("go()").unwrap());
        assert!(served("<p>bare</p>", None).starts_with("<script>"));
    }

    #[test]
    fn a_page_that_keeps_things_the_browsers_way_asks_for_it_and_gets_what_is_kept() {
        let home = crate::testing::TempDir::new("demido-apps");
        let apps = Apps::new(&home);
        let counts = app("<script>let n = +(localStorage.getItem('count') || 0)</script>", json!([]), json!([]));
        assert_eq!(needs(&check(&counts).unwrap()), ["storage"], "though it did not say so");
        apps.add(&counts, &["storage".into()], "a file").unwrap();
        apps.data_set("habit-tracker", "count", Some(json!("3"))).unwrap();
        apps.data_set("habit-tracker", "note", Some(json!("</script><script>alert(1)"))).unwrap();
        apps.data_set("habit-tracker", "days", Some(json!([1, 2]))).unwrap();
        let page = apps.page("habit-tracker").unwrap();
        assert!(page.contains(r#"kept = [["count","3"],["note","\u003c/script>\u003cscript>alert(1)"]];"#), "its texts, and nothing that ends the script");
        // Not granted: it works, and nothing is given to it or kept.
        apps.set("habit-tracker", Some(&[]), None, None).unwrap();
        assert!(apps.page("habit-tracker").unwrap().contains("kept = null;"));
    }

    #[test]
    fn versions_grants_and_data_are_kept_and_taken_back() {
        let home = crate::testing::TempDir::new("demido-apps");
        let apps = Apps::new(&home);
        let first = apps.add(&app("<p>1</p>", json!(["storage"]), json!([])), &["storage".into(), "models".into()], "a file").unwrap();
        assert_eq!((first.id.as_str(), first.granted.clone()), ("habit-tracker", vec!["storage".to_string()]), "only what it needs is granted");
        assert_eq!(apps.add(&app("<p>x</p>", json!([]), json!([])), &[], "").unwrap().id, "habit-tracker-2", "a name taken gets a number");
        // A version that asks for more: what was granted stays, the rest only as the person says.
        let second = apps.change("habit-tracker", &app("<p>2</p>", json!(["storage", "models"]), json!([])), &[]).unwrap();
        assert_eq!((second.version, second.granted.clone()), (2, vec!["storage".to_string()]));
        assert!(!apps.granted("habit-tracker", "models"));
        assert_eq!(apps.use_version("habit-tracker", 1).unwrap().version, 1);
        assert_eq!(apps.get("habit-tracker").unwrap()["page"], "<p>1</p>");
        apps.data_set("habit-tracker", "days", Some(json!([1, 2, 3]))).unwrap();
        assert_eq!(apps.data_get("habit-tracker", "days").unwrap(), Some(json!([1, 2, 3])));
        assert!(apps.data_set("habit-tracker", "big", Some(json!("x".repeat(MOST_DATA)))).is_err());
        apps.data_set("habit-tracker", "days", None).unwrap();
        assert!(apps.data_keys("habit-tracker").unwrap().is_empty());
        apps.remove("habit-tracker").unwrap();
        assert!(apps.get("habit-tracker").is_err() && apps.list().len() == 1);
        assert!(apps.get("../etc").is_err());
    }

    #[test]
    fn the_name_the_person_gave_an_app_stays_until_it_is_given_another() {
        let home = crate::testing::TempDir::new("demido-apps");
        let apps = Apps::new(&home);
        apps.add(&app("<p>1</p>", json!([]), json!([])), &[], "a file").unwrap();
        let named = apps.set("habit-tracker", None, None, Some("  My days ")).unwrap();
        assert_eq!((named.name.as_str(), named.own_name.as_deref()), ("My days", Some("Habit tracker")));
        assert_eq!(apps.get("habit-tracker").unwrap()["name"], "My days", "it is saved, and found by a model, as the person knows it");
        // A model changes what it was given, name and all: the person's name stays, and is not made the app's own.
        let mut given = apps.get("habit-tracker").unwrap();
        given["page"] = json!("<p>2</p>");
        let changed = apps.change("habit-tracker", &given, &[]).unwrap();
        assert_eq!((changed.version, changed.name.as_str(), changed.own_name.as_deref()), (2, "My days", Some("Habit tracker")));
        assert_eq!(apps.use_version("habit-tracker", 1).unwrap().name, "My days");
        // Asked to name it, it is named.
        given["name"] = json!("Streaks");
        assert_eq!(apps.change("habit-tracker", &given, &[]).map(|a| (a.name, a.own_name)).unwrap(), ("Streaks".into(), None));
        apps.set("habit-tracker", None, None, Some("Mine")).unwrap();
        assert_eq!(apps.set("habit-tracker", None, None, Some("")).unwrap().name, "Streaks", "nothing: its own again");
        assert!(apps.set("habit-tracker", None, None, Some(&"x".repeat(41))).is_err());
    }

    #[test]
    fn what_is_wrong_with_an_apps_file_is_said_in_words() {
        let said = |v: Value| check(&v).unwrap_err().to_string();
        assert!(said(json!({ "name": "x" })).starts_with("This file is not a Demido app."));
        assert!(said(json!({ "format": "demido-app/2" })).contains("newer Demido"));
        assert_eq!(said(json!({ "format": FORMAT })), "The app has no name.");
        assert_eq!(said(json!({ "format": FORMAT, "name": "x".repeat(41) })), "The app's name is too long: it may have 40 characters at most.");
        assert!(said(app("<p>", json!("storage"), json!([]))).contains("not a list"), "not taken as asking for nothing");
        assert_eq!(said(app("<p>", json!(["camera"]), json!([]))), "The app asks for \"camera\", which Demido does not have. An app may ask for: storage, models, sessions, notify, network.");
        assert!(said(app(&"x".repeat(MOST_PAGE + 1), json!([]), json!([]))).contains("400 kB at most, and this one has 401"));
        assert_eq!(said(app(" ", json!([]), json!([]))), "The app has no page: there is nothing in it to show.");
    }

    #[test]
    fn data_that_cannot_be_read_is_said_to_be_so_and_never_written_over() {
        let home = crate::testing::TempDir::new("demido-apps");
        let apps = Apps::new(&home);
        apps.add(&app("<p>1</p>", json!(["storage"]), json!([])), &["storage".into()], "a file").unwrap();
        for n in 0..50 {
            apps.data_set("habit-tracker", &format!("day {n}"), Some(json!("ran"))).unwrap();
        }
        // Cut in half, as a write that was stopped left it before they were whole or not at all.
        let file = home.join("apps/habit-tracker/data.json");
        let whole = std::fs::read(&file).unwrap();
        std::fs::write(&file, &whole[..whole.len() / 2]).unwrap();
        assert!(apps.data_get("habit-tracker", "day 1").is_err() && apps.data_keys("habit-tracker").is_err());
        assert!(apps.data_set("habit-tracker", "day 51", Some(json!("ran"))).is_err());
        assert!(apps.data_set("habit-tracker", "day 1", None).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), &whole[..whole.len() / 2]);
        // The good copy back in its place: everything is there.
        std::fs::write(&file, &whole).unwrap();
        apps.data_set("habit-tracker", "day 51", Some(json!("ran"))).unwrap();
        assert_eq!(apps.data_keys("habit-tracker").unwrap().len(), 51);
    }

    #[test]
    fn an_app_whose_note_is_cut_short_is_still_there_with_nothing_granted() {
        let home = crate::testing::TempDir::new("demido-apps");
        let apps = Apps::new(&home);
        apps.add(&app("<p>1</p>", json!(["storage"]), json!([])), &["storage".into()], "a file").unwrap();
        apps.change("habit-tracker", &app("<p>2</p>", json!(["storage"]), json!([])), &[]).unwrap();
        apps.data_set("habit-tracker", "days", Some(json!(3))).unwrap();
        std::fs::write(home.join("apps/habit-tracker/app.json"), "{\"current\": 2, \"gra").unwrap();
        let there = apps.list();
        assert_eq!((there.len(), there[0].version, there[0].versions, there[0].granted.len()), (1, 2, 2, 0));
        assert!(!apps.granted("habit-tracker", "storage"));
        assert_eq!(apps.data_get("habit-tracker", "days").unwrap(), Some(json!(3)));
        assert!(home.join("apps/habit-tracker/app.json.broken").is_file());
    }

    #[test]
    fn an_app_whose_version_in_use_is_damaged_is_still_there_as_the_one_before_was() {
        let home = crate::testing::TempDir::new("demido-apps");
        let apps = Apps::new(&home);
        apps.add(&app("<p>1</p>", json!(["storage"]), json!([])), &["storage".into()], "a file").unwrap();
        apps.change("habit-tracker", &app("<p>2</p>", json!(["storage"]), json!([])), &[]).unwrap();
        apps.data_set("habit-tracker", "days", Some(json!(3))).unwrap();
        let file = home.join("apps/habit-tracker/v2.json");
        std::fs::write(&file, "{\"format\": \"demido-ap").unwrap();
        let there = apps.list();
        assert_eq!(there.iter().map(|a| (a.version, a.versions, a.granted.len())).collect::<Vec<_>>(), [(1, 2, 1)]);
        assert_eq!(apps.get("habit-tracker").unwrap()["page"], "<p>1</p>");
        assert_eq!(apps.data_get("habit-tracker", "days").unwrap(), Some(json!(3)));
        assert!(std::fs::read_to_string(&file).unwrap().starts_with("{\"format"), "the damaged one is not written over");
        assert_eq!(apps.change("habit-tracker", &app("<p>3</p>", json!(["storage"]), json!([])), &[]).unwrap().version, 3);
        apps.remove("habit-tracker").unwrap();
        assert!(apps.list().is_empty());
    }
}
