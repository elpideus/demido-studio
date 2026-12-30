//! The runtime's router: starting it, stopping it, and talking to it.
//!
//! What it answers was read from llama.cpp's server documentation and then seen on the real program
//! (research note 12; `core/dev/router-trial.py` shows it again).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::events::EventLog;
use crate::lines::{Lines, data_in};
use crate::runtime::Installed;
use crate::stopping::unless_stopped;
use crate::{Error, Result, now_ms};

/// The note that says a router is running, so that a later Demido can end one that was left behind.
const NOTE: &str = "router.json";
pub(super) const MIB: u64 = 1024 * 1024;
/// How long the router may take to make room for a model before it begins to load it.
const MAKES_ROOM_WITHIN: Duration = Duration::from_secs(120);

/// Everything needed to start the runtime's serving program.
pub struct Launch {
    /// The installed runtime's folder.
    pub root: PathBuf,
    /// The serving program, inside `root`.
    pub server: String,
    /// Folders inside `root` that hold libraries the program needs.
    pub lib_dirs: Vec<String>,
    pub args: Vec<String>,
    /// The port it was told to listen on, on this computer only.
    pub port: u16,
}

/// A started runtime.
pub trait Running: Send + Sync {
    fn alive(&mut self) -> bool;
    /// Asks it to end, waits a moment, and makes sure it has. May take seconds: call it off the request threads.
    fn stop(&mut self);
    /// Its process number, for the note. `None` when it is not a process of its own (a stand-in in tests).
    fn pid(&self) -> Option<u32>;
}

/// How the runtime is started. The real one starts the program; a test starts a stand-in.
pub trait Launcher: Send + Sync {
    fn launch(&self, plan: &Launch) -> Result<Box<dyn Running>>;
}

/// Starts the real program.
pub struct ProcessLauncher;

impl Launcher for ProcessLauncher {
    fn launch(&self, plan: &Launch) -> Result<Box<dyn Running>> {
        let mut command = crate::runtime::command(&plan.root, &plan.server, &plan.lib_dirs);
        command.args(&plan.args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let child = command.spawn().map_err(|e| Error::Other(format!("The model runtime could not be started: {e}")))?;
        #[cfg(windows)]
        let job = {
            use std::os::windows::io::AsRawHandle;
            crate::sandbox::job::Job::ends_with_us(child.as_raw_handle() as _)
        };
        Ok(Box::new(Process {
            child,
            #[cfg(windows)]
            job,
        }))
    }
}

struct Process {
    child: std::process::Child,
    /// The runtime and the model processes it starts: Windows ends them with Demido, so that a crash leaves none holding
    /// the graphics card.
    #[cfg(windows)]
    job: Option<crate::sandbox::job::Job>,
}

impl Running for Process {
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Asked, not killed: the router ends its own model processes when it is asked to end. Windows has no such request for a
    /// program without a window: there the router is ended with everything it started, once its models were unloaded.
    #[cfg(unix)]
    fn stop(&mut self) {
        if !self.alive() {
            return;
        }
        ask_to_end(self.child.id());
        let until = Instant::now() + Duration::from_secs(5);
        while self.alive() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(25));
        }
        if self.alive() {
            self.child.kill().ok();
        }
        self.child.wait().ok();
    }

    #[cfg(not(unix))]
    fn stop(&mut self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.end();
        }
        self.child.kill().ok();
        self.child.wait().ok();
    }

    fn pid(&self) -> Option<u32> {
        Some(self.child.id())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Asks a process to end and lets it tidy up (SIGTERM).
#[cfg(unix)]
fn ask_to_end(pid: u32) {
    let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Ends a router that an earlier Demido left running (it was killed, or crashed), so it stops holding memory.
/// Only a process that is named in the note and really is the runtime's program is touched. On Windows none is left: it ended
/// with that Demido.
pub(super) fn end_leftover(work: &Path) {
    let note = work.join(NOTE);
    #[cfg_attr(not(unix), expect(unused_variables))]
    let Some(pid) = std::fs::read(&note).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok()).and_then(|v| v["pid"].as_u64()) else { return };
    #[cfg(unix)]
    {
        let named = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        if named.contains("llama-server") {
            tracing::warn!("A model runtime from an earlier run was still there (process {pid}). Ending it.");
            ask_to_end(pid as u32);
        }
    }
    std::fs::remove_file(note).ok();
}

fn free_port() -> Result<u16> {
    // Ask the system for any free port, note it, and give it back. The runtime takes it a moment later.
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn new_key() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// A model as the router lists it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Seen {
    pub id: String,
    /// `unloaded`, `loading` or `loaded`.
    pub state: String,
    pub context_length: Option<u64>,
    /// What it needs on the first graphics device at the pinned context, in MiB. `None` until measured.
    pub needs_mb: Option<u64>,
    /// That device's whole memory, in MiB.
    pub device_total_mb: Option<u64>,
    /// What one token of context takes on that device, in bytes: the context's share of the measure.
    pub kv_per_token: Option<f64>,
    /// What the model takes there besides its context (its weights and the runtime's working space), in MiB.
    pub fixed_mb: Option<u64>,
    /// What its context takes there, in MiB. The experts' cache is counted in it (seen on the real runtime, K37).
    pub context_mb: Option<u64>,
    /// The context it was measured at, in tokens.
    pub n_ctx: Option<u64>,
    /// What is free on that device now, in MiB, as the runtime measured it.
    pub free_mb: Option<u64>,
    /// What the model's weights take in the computer's memory, in MiB: its experts, run with them there.
    pub host_mb: Option<u64>,
    /// Whether the runtime would give it its experts in the computer's memory (`--cpu-moe` on its command line), and
    /// the card's memory for their cache (`--moe-cache-mib`). What the runtime has, not what Demido meant.
    pub cpu_moe: bool,
    pub expert_cache_mib: Option<u64>,
    /// How many layers' feed-forward weights the runtime would keep in the computer's memory (`--n-cpu-ffn`, a dense
    /// model run that way: K41). `None` without the flag.
    pub cpu_ffn: Option<u32>,
    /// Whether the runtime has measured it as its command line is now, or is measuring it now (just after it
    /// started or read its presets again: seen on the real runtime, under a second for Qwen4 35B A3B).
    pub measured: bool,
    pub measuring: bool,
    /// Not measured yet, its turn to come: just after it starts, the runtime measures each model in turn, a few
    /// tenths of a second each (b12977, seen 2026-12-11: Qwen4 35B A3B's turn 2.1 s after it answered).
    pub unmeasured: bool,
}

fn seen_in(listing: &Value) -> Vec<Seen> {
    listing["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let device = m["memory"]["min"]["devices"].as_array().and_then(|all| all.iter().find(|d| d["kind"] == "device"));
            let host = m["memory"]["min"]["devices"].as_array().and_then(|all| all.iter().find(|d| d["kind"] == "host"));
            let bytes = |d: &Value, part: &str| d[part].as_u64().unwrap_or(0);
            let args: Vec<&str> = m["status"]["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let after = |flag: &str| args.iter().position(|a| *a == flag).and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<u64>().ok());
            Some(Seen {
                id: m["id"].as_str()?.to_string(),
                state: m["status"]["value"].as_str().unwrap_or("unloaded").to_string(),
                context_length: m["context_length"].as_u64(),
                needs_mb: device.map(|d| (bytes(d, "model") + bytes(d, "context") + bytes(d, "compute")).div_ceil(MIB)),
                device_total_mb: device.and_then(|d| d["total"].as_u64()).map(|b| b / MIB),
                kv_per_token: device.zip(m["memory"]["min"]["n_ctx"].as_u64().filter(|n| *n > 0)).map(|(d, n)| bytes(d, "context") as f64 / n as f64).filter(|b| *b > 0.0),
                fixed_mb: device.map(|d| (bytes(d, "model") + bytes(d, "compute")).div_ceil(MIB)),
                context_mb: device.map(|d| bytes(d, "context").div_ceil(MIB)),
                n_ctx: m["memory"]["min"]["n_ctx"].as_u64().filter(|n| *n > 0),
                free_mb: device.and_then(|d| d["free"].as_u64()).map(|b| b / MIB),
                host_mb: host.map(|d| bytes(d, "model").div_ceil(MIB)).filter(|mb| *mb > 0),
                cpu_moe: args.contains(&"--cpu-moe"),
                expert_cache_mib: after("--moe-cache-mib"),
                cpu_ffn: after("--n-cpu-ffn").map(|n| n.min(u32::MAX as u64) as u32),
                measured: m["memory"]["status"] == "measured",
                measuring: m["memory"]["status"] == "measuring",
                unmeasured: m["memory"]["status"] == "unmeasured",
            })
        })
        .collect()
}

/// Sends a request to the router and reads what it says.
async fn said(request: reqwest::RequestBuilder) -> Result<Value> {
    let res = request.send().await.map_err(|e| Error::Other(format!("The model runtime did not answer: {e}")))?;
    let status = res.status();
    let answer: Value = res.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(Error::Other(format!("The model runtime refused ({status}): {}", answer["error"]["message"].as_str().unwrap_or("it did not say why"))));
    }
    Ok(answer)
}

/// Nothing is started any more, or what was being started is ended.
pub(super) fn ended_with_demido() -> Error {
    Error::Stopped("Demido is being stopped, so the model runtime is not started.".into())
}

pub(super) struct Router {
    running: Box<dyn Running>,
    base: String,
    key: String,
    http: reqwest::Client,
    note: PathBuf,
}

impl Router {
    /// Starts the router and waits until it answers. When Demido is being stopped meanwhile (`closing`), it is ended.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(launcher: &dyn Launcher, work: &Path, root: &Path, runtime: &Installed, models_dir: &Path, presets: &Path, margin_mb: u64, closing: &AtomicBool) -> Result<Self> {
        let Some(server) = runtime.server.clone() else {
            return Err(Error::Other(format!(
                "The model runtime, {}, is not whole: the program in it that runs models is missing. Remove it and install it again, on the Setup screen.",
                runtime.name
            )));
        };
        std::fs::create_dir_all(work)?;
        let (port, key) = (free_port()?, new_key());
        let key_file = work.join("router.key");
        crate::files::write_private(&key_file, format!("{key}\n"))?;
        let log = work.join("router.log");
        let text = |p: &Path| p.to_string_lossy().into_owned();
        #[rustfmt::skip]
        let args: Vec<String> = [
            "--models-dir", &text(models_dir),
            // This computer only, a port of our own, a key of our own.
            "--host", "127.0.0.1", "--port", &port.to_string(), "--api-key-file", &text(&key_file),
            // Nothing loads unless Demido asks. No second web UI. (Its own tools stay off unless asked for; they are not.)
            "--no-models-autoload", "--no-webui",
            // The limit is memory, not a count.
            "--models-max", "0", "--models-memory-margin", &margin_mb.to_string(),
            // The context, always pinned (left alone, a model takes the largest that fits): for every model,
            // and each model's own, in the presets. Not on this line, which would win over a model's own.
            "--models-preset", &text(presets),
            "--log-file", &text(&log),
        ].iter().map(|s| s.to_string()).collect();
        let mut running = launcher.launch(&Launch { root: root.to_path_buf(), server, lib_dirs: runtime.lib_dirs.clone(), args, port })?;
        let note = work.join(NOTE);
        if let Some(pid) = running.pid() {
            crate::files::write(&note, json!({ "pid": pid, "port": port, "started_at": now_ms() }).to_string()).ok();
        }
        // Never through a proxy: this is a program on this computer.
        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build().map_err(|e| Error::Other(e.to_string()))?;
        let base = format!("http://127.0.0.1:{port}");
        let started = Instant::now();
        loop {
            if !running.alive() {
                std::fs::remove_file(&note).ok();
                return Err(Error::Other(format!("The model runtime ended as soon as it was started. What it said is in {}.", log.display())));
            }
            match unless_stopped(closing, http.get(format!("{base}/health")).send()).await {
                Some(Ok(r)) if r.status().is_success() => break,
                Some(_) => {}
                None => {
                    let _ = tokio::task::spawn_blocking(move || running.stop()).await;
                    std::fs::remove_file(&note).ok();
                    return Err(ended_with_demido());
                }
            }
            if started.elapsed() > Duration::from_secs(30) {
                running.stop();
                std::fs::remove_file(&note).ok();
                return Err(Error::Other(format!("The model runtime was started and did not answer within 30 seconds. What it said is in {}.", log.display())));
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        Ok(Self { running, base, key, http, note })
    }

    pub fn alive(&mut self) -> bool {
        self.running.alive()
    }

    pub fn address(&self) -> String {
        self.base.clone()
    }

    pub fn key(&self) -> String {
        self.key.clone()
    }

    async fn ask(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut request = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(&self.key);
        if let Some(body) = body {
            request = request.json(&body);
        }
        said(request).await
    }

    /// The models the router knows. `look_again` makes it look at the folder again, so new files are seen.
    pub async fn models(&self, look_again: bool) -> Result<Vec<Seen>> {
        Ok(seen_in(&self.ask(reqwest::Method::GET, if look_again { "/models?reload=1" } else { "/models" }, None).await?))
    }

    /// Asks for a model to be loaded. Answered once it begins: before that the runtime measures it and unloads others to
    /// make room, which can take many seconds. So what this gives stands by itself, and nobody holds the router for it.
    pub fn load(&self, id: &str) -> impl Future<Output = Result<()>> + Send + use<> {
        let request = self.http.post(format!("{}/models/load", self.base)).bearer_auth(&self.key).timeout(MAKES_ROOM_WITHIN).json(&json!({ "model": id }));
        async move { said(request).await.map(|_| ()) }
    }

    pub async fn unload(&self, id: &str) -> Result<()> {
        self.ask(reqwest::Method::POST, "/models/unload", Some(json!({ "model": id }))).await.map(|_| ())
    }

    /// What the runtime knows about a loaded model: its template, what the template supports, what the model takes in.
    pub async fn props(&self, id: &str) -> Result<Value> {
        self.ask(reqwest::Method::GET, &format!("/props?model={id}"), None).await
    }

    /// Ends it. May take a second or two.
    pub fn stop(mut self) {
        let mine = self.running.pid();
        self.running.stop();
        // A new router may have been started while this one was ending, and the note is then about that one.
        let noted = std::fs::read(&self.note).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok()).and_then(|v| v["pid"].as_u64());
        if mine.is_some() && noted == mine.map(u64::from) {
            std::fs::remove_file(&self.note).ok();
        }
    }
}

/// What a model can do, as the runtime reports it for a loaded model (research note 13).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Abilities {
    /// What thinking can be set to, besides off. Empty: the model does not think. `["on"]`: on or off.
    /// Otherwise the levels the model's template knows.
    pub thinking: Vec<String>,
    /// What it takes in besides text: `images`, `sound`, `video`.
    pub takes: Vec<String>,
    /// Whether its template has a place for tools of its own.
    pub tools: bool,
}

pub(crate) fn abilities_in(props: &Value) -> Abilities {
    let caps = &props["chat_template_caps"];
    let levels: Vec<String> = caps["reasoning_effort_levels"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).filter(|l| !l.eq_ignore_ascii_case("none")).map(str::to_string).collect();
    // A template that can be told to think or not names the switch. One with levels lists them.
    let thinking = if !levels.is_empty() {
        levels
    } else if props["chat_template"].as_str().is_some_and(|t| t.contains("enable_thinking")) {
        vec!["on".to_string()]
    } else {
        Vec::new()
    };
    let takes = [("vision", "images"), ("audio", "sound"), ("video", "video")].iter().filter(|(key, _)| props["modalities"][key] == true).map(|(_, word)| word.to_string()).collect();
    Abilities { thinking, takes, tools: caps["supports_tool_calls"] == true }
}

/// Tells the runtime to end the thought a model is in and go on to its answer. Works only for an answer
/// that was asked for with `reasoning_control`. False when there was nothing to end.
pub(super) async fn end_thought(base: &str, key: &str, model: &str, answer: &str) -> Result<bool> {
    let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build().map_err(|e| Error::Other(e.to_string()))?;
    let res = http
        .post(format!("{base}/v1/chat/completions/control"))
        .bearer_auth(key)
        .json(&json!({ "id": answer, "action": "reasoning_end", "model": model }))
        .send()
        .await
        .map_err(|e| Error::Other(format!("The model runtime did not answer: {e}")))?;
    let said: Value = res.json().await.unwrap_or(Value::Null);
    Ok(said["success"] == true)
}

/// A piece of an answer as it arrives.
pub enum Piece<'a> {
    /// The model has begun: it reads what it was asked. Until then the question waited for its turn, or for the
    /// provider.
    Begun,
    /// The provider had no room for the question now, and is asked again: what the person is told while it waits.
    Busy(&'a str),
    /// The runtime's own name for this answer. Comes first, once. It is what a thought is ended by.
    Started(&'a str),
    /// Part of what the model says to the person.
    Text(&'a str),
    /// Part of what the model thinks first, when it thinks.
    Thought(&'a str),
    /// All the text so far was the thought: the model only now closed one that was never opened.
    WasThought,
}

/// What the runtime sent back for one question.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub content: String,
    pub thought: String,
    pub timings: crate::sessions::Timings,
    /// True when it was stopped from outside before the model was done.
    pub stopped: bool,
    /// True when the model did not come to its own end: it had no room left, or had written the most it was asked for.
    pub ran_out: bool,
    /// True when the provider's own safety rules ended it before the model was done.
    pub declined: bool,
    /// True when it was stopped because the model had begun to repeat itself. Set by whoever was listening.
    pub went_round: bool,
    /// True when what was written is a request for a tool where an answer should be. Set by whoever was listening.
    pub not_an_answer: bool,
    /// A chart in it could not be drawn, and the model wrote that chart again (DECISIONS L36).
    pub chart_again: bool,
    /// Its thought was ended by Demido, and why. Set by whoever was listening.
    pub thought_ended: Option<ThoughtEnded>,
    /// A program on this computer gave it, with a loop of its own: it may end with what it did, and no word.
    pub by_a_program: bool,
}

/// Why Demido ended a model's thought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThoughtEnded {
    WentRound,
    NoRoom,
}

/// A runtime that has begun an answer says something at least every half minute, if only that it is still there
/// (llama.cpp b12977). Silent for this long, it is not answering any more.
const SILENT_FOR: Duration = Duration::from_secs(120);

/// Asks a loaded model and passes on its answer piece by piece. Ends when the model is done, when `stop` is
/// set (the connection is dropped, which is how the runtime is told to stop writing), or when it fails: an answer
/// that broke off on the way is an error, never an answer. What was heard of it until then was passed on.
pub(super) async fn stream_answer(base: &str, key: &str, body: Value, stop: &std::sync::atomic::AtomicBool, heard: &mut (dyn FnMut(Piece) + Send)) -> Result<Answer> {
    let http = reqwest::Client::builder().no_proxy().build().map_err(|e| Error::Other(e.to_string()))?;
    let started = Instant::now();
    let mut answer = Answer::default();
    // No time limit here: the runtime says nothing at all until it has room for the question (a model that answers one
    // at a time may be busy with a long answer to another), and that is no failure. The person can stop it meanwhile.
    let asked = unless_stopped(stop, http.post(format!("{base}/v1/chat/completions")).bearer_auth(key).json(&body).send()).await;
    let Some(asked) = asked else {
        answer.stopped = true;
        return Ok(answer);
    };
    let mut res = asked.map_err(|e| Error::Other(format!("The model runtime did not answer: {e}")))?;
    if !res.status().is_success() {
        let said: Value = res.json().await.unwrap_or(Value::Null);
        return Err(refusal("refused", &said["error"]));
    }
    heard(Piece::Begun);
    let mut lines = Lines::default();
    let (mut named, mut ended) = (false, false);
    let mut over = false;
    while !over {
        // Looked at before each piece, too: what is ready goes before a stop below, and a model may write as fast as it
        // is read. One that has said its end is whole.
        if !ended && stop.load(std::sync::atomic::Ordering::Relaxed) {
            answer.stopped = true;
            break;
        }
        // Nor on the whole answer: a long one is not a failure. A silence is.
        let Some(piece) = unless_stopped(stop, tokio::time::timeout(SILENT_FOR, res.chunk())).await else {
            answer.stopped = true;
            break;
        };
        match piece {
            Err(_) => return Err(Error::Other(format!("The model runtime said nothing for {} seconds in the middle of the answer, so Demido stopped waiting. Ask again.", SILENT_FOR.as_secs()))),
            Ok(Err(e)) => {
                tracing::info!("An answer of the model runtime broke off: {}", crate::runtime::root_cause(&e));
                return Err(ended_early());
            }
            Ok(Ok(Some(piece))) => lines.push(&piece),
            Ok(Ok(None)) => over = true,
        }
        while let Some(line) = lines.next_line().or_else(|| if over { lines.rest() } else { None }) {
            let Some(text) = data_in(&line) else { continue };
            if text == "[DONE]" {
                ended = true;
                continue;
            }
            let Ok(said) = serde_json::from_str::<Value>(text) else { continue };
            // The runtime says that it failed in the middle of an answer that began well (llama.cpp b12977).
            if said["error"].is_object() {
                return Err(refusal("failed in the middle of the answer", &said["error"]));
            }
            if !named && let Some(id) = said["id"].as_str() {
                named = true;
                heard(Piece::Started(id));
            }
            let choice = &said["choices"][0];
            let delta = &choice["delta"];
            if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                answer.content.push_str(text);
                heard(Piece::Text(text));
            }
            if let Some(text) = delta["reasoning_content"].as_str().filter(|t| !t.is_empty()) {
                answer.thought.push_str(text);
                heard(Piece::Thought(text));
            }
            if let Some(why) = choice["finish_reason"].as_str() {
                ended = true;
                answer.ran_out = why == "length";
            }
            // The last line before the end carries the runtime's own count of what it did.
            let t = &said["timings"];
            if t.is_object() {
                answer.timings.reused = t["cache_n"].as_u64().unwrap_or(0);
                answer.timings.read = t["prompt_n"].as_u64().unwrap_or(0);
                answer.timings.written = t["predicted_n"].as_u64().unwrap_or(0);
                answer.timings.per_second = t["predicted_per_second"].as_f64().unwrap_or(0.0);
            }
        }
    }
    // The connection closed, and the runtime never said that the answer was over: its model was ended half way.
    if !ended && !answer.stopped {
        return Err(ended_early());
    }
    answer.timings.took_ms = started.elapsed().as_millis() as u64;
    Ok(answer)
}

/// The runtime, or the model in it, ended half way.
fn ended_early() -> Error {
    Error::Other("The model runtime ended in the middle of the answer. Ask again.".into())
}

/// Why the runtime did not answer, or did not go on answering: what it did, and its own words for it.
fn refusal(did: &str, error: &Value) -> Error {
    if error["type"] == "exceed_context_size_error" {
        Error::TooLong(format!(
            "This conversation is {} tokens long and the model is loaded with room for {}. It does not fit, even made shorter. Start a new session, or raise \"Context size\" in Settings.",
            error["n_prompt_tokens"], error["n_ctx"]
        ))
    } else {
        Error::Other(format!("The model runtime {did}: {}", error["message"].as_str().unwrap_or("it did not say why")))
    }
}

/// Reads the router's own news (`/models/sse`) for as long as it runs, and passes it on as Demido's.
pub(super) async fn pass_on_news(base: String, key: String, events: Arc<EventLog>, ending: Arc<std::sync::Mutex<HashSet<String>>>) {
    let Ok(http) = reqwest::Client::builder().no_proxy().build() else { return };
    let Ok(mut res) = http.get(format!("{base}/models/sse")).bearer_auth(key).send().await else { return };
    let mut lines = Lines::default();
    while let Ok(Some(piece)) = res.chunk().await {
        lines.push(&piece);
        // One piece of news per line that starts with "data:".
        while let Some(line) = lines.next_line() {
            if let Some(said) = data_in(&line).and_then(|text| serde_json::from_str::<Value>(text).ok()) {
                super::news_from(&events, &ending, &said);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_routers_list_is_read_as_the_real_one_sends_it() {
        // Shapes as the real router (llama.cpp b12359) sent them on 2026-11-21, shortened.
        let listing = json!({ "data": [
            { "id": "Qwen3-0.6B-Q8_0", "status": { "value": "loaded", "args": ["llama-server"] }, "context_length": 40960,
              "memory": { "status": "measured", "min": { "n_ctx": 4096, "devices": [
                  { "kind": "device", "name": "CUDA0", "model": 633495552u64, "context": 469762048u64, "compute": 323829760u64, "total": 12486574080u64, "free": 11523850240u64 },
                  { "kind": "host", "name": "Host", "model": 0, "context": 0, "compute": 16793600 } ] } } },
            { "id": "Qwen3-1.7B-Q8_0", "status": { "value": "unloaded" }, "context_length": 40960, "memory": { "status": "unmeasured", "min": null } },
            { "status": { "value": "loaded" } },
        ] });
        let seen = seen_in(&listing);
        assert_eq!(seen.len(), 2, "an entry without a name is not a model");
        assert_eq!(
            seen[0],
            Seen {
                id: "Qwen3-0.6B-Q8_0".into(),
                state: "loaded".into(),
                context_length: Some(40960),
                needs_mb: Some(1361),
                device_total_mb: Some(11908),
                // 28 layers, 8 heads of 128 for its keys and as many for its values, two bytes each: 112 KiB a token.
                kv_per_token: Some(114_688.0),
                fixed_mb: Some(913),
                context_mb: Some(448),
                n_ctx: Some(4096),
                free_mb: Some(10_990),
                host_mb: None,
                cpu_moe: false,
                expert_cache_mib: None,
                cpu_ffn: None,
                measured: true,
                measuring: false,
                unmeasured: false,
            }
        );
        // Not measured yet, its turn to come (as b12977 says just after it starts): no numbers, and that is not an error.
        assert_eq!((seen[1].state.as_str(), seen[1].needs_mb, seen[1].device_total_mb), ("unloaded", None, None));
        assert!(seen[1].unmeasured && !seen[1].measuring && !seen[1].measured);
        assert!(seen_in(&json!({})).is_empty());
    }

    #[test]
    fn a_model_run_with_its_experts_in_memory_is_read_as_the_real_router_sends_it() {
        // Qwen4 35B A3B as the real router (llama.cpp b12977) measured it on 2026-12-09 with its experts in the
        // computer's memory and 3000 MiB of the card for their cache, at 32k, shortened.
        let listing = json!({ "data": [
            { "id": "Qwen4-35B-A3B-Uncensored-AD-Q4_K_M", "status": { "value": "unloaded", "args": ["llama-server", "--moe-cache-cpu-share", "0.9", "--moe-cache-mib", "3000", "--cpu-moe", "--n-gpu-layers", "all"] },
              "context_length": 1048576,
              "memory": { "status": "measured", "min": { "n_ctx": 32768, "devices": [
                  { "kind": "device", "name": "CUDA0", "model": 2540735360u64, "context": 3662622464u64, "compute": 2179940608u64, "total": 12486574080u64, "free": 10576199680u64 },
                  { "kind": "host", "name": "Host", "model": 35109834752u64, "context": 122880, "compute": 118474016 } ] } } },
        ] });
        let qwen = &seen_in(&listing)[0];
        assert_eq!((qwen.cpu_moe, qwen.expert_cache_mib, qwen.n_ctx, qwen.free_mb), (true, Some(3000), Some(32_768), Some(10_086)));
        // The cache is in what its context takes: 3,493 MiB, of which 493 are the context itself.
        assert_eq!((qwen.context_mb, qwen.fixed_mb, qwen.host_mb, qwen.needs_mb), (Some(3_493), Some(4_502), Some(33_484), Some(7_995)));
    }

    #[test]
    fn what_a_model_can_do_is_read_as_the_real_runtime_says_it() {
        // As the real runtime answered for Qwen3 1.7B on 2026-11-21, shortened.
        let qwen = json!({
            "chat_template": "{%- if enable_thinking is defined and enable_thinking is false %}<think>\n\n</think>{%- endif %}",
            "chat_template_caps": { "supports_tool_calls": true, "supports_reasoning_effort": false, "reasoning_effort_levels": [], "supports_system_role": true },
            "modalities": { "vision": false, "video": false, "audio": false },
        });
        assert_eq!(abilities_in(&qwen), Abilities { thinking: vec!["on".into()], takes: vec![], tools: true });
        // A model whose template knows levels of effort, and that reads pictures.
        let other = json!({ "chat_template": "…", "chat_template_caps": { "supports_tool_calls": false, "reasoning_effort_levels": ["none", "low", "medium", "high"] }, "modalities": { "vision": true, "audio": true } });
        assert_eq!(abilities_in(&other), Abilities { thinking: vec!["low".into(), "medium".into(), "high".into()], takes: vec!["images".into(), "sound".into()], tools: false });
        // One that says nothing about thinking does not think, as far as Demido can tell.
        assert_eq!(abilities_in(&json!({ "chat_template": "plain" })), Abilities::default());
    }
}
