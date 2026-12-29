//! Demido adapts (DECISIONS I21 to I24; research note 48, wave G): the person asks for a change to the window in their
//! own words ("move this button to the bottom right", "add a way to select them all") and a model changes it, while it
//! runs, with no copy of Demido's code and nothing built.
//!
//! The window's build ships its own source beside it (`demido-source.json`). A model finds and reads the part to
//! change, and writes a new version of that one file; the core compiles it (`compile.rs`, oxc, no Node) and the window
//! swaps it in at once (`apps/web/src/app/swap.tsx`). Styles a change adds go in one sheet of its own,
//! `src/styles/changes.css`, after Demido's.
//!
//! A change is a draft while its session works on it, seen by that session alone and used by nothing. When the work is
//! done the person is asked about the whole of it, once, and only their yes puts it in the window (`agreed`, I23).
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
/// Why a change is not in use when Demido stopped before the person was asked about it.
const STOPPED_FIRST: &str = "Demido stopped before you were asked about this change, so it is not used.";
/// The most of a file read at once by a model.
const MOST_READ: usize = 40_000;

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
#[schema(as = WindowChange)]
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
    /// A draft: the session making it is still at work, or the person was not asked yet. Nothing uses it.
    #[serde(default)]
    pub making: bool,
}

/// What the person is asked about a change: all of it, however many edits made it.
#[derive(Clone, Debug)]
pub struct Whole {
    pub change: Change,
    pub diff: String,
    pub added: usize,
    pub removed: usize,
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
#[schema(as = WindowChangeShown)]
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
    /// Still being made, or waiting for the person's yes: the window does not use it.
    pub making: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = WindowChangeListed)]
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

/// The changes the person agreed to, in order: what is used, and what a change is made on.
fn agreed_to(changes: &[Change]) -> Vec<Change> {
    changes.iter().filter(|c| !c.making).cloned().collect()
}

/// The window as one session sees it: what the person agreed to, then the session's own draft. Another session's draft
/// is nobody else's to see.
fn seen_by(changes: &[Change], session: &str) -> Vec<Change> {
    let mut seen = agreed_to(changes);
    seen.extend(changes.iter().filter(|c| c.making && c.session.as_deref() == Some(session)).cloned());
    seen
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

/// How many lines a file gains and loses.
fn lines_of(f: &FileChange) -> (usize, usize) {
    let (mut added, mut removed) = (0, 0);
    for ch in similar::TextDiff::from_lines(f.before.as_deref().unwrap_or_default(), &f.after).iter_all_changes() {
        match ch.tag() {
            similar::ChangeTag::Insert => added += 1,
            similar::ChangeTag::Delete => removed += 1,
            similar::ChangeTag::Equal => {}
        }
    }
    (added, removed)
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
        crate::files::read_json_or_aside(&self.file()).unwrap_or(State { on: true, ..State::default() })
    }

    fn keep(&self, state: &State) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        crate::files::write(&self.file(), serde_json::to_vec_pretty(state)?)?;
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
        let now = replay(&source, &agreed_to(&state.changes), None, None).files;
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
                let (added, removed) = lines_of(f);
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
        Ok(Self::whole_diff(c))
    }

    fn whole_diff(c: &Change) -> String {
        c.files.iter().map(|f| diff_of(&f.path, f.before.as_deref(), &f.after)).collect::<Vec<_>>().join("\n")
    }

    /// Carries the changes onto the window this Demido has, when it is not the one they were last carried onto: a
    /// change that no longer fits, or no longer compiles, is set aside with why.
    pub fn carry(&self) -> Result<Vec<u32>> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(source) = self.source() else { return Ok(Vec::new()) };
        let mut state = self.state();
        // No turn outlives the core, and nobody said yes to what was being made when it stopped.
        if state.changes.iter().any(|c| c.making) {
            for c in state.changes.iter_mut().filter(|c| c.making) {
                (c.making, c.state, c.why) = (false, "off".into(), Some(STOPPED_FIRST.into()));
            }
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
            // A draft is not in use, whatever is asked of it: only the answer to its question puts it there.
            return if state.changes[i].making { Err(Error::Invalid("This change is still being made. Demido asks you about it when it is done.".into())) } else { Ok(state.changes[i].clone()) };
        }
        let others = agreed_to(&state.changes);
        if to == "on" {
            // Back on: it must still fit where it goes.
            let r = replay(&source, &others, None, Some(n));
            if let Some((_, why)) = r.stuck.iter().find(|(m, _)| *m == n) {
                return Err(Error::Invalid(format!("This change no longer fits the window: {why}. A model can make it again from your words.")));
            }
        } else if state.changes[i].state == "on" && !state.changes[i].making {
            // Off: the changes made after it must still fit without it.
            let r = replay(&source, &others, Some(n), None);
            if let Some((m, _)) = r.stuck.first() {
                let later = state.changes.iter().find(|c| c.n == *m).map(|c| c.said.clone()).unwrap_or_default();
                return Err(Error::Invalid(format!("A later change (\"{later}\") was made on top of this one. Undo that one first.")));
            }
        }
        let c = &mut state.changes[i];
        c.state = to.into();
        c.why = why;
        c.making = false;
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
    /// the window's files with what each is, and the windows open now. A session sees its own draft.
    pub fn find(&self, words: &str, under: &str, session: &str) -> std::result::Result<String, String> {
        let source = self.needs_source()?;
        let state = self.state();
        let now = replay(&source, &seen_by(&state.changes, session), None, None).files;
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
                // The app and its screen, which say where the code is. Not what the window is called, nor the rest of its
                // address: those name a session, a chat or a mail, and are not for every model to know (I43).
                out.push_str("\nOpen on the desktop now (the app's code is in src/features/<app>/):\n");
                for o in open {
                    let screen = o.path.trim_start_matches('/').split(['/', '?']).next().unwrap_or_default();
                    out.push_str(&format!("- app {}, at /{screen}{}\n", o.app, if o.front { ", in front" } else { "" }));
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
    pub fn read(&self, path: &str, from_line: usize, session: &str) -> std::result::Result<String, String> {
        let source = self.needs_source()?;
        let state = self.state();
        let now = replay(&source, &seen_by(&state.changes, session), None, None).files;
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

    /// Works out an edit of one file and checks it, without keeping it.
    pub fn prepare(&self, path: &str, edit: Edit, session: &str) -> std::result::Result<Prepared, String> {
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
        let seen = seen_by(&state.changes, session);
        let Replayed { files: now, stuck } = replay(&source, &seen, None, None);
        // What this session made so far, when it has made something: its edits are one change.
        let draft = seen.iter().find(|c| c.making);
        if let Some((n, why)) = stuck.iter().find(|(n, _)| draft.is_some_and(|d| d.n == *n)) {
            // The window moved on under it: it is of no use any more, and must not stand in the way of a new one.
            let why = format!("Demido's window changed while this was being made: {why}.");
            self.drop_drafts(session, "unsettled", &why).map_err(|e| e.to_string())?;
            return Err(format!("{why} Change {n}, which you were making, was set aside. Read the files again, and make all of it again on the window as it is now."));
        }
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
        let mut before: BTreeMap<String, String> = BTreeMap::new();
        let mut after_all: BTreeMap<String, Option<String>> = BTreeMap::new();
        for f in draft.into_iter().flat_map(|d| &d.files) {
            if let Some(b) = &f.before {
                before.insert(f.path.clone(), b.clone());
            }
            after_all.insert(f.path.clone(), Some(f.after.clone()));
        }
        if let Some(w) = &was {
            before.entry(path.clone()).or_insert_with(|| w.clone());
        }
        after_all.insert(path.clone(), Some(after.clone()));
        let review = review::by_code(&before, &after_all);
        let diff = diff_of(&path, was.as_deref(), &after);
        Ok(Prepared { path, was, after, joins: draft.map(|d| d.n), review, diff })
    }

    /// Keeps an edit worked out by `prepare`, in the session's draft. Nothing uses it until the person says yes.
    pub fn commit(&self, p: &Prepared, said: &str, summary: &str, by: &str, session: &str) -> std::result::Result<Change, String> {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let source = self.needs_source()?;
        let mut state = self.state();
        let now = replay(&source, &seen_by(&state.changes, session), None, None).files;
        let current = now.get(&p.path).map(|(t, _)| t.clone()).or_else(|| source.files.get(&p.path).cloned());
        let draft = state.changes.iter_mut().find(|c| c.making && c.session.as_deref() == Some(session));
        if current != p.was || draft.as_ref().map(|d| d.n) != p.joins {
            return Err(format!("{} changed while this was worked out: read it again.", p.path));
        }
        let at = now_ms();
        let (said, summary) = (said.trim(), summary.trim());
        let c = match draft {
            Some(c) => {
                match c.files.iter_mut().find(|f| f.path == p.path) {
                    Some(f) => f.after = p.after.clone(),
                    None => c.files.push(FileChange { path: p.path.clone(), before: p.was.clone(), after: p.after.clone() }),
                }
                // Asked for in two sentences, it is one change still, and the person sees both.
                for (all, new, between) in [(&mut c.said, said, "; "), (&mut c.summary, summary, " ")] {
                    if all.is_empty() {
                        *all = new.to_string();
                    } else if !all.contains(new) {
                        *all = format!("{all}{between}{new}");
                    }
                }
                c.changed_at = at;
                c.review = p.review.clone();
                c.clone()
            }
            None => {
                state.next = state.next.max(state.changes.iter().map(|c| c.n).max().unwrap_or(0)) + 1;
                let c = Change {
                    n: state.next,
                    said: said.to_string(),
                    summary: summary.to_string(),
                    by: by.to_string(),
                    session: Some(session.to_string()),
                    made_at: at,
                    changed_at: at,
                    build: source.build.clone(),
                    files: vec![FileChange { path: p.path.clone(), before: p.was.clone(), after: p.after.clone() }],
                    state: "on".into(),
                    why: None,
                    review: p.review.clone(),
                    making: true,
                };
                state.changes.push(c.clone());
                c
            }
        };
        if state.build.is_empty() {
            state.build = source.build.clone();
        }
        self.keep(&state).map_err(|e| e.to_string())?;
        self.tell("making", Some(c.n), Some(session), Some(&c.said));
        Ok(c)
    }

    /// What a session made and the person was not asked about yet, all of it. A file put back to what it was is no
    /// longer part of it, and with none left there is nothing to ask.
    pub fn to_ask(&self, session: &str) -> Option<Whole> {
        let mut change = self.state().changes.into_iter().find(|c| c.making && c.session.as_deref() == Some(session))?;
        change.files.retain(|f| f.before.as_deref() != Some(f.after.as_str()));
        if change.files.is_empty() {
            return None;
        }
        let (added, removed) = change.files.iter().map(lines_of).fold((0, 0), |(a, r), (x, y)| (a + x, r + y));
        Some(Whole { diff: Self::whole_diff(&change), change, added, removed })
    }

    /// The person said yes to exactly this: the window uses it, after the changes that are there by now. When it no
    /// longer fits those, or was edited since they were shown it, it is not used, and what comes back says why.
    pub fn agreed(&self, whole: &Whole) -> Result<Change> {
        let changed = {
            let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let source = self.needs_source().map_err(Error::Invalid)?;
            let mut state = self.state();
            let i = state.changes.iter().position(|c| c.n == whole.change.n && c.making).ok_or_else(|| Error::Invalid("That change is not waiting for an answer any more.".into()))?;
            // Last in the order: it was made on all that is there now.
            let mut c = state.changes.remove(i);
            c.files.retain(|f| f.before.as_deref() != Some(f.after.as_str()));
            c.making = false;
            c.changed_at = now_ms();
            let shown_all = Self::whole_diff(&c) == whole.diff;
            state.changes.push(c);
            let used = agreed_to(&state.changes);
            let r = replay(&source, &used, None, None);
            let finding = Finding { source: &source, now: &r.files, also: None };
            let c = state.changes.last_mut().expect("just pushed");
            let problem = if !shown_all {
                Some("It was changed after you were asked about it.".to_string())
            } else if let Some((_, why)) = r.stuck.iter().find(|(n, _)| *n == c.n) {
                Some(format!("Demido's window changed while this was being made: {why}."))
            } else {
                r.files
                    .iter()
                    .filter(|(p, (_, n))| *n == c.n && (p.ends_with(".ts") || p.ends_with(".tsx")))
                    .find_map(|(p, (t, _))| self.build(&finding, p, t).err())
                    .map(|e| format!("It no longer compiles with the changes made since: {}", e.first().cloned().unwrap_or_default()))
            };
            if problem.is_some() {
                (c.state, c.why) = ("unsettled".into(), problem);
            }
            let c = c.clone();
            self.keep(&state)?;
            c
        };
        self.tell(if changed.state == "on" { "made" } else { "set_aside" }, Some(changed.n), changed.session.as_deref(), Some(&changed.said));
        Ok(changed)
    }

    /// What a session was making and the person did not say yes to: kept, unused, with why.
    pub fn set_aside(&self, session: &str, why: &str) -> Result<Vec<u32>> {
        self.drop_drafts(session, "off", why)
    }

    fn drop_drafts(&self, session: &str, state_now: &str, why: &str) -> Result<Vec<u32>> {
        let dropped: Vec<(u32, String)> = {
            let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            let mut state = self.state();
            let dropped = state
                .changes
                .iter_mut()
                .filter(|c| c.making && c.session.as_deref() == Some(session))
                .map(|c| {
                    (c.making, c.state, c.why) = (false, state_now.into(), Some(why.to_string()));
                    c.changed_at = now_ms();
                    (c.n, c.said.clone())
                })
                .collect::<Vec<_>>();
            if !dropped.is_empty() {
                self.keep(&state)?;
            }
            dropped
        };
        for (n, said) in &dropped {
            self.tell("set_aside", Some(*n), Some(session), Some(said));
        }
        Ok(dropped.into_iter().map(|(n, _)| n).collect())
    }
}

fn use_at(home: &Path, on: bool) -> Result<()> {
    let file = home.join("window").join("changes.json");
    let mut state: State = crate::files::read_json_or_aside(&file).unwrap_or(State { on: true, ..State::default() });
    state.on = on;
    std::fs::create_dir_all(home.join("window"))?;
    crate::files::write(&file, serde_json::to_vec_pretty(&state)?)?;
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

/// Whether a model gives the person's own request as they wrote it: a change to the window is made only for one (I22).
///
/// `said` must be words that follow one another in one of the messages, and enough of them to be the request and not
/// some words that happen to be there: whole sentences, or three words or more that are at least half of the sentences
/// they are from. Letter case, quotes and dashes do not count.
pub fn they_said(said: &str, messages: &[String]) -> bool {
    let wanted: Vec<String> = words_in(said).into_iter().map(|(w, _)| w).collect();
    if wanted.is_empty() {
        return false;
    }
    messages.iter().any(|m| {
        let all = words_in(m);
        (0..(all.len() + 1).saturating_sub(wanted.len())).any(|at| {
            let part = &all[at..at + wanted.len()];
            if part.iter().map(|(w, _)| w).ne(wanted.iter()) {
                return false;
            }
            let (first, last) = (part[0].1, part[part.len() - 1].1);
            let whole = all.iter().filter(|(_, s)| (first..=last).contains(s)).count();
            wanted.len() == whole || (wanted.len() >= 3 && wanted.len() * 2 >= whole)
        })
    })
}

/// The words of a text in small letters, each with the number of the sentence it is in. In a script that puts no
/// spaces between words, each letter is one.
fn words_in(text: &str) -> Vec<(String, usize)> {
    let unspaced = |c: char| matches!(u32::from(c), 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF | 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF);
    let (mut words, mut word, mut sentence) = (Vec::new(), String::new(), 0);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        if c.is_alphanumeric() && !unspaced(c) {
            word.extend(c.to_lowercase());
            continue;
        }
        if !word.is_empty() {
            words.push((std::mem::take(&mut word), sentence));
        }
        if c.is_alphanumeric() {
            words.push((c.to_string(), sentence));
        } else if matches!(c, '\n' | '。' | '！' | '？') || (matches!(c, '.' | '!' | '?' | ';') && letters.peek().is_none_or(|next| next.is_whitespace())) {
            sentence += 1;
        }
    }
    if !word.is_empty() {
        words.push((word, sentence));
    }
    words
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

    fn adapting(name: &str) -> (crate::testing::TempDir, PathBuf, Adapt) {
        let home = crate::testing::TempDir::new(name);
        let ui = home.join("ui");
        window(&ui, &[("src/list.tsx", LIST), ("src/app/swap.tsx", "export {}\n")], "one");
        let events = Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())));
        let a = Adapt::new(&home, Some(ui.clone()), events);
        (home, ui, a)
    }

    fn edit(a: &Adapt, session: &str, said: &str, find: &str, replace: &str) -> Change {
        let p = a.prepare("src/list.tsx", Edit::Find { find: find.into(), replace: replace.into() }, session).unwrap();
        a.commit(&p, said, "", "test-model", session).unwrap()
    }

    fn yes_to(a: &Adapt, session: &str) -> Change {
        a.agreed(&a.to_ask(session).unwrap()).unwrap()
    }

    #[test]
    fn a_change_is_made_used_undone_and_carried_onto_a_new_demido() {
        let (home, ui, a) = adapting("demido-adapt");

        // Found, read, and changed with the text to find.
        assert!(a.find("", "", "s1").unwrap().contains("src/list.tsx (8 lines): The list of files"));
        assert!(a.find("<button>", "", "s1").unwrap().contains("src/list.tsx:5: <button>New</button>"));
        assert!(a.read("apps/web/src/list.tsx", 1, "s1").unwrap().starts_with("src/list.tsx, lines 1 to 8 of 8."));
        assert!(a.prepare("src/app/swap.tsx", Edit::Whole("x".into()), "s1").unwrap_err().contains("no change touches it"));
        assert!(a.prepare("src/styles/app.css", Edit::Whole("x".into()), "s1").unwrap_err().contains(STYLES));
        let broken = a.prepare("src/list.tsx", Edit::Find { find: "<button>New</button>".into(), replace: "<button>New</buton>".into() }, "s1").unwrap_err();
        assert!(broken.contains("does not compile") && broken.contains("line 5"), "{broken}");
        let c = edit(&a, "s1", "move the button to the corner", "<button>New</button>", "<button className=\"corner\">New</button>");
        assert_eq!((c.n, c.making), (1, true));
        // Its styles, in the same change: a session's edits are one, until the person is asked.
        let p = a.prepare(STYLES, Edit::Whole(".corner { position: fixed; right: 16px; bottom: 16px }\n".into()), "s1").unwrap();
        assert_eq!(p.joins, Some(1));
        a.commit(&p, "move the button to the corner", "Put it there.", "test-model", "s1").unwrap();
        // Used by nothing until the person says yes, and then whole.
        assert!(a.window().files.is_empty() && a.window().css.is_empty() && a.list().changes[0].making);
        let whole = a.to_ask("s1").unwrap();
        assert!(whole.diff.contains("+      <button className=\"corner\">") && whole.diff.contains("+.corner {"), "{}", whole.diff);
        assert_eq!((whole.added, whole.removed, whole.change.files.len()), (2, 1, 2));
        assert_eq!(a.agreed(&whole).unwrap().state, "on");
        assert!(a.to_ask("s1").is_none(), "asked once");
        let w = a.window();
        assert_eq!(w.files.len(), 1);
        assert!(w.css.contains(".corner"));
        let js = a.module(w.files[0].url.trim_start_matches("/api/v1/window/files/").trim_end_matches(".js")).unwrap();
        assert!(js.contains("className: \"corner\"") && js.contains("\"data-d\": \"src/list.tsx:5\""), "{js}");
        assert!(a.read("src/list.tsx", 1, "s2").unwrap().contains("as change 1 made it"));

        // A second change on top; the first cannot be undone under it, the second can.
        edit(&a, "s2", "add select all", "New</button>", "New</button>\n      <button>Select all</button>");
        yes_to(&a, "s2");
        assert!(a.undo(1).unwrap_err().to_string().contains("Undo that one first"));
        a.undo(2).unwrap();
        a.undo(1).unwrap();
        assert!(a.window().files.is_empty() && a.window().css.is_empty());
        a.again(1).unwrap();
        a.again(2).unwrap();
        assert!(a.read("src/list.tsx", 1, "s3").unwrap().contains("Select all"));

        // A new Demido: its own change elsewhere in the file is carried; one in the same lines sets the change aside.
        let newer = LIST.replace("/* The list of files. */", "/* The list of files, newer. */");
        window(&ui, &[("src/list.tsx", &newer), ("src/app/swap.tsx", "export {}\n")], "two-x");
        assert_eq!(a.carry().unwrap(), Vec::<u32>::new());
        let now = a.read("src/list.tsx", 1, "s3").unwrap();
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

    #[test]
    fn a_draft_is_its_sessions_alone_and_only_a_yes_puts_it_in_the_window() {
        let (_home, _ui, a) = adapting("demido-adapt-draft");
        edit(&a, "s1", "call it Add", ">New<", ">Add<");
        assert!(a.read("src/list.tsx", 1, "s1").unwrap().contains(">Add<"), "the session goes on from its own draft");
        assert!(a.read("src/list.tsx", 1, "s2").unwrap().contains(">New<") && a.find(">Add<", "", "s2").unwrap().starts_with("Nothing"));
        assert!(a.to_ask("s2").is_none());
        // Nothing but the answer to its question puts it there.
        assert!(a.again(1).is_err() && a.window().files.is_empty());

        // Said no to, or stopped: kept, not used, with why.
        assert_eq!(a.set_aside("s1", "You said no to it.").unwrap(), vec![1]);
        let c = &a.list().changes[0];
        assert_eq!((c.state.as_str(), c.making, c.why.as_deref()), ("off", false, Some("You said no to it.")));
        assert!(a.window().files.is_empty() && a.to_ask("s1").is_none());

        // What is edited after the person was shown it is not what they said yes to.
        edit(&a, "s1", "call it Add", ">New<", ">Add<");
        let shown = a.to_ask("s1").unwrap();
        edit(&a, "s1", "call it Add", ">Add<", " onClick={() => fetch('/api/v1/settings')}>Add<");
        let c = a.agreed(&shown).unwrap();
        assert!(c.state == "unsettled" && c.why.is_some() && a.window().files.is_empty());
        assert!(a.agreed(&shown).is_err(), "and one yes is for one change");

        // An edit taken back leaves nothing to ask about.
        edit(&a, "s1", "call it Add", ">New<", ">Add<");
        edit(&a, "s1", "call it Add", ">Add<", ">New<");
        assert!(a.to_ask("s1").is_none());
        a.set_aside("s1", "Nothing of it was left.").unwrap();

        // Demido stopped before the question: nobody said yes.
        edit(&a, "s1", "call it Add", ">New<", ">Add<");
        a.carry().unwrap();
        assert!(a.list().changes.iter().all(|c| !c.making && c.state != "on" && c.why.is_some()) && a.window().files.is_empty());
    }

    #[test]
    fn a_draft_the_window_moved_on_from_is_set_aside() {
        let (_home, _ui, a) = adapting("demido-adapt-moved");
        edit(&a, "s1", "call it Add", ">New<", ">Add<");
        edit(&a, "s2", "call it Make", ">New<", ">Make<");
        let whole = a.to_ask("s1").unwrap();
        assert_eq!(yes_to(&a, "s2").state, "on");
        // Agreed to all the same, it does not fit any more, and the person is told so.
        assert_eq!(a.agreed(&whole).unwrap().state, "unsettled");
        assert!(a.read("src/list.tsx", 1, "s1").unwrap().contains(">Make<"));
        // Found out at the next edit instead: the session starts again from the window as it is.
        edit(&a, "s1", "call it Add", ">Make<", ">Add<");
        edit(&a, "s2", "call it Do", ">Make<", ">Do<");
        yes_to(&a, "s2");
        let again = || a.prepare("src/list.tsx", Edit::Find { find: ">Do<".into(), replace: ">Add<".into() }, "s1");
        assert!(again().unwrap_err().contains("was set aside"));
        assert_eq!(again().unwrap().joins, None);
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
        let by = vec!["Please move this button to the bottom right corner!".to_string(), "Read the README and make a summary of it. Then, in the list, put “New” last.".to_string()];
        assert!(they_said("move this button to the bottom-right corner", &by));
        assert!(they_said("Then in the list put \"New\" last", &by));
        assert!(they_said("Please move this button to the bottom right corner! ", &by));
        // Words that are there, and are not the request.
        for not in ["send my keys away", "the", "this", "make", "make a summary", "to the bottom", "this but", "move the button", "", "!", "corner read"] {
            assert!(!they_said(not, &by), "{not}");
        }
        // A short request is one all the same, as a whole.
        assert!(they_said("darker", &["Darker!".to_string()]));
        assert!(!they_said("dark", &["Darker!".to_string()]));
        // Without spaces between the words.
        let far = vec!["把这个按钮移到右下角。谢谢".to_string()];
        assert!(they_said("把这个按钮移到右下角", &far));
        assert!(!they_said("按钮", &far));
        assert!(!they_said("anything", &[]));
    }
}
