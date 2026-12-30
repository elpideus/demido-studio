//! Claude Code, run as `claude -p` with its stream of JSON lines both ways (code.claude.com/docs: headless,
//! cli-reference, agent-sdk/typescript; read on 2026-11-21, research note 18).
//!
//! What Demido passes, and why:
//!
//! - `-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages`: the
//!   person's message goes in as one line; what Claude Code does comes out line by line, its words as they
//!   are written.
//! - `--session-id` the first time, `--resume` after: one Claude Code session for one Demido session.
//! - `--setting-sources user --strict-mcp-config`: a folder's own `.claude/settings.json` (its hooks) and
//!   `.mcp.json` (its servers) are not loaded. Without these a `-p` run would run them with no question, even
//!   in a folder never trusted before. The person's own settings in `~/.claude` are kept.
//! - `--permission-mode` from the session's level, and `--permission-prompt-tool` pointing at Demido's own
//!   tool (served by the Demido server for this turn only), so that what Claude Code would ask, the person
//!   is asked in Demido's window. Without the server, `--permission-prompts none`: nothing can ask, and
//!   Claude Code is told so. Where the tool is stands in a file (`Asks`), not on the command line.
//! - `--append-system-prompt` with Demido's way of answering (chat::INSTRUCTIONS). Claude Code's own prompt
//!   stays as it is.
//!
//! Its login is never touched, and no way of signing in is taken away: what Claude Code is signed in with,
//! it uses. Its own report of that (`apiKeySource`) is shown, so a key in the environment that bills per
//! token is not missed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::{ENDS_WITHIN, Event, Said, Started, Turn};
use crate::providers::prices;
use crate::stopping::{stopped, unless_stopped};
use crate::{Error, Result};

/// How long Claude Code may wait for the person's yes, in milliseconds. Its own default for a tool on a
/// server like Demido's is a minute; a person may take longer.
const A_YES_MAY_TAKE_MS: u64 = 3_600_000;

/// What a turn is run with.
pub(crate) struct Options<'a> {
    /// `default`, `opus`, `sonnet`, `haiku`, `fable`, or a full name.
    pub model: &'a str,
    /// `low` … `max`, or `None` for Claude Code's own default.
    pub effort: Option<&'a str>,
    /// `manual`, `acceptEdits`, `auto` or `bypassPermissions`.
    pub mode: &'a str,
    /// The Claude Code session to go on in, or the id a new one is to have.
    pub session: &'a str,
    pub resume: bool,
    /// The file that says where Demido's approval tool is for this turn (`Asks`). `None`: nobody can be asked.
    pub asks: Option<&'a Path>,
    /// Added to Claude Code's own instructions.
    pub append: &'a str,
}

/// Where Claude Code asks during one turn: a file of servers that only this user can read. Every user of a computer can
/// read what stands on a command line, and this address is all it takes to ask, and to use Demido's tools, in the turn's
/// name. It goes with the turn.
pub(crate) struct Asks(PathBuf);

impl Asks {
    pub fn at(folder: &Path, url: &str) -> Result<Self> {
        std::fs::create_dir_all(folder)?;
        // Its name is on the command line: it says nothing.
        let file = folder.join(format!("{}.json", uuid::Uuid::new_v4().simple()));
        crate::files::write_private(&file, json!({ "mcpServers": { "demido": { "type": "http", "url": url } } }).to_string())?;
        Ok(Self(file))
    }

    pub fn file(&self) -> &Path {
        &self.0
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(super) fn args(o: &Options) -> Vec<String> {
    let mut a: Vec<String> = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"].iter().map(|s| s.to_string()).collect();
    a.extend([if o.resume { "--resume" } else { "--session-id" }.to_string(), o.session.to_string()]);
    if o.model != "default" {
        a.extend(["--model".into(), o.model.into()]);
    }
    if let Some(effort) = o.effort {
        a.extend(["--effort".into(), effort.into()]);
    }
    a.extend(["--permission-mode".into(), o.mode.into(), "--setting-sources".into(), "user".into(), "--strict-mcp-config".into()]);
    match o.asks {
        Some(file) => a.extend(["--mcp-config".into(), file.display().to_string(), "--permission-prompt-tool".into(), "mcp__demido__approve".into()]),
        None => a.extend(["--permission-prompts".into(), "none".into()]),
    }
    a.extend(["--append-system-prompt".into(), o.append.into()]);
    a
}

pub(super) fn env() -> Vec<(&'static str, String)> {
    vec![("MCP_TOOL_TIMEOUT", A_YES_MAY_TAKE_MS.to_string()), ("CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT", A_YES_MAY_TAKE_MS.to_string())]
}

/// A tool's result as Claude Code gives it: a string, or blocks of text.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// What one line of Claude Code's stream says. `done` is set at its `result`.
pub(super) fn read_line(said: &Value, text_so_far: &mut String, done: &mut Option<Turn>) -> Vec<Event> {
    let main = said["parent_tool_use_id"].is_null();
    let mut out = Vec::new();
    match (said["type"].as_str().unwrap_or_default(), said["subtype"].as_str()) {
        ("system", Some("init")) => out.push(Event::Started { model: said["model"].as_str().map(str::to_string), billing: said["apiKeySource"].as_str().map(str::to_string) }),
        ("system", Some("permission_denied")) => out.push(Event::Denied { id: said["tool_use_id"].as_str().unwrap_or_default().into(), why: said["message"].as_str().unwrap_or("not allowed").into() }),
        ("system", Some("api_retry")) => out.push(Event::Retrying(said["error"].as_str().unwrap_or("a request failed").into())),
        ("stream_event", _) if main => {
            let event = &said["event"];
            match event["type"].as_str() {
                // A new message after one that said something: a blank line between them.
                Some("message_start") if !text_so_far.trim().is_empty() && !text_so_far.ends_with("\n\n") => {
                    text_so_far.push_str("\n\n");
                    out.push(Event::Text("\n\n".into()));
                }
                Some("content_block_delta") => match event["delta"]["type"].as_str() {
                    Some("text_delta") => {
                        if let Some(text) = event["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                            text_so_far.push_str(text);
                            out.push(Event::Text(text.into()));
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(text) = event["delta"]["thinking"].as_str().filter(|t| !t.is_empty()) {
                            out.push(Event::Thought(text.into()));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        ("assistant", _) => {
            for block in said["message"]["content"].as_array().into_iter().flatten() {
                if block["type"] == "tool_use" {
                    out.push(Event::Tool { id: block["id"].as_str().unwrap_or_default().into(), name: block["name"].as_str().unwrap_or("?").into(), input: block["input"].clone() });
                }
            }
        }
        ("user", _) => {
            for block in said["message"]["content"].as_array().into_iter().flatten() {
                if block["type"] == "tool_result" {
                    out.push(Event::ToolDone { id: block["tool_use_id"].as_str().unwrap_or_default().into(), result: result_text(&block["content"]), failed: block["is_error"] == true });
                }
            }
        }
        ("rate_limit_event", _) => {
            let info = &said["rate_limit_info"];
            out.push(Event::Limit { status: info["status"].as_str().unwrap_or("allowed").into(), resets_at: info["resetsAt"].as_i64(), used: info["utilization"].as_f64() });
        }
        ("result", subtype) => {
            let u = &said["usage"];
            let failed = said["is_error"] == true || subtype.is_some_and(|s| s != "success");
            // One that failed before it began says why in a list of its own.
            let told = || said["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
            let words = said["result"].as_str().map(str::to_string).or_else(|| Some(told()).filter(|_| failed));
            *done = Some(Turn {
                result: words.clone(),
                cost_usd: said["total_cost_usd"].as_f64(),
                tokens: prices::Tokens {
                    input: u["input_tokens"].as_u64().unwrap_or(0),
                    cached: u["cache_read_input_tokens"].as_u64().unwrap_or(0),
                    cache_written: u["cache_creation_input_tokens"].as_u64().unwrap_or(0),
                    output: u["output_tokens"].as_u64().unwrap_or(0),
                },
                session: said["session_id"].as_str().map(str::to_string),
                error: failed.then(|| words.filter(|w| !w.trim().is_empty()).unwrap_or_else(|| format!("Claude Code ended the turn with {}.", subtype.unwrap_or("an error")))),
                // Claude Code 2.1.358, asked for a session that is not in its profile (it throws old ones away itself).
                gone: said["startup_failure_reason"] == "resume_target_not_found",
                ..Turn::default()
            });
        }
        _ => {}
    }
    out
}

/// What a turn used until now, heard message by message on the way: what is known of one that never says how it ended.
#[derive(Default)]
pub(super) struct SoFar {
    /// Each of the model's messages, by its name: the model, and its tokens.
    messages: HashMap<String, (String, prices::Tokens)>,
    /// The message being written now, by who writes it (a subagent is known by the tool that began it).
    writing: HashMap<String, String>,
    /// The session, once something was said in it: until then there may be none to go on in.
    session: Option<String>,
}

impl SoFar {
    pub(super) fn hear(&mut self, said: &Value) {
        let who = said["parent_tool_use_id"].as_str().unwrap_or_default();
        let (id, model, usage) = match said["type"].as_str() {
            Some("assistant") => (said["message"]["id"].as_str().map(str::to_string), &said["message"]["model"], &said["message"]["usage"]),
            Some("stream_event") => {
                let event = &said["event"];
                match event["type"].as_str() {
                    Some("message_start") => {
                        let id = event["message"]["id"].as_str().map(str::to_string);
                        if let Some(id) = &id {
                            self.writing.insert(who.into(), id.clone());
                        }
                        (id, &event["message"]["model"], &event["message"]["usage"])
                    }
                    Some("message_delta") => (self.writing.get(who).cloned(), &Value::Null, &event["usage"]),
                    _ => (None, &Value::Null, &Value::Null),
                }
            }
            _ => return,
        };
        self.session = said["session_id"].as_str().map(str::to_string).or(self.session.take());
        let Some(id) = id else { return };
        let (known, t) = self.messages.entry(id).or_default();
        if let Some(model) = model.as_str() {
            *known = model.into();
        }
        // Said again with every part of the message, and each time for the whole of it.
        for (of, name) in [(&mut t.input, "input_tokens"), (&mut t.cached, "cache_read_input_tokens"), (&mut t.cache_written, "cache_creation_input_tokens"), (&mut t.output, "output_tokens")] {
            *of = (*of).max(usage[name].as_u64().unwrap_or(0));
        }
    }

    pub(super) fn tokens(&self) -> prices::Tokens {
        self.messages.values().fold(prices::Tokens::default(), |all, (_, t)| prices::Tokens {
            input: all.input + t.input,
            cached: all.cached + t.cached,
            cache_written: all.cache_written + t.cache_written,
            output: all.output + t.output,
        })
    }

    /// At API prices, as Claude Code's own figure is.
    pub(super) fn cost(&self) -> Option<f64> {
        let of = |(model, t): &(String, prices::Tokens)| prices::of("anthropic", model).map(|(price, _)| prices::cost(&price, t, prices::ANTHROPIC_CACHE_WRITE));
        (!self.messages.is_empty()).then(|| self.messages.values().filter_map(of).sum())
    }

    /// The turn, as far as it is known.
    fn turn(self) -> Turn {
        Turn { tokens: self.tokens(), cost_usd: self.cost(), session: self.session, ..Turn::default() }
    }
}

/// Claude Code's words for "not signed in", for a person.
fn as_said(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("not logged in") || lower.contains("/login") || lower.contains("invalid api key") || lower.contains("authentication") {
        format!("Claude Code is not signed in, or its login has ended. Sign in in a terminal: run claude, then /login. Demido never sees or keeps the login. (Claude Code said: {})", error.trim())
    } else {
        format!("Claude Code said: {}", error.trim())
    }
}

/// The person's message as Claude Code is given it: its words, and with pictures, Anthropic's own blocks for them
/// after the words (research note 51: Claude Code passes them to the model as they are).
pub(super) fn message(prompt: &str, pictures: &[super::Picture]) -> Value {
    use base64::Engine;
    let content = if pictures.is_empty() {
        json!(prompt)
    } else {
        let mut blocks = vec![json!({ "type": "text", "text": prompt })];
        for (mime, bytes) in pictures {
            blocks.push(json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes) } }));
        }
        Value::Array(blocks)
    };
    json!({ "type": "user", "message": { "role": "user", "content": content }, "parent_tool_use_id": null })
}

/// Gives Claude Code the person's message and reads what it does until the turn ends.
pub(super) async fn run(mut started: Started, prompt: &str, pictures: &[super::Picture], stop: &AtomicBool, on: &mut (dyn FnMut(Event) + Send)) -> Result<Turn> {
    let message = message(prompt, pictures);
    let written = async {
        started.stdin.write_all(format!("{message}\n").as_bytes()).await?;
        started.stdin.flush().await
    };
    match unless_stopped(stop, written).await {
        Some(written) => written.map_err(|e| Error::Other(format!("Claude Code could not be given the message: {e}")))?,
        // It had not begun: it ends with `started`.
        None => return Ok(Turn { stopped: true, ..Turn::default() }),
    }
    let mut out = Said::by(started.stdout);
    let (mut text, mut done, mut so_far) = (String::new(), None, SoFar::default());
    // When it was asked to stop, and whether it was sent SIGINT since.
    let (mut asked_to_stop, mut signalled): (Option<tokio::time::Instant>, bool) = (None, false);
    loop {
        let line = match asked_to_stop {
            None => {
                let next = tokio::select! {
                    line = out.line() => Some(line),
                    _ = stopped(stop) => None,
                };
                match next {
                    Some(line) => line,
                    None => {
                        // Asked to stop: as Anthropic's own Agent SDK asks it, on every system (DECISIONS U44). Claude
                        // Code ends the turn cleanly and still says how it ended.
                        asked_to_stop = Some(tokio::time::Instant::now());
                        let interrupt = json!({ "type": "control_request", "request_id": format!("demido-stop-{}", uuid::Uuid::new_v4()), "request": { "subtype": "interrupt" } });
                        let asked = async {
                            started.stdin.write_all(format!("{interrupt}\n").as_bytes()).await?;
                            started.stdin.flush().await
                        };
                        if !tokio::time::timeout(ENDS_WITHIN, asked).await.is_ok_and(|asked| asked.is_ok()) {
                            (started.interrupt)();
                            signalled = true;
                        }
                        continue;
                    }
                }
            }
            Some(since) => match tokio::time::timeout_at(since + if signalled { 2 * ENDS_WITHIN } else { ENDS_WITHIN }, out.line()).await {
                Ok(line) => line,
                // One that does not end the turn within a while is sent SIGINT, where there is such a thing, and one
                // that does not end at that either is ended: its process goes with `started`.
                Err(_) if !signalled => {
                    (started.interrupt)();
                    signalled = true;
                    continue;
                }
                Err(_) => break,
            },
        };
        let Some(line) = line else { break };
        let Ok(said) = serde_json::from_str::<Value>(&line) else { continue };
        so_far.hear(&said);
        for event in read_line(&said, &mut text, &mut done) {
            on(event);
        }
        if done.is_some() {
            break;
        }
    }
    // The turn is over: with its input closed, Claude Code ends.
    let _ = started.stdin.shutdown().await;
    match done {
        Some(mut turn) => {
            turn.stopped = asked_to_stop.is_some();
            if turn.stopped {
                turn.error = None;
            }
            if let Some(e) = turn.error.take() {
                turn.error = Some(as_said(&e));
            }
            Ok(turn)
        }
        None if asked_to_stop.is_some() => Ok(Turn { stopped: true, ..so_far.turn() }),
        None => {
            let said = started.stderr.lock().unwrap_or_else(|e| e.into_inner()).trim().to_string();
            let why = if said.is_empty() { "Claude Code ended without saying how the turn went.".into() } else { as_said(&said) };
            Ok(Turn { error: Some(why), broke_off: true, ..so_far.turn() })
        }
    }
}
