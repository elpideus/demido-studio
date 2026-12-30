//! A stand-in for the runtime's router, running inside a test.
//!
//! It answers the addresses Demido uses the way the real router was seen to answer them (research notes 12
//! and 13), and can be told to misbehave: die, claim a model needs more memory than there is, write slowly,
//! or refuse. Starting and stopping a real process is not tried with it; `core/dev/router-trial.py` does
//! that on a real runtime.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router as Routes};
use serde_json::{Value, json};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use super::{Launch, Launcher, Running};
use crate::Result;

const MIB: u64 = 1024 * 1024;

/// How an answer of the stand-in goes, when it does not go well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Goes {
    Well,
    /// The runtime ends the answer after so many words, and does not say why.
    EndsAfter(usize),
    /// The connection breaks after so many words, as when the runtime is killed.
    BreaksAfter(usize),
    /// An error in the middle of an answer that began well, after so many words.
    ErrorAfter(usize),
    /// It stops for want of room (`length`), after so many words.
    NoRoomAfter(usize),
    /// Nothing comes, not even a beginning: the question waits for its turn.
    NeverBegins,
    /// It begins, and then nothing comes.
    HangsAfter(usize),
}

pub(crate) struct Stand {
    /// How the next ordinary answers go, in order. With none left, they go well.
    pub(crate) goes: StdMutex<VecDeque<Goes>>,
    /// Whether an answer comes a byte at a time, as a slow line may bring it.
    pub(crate) a_byte_at_a_time: AtomicBool,
    /// Whether a thought ends when it is asked to.
    pub(crate) ends_thoughts: AtomicBool,
    /// How long a model takes to load, in milliseconds.
    pub(crate) load_ms: AtomicUsize,
    /// How long it makes room before it begins to load, in milliseconds: it answers only then.
    pub(crate) room_ms: AtomicUsize,
    /// Which load of each model is under way. One that was unloaded while it loaded never ends.
    loading: StdMutex<HashMap<String, usize>>,
    pub(crate) models_dir: PathBuf,
    pub(crate) states: StdMutex<HashMap<String, String>>,
    pub(crate) news: tokio::sync::broadcast::Sender<Value>,
    pub(crate) launches: AtomicUsize,
    pub(crate) loads_asked: AtomicUsize,
    /// The stand-in that is running now. Each start is one of its own, as each real process is.
    current: StdMutex<Option<Arc<Instance>>>,
    /// What each model "needs" on the card, in MiB. The card has `total_mb`.
    pub(crate) needs_mb: StdMutex<HashMap<String, u64>>,
    pub(crate) total_mb: u64,
    /// What a token of context takes, in bytes, in what the stand-in measures. 0: it says the context takes nothing.
    pub(crate) kv_per_token: StdMutex<u64>,
    /// Whether the stand-in "model" says it reads pictures.
    pub(crate) sees: std::sync::atomic::AtomicBool,
    pub(crate) args: StdMutex<Vec<String>>,
    /// What the stand-in "model" says, word by word.
    pub(crate) reply: StdMutex<String>,
    /// What it says when it is asked for a JSON object (which tool, which steps): one reply for each such
    /// request, in order. With none left, it asks for no tool.
    pub(crate) decisions: StdMutex<VecDeque<String>>,
    /// What it says to the next ordinary requests, in order, before `reply` is used again.
    pub(crate) replies: StdMutex<VecDeque<String>>,
    /// What it says a task of a plan is (agents, O16), one each time it is asked; `thinking` when none is left.
    pub(crate) kinds: StdMutex<VecDeque<String>>,
    /// What it "thinks" first, when asked to think. Empty: it does not think.
    pub(crate) thought: StdMutex<String>,
    /// Milliseconds between two words. Raised to make an answer last.
    pub(crate) word_every_ms: AtomicUsize,
    /// How many words of its thought come at once, before that pace begins.
    pub(crate) hurries_for: AtomicUsize,
    /// Every request for an answer, as it arrived.
    pub(crate) asked: StdMutex<Vec<Value>>,
    /// When set, the next request for an answer is refused with this body.
    pub(crate) refuse_with: StdMutex<Option<Value>>,
    /// Set by a request to end the thought of the answer being written.
    end_thought: Arc<AtomicBool>,
    /// Run with its experts in the computer's memory (K37): what each model takes on the card besides its context and
    /// their cache, and in the computer's memory, in MiB. As the real router does, the cache is counted in its context.
    pub(crate) experts_needs_mb: StdMutex<HashMap<String, u64>>,
    pub(crate) host_mb: StdMutex<HashMap<String, u64>>,
    /// A dense model run with feed-forward weights in memory (K41): what it takes on the card with all of them there,
    /// what each layer's take, and how many layers it has, in MiB. With `n-cpu-ffn = K` it is measured to take the
    /// first plus the layers from K on, as the real runtime is.
    pub(crate) ffn_shape: StdMutex<HashMap<String, (u64, u64, u64)>>,
    /// Whether it reads its presets again when asked to look again, as llama.cpp b12977 does; else only when started.
    pub(crate) rereads_presets: AtomicBool,
    /// The presets as it read them last.
    presets: StdMutex<String>,
    /// For how long after it starts or reads its presets again it is still measuring, in milliseconds, as the real
    /// router is (0: it knows at once): the first half of it "unmeasured", its turn to come, then "measuring".
    pub(crate) measures_for_ms: AtomicUsize,
    read_at: StdMutex<Option<std::time::Instant>>,
}

/// One start of the stand-in. Stopping an old one must never touch a newer one.
struct Instance {
    alive: AtomicBool,
    end: StdMutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl Instance {
    fn die(&self) {
        self.alive.store(false, Ordering::Relaxed);
        if let Some(end) = self.end.lock().unwrap().take() {
            let _ = end.send(());
        }
    }
}

impl Stand {
    pub(crate) fn new(models_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            goes: StdMutex::default(),
            a_byte_at_a_time: AtomicBool::new(false),
            ends_thoughts: AtomicBool::new(true),
            load_ms: AtomicUsize::new(60),
            room_ms: AtomicUsize::new(0),
            loading: StdMutex::default(),
            models_dir,
            states: StdMutex::default(),
            news: tokio::sync::broadcast::channel(64).0,
            launches: AtomicUsize::new(0),
            loads_asked: AtomicUsize::new(0),
            current: StdMutex::default(),
            needs_mb: StdMutex::default(),
            total_mb: 12_000,
            kv_per_token: StdMutex::new(0),
            sees: std::sync::atomic::AtomicBool::new(false),
            args: StdMutex::default(),
            reply: StdMutex::new("Red, blue and yellow are the three primary colours of paint.".into()),
            decisions: StdMutex::default(),
            replies: StdMutex::default(),
            kinds: StdMutex::default(),
            thought: StdMutex::default(),
            word_every_ms: AtomicUsize::new(1),
            hurries_for: AtomicUsize::new(0),
            asked: StdMutex::default(),
            refuse_with: StdMutex::default(),
            end_thought: Arc::new(AtomicBool::new(false)),
            experts_needs_mb: StdMutex::default(),
            host_mb: StdMutex::default(),
            ffn_shape: StdMutex::default(),
            rereads_presets: AtomicBool::new(true),
            presets: StdMutex::default(),
            measures_for_ms: AtomicUsize::new(0),
            read_at: StdMutex::default(),
        })
    }

    /// Reads its presets file, as named on its command line. A model that is loaded or loading and finds its settings
    /// changed is unloaded, as the real router does (llama.cpp b12977).
    fn read_presets(&self) {
        let args = self.args.lock().unwrap().clone();
        let path = args.iter().position(|a| a == "--models-preset").and_then(|i| args.get(i + 1)).cloned();
        let running: Vec<String> = self.states.lock().unwrap().iter().filter(|(_, s)| *s != "unloaded").map(|(id, _)| id.clone()).collect();
        let had: Vec<_> = running.iter().map(|id| (self.section("*"), self.section(id))).collect();
        *self.presets.lock().unwrap() = path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        for (id, had) in running.iter().zip(had) {
            if had != (self.section("*"), self.section(id)) {
                self.set(id, "unloaded", json!({ "exit_code": 0 }));
            }
        }
        *self.read_at.lock().unwrap() = Some(std::time::Instant::now());
    }

    /// The models its presets name with a path of their own: those of other folders.
    fn named_with_a_path(&self) -> Vec<String> {
        let presets = self.presets.lock().unwrap().clone();
        let names = presets.lines().filter_map(|l| l.strip_prefix('[')?.strip_suffix(']').map(str::to_string)).collect::<Vec<_>>();
        names.into_iter().filter(|id| self.section(id).get("model").is_some_and(|path| std::path::Path::new(path).exists())).collect()
    }

    /// A model's own settings in the presets it read: each key and its value.
    fn section(&self, id: &str) -> HashMap<String, String> {
        let presets = self.presets.lock().unwrap().clone();
        let mut inside = false;
        let mut keys = HashMap::new();
        for line in presets.lines() {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                inside = name == id;
            } else if inside && let Some((k, v)) = line.split_once(" = ") {
                keys.insert(k.to_string(), v.to_string());
            }
        }
        keys
    }

    pub(crate) fn state(&self, id: &str) -> String {
        self.states.lock().unwrap().get(id).cloned().unwrap_or("unloaded".into())
    }

    fn set(&self, id: &str, state: &str, extra: Value) {
        self.states.lock().unwrap().insert(id.to_string(), state.to_string());
        let mut data = json!({ "status": state });
        if let (Some(into), Some(from)) = (data.as_object_mut(), extra.as_object()) {
            into.extend(from.clone());
        }
        let _ = self.news.send(json!({ "model": id, "event": "status_change", "data": data }));
    }

    /// The router that is running now dies, as when its process is killed.
    pub(crate) fn die(&self) {
        if let Some(now) = self.current.lock().unwrap().as_ref() {
            now.die();
        }
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.current.lock().unwrap().as_ref().is_some_and(|now| now.alive.load(Ordering::Relaxed))
    }
}

fn keyed(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("Bearer ") && v.len() > 20)
}

async fn models(State(stand): State<Arc<Stand>>, headers: HeaderMap, query: axum::extract::RawQuery) -> Response {
    if !keyed(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if query.0.as_deref() == Some("reload=1") && stand.rereads_presets.load(Ordering::Relaxed) {
        stand.read_presets();
    }
    let states = stand.states.lock().unwrap().clone();
    let needs = stand.needs_mb.lock().unwrap().clone();
    let experts_needs = stand.experts_needs_mb.lock().unwrap().clone();
    let host = stand.host_mb.lock().unwrap().clone();
    let ffn_shape = stand.ffn_shape.lock().unwrap().clone();
    let kv = *stand.kv_per_token.lock().unwrap();
    // What each model is measured to take, and its command line, as its settings say.
    let since = stand.read_at.lock().unwrap().map(|at| at.elapsed());
    let window = Duration::from_millis(stand.measures_for_ms.load(Ordering::Relaxed) as u64);
    let measuring = since.is_some_and(|s| s < window);
    let turn_to_come = since.is_some_and(|s| s < window / 2);
    let mut data = Vec::new();
    let mut on_card = Vec::new();
    let in_folder = std::fs::read_dir(&stand.models_dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path().file_stem().unwrap().to_string_lossy().into_owned());
    for id in in_folder.chain(stand.named_with_a_path()) {
        let state = states.get(&id).cloned().unwrap_or("unloaded".into());
        let keys = stand.section(&id);
        let experts = keys.get("cpu-moe").is_some_and(|v| v == "true");
        let cache: u64 = keys.get("moe-cache-mib").and_then(|v| v.parse().ok()).unwrap_or(0);
        let ffn: Option<u64> = keys.get("n-cpu-ffn").and_then(|v| v.parse().ok());
        let mut args = vec![json!("llama-server")];
        if let Some(k) = ffn {
            args.extend([json!("--n-cpu-ffn"), json!(k.to_string())]);
        }
        if experts {
            args.push(json!("--cpu-moe"));
            if cache > 0 {
                args.extend([json!("--moe-cache-mib"), json!(cache.to_string())]);
            }
        }
        let mut m = json!({ "id": id, "status": { "value": state, "args": args }, "context_length": 40960 });
        let model = match (experts, ffn, ffn_shape.get(&id)) {
            (true, _, _) => experts_needs.get(&id).copied(),
            (false, Some(k), Some((base, each, layers))) => Some(base + layers.saturating_sub(k) * each),
            _ => needs.get(&id).copied(),
        };
        if let Some(n) = model {
            let context = kv * 8192 + if experts { cache * MIB } else { 0 };
            if state != "unloaded" {
                on_card.push(n * MIB + context);
            }
            let mut devices = vec![json!({ "kind": "device", "name": "CUDA0", "model": n * MIB, "context": context, "compute": 0, "total": stand.total_mb * MIB })];
            if experts && let Some(h) = host.get(&id) {
                devices.push(json!({ "kind": "host", "name": "Host", "model": h * MIB, "context": 0, "compute": 0 }));
            }
            m["memory"] = if measuring && state == "unloaded" {
                json!({ "status": if turn_to_come { "unmeasured" } else { "measuring" }, "min": null })
            } else {
                json!({ "status": "measured", "min": { "n_ctx": 8192, "devices": devices } })
            };
        }
        data.push(m);
    }
    // What is free on the card: all of it, but what the loaded models take.
    let free = (stand.total_mb * MIB).saturating_sub(on_card.iter().sum());
    for m in &mut data {
        if let Some(device) = m["memory"]["min"]["devices"].get_mut(0) {
            device["free"] = json!(free);
        }
    }
    Json(json!({ "data": data })).into_response()
}

async fn load(State(stand): State<Arc<Stand>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if !keyed(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let this = stand.loads_asked.fetch_add(1, Ordering::Relaxed);
    let id = body["model"].as_str().unwrap_or_default().to_string();
    if stand.state(&id) != "unloaded" {
        return refused("model is already running");
    }
    // It loads whatever became of whoever asked.
    let began = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(stand.room_ms.load(Ordering::Relaxed) as u64)).await;
        stand.loading.lock().unwrap().insert(id.clone(), this);
        stand.set(&id, "loading", json!({ "progress": { "current": "text_model", "value": 0.0 } }));
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(stand.load_ms.load(Ordering::Relaxed) as u64)).await;
            if stand.state(&id) == "loading" && stand.loading.lock().unwrap().get(&id) == Some(&this) {
                stand.set(&id, "loaded", json!({}));
            }
        });
    });
    let _ = began.await;
    Json(json!({ "success": true })).into_response()
}

async fn unload(State(stand): State<Arc<Stand>>, Json(body): Json<Value>) -> Response {
    let id = body["model"].as_str().unwrap_or_default();
    match stand.state(id).as_str() {
        "unloaded" => return refused("model is not running"),
        // Killed, not asked.
        "loading" => stand.set(id, "unloaded", json!({ "exit_code": 1 })),
        _ => stand.set(id, "unloaded", json!({ "exit_code": 0 })),
    }
    Json(json!({ "success": true })).into_response()
}

fn refused(why: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": { "code": 400, "message": why, "type": "invalid_request_error" } }))).into_response()
}

/// Answers the way the real runtime was seen to (research note 13): a line per piece, then a line with
/// the runtime's own count of what it did, then `[DONE]`.
async fn chat(State(stand): State<Arc<Stand>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if !keyed(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    stand.asked.lock().unwrap().push(body.clone());
    if let Some(refusal) = stand.refuse_with.lock().unwrap().take() {
        return (StatusCode::BAD_REQUEST, Json(refusal)).into_response();
    }
    let model = body["model"].as_str().unwrap_or_default().to_string();
    if stand.states.lock().unwrap().get(&model).map(String::as_str) != Some("loaded") {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": { "code": 400, "message": "model is not loaded", "type": "invalid_request_error" } }))).into_response();
    }
    let thinks = body["chat_template_kwargs"]["enable_thinking"] == true;
    let goes = if body.get("response_format").is_none() { stand.goes.lock().unwrap().pop_front().unwrap_or(Goes::Well) } else { Goes::Well };
    if goes == Goes::NeverBegins {
        std::future::pending::<()>().await;
    }
    let reply = if body["response_format"]["schema"]["properties"]["kind"]["enum"].is_array() {
        let kind = stand.kinds.lock().unwrap().pop_front().unwrap_or_else(|| "thinking".into());
        format!(r#"{{"kind": "{kind}"}}"#)
    } else if body.get("response_format").is_some() {
        stand.decisions.lock().unwrap().pop_front().unwrap_or_else(|| r#"{"tool": "none", "args": {}}"#.into())
    } else {
        stand.replies.lock().unwrap().pop_front().unwrap_or_else(|| stand.reply.lock().unwrap().clone())
    };
    let thought = stand.thought.lock().unwrap().clone();
    let every = Duration::from_millis(stand.word_every_ms.load(Ordering::Relaxed) as u64);
    // Each line, and whether it is part of the thought (which an "end the thought" request skips).
    let named = |mut line: Value| {
        line["id"] = json!("chatcmpl-stand-in");
        line.to_string()
    };
    let mut lines: Vec<(bool, String)> = vec![(false, named(json!({ "choices": [{ "delta": { "role": "assistant", "content": null } }] })))];
    if thinks {
        lines.extend(thought.split_inclusive(' ').map(|w| (true, named(json!({ "choices": [{ "delta": { "reasoning_content": w } }] })))));
    }
    let words: Vec<&str> = reply.split_inclusive(' ').collect();
    let written = match goes {
        Goes::EndsAfter(n) | Goes::BreaksAfter(n) | Goes::ErrorAfter(n) | Goes::NoRoomAfter(n) | Goes::HangsAfter(n) => n.min(words.len()),
        Goes::Well | Goes::NeverBegins => words.len(),
    };
    let words = &words[..written];
    lines.extend(words.iter().map(|w| (false, named(json!({ "choices": [{ "delta": { "content": w } }] })))));
    if let Goes::ErrorAfter(_) = goes {
        lines.push((false, json!({ "error": { "code": 500, "message": "Compute error.", "type": "server_error" } }).to_string()));
    }
    let whole = matches!(goes, Goes::Well | Goes::NoRoomAfter(_));
    if whole {
        let why = if goes == Goes::Well { "stop" } else { "length" };
        lines.push((false, named(json!({ "choices": [{ "finish_reason": why, "delta": {} }] }))));
    }
    let prompt_tokens = body["messages"].to_string().len() as u64 / 4;
    if whole {
        lines.push((
            false,
            named(json!({ "choices": [], "timings": { "cache_n": prompt_tokens / 2, "prompt_n": prompt_tokens - prompt_tokens / 2, "predicted_n": words.len(), "predicted_per_second": 120.0 } })),
        ));
        lines.push((false, "[DONE]".into()));
    }
    let hurries = stand.hurries_for.load(Ordering::Relaxed);
    let end_thought = stand.end_thought.clone();
    end_thought.store(false, Ordering::Relaxed);
    let stream = tokio_stream::iter(lines.into_iter().enumerate())
        .then(move |(n, (is_thought, line))| {
            let end_thought = end_thought.clone();
            async move {
                // A thought that was ended is not written out any further, and costs no more time.
                if is_thought && end_thought.load(Ordering::Relaxed) {
                    return None;
                }
                if !is_thought || n >= hurries {
                    tokio::time::sleep(every).await;
                }
                Some(format!("data: {line}\n\n").into_bytes())
            }
        })
        .filter_map(|line| line);
    // One byte after another, or a line at a time; and after the last, whatever is to happen then.
    let at_once = if stand.a_byte_at_a_time.load(Ordering::Relaxed) { 1 } else { usize::MAX };
    let pieces = futures_util::StreamExt::flat_map(stream, move |line| tokio_stream::iter(line.chunks(at_once.min(line.len())).map(<[u8]>::to_vec).collect::<Vec<_>>()));
    let then = futures_util::StreamExt::filter_map(
        futures_util::stream::once(async move {
            match goes {
                Goes::HangsAfter(_) => std::future::pending().await,
                Goes::BreaksAfter(_) => {
                    // What was written before it is on its way by then: a break in the same moment takes it along.
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Some(Err(std::io::Error::other("the runtime was killed")))
                }
                _ => None,
            }
        }),
        std::future::ready,
    );
    let body = axum::body::Body::from_stream(pieces.map(Ok::<_, std::io::Error>).chain(then));
    ([("content-type", "text/event-stream")], body).into_response()
}

/// Numbers for a text, whatever it is, counted as the real runtime counts them.
async fn embeddings(State(stand): State<Arc<Stand>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if !keyed(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    stand.asked.lock().unwrap().push(body.clone());
    Json(json!({ "object": "list", "model": body["model"], "data": [{ "object": "embedding", "index": 0, "embedding": [0.1, 0.2] }], "usage": { "prompt_tokens": 4, "total_tokens": 4 } }))
        .into_response()
}

/// What the stand-in "model" can do. It can think when the test gave it something to think.
async fn props(State(stand): State<Arc<Stand>>) -> Json<Value> {
    let thinks = !stand.thought.lock().unwrap().is_empty();
    Json(json!({
        "chat_template": if thinks { "{% if enable_thinking %}…{% endif %}" } else { "plain" },
        "chat_template_caps": { "supports_tool_calls": true, "reasoning_effort_levels": [] },
        "modalities": { "vision": stand.sees.load(std::sync::atomic::Ordering::Relaxed), "audio": false, "video": false },
    }))
}

/// Ends the thought of the answer being written, as the real runtime does when it was armed for it.
async fn control(State(stand): State<Arc<Stand>>, Json(body): Json<Value>) -> Json<Value> {
    let armed = stand.asked.lock().unwrap().last().is_some_and(|asked| asked["reasoning_control"] == true);
    if body["action"] == "reasoning_end" && armed && stand.ends_thoughts.load(Ordering::Relaxed) {
        stand.end_thought.store(true, Ordering::Relaxed);
        return Json(json!({ "success": true }));
    }
    Json(json!({ "success": false, "message": "reasoning control not enabled for this completion" }))
}

async fn sse(State(stand): State<Arc<Stand>>) -> Sse<impl tokio_stream::Stream<Item = std::result::Result<SseEvent, std::convert::Infallible>>> {
    Sse::new(BroadcastStream::new(stand.news.subscribe()).filter_map(|n| n.ok()).map(|n| Ok(SseEvent::default().data(n.to_string()))))
}

struct StandRunning {
    me: Arc<Instance>,
}
impl Running for StandRunning {
    fn alive(&mut self) -> bool {
        self.me.alive.load(Ordering::Relaxed)
    }
    fn stop(&mut self) {
        self.me.die();
    }
    fn pid(&self) -> Option<u32> {
        None
    }
}

pub(crate) struct StandLauncher(pub(crate) Arc<Stand>);
impl Launcher for StandLauncher {
    fn launch(&self, plan: &Launch) -> Result<Box<dyn Running>> {
        let stand = self.0.clone();
        stand.launches.fetch_add(1, Ordering::Relaxed);
        *stand.args.lock().unwrap() = plan.args.clone();
        stand.states.lock().unwrap().clear();
        stand.read_presets();
        let listener = std::net::TcpListener::bind(("127.0.0.1", plan.port))?;
        listener.set_nonblocking(true)?;
        let (end, ended) = tokio::sync::oneshot::channel::<()>();
        let me = Arc::new(Instance { alive: AtomicBool::new(true), end: StdMutex::new(Some(end)) });
        *stand.current.lock().unwrap() = Some(me.clone());
        let routes = Routes::new()
            .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
            .route("/models", get(models))
            .route("/models/load", post(load))
            .route("/models/unload", post(unload))
            .route("/models/sse", get(sse))
            .route("/v1/chat/completions", post(chat))
            .route("/v1/chat/completions/control", post(control))
            .route("/v1/embeddings", post(embeddings))
            .route("/props", get(props))
            .with_state(stand.clone());
        tokio::spawn(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            // Ending drops every connection at once, as a killed process does.
            tokio::select! { _ = axum::serve(listener, routes) => {}, _ = ended => {} }
        });
        Ok(Box::new(StandRunning { me }))
    }
}
