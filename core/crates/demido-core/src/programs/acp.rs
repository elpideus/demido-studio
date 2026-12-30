//! OpenCode, run as `opencode acp`: the Agent Client Protocol, newline-delimited JSON-RPC over its stdin and
//! stdout, protocol version 1 (opencode.ai/docs/cli/acp, read on 2026-11-21; tried with OpenCode 2.2.7).
//!
//! Demido is the client, as an editor is. It says it reads and writes no files and runs no terminal for
//! OpenCode (OpenCode does those itself, under its own permission rules), creates or resumes a session in
//! the session's folder, sets the model, and sends the person's message. What OpenCode asks to be allowed
//! to do comes as `session/request_permission` and is answered with the person's yes or no.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};

use super::{ENDS_WITHIN, Event, Said, Started, Turn};
use crate::providers::prices;
use crate::stopping::{stopped, unless_stopped};
use crate::{Error, Result};

/// What OpenCode asks to be allowed to do.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Approval {
    pub id: String,
    /// The tool's name in OpenCode: `read`, `edit`, `shell`, `webfetch`, …
    pub name: String,
    /// What it would do, in its words: "Edit src/app.ts".
    pub title: String,
    /// ACP's kind of tool: `read`, `edit`, `delete`, `move`, `search`, `execute`, `think`, `fetch`, `other`.
    pub kind: String,
    pub input: Value,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Choice {
    Once,
    Reject,
}

/// What a call is given, with the files it is about where OpenCode names them beside it: what is asked about is known
/// by them.
fn with_its_places(call: &Value) -> Value {
    let mut input = call["rawInput"].clone();
    let places: Vec<&Value> = call["locations"].as_array().into_iter().flatten().map(|l| &l["path"]).filter(|p| p.is_string()).collect();
    if !places.is_empty() {
        if !input.is_object() {
            input = json!({});
        }
        if input["locations"].is_null() {
            input["locations"] = json!(places);
        }
    }
    input
}

/// Answers what OpenCode asks to be allowed to do.
pub(crate) type Approver<'a> = dyn Fn(Approval) -> Pin<Box<dyn Future<Output = Choice> + Send + 'a>> + Send + Sync + 'a;

/// How long OpenCode may take to answer anything but a prompt.
const ANSWERS_WITHIN: Duration = Duration::from_secs(90);

struct Rpc {
    stdin: Box<dyn AsyncWrite + Send + Unpin>,
    said: Said,
    stderr: std::sync::Arc<std::sync::Mutex<String>>,
    /// The process, ended when this is dropped.
    _child: Option<tokio::process::Child>,
    next: u64,
}

/// What OpenCode said about the session while a request was answered.
#[derive(Default)]
struct Seen {
    /// The session's whole cost in dollars, as its last `usage_update` said.
    cost: Option<f64>,
    /// The tokens its last request read and wrote, as the same said.
    used: Option<u64>,
}

impl Rpc {
    fn with(started: Started) -> Self {
        Self { stdin: started.stdin, said: Said::by(started.stdout), stderr: started.stderr, _child: started.child, next: 0 }
    }

    async fn write(&mut self, value: &Value) -> Result<()> {
        let line = format!("{value}\n");
        let sent = async {
            self.stdin.write_all(line.as_bytes()).await?;
            self.stdin.flush().await
        };
        sent.await.map_err(|e| Error::Other(format!("OpenCode could not be written to: {e}")))
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        self.write(&json!({ "jsonrpc": "2.0", "method": method, "params": params })).await
    }

    /// Sends a request and reads until its answer. On the way, what OpenCode tells is passed to `on`, and
    /// what it asks is answered. With `stop`, setting it cancels the prompt (`session/cancel`); an OpenCode that does
    /// not end it within a while is itself ended, by whoever called.
    async fn call(&mut self, method: &str, params: Value, stop: Option<(&AtomicBool, &str)>, on: &mut (dyn FnMut(Event) + Send), approve: &Approver<'_>, seen: &mut Seen) -> Result<Value> {
        self.next += 1;
        let id = self.next;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await?;
        // When it was asked to stop.
        let mut cancelled: Option<tokio::time::Instant> = None;
        loop {
            let line = match (stop, cancelled) {
                (Some((stop, session)), None) => {
                    let next = tokio::select! {
                        line = self.said.line() => Some(line),
                        _ = stopped(stop) => None,
                    };
                    match next {
                        Some(line) => line,
                        None => {
                            cancelled = Some(tokio::time::Instant::now());
                            // One that no longer reads is not waited for either.
                            match tokio::time::timeout(ENDS_WITHIN, self.notify("session/cancel", json!({ "sessionId": session }))).await {
                                Ok(told) => told?,
                                Err(_) => return Err(Error::Stopped("OpenCode did not stop by itself, so Demido ended it.".into())),
                            }
                            continue;
                        }
                    }
                }
                (_, Some(since)) => match tokio::time::timeout_at(since + ENDS_WITHIN, self.said.line()).await {
                    Ok(line) => line,
                    Err(_) => return Err(Error::Stopped("OpenCode did not stop by itself, so Demido ended it.".into())),
                },
                (None, None) => match tokio::time::timeout(ANSWERS_WITHIN, self.said.line()).await {
                    Ok(line) => line,
                    Err(_) => return Err(Error::Other(format!("OpenCode did not answer {method} within {} seconds.", ANSWERS_WITHIN.as_secs()))),
                },
            };
            let Some(line) = line else {
                let said = self.stderr.lock().unwrap_or_else(|e| e.into_inner()).trim().to_string();
                return Err(Error::Other(if said.is_empty() { "OpenCode ended without answering.".into() } else { format!("OpenCode ended: {said}") }));
            };
            let Ok(said) = serde_json::from_str::<Value>(&line) else { continue };
            match (said.get("id"), said.get("method").and_then(Value::as_str)) {
                // Its answer to this request.
                (Some(got), None) if got.as_u64() == Some(id) => {
                    if let Some(e) = said.get("error") {
                        return Err(refused(e));
                    }
                    return Ok(said["result"].clone());
                }
                // Something it asks of Demido.
                (Some(asked), Some(what)) => {
                    let answer = if what == "session/request_permission" {
                        let p = &said["params"];
                        let call = &p["toolCall"];
                        let approval = Approval {
                            id: call["toolCallId"].as_str().unwrap_or_default().into(),
                            name: call["name"].as_str().or(call["kind"].as_str()).unwrap_or("tool").into(),
                            title: call["title"].as_str().unwrap_or("a tool").into(),
                            kind: call["kind"].as_str().unwrap_or("other").into(),
                            input: with_its_places(call),
                        };
                        // A stop ends the waiting for the person's yes or no, too.
                        let choice = match stop {
                            _ if cancelled.is_some() => Choice::Reject,
                            Some((stop, _)) => unless_stopped(stop, approve(approval)).await.unwrap_or(Choice::Reject),
                            None => approve(approval).await,
                        };
                        let wanted = if choice == Choice::Once { "allow_once" } else { "reject_once" };
                        let options = p["options"].as_array().cloned().unwrap_or_default();
                        let option = options.iter().find(|o| o["kind"] == wanted).and_then(|o| o["optionId"].as_str()).unwrap_or(if choice == Choice::Once { "once" } else { "reject" });
                        json!({ "jsonrpc": "2.0", "id": asked, "result": { "outcome": { "outcome": "selected", "optionId": option } } })
                    } else {
                        // Demido said it reads no files and runs no terminal for OpenCode: nothing else is asked of it.
                        json!({ "jsonrpc": "2.0", "id": asked, "error": { "code": -32601, "message": format!("Demido does not offer {what}.") } })
                    };
                    self.write(&answer).await?;
                }
                // Something it tells.
                (None, Some("session/update")) => {
                    for event in updated(&said["params"]["update"], seen) {
                        on(event);
                    }
                }
                _ => {}
            }
        }
    }
}

/// An error OpenCode answered with, for a person.
fn refused(e: &Value) -> Error {
    let words = e["message"].as_str().unwrap_or("it did not say why");
    let more = e["data"].as_str().or(e["data"]["message"].as_str()).map(|d| format!(" ({d})")).unwrap_or_default();
    if words.to_lowercase().contains("auth") {
        Error::Invalid(format!("OpenCode needs to be signed in for this model. Sign in in a terminal: opencode auth login. Demido never sees or keeps the login. (OpenCode said: {words}{more})"))
    } else {
        Error::Invalid(format!("OpenCode said: {words}{more}"))
    }
}

/// A tool's content, as OpenCode tells it: text, or the files it changed.
fn content_text(update: &Value) -> String {
    let mut parts = Vec::new();
    for c in update["content"].as_array().into_iter().flatten() {
        match c["type"].as_str() {
            Some("content") => {
                if let Some(text) = c["content"]["text"].as_str() {
                    parts.push(text.to_string());
                }
            }
            Some("diff") => parts.push(format!("Changed {}", c["path"].as_str().unwrap_or("a file"))),
            _ => {}
        }
    }
    if parts.is_empty()
        && let Some(raw) = update.get("rawOutput").filter(|r| !r.is_null())
    {
        parts.push(raw.as_str().map(str::to_string).unwrap_or_else(|| raw.to_string()));
    }
    parts.join("\n")
}

/// What one `session/update` says.
fn updated(update: &Value, seen: &mut Seen) -> Vec<Event> {
    let text = |u: &Value| u["content"]["text"].as_str().filter(|t| !t.is_empty()).map(str::to_string);
    let mut out = Vec::new();
    match update["sessionUpdate"].as_str().unwrap_or_default() {
        "agent_message_chunk" => out.extend(text(update).map(Event::Text)),
        "agent_thought_chunk" => out.extend(text(update).map(Event::Thought)),
        "tool_call" => {
            let id = update["toolCallId"].as_str().unwrap_or_default().to_string();
            // Its name (`read`), else its title; the title of a child session's tool says which child it is.
            let name = update["name"].as_str().filter(|_| update["_meta"]["opencode/child-session"].is_null()).or(update["title"].as_str()).or(update["kind"].as_str()).unwrap_or("a tool").to_string();
            out.push(Event::Tool { id: id.clone(), name, input: if update["rawInput"].is_null() { json!({}) } else { update["rawInput"].clone() } });
            if let Some(status @ ("completed" | "failed")) = update["status"].as_str() {
                out.push(Event::ToolDone { id, result: content_text(update), failed: status == "failed" });
            }
        }
        "tool_call_update" => {
            // What the tool was used on comes once OpenCode knows it, after the call began.
            if let Some(input) = update.get("rawInput").filter(|i| i.as_object().is_some_and(|o| !o.is_empty())) {
                out.push(Event::ToolInput { id: update["toolCallId"].as_str().unwrap_or_default().into(), input: input.clone() });
            }
            if let Some(status @ ("completed" | "failed")) = update["status"].as_str() {
                out.push(Event::ToolDone { id: update["toolCallId"].as_str().unwrap_or_default().into(), result: content_text(update), failed: status == "failed" });
            }
        }
        "usage_update" => {
            seen.cost = update["cost"]["amount"].as_f64().or(seen.cost);
            seen.used = update["used"].as_u64().or(seen.used);
        }
        "session_info_update" => {
            if let Some(retry) = update["_meta"]["opencode/retry"].as_object() {
                out.push(Event::Retrying(retry.get("error").and_then(|e| e["message"].as_str()).unwrap_or("a request failed").to_string()));
            }
        }
        _ => {}
    }
    out
}

fn no_events(_: Event) {}

fn approve_nothing<'a>(_: Approval) -> Pin<Box<dyn Future<Output = Choice> + Send + 'a>> {
    Box::pin(async { Choice::Reject })
}

async fn initialize(rpc: &mut Rpc) -> Result<Value> {
    let params = json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false }, "clientInfo": { "name": "Demido Studio", "version": crate::VERSION } });
    let said = rpc.call("initialize", params, None, &mut no_events, &approve_nothing, &mut Seen::default()).await?;
    if said["protocolVersion"].as_u64() != Some(1) {
        return Err(Error::Invalid(format!("OpenCode speaks ACP version {}, and Demido speaks version 1.", said["protocolVersion"])));
    }
    Ok(said)
}

/// The pictures given with the person's message, as ACP's image blocks when OpenCode says it takes them
/// (`promptCapabilities.image`; research note 51); else a word that they were given and could not be passed on.
fn picture_blocks(pictures: &[super::Picture], takes_images: bool) -> Vec<Value> {
    use base64::Engine;
    if pictures.is_empty() {
        return Vec::new();
    }
    if !takes_images {
        let n = pictures.len();
        return vec![
            json!({ "type": "text", "text": format!("(The person gave {} with this message, which could not be passed to you: this OpenCode takes no pictures.)", if n == 1 { "a picture".to_string() } else { format!("{n} pictures") }) }),
        ];
    }
    pictures.iter().map(|(mime, bytes)| json!({ "type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes) })).collect()
}

/// The levels of thinking OpenCode offers for a session's model now (its `effort`, of the category `thought_level`;
/// OpenCode 2.5.1), and the one it is at. `default` is OpenCode's own for the model, and is Demido's "off".
fn efforts(said: &Value) -> Option<(Vec<String>, String)> {
    let effort = said["configOptions"].as_array()?.iter().find(|o| o["category"] == "thought_level" || o["id"] == "effort")?;
    let levels = effort["options"].as_array()?.iter().filter_map(|o| o["value"].as_str()).filter(|v| *v != "default").map(str::to_string).collect();
    Some((levels, effort["currentValue"].as_str().unwrap_or("default").to_string()))
}

/// The model options of a session, as OpenCode lists them: value and name.
fn model_options(session: &Value) -> Vec<(String, String)> {
    session["configOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["category"] == "model" || o["id"] == "model")
        .flat_map(|o| o["options"].as_array().cloned().unwrap_or_default())
        .filter_map(|m| Some((m["value"].as_str()?.to_string(), m["name"].as_str().unwrap_or_default().to_string())))
        .collect()
}

/// Runs one turn in a session of OpenCode's. `told_first` goes with the first message of a new session, as
/// context for the model only. The turn's `cost_usd` is the session's whole cost so far, as OpenCode says it.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    started: Started,
    cwd: &Path,
    model: &str,
    resume: Option<&str>,
    told_first: Option<&str>,
    tools_at: Option<&str>,
    effort: Option<&str>,
    prompt: &str,
    pictures: &[super::Picture],
    stop: &AtomicBool,
    on: &mut (dyn FnMut(Event) + Send),
    approve: &Approver<'_>,
) -> Result<Turn> {
    let mut rpc = Rpc::with(started);
    let mut seen = Seen::default();
    // Until the prompt is sent there is nothing for OpenCode to cancel: a stop ends OpenCode itself.
    let opening = unless_stopped(stop, open(&mut rpc, cwd, model, resume, tools_at, effort, on, approve, &mut seen)).await;
    let Some(Opened { session, new, takes_images }) = opening.transpose()? else {
        return Ok(Turn { stopped: true, ..Turn::default() });
    };
    // The session it was to go on in is gone. Whoever called has to say the conversation from its beginning.
    if new && resume.is_some() {
        return Ok(Turn { gone: true, ..Turn::default() });
    }
    // What is said of the tokens from here on is of this turn.
    seen.used = None;
    let mut blocks = Vec::new();
    if new && let Some(first) = told_first {
        blocks.push(json!({ "type": "text", "text": first, "annotations": { "audience": ["assistant"] } }));
    }
    blocks.push(json!({ "type": "text", "text": prompt }));
    blocks.extend(picture_blocks(pictures, takes_images));
    let answered = rpc.call("session/prompt", json!({ "sessionId": session, "prompt": blocks }), Some((stop, &session)), on, approve, &mut seen).await;
    let answered = match answered {
        Ok(answered) => answered,
        Err(e) => {
            // How a turn that ends so went is not said: of its tokens only what its last request read and wrote is known,
            // which is less than it used, and never more.
            let turn = Turn { cost_usd: seen.cost, tokens: prices::Tokens { input: seen.used.unwrap_or(0), ..Default::default() }, session: Some(session), ..Turn::default() };
            // It did not end the turn it was asked to end, or ended itself: the answer is over all the same, with what had
            // come of it. The process ends with `rpc`; the next message starts another, which takes the session up again.
            if stop.load(Ordering::Relaxed) {
                tracing::info!("{e}");
                return Ok(Turn { stopped: true, ..turn });
            }
            return Ok(Turn { error: Some(e.to_string()), broke_off: true, ..turn });
        }
    };
    let _ = rpc.stdin.shutdown().await;
    let usage = &answered["usage"];
    let reason = answered["stopReason"].as_str().unwrap_or("end_turn");
    Ok(Turn {
        result: None,
        cost_usd: seen.cost,
        tokens: prices::Tokens {
            input: usage["inputTokens"].as_u64().unwrap_or(0),
            cached: usage["cachedReadTokens"].as_u64().unwrap_or(0),
            cache_written: 0,
            output: usage["outputTokens"].as_u64().unwrap_or(0),
        },
        session: Some(session),
        error: match reason {
            "refusal" => Some("The model declined to answer this.".into()),
            "max_tokens" => Some("The model ran out of room before it finished.".into()),
            _ => None,
        },
        stopped: reason == "cancelled",
        ..Turn::default()
    })
}

/// A session of OpenCode's, ready for a message.
struct Opened {
    session: String,
    /// It was made now, and has not been told how Demido wants it to answer.
    new: bool,
    /// It takes pictures.
    takes_images: bool,
}

/// Makes or takes up the session, with the model and its level of thinking.
#[allow(clippy::too_many_arguments)]
async fn open(
    rpc: &mut Rpc,
    cwd: &Path,
    model: &str,
    resume: Option<&str>,
    tools_at: Option<&str>,
    effort: Option<&str>,
    on: &mut (dyn FnMut(Event) + Send),
    approve: &Approver<'_>,
    seen: &mut Seen,
) -> Result<Opened> {
    let said = initialize(rpc).await?;
    let takes_images = said["agentCapabilities"]["promptCapabilities"]["image"] == true;
    let place = cwd.to_string_lossy().to_string();
    // Demido's own tools (DECISIONS U40), as an MCP server over HTTP, where OpenCode says it takes one.
    let servers = match tools_at {
        Some(url) if said["agentCapabilities"]["mcpCapabilities"]["http"] == true => json!([{ "type": "http", "name": "demido", "url": url, "headers": [] }]),
        _ => json!([]),
    };
    let mut opened = None;
    if let Some(id) = resume {
        // One that is gone is begun again.
        if let Ok(said) = rpc.call("session/resume", json!({ "sessionId": id, "cwd": place, "mcpServers": servers }), None, on, approve, seen).await {
            opened = Some((id.to_string(), said, false));
        }
    }
    let (session, said, new) = match opened {
        Some(open) => open,
        None => {
            let said = rpc.call("session/new", json!({ "cwd": place, "mcpServers": servers }), None, on, approve, seen).await?;
            let id = said["sessionId"].as_str().ok_or_else(|| Error::Other("OpenCode made a session without a name.".into()))?.to_string();
            (id, said, true)
        }
    };
    let options = model_options(&said);
    if !options.iter().any(|(value, _)| value == model) {
        return Err(Error::Invalid(format!("OpenCode does not offer {model} in this folder (any more). Choose another on the Providers screen. Free models come and go.")));
    }
    let current =
        said["configOptions"].as_array().into_iter().flatten().find(|o| o["category"] == "model" || o["id"] == "model").and_then(|o| o["currentValue"].as_str()).unwrap_or_default().to_string();
    let mut now = said.clone();
    if current != model {
        now = rpc.call("session/set_config_option", json!({ "sessionId": session, "configId": "model", "value": model }), None, on, approve, seen).await?;
    }
    // The session's level of thinking, as OpenCode's effort for this model (DECISIONS U45): "off" is its own default.
    if let Some((levels, at)) = efforts(&now) {
        let wanted = effort.filter(|e| levels.iter().any(|l| l == e)).unwrap_or("default");
        if wanted != at {
            rpc.call("session/set_config_option", json!({ "sessionId": session, "configId": "effort", "value": wanted }), None, on, approve, seen).await?;
        }
    }
    Ok(Opened { session, new, takes_images })
}

/// The models OpenCode offers in a folder, with the levels of thinking of each: a session is made to read them, each
/// model chosen in it in turn (OpenCode says a model's levels once it is the session's), and the session deleted.
pub(super) async fn models(started: Started, cwd: &Path) -> Result<Vec<(String, String, Vec<String>)>> {
    let mut rpc = Rpc::with(started);
    let mut seen = Seen::default();
    initialize(&mut rpc).await?;
    let said = rpc.call("session/new", json!({ "cwd": cwd.to_string_lossy(), "mcpServers": [] }), None, &mut no_events, &approve_nothing, &mut seen).await?;
    let options = model_options(&said);
    let mut listed = Vec::with_capacity(options.len());
    if let Some(id) = said["sessionId"].as_str() {
        let current =
            said["configOptions"].as_array().into_iter().flatten().find(|o| o["category"] == "model" || o["id"] == "model").and_then(|o| o["currentValue"].as_str()).unwrap_or_default().to_string();
        for (value, name) in options {
            let now = if value == current {
                Some(said.clone())
            } else {
                rpc.call("session/set_config_option", json!({ "sessionId": id, "configId": "model", "value": value }), None, &mut no_events, &approve_nothing, &mut seen).await.ok()
            };
            let levels = now.as_ref().and_then(efforts).map(|(levels, _)| levels).unwrap_or_default();
            listed.push((value, name, levels));
        }
        let _ = rpc.call("session/delete", json!({ "sessionId": id }), None, &mut no_events, &approve_nothing, &mut seen).await;
    }
    let _ = rpc.stdin.shutdown().await;
    Ok(listed)
}

#[cfg(test)]
pub(super) fn read_update(update: &Value) -> (Vec<Event>, Option<f64>) {
    let mut seen = Seen::default();
    (updated(update, &mut seen), seen.cost)
}
