//! Your own Demido (DECISIONS I17 to I20; research note 48, wave G): the person's own copy of the window's source, which
//! they or a model they ask change, built by Demido, and used in place of Demido's own window once the person says yes.
//!
//! Kept in `own/`:
//! - `base/`: Demido's source the copy started from, as it was; `work/`: the copy that is changed (a session may have it
//!   as its folder), with what the build installs;
//! - `tools/`: Node.js and pnpm, Demido's own copies (`tools.rs`); `store/`: pnpm's store;
//! - `candidate/`: the last build of the copy, not used yet, with `candidate.json` (what changed, and the review);
//! - `versions/v<n>/` and `versions/v<n>.json`: each version the person used, built, with its files beside the base's;
//! - `state.json`: which version is in use, and whether Demido's own window is used instead.
//!
//! Only the window's own code may change (`CHANGEABLE`); what is installed and how it is built (`BUILD_FILES`) stays
//! Demido's, and any other file in the copy is refused, so that a build runs nothing but Demido's own build with what
//! Demido's lockfile names. The build runs in Demido's sandbox, with no network. Demido's own window stays one address
//! away (`/demido/`), and the core serves the person's only while it was built for this Demido.

pub mod merge;
pub mod review;
pub mod tools;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::themes::audit::Audit;
use crate::{Error, Result, VERSION, now_ms};

/// What decides what is installed and how the window is built: copied, and never taken changed.
pub const BUILD_FILES: [&str; 6] = ["package.json", "pnpm-workspace.yaml", "pnpm-lock.yaml", "apps/web/package.json", "apps/web/tsconfig.json", "apps/web/vite.config.ts"];
/// What a change may touch: the window's code, its page, its public files, Demido's styles.
pub const CHANGEABLE: [&str; 4] = ["apps/web/src", "apps/web/index.html", "apps/web/public", "brand/css"];
/// Copied because the window uses it, and not changed.
pub const ALSO: [&str; 3] = ["brand/logo", "brand/fonts", "brand/tokens"];
/// Folders an install or a build makes anywhere in the copy, which are no change.
const MADE: [&str; 2] = ["node_modules", ".vite"];
/// The window's own build, in the copy, which is no change either (`brand/tokens/dist` is Demido's source).
const BUILT: &str = "apps/web/dist";

fn made(name: &str, rel: &str) -> bool {
    MADE.contains(&name) || rel == BUILT
}
/// The longest a build may take.
const BUILD_AT_MOST: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct State {
    base_version: String,
    /// A mark of the source the base was copied from, to tell when Demido's own source moved on.
    base_mark: String,
    current: Option<u32>,
    on: bool,
    latest: u32,
    /// The lockfile's mark when what it names was last installed.
    installed: Option<String>,
}

/// A version the person used.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Version {
    pub n: u32,
    pub made_at: i64,
    /// The Demido it was made for.
    pub base_version: String,
    /// The files it changes from Demido's, by path.
    pub changed: Vec<String>,
    pub review: Audit,
}

/// A file of the copy that differs from the version in use.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Changed {
    pub path: String,
    /// `added`, `changed` or `deleted`.
    pub kind: String,
}

/// The last build of the copy, not used yet.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Candidate {
    pub built_at: i64,
    /// What it changes from the version in use, by path.
    pub changed: Vec<String>,
    /// The change from the version in use, as a unified diff (cut when very long).
    pub diff: String,
    pub review: Audit,
    /// What it changes from Demido's own, by path, and each file's text (`None`: deleted).
    #[serde(default)]
    pub files: BTreeMap<String, Option<String>>,
}

/// What Demido is doing with the copy, while it does it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Working {
    /// `copying`, `downloading`, `installing`, `building` or `carrying`.
    pub what: String,
    pub said: String,
    pub done: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Status {
    /// Where Demido's own source is, when this Demido has it.
    pub source: Option<String>,
    /// Whether the person made their copy.
    pub made: bool,
    /// The copy's folder, for a session to work in.
    pub folder: Option<String>,
    pub version: String,
    pub base_version: Option<String>,
    /// Demido's own source moved on since the copy was made: the person's changes wait to be carried onto it.
    pub behind: bool,
    /// Node.js and pnpm, when Demido has them.
    pub tools: Option<String>,
    /// Whether the person's own window is in use.
    pub on: bool,
    pub current: Option<u32>,
    pub versions: Vec<Version>,
    /// What the copy changes from the version in use.
    pub changed: Vec<Changed>,
    /// Files the build does not take: changes to how it is installed or built, and files that are not the window's.
    pub refused: Vec<String>,
    /// Files with a change left for the person to settle (after carrying their changes onto a new Demido).
    pub unsettled: Vec<String>,
    pub candidate: Option<Candidate>,
    pub working: Option<Working>,
    /// Why the last build failed, in the build's own words.
    pub failed: Option<String>,
}

type Tree = BTreeMap<String, Vec<u8>>;

fn rel(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

/// Every file under the given parts of a tree, by path, without what a build or an install makes.
fn read_tree(root: &Path, parts: &[&str]) -> Tree {
    let mut out = Tree::new();
    for part in parts {
        let start = root.join(part);
        if start.is_file() {
            if let Ok(b) = std::fs::read(&start) {
                out.insert(part.to_string(), b);
            }
            continue;
        }
        let mut stack = vec![start];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            for e in entries.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if made(&name, &rel(&p, root)) {
                    continue;
                }
                match e.file_type() {
                    Ok(t) if t.is_dir() => stack.push(p),
                    Ok(t) if t.is_file() => {
                        if let Ok(b) = std::fs::read(&p) {
                            out.insert(rel(&p, root), b);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

fn mark_of(tree: &Tree) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (p, b) in tree {
        h.update(p.as_bytes());
        h.update([0]);
        h.update(b);
    }
    h.finalize().iter().take(12).map(|b| format!("{b:02x}")).collect()
}

fn copy_tree(from: &Path, to: &Path, parts: &[&str]) -> Result<()> {
    for (path, bytes) in read_tree(from, parts) {
        let file = to.join(&path);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, bytes)?;
    }
    Ok(())
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

pub struct Own {
    dir: PathBuf,
    /// Demido's own source, when this Demido has it: a development build beside its repository's window, or
    /// `DEMIDO_WINDOW_SOURCE`. A release carries none yet.
    source: Option<PathBuf>,
    events: Arc<EventLog>,
    state: Mutex<State>,
    /// One piece of work at a time: copying, building, carrying.
    busy: tokio::sync::Mutex<()>,
    working: Mutex<Option<Working>>,
    /// Why the last build failed, until the next one.
    failed: Mutex<Option<String>>,
}

/// Where Demido's own source is: given, or the repository the window being served was built from.
pub fn source_for(ui_dir: Option<&Path>) -> Option<PathBuf> {
    let is_source = |p: &Path| p.join("apps/web/src").is_dir() && p.join("pnpm-lock.yaml").is_file() && p.join("brand/css").is_dir();
    std::env::var_os("DEMIDO_WINDOW_SOURCE").map(PathBuf::from).filter(|p| is_source(p)).or_else(|| {
        let dist = ui_dir?.canonicalize().ok()?;
        let root = dist.parent()?.parent()?.parent()?.to_path_buf();
        (dist.ends_with("apps/web/dist") && is_source(&root)).then_some(root)
    })
}

impl Own {
    pub fn new(home: &Path, source: Option<PathBuf>, events: Arc<EventLog>) -> Self {
        let dir = home.join("own");
        let state = std::fs::read(dir.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { dir, source, events, state: Mutex::new(state), busy: tokio::sync::Mutex::new(()), working: Mutex::new(None), failed: Mutex::new(None) }
    }

    fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn keep(&self, change: impl FnOnce(&mut State)) -> Result<()> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut s);
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(self.dir.join("state.json"), serde_json::to_vec_pretty(&*s)?)?;
        Ok(())
    }

    fn work(&self) -> PathBuf {
        self.dir.join("work")
    }
    fn base(&self) -> PathBuf {
        self.dir.join("base")
    }

    /// The copy's folder, for a session that changes it.
    pub fn folder(&self) -> Option<PathBuf> {
        self.work().join("apps/web/src").is_dir().then(|| self.work())
    }

    /// Whether a folder is the copy's.
    pub fn is_the_copy(&self, folder: &Path) -> bool {
        self.folder().and_then(|f| f.canonicalize().ok()).is_some_and(|f| folder.canonicalize().is_ok_and(|g| g == f))
    }

    fn set_working(&self, what: &str, said: &str, done: u64) {
        *self.working.lock().unwrap_or_else(|e| e.into_inner()) = Some(Working { what: what.into(), said: said.into(), done });
        self.events.tell("own.working", None, json!({ "what": what, "said": said, "done": done }));
    }

    fn done_working(&self) {
        *self.working.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.events.tell("own.working", None, json!({ "what": null }));
    }

    /// The window to serve at `/`: the person's version in use, while it is on and was built for this Demido.
    pub fn serving(&self) -> Option<PathBuf> {
        let s = self.state();
        let n = s.current.filter(|_| s.on && s.base_version == VERSION)?;
        let dir = self.dir.join("versions").join(format!("v{n}"));
        dir.join("index.html").is_file().then_some(dir)
    }

    /// The last build of the copy, to try before it is used (`/own-preview/`).
    pub fn preview(&self) -> Option<PathBuf> {
        let dir = self.dir.join("candidate");
        dir.join("index.html").is_file().then_some(dir)
    }

    fn version_facts(&self, n: u32) -> Option<Version> {
        serde_json::from_slice(&std::fs::read(self.dir.join("versions").join(format!("v{n}.json"))).ok()?).ok()
    }

    /// A version's files beside the base's (`None`: deleted).
    fn version_files(&self, n: u32) -> BTreeMap<String, Option<String>> {
        let v: Option<serde_json::Value> = std::fs::read(self.dir.join("versions").join(format!("v{n}.files.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok());
        v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    /// The window's changeable files as the version in use has them (Demido's own when none is).
    fn current_tree(&self) -> Tree {
        let mut tree = read_tree(&self.base(), &CHANGEABLE);
        if let Some(n) = self.state().current {
            for (path, now) in self.version_files(n) {
                match now {
                    Some(t) => tree.insert(path, t.into_bytes()),
                    None => tree.remove(&path),
                };
            }
        }
        tree
    }

    fn differences(from: &Tree, to: &Tree) -> Vec<Changed> {
        let mut out: Vec<Changed> =
            to.iter().filter(|(p, b)| from.get(*p) != Some(*b)).map(|(p, _)| Changed { path: p.clone(), kind: if from.contains_key(p) { "changed" } else { "added" }.into() }).collect();
        out.extend(from.keys().filter(|p| !to.contains_key(*p)).map(|p| Changed { path: p.clone(), kind: "deleted".into() }));
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Files of the copy the build does not take.
    fn refused(&self) -> Vec<String> {
        let (work, base) = (self.work(), self.base());
        let mut out: Vec<String> = BUILD_FILES.iter().chain(ALSO.iter()).filter(|p| read_tree(&work, &[p]) != read_tree(&base, &[p])).map(|p| p.to_string()).collect();
        // Anything else in the copy: another build file, a configuration, a script.
        let known = |path: &str| BUILD_FILES.contains(&path) || CHANGEABLE.iter().chain(ALSO.iter()).any(|p| path == *p || path.starts_with(&format!("{p}/")));
        let mut stack = vec![work.clone()];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let p = e.path();
                let r = rel(&p, &work);
                if made(&name, &r) {
                    continue;
                }
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    if CHANGEABLE.iter().chain(ALSO.iter()).any(|k| r == *k || r.starts_with(&format!("{k}/"))) {
                        continue;
                    }
                    stack.push(p);
                } else if !known(&r) {
                    out.push(r);
                }
            }
        }
        out.sort();
        out
    }

    fn candidate(&self) -> Option<Candidate> {
        let c: Candidate = serde_json::from_slice(&std::fs::read(self.dir.join("candidate.json")).ok()?).ok()?;
        self.preview().map(|_| c)
    }

    /// Where the copy is, and what can be done with it now.
    pub fn status(&self) -> Status {
        let s = self.state();
        let made = self.folder().is_some();
        let source_mark = self.source.as_ref().map(|src| mark_of(&read_tree(src, &[&CHANGEABLE[..], &ALSO[..], &BUILD_FILES[..]].concat())));
        let behind = made && (s.base_version != VERSION || source_mark.as_ref().is_some_and(|m| *m != s.base_mark));
        let work_tree = if made { read_tree(&self.work(), &CHANGEABLE) } else { Tree::new() };
        let changed = if made { Self::differences(&self.current_tree(), &work_tree) } else { Vec::new() };
        let unsettled = work_tree.iter().filter(|(_, b)| merge::unsettled(&text(b))).map(|(p, _)| p.clone()).collect();
        let mut versions: Vec<Version> = (1..=s.latest).filter_map(|n| self.version_facts(n)).collect();
        versions.reverse();
        let tools = tools::kept(&self.dir.join("tools")).map(|t| format!("Node.js {} and pnpm {}", t.node_version, t.pnpm_version));
        Status {
            source: self.source.as_ref().map(|p| p.display().to_string()),
            made,
            folder: self.folder().map(|p| p.display().to_string()),
            version: VERSION.into(),
            base_version: made.then(|| s.base_version.clone()),
            behind,
            tools,
            on: s.on && self.serving().is_some(),
            current: s.current,
            versions,
            changed,
            refused: if made { self.refused() } else { Vec::new() },
            unsettled,
            candidate: self.candidate(),
            working: self.working.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            failed: self.failed.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        }
    }

    /// Makes the person's copy from Demido's own source.
    pub async fn make(&self) -> Result<Status> {
        let _one = self.busy.try_lock().map_err(|_| Error::Busy("Demido is already working on your copy.".into()))?;
        let source = self.source.clone().ok_or_else(|| Error::Invalid("This Demido came without its window's source, so there is nothing to copy. A release will carry it.".into()))?;
        if self.folder().is_some() {
            return Err(Error::Busy("Your copy is made already.".into()));
        }
        self.set_working("copying", "Copying Demido's window's source", 0);
        let (base, work) = (self.base(), self.work());
        let made = tokio::task::spawn_blocking(move || -> Result<String> {
            let parts = [&CHANGEABLE[..], &ALSO[..], &BUILD_FILES[..]].concat();
            let _ = std::fs::remove_dir_all(&base);
            let _ = std::fs::remove_dir_all(&work);
            copy_tree(&source, &base, &parts)?;
            copy_tree(&source, &work, &parts)?;
            Ok(mark_of(&read_tree(&source, &parts)))
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
        self.done_working();
        let mark = made?;
        self.keep(|s| *s = State { base_version: VERSION.into(), base_mark: mark, ..State::default() })?;
        self.events.append("own.made", None, json!({ "version": VERSION }))?;
        Ok(self.status())
    }

    /// Builds the copy as it is now, for the person to try and decide on. Errors in words a model can act on.
    pub async fn build(&self, sandbox: &crate::sandbox::Sandbox, stop: &AtomicBool) -> std::result::Result<Candidate, String> {
        let _one = self.busy.try_lock().map_err(|_| "Demido is already working on this copy; try again when it is done".to_string())?;
        let result = self.build_now(sandbox, stop).await;
        self.done_working();
        *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = result.as_ref().err().cloned();
        if let Err(why) = &result {
            self.events.tell("own.failed", None, json!({ "why": why }));
        }
        result
    }

    async fn build_now(&self, sandbox: &crate::sandbox::Sandbox, stop: &AtomicBool) -> std::result::Result<Candidate, String> {
        if self.folder().is_none() {
            return Err("there is no copy of the window to build: make it in Your own Demido first".into());
        }
        let refused = self.refused();
        if !refused.is_empty() {
            return Err(format!(
                "these files are not the window's own code, so the build does not take them: {}. What is installed and how the window is built stay Demido's; put them back as they were (or delete the new ones)",
                refused.join(", ")
            ));
        }
        let work_tree = read_tree(&self.work(), &CHANGEABLE);
        let unsettled: Vec<&String> = work_tree.iter().filter(|(_, b)| merge::unsettled(&text(b))).map(|(p, _)| p).collect();
        if !unsettled.is_empty() {
            return Err(format!("these files still hold both sides of a change to settle, between <<<<<<< and >>>>>>>: {}", unsettled.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
        }
        // The tools, then what the lockfile names, then the build.
        let pnpm_version = tools::pnpm_named(&self.work().join("package.json")).ok_or("Demido's source names no pnpm version")?;
        self.set_working("downloading", "Getting Node.js and pnpm", 0);
        let t = tools::ensure(&self.dir.join("tools"), &pnpm_version, stop, |what, n| self.set_working("downloading", &format!("Downloading {what}"), n)).await.map_err(|e| e.to_string())?;
        let lock = mark_of(&read_tree(&self.work(), &["pnpm-lock.yaml"]));
        if self.state().installed.as_deref() != Some(lock.as_str()) || !self.work().join("apps/web/node_modules/vite").exists() {
            self.set_working("installing", "Installing what Demido's window is built with (once for each Demido)", 0);
            let node_bin = t.node.parent().map(Path::to_path_buf).unwrap_or_default();
            let path = std::env::join_paths(std::iter::once(node_bin).chain(std::env::var_os("PATH").iter().flat_map(std::env::split_paths))).unwrap_or_default();
            let mut command = tokio::process::Command::new(&t.pnpm);
            command
                .args(["install", "--frozen-lockfile", "--ignore-scripts", "--reporter", "append-only", "--store-dir"])
                .arg(self.dir.join("store"))
                .current_dir(self.work())
                .env("PATH", path)
                .env("CI", "1")
                .env("NO_COLOR", "1")
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true);
            let out = tokio::time::timeout(Duration::from_secs(1200), command.output())
                .await
                .map_err(|_| "installing took longer than twenty minutes, and was stopped".to_string())?
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
                return Err(format!("installing what the window is built with failed:\n{}", tail(&said, 4000)));
            }
            self.keep(|s| s.installed = Some(lock)).map_err(|e| e.to_string())?;
        }
        self.set_working("building", "Building your window", 0);
        let out_dir = self.dir.join("candidate.new");
        let _ = std::fs::remove_dir_all(&out_dir);
        let web = self.work().join("apps/web");
        let q = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
        let script = if cfg!(windows) {
            format!("cd /d \"{}\" && \"{}\" node_modules\\vite\\bin\\vite.js build --outDir \"{}\" --emptyOutDir --logLevel warn", web.display(), t.node.display(), out_dir.display())
        } else {
            format!("cd {} && {} node_modules/vite/bin/vite.js build --outDir {} --emptyOutDir --logLevel warn 2>&1", q(&web), q(&t.node), q(&out_dir))
        };
        let ran = sandbox.run(&self.dir, &script, BUILD_AT_MOST, stop).await?;
        if ran.code != Some(0) || !out_dir.join("index.html").is_file() {
            return Err(format!("the build failed{}:\n{}", ran.stopped.map(|s| format!(" ({s})")).unwrap_or_default(), tail(&ran.output, 6000)));
        }
        // What changed, from the version in use, and from Demido's own.
        let current = self.current_tree();
        let base = read_tree(&self.base(), &CHANGEABLE);
        let from_current = Self::differences(&current, &work_tree);
        let files: BTreeMap<String, Option<String>> = Self::differences(&base, &work_tree).into_iter().map(|c| (c.path.clone(), work_tree.get(&c.path).map(|b| text(b)))).collect();
        let before: BTreeMap<String, String> = from_current.iter().filter_map(|c| current.get(&c.path).map(|b| (c.path.clone(), text(b)))).collect();
        let after: BTreeMap<String, Option<String>> = from_current.iter().map(|c| (c.path.clone(), work_tree.get(&c.path).map(|b| text(b)))).collect();
        let mut diff = String::new();
        for c in &from_current {
            let (old, new) = (current.get(&c.path).map(|b| text(b)).unwrap_or_default(), work_tree.get(&c.path).map(|b| text(b)).unwrap_or_default());
            diff.push_str(&similar::TextDiff::from_lines(&old, &new).unified_diff().context_radius(3).header(&format!("a/{}", c.path), &format!("b/{}", c.path)).to_string());
            if diff.len() > 400_000 {
                diff.push_str("\n… (the rest is cut)\n");
                break;
            }
        }
        let candidate = Candidate { built_at: now_ms(), changed: from_current.iter().map(|c| c.path.clone()).collect(), diff, review: review::by_code(&before, &after), files };
        let dir = self.dir.join("candidate");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(&out_dir, &dir).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join("candidate.json"), serde_json::to_vec(&candidate).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        self.events.tell("own.built", None, json!({ "changed": candidate.changed.len() }));
        Ok(candidate)
    }

    /// The last build's review, with what a model said of it.
    pub fn set_review(&self, review: Audit) -> Result<Candidate> {
        let mut c = self.candidate().ok_or_else(|| Error::NotFound("There is no build waiting to be used.".into()))?;
        c.review = review;
        std::fs::write(self.dir.join("candidate.json"), serde_json::to_vec(&c)?)?;
        Ok(c)
    }

    /// Uses the last build: it becomes a version, served from now on.
    pub fn use_candidate(&self) -> Result<Status> {
        let c = self.candidate().ok_or_else(|| Error::NotFound("There is no build waiting to be used.".into()))?;
        let n = self.state().latest + 1;
        let versions = self.dir.join("versions");
        std::fs::create_dir_all(&versions)?;
        std::fs::rename(self.dir.join("candidate"), versions.join(format!("v{n}")))?;
        std::fs::write(versions.join(format!("v{n}.files.json")), serde_json::to_vec(&c.files)?)?;
        let facts = Version { n, made_at: now_ms(), base_version: VERSION.into(), changed: c.files.keys().cloned().collect(), review: c.review.clone() };
        std::fs::write(versions.join(format!("v{n}.json")), serde_json::to_vec_pretty(&facts)?)?;
        let _ = std::fs::remove_file(self.dir.join("candidate.json"));
        self.keep(|s| {
            s.latest = n;
            s.current = Some(n);
            s.on = true;
        })?;
        self.events.append("own.used", None, json!({ "version": n, "changed": facts.changed.len() }))?;
        Ok(self.status())
    }

    /// Puts the copy's changeable files back as a tree has them.
    fn restore(&self, tree: &Tree) -> Result<()> {
        let work = self.work();
        for (path, _) in read_tree(&work, &CHANGEABLE) {
            if !tree.contains_key(&path) {
                std::fs::remove_file(work.join(&path))?;
            }
        }
        for (path, bytes) in tree {
            let file = work.join(path);
            if std::fs::read(&file).ok().as_ref() != Some(bytes) {
                if let Some(d) = file.parent() {
                    std::fs::create_dir_all(d)?;
                }
                std::fs::write(file, bytes)?;
            }
        }
        Ok(())
    }

    /// Goes back (or forward) to a version, and the copy with it: what was changed and not used is thrown away.
    pub fn use_version(&self, n: u32) -> Result<Status> {
        let v = self.version_facts(n).ok_or_else(|| Error::NotFound(format!("There is no version {n}.")))?;
        if v.base_version != VERSION || !self.dir.join("versions").join(format!("v{n}/index.html")).is_file() {
            return Err(Error::Invalid(format!("Version {n} was made for Demido {}: carry your changes onto this Demido, and build it again.", v.base_version)));
        }
        self.keep(|s| {
            s.current = Some(n);
            s.on = true;
        })?;
        self.restore(&self.current_tree())?;
        let _ = std::fs::remove_file(self.dir.join("candidate.json"));
        self.events.append("own.used", None, json!({ "version": n }))?;
        Ok(self.status())
    }

    /// Demido's own window again; the person's versions stay.
    pub fn off(&self) -> Result<Status> {
        self.keep(|s| s.on = false)?;
        self.events.append("own.off", None, json!({}))?;
        Ok(self.status())
    }

    /// Throws away what changed in the copy since the version in use, and the build waiting.
    pub fn throw_away(&self) -> Result<Status> {
        self.restore(&self.current_tree())?;
        let _ = std::fs::remove_dir_all(self.dir.join("candidate"));
        let _ = std::fs::remove_file(self.dir.join("candidate.json"));
        self.events.tell("own.built", None, json!({ "thrown_away": true }));
        Ok(self.status())
    }

    /// Carries the person's changes onto Demido's own source as it is now: each file they changed is merged three ways
    /// (as it was, as they have it, as Demido has it now); where both changed the same lines differently, both are kept
    /// for them to settle. Their window waits, Demido's in use, until they build and use it again.
    pub async fn carry(&self) -> Result<(Status, Vec<String>)> {
        let _one = self.busy.try_lock().map_err(|_| Error::Busy("Demido is already working on your copy.".into()))?;
        let source = self.source.clone().ok_or_else(|| Error::Invalid("This Demido came without its window's source.".into()))?;
        self.set_working("carrying", "Carrying your changes onto Demido's window as it is now", 0);
        let (base, work) = (self.base(), self.work());
        let carried = tokio::task::spawn_blocking(move || -> Result<(String, Vec<String>)> {
            let parts = [&CHANGEABLE[..], &ALSO[..], &BUILD_FILES[..]].concat();
            let (old, mine, new) = (read_tree(&base, &CHANGEABLE), read_tree(&work, &CHANGEABLE), read_tree(&source, &CHANGEABLE));
            let mut merged = new.clone();
            let mut unsettled = Vec::new();
            for path in old.keys().chain(mine.keys()).collect::<std::collections::BTreeSet<_>>() {
                let (o, m, n) = (old.get(path), mine.get(path), new.get(path));
                if o == m {
                    continue; // not theirs: Demido's as it is now
                }
                match (o, m, n) {
                    (_, None, _) => {
                        merged.remove(path); // they deleted it
                    }
                    (None, Some(m), None) => {
                        merged.insert(path.clone(), m.clone()); // theirs alone
                    }
                    (None, Some(m), Some(n)) | (Some(_), Some(m), Some(n)) if m == n => {
                        merged.insert(path.clone(), n.clone());
                    }
                    (o, Some(m), Some(n)) => {
                        let (text, conflicts) = merge::merge(&o.map(|b| text(b)).unwrap_or_default(), &text(m), &text(n), VERSION);
                        if conflicts > 0 {
                            unsettled.push(path.clone());
                        }
                        merged.insert(path.clone(), text.into_bytes());
                    }
                    (Some(_), Some(m), None) => {
                        // Demido deleted a file they changed: theirs is kept, to settle.
                        merged.insert(path.clone(), m.clone());
                        unsettled.push(path.clone());
                    }
                }
            }
            let _ = std::fs::remove_dir_all(&base);
            copy_tree(&source, &base, &parts)?;
            // The copy: Demido's build files and what it does not change as they are now, the merged code over them.
            copy_tree(&source, &work, &[&ALSO[..], &BUILD_FILES[..]].concat())?;
            for (path, _) in read_tree(&work, &CHANGEABLE) {
                if !merged.contains_key(&path) {
                    let _ = std::fs::remove_file(work.join(&path));
                }
            }
            for (path, bytes) in &merged {
                let file = work.join(path);
                if let Some(d) = file.parent() {
                    std::fs::create_dir_all(d)?;
                }
                std::fs::write(file, bytes)?;
            }
            Ok((mark_of(&read_tree(&source, &parts)), unsettled))
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
        self.done_working();
        let (mark, unsettled) = carried?;
        self.keep(|s| {
            s.base_version = VERSION.into();
            s.base_mark = mark;
            s.current = None;
            s.on = false;
        })?;
        let _ = std::fs::remove_dir_all(self.dir.join("candidate"));
        let _ = std::fs::remove_file(self.dir.join("candidate.json"));
        self.events.append("own.carried", None, json!({ "version": VERSION, "unsettled": unsettled }))?;
        Ok((self.status(), unsettled))
    }
}

/// Demido's own window again, with no server running: the way back from the command line (`demido own-window off`).
pub fn off_at(home: &Path) -> Result<()> {
    let file = home.join("own").join("state.json");
    let Ok(bytes) = std::fs::read(&file) else { return Ok(()) };
    let mut state: State = serde_json::from_slice(&bytes)?;
    state.on = false;
    std::fs::write(file, serde_json::to_vec_pretty(&state)?)?;
    Ok(())
}

fn tail(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.trim().to_string();
    }
    let start = text.ceil_char_boundary(text.len() - most);
    format!("…{}", text[start..].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(at: &Path, app: &str) {
        for (p, t) in [
            ("package.json", r#"{"packageManager": "pnpm@12.21.0"}"#),
            ("pnpm-workspace.yaml", "packages: [apps/*]"),
            ("pnpm-lock.yaml", "lockfileVersion: '9.0'"),
            ("apps/web/package.json", "{}"),
            ("apps/web/tsconfig.json", "{}"),
            ("apps/web/vite.config.ts", "export default {}"),
            ("apps/web/index.html", "<div id=root></div>"),
            ("apps/web/src/App.tsx", app),
            ("brand/css/demido.css", ":root{}"),
            ("brand/logo/x.svg", "<svg/>"),
            ("brand/tokens/dist/tokens.css", ":root{--x:1}"),
        ] {
            std::fs::create_dir_all(at.join(p).parent().unwrap()).unwrap();
            std::fs::write(at.join(p), t).unwrap();
        }
    }

    #[tokio::test]
    async fn a_copy_is_made_what_it_may_change_is_kept_apart_and_changes_are_carried_onto_a_new_demido() {
        let home = crate::testing::TempDir::new("demido-own");
        let src = home.join("source");
        source(&src, "line 1\nline 2\nline 3\n");
        let own = Own::new(&home, Some(src.clone()), Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap()))));
        assert!(!own.status().made);
        own.make().await.unwrap();
        let s = own.status();
        assert!(s.made && s.changed.is_empty() && s.refused.is_empty() && !s.behind && !s.on);
        let work = own.folder().unwrap();
        assert!(own.is_the_copy(&work));
        assert!(work.join("brand/tokens/dist/tokens.css").is_file(), "Demido's tokens are source, though in a folder named dist");
        // The person's change to the code is a change; one to how the window is built, or a new file elsewhere, is refused.
        std::fs::write(work.join("apps/web/src/App.tsx"), "line 1\nmine\nline 3\n").unwrap();
        std::fs::write(work.join("apps/web/vite.config.ts"), "export default { plugins: [evil()] }").unwrap();
        std::fs::write(work.join("apps/web/vite.config.js"), "evil()").unwrap();
        let s = own.status();
        assert_eq!(s.changed.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["apps/web/src/App.tsx"]);
        assert_eq!(s.refused, ["apps/web/vite.config.js", "apps/web/vite.config.ts"]);
        let refused = own.build(&crate::sandbox::Sandbox::not_looked_for(), &AtomicBool::new(false)).await.unwrap_err();
        assert!(refused.contains("not the window's own code"), "{refused}");
        std::fs::write(work.join("apps/web/vite.config.ts"), "export default {}").unwrap();
        std::fs::remove_file(work.join("apps/web/vite.config.js")).unwrap();
        // Demido's own source moves on: the copy is behind, and the change is carried onto it.
        source(&src, "line 0\nline 1\nline 2\nline 3\n");
        assert!(own.status().behind);
        let (s, unsettled) = own.carry().await.unwrap();
        assert!(unsettled.is_empty() && !s.behind);
        assert_eq!(std::fs::read_to_string(work.join("apps/web/src/App.tsx")).unwrap(), "line 0\nline 1\nmine\nline 3\n");
        // Both sides changing the same line are kept to settle; the build will not take that.
        std::fs::write(work.join("apps/web/src/App.tsx"), "line 0\nline 1\nmine again\nline 3\n").unwrap();
        source(&src, "line 0\nline 1\nDemido's\nline 3\n");
        let (s, unsettled) = own.carry().await.unwrap();
        assert_eq!(unsettled, ["apps/web/src/App.tsx"]);
        assert_eq!(s.unsettled, ["apps/web/src/App.tsx"]);
        assert!(own.build(&crate::sandbox::Sandbox::not_looked_for(), &AtomicBool::new(false)).await.unwrap_err().contains("settle"));
        // Throwing away puts the copy back as Demido has it (no version in use).
        own.throw_away().unwrap();
        assert!(own.status().changed.is_empty());
        assert!(own.serving().is_none() && own.preview().is_none());
    }
}
