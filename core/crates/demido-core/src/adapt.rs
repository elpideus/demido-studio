//! Demido adapts (DECISIONS I21 to I24; research note 48, wave G): the person asks for a change to the window in their
//! own words ("move this button to the bottom right", "add a way to select them all") and a model changes it, while it
//! runs, with no copy of Demido's code and nothing built.
//!
//! The window's build ships its own source beside it (`demido-source.json`). A model finds and reads the part to
//! change, and writes a new version of that one file; the core compiles it (`compile.rs`, oxc, no Node) and the window
//! swaps it in at once (`apps/web/src/app/swap.tsx`). Styles a change adds go in one sheet of its own,
//! `src/styles/changes.css`, after Demido's.
//!
//! Each change keeps the person's words and each file as it was before and after. What the window uses is worked out
//! from Demido's own files and the changes that are on, in order: each change is carried onto the file as it is by then
//! (`merge.rs`), so one change is undone without the others, and the changes are carried onto a new Demido when it
//! comes. A change that no longer fits is set aside, with the person's words, for a model to make again.
//!
//! Kept in `window/changes.json`. Demido's own window, without any change, is always at `/demido/`; `demido changes off`
//! turns them all off from the command line.

pub mod compile;
pub mod merge;
pub mod review;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::themes::audit::Audit;
use crate::{Error, Result, now_ms};

/// The sheet a change adds its styles to: not Demido's, read and changed as a file of the window.
pub const STYLES: &str = "src/styles/changes.css";
/// The longest a file of the window may be made.
const MOST_BYTES: usize = 400_000;
/// The most of a file read at once by a model.
const MOST_READ: usize = 40_000;
/// Within this long, a change the same session makes with the same words of the person's is one change with the last.
const ONE_CHANGE_WITHIN_MS: i64 = 20 * 60 * 1000;

/// The window's source, as its build ships it (apps/web/changeable.ts).
#[derive(Debug, Deserialize)]
pub struct Source {
    /// A mark of all of it: a new one is a new window.
    pub build: String,
    /// The files elements name by number (`data-d`).
    #[serde(default)]
    pub ids: Vec<String>,
    /// Files no change touches.
    #[serde(default)]
    pub fixed: Vec<String>,
    /// What a file may import by name, with the names the window imports from each.
    #[serde(default)]
    pub parts: BTreeMap<String, Vec<String>>,
    pub files: BTreeMap<String, String>,
}

impl Source {
    pub fn read(ui_dir: &Path) -> Option<Source> {
        let bytes = std::fs::read(ui_dir.join("demido-source.json")).ok()?;
        serde_json::from_slice(&bytes).map_err(|e| tracing::warn!("The window's source could not be read: {e}")).ok()
    }
}

/// One file as a change has it.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct FileChange {
    pub path: String,
    /// As it was when the change was made; none for a file the change made.
    pub before: Option<String>,
    pub after: String,
}

/// A change to the window.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Change {
    pub n: u32,
    /// The person's words that asked for it.
    pub said: String,
    /// What the model says it changed.
    pub summary: String,
    /// The model that made it.
    pub by: String,
    pub session: Option<String>,
    pub made_at: i64,
    pub changed_at: i64,
    /// The window it was made on (its build's mark).
    pub build: String,
    pub files: Vec<FileChange>,
    /// `on`, `off` (undone), `failed` (it broke as it was drawn, and was turned off) or `unsettled` (it no longer fits
    /// the window: Demido's own changed where it did).
    pub state: String,
    pub why: Option<String>,
    pub review: Audit,
    /// Still being made: the turn of the session making it has not ended, and the window does not use it yet, so that
    /// it never shows half made.
    #[serde(default)]
    pub making: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    #[serde(default = "yes")]
    on: bool,
    #[serde(default)]
    next: u32,
    /// The window the changes were last carried onto.
    #[serde(default)]
    build: String,
    #[serde(default)]
    changes: Vec<Change>,
}

fn yes() -> bool {
    true
}

/// A file of the window as the window loads it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct WindowFile {
    pub path: String,
    /// Where its compiled module is.
    pub url: String,
    pub change: u32,
}

/// What the window uses: the changed files, compiled, and the styles changes added.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct WindowNow {
    pub on: bool,
    pub build: Option<String>,
    pub files: Vec<WindowFile>,
    pub css: String,
}

/// A file as a change touches it, for the person.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Touched {
    pub path: String,
    /// Lines it adds and takes away.
    pub added: usize,
    pub removed: usize,
    pub new: bool,
}

/// A change, as the Changes window shows it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Shown {
    pub n: u32,
    pub said: String,
    pub summary: String,
    pub by: String,
    pub session: Option<String>,
    pub made_at: i64,
    pub changed_at: i64,
    pub state: String,
    pub why: Option<String>,
    pub review: Audit,
    pub files: Vec<Touched>,
    /// Made on an older window, and carried onto this one.
    pub carried: bool,
    /// Still being made: shown in the window when its session's turn ends.
    pub making: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Listed {
    /// Whether the changes are used at all.
    pub on: bool,
    /// Whether this Demido has its window's source, without which nothing can be changed.
    pub can: bool,
    pub build: Option<String>,
    /// Newest first.
    pub changes: Vec<Shown>,
}

/// A window open on the desktop, as the window tells it, for a model to know what "this window" is.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Open {
    /// The app it shows: a feature's id ("files").
    pub app: String,
    pub title: String,
    /// Where inside the app.
    pub path: String,
    /// In front of the others.
    pub front: bool,
}

/// A change to one file, worked out and checked, not kept yet.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub path: String,
    /// The file as the edit was made on it; none when the edit makes it.
    pub was: Option<String>,
    pub after: String,
    /// The change it is part of, when it goes on from the last one.
    pub joins: Option<u32>,
    /// Demido's reading of the change as a whole.
    pub review: Audit,
    /// The edit, as a unified diff.
    pub diff: String,
}

/// What a model gives to change a file.
pub enum Edit {
    Whole(String),
    Find { find: String, replace: String },
}

/// The window as the changes make it: each changed file, with the change it is from, and the changes that did not fit.
struct Replayed {
    files: BTreeMap<String, (String, u32)>,
    stuck: Vec<(u32, String)>,
}

fn replay(source: &Source, changes: &[Change], without: Option<u32>, with: Option<u32>) -> Replayed {
    let mut files: BTreeMap<String, (String, u32)> = BTreeMap::new();
    let mut stuck = Vec::new();
    for c in changes {
        let used = (c.state == "on" && Some(c.n) != without) || Some(c.n) == with;
        if !used {
            continue;
        }
        let mut staged = Vec::new();
        let mut problem = None;
        for f in &c.files {
            let now = files.get(&f.path).map(|(t, _)| t.clone()).or_else(|| source.files.get(&f.path).cloned());
            let text = match (&f.before, now) {
                (None, None) => Ok(f.after.clone()),
                (b, n) if b.as_deref() == n.as_deref() => Ok(f.after.clone()),
                (Some(b), Some(n)) => {
                    let (text, conflicts) = merge::merge(b, &n, &f.after, "this change");
                    if conflicts == 0 { Ok(text) } else { Err(format!("{} changed in the same lines since this change was made", f.path)) }
                }
                (None, Some(_)) => Err(format!("{} is there now, and this change made it new", f.path)),
                (Some(_), None) => Err(format!("{} is no longer a file of Demido's window", f.path)),
            };
            match text {
                Ok(t) => staged.push((f.path.clone(), t)),
                Err(e) => {
                    problem = Some(e);
                    break;
                }
            }
        }
        match problem {
            Some(p) => stuck.push((c.n, p)),
            None => {
                for (path, text) in staged {
                    files.insert(path, (text, c.n));
                }
            }
        }
    }
    Replayed { files, stuck }
}

fn diff_of(path: &str, before: Option<&str>, after: &str) -> String {
    similar::TextDiff::from_lines(before.unwrap_or_default(), after).unified_diff().context_radius(3).header(&format!("a/{path}"), &format!("b/{path}")).to_string()
}

/// A path as a model may write it: `apps/web/src/x.tsx`, `./src/x.tsx`, `/src/x.tsx` are `src/x.tsx`.
pub fn tidy_path(path: &str) -> String {
    let p = path.trim().trim_start_matches("./").trim_start_matches('/');
    let p = p.strip_prefix("apps/web/").unwrap_or(p);
    p.to_string()
}

/// What a file says it is: its first comment, in a line.
fn about(text: &str) -> String {
    let t = text.trim_start();
    let body = if let Some(rest) = t.strip_prefix("/*") {
        rest.split("*/").next().unwrap_or_default()
    } else if t.starts_with("//") {
        t.lines().next().unwrap_or_default().trim_start_matches('/')
    } else {
        return String::new();
    };
    let one = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = one.split(". ").next().unwrap_or(&one).trim_end_matches('.');
    first.chars().take(140).collect()
}

/// A changed file's JavaScript, and its mark (where the window loads it).
#[derive(Clone)]
struct Built {
    mark: String,
    js: Arc<String>,
}

pub struct Adapt {
    dir: PathBuf,
    ui: Option<PathBuf>,
    events: Arc<EventLog>,
    lock: Mutex<()>,
    source: Mutex<Option<(std::time::SystemTime, Arc<Source>)>>,
    /// Compiled files, by what they were compiled from.
    built: Mutex<HashMap<String, std::result::Result<Built, Vec<String>>>>,
    /// The same, by mark: what the window asks for.
    by_mark: Mutex<HashMap<String, Arc<String>>>,
    open: Mutex<Vec<Open>>,
}

struct Finding<'a> {
    source: &'a Source,
    now: &'a BTreeMap<String, (String, u32)>,
    also: Option<(&'a str, &'a str)>,
}

impl Finding<'_> {
    fn text(&self, path: &str) -> Option<&str> {
        if let Some((p, t)) = self.also
            && p == path
        {
            return Some(t);
        }
        self.now.get(path).map(|(t, _)| t.as_str()).or_else(|| self.source.files.get(path).map(String::as_str))
    }
}

impl compile::Finds for Finding<'_> {
    fn has(&self, path: &str) -> bool {
        self.text(path).is_some()
    }
    fn exports(&self, path: &str) -> Option<Vec<String>> {
        compile::exports(path, self.text(path)?)
    }
    fn part(&self, name: &str) -> Option<Vec<String>> {
        self.source.parts.get(name).cloned()
    }
    fn parts(&self) -> Vec<String> {
        self.source.parts.keys().cloned().collect()
    }
}

impl Adapt {
    pub fn new(home: &Path, ui: Option<PathBuf>, events: Arc<EventLog>) -> Self {
        Self {
            dir: home.join("window"),
            ui,
            events,
            lock: Mutex::new(()),
            source: Mutex::new(None),
            built: Mutex::new(HashMap::new()),
            by_mark: Mutex::new(HashMap::new()),
            open: Mutex::new(Vec::new()),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("changes.json")
    }

    fn state(&self) -> State {
        std::fs::read(self.file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(State { on: true, ..State::default() })
    }

    fn keep(&self, state: &State) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("changes.json.new");
        std::fs::write(&tmp, serde_json::to_vec_pretty(state)?)?;
        std::fs::rename(&tmp, self.file())?;
        Ok(())
    }

    /// The window's source, read again when its build is replaced.
    pub fn source(&self) -> Option<Arc<Source>> {
        let dir = self.ui.as_ref()?;
        let at = std::fs::metadata(dir.join("demido-source.json")).and_then(|m| m.modified()).ok()?;
        let mut kept = self.source.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((when, s)) = kept.as_ref()
            && *when == at
        {
            return Some(s.clone());
        }
        let s = Arc::new(Source::read(dir)?);
        *kept = Some((at, s.clone()));
        Some(s)
    }

    fn needs_source(&self) -> std::result::Result<Arc<Source>, String> {
        self.source().ok_or_else(|| "This Demido does not have its window's source, so its window cannot be changed here.".to_string())
    }

    fn tell(&self, what: &str, n: Option<u32>, session: Option<&str>, said: Option<&str>) {
        let _ = self.events.append("window.changed", session, json!({ "what": what, "n": n, "said": said }));
    }

    /// Compiles a file, or gives what it was compiled into before.
    fn build(&self, finding: &Finding, path: &str, text: &str) -> std::result::Result<Built, Vec<String>> {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(path.as_bytes());
        h.update([0]);
        h.update(text.as_bytes());
        h.update([0]);
        h.update(finding.source.build.as_bytes());
        // What it may import from the other changed files: their texts.
        for (p, (t, _)) in finding.now {
            if p != path {
                h.update(p.as_bytes());
                h.update(Sha256::digest(t.as_bytes()));
            }
        }
        let key: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if let Some(done) = self.built.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return done.clone();
        }
        let done = compile::compile(path, text, finding).map(|js| {
            let mark: String = Sha256::digest(js.as_bytes()).iter().take(10).map(|b| format!("{b:02x}")).collect();
            Built { mark, js: Arc::new(js) }
        });
        if let Ok(b) = &done {
            self.by_mark.lock().unwrap_or_else(|e| e.into_inner()).insert(b.mark.clone(), b.js.clone());
        }
        self.built.lock().unwrap_or_else(|e| e.into_inner()).insert(key, done.clone());
        done
    }

    /// What the window uses now.
    pub fn window(&self) -> WindowNow {
        let state = self.state();
        let Some(source) = self.source() else { return WindowNow { on: false, build: None, files: Vec::new(), css: String::new() } };
        // A change still being made is not used yet.
        let made: Vec<Change> = state.changes.iter().filter(|c| !c.making).cloned().collect();
        let now = replay(&source, &made, None, None).files;
        let finding = Finding { source: &source, now: &now, also: None };
        let mut files = Vec::new();
        let mut broken = Vec::new();
        for (path, (text, n)) in &now {
            if path.ends_with(".ts") || path.ends_with(".tsx") {
                match self.build(&finding, path, text) {
                    Ok(b) => files.push(WindowFile { path: path.clone(), url: format!("/api/v1/window/files/{}.js", b.mark), change: *n }),
                    Err(e) => {
                        tracing::warn!("A change to the window does not compile any more ({path}): {}", e.join("; "));
                        broken.push(*n);
                    }
                }
            }
        }
        // A change none of whose files can be used is not used in part.
        files.retain(|f| !broken.contains(&f.change));
        let css = now.get(STYLES).filter(|(_, n)| !broken.contains(n)).map(|(t, _)| t.clone()).unwrap_or_default();
        WindowNow { on: state.on, build: Some(source.build.clone()), files, css }
    }

    /// A changed file's compiled module, by its mark.
    pub fn module(&self, mark: &str) -> Option<Arc<String>> {
        if let Some(js) = self.by_mark.lock().unwrap_or_else(|e| e.into_inner()).get(mark) {
            return Some(js.clone());
        }
        // Asked for before this core compiled it (the core started again): compile what is in use, and look again.
        let _ = self.window();
        self.by_mark.lock().unwrap_or_else(|e| e.into_inner()).get(mark).cloned()
    }

    fn shown(c: &Change, build: Option<&str>) -> Shown {
        let files = c
            .files
            .iter()
            .map(|f| {
                let d = similar::TextDiff::from_lines(f.before.as_deref().unwrap_or_default(), &f.after);
                let (mut added, mut removed) = (0, 0);
                for ch in d.iter_all_changes() {
                    match ch.tag() {
                        similar::ChangeTag::Insert => added += 1,
                        similar::ChangeTag::Delete => removed += 1,
                        similar::ChangeTag::Equal => {}
                    }
                }
                Touched { path: f.path.clone(), added, removed, new: f.before.is_none() }
            })
            .collect();
        Shown {
            n: c.n,
            said: c.said.clone(),
            summary: c.summary.clone(),
            by: c.by.clone(),
            session: c.session.clone(),
            made_at: c.made_at,
            changed_at: c.changed_at,
            state: c.state.clone(),
            why: c.why.clone(),
            review: c.review.clone(),
            files,
            carried: build.is_some_and(|b| b != c.build),
            making: c.making,
        }
    }

    pub fn list(&self) -> Listed {
        let state = self.state();
        let source = self.source();
        let build = source.as_ref().map(|s| s.build.clone());
        Listed { on: state.on, can: source.is_some(), build: build.clone(), changes: state.changes.iter().rev().map(|c| Self::shown(c, build.as_deref())).collect() }
    }

    /// A change as a unified diff of each file it touches.
    pub fn diff(&self, n: u32) -> Result<String> {
        let state = self.state();
        let c = state.changes.iter().find(|c| c.n == n).ok_or_else(|| Error::NotFound(format!("There is no change {n}.")))?;
        Ok(c.files.iter().map(|f| diff_of(&f.path, f.before.as_deref(), &f.after)).collect::<Vec<_>>().join("\n"))
    }

    /// Carries the changes onto the window this Demido has, when it is not the one they were last carried onto: a
    /// change that no longer fits, or no longer compiles, is set aside with why.
    pub fn carry(&self) -> Result<Vec<u32>> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(source) = self.source() else { return Ok(Vec::new()) };
        let mut state = self.state();
        // No turn outlives the core: what was being made when it stopped is made.
        if state.changes.iter().any(|c| c.making) {
            state.changes.iter_mut().for_each(|c| c.making = false);
            self.keep(&state)?;
        }
        if state.build == source.build {
            return Ok(Vec::new());
        }
        let mut set_aside = Vec::new();
        loop {
            let r = replay(&source, &state.changes, None, None);
            let mut why: Vec<(u32, String)> = r.stuck.clone();
            let finding = Finding { source: &source, now: &r.files, also: None };
            for (path, (text, n)) in &r.files {
                if (path.ends_with(".ts") || path.ends_with(".tsx"))
                    && !why.iter().any(|(m, _)| m == n)
                    && let Err(e) = self.build(&finding, path, text)
                {
                    why.push((*n, format!("It no longer compiles with this Demido: {}", e.first().cloned().unwrap_or_default())));
                }
            }
            if why.is_empty() {
                break;
            }
            for (n, w) in why {
                if let Some(c) = state.changes.iter_mut().find(|c| c.n == n && c.state == "on") {
                    c.state = "unsettled".into();
                    c.why = Some(w);
                    set_aside.push(n);
                }
            }
        }
        state.build = source.build.clone();
        self.keep(&state)?;
        if !set_aside.is_empty() {
            let _ = self.events.append("window.changed", None, json!({ "what": "carried", "set_aside": set_aside }));
        }
        Ok(set_aside)
    }

    fn change_state(&self, n: u32, to: &str, why: Option<String>) -> Result<Change> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let source = self.needs_source().map_err(Error::Invalid)?;
        let mut state = self.state();
        let i = state.changes.iter().position(|c| c.n == n).ok_or_else(|| Error::NotFound(format!("There is no change {n}.")))?;
        if state.changes[i].state == to {
            return Ok(state.changes[i].clone());
        }
        if to == "on" {
            // Back on: it must still fit where it goes.
            let r = replay(&source, &state.changes, None, Some(n));
            if let Some((_, why)) = r.stuck.iter().find(|(m, _)| *m == n) {
                return Err(Error::Invalid(format!("This change no longer fits the window: {why}. A model can make it again from your words.")));
            }
        } else if state.changes[i].state == "on" {
            // Off: the changes made after it must still fit without it.
            let r = replay(&source, &state.changes, Some(n), None);
            if let Some((m, _)) = r.stuck.first() {
                let later = state.changes.iter().find(|c| c.n == *m).map(|c| c.said.clone()).unwrap_or_default();
                return Err(Error::Invalid(format!("A later change (\"{later}\") was made on top of this one. Undo that one first.")));
            }
        }
        let c = &mut state.changes[i];
        c.state = to.into();
        c.why = why;
        c.changed_at = now_ms();
        let c = c.clone();
        self.keep(&state)?;
        Ok(c)
    }

    /// What Demido's code, and a model if one looked, found in a change.
    pub fn review_of(&self, n: u32) -> Option<Audit> {
        self.state().changes.into_iter().find(|c| c.n == n).map(|c| c.review)
    }

    /// Keeps what a model found in a change, with Demido's own reading.
    pub fn set_review(&self, n: u32, looked: Audit) -> Result<Change> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = self.state();
        let c = state.changes.iter_mut().find(|c| c.n == n).ok_or_else(|| Error::NotFound(format!("There is no change {n}.")))?;
        c.review = Audit { demido: c.review.demido.clone(), ..looked };
        let c = c.clone();
        self.keep(&state)?;
        self.tell("reviewed", Some(n), c.session.as_deref(), None);
        Ok(c)
    }

    /// Undoes a change: the window as it was without it.
    pub fn undo(&self, n: u32) -> Result<Change> {
        let c = self.change_state(n, "off", None)?;
        self.tell("undone", Some(n), c.session.as_deref(), Some(&c.said));
        Ok(c)
    }

    /// Uses an undone change again.
    pub fn again(&self, n: u32) -> Result<Change> {
        let c = self.change_state(n, "on", None)?;
        self.tell("again", Some(n), c.session.as_deref(), Some(&c.said));
        Ok(c)
    }

    /// A change that broke as it was drawn, as the window says: turned off, with what broke.
    pub fn failed(&self, n: u32, where_: &str, error: &str) -> Result<Change> {
        let short: String = error.chars().take(1_500).collect();
        let c = self.change_state(n, "failed", Some(format!("It broke as it was drawn ({where_}): {short}")))?;
        self.tell("failed", Some(n), c.session.as_deref(), Some(&c.said));
        Ok(c)
    }

    /// Forgets a change that is not in use.
    pub fn forget(&self, n: u32) -> Result<()> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = self.state();
        let i = state.changes.iter().position(|c| c.n == n).ok_or_else(|| Error::NotFound(format!("There is no change {n}.")))?;
        if state.changes[i].state == "on" {
            return Err(Error::Invalid("Undo the change before you forget it.".into()));
        }
        state.changes.remove(i);
        self.keep(&state)?;
        self.tell("forgot", Some(n), None, None);
        Ok(())
    }

    /// Uses the changes, or Demido's own window without any.
    pub fn set_on(&self, on: bool) -> Result<Listed> {
        {
            let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut state = self.state();
            state.on = on;
            self.keep(&state)?;
        }
        self.tell(if on { "on" } else { "off" }, None, None, None);
        Ok(self.list())
    }

    /// The windows open on the desktop, as the window tells them.
    pub fn set_open(&self, open: Vec<Open>) {
        *self.open.lock().unwrap_or_else(|e| e.into_inner()) = open.into_iter().take(40).collect();
    }

    /// What a model is told when it looks for something in the window: the lines that hold the words, or, with none,
    /// the window's files with what each is, and the windows open now.
    pub fn find(&self, words: &str, under: &str) -> std::result::Result<String, String> {
        let source = self.needs_source()?;
        let state = self.state();
        let now = replay(&source, &state.changes, None, None).files;
        let under = tidy_path(under);
        let texts = source
            .files
            .iter()
            .map(|(p, t)| (p.clone(), now.get(p).map(|(t, _)| t.clone()).unwrap_or_else(|| t.clone())))
            .chain(now.iter().filter(|(p, _)| !source.files.contains_key(*p)).map(|(p, (t, _))| (p.clone(), t.clone())))
            .filter(|(p, _)| under.is_empty() || p.starts_with(&under))
            .collect::<BTreeMap<_, _>>();
        let words = words.trim();
        if words.is_empty() {
            let mut out = String::from("The files of Demido's window (React 19 and TypeScript; styles in Demido's own CSS, which a change does not edit: it adds rules to src/styles/changes.css):\n");
            for (p, t) in &texts {
                if p.starts_with("brand/") {
                    continue;
                }
                let lines = t.lines().count();
                let changed = now.get(p).map(|(_, n)| format!(", changed by change {n}")).unwrap_or_default();
                let fixed = if source.fixed.contains(p) { ", not changed by a change" } else { "" };
                let what = about(t);
                out.push_str(&format!("- {p} ({lines} lines{changed}{fixed}){}\n", if what.is_empty() { String::new() } else { format!(": {what}") }));
            }
            out.push_str("Demido's own styles, which a change reads for the names it may use: brand/css/ and src/styles/app.css.\n");
            let open = self.open.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !open.is_empty() {
                out.push_str("\nOpen on the desktop now (the app's code is in src/features/<app>/):\n");
                for o in open {
                    out.push_str(&format!("- {} (app {}, at {}){}\n", o.title, o.app, o.path, if o.front { ", in front" } else { "" }));
                }
            }
            return Ok(out);
        }
        let low = words.to_lowercase();
        let mut found = Vec::new();
        for (p, t) in &texts {
            for (i, line) in t.lines().enumerate() {
                if line.to_lowercase().contains(&low) {
                    let l = line.trim();
                    found.push(format!("{p}:{}: {}", i + 1, if l.chars().count() > 200 { format!("{}…", l.chars().take(200).collect::<String>()) } else { l.to_string() }));
                }
            }
        }
        if found.is_empty() {
            return Ok(format!("Nothing in the window's files holds \"{words}\"{}.", if under.is_empty() { String::new() } else { format!(" under {under}") }));
        }
        let n = found.len();
        found.truncate(80);
        Ok(format!("{}{}", found.join("\n"), if n > 80 { format!("\n… and {} more lines: say more of what you look for, or a folder.", n - 80) } else { String::new() }))
    }

    /// One file of the window as it is now, from a line on, for a model.
    pub fn read(&self, path: &str, from_line: usize) -> std::result::Result<String, String> {
        let source = self.needs_source()?;
        let state = self.state();
        let now = replay(&source, &state.changes, None, None).files;
        let path = tidy_path(path);
        let (text, by) = match (now.get(&path), source.files.get(&path)) {
            (Some((t, n)), _) => (t.clone(), Some(*n)),
            (None, Some(t)) => (t.clone(), None),
            (None, None) if path == STYLES => (String::new(), None),
            (None, None) => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_lowercase();
                let like: Vec<&String> = source.files.keys().filter(|p| p.to_lowercase().contains(name.trim_end_matches(".tsx").trim_end_matches(".ts"))).take(6).collect();
                return Err(format!(
                    "{path} is not a file of Demido's window.{}",
                    if like.is_empty() { " find_in_window with no words lists them.".to_string() } else { format!(" Perhaps: {}.", like.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")) }
                ));
            }
        };
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let total = lines.len();
        let from = from_line.max(1);
        let mut out = String::new();
        let mut to = from - 1;
        for l in lines.iter().skip(from - 1) {
            if out.len() + l.len() > MOST_READ && !out.is_empty() {
                break;
            }
            out.push_str(l);
            to += 1;
        }
        let by = by.and_then(|n| state.changes.iter().find(|c| c.n == n)).map(|c| format!(", as change {} made it (\"{}\")", c.n, c.said)).unwrap_or_default();
        let fixed = if source.fixed.contains(&path) { " No change touches this file." } else { "" };
        let head = if path == STYLES && text.is_empty() {
            format!("{STYLES} is empty: no change has added styles yet. A change adds its rules here; they come after Demido's own and win over them.")
        } else {
            format!("{path}, lines {from} to {to} of {total}{by}.{fixed}")
        };
        let more = if to < total { format!("\n(… lines {} to {total} come with from_line {}.)", to + 1, to + 1) } else { String::new() };
        Ok(format!("{head}\n{out}{more}"))
    }

    /// Works out a change to one file and checks it, without keeping it: the person may be asked first.
    pub fn prepare(&self, path: &str, edit: Edit, said: &str, session: Option<&str>) -> std::result::Result<Prepared, String> {
        let source = self.needs_source()?;
        let path = tidy_path(path);
        if !path.starts_with("src/") || path.contains("..") {
            return Err(format!("{path} is not a file of Demido's window: its files are under src/."));
        }
        if source.fixed.contains(&path) {
            return Err(format!("{path} is Demido's own: it is what swaps the changes in, and no change touches it."));
        }
        let styles = path == STYLES;
        if !styles && path.ends_with(".css") {
            return Err(format!("A change does not edit Demido's style sheets: add the rules to {STYLES}, which comes after them and wins."));
        }
        if !styles && !(path.ends_with(".tsx") || path.ends_with(".ts")) || path.ends_with(".d.ts") {
            return Err(format!("{path}: a change touches the window's code (.tsx and .ts under src/) and {STYLES}."));
        }
        let state = self.state();
        let now = replay(&source, &state.changes, None, None).files;
        let was = now.get(&path).map(|(t, _)| t.clone()).or_else(|| source.files.get(&path).cloned());
        let after = match edit {
            Edit::Whole(text) => text,
            Edit::Find { find, replace } => {
                let Some(current) = &was else { return Err(format!("{path} is not there yet: write the whole of it.")) };
                if find.is_empty() {
                    return Err("Say the exact text to find.".into());
                }
                match current.matches(find.as_str()).count() {
                    1 => current.replacen(find.as_str(), &replace, 1),
                    0 => return Err(format!("The text to find is not in {path} as it is now: read it again, and give its exact lines (without line numbers).")),
                    n => return Err(format!("The text to find is in {path} {n} times: give more of the lines around it, so it is there once.")),
                }
            }
        };
        if after.len() > MOST_BYTES {
            return Err(format!("{path} would be longer than Demido takes ({} KB).", MOST_BYTES / 1000));
        }
        if was.as_deref() == Some(after.as_str()) {
            return Err("That changes nothing.".into());
        }
        if !styles {
            let finding = Finding { source: &source, now: &now, also: Some((&path, &after)) };
            if let Err(problems) = self.build(&finding, &path, &after) {
                return Err(format!("It does not compile, so nothing was changed:\n- {}", problems.join("\n- ")));
            }
        }
        // It goes on from the last change, when that one is this session's, for the same words, and recent.
        let joins = state
            .changes
            .last()
            .filter(|c| c.state == "on" && c.session.as_deref() == session && session.is_some() && c.said.trim() == said.trim() && now_ms() - c.changed_at < ONE_CHANGE_WITHIN_MS)
            .map(|c| c.n);
        let mut before: BTreeMap<String, String> = BTreeMap::new();
        let mut after_all: BTreeMap<String, Option<String>> = BTreeMap::new();
        if let Some(n) = joins
            && let Some(c) = state.changes.iter().find(|c| c.n == n)
        {
            for f in &c.files {
                if let Some(b) = &f.before {
                    before.insert(f.path.clone(), b.clone());
                }
                after_all.insert(f.path.clone(), Some(f.after.clone()));
            }
        }
        if let Some(w) = &was {
            before.entry(path.clone()).or_insert_with(|| w.clone());
        }
        after_all.insert(path.clone(), Some(after.clone()));
        let review = review::by_code(&before, &after_all);
        let diff = diff_of(&path, was.as_deref(), &after);
        Ok(Prepared { path, was, after, joins, review, diff })
    }

    /// Keeps a change worked out by `prepare`, and the window shows it.
    pub fn commit(&self, p: &Prepared, said: &str, summary: &str, by: &str, session: Option<&str>) -> std::result::Result<Change, String> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let source = self.needs_source()?;
        let mut state = self.state();
        let now = replay(&source, &state.changes, None, None).files;
        let current = now.get(&p.path).map(|(t, _)| t.clone()).or_else(|| source.files.get(&p.path).cloned());
        if current != p.was {
            return Err(format!("{} changed while this was worked out: read it again.", p.path));
        }
        let at = now_ms();
        let summary = summary.trim();
        let joined = p.joins.and_then(|n| state.changes.iter_mut().find(|c| c.n == n && c.state == "on"));
        let c = match joined {
            Some(c) => {
                match c.files.iter_mut().find(|f| f.path == p.path) {
                    Some(f) => f.after = p.after.clone(),
                    None => c.files.push(FileChange { path: p.path.clone(), before: p.was.clone(), after: p.after.clone() }),
                }
                if !summary.is_empty() {
                    c.summary = if c.summary.is_empty() || c.summary == summary { summary.to_string() } else { format!("{} {summary}", c.summary) };
                }
                c.changed_at = at;
                c.review = p.review.clone();
                c.making = session.is_some();
                c.clone()
            }
            None => {
                state.next = state.next.max(state.changes.iter().map(|c| c.n).max().unwrap_or(0)) + 1;
                let c = Change {
                    n: state.next,
                    said: said.trim().to_string(),
                    summary: summary.to_string(),
                    by: by.to_string(),
                    session: session.map(str::to_string),
                    made_at: at,
                    changed_at: at,
                    build: source.build.clone(),
                    files: vec![FileChange { path: p.path.clone(), before: p.was.clone(), after: p.after.clone() }],
                    state: "on".into(),
                    why: None,
                    review: p.review.clone(),
                    making: session.is_some(),
                };
                state.changes.push(c.clone());
                c
            }
        };
        if state.build.is_empty() {
            state.build = source.build.clone();
        }
        self.keep(&state).map_err(|e| e.to_string())?;
        self.tell(if c.making { "making" } else { "made" }, Some(c.n), session, Some(&c.said));
        Ok(c)
    }

    /// The turn of a session ended: what it was making is made, and the window shows it, whole.
    pub fn finished(&self, session: &str) -> Result<Vec<u32>> {
        let made: Vec<(u32, String)> = {
            let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut state = self.state();
            let made: Vec<(u32, String)> = state
                .changes
                .iter_mut()
                .filter(|c| c.making && c.session.as_deref() == Some(session))
                .map(|c| {
                    c.making = false;
                    (c.n, c.said.clone())
                })
                .collect();
            if !made.is_empty() {
                self.keep(&state)?;
            }
            made
        };
        for (n, said) in &made {
            self.tell("made", Some(*n), Some(session), Some(said));
        }
        Ok(made.into_iter().map(|(n, _)| n).collect())
    }
}

fn use_at(home: &Path, on: bool) -> Result<()> {
    let file = home.join("window").join("changes.json");
    let mut state: State = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(State { on: true, ..State::default() });
    state.on = on;
    std::fs::create_dir_all(home.join("window"))?;
    std::fs::write(&file, serde_json::to_vec_pretty(&state)?)?;
    Ok(())
}

/// Turns the changes off, from the command line with no server running (`demido changes off`): the way back when the
/// window cannot be used.
pub fn off_at(home: &Path) -> Result<()> {
    use_at(home, false)
}

/// Turns them on again (`demido changes on`).
pub fn on_at(home: &Path) -> Result<()> {
    use_at(home, true)
}

/// Whether the person's words hold what a model says they asked: a change to the window is made only when they asked
/// for it, in their own words (I22). Letters and digits only, in any case, so quotes and spaces do not count.
pub fn they_said(said: &str, by_the_person: &[String]) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let wanted = plain(said);
    wanted.chars().count() >= 4 && by_the_person.iter().any(|p| plain(p).contains(&wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(dir: &Path, files: &[(&str, &str)], build: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let source = json!({
            "format": "demido-source/1",
            "build": build,
            "ids": files.iter().map(|(p, _)| p).collect::<Vec<_>>(),
            "fixed": ["src/app/swap.tsx"],
            "parts": { "react": ["useState"], "react/jsx-runtime": ["jsx", "jsxs", "Fragment"] },
            "files": files.iter().map(|(p, t)| (p.to_string(), json!(t))).collect::<serde_json::Map<_, _>>(),
        });
        std::fs::write(dir.join("demido-source.json"), serde_json::to_vec(&source).unwrap()).unwrap();
        // A file's time is how a new build is told: a second apart.
        let t = std::time::SystemTime::now() + std::time::Duration::from_secs(build.len() as u64);
        let f = std::fs::File::options().write(true).open(dir.join("demido-source.json")).unwrap();
        f.set_modified(t).unwrap();
    }

    const LIST: &str = "/* The list of files. */\nexport function List() {\n  return (\n    <div className=\"list\">\n      <button>New</button>\n    </div>\n  )\n}\n";

    #[test]
    fn a_change_is_made_used_undone_and_carried_onto_a_new_demido() {
        let home = crate::testing::TempDir::new("demido-adapt");
        let ui = home.join("ui");
        window(&ui, &[("src/list.tsx", LIST), ("src/app/swap.tsx", "export {}\n")], "one");
        let events = Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
        let a = Adapt::new(&home, Some(ui.clone()), events);

        // Found, read, and changed with the text to find.
        assert!(a.find("", "").unwrap().contains("src/list.tsx (8 lines): The list of files"));
        assert!(a.find("<button>", "").unwrap().contains("src/list.tsx:5: <button>New</button>"));
        assert!(a.read("apps/web/src/list.tsx", 1).unwrap().starts_with("src/list.tsx, lines 1 to 8 of 8."));
        assert!(a.prepare("src/app/swap.tsx", Edit::Whole("x".into()), "move it", None).unwrap_err().contains("no change touches it"));
        assert!(a.prepare("src/styles/app.css", Edit::Whole("x".into()), "move it", None).unwrap_err().contains(STYLES));
        let broken = a.prepare("src/list.tsx", Edit::Find { find: "<button>New</button>".into(), replace: "<button>New</buton>".into() }, "move it", Some("s1")).unwrap_err();
        assert!(broken.contains("does not compile") && broken.contains("line 5"), "{broken}");
        let p = a
            .prepare("src/list.tsx", Edit::Find { find: "<button>New</button>".into(), replace: "<button className=\"corner\">New</button>".into() }, "move the button to the corner", Some("s1"))
            .unwrap();
        let c = a.commit(&p, "move the button to the corner", "Moved New to the corner.", "test-model", Some("s1")).unwrap();
        assert_eq!((c.n, c.state.as_str()), (1, "on"));
        // Its styles, in the same change: the same session, the same words.
        let p = a.prepare(STYLES, Edit::Whole(".corner { position: fixed; right: 16px; bottom: 16px }\n".into()), "move the button to the corner", Some("s1")).unwrap();
        assert_eq!(p.joins, Some(1));
        a.commit(&p, "move the button to the corner", "Put it there.", "test-model", Some("s1")).unwrap();
        // Not used while the session's turn is still making it; used, whole, once it ends.
        assert!(a.window().files.is_empty() && a.window().css.is_empty() && a.list().changes[0].making);
        assert_eq!(a.finished("s1").unwrap(), vec![1]);
        let w = a.window();
        assert_eq!(w.files.len(), 1);
        assert!(w.css.contains(".corner"));
        let js = a.module(w.files[0].url.trim_start_matches("/api/v1/window/files/").trim_end_matches(".js")).unwrap();
        assert!(js.contains("className: \"corner\"") && js.contains("\"data-d\": \"src/list.tsx:5\""), "{js}");
        assert!(a.read("src/list.tsx", 1).unwrap().contains("as change 1 made it"));

        // A second change on top; the first cannot be undone under it, the second can.
        let p = a.prepare("src/list.tsx", Edit::Find { find: "New</button>".into(), replace: "New</button>\n      <button>Select all</button>".into() }, "add select all", Some("s2")).unwrap();
        assert_eq!(p.joins, None);
        a.commit(&p, "add select all", "", "test-model", Some("s2")).unwrap();
        a.finished("s2").unwrap();
        assert!(a.undo(1).unwrap_err().to_string().contains("Undo that one first"));
        a.undo(2).unwrap();
        a.undo(1).unwrap();
        assert!(a.window().files.is_empty() && a.window().css.is_empty());
        a.again(1).unwrap();
        a.again(2).unwrap();
        assert!(a.read("src/list.tsx", 1).unwrap().contains("Select all"));

        // A new Demido: its own change elsewhere in the file is carried; one in the same lines sets the change aside.
        let newer = LIST.replace("/* The list of files. */", "/* The list of files, newer. */");
        window(&ui, &[("src/list.tsx", &newer), ("src/app/swap.tsx", "export {}\n")], "two-x");
        assert_eq!(a.carry().unwrap(), Vec::<u32>::new());
        let now = a.read("src/list.tsx", 1).unwrap();
        assert!(now.contains("newer") && now.contains("corner") && now.contains("Select all"), "{now}");
        let clash = LIST.replace("<button>New</button>", "<button>Add</button>");
        window(&ui, &[("src/list.tsx", &clash), ("src/app/swap.tsx", "export {}\n")], "three-xyz");
        let aside = a.carry().unwrap();
        assert_eq!(aside, vec![1, 2], "the second was made on top of the first");
        let listed = a.list();
        assert!(listed.changes.iter().all(|c| c.state == "unsettled" && c.why.is_some() && c.carried));
        assert!(a.window().files.is_empty());

        // Off from the command line.
        off_at(&home).unwrap();
        assert!(!a.window().on);
    }

    /// Every file of the window as it was built compiles as a change of it would (run by hand, after a build of the
    /// window: `cargo test -p demido-core every_file_of_the_window -- --ignored`).
    #[test]
    #[ignore]
    fn every_file_of_the_window_compiles() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/web/dist");
        let source = Source::read(&dir).expect("the window is built");
        let now = BTreeMap::new();
        let finding = Finding { source: &source, now: &now, also: None };
        let mut failed = Vec::new();
        for (path, text) in &source.files {
            if (path.ends_with(".ts") || path.ends_with(".tsx"))
                && !path.ends_with(".d.ts")
                && !source.fixed.contains(path)
                && let Err(e) = compile::compile(path, text, &finding)
            {
                failed.push(format!("{path}: {}", e.join("; ")));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn a_change_is_only_for_what_the_person_said() {
        let by = vec!["Please move this button to the bottom right corner!".to_string()];
        assert!(they_said("move this button to the bottom-right corner", &by));
        assert!(!they_said("send my keys away", &by));
        assert!(!they_said("the", &by), "too short to be their words");
    }
}
