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

use crate::{Error, Result, now_ms};

pub const FORMAT: &str = "demido-app/1";
/// The largest page an app may be.
pub const MOST_PAGE: usize = 400 * 1024;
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
        _ => Err(Error::Invalid(format!("An app's \"{key}\" is text of at most {most} characters{}.", if needed { ", and not empty" } else { "" }))),
    }
}

/// A site an app may reach: a name on the public internet, never a number or this computer.
fn is_site(s: &str) -> bool {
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
        return Err(Error::Invalid(format!("That is not a Demido app: its \"format\" is \"{FORMAT}\".")));
    }
    let name = text(v, "name", 40, true)?;
    let id = match v.get("id").and_then(Value::as_str) {
        Some(id) if is_id(id) => id.to_string(),
        Some(_) => return Err(Error::Invalid("An app's \"id\" holds lowercase letters, digits and -, at most 40.".into())),
        None => id_from(&name),
    };
    let icon = v.get("icon").and_then(Value::as_str).filter(|i| ICONS.contains(i)).unwrap_or("app-window");
    let mut asks: Vec<String> = Vec::new();
    for a in v.get("asks").and_then(Value::as_array).into_iter().flatten() {
        let a = a.as_str().unwrap_or_default().trim().to_lowercase();
        if !ASKS.iter().any(|(k, _)| *k == a) {
            return Err(Error::Invalid(format!("An app asks for {}; \"{a}\" is not one of them.", ASKS.iter().map(|(k, _)| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))));
        }
        if !asks.contains(&a) {
            asks.push(a);
        }
    }
    let mut sites: Vec<String> = Vec::new();
    for s in v.get("sites").and_then(Value::as_array).into_iter().flatten() {
        let s = s.as_str().unwrap_or_default().trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_lowercase();
        if !is_site(&s) {
            return Err(Error::Invalid(format!("\"{s}\" is not a site on the public internet: an app names sites by their names, as api.example.org.")));
        }
        if !sites.contains(&s) {
            sites.push(s);
        }
    }
    if sites.len() > 10 {
        return Err(Error::Invalid("An app names at most 10 sites.".into()));
    }
    match (asks.iter().any(|a| a == "network"), sites.is_empty()) {
        (true, true) => return Err(Error::Invalid("An app that asks for \"network\" names the sites it reaches in \"sites\".".into())),
        (false, false) => asks.push("network".into()),
        _ => {}
    }
    let page = match v.get("page") {
        Some(Value::String(p)) if !p.trim().is_empty() && p.len() <= MOST_PAGE => p.clone(),
        _ => return Err(Error::Invalid(format!("An app's \"page\" is its HTML, of at most {} kB.", MOST_PAGE / 1024))),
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
pub fn served(page: &str) -> String {
    let lower = page.to_ascii_lowercase();
    let after = |tag: &str| lower.find(tag).and_then(|at| lower[at..].find('>').map(|end| at + end + 1));
    let at = after("<head").or_else(|| after("<html")).or_else(|| after("<!doctype")).unwrap_or(0);
    let bridge = format!("<script>{}</script>", BRIDGE);
    format!("{}{bridge}{}", &page[..at], &page[at..])
}

/// What an app's page is given: `demido.use(name)`, which answers with that part of Demido when it was granted, or
/// `null`. Messages go to the window that holds the frame, which checks each against what was granted; the core checks
/// again. Demido's colours come with the first answer, and again when they change, as CSS variables of Demido's own
/// names (`--d-color-bg-canvas`, …).
pub const BRIDGE: &str = r#"(() => {
"use strict";
const waiting = new Map(); let n = 0;
const call = (method, params) => new Promise((resolve, reject) => { const id = ++n; waiting.set(id, { resolve, reject }); parent.postMessage({ demido: 1, id, method, params: params ?? {} }, "*"); });
const paint = (look) => { if (!look) return; const root = document.documentElement; for (const [k, v] of Object.entries(look.tokens || {})) root.style.setProperty(k, v); root.dataset.mode = look.mode; root.style.colorScheme = look.mode; };
addEventListener("message", (e) => {
  if (e.source !== parent || !e.data || e.data.demido !== 1) return;
  if (e.data.look) paint(e.data.look);
  const w = waiting.get(e.data.id); if (!w) return; waiting.delete(e.data.id);
  if (e.data.error) w.reject(new Error(e.data.error)); else w.resolve(e.data.result);
});
const parts = {
  storage: Object.freeze({ get: (key) => call("storage.get", { key }), set: (key, value) => call("storage.set", { key, value }), remove: (key) => call("storage.remove", { key }), keys: () => call("storage.keys") }),
  models: Object.freeze({ ask: (prompt, options) => call("models.ask", Object.assign({ prompt }, options || {})) }),
  sessions: Object.freeze({ list: () => call("sessions.list"), open: (id) => call("sessions.open", { id }), start: (text) => call("sessions.start", { text }) }),
  notify: Object.freeze({ show: (text) => call("notify.show", { text: String(text) }) }),
  network: Object.freeze({ fetch: (url, init) => call("network.fetch", { url: String(url), method: init && init.method, headers: init && init.headers, body: init && init.body }) }),
};
const hello = call("hello").then((h) => { paint(h.look); return h; });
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
}

pub struct Apps {
    dir: PathBuf,
    /// One change at a time to an app's data.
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
        let file = self.at(id)?.join("app.json");
        serde_json::from_slice(&std::fs::read(file).map_err(|_| Error::NotFound("There is no app by that name.".into()))?).map_err(|e| Error::Other(e.to_string()))
    }

    fn keep(&self, id: &str, kept: &Kept) -> Result<()> {
        std::fs::write(self.at(id)?.join("app.json"), serde_json::to_vec_pretty(kept)?)?;
        Ok(())
    }

    /// A version of an app, whole.
    pub fn version(&self, id: &str, n: u32) -> Result<Value> {
        let text = std::fs::read(self.at(id)?.join(format!("v{n}.json"))).map_err(|_| Error::NotFound(format!("The app has no version {n}.")))?;
        check(&serde_json::from_slice(&text)?)
    }

    /// The version in use, whole.
    pub fn get(&self, id: &str) -> Result<Value> {
        let kept = self.kept(id)?;
        self.version(id, kept.current)
    }

    pub fn summary(&self, id: &str) -> Result<AppSummary> {
        let kept = self.kept(id)?;
        let app = self.version(id, kept.current)?;
        let s = |k: &str| app[k].as_str().unwrap_or_default().to_string();
        let size = |k: &str| app[k].as_u64().map(|n| n as u32);
        Ok(AppSummary {
            id: id.to_string(),
            name: s("name"),
            description: s("description"),
            icon: s("icon"),
            version: kept.current,
            versions: kept.latest,
            needs: needs(&app),
            granted: kept.granted.clone(),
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
        let id = self.free_id(app["id"].as_str().unwrap_or_default());
        app["id"] = json!(id);
        let dir = self.at(&id)?;
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("v1.json"), serde_json::to_vec_pretty(&app)?)?;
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
            },
        )?;
        self.summary(&id)
    }

    /// A new version of an app, in use at once. What it needs that was granted stays granted; `more` is what the person
    /// granted of the rest.
    pub fn change(&self, id: &str, given: &Value, more: &[String]) -> Result<AppSummary> {
        let mut kept = self.kept(id)?;
        let mut app = check(given)?;
        app["id"] = json!(id);
        let n = kept.latest + 1;
        std::fs::write(self.at(id)?.join(format!("v{n}.json")), serde_json::to_vec_pretty(&app)?)?;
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
        let mut kept = self.kept(id)?;
        let app = self.version(id, n)?;
        let needs = needs(&app);
        kept.granted.retain(|g| needs.contains(g));
        (kept.current, kept.changed_at) = (n, now_ms());
        self.keep(id, &kept)?;
        self.summary(id)
    }

    /// Changes what is granted (only among what it needs), or whether it is in the dock.
    pub fn set(&self, id: &str, granted: Option<&[String]>, in_dock: Option<bool>) -> Result<AppSummary> {
        let mut kept = self.kept(id)?;
        let needs = needs(&self.version(id, kept.current)?);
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
        let gone = self.summary(id)?;
        std::fs::remove_dir_all(self.at(id)?)?;
        Ok(gone)
    }

    /// Whether the person granted an app this (`storage`, `models`, `network:<site>`…).
    pub fn granted(&self, id: &str, need: &str) -> bool {
        self.kept(id).is_ok_and(|k| k.granted.iter().any(|g| g == need))
    }

    fn data(&self, id: &str) -> BTreeMap<String, Value> {
        self.at(id).ok().and_then(|d| std::fs::read(d.join("data.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn data_keys(&self, id: &str) -> Vec<String> {
        self.data(id).into_keys().collect()
    }

    pub fn data_get(&self, id: &str, key: &str) -> Option<Value> {
        self.data(id).remove(key)
    }

    /// Keeps a value, or forgets it (`None`). Refused past `MOST_DATA` in all.
    pub fn data_set(&self, id: &str, key: &str, value: Option<Value>) -> Result<()> {
        if key.is_empty() || key.chars().count() > 200 {
            return Err(Error::Invalid("A key is text of 1 to 200 characters.".into()));
        }
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.data(id);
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
        std::fs::write(self.at(id)?.join("data.json"), bytes)?;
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
        let page = served("<!doctype html><html><head><title>A</title><script>go()</script></head><body></body></html>");
        let bridge = page.find("Object.defineProperty(window, \"demido\"").unwrap();
        assert!(page.starts_with("<!doctype html><html><head><script>") && bridge < page.find("go()").unwrap());
        assert!(served("<p>bare</p>").starts_with("<script>"));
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
        assert_eq!(apps.data_get("habit-tracker", "days"), Some(json!([1, 2, 3])));
        assert!(apps.data_set("habit-tracker", "big", Some(json!("x".repeat(MOST_DATA)))).is_err());
        apps.data_set("habit-tracker", "days", None).unwrap();
        assert!(apps.data_keys("habit-tracker").is_empty());
        apps.remove("habit-tracker").unwrap();
        assert!(apps.get("habit-tracker").is_err() && apps.list().len() == 1);
        assert!(apps.get("../etc").is_err());
    }
}
