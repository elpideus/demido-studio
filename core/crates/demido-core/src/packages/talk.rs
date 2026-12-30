//! How Demido talks to an MCP server, whichever way it is reached: what is said with every request, which protocol the
//! server speaks, and the way over a program's own input and output. The way over HTTP is in `http`.
//!
//! The specification followed is **MCP 2026-07-28**, the newest: every request carries its version and what the client
//! can do, there is no handshake and no session. Servers of **2025-11-25** and before are spoken to in their own way
//! (`initialize` first). Which of the two a server speaks is found once and kept, as the specification allows.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use utoipa::ToSchema;

use crate::{Error, Result};

/// The modern version Demido speaks, and the legacy one it falls back to.
pub(super) const MODERN: &str = "2026-07-28";
pub(super) const LEGACY: &str = "2025-11-25";
/// The versions with a handshake that Demido understands: what they differ in, it does not use.
pub(super) const OLDER: [&str; 4] = [LEGACY, "2025-06-18", "2025-03-26", "2024-11-05"];

/// How long a server may say nothing at all before it is given up. Word of its progress starts this again.
pub(super) const QUIET_AT_MOST: Duration = Duration::from_secs(60);
/// How long one request may take in all, however much a server says of its progress.
pub(super) const TAKES_AT_MOST: Duration = Duration::from_secs(10 * 60);
/// How much of what a server says is read: a picture is the largest thing there is in an answer.
pub(super) const MOST_ANSWER: usize = 8_000_000;
/// How long a program is given to answer the probe before it is taken for a legacy one.
const PROBE_WAIT: Duration = Duration::from_secs(5);
/// How often it is looked whether the person stopped it.
const LOOKS_EVERY: Duration = Duration::from_millis(100);

/// The errors only a modern server gives (2026-07-28, "Error codes").
pub(super) const HEADERS_DIFFER: i64 = -32020;
pub(super) const NEEDS_MORE_OF_THE_CLIENT: i64 = -32021;
pub(super) const UNSUPPORTED_VERSION: i64 = -32022;
pub(super) const NO_SUCH_METHOD: i64 = -32601;

/// The protocol a server speaks: "modern" (2026-07-28 and after) or "legacy" (2025-11-25 and before).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Era {
    #[default]
    Unknown,
    Modern,
    Legacy,
}

/// How far a server says it has come with what was asked of it.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = ServerProgress)]
pub struct Progress {
    pub done: f64,
    pub of: Option<f64>,
    /// The server's own words.
    pub said: Option<String>,
}

impl Progress {
    pub(super) fn read(params: &Value) -> Option<Self> {
        let number = |k: &str| params.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
        let said = params.get("message").and_then(Value::as_str).map(|m| short(m, 200)).filter(|m| !m.is_empty());
        Some(Self { done: number("progress")?, of: number("total").filter(|t| *t > 0.0), said })
    }

    /// In one line: "3 of 10: reading the index".
    pub fn told(&self) -> String {
        let n = |n: f64| if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.1}") };
        let far = match self.of {
            Some(of) => format!("{} of {}", n(self.done), n(of)),
            None => n(self.done),
        };
        match &self.said {
            Some(said) => format!("{far}: {said}"),
            None => far,
        }
    }
}

/// How a request is made: whom to tell of its progress, what stops it, and whether the person is there to answer what
/// the server asks of them.
#[derive(Clone, Copy, Default)]
pub struct How<'a> {
    pub progress: Option<&'a (dyn Fn(Progress) + Send + Sync)>,
    pub stop: Option<&'a AtomicBool>,
    /// The person is at the window and is shown what the server asks (2026-07-28, "Elicitation"). A model's call has
    /// nobody to show it to, so a server is not told that it may ask.
    pub person: bool,
}

/// What came back for a request: its result, or its error object.
pub(super) type Answered = std::result::Result<Value, Value>;

/// What a server says of itself, and what it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Facts {
    pub title: Option<String>,
    pub version: Option<String>,
    pub instructions: Option<String>,
    pub tools: bool,
    pub prompts: bool,
    pub resources: bool,
    /// The protocol's version it is spoken to in.
    pub speaks: String,
}

impl Facts {
    /// From `server/discover` or `initialize`: they say the same things, the server's name in two places.
    pub(super) fn read(result: &Value, speaks: &str) -> Self {
        let info = result.get("serverInfo").or_else(|| result.get("_meta").and_then(|m| m.get("io.modelcontextprotocol/serverInfo")));
        let text = |v: Option<&Value>, most: usize| v.and_then(Value::as_str).map(|s| short(s, most)).filter(|s| !s.is_empty());
        let has = |k: &str| result.get("capabilities").and_then(|c| c.get(k)).is_some_and(|v| !v.is_null());
        Self {
            title: text(info.and_then(|i| i.get("title")), 80).or_else(|| text(info.and_then(|i| i.get("name")), 80)),
            version: text(info.and_then(|i| i.get("version")), 40),
            instructions: result.get("instructions").and_then(Value::as_str).map(|s| s.trim().chars().take(4_000).collect::<String>()).filter(|s| !s.is_empty()),
            tools: has("tools"),
            prompts: has("prompts"),
            resources: has("resources"),
            speaks: speaks.into(),
        }
    }
}

/// A text of others on one line, cut to so many characters.
pub(super) fn short(s: &str, most: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= most { flat } else { format!("{}…", flat.chars().take(most - 1).collect::<String>()) }
}

fn client() -> Value {
    json!({ "name": "DemidoStudio", "title": "Demido Studio", "version": crate::VERSION })
}

/// The `_meta` every modern request carries.
pub(super) fn modern_meta(how: &How<'_>, token: i64) -> Value {
    let can = if how.person { json!({ "elicitation": { "form": {}, "url": {} } }) } else { json!({}) };
    let mut meta = json!({
        "io.modelcontextprotocol/protocolVersion": MODERN,
        "io.modelcontextprotocol/clientInfo": client(),
        "io.modelcontextprotocol/clientCapabilities": can,
    });
    if how.progress.is_some() {
        meta["progressToken"] = json!(token);
    }
    meta
}

/// A request's parameters as they are sent: with `_meta` for a modern server, and for a legacy one only the token its
/// progress is told by.
pub(super) fn with_meta(era: Era, params: Value, how: &How<'_>, token: i64) -> Value {
    let mut params = if params.is_object() { params } else { json!({}) };
    if era == Era::Modern {
        params["_meta"] = modern_meta(how, token);
    } else if how.progress.is_some() {
        params["_meta"] = json!({ "progressToken": token });
    }
    params
}

/// What a legacy server is greeted with. It is given nothing of the client's: no folders, no model, no questions.
pub(super) fn greeting() -> Value {
    json!({ "protocolVersion": LEGACY, "capabilities": {}, "clientInfo": client() })
}

/// The version a legacy server chose, if Demido understands it.
pub(super) fn chosen(result: &Value) -> Result<String> {
    let version = result.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
    if OLDER.contains(&version) {
        return Ok(version.to_string());
    }
    Err(Error::Invalid(format!("This server speaks version \"{}\" of the protocol, and Demido speaks {MODERN}, and {} for older servers.", short(version, 40), OLDER.join(", "))))
}

/// What a `server/discover` says of the versions: fine, or why not.
pub(super) fn speaks_modern(found: &Value) -> Result<()> {
    let versions: Vec<&str> = found.get("supportedVersions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    if versions.contains(&MODERN) {
        return Ok(());
    }
    Err(Error::Invalid(format!("This server speaks {} of the protocol, and Demido speaks {MODERN}, and {} for older servers.", short(&versions.join(", "), 80), OLDER.join(", "))))
}

/// A server's own error, for the person: its words are its own, and marked so.
pub(super) fn said(e: &Value) -> Error {
    let code = e.get("code").and_then(Value::as_i64).unwrap_or_default();
    let words = e.get("message").and_then(Value::as_str).map(|m| short(m, 400)).filter(|m| !m.is_empty());
    tracing::info!("An MCP server answered with error {code}.");
    match (code, words) {
        (NEEDS_MORE_OF_THE_CLIENT, _) => {
            Error::Invalid("This server has to ask you something before it can do that, and it can ask only when you try the tool yourself: open the server in Tools and run it there.".into())
        }
        (NO_SUCH_METHOD, _) => Error::Invalid("This server does not know how to do that. It may have changed: look at it again in Tools.".into()),
        (_, Some(words)) => Error::Invalid(format!("The server answered: \"{words}\"")),
        (_, None) => Error::Invalid("The server said that it failed, and not why.".into()),
    }
}

/// Whether the person stopped it. Never ends when nothing can stop it.
pub(super) async fn stopped(stop: Option<&AtomicBool>) {
    match stop {
        None => std::future::pending().await,
        Some(stop) => {
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(LOOKS_EVERY).await;
            }
        }
    }
}

/// Why no answer came to a request that a server was given. Of a tool nobody says to try again: it may have done its work.
pub(super) fn unanswered(method: &str, why: Error) -> Error {
    match why {
        Error::Net(why) | Error::Invalid(why) if method == "tools/call" => Error::Unsure(format!("{why} It is not known whether the tool did its work: look before you try again.")),
        why => why,
    }
}

pub(super) const YOU_STOPPED_IT: &str = "You stopped it. What the server had done by then is done.";

/// How long is left of a request's time, from its start and the last word of progress.
pub(super) struct Clock {
    began: Instant,
    heard: Instant,
}

impl Clock {
    pub(super) fn start() -> Self {
        Self { began: Instant::now(), heard: Instant::now() }
    }
    pub(super) fn heard(&mut self) {
        self.heard = Instant::now();
    }
    pub(super) fn left(&self) -> Duration {
        QUIET_AT_MOST.saturating_sub(self.heard.elapsed()).min(TAKES_AT_MOST.saturating_sub(self.began.elapsed()))
    }
    pub(super) fn over(&self) -> Error {
        if self.began.elapsed() >= TAKES_AT_MOST {
            Error::Net("The server took more than ten minutes, so Demido stopped waiting.".into())
        } else {
            Error::Net("The server said nothing for a minute, so Demido stopped waiting.".into())
        }
    }
}

/// What a message from a server is, to a request that waits for its answer.
pub(super) enum Heard {
    /// The answer.
    Answer(Answered),
    Progress(Progress),
    /// The server asks something of Demido: its id, and what to answer. A legacy server may ask for folders, a model or
    /// the person; it is told that there is no such thing here.
    Asks(Value),
    Nothing,
}

pub(super) fn heard(message: &Value, id: i64) -> Heard {
    if let Some(method) = message.get("method").and_then(Value::as_str) {
        let params = message.get("params").cloned().unwrap_or_default();
        return match message.get("id").filter(|i| !i.is_null()) {
            Some(theirs) if method == "ping" => Heard::Asks(json!({ "jsonrpc": "2.0", "id": theirs, "result": {} })),
            Some(theirs) => Heard::Asks(json!({ "jsonrpc": "2.0", "id": theirs, "error": { "code": NO_SUCH_METHOD, "message": "Demido answers no requests from a server" } })),
            None if method == "notifications/progress" && params.get("progressToken").and_then(Value::as_i64) == Some(id) => Progress::read(&params).map_or(Heard::Nothing, Heard::Progress),
            None => Heard::Nothing,
        };
    }
    if message.get("id").and_then(Value::as_i64) != Some(id) {
        return Heard::Nothing;
    }
    Heard::Answer(match message.get("error") {
        Some(e) => Err(e.clone()),
        None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
    })
}

/// A server that is a program: its standard input and output, one JSON-RPC message a line.
pub(super) struct Program {
    child: tokio::process::Child,
    /// What goes when it ends.
    _scratch: Option<crate::sandbox::Scratch>,
    stdin: tokio::process::ChildStdin,
    stdout: BufReader<tokio::process::ChildStdout>,
    /// The line that is coming, as far as it came.
    line: Vec<u8>,
    /// The end of what it wrote to its error stream: why it did not start, for the person who added it.
    last_words: LastWords,
    /// The program its command starts, as the shell names it when there is none.
    starts: Option<String>,
    read: usize,
    next: i64,
    era: Era,
}

/// The end of a program's error stream, read as it comes so that it never waits for a reader.
struct LastWords {
    kept: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    reading: Option<tokio::task::JoinHandle<()>>,
}

impl LastWords {
    /// How much of the end is kept.
    const MOST: usize = 2_000;

    fn of(stream: Option<tokio::process::ChildStderr>) -> Self {
        let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let reading = stream.map(|mut stream| {
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut some = [0u8; 1024];
                while let Ok(n @ 1..) = stream.read(&mut some).await {
                    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
                    kept.extend_from_slice(&some[..n]);
                    let over = kept.len().saturating_sub(Self::MOST);
                    kept.drain(..over);
                }
            })
        });
        Self { kept, reading }
    }

    /// What of it says why, now that the program ended.
    async fn now(&mut self) -> String {
        if let Some(reading) = self.reading.take() {
            let _ = tokio::time::timeout(Duration::from_millis(300), reading).await;
        }
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        why(&String::from_utf8_lossy(&kept))
    }
}

/// The last line that names an error, or else the last that says anything: some programs write their own version, or where
/// in their code they were, after it.
fn why(said: &str) -> String {
    let lines = || said.lines().rev().map(str::trim).filter(|l| !l.is_empty());
    let names_one = |l: &&str| ["error:", "not found", "no such file", "permission denied"].iter().any(|w| l.to_lowercase().contains(w));
    lines().find(names_one).or_else(|| lines().next()).map(|l| short(l, 200)).unwrap_or_default()
}

/// The program a command starts: its first word, after what it sets for it (`KEY=value`). `None` where only a shell could
/// tell.
fn started_by(command: &str) -> Option<String> {
    let sets = |word: &&str| word.contains('=') && !word.starts_with(['\'', '"']);
    let first = command.split_whitespace().find(|word| !sets(word))?;
    let its = match first.chars().next()? {
        // In quotes it may have spaces in it.
        quote @ ('\'' | '"') => command[command.find(first)? + 1..].split(quote).next()?,
        _ => first,
    };
    let plain = !its.is_empty() && !its.contains(['$', '`', '\\', '\'', '"', ';', '&', '|', '(', '<', '>', '=']);
    plain.then(|| its.to_string())
}

/// What can go wrong as a program is begun with: it ended rather than answer, or anything else.
enum Failed {
    /// With what it said last, if anything.
    Ended(String),
    Other(Error),
}
use Failed::Ended;

impl From<Error> for Failed {
    fn from(e: Error) -> Self {
        Failed::Other(e)
    }
}

impl From<Failed> for Error {
    fn from(f: Failed) -> Self {
        match f {
            Ended(said) if said.is_empty() => {
                Error::Invalid("The server ended without answering. Check that its command starts it, with nothing from the internet. If it is in a folder of yours, say which.".into())
            }
            // Its words, on one line: they stand in a sentence of Demido's, and are marked as its own.
            Ended(said) => Error::Invalid(format!("The server ended without answering. The last it said: “{said}”. If it is in a folder of yours, say which.")),
            Failed::Other(e) => e,
        }
    }
}

impl Program {
    /// Starts a server shut in, and begins with it in the protocol it speaks. With its era unknown, that is found first
    /// (`server/discover`; a legacy server answers it with an error or not at all). A server that ends at the probe
    /// instead of answering it is started again and spoken to as a legacy one: an older server may quit on a request it
    /// does not know. `facts`: what it says of itself is wanted, so it is asked even when its era is known.
    /// `its`: the folder of the person's it is in, and starts in.
    pub(super) async fn begin(sandbox: &crate::sandbox::Sandbox, folder: &Path, its: Option<&Path>, command: &str, era: Era, facts: bool) -> Result<(Self, Era, Facts)> {
        match Self::begun(sandbox, folder, its, command, era, facts).await {
            Err(Ended(_)) if era == Era::Unknown => Self::begun(sandbox, folder, its, command, Era::Legacy, facts).await.map_err(Error::from),
            other => other.map_err(Error::from),
        }
    }

    async fn begun(sandbox: &crate::sandbox::Sandbox, folder: &Path, its: Option<&Path>, command: &str, era: Era, facts: bool) -> std::result::Result<(Self, Era, Facts), Failed> {
        let (child, scratch) = sandbox.start_piped(folder, its, command).map_err(Error::Invalid)?;
        let mut p = Self::of(child, scratch, era, command)?;
        let how = How::default();
        let mut known = Facts { speaks: MODERN.into(), ..Facts::default() };
        if era == Era::Unknown || (era == Era::Modern && facts) {
            let asked = p.request_in(Era::Modern, "server/discover", json!({}), &how);
            p.era = match tokio::time::timeout(if era == Era::Unknown { PROBE_WAIT } else { QUIET_AT_MOST }, asked).await {
                Ok(Ok(Ok(found))) => {
                    speaks_modern(&found)?;
                    known = Facts::read(&found, MODERN);
                    Era::Modern
                }
                Ok(Ok(Err(e))) if e.get("code").and_then(Value::as_i64) == Some(UNSUPPORTED_VERSION) => return Err(speaks_modern(&e["data"]).err().unwrap_or_else(|| said(&e)).into()),
                // It ended, or its output closed, rather than answer.
                Ok(Err(_)) => return Err(Ended(p.last_words.now().await)),
                Ok(Ok(Err(e))) if era == Era::Modern => return Err(said(&e).into()),
                // Any other error, or none in time: a legacy server.
                _ => Era::Legacy,
            };
        }
        if p.era == Era::Legacy {
            let hello = match p.request_in(Era::Legacy, "initialize", greeting(), &how).await {
                // Ended, and not in another way: with why, if it said so.
                Err(e) if p.has_ended().await => {
                    tracing::info!("An MCP server ended as it was greeted: {e}");
                    return Err(Ended(p.last_words.now().await));
                }
                hello => hello?.map_err(|e| said(&e))?,
            };
            known = Facts::read(&hello, &chosen(&hello)?);
            p.tell(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &Clock::start(), None).await?;
        }
        let era = p.era;
        Ok((p, era, known))
    }

    /// One that was started with its input, its output and its errors in Demido's hands.
    fn of(mut child: tokio::process::Child, scratch: Option<crate::sandbox::Scratch>, era: Era, command: &str) -> Result<Self> {
        let stdin = child.stdin.take().ok_or_else(|| Error::Other("The server has no input to talk to it by.".into()))?;
        let stdout = BufReader::new(child.stdout.take().ok_or_else(|| Error::Other("The server has no output to hear it by.".into()))?);
        let last_words = LastWords::of(child.stderr.take());
        Ok(Self { child, _scratch: scratch, stdin, stdout, line: Vec::new(), last_words, starts: started_by(command), read: 0, next: 0, era })
    }

    /// Whether the program is not running any more, a moment left for it to be so.
    async fn has_ended(&mut self) -> bool {
        tokio::time::timeout(Duration::from_millis(300), self.child.wait()).await.is_ok()
    }

    async fn send(&mut self, v: &Value) -> Result<()> {
        self.stdin.write_all(format!("{v}\n").as_bytes()).await?;
        self.stdin.flush().await?;
        Ok(())
    }

    /// Sends a request and reads until its answer.
    pub(super) async fn request(&mut self, method: &str, params: Value, how: &How<'_>) -> Result<Answered> {
        self.request_in(self.era, method, params, how).await
    }

    /// Tells it something, for no longer than a request may take: one that does not read what it is told would hold this
    /// up for ever.
    async fn tell(&mut self, v: &Value, clock: &Clock, stop: Option<&AtomicBool>) -> Result<()> {
        tokio::select! {
            sent = self.send(v) => sent,
            () = tokio::time::sleep(clock.left()) => Err(clock.over()),
            () = stopped(stop) => Err(Error::Stopped(YOU_STOPPED_IT.into())),
        }
    }

    /// The next line it says, or `None` when it says no more. Never more than is read of a server in all: a line may have
    /// no end. What came of one stays when nobody waits for the rest.
    async fn next_line(&mut self) -> Result<Option<Vec<u8>>> {
        let left = MOST_ANSWER.saturating_sub(self.read + self.line.len()) as u64;
        // One more than that, so that too much is told from just enough.
        let n = (&mut self.stdout).take(left + 1).read_until(b'\n', &mut self.line).await?;
        if self.read + self.line.len() > MOST_ANSWER {
            return Err(Error::Invalid(format!("The server said more than Demido reads ({} MB).", MOST_ANSWER / 1_000_000)));
        }
        if n == 0 && self.line.is_empty() {
            return Ok(None);
        }
        self.read += self.line.len();
        Ok(Some(std::mem::take(&mut self.line)))
    }

    async fn request_in(&mut self, era: Era, method: &str, params: Value, how: &How<'_>) -> Result<Answered> {
        self.next += 1;
        let id = self.next;
        let mut clock = Clock::start();
        let asked = self.asked(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": with_meta(era, params, how, id) }), id, &mut clock, how).await;
        if let Err(Error::Stopped(_)) = &asked {
            // Told in a moment or not at all: it is ended after this in any case.
            let stop = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": id, "reason": "The person stopped it." } });
            let _ = tokio::time::timeout(Duration::from_millis(300), self.send(&stop)).await;
        }
        asked.map_err(|e| unanswered(method, e))
    }

    /// Why it says no more. One that never ran has done nothing, and that is certain only where the shell that was to start
    /// it says so itself: its own name first, then the program's, and the two ends it has for this (126: it may not be
    /// run, 127: it is not there). Its other words are in the system's language. Windows' shell has no such ends.
    async fn ended(&mut self) -> Error {
        let said = self.last_words.now().await;
        let code = tokio::time::timeout(Duration::from_millis(300), self.child.wait()).await.ok().and_then(|s| s.ok()?.code());
        let by_the_shell = self.starts.as_ref().is_some_and(|its| said.starts_with("/bin/sh: ") && said.contains(&format!(": {its}: ")));
        if self.read == 0 && by_the_shell && matches!(code, Some(126 | 127)) {
            return Error::NotFound("The server could not be started, so nothing was done: its program is not here any more, or may not be run. Tools shows how it is started.".into());
        }
        Error::Invalid("The server ended without answering.".into())
    }

    async fn asked(&mut self, request: &Value, id: i64, clock: &mut Clock, how: &How<'_>) -> Result<Answered> {
        // One that is gone already reads nothing: why it is, is said below.
        match self.tell(request, clock, how.stop).await {
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::BrokenPipe => return Err(self.ended().await),
            told => told?,
        }
        loop {
            let line = tokio::select! {
                line = self.next_line() => line?,
                () = tokio::time::sleep(clock.left()) => return Err(clock.over()),
                () = stopped(how.stop) => return Err(Error::Stopped(YOU_STOPPED_IT.into())),
            };
            let Some(line) = line else { return Err(self.ended().await) };
            // A line that is not a message is a program's own talk: left out.
            let Ok(message) = serde_json::from_slice::<Value>(&line) else { continue };
            match heard(&message, id) {
                Heard::Answer(answer) => return Ok(answer),
                Heard::Progress(p) => {
                    clock.heard();
                    if let Some(tell) = how.progress {
                        tell(p);
                    }
                }
                Heard::Asks(answer) => self.tell(&answer, clock, how.stop).await?,
                Heard::Nothing => {}
            }
        }
    }

    /// Its input closed first, as the specification asks, then ended.
    pub(super) async fn end(self) {
        let Self { mut child, stdin, .. } = self;
        drop(stdin);
        if tokio::time::timeout(Duration::from_millis(300), child.wait()).await.is_err() {
            let _ = child.kill().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_says_is_told_apart() {
        let progress = json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progressToken": 7, "progress": 3, "total": 10, "message": "reading\nthe index" } });
        match heard(&progress, 7) {
            Heard::Progress(p) => assert_eq!(p.told(), "3 of 10: reading the index"),
            _ => panic!("progress of request 7"),
        }
        assert!(matches!(heard(&progress, 8), Heard::Nothing), "of another request");
        assert!(matches!(heard(&json!({ "id": 7, "result": { "a": 1 } }), 7), Heard::Answer(Ok(_))));
        assert!(matches!(heard(&json!({ "id": 7, "error": { "code": -1 } }), 7), Heard::Answer(Err(_))));
        assert!(matches!(heard(&json!({ "id": 6, "result": {} }), 7), Heard::Nothing));
        // What a server asks of Demido is refused, but for whether it is there.
        assert!(matches!(heard(&json!({ "id": "r1", "method": "sampling/createMessage" }), 7), Heard::Asks(a) if a["error"]["code"] == NO_SUCH_METHOD && a["id"] == "r1"));
        assert!(matches!(heard(&json!({ "id": 7, "method": "ping" }), 7), Heard::Asks(a) if a["result"] == json!({})));
    }

    #[test]
    fn why_a_program_ended_is_the_line_that_says_so() {
        assert_eq!(
            why("node:internal/modules/cjs/loader:1\n  throw err;\n\nError: Cannot find module '/srv/a.js'\n    at f (node:internal:1)\n  code: 'MODULE_NOT_FOUND'\n}\n\nNode.js v24.1.0\n"),
            "Error: Cannot find module '/srv/a.js'"
        );
        assert_eq!(why("Traceback (most recent call last):\n  File \"s.py\"\nModuleNotFoundError: No module named 'mcp'\n"), "ModuleNotFoundError: No module named 'mcp'");
        assert_eq!((why("ready\nbye\n").as_str(), why(" \n").as_str()), ("bye", ""));
    }

    /// A made-up server of a few words of the shell, with nothing of others in it: started as it is, without walls.
    #[cfg(unix)]
    fn by_sh(script: &str) -> Program {
        let piped = std::process::Stdio::piped;
        let child = tokio::process::Command::new("sh").args(["-c", script]).stdin(piped()).stdout(piped()).stderr(piped()).kill_on_drop(true).spawn().unwrap();
        Program::of(child, None, Era::Modern, script).unwrap()
    }

    /// What came of a request, or `None` when nothing did for a good while.
    #[cfg(unix)]
    async fn within(p: &mut Program, args: Value, stop: Option<&AtomicBool>) -> Option<Result<Answered>> {
        let how = How { stop, ..How::default() };
        tokio::time::timeout(Duration::from_secs(8), p.request("tools/call", args, &how)).await.ok()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_that_never_ends_its_line_is_read_no_further_than_anything_else() {
        let mut p = by_sh("head -c 40000000 /dev/zero; sleep 30");
        let said = within(&mut p, json!({}), None).await.expect("it is given up as soon as it said too much");
        assert!(said.unwrap_err().to_string().contains("more than Demido reads"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_that_does_not_read_what_it_is_told_holds_nothing_up() {
        let large = json!({ "text": "a".repeat(1_000_000) });
        let pings = r#"yes '{"jsonrpc":"2.0","id":"p","method":"ping"}' | head -c 6000000; sleep 30"#;
        for (script, args) in [("sleep 30", large), (pings, json!({}))] {
            let mut p = by_sh(script);
            let stop = AtomicBool::new(false);
            let asked = within(&mut p, args, Some(&stop));
            let (said, ()) = tokio::join!(asked, async {
                tokio::time::sleep(Duration::from_millis(500)).await;
                stop.store(true, Ordering::Relaxed);
            });
            assert!(matches!(said, Some(Err(Error::Stopped(_)))), "{script}: {said:?}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_is_no_text_is_a_programs_own_talk() {
        let mut p = by_sh(r#"printf '\377\376 ready\n'; read asked; echo '{"jsonrpc":"2.0","id":1,"result":{"ok":true}}'; sleep 30"#);
        assert_eq!(within(&mut p, json!({}), None).await.expect("answered").unwrap(), Ok(json!({ "ok": true })));
    }

    /// A program that was taken off the computer: its tool did nothing, and "it is not known" would be wrong. Started as
    /// the tools start one, with and without the sandbox: what the shell says is not made up here.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_that_never_ran_did_nothing() {
        let dir = crate::testing::TempDir::new("demido-never-ran");
        std::fs::write(dir.join("a list.txt"), "no program").unwrap();
        for sandbox in [crate::sandbox::Sandbox::find(), crate::sandbox::Sandbox::not_looked_for()] {
            let ask = async |command: &str| {
                let (child, scratch) = sandbox.start_piped(&dir, None, command).unwrap();
                let mut p = Program::of(child, scratch, Era::Modern, command).unwrap();
                within(&mut p, json!({}), None).await.expect("it ended").unwrap_err()
            };
            for command in ["demido-no-such-server --local", "KEY=1 demido-no-such-server", "/nowhere/server", "'./a list.txt' --local"] {
                let said = ask(command).await;
                assert!(matches!(&said, Error::NotFound(why) if why.contains("nothing was done")), "{command}: {said:?}");
            }
            // One that ran may have done its work, whatever it says and however it ends.
            for command in ["sh -c 'exit 127'", "sh -c 'read asked; demido-no-such-server'", "echo ready; demido-no-such-server", "read asked; demido-no-such-server"] {
                let said = ask(command).await;
                assert!(matches!(said, Error::Unsure(_)), "{command}: {said:?}");
            }
        }
    }

    #[test]
    fn the_program_a_command_starts_is_its_first_word() {
        for (command, its) in [
            ("npx -y notes", Some("npx")),
            ("  A=1 B=2 notes --x", Some("notes")),
            ("'/no where/notes' a", Some("/no where/notes")),
            ("A='1 2' notes", None),
            ("'=é' notes", None),
            ("A='x' 'b c' d", Some("b c")),
            ("$HOME/notes", None),
            ("", None),
        ] {
            assert_eq!(started_by(command).as_deref(), its, "{command}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn of_a_tool_that_was_asked_nobody_says_to_try_again() {
        let mut p = by_sh("read asked");
        let said = within(&mut p, json!({}), None).await.expect("it ended").unwrap_err();
        assert!(matches!(&said, Error::Unsure(why) if why.contains("not known")), "{said:?}");
        let mut p = by_sh("read asked");
        let said = p.request("tools/list", json!({}), &How::default()).await.unwrap_err();
        assert!(!matches!(said, Error::Unsure(_)), "a list is asked for again: {said:?}");
    }

    #[test]
    fn a_server_may_ask_the_person_only_when_they_are_there() {
        let asks = |how: &How<'_>| modern_meta(how, 1)["io.modelcontextprotocol/clientCapabilities"].clone();
        assert_eq!(asks(&How::default()), json!({}));
        assert_eq!(asks(&How { person: true, ..How::default() })["elicitation"]["url"], json!({}));
        assert!(modern_meta(&How::default(), 1).get("progressToken").is_none());
        assert_eq!(with_meta(Era::Legacy, json!({ "a": 1 }), &How::default(), 1), json!({ "a": 1 }), "a legacy server is told of no progress when nobody listens");
    }

    #[test]
    fn what_a_server_is_called_is_read_from_either_place() {
        let modern = json!({ "supportedVersions": ["2026-07-28"], "capabilities": { "tools": {}, "resources": {} }, "_meta": { "io.modelcontextprotocol/serverInfo": { "name": "notes", "version": "2" } }, "instructions": "  Be kind. " });
        let f = Facts::read(&modern, MODERN);
        assert_eq!((f.title.as_deref(), f.version.as_deref(), f.instructions.as_deref(), f.tools, f.prompts, f.resources), (Some("notes"), Some("2"), Some("Be kind."), true, false, true));
        let legacy = json!({ "protocolVersion": "2025-06-18", "serverInfo": { "name": "n", "title": "Notes" }, "capabilities": { "prompts": {} } });
        let f = Facts::read(&legacy, &chosen(&legacy).unwrap());
        assert_eq!((f.title.as_deref(), f.prompts, f.speaks.as_str()), (Some("Notes"), true, "2025-06-18"));
        assert!(chosen(&json!({ "protocolVersion": "2031-01-01" })).is_err());
        assert!(speaks_modern(&json!({ "supportedVersions": ["2027-01-01"] })).unwrap_err().to_string().contains("2027-01-01"));
    }
}
