//! Servers of the person's own, against a stand-in on this computer that answers as each of the four programs does:
//! LM Studio, Ollama, llama.cpp's server and vLLM. The shapes are those of their own documentation and source, read on
//! 2026-12-29. Nothing here leaves this computer.

use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::Value;

use super::*;
use crate::engine::Piece;
use crate::providers::{For, Providers};
use crate::settings::Settings;

const KEY: &str = "own-server-key-not-real";

/// How the stand-in answers a question.
#[derive(Clone)]
pub(crate) enum Says {
    /// These pieces (`delta`), and that it is done.
    Pieces(Vec<Value>),
    /// The same, and that it ran out of room.
    OutOfRoom(Vec<Value>),
    /// These pieces, and then an error in the stream itself.
    ThenFails(Vec<Value>, Value),
    /// These pieces, and then the connection breaks.
    ThenBreaks(Vec<Value>),
    /// These pieces, and then nothing more.
    ThenHangs(Vec<Value>),
    /// No answer: this status, and this.
    Refuses(u16, Value),
}

pub(crate) fn text(text: &str) -> Value {
    json!({ "content": text })
}

/// A model server on this computer.
pub(crate) struct Stand {
    pub kind: OwnKind,
    pub address: String,
    pub now: Mutex<Now>,
}

#[derive(Default)]
pub(crate) struct Now {
    /// Each request: its path with what is after the `?`, the key it came with, and its body.
    pub asked: Vec<(String, Option<String>, Value)>,
    pub key: Option<&'static str>,
    /// How the next questions are answered. With none left: "Hello."
    pub says: VecDeque<Says>,
    /// Its models are loaded: some say how much they hold only then.
    pub loaded: bool,
    /// llama.cpp's server with several models, of which it loads one when it is asked.
    pub several: bool,
    /// Another model behind the first one's name (Ollama's `digest`).
    pub changed: bool,
    pub no_models: bool,
    /// Nothing is answered until this is told.
    pub holds: Option<Arc<tokio::sync::Notify>>,
}

impl Stand {
    pub(crate) async fn new(kind: OwnKind) -> Arc<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stand = Arc::new(Self { kind, address: format!("http://{}", listener.local_addr().unwrap()), now: Mutex::default() });
        let app = Router::new().fallback(answer).with_state(stand.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        stand
    }

    pub(crate) fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap()
    }

    pub(crate) fn will(&self, says: impl IntoIterator<Item = Says>) {
        self.now().says.extend(says);
    }

    /// The questions it was asked, in order.
    pub(crate) fn questions(&self) -> Vec<Value> {
        self.now().asked.iter().filter(|(path, ..)| path.ends_with("/chat/completions")).map(|(_, _, body)| body.clone()).collect()
    }

    fn paths(&self) -> Vec<String> {
        self.now().asked.iter().map(|(path, ..)| path.clone()).collect()
    }

    /// What it says at an address about itself. `None`: nothing is there.
    fn itself(&self, path: &str, body: &Value) -> Option<Value> {
        let (loaded, several, changed, none) = {
            let now = self.now();
            (now.loaded, now.several, now.changed, now.no_models)
        };
        Some(match (self.kind, path) {
            (OwnKind::Ollama, "/v1/models") if none => json!({ "object": "list", "data": null }),
            (_, "/v1/models") if none => json!({ "object": "list", "data": [] }),

            (OwnKind::Ollama, "/v1/models") => json!({ "object": "list", "data": [
                { "id": "qwen3:8b", "object": "model", "created": 1, "owned_by": "library" },
                { "id": "gemma4:e4b", "object": "model", "created": 1, "owned_by": "library" },
                { "id": "nomic-embed-text:latest", "object": "model", "created": 1, "owned_by": "library" },
                { "id": "gpt-oss:120b-cloud", "object": "model", "created": 1, "owned_by": "library" },
            ] }),
            (OwnKind::Ollama, "/api/version") => json!({ "version": "0.41.0" }),
            (OwnKind::Ollama, "/api/tags") => json!({ "models": [
                { "name": "qwen3:8b", "model": "qwen3:8b", "size": 5_200_000_000_u64, "digest": if changed { "b" } else { "a" }, "details": { "family": "qwen3" }, "capabilities": ["completion", "tools", "thinking"] },
                { "name": "gemma4:e4b", "model": "gemma4:e4b", "size": 7_000_000_000_u64, "digest": "c", "details": {}, "capabilities": ["completion", "vision"] },
                { "name": "nomic-embed-text:latest", "model": "nomic-embed-text:latest", "size": 270_000_000, "digest": "d", "details": {}, "capabilities": ["embedding"] },
                { "name": "gpt-oss:120b-cloud", "model": "gpt-oss:120b-cloud", "size": 384, "digest": "e", "remote_model": "gpt-oss:120b", "remote_host": "https://ollama.com:443", "details": {} },
            ] }),
            (OwnKind::Ollama, "/api/ps") => json!({ "models": if loaded { json!([{ "name": "qwen3:8b", "model": "qwen3:8b", "context_length": 32768 }]) } else { json!([]) } }),
            (OwnKind::Ollama, "/api/show") => match body["model"].as_str()? {
                "qwen3:8b" => {
                    json!({ "capabilities": ["completion", "tools", "thinking"], "thinking": { "values": [true, false], "default": true }, "model_info": { "general.architecture": "qwen3", "qwen3.context_length": 40960 }, "parameters": "stop \"<|im_end|>\"" })
                }
                "gemma4:e4b" => {
                    json!({ "capabilities": ["completion", "vision"], "model_info": { "gemma4.context_length": 131072 }, "parameters": "num_ctx                        8192\nstop \"<end>\"" })
                }
                "gpt-oss:120b-cloud" => {
                    json!({ "capabilities": ["completion", "tools", "thinking"], "thinking": { "values": ["low", "medium", "high"], "default": "medium" }, "model_info": { "gptoss.context_length": 131072 }, "remote_model": "gpt-oss:120b", "remote_host": "https://ollama.com:443" })
                }
                _ => json!({ "capabilities": ["embedding"] }),
            },

            (OwnKind::LmStudio, "/v1/models") => json!({ "object": "list", "data": [
                { "id": "qwen/qwen3-8b", "object": "model", "owned_by": "organization_owner" },
                { "id": "openai/gpt-oss-20b", "object": "model", "owned_by": "organization_owner" },
                { "id": "text-embedding-nomic-embed-text-v1.5", "object": "model", "owned_by": "organization_owner" },
            ] }),
            (OwnKind::LmStudio, "/api/v1/models") => json!({ "models": [
                { "type": "llm", "key": "qwen/qwen3-8b", "display_name": "Qwen3 8B", "max_context_length": 40960,
                  "loaded_instances": if loaded { json!([{ "id": "qwen/qwen3-8b", "config": { "context_length": 16384 } }]) } else { json!([]) },
                  "capabilities": { "vision": false, "trained_for_tool_use": true, "reasoning": { "allowed_options": ["off", "on"], "default": "on" } } },
                { "type": "llm", "key": "openai/gpt-oss-20b", "display_name": "gpt-oss 20B", "max_context_length": 131072, "loaded_instances": [],
                  "capabilities": { "vision": false, "trained_for_tool_use": true, "reasoning": { "allowed_options": ["low", "medium", "high"], "default": "low" } } },
                { "type": "embedding", "key": "text-embedding-nomic-embed-text-v1.5", "display_name": "Nomic Embed", "max_context_length": 2048, "loaded_instances": [] },
            ] }),

            (OwnKind::LlamaCpp, "/v1/models") if several => json!({ "object": "list", "data": [
                { "id": "gemma-4-e4b", "object": "model", "owned_by": "llamacpp", "status": { "value": "loaded", "args": ["llama-server"] }, "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] } },
                { "id": "qwen3-14b", "object": "model", "owned_by": "llamacpp", "status": { "value": "unloaded", "args": ["llama-server", "--ctx-size", "12288"] }, "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] } },
                { "id": "kokoro", "object": "model", "owned_by": "llamacpp", "status": { "value": "unloaded", "args": [] }, "architecture": { "input_modalities": ["text"], "output_modalities": ["audio"] } },
            ] }),
            (OwnKind::LlamaCpp, "/props") if several => json!({ "role": "router", "default_generation_settings": {} }),
            (OwnKind::LlamaCpp, "/v1/models") => {
                json!({ "object": "list", "data": [{ "id": "/models/gemma-4-e4b-Q4_K_M.gguf", "object": "model", "owned_by": "llamacpp", "meta": { "n_ctx_train": 131072 } }] })
            }
            (OwnKind::LlamaCpp, path) if path == "/props" || path == "/props?model=gemma%2D4%2De4b&autoload=false" => json!({
                "default_generation_settings": { "n_ctx": 24576 }, "modalities": { "vision": true, "audio": false }, "chat_template": "{% if enable_thinking %}<think>{% endif %}", "chat_template_caps": { "supports_tool_calls": true } }),

            (OwnKind::Vllm, "/v1/models") => json!({ "object": "list", "data": [{ "id": "Qwen/Qwen3-8B", "object": "model", "owned_by": "vllm", "root": "Qwen/Qwen3-8B", "max_model_len": 40960 }] }),
            (OwnKind::Other, "/v1/models") => json!({ "data": [{ "id": "house-model" }, { "id": "bge-reranker" }] }),
            _ => return None,
        })
    }
}

fn event(value: &Value) -> std::io::Result<Vec<u8>> {
    Ok(format!("data: {value}\n\n").into_bytes())
}

async fn answer(State(stand): State<Arc<Stand>>, request: Request) -> Response {
    let path = request.uri().path_and_query().map(|p| p.to_string()).unwrap_or_default();
    let key = request.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::to_string);
    let body: Value = serde_json::from_slice(&axum::body::to_bytes(request.into_body(), 1 << 22).await.unwrap_or_default()).unwrap_or(Value::Null);
    let (wanted, holds) = {
        let mut now = stand.now();
        now.asked.push((path.clone(), key.clone(), body.clone()));
        (now.key, now.holds.clone())
    };
    if let Some(holds) = holds {
        holds.notified().await;
    }
    if wanted.is_some_and(|wanted| key.as_deref() != Some(wanted)) {
        // Some repeat what they were given.
        let said = json!({ "error": { "message": format!("Invalid API key: {}", key.unwrap_or_default()), "type": "authentication_error", "code": 401 } });
        return (StatusCode::UNAUTHORIZED, axum::Json(said)).into_response();
    }
    if !path.ends_with("/v1/chat/completions") {
        return match stand.itself(&path, &body) {
            Some(said) => axum::Json(said).into_response(),
            // LM Studio answers what it does not know with 200 and an error in it.
            None if stand.kind == OwnKind::LmStudio => axum::Json(json!({ "error": format!("Unexpected endpoint or method. (GET {path})") })).into_response(),
            None => (StatusCode::NOT_FOUND, "404 page not found").into_response(),
        };
    }
    let says = stand.now().says.pop_front().unwrap_or_else(|| Says::Pieces(vec![text("Hello.")]));
    let (pieces, ends, then): (Vec<Value>, Option<&str>, Option<Says>) = match says {
        Says::Refuses(status, said) => return (StatusCode::from_u16(status).unwrap(), axum::Json(said)).into_response(),
        Says::Pieces(pieces) => (pieces, Some("stop"), None),
        Says::OutOfRoom(pieces) => (pieces, Some("length"), None),
        Says::ThenFails(ref pieces, _) | Says::ThenBreaks(ref pieces) | Says::ThenHangs(ref pieces) => (pieces.clone(), None, Some(says)),
    };
    let mut events: Vec<_> = pieces.iter().map(|delta| event(&json!({ "object": "chat.completion.chunk", "choices": [{ "index": 0, "delta": delta, "finish_reason": null }] }))).collect();
    if let Some(ends) = ends {
        events.push(event(&json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": ends }] })));
        events.push(event(&json!({ "choices": [], "usage": { "prompt_tokens": 120, "completion_tokens": 30, "total_tokens": 150, "prompt_tokens_details": { "cached_tokens": 100 } } })));
        events.push(Ok(b"data: [DONE]\n\n".to_vec()));
    }
    if let Some(Says::ThenFails(_, error)) = &then {
        events.push(event(&json!({ "error": error })));
    }
    let after = futures_util::StreamExt::filter_map(
        futures_util::stream::once(async move {
            match then {
                Some(Says::ThenHangs(_)) => std::future::pending().await,
                Some(Says::ThenBreaks(_)) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Some(Err(std::io::Error::other("the line went dead")))
                }
                _ => None,
            }
        }),
        std::future::ready,
    );
    let body = axum::body::Body::from_stream(futures_util::StreamExt::chain(futures_util::stream::iter(events), after));
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

/// Demido with nothing in it yet, whose names lead where a test says, and whose ways out never leave this computer.
struct World {
    own: Arc<Own>,
    /// The same servers, as the rest of Demido reaches them.
    providers: Providers,
    names: Arc<Mutex<HashMap<String, IpAddr>>>,
    db: Arc<Db>,
    events: Arc<EventLog>,
    _home: crate::testing::TempDir,
}

/// `far`: a name out on the internet, as this Demido sees it, where a stand-in answers.
fn world_with(far: Option<(&str, &Stand)>) -> World {
    let db = Arc::new(Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
    let home = crate::testing::TempDir::new("demido-own-servers");
    let vault = Arc::new(Vault::in_file(&home));
    let mut names: HashMap<String, IpAddr> =
        [("desk.home.arpa", "127.0.0.1"), ("den.lan", "192.168.77.20"), ("models.example.com", "93.184.215.14")].map(|(name, ip)| (name.to_string(), ip.parse().unwrap())).into();
    let mut client = looking::Net::client().no_proxy();
    if let Some((name, stand)) = far {
        names.insert(name.into(), "93.184.215.14".parse().unwrap());
        client = client.resolve(name, stand.address.strip_prefix("http://").unwrap().parse().unwrap());
    }
    let names = Arc::new(Mutex::new(names));
    let known = names.clone();
    let looked_up: looking::Names = Arc::new(move |host| {
        let found = known.lock().unwrap().get(&host).copied();
        Box::pin(async move { found.map(|ip| vec![ip]).ok_or_else(|| std::io::Error::other("there is no such name")) })
    });
    let own = Arc::new(Own {
        net: looking::Net::with(looked_up, client.build().unwrap()),
        waits: asking::Waits { busy: [Duration::from_millis(20); 3], loading: Duration::from_millis(20) },
        ..Own::new(db.clone(), vault.clone(), events.clone())
    });
    let providers = Providers { own: own.clone(), ..Providers::new(db.clone(), vault, settings, events.clone()) };
    World { own, providers, names, db, events, _home: home }
}

fn world() -> World {
    world_with(None)
}

fn at(address: &str) -> NewOwnServer {
    NewOwnServer { address: address.into(), ..NewOwnServer::default() }
}

/// What a model gave, and what was heard of it on the way.
#[derive(Debug, Default, PartialEq)]
struct Told {
    text: String,
    thought: String,
    busy: Vec<String>,
}

async fn ask_with(w: &World, model: &str, body: Value, stop: &AtomicBool) -> (Result<crate::engine::Answer>, Told) {
    let mut told = Told::default();
    let answer = w
        .providers
        .answer(
            model,
            body,
            stop,
            &mut |piece| match piece {
                Piece::Text(t) => told.text.push_str(t),
                Piece::Thought(t) => told.thought.push_str(t),
                Piece::WasThought => {
                    let was = std::mem::take(&mut told.text);
                    told.thought.push_str(&was);
                }
                Piece::Busy(why) => told.busy.push(why.to_string()),
                Piece::Begun | Piece::Started(_) => {}
            },
            For::default(),
        )
        .await;
    (answer, told)
}

fn question(words: &str) -> Value {
    json!({ "messages": [{ "role": "user", "content": words }], "chat_template_kwargs": { "enable_thinking": false }, "reasoning_effort": "none", "max_tokens": 200, "temperature": 0,
        "response_format": { "type": "json_schema", "schema": { "type": "object", "properties": { "kind": { "enum": ["a", "b"] } }, "required": ["kind"] } } })
}

async fn ask(w: &World, model: &str) -> (Result<crate::engine::Answer>, Told) {
    ask_with(w, model, question("Hello?"), &AtomicBool::new(false)).await
}

/// Waits for something that is done behind.
async fn until(what: &str, mut so: impl FnMut() -> bool) {
    for _ in 0..500 {
        if so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

#[test]
fn an_address_is_read_as_people_have_it() {
    for (given, tried) in [
        ("http://127.0.0.1:8080", vec!["http://127.0.0.1:8080/v1", "http://127.0.0.1:8080"]),
        ("http://127.0.0.1:8080/", vec!["http://127.0.0.1:8080/v1", "http://127.0.0.1:8080"]),
        ("http://127.0.0.1:8080/v1", vec!["http://127.0.0.1:8080/v1"]),
        ("http://127.0.0.1:8080/v1/", vec!["http://127.0.0.1:8080/v1"]),
        ("http://localhost:1234/v1/chat/completions", vec!["http://localhost:1234/v1"]),
        ("http://localhost:1234/v1/models/", vec!["http://localhost:1234/v1"]),
        ("http://localhost:1234/api/v1", vec!["http://localhost:1234/api/v1", "http://localhost:1234/v1"]),
        ("http://localhost:11434/api/tags", vec!["http://localhost:11434/v1", "http://localhost:11434"]),
        ("http://localhost:11434/api", vec!["http://localhost:11434/v1", "http://localhost:11434/api"]),
        ("https://box.example.com/llm/", vec!["https://box.example.com/llm/v1", "https://box.example.com/llm"]),
        ("https://box.example.com:443/llm/v2", vec!["https://box.example.com/llm/v2"]),
    ] {
        assert_eq!(looking::bases(&given.parse().unwrap()), tried, "{given}");
    }
}

#[tokio::test]
async fn where_a_server_is_is_told_by_the_address_it_is_really_at() {
    let w = world();
    for (given, address, place, unencrypted) in [
        ("127.0.0.1:1234", "http://127.0.0.1:1234", RunsAt::Here, false),
        ("localhost:11434/", "http://localhost:11434", RunsAt::Here, false),
        ("LM.localhost:1234", "http://lm.localhost:1234", RunsAt::Here, false),
        ("0.0.0.0:8000", "http://127.0.0.1:8000", RunsAt::Here, false),
        ("http://[::]:8000", "http://[::1]:8000", RunsAt::Here, false),
        ("192.168.77.20:1234/v1?x=1#y", "http://192.168.77.20:1234/v1", RunsAt::Home, false),
        ("100.101.102.103:8080", "http://100.101.102.103:8080", RunsAt::Home, false),
        ("10.231.77.20:1234", "http://10.231.77.20:1234", RunsAt::Home, false),
        ("[fd12:3456:789a::77]:1234", "http://[fd12:3456:789a::77]:1234", RunsAt::Home, false),
        ("den.lan:1234", "http://den.lan:1234", RunsAt::Home, false),
        // Called something at home, and it leads to this computer.
        ("desk.home.arpa:1234", "http://desk.home.arpa:1234", RunsAt::Here, false),
        // A name or number out on the internet is never said to be at home, and is asked over https unless told otherwise.
        ("models.example.com", "https://models.example.com", RunsAt::Elsewhere, false),
        ("http://models.example.com:8000", "http://models.example.com:8000", RunsAt::Elsewhere, true),
        // Nor is one that is on neither: set aside for examples, for measuring, for many at once.
        ("http://203.0.113.7:8000", "http://203.0.113.7:8000", RunsAt::Elsewhere, true),
        ("198.18.0.7:8000", "https://198.18.0.7:8000", RunsAt::Elsewhere, false),
        ("224.0.0.7:8000", "https://224.0.0.7:8000", RunsAt::Elsewhere, false),
        ("93.184.215.14:8000", "https://93.184.215.14:8000", RunsAt::Elsewhere, false),
        ("[2606:2800:21f:cb07:6820:80da:af6b:8b2c]:8000", "https://[2606:2800:21f:cb07:6820:80da:af6b:8b2c]:8000", RunsAt::Elsewhere, false),
    ] {
        assert_eq!(w.own.where_is(given).await.unwrap(), OwnAddress { address: address.into(), place, unencrypted }, "{given}");
    }
    for (given, why) in [
        ("", "Give the server's address"),
        ("http://", "is not the address of a server"),
        ("two words", "is not the address of a server"),
        ("ftp://den.lan", "over http or https, not ftp"),
        ("http://me:secret@den.lan:1234", "Leave the name and password out"),
        ("nowhere.lan:1234", "no computer called nowhere.lan"),
    ] {
        let said = w.own.where_is(given).await.unwrap_err().to_string();
        assert!(said.contains(why) && !said.contains("secret"), "{given}: {said}");
    }
}

/// What is known of a model, in a line: what it holds, what it takes in, its thinking, what is not known.
fn line(m: &OwnModel) -> String {
    let f = &m.facts;
    format!(
        "{} | {} | {:?} of {:?} | {} | {}{} | {:?} | unknown: {}",
        f.id,
        f.name,
        f.context_length,
        m.most_context,
        f.takes.join(" "),
        f.thinking.join(" "),
        if f.always_thinks { " always" } else { "" },
        f.place,
        f.unknown.join(" ")
    )
}

#[tokio::test]
async fn each_kind_of_server_is_known_with_what_its_models_can_do() {
    let w = world();
    for (kind, name, expected) in [
        (
            OwnKind::Ollama,
            "Ollama",
            vec![
                "own/ollama/gemma4:e4b | gemma4:e4b | Some(8192) of Some(131072) | images |  | Here | unknown: ",
                // A model of Ollama's cloud does not run here, whatever computer is asked.
                "own/ollama/gpt-oss:120b-cloud | gpt-oss:120b-cloud | Some(131072) of Some(131072) |  | low medium high always | Elsewhere | unknown: ",
                "own/ollama/qwen3:8b | qwen3:8b | None of Some(40960) |  | on | Here | unknown: context",
            ],
        ),
        (
            OwnKind::LmStudio,
            "LM Studio",
            vec![
                "own/lm-studio/openai/gpt-oss-20b | gpt-oss 20B | None of Some(131072) |  | low medium high always | Here | unknown: context",
                "own/lm-studio/qwen/qwen3-8b | Qwen3 8B | None of Some(40960) |  | on | Here | unknown: context",
            ],
        ),
        (OwnKind::LlamaCpp, "llama.cpp", vec!["own/llama-cpp//models/gemma-4-e4b-Q4_K_M.gguf | gemma-4-e4b-Q4_K_M | Some(24576) of Some(131072) | images | on | Here | unknown: "]),
        (OwnKind::Vllm, "vLLM", vec!["own/vllm/Qwen/Qwen3-8B | Qwen3-8B | Some(40960) of None |  |  | Here | unknown: images thinking"]),
        (OwnKind::Other, "Model server", vec!["own/model-server/house-model | house-model | None of None |  |  | Here | unknown: context images thinking"]),
    ] {
        let stand = Stand::new(kind).await;
        let added = w.own.add(at(&stand.address)).await.unwrap();
        assert_eq!((added.kind, added.name.as_str(), added.place, added.state), (kind, name, RunsAt::Here, OwnState::Ready));
        assert_eq!(added.address, format!("{}/v1", stand.address));
        assert_eq!(added.models.iter().map(line).collect::<Vec<_>>(), expected);
        assert!(added.models.iter().all(|m| m.facts.chosen && m.facts.free && m.facts.server.as_deref() == Some(name) && m.facts.price_in.is_none()));
        assert!(stand.questions().is_empty(), "looking asks a model nothing");
    }
    // All of them are models a session may use, and none is at a provider.
    assert_eq!(w.providers.chosen().unwrap().len(), 8);
    assert!(w.providers.view().await.unwrap().iter().all(|p| p.chosen.is_empty() && p.id != OWN));
    let cloud = w.providers.usable("own/ollama/gpt-oss:120b-cloud").unwrap();
    assert!(cloud.note.unwrap().contains("ollama.com") && !w.own.is_near("own/ollama/gpt-oss:120b-cloud") && w.own.is_near("own/ollama/qwen3:8b"));
    assert_eq!(crate::providers::split("own/llama-cpp//models/a.gguf").map(|(d, name)| (d.id, name)), Some((OWN, "/models/a.gguf")));
}

#[tokio::test]
async fn a_server_of_several_models_is_not_made_to_load_one_by_looking() {
    let w = world();
    let stand = Stand::new(OwnKind::LlamaCpp).await;
    stand.now().several = true;
    let added = w.own.add(at(&stand.address)).await.unwrap();
    assert_eq!(
        added.models.iter().map(line).collect::<Vec<_>>(),
        [
            "own/llama-cpp/gemma-4-e4b | gemma-4-e4b | Some(24576) of None | images | on | Here | unknown: ",
            "own/llama-cpp/qwen3-14b | qwen3-14b | Some(12288) of None |  |  | Here | unknown: thinking",
        ]
    );
    assert_eq!(stand.paths(), ["/v1/models", "/props", "/props?model=gemma%2D4%2De4b&autoload=false"]);
}

#[tokio::test]
async fn what_is_learned_of_a_model_stays_until_another_is_behind_its_name() {
    let w = world();
    let stand = Stand::new(OwnKind::Ollama).await;
    stand.now().loaded = true;
    let context = |s: &OwnServer| s.models.iter().find(|m| m.name == "qwen3:8b").unwrap().facts.context_length;
    let added = w.own.add(at(&stand.address)).await.unwrap();
    assert_eq!(context(&added), Some(32768), "as it is loaded");
    // Unloaded, it says no more how much it was given. What it said is still the best that is known.
    stand.now().loaded = false;
    assert_eq!(context(&w.own.look("ollama").await.unwrap()), Some(32768));
    stand.now().changed = true;
    assert_eq!(context(&w.own.look("ollama").await.unwrap()), None);
}

#[tokio::test]
async fn a_server_that_cannot_be_used_is_refused_in_words() {
    let w = world();
    // Nothing there: a port that was free a moment ago.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let said = w.own.add(at(&free.to_string())).await.unwrap_err();
    assert!(matches!(&said, Error::Net(why) if why.contains(&format!("Nothing answers at http://{free}")) && why.contains("Is the server running?")), "{said}");

    // Something that is no model server: a web page, and one that sends on.
    let page = Router::new().fallback(|request: Request| async move {
        if request.uri().path().starts_with("/moved") {
            (StatusCode::FOUND, [(header::LOCATION, "https://models.example.com/v1")], "").into_response()
        } else {
            axum::response::Html("<h1>My router</h1>").into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let router = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, page).await.unwrap() });
    let said = w.own.add(at(&router.to_string())).await.unwrap_err().to_string();
    assert!(said.contains("it is no model server") && said.contains("a page"), "{said}");
    let said = w.own.add(at(&format!("{router}/moved"))).await.unwrap_err().to_string();
    assert!(said.contains("sends on to https://models.example.com/v1") && said.contains("does not follow"), "{said}");

    // A key it wants, a wrong one, one too short to be kept safe.
    let stand = Stand::new(OwnKind::Vllm).await;
    stand.now().key = Some(KEY);
    let with = |key: &str| NewOwnServer { key: Some(key.into()), ..at(&stand.address) };
    assert!(w.own.add(at(&stand.address)).await.unwrap_err().to_string().contains("wants a key"));
    let said = w.own.add(with("not-the-right-one")).await.unwrap_err().to_string();
    assert!(said.contains("did not accept the key") && !said.contains("not-the-right-one") && said.contains(crate::vault::HIDDEN), "a key it repeats is taken out: {said}");
    assert!(w.own.add(with("short")).await.unwrap_err().to_string().contains("shorter than 8"));

    // Nothing of any of these is kept.
    assert!(w.own.list().unwrap().is_empty() && w.providers.vault().view().keys.is_empty());
    let added = w.own.add(with(&format!("  {KEY} "))).await.unwrap();
    assert_eq!(added.key.as_ref().map(|k| (k.name.as_str(), k.ends_with.as_str())), Some(("own.vllm", "real")));
    assert!(w.own.add(with(KEY)).await.unwrap_err().to_string().contains("is at"), "the same twice");
    // Nor is the key told anywhere.
    let told = format!("{}{}", serde_json::to_string(&w.own.list().unwrap()).unwrap(), serde_json::to_string(&w.events.after(0, 100).unwrap()).unwrap());
    assert!(told.contains("provider.own.added") && !told.contains(KEY), "{told}");
}

#[tokio::test]
async fn a_key_goes_over_the_internet_in_the_clear_only_with_a_yes() {
    let stand = Stand::new(OwnKind::Vllm).await;
    let w = world_with(Some(("gpu.example.com", &stand)));
    stand.now().key = Some(KEY);
    let port = stand.address.rsplit(':').next().unwrap();
    let new = NewOwnServer { name: Some("Rented".into()), key: Some(KEY.into()), ..at(&format!("http://gpu.example.com:{port}/v1")) };
    let said = w.own.add(new.clone()).await.unwrap_err().to_string();
    assert!(said.contains("on the internet and is not encrypted"), "{said}");
    assert!(stand.paths().is_empty(), "nothing was sent before the yes");
    let added = w.own.add(NewOwnServer { unencrypted_ok: true, ..new }).await.unwrap();
    assert_eq!((added.place, added.unencrypted, added.models[0].facts.place), (RunsAt::Elsewhere, true, RunsAt::Elsewhere));
    assert!(!w.own.is_near("own/rented/Qwen/Qwen3-8B"));
    // The yes is kept with the server: looking again and asking need no other.
    assert_eq!(w.own.look("rented").await.unwrap().state, OwnState::Ready);
    assert_eq!(ask(&w, "own/rented/Qwen/Qwen3-8B").await.0.unwrap().content, "Hello.");
    assert!(stand.now().asked.iter().all(|(_, key, _)| key.as_deref() == Some(KEY)));
}

#[tokio::test]
async fn a_name_that_led_home_is_not_followed_out_into_the_world() {
    let stand = Stand::new(OwnKind::Vllm).await;
    let w = world_with(Some(("gpu.example.com", &stand)));
    let port = stand.address.rsplit(':').next().unwrap();
    let added = w.own.add(NewOwnServer { name: Some("Desk".into()), ..at(&format!("desk.home.arpa:{port}")) }).await.unwrap();
    assert_eq!((added.place, added.name.as_str()), (RunsAt::Here, "Desk"));
    let model = "own/desk/Qwen/Qwen3-8B";
    assert_eq!(ask(&w, model).await.0.unwrap().content, "Hello.");
    let asked = stand.paths().len();

    // Its name leads to the internet from one moment to the next: the question goes nowhere, and the person is told.
    w.names.lock().unwrap().insert("desk.home.arpa".into(), "93.184.215.14".parse().unwrap());
    let said = ask(&w, model).await.0.unwrap_err().to_string();
    assert!(said.contains("Desk") && said.contains("leads to the internet"), "{said}");
    let now = w.own.look("desk").await.unwrap();
    assert_eq!((now.state, now.place), (OwnState::Moved, RunsAt::Here));
    assert!(now.problem.unwrap().contains("save its address again"));
    assert!(ask(&w, model).await.0.is_err());
    assert_eq!(stand.paths().len(), asked, "nothing was sent");

    // Home again, it is used again.
    w.names.lock().unwrap().insert("desk.home.arpa".into(), "127.0.0.1".parse().unwrap());
    assert_eq!(w.own.look("desk").await.unwrap().state, OwnState::Ready);
    assert_eq!(ask(&w, model).await.0.unwrap().content, "Hello.");
}

#[tokio::test]
async fn a_server_is_changed_and_removed() {
    let w = world();
    let (ollama, vllm) = (Stand::new(OwnKind::Ollama).await, Stand::new(OwnKind::Vllm).await);
    let added = w.own.add(NewOwnServer { name: Some("  My  büro PC ".into()), ..at(&ollama.address) }).await.unwrap();
    assert_eq!((added.name.as_str(), added.id.as_str()), ("My büro PC", "my-b-ro-pc"));
    w.own.add(at(&vllm.address)).await.unwrap();

    // Another name: its models are still named as before, and nobody is asked for that.
    let asked = ollama.paths().len();
    let named = w.own.change(&added.id, OwnServerChange { name: Some("Office".into()), ..OwnServerChange::default() }).await.unwrap();
    assert_eq!((named.id.as_str(), named.name.as_str(), named.models[0].facts.server.as_deref(), ollama.paths().len()), ("my-b-ro-pc", "Office", Some("Office"), asked));
    for (name, why) in [(" ", "needs a name"), ("vllm", "already"), (&"x".repeat(41), "at most 40")] {
        assert!(w.own.change(&added.id, OwnServerChange { name: Some(name.into()), ..OwnServerChange::default() }).await.unwrap_err().to_string().contains(why));
    }
    // An address where nothing answers, or that another has: it stays where it was.
    for address in ["127.0.0.1:9", vllm.address.as_str()] {
        assert!(w.own.change(&added.id, OwnServerChange { address: Some(address.into()), ..OwnServerChange::default() }).await.is_err());
        assert_eq!(w.own.list().unwrap()[0].address, format!("{}/v1", ollama.address));
    }
    // A key it is given is used from then on, and one taken away is gone from the vault.
    ollama.now().key = Some(KEY);
    assert_eq!(w.own.look(&added.id).await.unwrap().state, OwnState::Refused);
    let changed = w.own.change(&added.id, OwnServerChange { key: Some(KEY.into()), ..OwnServerChange::default() }).await.unwrap();
    assert!(changed.state == OwnState::Ready && changed.key.is_some());
    ollama.now().key = None;
    let changed = w.own.change(&added.id, OwnServerChange { key: Some(String::new()), ..OwnServerChange::default() }).await.unwrap();
    assert!(changed.key.is_none() && w.providers.vault().view().keys.is_empty());

    // Removed, with a session that still names one of its models: another server never gets that name.
    crate::sessions::Sessions::new(w.db.clone()).create(None, "own/my-b-ro-pc/qwen3:8b").unwrap();
    w.own.remove(&added.id).await.unwrap();
    assert!(matches!(w.own.look(&added.id).await, Err(Error::NotFound(_))));
    let said = w.providers.usable("own/my-b-ro-pc/qwen3:8b").unwrap_err().to_string();
    assert!(said.contains("not in Demido any more"), "{said}");
    let again = w.own.add(NewOwnServer { name: Some("My büro PC".into()), ..at(&ollama.address) }).await.unwrap();
    assert_eq!(again.id, "my-b-ro-pc-2");
    // So with a setting that names one: which model agents or apps use.
    w.own.remove(&again.id).await.unwrap();
    w.db.with(|c| c.execute("INSERT INTO settings (key, value, updated_at) VALUES ('agents.models', '\"small, own/my-b-ro-pc-2/qwen3:8b\"', 1)", [])).unwrap();
    assert_eq!(w.own.add(NewOwnServer { name: Some("My büro PC".into()), ..at(&ollama.address) }).await.unwrap().id, "my-b-ro-pc-3");
}

#[tokio::test]
async fn what_an_old_address_says_late_is_not_taken_for_the_new_one() {
    // The old one answers after all, or refuses.
    for refuses in [false, true] {
        let w = world();
        let (old, new) = (Stand::new(OwnKind::Ollama).await, Stand::new(OwnKind::Vllm).await);
        let id = w.own.add(NewOwnServer { name: Some("Desk".into()), ..at(&old.address) }).await.unwrap().id;
        let gate = Arc::new(tokio::sync::Notify::new());
        {
            let mut now = old.now();
            now.holds = Some(gate.clone());
            now.key = refuses.then_some(KEY);
        }
        let asked = old.paths().len();
        let look = tokio::spawn({
            let (own, id) = (w.own.clone(), id.clone());
            async move { own.look(&id).await }
        });
        until("the old address is asked", || old.paths().len() > asked).await;
        let changed = w.own.change(&id, OwnServerChange { address: Some(new.address.clone()), ..OwnServerChange::default() }).await.unwrap();
        assert_eq!((changed.kind, changed.state), (OwnKind::Vllm, OwnState::Ready));
        old.now().holds = None;
        gate.notify_waiters();
        assert_eq!(look.await.unwrap().unwrap(), changed, "refuses: {refuses}");
        assert_eq!(w.own.list().unwrap(), [changed], "refuses: {refuses}");
    }
}

#[tokio::test]
async fn the_person_picks_models_and_says_what_their_server_does_not() {
    let w = world();
    let stand = Stand::new(OwnKind::Vllm).await;
    w.own.add(at(&stand.address)).await.unwrap();
    let (name, model) = ("Qwen/Qwen3-8B", "own/vllm/Qwen/Qwen3-8B");
    let said = OwnSaid { context_length: Some(16384), images: Some(true), thinks: Some(true) };
    let change = |chosen, said| OwnModelChange { model: name.into(), chosen, said };
    w.own.change_model("vllm", change(None, Some(said.clone()))).unwrap();
    let facts = w.providers.usable(model).unwrap();
    assert_eq!((facts.context_length, facts.takes.as_slice(), facts.thinking.as_slice(), facts.unknown.len()), (Some(16384), &["images".to_string()][..], &["on".to_string()][..], 0));
    assert!(w.own.change_model("vllm", change(None, Some(OwnSaid { context_length: Some(100), ..said.clone() }))).unwrap_err().to_string().contains("1,024"));

    // Turned off, it stays off and keeps what was said of it, whatever the server lists meanwhile.
    w.own.change_model("vllm", change(Some(false), None)).unwrap();
    assert!(w.providers.usable(model).unwrap_err().to_string().contains("is turned off in Demido"));
    stand.now().no_models = true;
    assert!(w.own.look("vllm").await.unwrap().models.is_empty());
    assert!(w.providers.usable(model).unwrap_err().to_string().contains("had no model called Qwen/Qwen3-8B"));
    stand.now().no_models = false;
    let back = w.own.look("vllm").await.unwrap().models.remove(0);
    assert_eq!((back.facts.chosen, back.said), (false, said));

    // An Ollama with nothing in it yet is a server all the same.
    let empty = Stand::new(OwnKind::Ollama).await;
    empty.now().no_models = true;
    let added = w.own.add(at(&empty.address)).await.unwrap();
    assert_eq!((added.kind, added.models.len()), (OwnKind::Ollama, 0));
}

#[tokio::test]
async fn a_question_is_asked_in_each_servers_words_and_its_thought_is_told_apart() {
    let w = world();
    let mut stands: HashMap<&str, Arc<Stand>> = HashMap::new();
    let thought = |field: &str| vec![json!({ "role": "assistant", "content": null }), json!({ field: "It greets " }), json!({ field: "me." }), text("\n\n"), text("Hello "), text("to you.")];
    for (kind, model, pieces, thinking) in [
        (OwnKind::Ollama, "own/ollama/qwen3:8b", thought("reasoning"), json!([null, "none"])),
        (OwnKind::LmStudio, "own/lm-studio/qwen/qwen3-8b", thought("reasoning_content"), json!([{ "enable_thinking": false }, "none"])),
        // One that cannot help thinking is asked for its least.
        (OwnKind::LmStudio, "own/lm-studio/openai/gpt-oss-20b", thought("reasoning"), json!([null, "low"])),
        (OwnKind::LlamaCpp, "own/llama-cpp//models/gemma-4-e4b-Q4_K_M.gguf", thought("reasoning_content"), json!([{ "enable_thinking": false }, "none"])),
        // Its older versions do not take "none".
        (OwnKind::Vllm, "own/vllm/Qwen/Qwen3-8B", vec![text("<thi"), text("nk>It greets me."), text("</think>"), text("\n\nHello to you.")], json!([{ "enable_thinking": false }, null])),
        (OwnKind::Vllm, "own/vllm/Qwen/Qwen3-8B", vec![text("It greets "), text("me.\n</th"), text("ink>\n\nHello to you.")], json!([{ "enable_thinking": false }, null])),
        // One that does not think is told nothing of it.
        (OwnKind::Ollama, "own/ollama/gemma4:e4b", vec![text("Hello to you.")], json!([null, null])),
    ] {
        let server = parts(model).unwrap().0;
        if !stands.contains_key(server) {
            let stand = Stand::new(kind).await;
            w.own.add(at(&stand.address)).await.unwrap();
            stands.insert(server, stand);
        }
        let stand = &stands[server];
        let thinks = pieces.len() > 1;
        stand.will([Says::Pieces(pieces)]);
        let (answer, told) = ask(&w, model).await;
        let answer = answer.unwrap();
        assert_eq!((answer.content.as_str(), answer.thought.trim_end()), ("Hello to you.", if thinks { "It greets me." } else { "" }), "{model}");
        assert_eq!((told.text.as_str(), told.thought.trim_end()), ("Hello to you.", if thinks { "It greets me." } else { "" }), "{model}");
        assert_eq!((answer.timings.read, answer.timings.reused, answer.timings.written, answer.timings.cost_usd), (20, 100, 30, None));
        let asked = stand.questions().pop().unwrap();
        assert_eq!(asked["model"], parts(model).unwrap().1);
        assert_eq!(json!([asked["chat_template_kwargs"], asked["reasoning_effort"]]), thinking, "{model}");
        // The shape of a decision is asked for as OpenAI's API names it, and held to.
        assert_eq!(asked["response_format"]["json_schema"]["strict"], true);
        assert_eq!(asked["response_format"]["json_schema"]["schema"]["required"], json!(["kind"]));
        assert_eq!(asked["max_tokens"], if model.contains("gemma4:") { 200 } else { 2048 }, "room to think, where it may");
    }
    // It costs nothing, and nothing is counted.
    assert_eq!(w.db.with(|c| c.query_row("SELECT count(*) FROM usage", [], |r| r.get::<_, i64>(0))).unwrap(), 0);

    // On, and at a level.
    let how = async |model: &str, effort: Option<&str>| {
        let mut body = json!({ "messages": [{ "role": "user", "content": "Hello?" }], "chat_template_kwargs": { "enable_thinking": true } });
        if let Some(effort) = effort {
            body["reasoning_effort"] = json!(effort);
        }
        ask_with(&w, model, body, &AtomicBool::new(false)).await.0.unwrap();
        let asked = stands[parts(model).unwrap().0].questions().pop().unwrap();
        json!([asked["chat_template_kwargs"], asked["reasoning_effort"]])
    };
    assert_eq!(how("own/ollama/qwen3:8b", None).await, json!([null, "medium"]));
    assert_eq!(how("own/vllm/Qwen/Qwen3-8B", None).await, json!([{ "enable_thinking": true }, null]));
    assert_eq!(how("own/lm-studio/openai/gpt-oss-20b", Some("high")).await, json!([null, "high"]));
}

/// One server with one model, that says these.
async fn one(kind: OwnKind, says: impl IntoIterator<Item = Says>) -> (World, Arc<Stand>, String) {
    let (w, stand) = (world(), Stand::new(kind).await);
    let model = w.own.add(at(&stand.address)).await.unwrap().models.pop().unwrap().facts.id;
    stand.will(says);
    (w, stand, model)
}

#[tokio::test]
async fn what_a_server_does_not_take_is_left_out_and_remembered() {
    let refuses = |what: &str| Says::Refuses(400, json!({ "object": "error", "message": format!("{what} is not supported"), "code": 400 }));
    let (w, stand, model) = one(OwnKind::Vllm, [refuses("chat_template_kwargs"), refuses("response_format")]).await;
    assert_eq!(ask(&w, &model).await.0.unwrap().content, "Hello.");
    let has = |body: &Value| (body.get("chat_template_kwargs").is_some(), body.get("response_format").is_some());
    assert_eq!(stand.questions().iter().map(has).collect::<Vec<_>>(), [(true, true), (false, true), (false, false)]);
    ask(&w, &model).await.0.unwrap();
    assert_eq!(has(&stand.questions()[3]), (false, false), "asked the plain way at once from then on");
    // Refused even so: its words are told.
    stand.will([refuses("temperature")]);
    let said = ask(&w, &model).await.0.unwrap_err().to_string();
    assert!(said.contains("\"vLLM\" did not take the question: temperature is not supported"), "{said}");
}

#[tokio::test]
async fn a_tool_asked_for_the_models_own_way_is_understood() {
    let call = |args: &str| json!({ "tool_calls": [{ "index": 0, "function": { "arguments": args } }] });
    let first = json!({ "role": "assistant", "content": null, "tool_calls": [{ "index": 0, "id": "call_1", "type": "function", "function": { "name": "calculate", "arguments": "" } }] });
    let (w, _, model) = one(OwnKind::Vllm, [Says::Pieces(vec![first, call("{\"sum\": "), call("\"2+2\"}")])]).await;
    let (answer, told) = ask(&w, &model).await;
    let asked: Value = serde_json::from_str(&answer.unwrap().content).unwrap();
    assert_eq!(asked, json!({ "tool": "calculate", "args": { "sum": "2+2" } }));
    assert_eq!(serde_json::from_str::<Value>(&told.text).unwrap(), asked);
}

#[tokio::test]
async fn what_goes_wrong_is_said_in_words_and_what_is_learned_from_it_is_kept() {
    let error = |status: u16, words: &str| Says::Refuses(status, json!({ "error": { "message": words, "type": "invalid_request_error" } }));
    let context = |w: &World, model: &str| w.providers.usable(model).unwrap().context_length;

    // Too long, in each one's words, with how much it holds.
    for (kind, says, holds) in [
        (OwnKind::Vllm, error(400, "This model's maximum context length is 8192 tokens. However, you requested 9000 tokens."), Some(8192)),
        (
            OwnKind::LlamaCpp,
            Says::Refuses(
                400,
                json!({ "error": { "code": 400, "message": "the request exceeds the available context size, try increasing it", "type": "exceed_context_size_error", "n_prompt_tokens": 9000, "n_ctx": 4096 } }),
            ),
            Some(4096),
        ),
        (
            OwnKind::LmStudio,
            Says::ThenFails(
                vec![],
                json!({ "message": "Trying to keep the first 5000 tokens when context the overflows. However, the model is loaded with context length of only 6144 tokens, which is not enough." }),
            ),
            Some(6144),
        ),
    ] {
        let (w, _, model) = one(kind, [says]).await;
        let said = ask(&w, &model).await.0.unwrap_err();
        assert!(matches!(&said, Error::TooLong(why) if why.contains("too long for the room")), "{said}");
        assert_eq!(context(&w, &model), holds);
    }

    let (w, stand, model) = one(OwnKind::Ollama, []).await;
    for (says, why) in [
        (Says::Refuses(404, json!({ "error": "model \"qwen3:8b\" not found, try pulling it first" })), "has no model called qwen3:8b any more"),
        (error(400, "No models loaded. Please load a model in the developer page or use the 'lms load' command."), "qwen3:8b is not loaded on \"Ollama\". Load it there"),
        (Says::Refuses(500, json!({ "error": "model requires more system memory (20.0 GiB) than is available (12.0 GiB)" })), "requires more system memory"),
        (Says::ThenFails(vec![text("One, ")], json!("an error was encountered while running the model")), "an error was encountered while running the model"),
        (Says::ThenBreaks(vec![text("One, "), text("two")]), "The connection to \"Ollama\" was lost in the middle of the answer"),
        (Says::OutOfRoom(vec![json!({ "reasoning": "Well, " })]), "used all the room"),
    ] {
        let before = stand.questions().len();
        stand.will([says]);
        let said = ask(&w, &model).await.0.unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
        assert_eq!(stand.questions().len(), before + 1, "asked once: {why}");
    }
    // Cut off in the middle, what was written is still an answer.
    stand.will([Says::OutOfRoom(vec![text("One, two")])]);
    let answer = ask(&w, &model).await.0.unwrap();
    assert!(answer.ran_out && answer.content == "One, two");

    // A picture for one that takes none, though nobody said so before.
    let (w, _, model) = one(OwnKind::Vllm, [error(400, "Qwen/Qwen3-8B is not a multimodal model")]).await;
    let picture =
        json!({ "messages": [{ "role": "user", "content": [{ "type": "text", "text": "What is this?" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0K" } }] }] });
    let said = ask_with(&w, &model, picture, &AtomicBool::new(false)).await.0.unwrap_err().to_string();
    assert!(said.contains("does not take pictures"), "{said}");
    let facts = w.providers.usable(&model).unwrap();
    assert!(facts.takes.is_empty() && !facts.unknown.contains(&"images".to_string()));

    // A key that is not taken any more: said with the server too, where the window shows it. And never repeated.
    let (w, stand, model) = one(OwnKind::Vllm, []).await;
    stand.now().key = Some(KEY);
    let said = ask(&w, &model).await.0.unwrap_err().to_string();
    assert!(said.contains("wants a key") && w.own.list().unwrap()[0].state == OwnState::Refused, "{said}");
}

#[tokio::test]
async fn a_server_that_is_busy_or_still_loading_is_waited_for() {
    let loading = || Says::Refuses(503, json!({ "error": { "code": 503, "message": "Loading model", "type": "unavailable_error" } }));
    // More often than one that is only busy is tried.
    let (w, stand, model) = one(OwnKind::LlamaCpp, [loading(), loading(), loading(), loading(), loading()]).await;
    let (answer, told) = ask(&w, &model).await;
    assert_eq!(answer.unwrap().content, "Hello.");
    assert!(told.busy.len() == 5 && told.busy[0].contains("still loading its model"), "{told:?}");

    let busy = || Says::Refuses(503, json!({ "error": { "message": "server busy, please try again. maximum pending requests exceeded" } }));
    stand.will([busy(), busy()]);
    let (answer, told) = ask(&w, &model).await;
    assert!(answer.unwrap().content == "Hello." && told.busy.len() == 2 && told.busy[0].contains("too busy"), "{told:?}");
    stand.will([busy(), busy(), busy(), busy()]);
    assert!(ask(&w, &model).await.0.unwrap_err().to_string().contains("too busy, or not ready"));

    // A stop ends the waiting, and an answer that hangs, at once. What was written stays.
    let own = Arc::new(Own { waits: asking::Waits { loading: Duration::from_secs(60), ..asking::Waits::default() }, ..Own::new(w.db.clone(), w.providers.vault().clone(), w.events.clone()) });
    for (says, wrote) in [(loading(), ""), (Says::ThenHangs(vec![text("One, ")]), "One, ")] {
        stand.will([says]);
        let stop = Arc::new(AtomicBool::new(false));
        let later = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            later.store(true, Ordering::Relaxed);
        });
        let from = Instant::now();
        let answer = own.answer(&model, question("Hello?"), &stop, &mut |_| {}).await.unwrap();
        assert!(answer.stopped && answer.content == wrote && from.elapsed() < Duration::from_secs(3), "{answer:?} after {:?}", from.elapsed());
    }
}

#[tokio::test]
async fn a_server_that_went_away_is_said_to_be_silent_until_it_answers() {
    let w = world();
    let stand = Stand::new(OwnKind::Vllm).await;
    let added = w.own.add(at(&stand.address)).await.unwrap();
    let model = &added.models[0].facts.id;
    // As if its computer were off: the address of a port where nothing listens.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let is_at = |address: String| w.db.with(|c| c.execute("UPDATE own_servers SET address = ?1", [address])).unwrap();
    is_at(format!("http://{free}/v1"));
    let mut ear = w.events.listen();
    let said = ask(&w, model).await.0.unwrap_err().to_string();
    assert!(said.contains("\"vLLM\": Nothing answers at"), "{said}");
    assert_eq!(ear.recv().await.unwrap().kind, "provider.own.looked", "the window is told");
    let now = &w.own.list().unwrap()[0];
    assert_eq!((now.state, now.models.len()), (OwnState::Silent, 1), "its models stay, to be used when it is back");
    assert!(w.own.answers(model).await.unwrap_err().contains("Nothing answers"));
    is_at(format!("{}/v1", stand.address));
    assert_eq!(ask(&w, model).await.0.unwrap().content, "Hello.");
    assert_eq!(w.own.list().unwrap()[0].state, OwnState::Ready);
    assert!(w.own.answers(model).await.is_ok() && w.own.answers("small").await.is_ok());
}

#[tokio::test]
async fn how_much_a_model_was_given_is_known_once_it_has_answered() {
    let (w, stand, model) = one(OwnKind::Ollama, []).await;
    assert_eq!(model, "own/ollama/qwen3:8b");
    assert_eq!(w.providers.usable(&model).unwrap().context_length, None);
    // The question had it loaded.
    stand.now().loaded = true;
    ask(&w, &model).await.0.unwrap();
    until("the server is looked at again", || w.providers.usable(&model).unwrap().context_length == Some(32768)).await;
}

#[tokio::test]
async fn a_list_is_looked_at_again_behind_and_says_so_only_when_something_changed() {
    let (w, stand, _) = one(OwnKind::Vllm, []).await;
    let looked = || stand.paths().iter().filter(|p| *p == "/v1/models").count();
    w.own.look_behind();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(looked(), 1, "looked at a moment ago");
    let old = Look { at: None, state: OwnState::Ready, problem: None };
    w.own.looks.lock().unwrap().insert("vllm".into(), old.clone());
    let mut ear = w.events.listen();
    w.own.look_behind();
    until("it is looked at", || looked() == 2 && w.own.looking.lock().unwrap().is_empty()).await;
    assert!(ear.try_recv().is_err(), "nothing changed");
    stand.now().no_models = true;
    w.own.looks.lock().unwrap().insert("vllm".into(), old);
    w.own.look_behind();
    until("it is looked at", || w.own.list().unwrap()[0].models.is_empty()).await;
    assert_eq!(ear.recv().await.unwrap().kind, "provider.own.looked");
}

#[tokio::test]
async fn a_key_demido_keeps_goes_to_no_model_of_ones_own_either() {
    let (w, stand, model) = one(OwnKind::Vllm, []).await;
    w.providers.vault().put("openrouter.main", "sk-or-v1-kept-and-not-real").unwrap();
    ask_with(&w, &model, question("My key is sk-or-v1-kept-and-not-real, is it good?"), &AtomicBool::new(false)).await.0.unwrap();
    let sent = stand.questions()[0].to_string();
    assert!(!sent.contains("sk-or-v1-kept") && sent.contains(crate::vault::HIDDEN), "{sent}");
}
