//! Asking a model on a server of the person's own, and hearing its answer.
//!
//! All of them take OpenAI's way of asking. What differs is how thinking is set, where the thought stands in the answer
//! (`reasoning`, `reasoning_content`, or `<think>` in the text itself), and what each says when something is wrong.
//! Tools are asked for as of every other model, in Demido's own form (DECISIONS L7, L15): no server and no model needs
//! to know of them. One that asks for a tool its own way all the same is understood.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::looking::words_of;
use super::{Own, OwnKind, OwnState, Row, parts};
use crate::engine::{Answer, Piece};
use crate::providers::openai::tokens_in;
use crate::providers::{BROKE_OFF, Failed, Heard, Plainer, RemoteModel, TRIES_AGAIN_AFTER, Think, WAITS_AT_MOST, a_picture, change_each_text, each_text, ended_well, read_events, wait_in};
use crate::stopping::unless_stopped;
use crate::{Error, Result};

/// How long a server that is still loading its model is waited for. As long as Demido's own runtime is.
const LOADS_WITHIN: Duration = Duration::from_secs(15 * 60);

/// The waits between tries. Shorter in a test.
pub(super) struct Waits {
    /// Before each new try at a server that is too busy.
    pub busy: [Duration; 3],
    /// Between two looks at one that is loading its model.
    pub loading: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self { busy: TRIES_AGAIN_AFTER, loading: Duration::from_secs(3) }
    }
}

/// A question on its way to a server.
struct Asked<'a> {
    row: &'a Row,
    /// The model's name at the server.
    name: &'a str,
    model: &'a str,
    key: Option<&'a str>,
    request: Value,
}

/// How long an answer took, from its first word.
#[derive(Default)]
struct Timed {
    began: Option<Instant>,
}

impl Own {
    /// Asks a model, and passes its answer on piece by piece. `body` is the request as Demido's own runtime takes it.
    pub(in crate::providers) async fn answer(self: &Arc<Self>, model: &str, mut body: Value, stop: &AtomicBool, heard: &mut (dyn FnMut(Piece) + Send)) -> Result<Answer> {
        let facts = self.ready(model)?;
        let (server, name) = parts(model).expect("ready checked it");
        let row = self.row(server)?;
        // One that was found to be out on the internet is looked at again first: its name may lead home by now.
        if self.look_of(server).state == OwnState::Moved {
            let now = self.look(server).await?;
            if now.state == OwnState::Moved {
                return Err(Error::Invalid(format!("\"{}\": {}", row.name, now.problem.unwrap_or_default())));
            }
        }
        let key = self.key(server).await?;
        // A key Demido keeps goes to no model, not even here.
        change_each_text(&mut body["messages"], &|text| self.vault.hide_in(text));
        let think = Think::of(&body);
        let mut plain = self.plain.lock().unwrap_or_else(|e| e.into_inner()).get(model).copied().unwrap_or_default();
        let mut waits = self.waits.busy.iter();
        let started = Instant::now();
        let mut timed = Timed::default();
        let said = loop {
            let request = request(row.kind, &facts, name, &body, &think, plain);
            let (sets_thinking, sets_shape) = (request.get("reasoning_effort").is_some() || request.get("chat_template_kwargs").is_some(), request.get("response_format").is_some());
            let asked = Asked { row: &row, name, model, key: key.as_deref(), request };
            let mut said = Heard::default();
            match self.ask(&asked, stop, heard, &mut said, &mut timed).await {
                Ok(()) => break said,
                // It did not take the question as it was: without the way of thinking first, then without the shape of the
                // reply, which the words of the question ask for too. It costs nothing to try.
                Err(Failed::Shape(why)) if sets_thinking => {
                    tracing::info!("{model} is asked again without a way of thinking: {why}");
                    plain.plain_thinking = true;
                }
                Err(Failed::Shape(why)) if sets_shape => {
                    tracing::info!("{model} is asked again without the shape of the reply: {why}");
                    plain.no_shape = true;
                }
                Err(Failed::Busy { after, why }) => {
                    let Some(wait) = waits.next().map(|own| after.unwrap_or(*own)).filter(|wait| *wait <= WAITS_AT_MOST) else { return Err(why) };
                    heard(Piece::Busy(&format!("\"{}\" is too busy right now. Demido asks again in {} s.", row.name, wait.as_secs().max(1))));
                    if unless_stopped(stop, tokio::time::sleep(wait)).await.is_none() {
                        return Ok(Answer { stopped: true, ..Answer::default() });
                    }
                }
                Err(failed) => return Err(failed.told(|why| Error::Invalid(format!("\"{}\" did not take the question: {why}", row.name)))),
            }
        };
        if plain != Plainer::default() {
            self.plain.lock().unwrap_or_else(|e| e.into_inner()).insert(model.to_string(), plain);
        }
        if !said.stopped {
            let look = self.look_of(server);
            if look.state != OwnState::Ready {
                self.note(server, OwnState::Ready, None);
                self.events.tell("provider.own.looked", Some(server), json!({ "state": OwnState::Ready }));
            }
            // Loaded now, it says what it was given room for.
            if facts.unknown.iter().any(|u| u == "context") || look.at.is_none_or(|at| at.elapsed() >= super::LIST_IS_NEW_FOR) {
                self.look_later(server);
            }
        }
        let ran_out = said.ended.as_deref() == Some("length");
        if ran_out && said.content.trim().is_empty() {
            return Err(Error::Other("The model used all the room it was given on thinking, and wrote no answer. Ask again with thinking lower, or give the model more room at its server.".into()));
        }
        let (t, writing) = (said.tokens, timed.began.map(|b| b.elapsed().as_secs_f64()).unwrap_or_default());
        let per_second = if writing > 0.05 { t.output as f64 / writing } else { 0.0 };
        let timings = crate::sessions::Timings { reused: t.cached, read: t.input, written: t.output, per_second, took_ms: started.elapsed().as_millis() as u64, ..Default::default() };
        Ok(Answer { content: said.content, thought: said.thought, timings, stopped: said.stopped, ran_out, ..Answer::default() })
    }

    /// Whether a model's server answers now, for work that can as well be done later. `Err`: why not, in words.
    pub async fn answers(self: &Arc<Self>, model: &str) -> std::result::Result<(), String> {
        let Some((server, _)) = parts(model) else { return Ok(()) };
        match self.look(server).await {
            Ok(now) if now.state == OwnState::Ready => Ok(()),
            Ok(now) => Err(now.problem.unwrap_or_else(|| format!("\"{}\" does not answer.", now.name))),
            Err(e) => Err(e.to_string()),
        }
    }

    async fn ask(&self, asked: &Asked<'_>, stop: &AtomicBool, heard: &mut (dyn FnMut(Piece) + Send), out: &mut Heard, timed: &mut Timed) -> std::result::Result<(), Failed> {
        let row = asked.row;
        let since = Instant::now();
        let res = loop {
            let mut request = self.net.http(row.place).post(format!("{}/chat/completions", row.address)).json(&asked.request);
            if let Some(key) = asked.key {
                request = request.bearer_auth(key);
            }
            let Some(sent) = unless_stopped(stop, request.send()).await else {
                out.stopped = true;
                return Ok(());
            };
            let res = sent.map_err(|e| Failed::Other(self.silent(row, &e)))?;
            let status = res.status();
            if status.is_success() {
                break res;
            }
            let after = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(wait_in);
            let text = res.bytes().await.unwrap_or_default();
            let said: Value = serde_json::from_slice(&text).unwrap_or(Value::Null);
            let words = words_of(&said, status, asked.key);
            // llama.cpp's server answers while its model is still loading, and says so.
            if status.as_u16() == 503 && words.to_lowercase().contains("loading") && since.elapsed() < LOADS_WITHIN {
                heard(Piece::Busy(&format!("\"{}\" is still loading its model. Demido waits for it.", row.name)));
                if unless_stopped(stop, tokio::time::sleep(self.waits.loading)).await.is_none() {
                    out.stopped = true;
                    return Ok(());
                }
                continue;
            }
            return Err(self.refused(asked, status.as_u16(), &said, words, after));
        };
        heard(Piece::Begun);
        let (mut told, mut calls) = (Parted::default(), Calls::default());
        let over = read_events(res, stop, |said| {
            if let Some(error) = said.get("error").filter(|e| !e.is_null()) {
                let code = error["code"].as_u64().unwrap_or(500) as u16;
                let words = words_of(said, reqwest::StatusCode::INTERNAL_SERVER_ERROR, asked.key);
                return Err(match self.refused(asked, code, said, words, None) {
                    // What had begun is not asked again.
                    Failed::Shape(why) | Failed::Busy { why: Error::Invalid(why) | Error::Net(why), .. } => Failed::Other(Error::Net(format!("\"{}\" stopped the answer: {why}", row.name))),
                    other => other,
                });
            }
            let (choice, mut each) = (&said["choices"][0], |bit: Bit| {
                timed.began.get_or_insert_with(Instant::now);
                bit.goes_to(out, heard);
            });
            let delta = &choice["delta"];
            // vLLM and Ollama call a thought `reasoning`, llama.cpp `reasoning_content`, LM Studio either.
            if let Some(thought) = delta["reasoning"].as_str().or(delta["reasoning_content"].as_str()).filter(|t| !t.is_empty()) {
                told.came_apart();
                each(Bit::Thought(thought));
            }
            if let Some(text) = delta["content"].as_str() {
                told.take(text, &mut each);
            }
            calls.take(&delta["tool_calls"]);
            if let Some(reason) = choice["finish_reason"].as_str() {
                out.ended = Some(reason.to_string());
            }
            if let Some(tokens) = tokens_in(&said["usage"]) {
                out.tokens = tokens;
            }
            Ok(())
        })
        .await;
        told.rest(&mut |bit| bit.goes_to(out, heard));
        out.thought.truncate(out.thought.trim_end().len());
        // A tool asked for the model's own way, though none was offered that way: said as Demido asks for tools.
        if out.content.trim().is_empty()
            && let Some(call) = calls.first()
        {
            Bit::Text(&call).goes_to(out, heard);
        }
        over.and_then(|over| ended_well(over, out)).map_err(|failed| match failed {
            Failed::Other(Error::Net(why)) if why == BROKE_OFF => {
                Failed::Other(Error::Net(format!("The connection to \"{}\" was lost in the middle of the answer. If its server is still running, ask again.", row.name)))
            }
            other => other,
        })
    }

    /// Nothing answered. Kept as the server's state, so that the window shows it.
    fn silent(&self, row: &Row, e: &reqwest::Error) -> Error {
        let miss = super::looking::Miss::Silent(if e.is_timeout() && !e.is_connect() { "it said nothing for half an hour".into() } else { crate::runtime::root_cause(e) });
        let (state, why) = (miss.state(), miss.told(&row.address, row.place, row.kind, false).to_string());
        self.note(&row.id, state, Some(why.clone()));
        self.events.tell("provider.own.looked", Some(&row.id), json!({ "state": state }));
        Error::Net(format!("\"{}\": {why}", row.name))
    }

    /// Why a server said no, in words for the person, with what is learned of the model from it.
    fn refused(&self, asked: &Asked, status: u16, said: &Value, words: String, after: Option<Duration>) -> Failed {
        let (server, name, lower) = (&asked.row.name, asked.name, words.to_lowercase());
        let has = |any: &[&str]| any.iter().any(|w| lower.contains(w));
        // Too long a conversation, as each of them says it. What the model holds is often said with it.
        if said["error"]["type"] == "exceed_context_size_error"
            || has(&["context size", "context length", "context window", "context_length_exceeded", "context the overflows", "prompt is too long", "too many tokens"])
                && matches!(status, 400 | 413 | 422 | 500)
        {
            if let Some(holds) = said["error"]["n_ctx"].as_u64().or_else(|| holds_in(&lower)).filter(|n| *n >= 512) {
                self.learn(asked.model, |seen| seen.context = Some(holds));
            }
            return Failed::Other(Error::TooLong(format!(
                "The conversation is too long for the room {name} has on \"{server}\", even made shorter. Give the model more room there, or start a new session. ({words})"
            )));
        }
        let mut pictures = false;
        each_text(&asked.request["messages"], &mut |_, text| pictures |= a_picture(text));
        if pictures && status < 502 && has(&["image", "vision", "multimodal", "multi-modal", "mmproj"]) {
            self.learn(asked.model, |seen| seen.images = Some(false));
            return Failed::Other(Error::Invalid(format!(
                "{name} on \"{server}\" does not take pictures. Ask again: Demido has the picture described by a model that sees first, if there is one. ({words})"
            )));
        }
        let e = match status {
            401 | 403 => {
                let why = format!("\"{server}\" {}. Set it on the Providers screen. ({words})", if asked.key.is_some() { "did not accept the key" } else { "wants a key" });
                self.note(&asked.row.id, OwnState::Refused, Some(why.clone()));
                self.events.tell("provider.own.looked", Some(&asked.row.id), json!({ "state": OwnState::Refused }));
                Error::Invalid(why)
            }
            _ if has(&["no models loaded", "not loaded", "no model loaded", "is not loaded"]) => {
                Error::Invalid(format!("{name} is not loaded on \"{server}\". Load it there, and ask again. ({words})"))
            }
            404 => Error::Invalid(format!("\"{server}\" has no model called {name} any more. Choose another model, or put it there again. ({words})")),
            // Not enough memory for it, most often: asking again changes nothing.
            400 | 422 if has(&["memory", "failed to load", "crashed"]) => Error::Net(format!("\"{server}\" could not run {name}: {words}")),
            400 | 422 => return Failed::Shape(words),
            429 | 502..=504 => return Failed::Busy { after, why: Error::Net(format!("\"{server}\" is too busy, or not ready. Try again in a minute. ({words})")) },
            _ => Error::Net(format!("\"{server}\" could not answer: {words}")),
        };
        Failed::Other(e)
    }
}

/// The question as these servers take it.
fn request(kind: OwnKind, facts: &RemoteModel, name: &str, body: &Value, think: &Think, plain: Plainer) -> Value {
    let mut req = json!({ "model": name, "messages": body["messages"], "stream": true, "stream_options": { "include_usage": true } });
    if let Some(t) = body.get("temperature") {
        req["temperature"] = t.clone();
    }
    let not_known = facts.unknown.iter().any(|u| u == "thinking");
    let may_think = !facts.thinking.is_empty() || not_known;
    if let Some(most) = body["max_tokens"].as_u64() {
        // What a model thinks counts against what it may write: room for both, also where it is asked not to think. Not
        // every server passes that on, and here it costs nothing.
        req["max_tokens"] = json!(if may_think { most.max(2048) } else { most });
    }
    if !plain.no_shape
        && let Some(shape) = body["response_format"].get("schema")
    {
        req["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "reply", "strict": true, "schema": shape } });
    }
    if plain.plain_thinking || !may_think {
        return req;
    }
    let effort = match think {
        Think::Off if facts.always_thinks => facts.thinking.first().map(String::as_str),
        Think::Off => Some("none"),
        Think::Level(level) => Some(level.as_str()),
        // Ollama turns thinking on with any effort; the others have a word for on.
        Think::On if kind == OwnKind::Ollama => Some("medium"),
        Think::On => None,
    };
    // How the templates of most models are told, which llama.cpp, vLLM and LM Studio pass on to them.
    if kind != OwnKind::Ollama && !facts.always_thinks {
        req["chat_template_kwargs"] = json!({ "enable_thinking": *think != Think::Off });
    }
    // Older versions of vLLM take only its three levels; "none" is said above.
    if let Some(effort) = effort.filter(|e| !(kind == OwnKind::Vllm && *e == "none")) {
        req["reasoning_effort"] = json!(effort);
    }
    req
}

/// How many tokens a model holds, from a server's words about a conversation that was too long (in small letters).
fn holds_in(words: &str) -> Option<u64> {
    ["maximum context length is ", "context length of only ", "context length of ", "available context size (", "context size (", "context length (", "context length is "]
        .iter()
        .find_map(|before| words.split_once(before)?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
}

/// The tools a model asked for its own way, put together from their pieces.
#[derive(Default)]
struct Calls(Vec<(String, String)>);

impl Calls {
    fn take(&mut self, calls: &Value) {
        for call in calls.as_array().into_iter().flatten() {
            let at = call["index"].as_u64().unwrap_or(0) as usize;
            // One at a time is asked of a model: what comes after the first few is nonsense.
            if at > 8 {
                continue;
            }
            if self.0.len() <= at {
                self.0.resize_with(at + 1, Default::default);
            }
            let (name, args) = &mut self.0[at];
            name.push_str(call["function"]["name"].as_str().unwrap_or_default());
            args.push_str(call["function"]["arguments"].as_str().unwrap_or_default());
        }
    }

    /// The first, as Demido has a model ask for a tool.
    fn first(&self) -> Option<String> {
        let (name, args) = self.0.iter().find(|(name, _)| !name.is_empty())?;
        let args: Value = serde_json::from_str(args).unwrap_or_else(|_| json!({}));
        Some(json!({ "tool": name, "args": args }).to_string())
    }
}

/// A piece of an answer, once it is known what it is.
enum Bit<'a> {
    Text(&'a str),
    Thought(&'a str),
    /// All that was taken for the answer until now was the thought.
    WasThought,
}

impl Bit<'_> {
    fn goes_to(self, out: &mut Heard, heard: &mut (dyn FnMut(Piece) + Send)) {
        match self {
            Bit::Text("") | Bit::Thought("") => {}
            Bit::Text(text) => {
                out.content.push_str(text);
                heard(Piece::Text(text));
            }
            Bit::Thought(text) => {
                out.thought.push_str(text);
                heard(Piece::Thought(text));
            }
            Bit::WasThought => {
                let content = std::mem::take(&mut out.content);
                out.thought.push_str(&content);
                heard(Piece::WasThought);
            }
        }
    }
}

const OPENS: &str = "<think>";
const CLOSES: &str = "</think>";

/// Tells the thought from the answer where a server leaves `<think>` in the text. The marks may come in pieces.
#[derive(Default)]
struct Parted {
    now: Now,
    /// What came and is not told yet: it may be the beginning of a mark.
    held: String,
    /// There was a thought, or it comes apart from the text: what looks like a mark from here on is the answer's own.
    had_thought: bool,
    /// The thought begins, or the answer after it: the empty lines there are nobody's.
    trims: bool,
    /// What was told last ended a line.
    line_ended: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Now {
    /// Nothing but white space yet.
    #[default]
    Start,
    Thought,
    Answer,
}

/// How much of the end of a text may be the beginning of `mark`.
fn may_begin(text: &str, mark: &str) -> usize {
    (1..mark.len()).rev().find(|n| text.ends_with(&mark[..*n])).unwrap_or(0)
}

impl Parted {
    /// The thought comes in a field of its own.
    fn came_apart(&mut self) {
        (self.now, self.had_thought, self.trims) = (Now::Answer, true, true);
    }

    fn take(&mut self, piece: &str, each: &mut dyn FnMut(Bit)) {
        self.held.push_str(piece);
        loop {
            match self.now {
                Now::Start => {
                    let begun = self.held.trim_start();
                    if begun.is_empty() || (begun.len() < OPENS.len() && OPENS.starts_with(begun)) {
                        return;
                    }
                    if let Some(rest) = begun.strip_prefix(OPENS) {
                        self.held = rest.to_string();
                        (self.now, self.had_thought, self.trims) = (Now::Thought, true, true);
                    } else {
                        (self.now, self.line_ended) = (Now::Answer, true);
                    }
                }
                Now::Thought => {
                    if self.trims {
                        self.held = self.held.trim_start().to_string();
                        self.trims = self.held.is_empty();
                    }
                    let Some(at) = self.held.find(CLOSES) else {
                        let tell = self.held.len() - may_begin(&self.held, CLOSES);
                        each(Bit::Thought(&self.held[..tell]));
                        self.held.drain(..tell);
                        return;
                    };
                    each(Bit::Thought(self.held[..at].trim_end()));
                    self.held.drain(..at + CLOSES.len());
                    (self.now, self.trims) = (Now::Answer, true);
                }
                Now::Answer => {
                    if self.trims {
                        self.held = self.held.trim_start().to_string();
                        if self.held.is_empty() {
                            return;
                        }
                        self.trims = false;
                    }
                    if self.had_thought {
                        each(Bit::Text(&self.held));
                        self.held.clear();
                        return;
                    }
                    // Many templates open the thought themselves, so that the model only closes it: at the beginning of a
                    // line. What stood before that was no answer.
                    match self.held.find(CLOSES) {
                        Some(at) if if at == 0 { self.line_ended } else { self.held[..at].ends_with('\n') } => {
                            each(Bit::Text(self.held[..at].trim_end()));
                            each(Bit::WasThought);
                            self.held.drain(..at + CLOSES.len());
                            (self.had_thought, self.trims) = (true, true);
                        }
                        found => {
                            // One in the middle of a line is spoken of, not meant.
                            let tell = found.map_or_else(|| self.held.len() - may_begin(&self.held, CLOSES), |at| at + CLOSES.len());
                            if tell > 0 {
                                self.line_ended = self.held[..tell].ends_with('\n');
                            }
                            each(Bit::Text(&self.held[..tell]));
                            self.held.drain(..tell);
                            if found.is_none() {
                                return;
                            }
                        }
                    }
                }
            }
        }
    }

    /// The answer is over: what was held was no mark.
    fn rest(&mut self, each: &mut dyn FnMut(Bit)) {
        let held = std::mem::take(&mut self.held);
        match self.now {
            Now::Thought => each(Bit::Thought(&held)),
            _ if held.trim().is_empty() => {}
            _ => each(Bit::Text(&held)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer and the thought in a text that comes in these pieces, and what was told on the way.
    fn parted(pieces: &[&str]) -> (String, String) {
        let (mut told, mut out) = (Parted::default(), Heard::default());
        for piece in pieces {
            told.take(piece, &mut |bit| bit.goes_to(&mut out, &mut |_| {}));
        }
        told.rest(&mut |bit| bit.goes_to(&mut out, &mut |_| {}));
        (out.content, out.thought)
    }

    #[test]
    fn a_thought_in_the_text_is_told_from_the_answer_however_it_is_cut() {
        for (text, answer, thought) in [
            ("<think>\nTwo and two.\n</think>\n\nFour.", "Four.", "Two and two."),
            // The template opened it.
            ("Two and two.\nThat is four.\n</think>\n\nFour.", "Four.", "Two and two.\nThat is four."),
            ("</think>\n\nFour.", "Four.", ""),
            // An empty one, as Qwen writes when it is not to think.
            ("<think>\n\n</think>\n\nFour.", "Four.", ""),
            ("\n\n<think>a</think>b <think> c", "b <think> c", "a"),
            // Spoken of, not meant.
            ("The mark `</think>` ends it.\nSo it is.", "The mark `</think>` ends it.\nSo it is.", ""),
            ("Is 3 < 4? <b>Yes</b> <", "Is 3 < 4? <b>Yes</b> <", ""),
            ("<thing>", "<thing>", ""),
            ("<thi", "<thi", ""),
            // Never closed: it ran out of room in its thought.
            ("<think>One, and then </th", "", "One, and then </th"),
            ("Grüße, 你好 </think", "Grüße, 你好 </think", ""),
        ] {
            assert_eq!(parted(&[text]), (answer.to_string(), thought.to_string()), "{text:?} whole");
            let letters: Vec<String> = text.chars().map(|c| c.to_string()).collect();
            let letters: Vec<&str> = letters.iter().map(String::as_str).collect();
            let (a, t) = parted(&letters);
            // The empty lines at a thought's end are told before it is known to be over.
            assert_eq!((a.as_str(), t.trim_end()), (answer, thought), "{text:?} a letter at a time");
        }
    }

    #[test]
    fn how_much_a_model_holds_is_read_from_what_a_server_says() {
        for (said, holds) in [
            ("this model's maximum context length is 8192 tokens. however, you requested 9000 tokens", Some(8192)),
            ("trying to keep the first 5000 tokens when context the overflows. however, the model is loaded with context length of only 4096 tokens, which is not enough", Some(4096)),
            ("request (9000 tokens) exceeds the available context size (4096 tokens), try increasing it", Some(4096)),
            ("the prompt is too long", None),
        ] {
            assert_eq!(holds_in(said), holds, "{said}");
        }
    }
}
