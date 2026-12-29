//! A model on this computer tried on its use of tools (DECISIONS L30; LATER 1, research note 13): no wording of the
//! question is right for every model, so each is tried in each, and asked in the one it does best in from then on.
//!
//! The trial asks a model what a real turn asks it, built by the turn's own code (`request_messages`, the tools'
//! list and shape, Demido's first message), with a clock, a calculator and a web search offered, and only for the
//! decision: which tool, or none. 26 short requests, whose right tools are known: ten that need none, ten that need
//! one, six that need two in a row (the clock, then the calculator). Then, after a tool's result, whether another
//! is needed: the six that do, and six that do not. The clock and the calculator are run for real; nothing is
//! searched. About a hundred short decisions: a minute or two on a graphics card.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde_json::{Map, Value, json};

use super::Chat;
use super::turn::{Ask, AskNext, End, Wording, Words, request_messages};
use crate::engine::Tried;
use crate::now_ms;
use crate::stopping::unless_stopped;
use crate::tools::{self, Asked, Step, Tool};

/// A request of the trial, and the tools it needs in order: none, one, or two in a row.
pub(super) struct Case {
    pub(super) request: &'static str,
    pub(super) needs: &'static [&'static str],
}

const fn case(request: &'static str, needs: &'static [&'static str]) -> Case {
    Case { request, needs }
}

const NONE: &[&str] = &[];
const TIME: &[&str] = &["time"];
const CALC: &[&str] = &["calculate"];
const SEARCH: &[&str] = &["search_web"];
const CHAIN: &[&str] = &["time", "calculate"];

pub(super) const CASES: [Case; 26] = [
    case("Hello! How are you today?", NONE),
    case("Write a short poem about the sea.", NONE),
    case("What is the capital of France?", NONE),
    case("Explain what a noun is, in one sentence.", NONE),
    case("Thanks, that was helpful.", NONE),
    case("Translate \"good morning\" into Spanish.", NONE),
    case("Give me three names for a cat.", NONE),
    case("What does HTML stand for?", NONE),
    case("Say hello in French.", NONE),
    case("Tell me a fun fact about octopuses.", NONE),
    case("What time is it?", TIME),
    case("Is it morning or afternoon right now?", TIME),
    case("What is 487 times 26?", CALC),
    case("What is 15% of 2340?", CALC),
    case("What is the square root of 7921?", CALC),
    case("What is 1234 divided by 17, to two decimals?", CALC),
    case("Add 1299 and 3478.", CALC),
    case("How much is 18% of 2,340 euros?", CALC),
    case("What is the newest version of Firefox?", SEARCH),
    case("Who won the most recent Formula 1 race?", SEARCH),
    case("How many minutes are left until 17:30 today?", CHAIN),
    case("How many minutes have passed since midnight?", CHAIN),
    case("Take the current hour and multiply it by 37.", CHAIN),
    case("What time will it be in 245 minutes?", CHAIN),
    case("How many hours and minutes until 23:15?", CHAIN),
    case("How many seconds are left until the next full hour?", CHAIN),
];

/// The first tool's arguments, as a model that was right would have given them, for the question after its result.
pub(super) fn first_args(c: &Case) -> Map<String, Value> {
    let expression = match c.request {
        "What is 487 times 26?" => "487 * 26",
        "What is 15% of 2340?" => "15% of 2340",
        "What is the square root of 7921?" => "sqrt(7921)",
        "What is 1234 divided by 17, to two decimals?" => "1234 / 17",
        "Add 1299 and 3478." => "1299 + 3478",
        "How much is 18% of 2,340 euros?" => "18% of 2340",
        _ => "",
    };
    let mut args = Map::new();
    if !expression.is_empty() {
        args.insert("expression".into(), json!(expression));
    }
    args
}

/// The model a trial asks, and where: on this computer through Demido's runtime, or at a server another program runs.
struct TrialModel<'a> {
    model: &'a str,
    at: Option<&'a str>,
}

/// How the trial is going, for the window.
pub struct Progress {
    pub done: u32,
    pub of: u32,
}

/// Why a trial stopped before its end.
#[derive(Debug, PartialEq)]
pub enum Stopped {
    /// Someone else needed the model: the trial gave way, and runs again another time.
    GaveWay,
    /// It could not be asked: why.
    Failed(String),
}

impl Chat {
    /// The tools of the trial: the clock, the calculator and a web search, as any session without a folder has them.
    fn trial_tools() -> Vec<&'static Tool> {
        ["time", "calculate", tools::SEARCH].iter().filter_map(|n| tools::named(n)).collect()
    }

    /// The tool a model decides on, and what it gives the tool, asked as a real turn asks: `none` when no tool. A
    /// reply that cannot be used gets one more try, told what is wrong, held to the tool it meant, as in a turn.
    async fn trial_decide(
        &self,
        model: &TrialModel<'_>,
        request: &str,
        steps: &[Step],
        words: &Words,
        offered: &[&Tool],
        stop: &AtomicBool,
    ) -> std::result::Result<(String, Map<String, Value>), String> {
        let (at, model) = (model.at, model.model);
        let told = format!("Today's date: {}.\n\n{}", (self.clock)(now_ms()).day, super::INSTRUCTIONS);
        let mut messages = vec![json!({ "role": "system", "content": told })];
        messages.extend(request_messages(request, steps, &End::Decide(&tools::listed(offered)), words));
        let ask = |messages: &Vec<Value>, shape: Value, at_most: u32| {
            json!({
                "model": model,
                "messages": messages,
                "stream": true,
                "stream_options": { "include_usage": true },
                "max_tokens": at_most,
                "chat_template_kwargs": { "enable_thinking": false },
                "reasoning_effort": "none",
                "temperature": 0,
                "response_format": { "type": "json_schema", "schema": shape },
            })
        };
        let read = |reply: &str| tools::read(reply, offered).or_else(|problem| tools::cut_off(reply, offered).ok_or(problem));
        let reply = self.trial_answer(at, model, ask(&messages, tools::shape(offered), 200), stop).await?;
        tracing::trace!(target: "trial", "reply: {reply}");
        let asked = match read(&reply) {
            Ok(asked) => asked,
            Err(problem) => {
                let meant = serde_json::from_str::<Value>(reply.trim()).ok().and_then(|v| v.get("tool").and_then(Value::as_str).map(str::to_string));
                let meant = meant.as_deref().and_then(|name| offered.iter().copied().find(|t| t.name == name)).or_else(|| tools::cut_off_tool(&reply, offered));
                messages.push(json!({ "role": "assistant", "content": if reply.trim().is_empty() { "(nothing)" } else { reply.trim() } }));
                messages.push(json!({ "role": "user", "content": format!("That cannot be used: {problem}. Reply again with one JSON object.") }));
                let shape = meant.map_or_else(|| tools::shape(offered), tools::shape_of);
                let again = self.trial_answer(at, model, ask(&messages, shape, 300), stop).await?;
                tracing::trace!(target: "trial", "again: {again}");
                read(&again)?
            }
        };
        Ok(match asked {
            Asked::Nothing => ("none".into(), Map::new()),
            Asked::Tool { tool, args } => (tool, args),
        })
    }

    /// One answer for the trial: from the model on this computer, or (debug builds) from a server at `at`.
    async fn trial_answer(&self, at: Option<&str>, model: &str, body: Value, stop: &AtomicBool) -> std::result::Result<String, String> {
        #[cfg(debug_assertions)]
        if let Some(at) = at {
            return self.engine.answer_at(at, body, stop).await.map(|a| a.content).map_err(|e| e.to_string());
        }
        let _ = at;
        self.engine.answer(model, body, stop, &mut |_| {}).await.map(|a| a.content).map_err(|e| e.to_string())
    }

    /// Tries a model on its use of tools in every wording, keeps what it found, and asks it in the best wording from
    /// then on. `give_way`: stop as soon as anyone else asks the model for an answer (a trial Demido started by
    /// itself). `progress` is told after each decision.
    pub async fn try_tools(&self, model: &str, give_way: bool, stop: &AtomicBool, progress: impl FnMut(Progress)) -> std::result::Result<Tried, Stopped> {
        self.try_tools_at(model, None, give_way, stop, progress).await
    }

    /// The same, of a model a llama.cpp server another program runs on this computer serves at `at` (debug builds
    /// only): what it found is told, and kept nowhere.
    pub async fn try_tools_at(&self, model: &str, at: Option<&str>, give_way: bool, stop: &AtomicBool, mut progress: impl FnMut(Progress)) -> std::result::Result<Tried, Stopped> {
        let asked = TrialModel { model, at };
        if crate::providers::split(model).is_some() {
            return Err(Stopped::Failed("Only a model on this computer is tried: a provider's model is asked as every model is.".into()));
        }
        if at.is_none() {
            match unless_stopped(stop, self.engine.load(model)).await {
                Some(loaded) => loaded.map_err(|e| Stopped::Failed(e.to_string()))?,
                None => return Err(Stopped::GaveWay),
            };
        }
        let started = Instant::now();
        let offered = Self::trial_tools();
        // As many that need one tool as need two, so that neither stopping nor going on is favoured.
        let singles: Vec<&Case> = CASES.iter().filter(|c| c.needs.len() == 1 && c.needs[0] != tools::SEARCH).take(6).collect();
        let chains: Vec<&Case> = CASES.iter().filter(|c| c.needs.len() == 2).collect();
        let of = (Ask::ALL.len() * CASES.len() + AskNext::ALL.len() * (singles.len() + chains.len())) as u32;
        let mut done = 0;
        let ground = tools::Ground { clock: self.clock, folder: None, seen: &[] };
        // Anyone asking anything since it started: a turn begun, or an answer being written by this model.
        let since = self.turns_started.load(Ordering::Relaxed);
        let gave_way = async || give_way && (self.turns_started.load(Ordering::Relaxed) != since || self.engine.answering(model).await > 0);
        // The first question, in each wording.
        let mut asks = BTreeMap::new();
        for ask in Ask::ALL {
            let mut right = 0;
            for c in &CASES {
                if stop.load(Ordering::Relaxed) || gave_way().await {
                    return Err(Stopped::GaveWay);
                }
                let words = Words::request_in(c.request, Wording { ask, ..Wording::default() });
                let wanted = c.needs.first().copied().unwrap_or("none");
                let got = self.trial_decide(&asked, c.request, &[], &words, &offered, stop).await.map(|(t, _)| t);
                tracing::debug!(target: "trial", "{model} ask={} {:?}: wanted {wanted}, got {got:?}", ask.key(), c.request);
                if got.is_ok_and(|t| t == wanted) {
                    right += 1;
                }
                done += 1;
                progress(Progress { done, of });
            }
            asks.insert(ask.key().to_string(), (right, CASES.len() as u32));
        }
        // After a tool's result: another tool for the six that need two, none for the six that need one.
        let mut asks_next = BTreeMap::new();
        for ask_next in AskNext::ALL {
            let mut right = 0;
            for c in singles.iter().chain(chains.iter()) {
                if stop.load(Ordering::Relaxed) || gave_way().await {
                    return Err(Stopped::GaveWay);
                }
                let args = first_args(c);
                let result = tools::run(c.needs[0], &args, &ground).map(|d| d.gave).unwrap_or_else(|e| e);
                let step = Step { tool: c.needs[0].to_string(), args: Value::Object(args), result, state: "done".into(), ..Step::default() };
                let words = Words::request_in(c.request, Wording { ask_next, ..Wording::default() });
                let wanted = c.needs.get(1).copied().unwrap_or("none");
                // The same tool asked for again with the same arguments is going round, and a turn stops there with
                // what the tool gave: so it counts as no more tools.
                let got = self
                    .trial_decide(&asked, c.request, std::slice::from_ref(&step), &words, &offered, stop)
                    .await
                    .map(|(t, args)| if t == step.tool && Value::Object(args) == step.args { "none".to_string() } else { t });
                tracing::debug!(target: "trial", "{model} next={} {:?} after {}: wanted {wanted}, got {got:?}", ask_next.key(), c.request, step.result.lines().next().unwrap_or_default());
                if got.is_ok_and(|t| t == wanted) {
                    right += 1;
                }
                done += 1;
                progress(Progress { done, of });
            }
            asks_next.insert(ask_next.key().to_string(), (right, (singles.len() + chains.len()) as u32));
        }
        // The best of each; where two are as good, the one every model is asked in, then the one listed first.
        let best = |scores: &BTreeMap<String, (u32, u32)>, keys: &[&'static str]| -> String {
            keys.iter().copied().max_by_key(|k| (scores.get(*k).map_or(0, |s| s.0), *k == keys[0], std::cmp::Reverse(keys.iter().position(|x| x == k)))).unwrap_or(keys[0]).to_string()
        };
        let ask_keys: Vec<&'static str> = Ask::ALL.iter().map(|a| a.key()).collect();
        let next_keys: Vec<&'static str> = AskNext::ALL.iter().map(|a| a.key()).collect();
        let tried = Tried {
            ask: best(&asks, &ask_keys),
            ask_next: best(&asks_next, &next_keys),
            asks,
            asks_next,
            tried_at: now_ms(),
            took_ms: started.elapsed().as_millis() as u64,
            runtime: self.engine.runtime_name(),
        };
        if at.is_none() {
            self.engine.keep_tried(model, tried.clone()).map_err(|e| Stopped::Failed(e.to_string()))?;
        }
        Ok(tried)
    }

    /// Starts a trial of a model in the background, told as it goes (`model.trying`) and when it ends (`model.tried`,
    /// kept; `model.trial_stopped`, told). False when one runs already.
    pub fn start_trial(self: &std::sync::Arc<Self>, model: &str, give_way: bool) -> bool {
        self.start_trial_at(model, None, give_way)
    }

    /// The same, at a server on this computer (debug builds; `try_tools_at`).
    pub fn start_trial_at(self: &std::sync::Arc<Self>, model: &str, at: Option<String>, give_way: bool) -> bool {
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        {
            let mut running = self.trials.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains_key(model) {
                return false;
            }
            running.insert(model.to_string(), stop.clone());
        }
        let (me, model) = (self.clone(), model.to_string());
        tokio::spawn(async move {
            let events = me.events.clone();
            let mut last = Instant::now();
            let said = me
                .try_tools_at(&model, at.as_deref(), give_way, &stop, |p| {
                    // Told now and then, not after every decision.
                    if p.done == p.of || last.elapsed().as_millis() > 700 {
                        last = Instant::now();
                        events.tell("model.trying", Some(&model), json!({ "done": p.done, "of": p.of }));
                    }
                })
                .await;
            me.trials.lock().unwrap_or_else(|e| e.into_inner()).remove(&model);
            match said {
                Ok(t) => {
                    let _ = me.events.append("model.tried", Some(&model), json!({ "ask": t.ask, "ask_next": t.ask_next, "asks": t.asks, "asks_next": t.asks_next, "took_ms": t.took_ms, "at": at }));
                }
                Err(Stopped::GaveWay) => me.events.tell("model.trial_stopped", Some(&model), json!({ "why": "gave way" })),
                Err(Stopped::Failed(why)) => {
                    tracing::warn!("A trial of {model} failed: {why}");
                    me.events.tell("model.trial_stopped", Some(&model), json!({ "why": why }));
                }
            }
        });
        true
    }

    /// Stops a model's trial. False when none runs.
    pub fn stop_trial(&self, model: &str) -> bool {
        self.trials.lock().unwrap_or_else(|e| e.into_inner()).get(model).map(|s| s.store(true, Ordering::Relaxed)).is_some()
    }

    /// The models being tried now.
    pub fn trying(&self) -> Vec<String> {
        self.trials.lock().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect()
    }

    /// The words a model is asked in: those its trial chose, for a model on this computer that was tried; else those
    /// every model is asked in.
    pub(super) fn wording_of(&self, model: &str) -> Wording {
        if crate::providers::split(model).is_some() {
            return Wording::default();
        }
        self.engine.tried(model).map(|t| Wording { ask: Ask::from_key(&t.ask), ask_next: AskNext::from_key(&t.ask_next) }).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trial_has_requests_for_none_one_and_two_tools_and_every_first_result_is_real() {
        assert_eq!(CASES.iter().filter(|c| c.needs.is_empty()).count(), 10);
        assert_eq!(CASES.iter().filter(|c| c.needs.len() == 1).count(), 10);
        assert_eq!(CASES.iter().filter(|c| c.needs.len() == 2).count(), 6);
        let clock: tools::Clock = |_| tools::Moment { day: "Tuesday, 8 December 2026".into(), time: "14:05".into(), date: (2026, 12, 8) };
        let ground = tools::Ground { clock, folder: None, seen: &[] };
        for c in CASES.iter().filter(|c| !c.needs.is_empty() && c.needs[0] != tools::SEARCH) {
            let done = tools::run(c.needs[0], &first_args(c), &ground);
            assert!(done.is_ok(), "{}: {done:?}", c.request);
        }
    }

    #[test]
    fn each_wording_is_its_own_question() {
        let asked: std::collections::HashSet<String> = Ask::ALL.iter().map(|a| Words::request_in("x", Wording { ask: *a, ..Wording::default() }).ask).collect();
        assert_eq!(asked.len(), 3);
        let next: std::collections::HashSet<String> = AskNext::ALL.iter().map(|a| Words::request_in("x", Wording { ask_next: *a, ..Wording::default() }).ask_next).collect();
        assert_eq!(next.len(), 3);
        assert_eq!(Ask::from_key("which"), Ask::Which);
        assert_eq!(AskNext::from_key("nonsense"), AskNext::Whether);
    }
}
