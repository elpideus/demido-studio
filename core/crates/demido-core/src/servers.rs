//! Servers a model starts and works with (brief 4.26; DECISIONS T32 to T35; research note 67).
//!
//! A model asks to start a server with a command, as it asks to run one: it runs in the same sandbox (T14), so
//! it reaches the session's folder and nothing of the person's, and no network. Its network is its own and
//! empty, which is what keeps it shut in, and also what keeps anyone from reaching it. So the first program
//! inside is Demido's bridge (`bridge`), which listens on a Unix socket in a folder of Demido's: Demido asks it
//! which ports the server listens on, the way WebContainers notice a port open, and gives each one an address
//! on this computer whose connections it carries through the bridge (`carry`).
//!
//! That address has a name of the server's own, `http://s1-<random>.localhost:<port>/`, and the server is reached only
//! under it. Browsers keep cookies and storage by name and not by port: under `127.0.0.1`, every server would be
//! handed the cookie the person is signed in to Demido with.
//!
//! The model opens that address in Demido's browser, or reads it, as it would a page on the internet: those
//! addresses, and only while their server runs, are the exception to "only the public internet" (N3). But a server
//! can read the whole folder, and what it serves could carry it away. So its page, in Demido's browser, loads only from
//! the servers of its session until the person says yes to more (`browser/served.rs`), and an address written on it was
//! given by nobody. The person sees the session's servers in the window, opens them, reads what they printed, and
//! stops them.
//!
//! A server ends when its program ends, when it is stopped (by the model, the person, or its session being
//! deleted), when nothing reached it for two hours, or when Demido stops: the sandbox dies with Demido.

#[cfg(unix)]
pub mod bridge;
#[cfg(any(unix, test))]
mod carry;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tokio::io::AsyncReadExt;
#[cfg(unix)]
use tokio::io::AsyncWriteExt;
use utoipa::ToSchema;

use crate::events::EventLog;

/// At most this many servers run for one session, and in all.
pub const MOST_IN_A_SESSION: usize = 3;
pub const MOST_IN_ALL: usize = 8;
/// A server nothing reached for this long is stopped.
pub const IDLE_FOR: Duration = Duration::from_secs(2 * 3600);
/// How long starting waits for the server to listen before it says what it printed so far.
pub const WAIT_FOR_A_PORT: Duration = Duration::from_secs(60);
/// What is kept of what a server printed: the latest part.
const MOST_KEPT: usize = 1_000_000;

/// The addresses on this computer that are a running server's, each with the session whose server it is: the only
/// local ones the model's browser and reading may open. Shared with them.
#[derive(Clone, Default)]
pub struct Open(Arc<RwLock<HashMap<(String, u16), String>>>);

impl Open {
    /// The session whose running server is at `host:port`. Only by the server's own name: another name for this
    /// computer is not its address.
    pub fn session_of(&self, host: &str, port: u16) -> Option<String> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).get(&(host.to_ascii_lowercase(), port)).cloned()
    }

    /// The same, of a whole address.
    pub fn session_at(&self, url: &url::Url) -> Option<String> {
        if url.scheme() != "http" {
            return None;
        }
        self.session_of(url.host_str()?, url.port_or_known_default()?)
    }

    #[cfg_attr(not(any(unix, test)), allow(dead_code))]
    pub(crate) fn add(&self, host: &str, port: u16, session: &str) {
        self.0.write().unwrap_or_else(|e| e.into_inner()).insert((host.to_string(), port), session.to_string());
    }

    pub(crate) fn remove(&self, host: &str, port: u16) {
        self.0.write().unwrap_or_else(|e| e.into_inner()).remove(&(host.to_string(), port));
    }
}

/// A server, as the model and the window are told of it.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = ServerShown)]
pub struct Shown {
    /// Its number in the session: 1, 2, 3.
    pub n: u32,
    pub session: String,
    pub command: String,
    /// When it started, in milliseconds since 1970.
    pub started: i64,
    /// Each port it listens on, with the address it has on this computer.
    pub ports: Vec<Port>,
    /// Why it ended, when it did. `null` while it runs.
    pub ended: Option<String>,
    /// When something last reached it, in milliseconds since 1970.
    pub last_used: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Port {
    /// The port inside the sandbox, the one the server chose.
    pub inside: u16,
    /// Its address on this computer.
    pub address: String,
}

struct Server {
    n: u32,
    /// Its name on this computer, which nobody can guess: `s1-1a2b3c4d.localhost`.
    #[cfg_attr(not(unix), allow(dead_code))]
    host: String,
    session: String,
    command: String,
    folder: PathBuf,
    /// The files in the folder that other programs obey, as they were before it started.
    watch: Mutex<Option<crate::obeyed::Watch>>,
    started: i64,
    /// The sandbox's first program, whose group holds everything the server started.
    pid: Option<u32>,
    output: Mutex<(Vec<u8>, usize)>,
    ports: Mutex<Vec<(Port, tokio::task::AbortHandle)>>,
    ended: Mutex<Option<String>>,
    last_used: Arc<AtomicI64>,
    /// Set to end it; the reason it is ended for.
    stop: tokio::sync::watch::Sender<Option<String>>,
    dir: PathBuf,
}

impl Server {
    fn shown(&self) -> Shown {
        Shown {
            n: self.n,
            session: self.session.clone(),
            command: self.command.clone(),
            started: self.started,
            ports: self.ports.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(p, _)| p.clone()).collect(),
            ended: self.ended.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            last_used: self.last_used.load(Ordering::Relaxed),
        }
    }

    fn output(&self) -> String {
        let (kept, dropped) = &*self.output.lock().unwrap_or_else(|e| e.into_inner());
        let text = String::from_utf8_lossy(kept).into_owned();
        if *dropped > 0 { format!("… (the first {dropped} bytes it printed were not kept)\n{text}") } else { text }
    }

    fn running(&self) -> bool {
        self.ended.lock().unwrap_or_else(|e| e.into_inner()).is_none()
    }
}

/// The servers models started.
pub struct Servers {
    /// Where each server's bridge socket is made, a folder for each.
    dir: PathBuf,
    /// Demido's own program, which is the bridge.
    program: Option<PathBuf>,
    events: Arc<EventLog>,
    all: Mutex<Vec<Arc<Server>>>,
    open: Open,
}

/// What starting a server came to.
pub struct Started {
    pub shown: Shown,
    /// What it printed so far.
    pub output: String,
    /// It was already running, started by the same command.
    pub again: bool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Servers {
    pub fn new(home: &Path, program: Option<PathBuf>, events: Arc<EventLog>) -> Self {
        let dir = home.join("servers");
        // What a Demido that stopped left: no server runs any more.
        let _ = std::fs::remove_dir_all(&dir);
        Self { dir, program, events, all: Mutex::default(), open: Open::default() }
    }

    /// The addresses of running servers, for the browser and reading (N3's exception).
    pub fn open(&self) -> Open {
        self.open.clone()
    }

    /// Why servers cannot be started on this computer, if they cannot.
    pub fn why_not(&self, sandbox: &crate::sandbox::Sandbox) -> Option<String> {
        if !cfg!(target_os = "linux") {
            return Some("a server can only be started on Linux for now: on this system Demido cannot yet shut one in and still reach it".into());
        }
        if sandbox.kind != "bubblewrap" {
            return Some(format!("a server runs only in the sandbox, and there is none: {}", sandbox.why_not.as_deref().unwrap_or("none was found")));
        }
        if self.program.is_none() {
            return Some("Demido's own program could not be found, and it is what carries a server's connections".into());
        }
        None
    }

    /// The session's servers, running or ended, newest last.
    pub fn of(&self, session: &str) -> Vec<Shown> {
        self.all.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|s| s.session == session).map(|s| s.shown()).collect()
    }

    fn find(&self, session: &str, n: Option<u32>) -> Option<Arc<Server>> {
        let all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        let mine = all.iter().filter(|s| s.session == session);
        match n {
            Some(n) => mine.into_iter().find(|s| s.n == n).cloned(),
            // The one running started last, else the last.
            None => {
                let mine: Vec<_> = mine.collect();
                mine.iter().rev().find(|s| s.running()).or(mine.last()).map(|s| (*s).clone())
            }
        }
    }

    /// Stops every server that works in a folder, and waits until they have ended: what is in it is about to be
    /// changed as a whole.
    pub async fn end_in(&self, folder: &Path, why: &str) {
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
        let there: Vec<Arc<Server>> = self.all.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|s| s.running() && s.folder.starts_with(&folder)).cloned().collect();
        for s in &there {
            let _ = s.stop.send(Some(why.to_string()));
        }
        for _ in 0..100 {
            if !there.iter().any(|s| s.running()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // What they did there is put back with the rest.
        for s in there {
            *s.watch.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// The folder of a session's server as it was when it started, for what changed since in files that other programs
    /// obey (`chat::obeyed`); for one that ended too, until it was looked at.
    pub fn watch_of(&self, session: &str, n: u32) -> Option<crate::obeyed::Watch> {
        self.find(session, Some(n))?.watch.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The person was asked about all that a server did which had ended by then: it is not looked at again.
    pub fn looked_at(&self, session: &str, n: u32) {
        if let Some(s) = self.find(session, Some(n)) {
            *s.watch.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// The person said yes to a file as it is now, by its path from the folder: no server of the session is asked about
    /// for it.
    pub fn agreed(&self, session: &str, path: &Path) {
        let mine: Vec<Arc<Server>> = self.all.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|s| s.session == session).cloned().collect();
        for s in mine {
            if let Some(watch) = s.watch.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                watch.agreed(path);
            }
        }
    }

    /// The address on this computer of what a model wrote for one of the session's running servers: a path alone
    /// ("/api/price", the server started last), or the server's port inside ("http://localhost:3000/api/price"). `None`
    /// when it is neither.
    pub fn address_for(&self, session: &str, written: &str) -> Option<String> {
        let w = written.trim();
        let running: Vec<Shown> = self.of(session).into_iter().filter(|s| s.ended.is_none() && !s.ports.is_empty()).collect();
        if let Some(path) = w.strip_prefix('/') {
            let last = running.last()?;
            return Some(format!("{}{path}", last.ports[0].address));
        }
        let with_scheme = if w.contains("://") { w.to_string() } else { format!("http://{w}") };
        let url = url::Url::parse(&with_scheme).ok()?;
        let host = url.host_str()?.trim_matches(['[', ']']);
        if !["localhost", "127.0.0.1", "0.0.0.0", "::1"].contains(&host) && !host.ends_with(".localhost") {
            return None;
        }
        // Already the address outside: nothing to change.
        if self.open.session_at(&url).is_some_and(|s| s == session) {
            return None;
        }
        let port = url.port_or_known_default()?;
        // Its port inside, or the one outside with the name left out or written wrong.
        let all = || running.iter().rev().flat_map(|s| s.ports.iter());
        let at = all().find(|p| p.inside == port).or_else(|| all().find(|p| outside(p).1 == port))?;
        let rest = &url[url::Position::BeforePath..];
        Some(format!("{}{}", at.address, rest.trim_start_matches('/')))
    }

    /// What a server printed (the latest megabyte of it).
    pub fn output(&self, session: &str, n: Option<u32>) -> Option<(Shown, String)> {
        self.find(session, n).map(|s| (s.shown(), s.output()))
    }

    /// Stops a server. False when there is no such server, or it had ended.
    pub fn stop(&self, session: &str, n: Option<u32>, why: &str) -> bool {
        match self.find(session, n) {
            Some(s) if s.running() => {
                let _ = s.stop.send(Some(why.to_string()));
                true
            }
            _ => false,
        }
    }

    /// Stops a session's servers and forgets them: the session was deleted.
    pub fn forget(&self, session: &str) {
        let gone: Vec<Arc<Server>> = {
            let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
            let (gone, kept) = std::mem::take(&mut *all).into_iter().partition(|s| s.session == session);
            *all = kept;
            gone
        };
        for s in gone {
            let _ = s.stop.send(Some("Its session was deleted.".into()));
        }
    }

    /// Stops what nothing reached for `IDLE_FOR`; forgets what ended more than a day ago. Run every minute.
    pub fn look_after(&self) {
        let now = now_ms();
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        for s in all.iter().filter(|s| s.running()) {
            if now - s.last_used.load(Ordering::Relaxed) > IDLE_FOR.as_millis() as i64 {
                let _ = s.stop.send(Some(format!("Nothing reached it for {} hours, so it was stopped.", IDLE_FOR.as_secs() / 3600)));
            }
        }
        all.retain(|s| s.running() || now - s.last_used.load(Ordering::Relaxed) < 24 * 3600 * 1000);
    }

    /// Starts `command` in the session's folder as a server, in the sandbox, and waits until it listens on a
    /// port (or ends, or `WAIT_FOR_A_PORT` passes). The same command already running in the session is that
    /// server, not a second one.
    pub async fn start(&self, session: &str, folder: &Path, command: &str, sandbox: &crate::sandbox::Sandbox) -> Result<Started, String> {
        if let Some(why) = self.why_not(sandbox) {
            return Err(why);
        }
        let folder = folder.canonicalize().map_err(|e| format!("the session's folder cannot be opened: {e}"))?;
        let n = {
            let all = self.all.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(same) = all.iter().find(|s| s.session == session && s.running() && s.command.trim() == command.trim() && s.folder == folder) {
                return Ok(Started { shown: same.shown(), output: same.output(), again: true });
            }
            let running: Vec<_> = all.iter().filter(|s| s.running()).collect();
            if running.iter().filter(|s| s.session == session).count() >= MOST_IN_A_SESSION {
                return Err(format!("{MOST_IN_A_SESSION} servers already run for this session: stop one first (stop_server)"));
            }
            if running.len() >= MOST_IN_ALL {
                return Err(format!("{MOST_IN_ALL} servers already run on this computer: one must be stopped first"));
            }
            all.iter().filter(|s| s.session == session).map(|s| s.n).max().unwrap_or(0) + 1
        };
        // The folder as it is before the server does anything in it.
        let at = folder.clone();
        let watch = tokio::task::spawn_blocking(move || crate::obeyed::Watch::over(&at)).await.ok().flatten();
        let dir = self.dir.join(uuid::Uuid::new_v4().simple().to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("a folder for its connections could not be made: {e}"))?;
        let program = self.program.clone().expect("checked by why_not");
        let (command_line, scratch) = sandbox.server_command(&folder, command, &program, &dir).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&dir);
        })?;
        let mut child_command = tokio::process::Command::from(command_line);
        child_command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        #[cfg(unix)]
        child_command.process_group(0);
        let mut child = child_command.spawn().map_err(|e| {
            let _ = std::fs::remove_dir_all(&dir);
            format!("the server could not be started: {e}")
        })?;
        let (stop, mut stopped) = tokio::sync::watch::channel(None::<String>);
        let server = Arc::new(Server {
            n,
            host: format!("s{n}-{}.localhost", &uuid::Uuid::new_v4().simple().to_string()[..8]),
            session: session.to_string(),
            command: command.to_string(),
            folder,
            watch: Mutex::new(watch),
            started: now_ms(),
            pid: child.id(),
            output: Mutex::default(),
            ports: Mutex::default(),
            ended: Mutex::default(),
            last_used: Arc::new(AtomicI64::new(now_ms())),
            stop,
            dir: dir.clone(),
        });
        self.all.lock().unwrap_or_else(|e| e.into_inner()).push(server.clone());
        // What it prints, kept as it comes: the latest part.
        for stream in [child.stdout.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), child.stderr.take().map(|s| Box::new(s) as _)].into_iter().flatten() {
            let server = server.clone();
            tokio::spawn(async move {
                let mut stream = stream;
                let mut piece = [0u8; 8192];
                while let Ok(n) = stream.read(&mut piece).await {
                    if n == 0 {
                        break;
                    }
                    let mut out = server.output.lock().unwrap_or_else(|e| e.into_inner());
                    out.0.extend_from_slice(&piece[..n]);
                    if out.0.len() > MOST_KEPT {
                        let over = out.0.len() - MOST_KEPT;
                        out.0.drain(..over);
                        out.1 += over;
                    }
                }
            });
        }
        let _ = self.events.append("server.started", Some(session), json!({ "n": n, "command": command }));
        // Its life: ports noticed and carried, until it ends or is stopped.
        let (events, open, socket) = (self.events.clone(), self.open.clone(), dir.join("bridge.sock"));
        let watched = server.clone();
        let (first_port, mut noticed) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            let _scratch = scratch;
            let started = Instant::now();
            let why = loop {
                let gap = if started.elapsed() < Duration::from_secs(30) { 300 } else { 2_000 };
                tokio::select! {
                    status = child.wait() => {
                        break match status.ok().and_then(|s| s.code()) {
                            Some(0) => "Its program ended without an error (exit code 0).".to_string(),
                            Some(code) => format!("Its program ended with an error (exit code {code})."),
                            None => "Its program was ended from outside.".to_string(),
                        };
                    }
                    _ = stopped.changed() => {
                        let why = stopped.borrow().clone().unwrap_or_else(|| "It was stopped.".into());
                        end_group(watched.pid);
                        let _ = child.kill().await;
                        break why;
                    }
                    _ = tokio::time::sleep(Duration::from_millis(gap)) => {
                        if let Some(inside) = ask_ports(&socket).await {
                            carry(&watched, &inside, &socket, &open, &events).await;
                            if !inside.is_empty() {
                                let _ = first_port.send(true);
                            }
                        }
                    }
                }
            };
            for (port, task) in std::mem::take(&mut *watched.ports.lock().unwrap_or_else(|e| e.into_inner())) {
                task.abort();
                let (host, port) = outside(&port);
                open.remove(&host, port);
            }
            *watched.ended.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.clone());
            watched.last_used.store(now_ms(), Ordering::Relaxed);
            let _ = std::fs::remove_dir_all(&watched.dir);
            let _ = events.append("server.ended", Some(&watched.session), json!({ "n": watched.n, "why": why }));
            let _ = first_port.send(false);
        });
        // Until it listens, or ends, or the wait is over.
        let _ = tokio::time::timeout(WAIT_FOR_A_PORT, async {
            loop {
                if *noticed.borrow() || !server.running() {
                    break;
                }
                if noticed.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
        // What it prints just after it listens ("ready in 300 ms") is given a moment.
        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok(Started { shown: server.shown(), output: server.output(), again: false })
    }
}

/// The tools a model may write where the command goes: none of them starts a server.
const NOT_COMMANDS: [&str; 6] = ["start_server", "run_command", "server_log", "stop_server", "open_page", "read_page"];

/// What is wrong with a command given to start a server, when small models give something else (a tool's name, an
/// address): said with the command that would start this folder's server, when Demido can tell.
pub fn command_problem(command: &str, folder: &Path) -> Option<String> {
    let c = command.trim().trim_matches(['`', '"', '\'']);
    let lower = c.to_lowercase();
    let wrong = if c.is_empty() {
        "No command was given".to_string()
    } else if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("localhost:") || lower.starts_with("127.0.0.1:") {
        format!("\"{c}\" is an address, not a command")
    } else if NOT_COMMANDS.contains(&lower.as_str()) {
        format!("\"{c}\" is the name of a tool, not a command")
    } else {
        return None;
    };
    let then = match guess_command(folder) {
        Some(guess) => format!(" For this folder: {guess}"),
        None => " For example: python3 -m http.server 8000 (a folder of web pages), node server.js, npm run dev.".to_string(),
    };
    Some(format!("{wrong}. Give the command that starts the server, as it is typed in a terminal in the folder.{then}"))
}

/// The command that most likely starts the server of a folder: a Node file that listens, a package's own script, or,
/// for a folder of web pages, Python's own server.
pub fn guess_command(folder: &Path) -> Option<String> {
    for file in ["server.js", "app.js", "index.js", "server.mjs", "main.js"] {
        if std::fs::read_to_string(folder.join(file)).is_ok_and(|t| t.contains("listen(")) {
            return Some(format!("node {file}"));
        }
    }
    if let Ok(package) = std::fs::read_to_string(folder.join("package.json"))
        && let Ok(package) = serde_json::from_str::<serde_json::Value>(&package)
    {
        for (script, command) in [("dev", "npm run dev"), ("start", "npm start")] {
            if package["scripts"][script].is_string() {
                return Some(command.into());
            }
        }
    }
    folder.join("index.html").is_file().then(|| "python3 -m http.server 8000".into())
}

/// Whether a command plainly starts a server, which keeps running: what `run_command` would wait on until its time is up.
/// The folder's own server's command, or one of the usual ones.
pub fn looks_like_a_server(command: &str, folder: &Path) -> bool {
    let c = command.split_whitespace().collect::<Vec<_>>().join(" ");
    let usual = ["python3 -m http.server", "python -m http.server", "npm run dev", "npm start", "npm run start", "npx vite", "vite", "flask run", "uvicorn ", "php -S ", "npx serve", "http-server"];
    guess_command(folder).is_some_and(|g| c == g) || usual.iter().any(|u| c == u.trim() || c.starts_with(u))
}

/// The paths of a server the person named in their words ("what does /api/price answer"), at most three: read with
/// its home page when it starts.
pub fn paths_named(words: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in words.split(|c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '(' | ')' | ',' | '!')) {
        let word = word.trim_end_matches(['.', ':', ';', '?']);
        let plain = word.len() > 1
            && word.starts_with('/')
            && !word.starts_with("//")
            && word.chars().any(|c| c.is_ascii_alphabetic())
            && word.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.~=&%+".contains(c) || c == '?');
        if plain && !found.iter().any(|f| f == word) && found.len() < 3 {
            found.push(word.to_string());
        }
    }
    found
}

/// The last lines of what a server printed, as a terminal shows them, at most `most_chars` of them.
pub fn last_lines(output: &str, most_lines: usize, most_chars: usize) -> String {
    let whole = crate::tools::output::as_a_terminal_shows(output);
    let lines: Vec<&str> = whole.lines().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut size = 0;
    for line in lines.iter().rev().take(most_lines) {
        size += line.chars().count() + 1;
        if size > most_chars && !kept.is_empty() {
            break;
        }
        kept.push(line);
    }
    kept.reverse();
    let left_out = lines.len() - kept.len();
    let text = kept.join("\n");
    if text.trim().is_empty() {
        "It printed nothing yet.".into()
    } else if left_out > 0 {
        format!("(the {left_out} lines before these are not shown)\n{text}")
    } else {
        text
    }
}

/// Where a server can be reached, in a sentence.
fn reached_at(shown: &Shown) -> String {
    let each: Vec<String> = shown.ports.iter().map(|p| format!("{} (port {} inside)", p.address, p.inside)).collect();
    format!(
        "Its address{}: {}. Open it with open_page, or read it with read_page; run_command cannot reach it (it runs apart). Stop it with stop_server when it is no longer needed.",
        if each.len() > 1 { "es" } else { "" },
        each.join(", ")
    )
}

/// What the model is told of a server it started.
pub fn told(started: &Started) -> String {
    let s = &started.shown;
    let printed = last_lines(&started.output, 40, 3_000);
    if let Some(why) = &s.ended {
        return format!("Server {} ended before it could be used. {why} What it printed:\n{printed}", s.n);
    }
    if s.ports.is_empty() {
        return format!(
            "Server {} is running, but after {} seconds it listens on no port yet: it may still be starting, or be waiting for something. What it printed so far:\n{printed}\nLook again with server_log.",
            s.n,
            WAIT_FOR_A_PORT.as_secs()
        );
    }
    let again = if started.again { " (it was already running, started by the same command)" } else { "" };
    let printed = if started.output.trim().is_empty() { String::new() } else { format!(" What it printed:\n{printed}") };
    format!("Server {} is running{again}. {}{printed}", s.n, reached_at(s))
}

/// What the model is told of a server it asked about (`server_log`).
pub fn told_log(shown: &Shown, output: &str) -> String {
    let state = match &shown.ended {
        Some(why) => format!("Server {} has ended. {why}", shown.n),
        None if shown.ports.is_empty() => format!("Server {} is running, and listens on no port yet.", shown.n),
        None => format!("Server {} is running. {}", shown.n, reached_at(shown)),
    };
    format!("{state} What it printed, newest last:\n{}", last_lines(output, 60, 5_000))
}

/// The name and the port of a server's address on this computer.
fn outside(port: &Port) -> (String, u16) {
    let url = url::Url::parse(&port.address).ok();
    (url.as_ref().and_then(|u| u.host_str()).unwrap_or_default().to_string(), url.and_then(|u| u.port_or_known_default()).unwrap_or(0))
}

/// Ends the sandbox's group: its first program and everything it started.
fn end_group(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        // SAFETY: a signal to a process group Demido made; nothing is read or written.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

/// The ports the server listens on, asked of its bridge. `None` when the bridge does not answer (yet).
#[cfg(not(unix))]
async fn ask_ports(_: &Path) -> Option<Vec<u16>> {
    None
}

/// The ports the server listens on, asked of its bridge. `None` when the bridge does not answer (yet).
#[cfg(unix)]
async fn ask_ports(socket: &Path) -> Option<Vec<u16>> {
    let mut stream = tokio::time::timeout(Duration::from_secs(2), tokio::net::UnixStream::connect(socket)).await.ok()?.ok()?;
    stream.write_all(&0u16.to_be_bytes()).await.ok()?;
    let mut answer = String::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_string(&mut answer)).await.ok()?.ok()?;
    Some(answer.lines().filter_map(|l| l.trim().parse().ok()).collect())
}

#[cfg(not(unix))]
async fn carry(_: &Arc<Server>, _: &[u16], _: &Path, _: &Open, _: &Arc<EventLog>) {}

/// Gives each new port an address on this computer, and takes away the address of one no longer listened on.
#[cfg(unix)]
async fn carry(server: &Arc<Server>, inside: &[u16], socket: &Path, open: &Open, events: &Arc<EventLog>) {
    let known: Vec<u16> = server.ports.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(p, _)| p.inside).collect();
    for gone in known.iter().filter(|p| !inside.contains(p)) {
        let mut ports = server.ports.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = ports.iter().position(|(p, _)| p.inside == *gone) {
            let (port, task) = ports.remove(at);
            task.abort();
            let (host, port) = outside(&port);
            open.remove(&host, port);
        }
    }
    for new in inside.iter().filter(|p| !known.contains(p)) {
        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { continue };
        let Ok(outside) = listener.local_addr().map(|a| a.port()) else { continue };
        let name = format!("{}:{outside}", server.host);
        let port = Port { inside: *new, address: format!("http://{name}/") };
        let (socket, inside_port, last_used) = (socket.to_path_buf(), *new, server.last_used.clone());
        let task = tokio::spawn(async move {
            while let Ok((browser, _)) = listener.accept().await {
                let (socket, last_used, name) = (socket.clone(), last_used.clone(), name.clone());
                tokio::spawn(async move {
                    let Ok(mut bridge) = tokio::net::UnixStream::connect(&socket).await else { return };
                    if bridge.write_all(&inside_port.to_be_bytes()).await.is_err() {
                        return;
                    }
                    let _ = browser.set_nodelay(true);
                    carry::carry(browser, bridge, &name, || last_used.store(now_ms(), Ordering::Relaxed)).await;
                });
            }
        });
        open.add(&server.host, outside, &server.session);
        let _ = events.append("server.port", Some(&server.session), json!({ "n": server.n, "inside": new, "address": port.address }));
        server.ports.lock().unwrap_or_else(|e| e.into_inner()).push((port, task.abort_handle()));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_last_lines_are_kept_and_the_rest_counted() {
        let many: String = (1..=100).map(|i| format!("GET /{i} 200\n")).collect();
        let shown = super::last_lines(&many, 3, 1000);
        assert_eq!(shown, "(the 97 lines before these are not shown)\nGET /98 200\nGET /99 200\nGET /100 200");
        assert_eq!(super::last_lines("", 3, 1000), "It printed nothing yet.");
    }

    #[test]
    fn a_command_that_is_not_one_goes_back_with_the_folders_own() {
        let folder = std::env::temp_dir().join(format!("demido-servers-guess-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("index.html"), "<title>x</title>").unwrap();
        assert_eq!(super::command_problem("python3 -m http.server", &folder), None);
        let said = super::command_problem("start_server", &folder).unwrap();
        assert!(said.starts_with("\"start_server\" is the name of a tool") && said.ends_with("For this folder: python3 -m http.server 8000"), "{said}");
        assert!(super::command_problem("http://localhost:8000", &folder).unwrap().contains("is an address"));
        std::fs::write(folder.join("package.json"), r#"{"scripts": {"dev": "vite"}}"#).unwrap();
        assert_eq!(super::guess_command(&folder).as_deref(), Some("npm run dev"));
        std::fs::write(folder.join("server.js"), "require('http').createServer().listen(3000)").unwrap();
        assert_eq!(super::guess_command(&folder).as_deref(), Some("node server.js"));
        assert!(super::looks_like_a_server("node  server.js", &folder) && super::looks_like_a_server("python3 -m http.server 9000", &folder));
        assert!(!super::looks_like_a_server("node test.js", &folder) && !super::looks_like_a_server("npm test", &folder));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[tokio::test]
    async fn a_servers_address_as_models_write_it_is_made_the_one_outside() {
        let events = std::sync::Arc::new(crate::events::EventLog::new(std::sync::Arc::new(crate::db::Db::memory().unwrap())));
        let servers = super::Servers::new(&std::env::temp_dir().join(format!("demido-servers-at-{}", uuid::Uuid::new_v4())), None, events);
        let (stop, _) = tokio::sync::watch::channel(None);
        let port = super::Port { inside: 3000, address: "http://s1-ab12cd34.localhost:41234/".into() };
        servers.open.add("s1-ab12cd34.localhost", 41234, "s");
        let server = super::Server {
            n: 1,
            host: "s1-ab12cd34.localhost".into(),
            session: "s".into(),
            command: "node server.js".into(),
            folder: "/".into(),
            watch: Default::default(),
            started: 0,
            pid: None,
            output: Default::default(),
            ports: std::sync::Mutex::new(vec![(port, tokio::spawn(async {}).abort_handle())]),
            ended: Default::default(),
            last_used: Default::default(),
            stop,
            dir: "/nonexistent".into(),
        };
        servers.all.lock().unwrap().push(std::sync::Arc::new(server));
        let at = |w: &str| servers.address_for("s", w);
        assert_eq!(at("/api/price").as_deref(), Some("http://s1-ab12cd34.localhost:41234/api/price"));
        assert_eq!(at("http://localhost:3000/api/price?x=1").as_deref(), Some("http://s1-ab12cd34.localhost:41234/api/price?x=1"));
        assert_eq!(at("127.0.0.1:3000").as_deref(), Some("http://s1-ab12cd34.localhost:41234/"));
        assert_eq!(at("http://127.0.0.1:41234/api").as_deref(), Some("http://s1-ab12cd34.localhost:41234/api"), "the port outside, without the name");
        assert_eq!(at("http://s1-ab12cd3.localhost:41234/api").as_deref(), Some("http://s1-ab12cd34.localhost:41234/api"), "a letter of the name left out");
        assert_eq!(at("http://s1-ab12cd34.localhost:41234/api"), None, "already the address outside");
        assert_eq!(at("http://127.0.0.1:7341/"), None, "another program's port is not the server's");
        assert_eq!(at("https://example.com/api"), None);
        assert_eq!(servers.address_for("another", "/api/price"), None);
    }

    #[test]
    fn paths_the_person_named_are_found_in_their_words() {
        assert_eq!(super::paths_named("Start the app in server.js, then tell me what its /api/price address answers."), vec!["/api/price"]);
        assert_eq!(super::paths_named("Check `/health` and /users?id=2, not https://example.com/x or //cdn"), vec!["/health", "/users?id=2"]);
        assert!(super::paths_named("Start it and tell me the title, 50/50").is_empty());
    }

    #[test]
    fn a_running_server_is_known_only_by_its_own_name_and_whose_it_is() {
        let open = super::Open::default();
        open.add("s1-ab12cd34.localhost", 41000, "s");
        assert_eq!(open.session_of("s1-ab12cd34.localhost", 41000).as_deref(), Some("s"));
        for (host, port) in [("127.0.0.1", 41000), ("localhost", 41000), ("s1-ab12cd34.localhost", 41001), ("s2-ab12cd34.localhost", 41000), ("10.0.0.1", 41000)] {
            assert_eq!(open.session_of(host, port), None, "{host}:{port}");
        }
        let at = |address: &str| open.session_at(&url::Url::parse(address).unwrap());
        assert_eq!(at("http://S1-AB12CD34.localhost:41000/x").as_deref(), Some("s"));
        assert_eq!(at("https://s1-ab12cd34.localhost:41000/x"), None);
        open.remove("s1-ab12cd34.localhost", 41000);
        assert_eq!(open.session_of("s1-ab12cd34.localhost", 41000), None);
    }
}
