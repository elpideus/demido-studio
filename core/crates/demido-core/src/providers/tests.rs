//! Asking providers, against stand-ins on this computer. Nothing here reaches a provider or spends money.
//! The stand-ins answer in the shapes the providers' own documentation shows (research note 18).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::*;
use crate::db::Db;
use crate::events::EventLog;
use crate::settings::Settings;
use crate::vault::Vault;

const ANTHROPIC_KEY: &str = "sk-ant-test-not-real-0001";
pub(crate) const OPENROUTER_KEY: &str = "sk-or-v1-test-not-real-0002";
const GEMINI_KEY: &str = "AIzaTEST-not-real-0003";

/// How a stand-in's answer goes, when it does not go well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Goes {
    Well,
    /// Refused with this status, and with this `Retry-After` when there is one.
    Refused(u16, Option<&'static str>),
    /// The connection closes after so many events, with no word of an end.
    EndsAfter(usize),
    /// The connection breaks after so many events.
    BreaksAfter(usize),
    /// After so many events, an error in the stream itself.
    ErrorAfter(usize),
    /// After so many events, nothing more comes.
    HangsAfter(usize),
    /// The model stopped for want of room.
    OutOfRoom,
}

/// What the stand-in saw, and how it is to answer.
#[derive(Default)]
pub(crate) struct Seen {
    /// Each request's path, headers and body, in order.
    asked: Vec<(String, HashMap<String, String>, Value)>,
    /// Anthropic's stand-in refuses a way of thinking, once, as Anthropic does for a model that cannot.
    refuse_thinking_once: bool,
    /// Every stand-in says the key is wrong.
    wrong_key: bool,
    /// How the next answers go, in order. With none left, they go well.
    pub(crate) goes: std::collections::VecDeque<Goes>,
    /// Answers come a byte at a time, as a slow line may bring them.
    a_byte_at_a_time: bool,
}

impl Seen {
    /// The bodies of the questions that were asked, in order.
    pub(crate) fn questions(&self) -> Vec<Value> {
        self.asked.iter().filter(|(path, ..)| path.ends_with("/messages") || path.ends_with("/completions")).map(|(_, _, body)| body.clone()).collect()
    }
}

pub(crate) type Shared = Arc<Mutex<Seen>>;

fn sse(events: &[Value], goes: Goes, a_byte_at_a_time: bool) -> Response {
    let mut events = events.to_vec();
    match goes {
        Goes::EndsAfter(n) | Goes::BreaksAfter(n) | Goes::HangsAfter(n) => events.truncate(n),
        Goes::ErrorAfter(n) => {
            events.truncate(n);
            events.push(json!({ "type": "error", "error": { "type": "api_error", "message": "Internal server error", "code": 502 } }));
        }
        Goes::OutOfRoom => {
            for e in &mut events {
                if !e["delta"]["stop_reason"].is_null() {
                    e["delta"]["stop_reason"] = json!("max_tokens");
                }
                if !e["choices"][0]["finish_reason"].is_null() {
                    e["choices"][0]["finish_reason"] = json!("length");
                }
            }
        }
        Goes::Well | Goes::Refused(..) => {}
    }
    let body: String = events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap_or("message"))).collect();
    let pieces: Vec<_> = body.as_bytes().chunks(if a_byte_at_a_time { 1 } else { body.len().max(1) }).map(|piece| Ok(piece.to_vec())).collect();
    // After the last piece, whatever is to happen then. A moment before it breaks, or what was sent would go with it.
    let then = futures_util::StreamExt::filter_map(
        futures_util::stream::once(async move {
            match goes {
                Goes::HangsAfter(_) => std::future::pending().await,
                Goes::BreaksAfter(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Some(Err(std::io::Error::other("the line went dead")))
                }
                _ => None,
            }
        }),
        std::future::ready,
    );
    let body = axum::body::Body::from_stream(futures_util::StreamExt::chain(futures_util::stream::iter(pieces), then));
    ([("content-type", "text/event-stream")], body).into_response()
}

async fn stand_in(State(seen): State<Shared>, headers: HeaderMap, request: Request) -> Response {
    let path = request.uri().path().to_string();
    let body: Value = serde_json::from_slice(&axum::body::to_bytes(request.into_body(), 1 << 20).await.unwrap_or_default()).unwrap_or(Value::Null);
    let headers: HashMap<String, String> = headers.iter().map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string())).collect();
    let answers = path.ends_with("/messages") || path.ends_with("/completions");
    let (refuse, wrong_key, goes, a_byte_at_a_time) = {
        let mut seen = seen.lock().unwrap();
        seen.asked.push((path.clone(), headers, body.clone()));
        let refuse = seen.refuse_thinking_once && body.get("thinking").is_some();
        if refuse {
            seen.refuse_thinking_once = false;
        }
        let goes = if answers { seen.goes.pop_front().unwrap_or(Goes::Well) } else { Goes::Well };
        (refuse, seen.wrong_key, goes, seen.a_byte_at_a_time)
    };
    if let Goes::Refused(status, retry_after) = goes {
        let said = axum::Json(json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded", "code": status } }));
        let mut res = (StatusCode::from_u16(status).unwrap(), said).into_response();
        if let Some(after) = retry_after {
            res.headers_mut().insert("retry-after", after.parse().unwrap());
        }
        return res;
    }
    if wrong_key {
        return (StatusCode::UNAUTHORIZED, axum::Json(json!({ "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" } }))).into_response();
    }
    match path.as_str() {
        "/anthropic/v1/models" => axum::Json(json!({ "data": [
            { "id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "max_input_tokens": 1_000_000, "max_tokens": 128_000, "capabilities": {
                "image_input": { "supported": true }, "structured_outputs": { "supported": true },
                "thinking": { "supported": true, "types": { "enabled": { "supported": false }, "adaptive": { "supported": true } } },
                "effort": { "supported": true, "low": { "supported": true }, "medium": { "supported": true }, "high": { "supported": true }, "xhigh": { "supported": true }, "max": { "supported": true } } } },
            { "id": "claude-haiku-4-5-20251001", "display_name": "Claude Haiku 4.5", "max_input_tokens": 200_000, "max_tokens": 64_000, "capabilities": {
                "thinking": { "supported": true, "types": { "enabled": { "supported": true }, "adaptive": { "supported": false } } }, "effort": { "supported": false } } },
        ], "has_more": false, "last_id": "claude-haiku-4-5-20251001" }))
        .into_response(),
        "/anthropic/v1/messages" if refuse => (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "\"thinking.type.disabled\" is not supported for this model." } })),
        )
            .into_response(),
        "/anthropic/v1/messages" => sse(&[
            json!({ "type": "message_start", "message": { "id": "msg_1", "usage": { "input_tokens": 1000, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 3000, "output_tokens": 1 } } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking", "thinking": "" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "The person wants a short answer." } }),
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "Paris " } }),
            json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "is the capital." } }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 500 } }),
            json!({ "type": "message_stop" }),
        ], goes, a_byte_at_a_time),
        "/openrouter/models" => axum::Json(json!({ "data": [
            { "id": "meta-llama/llama-3.3-70b-instruct:free", "name": "Llama 3.3 70B (free)", "context_length": 131072, "pricing": { "prompt": "0", "completion": "0" },
              "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] }, "supported_parameters": ["max_tokens", "temperature", "response_format"] },
            { "id": "google/gemini-3.5-flash", "name": "Gemini 3.5 Flash", "context_length": 1048576, "pricing": { "prompt": "0.0000015", "completion": "0.0000075" },
              "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] }, "supported_parameters": ["reasoning", "response_format"],
              "reasoning": { "supported_efforts": ["high", "medium", "low", "minimal"], "default_effort": "medium", "mandatory": true } },
            { "id": "some/image-maker", "name": "Pictures only", "pricing": { "prompt": "0.000001", "completion": "0.000001" }, "architecture": { "output_modalities": ["image"] } },
        ] }))
        .into_response(),
        "/openrouter/key" => axum::Json(json!({ "data": { "label": "sk-or-v1-...002", "limit": 20.0, "limit_remaining": 17.5, "limit_reset": "monthly", "usage_monthly": 2.5, "is_free_tier": false,
            "free_model_daily_requests": { "used": 12, "limit": 1000, "remaining": 988 } } }))
        .into_response(),
        // What a cut answer cost is known a moment after it was cut.
        "/openrouter/generation" => axum::Json(json!({ "data": { "id": "gen-1", "total_cost": 0.0042, "native_tokens_prompt": 1990, "native_tokens_completion": 61, "cancelled": true } })).into_response(),
        "/gemini/models" => axum::Json(json!({ "object": "list", "data": [
            { "id": "models/gemini-3.5-flash-lite", "object": "model", "owned_by": "google" },
            { "id": "models/gemini-2.5-flash", "object": "model", "owned_by": "google" },
            { "id": "models/gemini-3.8-flash-tts", "object": "model", "owned_by": "google" },
            { "id": "models/gemini-embedding-2", "object": "model", "owned_by": "google" },
        ] }))
        .into_response(),
        "/openrouter/chat/completions" | "/gemini/chat/completions" => {
            let cost = if path.starts_with("/openrouter") && !body["model"].as_str().unwrap_or_default().ends_with(":free") { json!(0.0123) } else { Value::Null };
            sse(&[
                json!({ "id": "gen-1", "choices": [{ "index": 0, "delta": { "role": "assistant", "reasoning": "Thinking briefly." } }] }),
                json!({ "id": "gen-1", "choices": [{ "index": 0, "delta": { "content": "Rome is " } }] }),
                json!({ "id": "gen-1", "choices": [{ "index": 0, "delta": { "content": "in Italy." }, "finish_reason": "stop" }] }),
                json!({ "id": "gen-1", "choices": [], "usage": { "prompt_tokens": 2000, "completion_tokens": 100, "total_tokens": 2150, "cost": cost, "prompt_tokens_details": { "cached_tokens": 500 } } }),
            ], goes, a_byte_at_a_time)
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A stand-in for every provider, on this computer. Returns its address and what it saw.
pub(crate) async fn stand_ins() -> (String, Shared) {
    let seen: Shared = Arc::default();
    let app = Router::new().fallback(stand_in).with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, seen)
}

/// Providers over a fresh database and a vault in a fresh folder, pointed at the stand-ins.
fn providers(base: &str) -> (Arc<Providers>, Arc<Settings>, crate::testing::TempDir) {
    let db = Arc::new(Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
    let home = crate::testing::TempDir::new("demido-providers");
    let vault = Arc::new(Vault::in_file(&home));
    (Arc::new(Providers::new(db, vault, settings.clone(), events).at(base).trying_again_after(Duration::from_millis(30))), settings, home)
}

#[test]
fn a_conversation_too_long_is_known_in_each_providers_words() {
    let too_long = |provider: &str, status: u16, said: Value| matches!(refused(provider, reqwest::StatusCode::from_u16(status).unwrap(), &said, None), Failed::Other(Error::TooLong(_)));
    assert!(too_long("anthropic", 400, json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "prompt is too long: 210000 tokens > 200000 maximum" } })));
    assert!(too_long("openrouter", 400, json!({ "error": { "message": "This endpoint's maximum context length is 131072 tokens. However, you requested about 140000 tokens.", "code": 400 } })));
    assert!(too_long(
        "gemini",
        400,
        json!([{ "error": { "code": 400, "message": "The input token count (1200000) exceeds the maximum number of tokens allowed (1048576).", "status": "INVALID_ARGUMENT" } }])
    ));
    assert!(too_long("anthropic", 413, json!({ "type": "error", "error": { "type": "request_too_large", "message": "Request exceeds the maximum allowed number of bytes." } })));
    // Another 400 is still a request to ask again more plainly, not a conversation too long.
    assert!(matches!(
        refused("anthropic", reqwest::StatusCode::BAD_REQUEST, &json!({ "error": { "message": "\"thinking.type.disabled\" is not supported for this model." } }), None),
        Failed::Shape(_)
    ));
}

fn chat_body(messages: Value) -> Value {
    json!({ "model": "x", "messages": messages, "stream": true, "chat_template_kwargs": { "enable_thinking": false }, "reasoning_effort": "none" })
}

fn facts(id: &str, thinking: &[&str], always: bool) -> RemoteModel {
    let (provider, _) = id.split_once('/').unwrap();
    RemoteModel {
        id: id.into(),
        provider: provider.into(),
        name: id.into(),
        context_length: None,
        most_written: None,
        price_in: Some(1.0),
        price_out: Some(2.0),
        price_from: "table".into(),
        free: false,
        thinking: thinking.iter().map(|t| t.to_string()).collect(),
        always_thinks: always,
        takes: vec![],
        chosen: true,
        note: None,
    }
}

fn anthropic_request(name: &str, body: &Value, think: Think, thinking: &[&str]) -> Value {
    let facts = facts(&format!("anthropic/{name}"), thinking, anthropic::model_from(&json!({ "id": name })).unwrap().always_thinks);
    let http = reqwest::Client::new();
    anthropic::request(&Ask { http: &http, base: "", key: "", name, facts: &facts, body, think: &think, plain: Plainer::default() })
}

#[test]
fn a_picture_a_person_gave_goes_to_anthropic_as_its_own_block() {
    let body = json!({
        "model": "x", "stream": true,
        "messages": [
            { "role": "system", "content": "Today's date: Saturday 5 December 2026." },
            { "role": "user", "content": [{ "type": "text", "text": "What bird is this?" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0K" } }] },
            { "role": "user", "content": "Its colours too." },
        ],
    });
    let req = anthropic_request("claude-sonnet-5-5", &body, Think::Off, &["low"]);
    let turn = &req["messages"][0];
    assert_eq!(req["messages"].as_array().unwrap().len(), 1, "the person's two messages in a row are one turn");
    assert_eq!(turn["content"][0], json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw0K" } }));
    assert_eq!(turn["content"][1], json!({ "type": "text", "text": "What bird is this?" }));
    assert_eq!(turn["content"][2], json!({ "type": "text", "text": "Its colours too." }));
    // Without a picture, a turn stays one plain text, as before (and as the cache keeps it).
    let plain = json!({ "messages": [{ "role": "user", "content": "Hello." }] });
    assert_eq!(anthropic_request("claude-sonnet-5-5", &plain, Think::Off, &["low"])["messages"][0]["content"], "Hello.");
}

#[test]
fn a_request_becomes_anthropics_own() {
    let body = json!({
        "model": "x", "stream": true, "temperature": 0, "max_tokens": 200,
        "messages": [
            { "role": "system", "content": "Today's date: Saturday 21 November 2026." },
            { "role": "user", "content": "What is the capital of France?" },
            { "role": "assistant", "content": "{\"tool\": \"none\"}" },
            { "role": "assistant", "content": "" },
            { "role": "user", "content": "Answer now." },
        ],
        "response_format": { "type": "json_schema", "schema": { "type": "object", "properties": { "steps": { "type": "array", "items": { "type": "string" }, "minItems": 2, "maxItems": 9 } }, "required": ["steps"] } },
    });
    let req = anthropic_request("claude-opus-5-5", &body, Think::Off, &["low", "medium", "high"]);
    assert_eq!(req["system"], "Today's date: Saturday 21 November 2026.");
    // The side that spoke twice in a row speaks once; nothing is empty; no sampling setting goes.
    assert_eq!(req["messages"].as_array().unwrap().len(), 3);
    assert_eq!(req["messages"][1]["content"], "{\"tool\": \"none\"}\n\n(nothing)");
    assert!(req.get("temperature").is_none());
    assert_eq!(req["cache_control"], json!({ "type": "ephemeral" }));
    // Opus 5.5 always thinks: off asks for the least, and leaves room for it.
    assert!(req.get("thinking").is_none());
    assert_eq!(req["output_config"]["effort"], "low");
    assert_eq!(req["max_tokens"], 2048);
    // The shape is held, closed, without what Anthropic does not check.
    let shape = &req["output_config"]["format"]["schema"];
    assert_eq!(shape["additionalProperties"], false);
    assert!(shape["properties"]["steps"].get("minItems").is_none() && shape["properties"]["steps"].get("maxItems").is_none(), "{shape}");

    // Each model is told "do not think" in the words it takes.
    assert_eq!(anthropic_request("claude-sonnet-5-5", &body, Think::Off, &["low"])["thinking"], json!({ "type": "between_tools" }));
    assert_eq!(anthropic_request("claude-opus-5", &body, Think::Off, &["low"])["thinking"], json!({ "type": "disabled" }));
    assert!(anthropic_request("claude-opus-4-8", &body, Think::Off, &["low"]).get("thinking").is_none());
    let deep = anthropic_request("claude-sonnet-5-5", &body, Think::Level("high".into()), &["low", "high"]);
    assert_eq!((deep["thinking"]["type"].as_str(), deep["output_config"]["effort"].as_str()), (Some("adaptive"), Some("high")));
    // A model that thinks with a budget of tokens gets one, and room past it.
    let haiku = anthropic_request("claude-haiku-4-5-20251001", &body, Think::On, &["on"]);
    assert_eq!((haiku["thinking"]["type"].as_str(), haiku["max_tokens"].as_u64()), (Some("enabled"), Some(8192)));
}

#[test]
fn a_shape_left_open_on_purpose_is_left_to_the_instructions() {
    // Which tool, with arguments left to the model: Anthropic would hold them empty, so it is not held.
    let open = crate::tools::shape(&crate::tools::offered(false, true, false, false, false));
    assert_eq!(anthropic::closed(&open), None);
    // One tool with its arguments by name can be held, every object closed.
    let one = crate::tools::shape_of(crate::tools::named("calculate").unwrap());
    let closed = anthropic::closed(&one).unwrap();
    assert_eq!((closed["additionalProperties"].as_bool(), closed["properties"]["args"]["additionalProperties"].as_bool()), (Some(false), Some(false)));
}

#[test]
fn gemini_and_openrouter_are_asked_to_think_in_their_own_words() {
    let http = reqwest::Client::new();
    let body = json!({ "model": "x", "messages": [{ "role": "user", "content": "Hi" }], "stream": true, "max_tokens": 200, "temperature": 0,
        "chat_template_kwargs": { "enable_thinking": false }, "reasoning_effort": "none", "reasoning_control": true,
        "response_format": { "type": "json_schema", "schema": { "type": "object" } } });
    let ask = |provider: &str, name: &str, facts: &RemoteModel, think: Think| {
        openai::request(provider, &Ask { http: &http, base: "", key: "", name, facts, body: &body, think: &think, plain: Plainer::default() })
    };
    let flash = openai::gemini_model(&json!({ "id": "models/gemini-3.5-flash-lite" })).unwrap();
    let req = ask("gemini", "gemini-3.5-flash-lite", &flash, Think::Off);
    assert_eq!(req["reasoning_effort"], "minimal");
    assert!(req.get("chat_template_kwargs").is_none() && req.get("reasoning_control").is_none(), "the runtime's own switches stay here: {req}");
    assert_eq!(req["response_format"]["json_schema"]["name"], "reply");
    assert_eq!(req["max_tokens"], 2048, "room to think as well as answer");
    let old = openai::gemini_model(&json!({ "id": "models/gemini-2.5-flash" })).unwrap();
    assert_eq!((ask("gemini", "gemini-2.5-flash", &old, Think::Off)["reasoning_effort"].as_str(), old.always_thinks), (Some("none"), false));
    let pro = openai::gemini_model(&json!({ "id": "models/gemini-3.1-pro-preview" })).unwrap();
    assert_eq!(ask("gemini", "gemini-3.1-pro-preview", &pro, Think::Off)["reasoning_effort"], "low");
    // OpenRouter: a model that must think is asked for its least; one that may not, for none; one that cannot, nothing.
    let must = facts("openrouter/google/gemini-3.5-flash", &["minimal", "low", "medium", "high"], true);
    assert_eq!(ask("openrouter", "google/gemini-3.5-flash", &must, Think::Off)["reasoning"], json!({ "effort": "minimal" }));
    let may = facts("openrouter/some/thinker", &["low", "high"], false);
    assert_eq!(ask("openrouter", "some/thinker", &may, Think::Off)["reasoning"], json!({ "effort": "none" }));
    assert_eq!(ask("openrouter", "some/thinker", &may, Think::Level("high".into()))["reasoning"], json!({ "effort": "high" }));
    let plain = facts("openrouter/plain/model", &[], false);
    assert!(ask("openrouter", "plain/model", &plain, Think::Off).get("reasoning").is_none());
}

#[test]
fn lists_keep_what_can_be_talked_to_with_its_price() {
    let free = openai::openrouter_model(&json!({ "id": "a/b:free", "pricing": { "prompt": "0", "completion": "0" } })).unwrap();
    assert!(free.free && free.price_in == Some(0.0));
    let paid = openai::openrouter_model(&json!({ "id": "a/c", "pricing": { "prompt": "0.000003", "completion": "0.000015" }, "supported_parameters": ["reasoning"] })).unwrap();
    assert_eq!((paid.price_in.map(|p| (p * 1e6).round() / 1e6), paid.price_out.map(|p| (p * 1e6).round() / 1e6), paid.thinking.len()), (Some(3.0), Some(15.0), 3));
    // Its own router's price depends on what it picks: not known.
    let auto = openai::openrouter_model(&json!({ "id": "openrouter/auto", "pricing": { "prompt": "-1", "completion": "-1" } })).unwrap();
    assert_eq!((auto.price_in, auto.price_from.as_str()), (None, "unknown"));
    assert!(openai::gemini_model(&json!({ "id": "models/gemini-3.8-flash-tts" })).is_none());
    assert!(openai::gemini_model(&json!({ "id": "models/text-bison" })).is_none());
}

#[tokio::test]
async fn a_chosen_model_answers_and_what_it_cost_is_counted() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = providers(&base);
    p.add_account("anthropic", None, Some(ANTHROPIC_KEY)).unwrap();
    // Not chosen yet: nothing is sent.
    assert!(p.ready("anthropic/claude-opus-5-5", None).unwrap_err().to_string().contains("not chosen"));
    let list = p.models("anthropic", false).await.unwrap();
    assert_eq!(list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["anthropic/claude-opus-5-5", "anthropic/claude-haiku-4-5-20251001"]);
    assert_eq!((list[0].thinking.len(), list[0].always_thinks, list[0].context_length), (5, true, Some(1_000_000)));
    assert_eq!(list[1].thinking, ["on"]);
    let chosen = p.choose("anthropic", "claude-opus-5-5", true).await.unwrap();
    assert!(chosen.chosen);
    assert_eq!(p.models("anthropic", false).await.unwrap().iter().filter(|m| m.chosen).count(), 1);
    assert_eq!(seen.lock().unwrap().asked.len(), 1, "the list was asked once and kept");

    let mut pieces = (String::new(), String::new());
    let body = chat_body(json!([{ "role": "system", "content": "Be short." }, { "role": "user", "content": format!("My key is {ANTHROPIC_KEY}. Capital of France?") }]));
    let answer = p
        .answer(
            "anthropic/claude-opus-5-5",
            body,
            &AtomicBool::new(false),
            &mut |piece| match piece {
                Piece::Text(t) => pieces.0.push_str(t),
                Piece::Thought(t) => pieces.1.push_str(t),
                Piece::Started(_) | Piece::Begun | Piece::Busy(_) => {}
            },
            For { session: Some("s1"), message: Some("m1"), account: None },
        )
        .await
        .unwrap();
    assert_eq!((answer.content.as_str(), pieces.0.as_str(), pieces.1.as_str()), ("Paris is the capital.", "Paris is the capital.", "The person wants a short answer."));
    assert_eq!((answer.timings.read, answer.timings.reused, answer.timings.written), (1000, 3000, 500));
    // The key went in its header, and nowhere in what was sent.
    let (path, headers, sent) = seen.lock().unwrap().asked.last().cloned().unwrap();
    assert_eq!(
        (path.as_str(), headers.get("x-api-key").map(String::as_str), headers.get("anthropic-version").map(String::as_str)),
        ("/anthropic/v1/messages", Some(ANTHROPIC_KEY), Some("2026-10-21"))
    );
    assert!(!sent.to_string().contains(ANTHROPIC_KEY) && sent.to_string().contains(crate::vault::HIDDEN), "{sent}");
    // $4 a million read, a twentieth of it from the cache, $20 a million written.
    let expected = (1000.0 * 4.0 + 3000.0 * 4.0 * 0.05 + 500.0 * 20.0) / 1e6;
    let (cost, exact) = p.cost_of("m1").unwrap().unwrap();
    assert!((cost - expected).abs() < 1e-12 && !exact, "{cost} {expected}");
    let spending = p.spending().unwrap();
    assert!((spending.spent_usd - expected).abs() < 1e-12 && !spending.exact);
    assert_eq!(spending.by_model[0].model, "claude-opus-5-5");
    assert_eq!(p.view().await.unwrap().iter().find(|v| v.id == "anthropic").unwrap().chosen.len(), 1);
}

/// Asks a model with one question, and gives back how it ended with every piece that came: text, and what was said of
/// the waiting.
async fn asked(p: &Providers, model: &str, message: &str, stop: &AtomicBool) -> (Result<Answer>, String, Vec<String>) {
    let (mut text, mut notes) = (String::new(), Vec::new());
    let body = chat_body(json!([{ "role": "user", "content": "Where is Rome? ".repeat(100) }]));
    let mut heard = |piece: Piece| match piece {
        Piece::Text(t) => text.push_str(t),
        Piece::Busy(why) => notes.push(why.to_string()),
        _ => {}
    };
    let answer = p.answer(model, body, stop, &mut heard, For { session: Some("s1"), message: Some(message), account: None }).await;
    (answer, text, notes)
}

const OPUS: &str = "anthropic/claude-opus-5-5";
const FLASH: &str = "openrouter/google/gemini-3.5-flash";

/// Anthropic and OpenRouter, each with a key and a chosen model that is paid for.
async fn two_paid(base: &str) -> (Arc<Providers>, Arc<Settings>, crate::testing::TempDir) {
    let (p, settings, home) = providers(base);
    p.add_account("anthropic", None, Some(ANTHROPIC_KEY)).unwrap();
    p.add_account("openrouter", None, Some(OPENROUTER_KEY)).unwrap();
    p.choose("anthropic", "claude-opus-5-5", true).await.unwrap();
    p.choose("openrouter", "google/gemini-3.5-flash", true).await.unwrap();
    (p, settings, home)
}

#[tokio::test]
async fn an_answer_that_breaks_off_is_an_error_and_never_a_whole_answer() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = two_paid(&base).await;
    let never = AtomicBool::new(false);
    // Up to the first words of each, in every way an answer can break off.
    for (model, up_to, words) in [(OPUS, 5, "Paris "), (FLASH, 2, "Rome is ")] {
        for goes in [Goes::EndsAfter(up_to), Goes::BreaksAfter(up_to), Goes::ErrorAfter(up_to)] {
            seen.lock().unwrap().goes.push_back(goes);
            let message = format!("{model} {goes:?}");
            let (answer, text, _) = asked(&p, model, &message, &never).await;
            assert!(answer.is_err(), "{message}: {answer:?}");
            assert_eq!(text, words, "{message}: what came before was passed on");
            let (cost, _) = p.cost_of(&message).unwrap().expect("it is paid for, and counted");
            assert!(cost > 0.0, "{message}");
        }
        // Out of room: an answer, and said to be cut.
        seen.lock().unwrap().goes.push_back(Goes::OutOfRoom);
        let answer = asked(&p, model, "room", &never).await.0.unwrap();
        assert!(answer.ran_out && !answer.content.is_empty(), "{answer:?}");
        assert!(!asked(&p, model, "well", &never).await.0.unwrap().ran_out);
    }
}

#[tokio::test]
async fn an_answer_that_comes_a_byte_at_a_time_is_the_same_answer() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = two_paid(&base).await;
    seen.lock().unwrap().a_byte_at_a_time = true;
    for (model, whole) in [(OPUS, "Paris is the capital."), (FLASH, "Rome is in Italy.")] {
        let (answer, text, _) = asked(&p, model, "bytes", &AtomicBool::new(false)).await;
        assert_eq!((answer.unwrap().content.as_str(), text.as_str()), (whole, whole));
    }
}

#[tokio::test]
async fn a_provider_that_is_too_busy_is_asked_again_and_the_person_is_told() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = two_paid(&base).await;
    let never = AtomicBool::new(false);
    let ask_with = async |goes: &[Goes]| {
        seen.lock().unwrap().goes = goes.iter().copied().collect();
        let before = seen.lock().unwrap().questions().len();
        let (answer, _, notes) = asked(&p, OPUS, "busy", &never).await;
        (answer, notes, seen.lock().unwrap().questions().len() - before)
    };
    // Busy twice, in two of the ways it is said, and then not.
    let (answer, notes, times) = ask_with(&[Goes::Refused(429, None), Goes::Refused(529, None)]).await;
    assert_eq!((answer.unwrap().content.as_str(), notes.len(), times), ("Paris is the capital.", 2, 3));
    assert!(notes[0].contains("Anthropic") && notes[0].contains("too busy"), "{notes:?}");
    // Busy for good: three more tries, and then the person is told.
    let (answer, notes, times) = ask_with(&[Goes::Refused(503, None); 9]).await;
    assert!(answer.is_err());
    assert_eq!((notes.len(), times), (3, 4));
    // It says when: not before that.
    let from = std::time::Instant::now();
    let (answer, _, times) = ask_with(&[Goes::Refused(429, Some("1"))]).await;
    assert!(answer.is_ok() && times == 2 && from.elapsed() >= Duration::from_secs(1), "{:?}", from.elapsed());
    // Not for an hour: nobody waits for that. It is said, with when.
    let (answer, notes, times) = ask_with(&[Goes::Refused(429, Some("3600"))]).await;
    let why = answer.unwrap_err().to_string();
    assert!(why.contains("1 hour") || why.contains("60 minutes"), "{why}");
    assert_eq!((notes.len(), times), (0, 1));
    // An answer that had begun is never asked for a second time: its first words would come twice, and be paid twice.
    let (answer, _, times) = ask_with(&[Goes::ErrorAfter(5)]).await;
    assert!(answer.is_err() && times == 1);
}

#[tokio::test]
async fn a_stop_ends_the_waiting_for_a_provider() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = two_paid(&base).await;
    for goes in [Goes::Refused(429, Some("50")), Goes::HangsAfter(0), Goes::HangsAfter(2)] {
        seen.lock().unwrap().goes.push_back(goes);
        let stop = Arc::new(AtomicBool::new(false));
        let stops = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stops.store(true, Ordering::Relaxed);
        });
        let (answer, ..) = tokio::time::timeout(Duration::from_secs(3), asked(&p, FLASH, "stopped", &stop)).await.unwrap_or_else(|_| panic!("{goes:?}: the stop was not heard"));
        assert!(answer.unwrap().stopped, "{goes:?}");
    }
}

#[tokio::test]
async fn a_stopped_answer_is_counted_and_then_put_right_by_openrouters_own_figure() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = two_paid(&base).await;
    let stopped_after = async |model: &str, events: usize, message: &str| {
        seen.lock().unwrap().goes.push_back(Goes::HangsAfter(events));
        let stop = AtomicBool::new(false);
        let mut words = 0;
        let body = chat_body(json!([{ "role": "user", "content": "Where is Rome? ".repeat(100) }]));
        let mut heard = |piece: Piece| {
            if let Piece::Text(_) = piece {
                words += 1;
                stop.store(true, Ordering::Relaxed);
            }
        };
        let answer = p.answer(model, body, &stop, &mut heard, For { session: None, message: Some(message), account: None }).await.unwrap();
        assert!(answer.stopped && words == 1);
    };
    // Anthropic says at the start what it read: that is counted, with what was heard of the answer.
    stopped_after(OPUS, 5, "a").await;
    let (cost, exact) = p.cost_of("a").unwrap().unwrap();
    let read = (1000.0 * 4.0 + 3000.0 * 4.0 * 0.05) / 1e6;
    assert!(!exact && cost > read, "{cost} is what it read ({read}) and more");
    // OpenRouter had said nothing yet: it is reckoned here at once, and then its own figure is put in its place.
    stopped_after(FLASH, 2, "o").await;
    let (cost, exact) = p.cost_of("o").unwrap().unwrap();
    assert!(!exact && cost > 0.0);
    for _ in 0..200 {
        if p.cost_of("o").unwrap() == Some((0.0042, true)) {
            assert_eq!(p.tokens_for("o").unwrap().written, 61);
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("OpenRouter's own figure never came: {:?}", p.cost_of("o"));
}

#[tokio::test]
async fn a_kept_key_goes_to_no_provider_wherever_it_stands() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = two_paid(&base).await;
    let key = OPENROUTER_KEY;
    let body = chat_body(json!([
        { "role": "system", "content": format!("Notes: {key}") },
        // With a picture, what is said is one part of a list.
        { "role": "user", "content": [{ "type": "text", "text": format!("Is {key} on this?") }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw0K" } }] },
        { "role": "assistant", "content": null, "tool_calls": [{ "id": "c1", "type": "function", "function": { "name": "read", "arguments": format!("{{\"key\":\"{key}\"}}") } }] },
        { "role": "tool", "tool_call_id": "c1", "content": format!("the file says {key}") },
        { "role": "user", "content": "Well?" },
    ]));
    for model in [OPUS, FLASH] {
        p.answer(model, body.clone(), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap();
        let sent = seen.lock().unwrap().questions().pop().unwrap().to_string();
        assert!(!sent.contains(key), "{model}: {sent}");
        assert!(sent.contains("iVBORw0K"), "{model}: the picture itself is left as it is");
    }
}

#[tokio::test]
async fn openrouter_says_what_it_cost_and_its_free_models_cost_nothing() {
    let (base, seen) = stand_ins().await;
    let (p, settings, _home) = providers(&base);
    p.add_account("openrouter", None, Some(OPENROUTER_KEY)).unwrap();
    p.choose("openrouter", "google/gemini-3.5-flash", true).await.unwrap();
    p.choose("openrouter", "meta-llama/llama-3.3-70b-instruct:free", true).await.unwrap();
    let body = chat_body(json!([{ "role": "user", "content": "Where is Rome?" }]));
    let answer = p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For { session: None, message: Some("m2"), account: None }).await.unwrap();
    assert_eq!((answer.content.as_str(), answer.thought.as_str()), ("Rome is in Italy.", "Thinking briefly."));
    // Its own figure, and the tokens: 500 of 2,000 from the cache, and 150 written with the thinking.
    assert_eq!(p.cost_of("m2").unwrap(), Some((0.0123, true)));
    assert_eq!((answer.timings.read, answer.timings.reused, answer.timings.written), (1500, 500, 150));
    let (_, headers, sent) = seen.lock().unwrap().asked.last().cloned().unwrap();
    assert_eq!(headers.get("authorization").map(String::as_str), Some(format!("Bearer {OPENROUTER_KEY}").as_str()));
    assert_eq!(headers.get("x-openrouter-title").map(String::as_str), Some("Demido Studio"));
    assert_eq!(sent["reasoning"], json!({ "effort": "minimal" }), "it must think: the least");

    // At the month's limit nothing more is sent to a paid model, and a free one still answers.
    settings.set("providers.monthlyLimit", json!("1")).unwrap();
    p.db.with(|c| c.execute("INSERT INTO usage (at, provider, model, input, cached, cache_written, output, cost_usd, exact) VALUES (?1, 'openrouter', 'x', 0, 0, 0, 0, 1.5, 1)", [now_ms()])).unwrap();
    let stopped = p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap_err().to_string();
    assert!(stopped.contains("the limit is $1.00") && stopped.contains("Spend at most"), "{stopped}");
    let asked_before = seen.lock().unwrap().asked.len();
    let free = p.answer("openrouter/meta-llama/llama-3.3-70b-instruct:free", body, &AtomicBool::new(false), &mut |_| {}, For { session: None, message: Some("m3"), account: None }).await.unwrap();
    assert_eq!(free.content, "Rome is in Italy.");
    assert_eq!(seen.lock().unwrap().asked.len(), asked_before + 1);
    assert_eq!(p.cost_of("m3").unwrap(), Some((0.0, true)));

    // What OpenRouter says about the key.
    let account = p.account("openrouter", None).await.unwrap();
    assert_eq!(
        account.lines.iter().map(|l| (l.label.as_str(), l.used, l.limit)).collect::<Vec<_>>(),
        [("Spent with this key this month", 2.5, None), ("The key's own limit", 2.5, Some(20.0)), ("Requests to free models today", 12.0, Some(1000.0))]
    );
}

#[tokio::test]
async fn a_way_of_thinking_the_provider_refuses_is_dropped_and_remembered() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = providers(&base);
    p.add_account("anthropic", None, Some(ANTHROPIC_KEY)).unwrap();
    p.choose("anthropic", "claude-haiku-4-5-20251001", true).await.unwrap();
    // Haiku 4.5 is asked with a budget for thinking, and the stand-in says no, as for a model that cannot.
    seen.lock().unwrap().refuse_thinking_once = true;
    let mut body = chat_body(json!([{ "role": "user", "content": "Hi" }]));
    body["reasoning_effort"] = Value::Null;
    body["chat_template_kwargs"]["enable_thinking"] = json!(true);
    let answer = p.answer("anthropic/claude-haiku-4-5-20251001", body.clone(), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap();
    assert_eq!(answer.content, "Paris is the capital.");
    let asked: Vec<Value> = seen.lock().unwrap().asked.iter().filter(|(path, ..)| path.ends_with("/messages")).map(|(_, _, b)| b.clone()).collect();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].get("thinking").is_some() && asked[1].get("thinking").is_none());
    // The next request goes the plain way at once.
    p.answer("anthropic/claude-haiku-4-5-20251001", body, &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap();
    let last = seen.lock().unwrap().asked.last().cloned().unwrap().2;
    assert!(last.get("thinking").is_none());
}

#[tokio::test]
async fn a_key_the_provider_does_not_take_is_said_plainly() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = providers(&base);
    let gemini = p.add_account("gemini", None, Some(GEMINI_KEY)).unwrap();
    let list = p.models("gemini", false).await.unwrap();
    assert_eq!(list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gemini/gemini-3.5-flash-lite", "gemini/gemini-2.5-flash"]);
    p.choose("gemini", "gemini-2.5-flash", true).await.unwrap();
    seen.lock().unwrap().wrong_key = true;
    let said = p.answer("gemini/gemini-2.5-flash", chat_body(json!([{ "role": "user", "content": "Hi" }])), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap_err().to_string();
    assert!(said.contains("Gemini (Google AI) did not accept the key"), "{said}");
    // Without a key, the provider is not asked at all.
    p.remove_account("gemini", &gemini.id).await.unwrap();
    let asked = seen.lock().unwrap().asked.len();
    assert!(
        p.answer("gemini/gemini-2.5-flash", chat_body(json!([])), &AtomicBool::new(false), &mut |_| {}, For::default())
            .await
            .unwrap_err()
            .to_string()
            .contains("There is no Gemini (Google AI) key yet")
    );
    assert_eq!(seen.lock().unwrap().asked.len(), asked);
}

#[tokio::test]
async fn several_keys_at_one_provider_are_accounts_each_counted_on_its_own() {
    let (base, seen) = stand_ins().await;
    let (p, _, _home) = providers(&base);
    const SECOND: &str = "sk-or-v1-second-test-key-not-real-0000";
    let work = p.add_account("openrouter", Some(" Work "), Some(OPENROUTER_KEY)).unwrap();
    let mine = p.add_account("openrouter", Some("Personal"), Some(SECOND)).unwrap();
    assert_eq!((work.label.as_str(), work.is_default, mine.is_default), ("Work", true, false));
    assert_eq!(mine.key.as_ref().map(|k| k.ends_with.as_str()), Some("0000"));
    // Names are the person's, one each; none given is numbered.
    assert!(matches!(p.add_account("openrouter", Some("WORK"), Some(SECOND)), Err(Error::Invalid(_))));
    assert!(matches!(p.add_account("openrouter", Some(&"x".repeat(41)), Some(SECOND)), Err(Error::Invalid(_))));
    assert!(matches!(p.add_account("openrouter", None, None), Err(Error::Invalid(_))), "an account at an API is its key");
    assert!(matches!(p.add_account("opencode", None, None), Err(Error::Invalid(_))), "OpenCode has no accounts");
    let third = p.add_account("openrouter", None, Some(SECOND)).unwrap();
    assert_eq!(third.label, "Account 1");
    p.remove_account("openrouter", &third.id).await.unwrap();

    p.choose("openrouter", "google/gemini-3.5-flash", true).await.unwrap();
    let body = chat_body(json!([{ "role": "user", "content": "Where is Rome?" }]));
    let bearer = || seen.lock().unwrap().asked.last().cloned().unwrap().1.get("authorization").cloned().unwrap_or_default();
    // A session that names no account goes through the default; one that names another, through that one.
    p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For { session: Some("s"), message: Some("a1"), account: None }).await.unwrap();
    assert_eq!(bearer(), format!("Bearer {OPENROUTER_KEY}"));
    p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For { session: Some("s"), message: Some("a2"), account: Some(&mine.id) }).await.unwrap();
    assert_eq!(bearer(), format!("Bearer {SECOND}"));
    // An account of another provider, or one that is gone, is not used: the default is.
    p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For { session: None, message: None, account: Some("nothere") }).await.unwrap();
    assert_eq!(bearer(), format!("Bearer {OPENROUTER_KEY}"));
    // Each one's cost is its own; the month's limit holds them all.
    let view = p.view().await.unwrap();
    let openrouter = view.iter().find(|v| v.id == "openrouter").unwrap();
    let spent: Vec<(&str, f64)> = openrouter.accounts.iter().map(|a| (a.label.as_str(), a.spent_usd)).collect();
    assert_eq!(spent, [("Work", 0.0246), ("Personal", 0.0123)]);
    assert!((openrouter.spent_usd - 0.0369).abs() < 1e-12);

    // The other becomes the default; renamed, it keeps its key.
    let changed = p.change_account("openrouter", &mine.id, Some("Home"), true).unwrap();
    assert_eq!((changed.label.as_str(), changed.is_default), ("Home", true));
    assert!(matches!(p.change_account("openrouter", &mine.id, Some("work"), false), Err(Error::Invalid(_))));
    p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap();
    assert_eq!(bearer(), format!("Bearer {SECOND}"));
    // Its key replaced: the new one is sent.
    p.set_account_key("openrouter", &mine.id, "sk-or-v1-third-test-key-not-real-1111").unwrap();
    p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap();
    assert_eq!(bearer(), "Bearer sk-or-v1-third-test-key-not-real-1111");

    // Deleted: its key goes from the vault, a session that named it goes back to the default, and the
    // oldest one left is the default when the default went.
    p.db.with(|c| c.execute("INSERT INTO sessions (id, title, model, created_at, updated_at, account) VALUES ('s', 't', 'openrouter/google/gemini-3.5-flash', 0, 0, ?1)", [&mine.id])).unwrap();
    p.remove_account("openrouter", &mine.id).await.unwrap();
    assert!(p.vault().facts(&format!("openrouter.{}", mine.id)).is_none());
    let named: Option<String> = p.db.with(|c| c.query_row("SELECT account FROM sessions WHERE id = 's'", [], |r| r.get(0))).unwrap();
    assert_eq!(named, None);
    let left = p.accounts(Some("openrouter")).unwrap();
    assert_eq!(left.iter().map(|a| (a.label.as_str(), a.is_default)).collect::<Vec<_>>(), [("Work", true)]);
    // What it cost stays counted.
    assert!((p.spending().unwrap().spent_usd - 0.0615).abs() < 1e-12);
}

#[tokio::test]
async fn a_key_and_a_profile_kept_before_accounts_become_first_accounts() {
    let home = crate::testing::TempDir::new("demido-providers-adopt");
    std::fs::create_dir_all(home.join("programs/claude-code/profile")).unwrap();
    std::fs::write(home.join("programs/claude-code/profile/.credentials.json"), "{}").unwrap();
    std::fs::create_dir_all(home.join("programs/opencode/profile/data")).unwrap();
    // A key as the vault kept it then: under the provider's own name.
    let kept_then = || {
        let read = |name: &str| std::fs::read(home.join(name)).map_or(json!({}), |b| serde_json::from_slice(&b).unwrap());
        let (mut facts, mut keys) = (read("vault.json"), read("vault-keys.json"));
        if facts["keys"].is_null() {
            facts["keys"] = json!([]);
        }
        facts["keys"].as_array_mut().unwrap().push(json!({ "name": "gemini", "label": "Gemini API key", "kept_in": "file", "ends_with": "y-42", "added_at": 1 }));
        keys["gemini"] = json!(GEMINI_KEY);
        std::fs::write(home.join("vault.json"), facts.to_string()).unwrap();
        std::fs::write(home.join("vault-keys.json"), keys.to_string()).unwrap();
    };
    kept_then();
    let db = Arc::new(Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
    let vault = Arc::new(Vault::in_file(&home));
    let p = Arc::new(Providers::new(db, vault.clone(), settings, events).with_programs(&home, Arc::new(crate::programs::ProcessSpawner)));
    // The key is taken over behind, once Demido runs: the keyring may ask the person first.
    let adopted = async || {
        p.adopt_old_keys();
        for _ in 0..400 {
            if vault.facts("gemini").is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    adopted().await;
    // The old one could not be removed that time: it is not made a second account at the next start.
    kept_then();
    adopted().await;
    let gemini = p.accounts(Some("gemini")).unwrap();
    assert_eq!(gemini.iter().map(|a| (a.label.as_str(), a.is_default)).collect::<Vec<_>>(), [("Account 1", true)]);
    assert_eq!(vault.get(&format!("gemini.{}", gemini[0].id)).unwrap().as_deref(), Some(GEMINI_KEY));
    assert!(vault.facts("gemini").is_none(), "the old name is gone");
    let claude = p.accounts(Some("claude-code")).unwrap();
    assert_eq!(claude.len(), 1);
    assert!(home.join("programs/claude-code/profiles").join(&claude[0].id).join(".credentials.json").exists());
    assert!(home.join("programs/opencode/profiles/default/data").is_dir() && !home.join("programs/opencode/profile").exists());
}

#[test]
fn a_model_is_of_a_provider_only_by_its_name() {
    assert_eq!(split("anthropic/claude-opus-5-5").map(|(d, m)| (d.id, m)), Some(("anthropic", "claude-opus-5-5")));
    assert_eq!(split("openrouter/meta-llama/llama-3.3-70b-instruct:free").map(|(d, m)| (d.id, m)), Some(("openrouter", "meta-llama/llama-3.3-70b-instruct:free")));
    assert_eq!(split("Qwen3-1.7B-Q8_0").map(|(d, _)| d.id), None);
    assert_eq!(split("nobody/model").map(|(d, _)| d.id), None);
    assert_eq!(split("anthropic/").map(|(d, _)| d.id), None);
}

#[tokio::test]
async fn a_session_with_a_model_elsewhere_is_answered_and_says_what_it_cost() {
    use crate::chat::Chat;
    use crate::engine::{Engine, ProcessLauncher};
    use crate::runtime::{Runtimes, Source};
    use crate::sessions::Sessions;

    let (base, seen) = stand_ins().await;
    let home = crate::testing::TempDir::new("demido-providers-chat");
    let db = Arc::new(Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
    // One request for the turn: the tools are tried elsewhere.
    settings.set("tools.use", json!(false)).unwrap();
    let p = Arc::new(Providers::new(db.clone(), Arc::new(Vault::in_file(&home)), settings.clone(), events.clone()).at(&base));
    // No runtime and no model on this computer: none is needed.
    let runtimes = Arc::new(Runtimes::new(&home, events.clone(), Source::default()).unwrap());
    let engine = Arc::new(Engine::new(&home, runtimes, settings.clone(), events.clone(), Arc::new(ProcessLauncher)));
    let sessions = Arc::new(Sessions::new(db));
    let chat = Arc::new(Chat::new(sessions.clone(), engine, events, settings).with_providers(p.clone()));

    p.add_account("anthropic", None, Some(ANTHROPIC_KEY)).unwrap();
    assert!(chat.start(None, Some("anthropic/claude-opus-5-5")).await.unwrap_err().to_string().contains("not chosen"));
    p.choose("anthropic", "claude-opus-5-5", true).await.unwrap();
    let session = chat.start(None, Some("anthropic/claude-opus-5-5")).await.unwrap();
    assert_eq!(session.model, "anthropic/claude-opus-5-5");
    // Its levels of thinking are the provider's; one it does not have is refused.
    assert_eq!(chat.change(&session.id, None, None, Some("high")).await.unwrap().thinking, "high");
    assert!(chat.change(&session.id, None, None, Some("on")).await.is_err());
    chat.change(&session.id, None, None, Some("off")).await.unwrap();
    // A conversation with it is given room up to what Demido allows a model elsewhere, not the local context.
    assert_eq!(chat.context_use(&session.id).unwrap().limit, 200_000);

    chat.say(&session.id, "Capital of France?").unwrap();
    let mut answer = None;
    for _ in 0..500 {
        if !chat.answering(&session.id) {
            answer = sessions.messages(&session.id).unwrap().pop();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let answer = answer.expect("the answer ended");
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", "Paris is the capital."), "{:?}", answer.problem);
    let timings = answer.timings.unwrap();
    let expected = (1000.0 * 4.0 + 3000.0 * 4.0 * 0.05 + 500.0 * 20.0) / 1e6;
    assert!((timings.cost_usd.unwrap() - expected).abs() < 1e-12 && timings.cost_exact == Some(false), "{timings:?}");
    let sent = seen.lock().unwrap().asked.last().cloned().unwrap().2;
    assert!(sent["system"].as_str().unwrap().starts_with("Today's date: "), "{sent}");
    assert_eq!(sent["messages"], json!([{ "role": "user", "content": "Capital of France?" }]));
}

#[tokio::test]
async fn search_keys_are_offered_while_the_limit_allows_and_each_search_is_counted() {
    let (p, settings, _home) = providers("http://127.0.0.1:1");
    // No key: nothing offered, nothing said.
    assert_eq!(p.search_keys().await, (Vec::new(), None));
    p.vault().put("brave.main", "brave-test-not-real-1").unwrap();
    p.vault().put("tavily.main", "tvly-test-not-real-2").unwrap();
    let (keys, said) = p.search_keys().await;
    assert_eq!(keys.iter().map(|k| (k.service, k.key.as_str())).collect::<Vec<_>>(), [(crate::web::Keyed::Brave, "brave-test-not-real-1"), (crate::web::Keyed::Tavily, "tvly-test-not-real-2")]);
    assert!(said.is_none());
    // Turned off, a key stays and is not used.
    settings.set("web.brave", json!(false)).unwrap();
    assert_eq!(p.search_keys().await.0.iter().map(|k| k.service).collect::<Vec<_>>(), [crate::web::Keyed::Tavily]);

    // A search is counted with the providers' spending, against the answer it was for.
    p.record_search(&crate::web::Paid { service: crate::web::Keyed::Tavily, usd: 0.008, exact: false }, For { session: Some("s1"), message: Some("m1"), account: None }).unwrap();
    assert_eq!(p.cost_of("m1").unwrap(), Some((0.008, false)));
    assert_eq!(p.searches_this_month().unwrap().get("tavily"), Some(&(1, 0.008)));
    let spending = p.spending().unwrap();
    assert!((spending.spent_usd - 0.008).abs() < 1e-9 && spending.by_model.iter().any(|s| s.provider == "tavily" && s.model == "search" && s.counted));

    // At the month's limit no key is offered, and why is said; the free services are the ladder's own business.
    settings.set("providers.monthlyLimit", json!("1")).unwrap();
    p.db.with(|c| c.execute("INSERT INTO usage (at, provider, model, input, cached, cache_written, output, cost_usd, exact) VALUES (?1, 'anthropic', 'x', 0, 0, 0, 0, 0.995, 1)", [now_ms()])).unwrap();
    let (keys, said) = p.search_keys().await;
    assert!(keys.is_empty());
    assert!(said.as_deref().is_some_and(|s| s.starts_with("Your keys for search services were not used: Demido has counted $1.00 spent this month")), "{said:?}");
}

/// A keyring asks the person first, and may wait for them for minutes: nothing else waits with it.
#[tokio::test]
async fn a_keyring_that_asks_first_holds_nothing_else_up() {
    use crate::vault::tests::{asking_first, turns_beside};
    let with = |vault: Arc<Vault>| {
        let db = Arc::new(Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
        Arc::new(Providers::new(db, vault, settings, events))
    };
    let home = crate::testing::TempDir::new("demido-providers-asked");
    let p = with(asking_first(&home, "brave.main", "brave-test-not-real-1"));
    let ((keys, said), turns) = turns_beside(p.search_keys()).await;
    assert_eq!((keys.len(), said), (1, None));
    assert!(turns > 5, "{turns}");
}

/// A limit for each provider (DECISIONS U47): held at that provider beside the month's for all, kept in Spending; what
/// an answer has cost so far; the least a request costs, for the ceiling of one answer.
#[tokio::test]
async fn a_providers_own_limit_holds_it_and_what_an_answer_cost_is_counted() {
    let (base, _seen) = stand_ins().await;
    let (p, settings, _home) = providers(&base);
    settings.set("providers.monthlyLimit", json!("none")).unwrap();
    p.add_account("openrouter", None, Some(OPENROUTER_KEY)).unwrap();
    p.choose("openrouter", "google/gemini-3.5-flash", true).await.unwrap();
    p.choose("openrouter", "meta-llama/llama-3.3-70b-instruct:free", true).await.unwrap();
    let body = chat_body(json!([{ "role": "user", "content": "Where is Rome?" }]));
    p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For { session: None, message: Some("m1"), account: None }).await.unwrap();
    assert_eq!(p.spent_on("m1").unwrap(), 0.0123);
    assert_eq!(p.spent_on("nothing").unwrap(), 0.0);
    assert!(p.least_cost("openrouter/google/gemini-3.5-flash", &body).is_some_and(|c| c > 0.0));
    assert_eq!(p.least_cost("openrouter/meta-llama/llama-3.3-70b-instruct:free", &body), None, "free costs nothing");

    // Its own limit, reached: nothing more to it, with no limit for all of them.
    assert!(matches!(p.set_provider_limit("nowhere", Some(1.0)), Err(Error::NotFound(_))));
    assert!(matches!(p.set_provider_limit("claude-code", Some(1.0)), Err(Error::NotFound(_))), "a program is held by its own plan");
    assert!(matches!(p.set_provider_limit("openrouter", Some(0.0)), Err(Error::Invalid(_))));
    p.set_provider_limit("openrouter", Some(1.0)).unwrap();
    p.set_provider_limit("anthropic", Some(5.0)).unwrap();
    p.db.with(|c| c.execute("INSERT INTO usage (at, provider, model, input, cached, cache_written, output, cost_usd, exact) VALUES (?1, 'openrouter', 'x', 0, 0, 0, 0, 1.5, 1)", [now_ms()])).unwrap();
    let stopped = p.answer("openrouter/google/gemini-3.5-flash", body.clone(), &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap_err().to_string();
    assert!(stopped.contains("at OpenRouter") && stopped.contains("its own limit is $1.00"), "{stopped}");
    let limits = p.spending().unwrap().limits;
    assert_eq!(limits.iter().map(|l| (l.provider.as_str(), l.usd)).collect::<Vec<_>>(), [("anthropic", 5.0), ("openrouter", 1.0)]);
    assert!((limits[1].spent_usd - 1.5123).abs() < 1e-9 && limits[0].spent_usd == 0.0);
    // Taken away, it answers again; the free model never stopped.
    p.set_provider_limit("openrouter", None).unwrap();
    p.answer("openrouter/google/gemini-3.5-flash", body, &AtomicBool::new(false), &mut |_| {}, For::default()).await.unwrap();
    assert_eq!(p.provider_limit("openrouter"), None);
}
