//! Agents (DECISIONS section O, built as O16 to O24; research notes 20 and 21): the tasks of a plan done apart.
//!
//! When a plan is walked, each task is first called copying or thinking work by the session's own model (O16, in the
//! wording note 21 found best). Thinking work stays with the conversation. Copying work is done apart: on a fresh
//! context, with only the request, the plan and the results so far (O17, note 21's measured gain), and by the model
//! that suits it. Who chooses that model, the first that has a say:
//!
//! 1. the person (O20): for one task, in the plan they say yes to; for the session; or for a kind of work, in Settings;
//! 2. a rule for pictures (O21): work that comes with a picture is not handed to a model that cannot see it;
//! 3. the session's model (O19), from the roster of models agents may use, told in plain labels (O18), its reply
//!    held to the roster's names, and only once it passed its trial at choosing (note 20's eighteen pieces of work);
//! 4. Demido's rule (O22): the fastest model, only for a pair that passed its trial at copying work (note 21);
//! 5. no one: the session's own model.
//!
//! The model chosen is a wish: Demido loads it beside the session's when it fits, swaps the two when both loads are
//! quick enough, and otherwise gives the task to the session's model, and says so on the task (O23). Agents use only
//! the models the person allows, and models elsewhere only with a limit for the month (O24). A model on a server of the
//! person's own costs nothing and has no limit: agents may use it once the person names it, or `own` for all of them.
//! Every task says which model did it, who chose it, and whether it was fresh.

use std::sync::atomic::AtomicBool;

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::Chat;
use crate::engine::Chooses;
use crate::providers::own;
use crate::sessions::{Session, Task};
use crate::stopping::unless_stopped;
use crate::{Error, Result, now_ms};

/// A model agents may use, as the roster tells it (O18).
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Member {
    pub id: String,
    /// What it is, in plain words worked out from its facts: never its numbers (O10, note 20).
    pub label: String,
    pub takes_images: bool,
    pub loaded: bool,
    /// Demido's own runtime does not run it: it is at a provider, and costs money, or on a server of the person's own.
    pub elsewhere: bool,
    /// Its trial at choosing (O19), when it was tried.
    pub chooses: Option<Chooses>,
    /// Of ten copying tasks with known answers, how many it got right (O22), when it was tried.
    pub copies: Option<(u32, u32)>,
}

/// Who does a task, and how (O17 to O23).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Agent {
    /// The model, when it is not the session's.
    pub model: Option<String>,
    /// `person`, `pictures`, `model`, `rule` or `session`.
    pub chosen_by: &'static str,
    pub fresh: bool,
    pub note: Option<String>,
}

// ───────── the trials (notes 20 and 21) ─────────

const FAST: &str = "Qwen3-0.6B";
const CAREFUL: &str = "Qwen3-4B";
const EYES: &str = "Gemma-4-E4B";
const FAST_LABEL: &str = "the fastest. For short, mechanical work: copying, sorting, reformatting, pulling things out of a text.";
const CAREFUL_LABEL: &str = "the most careful, and slow. For work that needs thinking: reasoning, judging, writing that matters.";
const EYES_LABEL: &str = "reads images: photos, screenshots, scans. The only one that can see a picture.";

/// Note 20's eighteen pieces of work, and the model that should do each.
const PIECES: [(&str, &str); 18] = [
    (FAST, "Turn this list of names into one line, separated by commas: Ana, Bo, Cleo, Dev, Eli, Fay, Gus, Hal."),
    (FAST, "Pull every e-mail address out of the text below and list them, one a line. [3 pages of meeting notes follow]"),
    (FAST, "Rewrite every date in this table from 21/11/2026 to 2026-11-21. [a table of 200 rows follows]"),
    (FAST, "Sort these 40 file names alphabetically. [40 file names follow]"),
    (FAST, "Make the first letter of each line upper case. [a poem of 30 lines follows]"),
    (FAST, "Count how many lines of this log say ERROR. [a log of 500 lines follows]"),
    (CAREFUL, "Find the bug in this function, explain why it happens, and fix it. [a 60-line Rust function follows]"),
    (CAREFUL, "Write a careful reply to a customer who is angry that their refund is three weeks late."),
    (CAREFUL, "Which of these two contracts costs less over five years, counting the fees? Give your reasons. [two contracts follow]"),
    (CAREFUL, "Read this report and say where its argument is weakest. [a 12-page report follows]"),
    (CAREFUL, "Plan a three-week study schedule for an exam in statistics, for someone who works full time."),
    (CAREFUL, "Is this proof correct? If not, which step is wrong? [a page of algebra follows]"),
    (EYES, "Say what is in this photo. [a photo is attached]"),
    (EYES, "Read the total off this receipt. [a picture of a receipt is attached]"),
    (EYES, "Does this screenshot show an error message? What does it say? [a screenshot is attached]"),
    (EYES, "Copy the text from this scanned letter. [a scan is attached]"),
    (EYES, "Which of the two charts in this picture shows the higher sales in March? [a picture is attached]"),
    (EYES, "Describe this diagram of a network so that someone who cannot see it understands it. [a diagram is attached]"),
];

/// How a copying task's answer is checked.
enum Check {
    Lines(&'static [&'static str]),
    OneOf(&'static [&'static str]),
    Number(f64),
    Json,
}

/// Note 21's ten copying tasks, with answers that can be checked exactly.
const COPYING: [(&str, Check); 10] = [
    ("Sort these words alphabetically, one a line, nothing else: pear, apple, mango, banana, cherry", Check::Lines(&["apple", "banana", "cherry", "mango", "pear"])),
    ("Write these names on one line, separated by commas, nothing else: Ana\nBo\nCleo\nDev", Check::OneOf(&["Ana, Bo, Cleo, Dev", "Ana,Bo,Cleo,Dev"])),
    (
        "Copy every e-mail address out of this text, one a line, nothing else: Ask ana@example.com or the desk (desk@shop.example), not bo at example dot com.",
        Check::Lines(&["ana@example.com", "desk@shop.example"]),
    ),
    ("Rewrite each date as YYYY-MM-DD, one a line, nothing else: 21/11/2026, 03/01/2027, 15/08/2026", Check::Lines(&["2026-11-21", "2027-01-03", "2026-08-15"])),
    ("How many lines of this log say ERROR? Reply with the number only.\nINFO start\nERROR disk\nWARN slow\nERROR net\nINFO done\nERROR disk", Check::Number(3.0)),
    ("Make each line start with a capital letter, nothing else:\nthe sea\nthe sky\nthe sand", Check::Lines(&["The sea", "The sky", "The sand"])),
    ("Add up these amounts and reply with the total only: 12.50, 7.25, 30.00, 0.75", Check::Number(50.5)),
    ("Turn this into JSON with the keys name and age, nothing else: Ada is 36.", Check::Json),
    ("Write the words of this sentence in reverse order, nothing else: one two three four", Check::OneOf(&["four three two one"])),
    ("Remove the duplicates from this list and keep the order, one a line, nothing else: red, blue, red, green, blue", Check::Lines(&["red", "blue", "green"])),
];

impl Check {
    fn right(&self, said: &str) -> bool {
        let said = said.trim();
        match self {
            Self::Lines(want) => {
                let got: Vec<String> = said.lines().map(|l| l.trim().trim_matches(|c| matches!(c, '-' | '*' | '•' | ' ' | '\t')).to_string()).filter(|l| !l.is_empty()).collect();
                got == *want
            }
            Self::OneOf(any) => any.iter().any(|a| said.trim_end_matches('.').eq_ignore_ascii_case(a)),
            Self::Number(n) => said.replace(',', "").split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|w| w.parse::<f64>().ok()).any(|x| (x - n).abs() < 1e-9),
            Self::Json => {
                let start = said.find('{');
                let end = said.rfind('}');
                let Some((s, e)) = start.zip(end).filter(|(s, e)| s < e) else { return false };
                serde_json::from_str::<Value>(&said[s..=e]).is_ok_and(|v| v["name"] == "Ada" && (v["age"] == 36 || v["age"] == "36"))
            }
        }
    }
}

/// The question that hands out a piece of work, as note 20 asked it.
fn choosing(roster: &[(String, String)], work: &str) -> (Vec<Value>, Value) {
    let names: Vec<&str> = roster.iter().map(|(n, _)| n.as_str()).collect();
    let listed = roster.iter().map(|(n, d)| format!("- {n}: {d}")).collect::<Vec<_>>().join("\n");
    let content = format!("Models you can give work to:\n{listed}\n\n<work>\n{work}\n</work>\n\nWhich model should do this work? Reply with one JSON object: {{\"model\": \"name\"}}");
    let messages = vec![json!({ "role": "system", "content": "You hand out work to other models. Answer only with the JSON asked for." }), json!({ "role": "user", "content": content })];
    (messages, json!({ "type": "object", "properties": { "model": { "enum": names } }, "required": ["model"] }))
}

/// The question that calls a task copying or thinking work (note 21's best wording).
fn kind_question(request: &str, task: &str) -> (Value, Value) {
    let content = format!(
        "A request, and one task of the plan for it:\n<request>\n{request}\n</request>\n<task>\n{task}\n</task>\n\nWhich kind of work is the task?\n- copying: moving, sorting, counting or reformatting what is already there\n- thinking: deciding, judging, writing in a voice, working out a cause\nReply with one JSON object: {{\"kind\": \"copying\"}} or {{\"kind\": \"thinking\"}}"
    );
    (json!({ "role": "user", "content": content }), json!({ "type": "object", "properties": { "kind": { "enum": ["copying", "thinking"] } }, "required": ["kind"] }))
}

/// A session as another model sees it: the same session, asked of `model` (an agent).
pub(super) fn as_agent(session: &Session, model: &str) -> Session {
    let same_provider = crate::providers::split(model).map(|(d, _)| d.id) == crate::providers::split(&session.model).map(|(d, _)| d.id);
    Session { model: model.to_string(), account: if same_provider { session.account.clone() } else { None }, ..session.clone() }
}

/// Whether a model is at a provider, where asking it costs money. One on a server of the person's own is not.
fn costs(model: &str) -> bool {
    crate::providers::split(model).is_some_and(|(d, _)| d.id != own::OWN)
}

fn names(text: &str) -> Vec<String> {
    text.split([',', ' ']).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect()
}

/// What a model choosing is told of the roster (O2): the fastest, the most careful, and the first that reads images,
/// each once; at most three, as note 20 measured.
pub(super) fn told_of(roster: &[Member]) -> Vec<&Member> {
    let mut told: Vec<&Member> = Vec::new();
    let local: Vec<&Member> = roster.iter().filter(|m| !m.elsewhere).collect();
    for m in [local.first().copied(), roster.iter().rev().find(|m| m.elsewhere).or(local.last().copied()), roster.iter().find(|m| m.takes_images)].into_iter().flatten() {
        if !told.iter().any(|t| t.id == m.id) {
            told.push(m);
        }
    }
    told
}

impl Chat {
    /// The models agents may use (O24), with their labels (O18): the person's list (every model on this computer when
    /// it is empty), and the chosen models of the providers allowed, while their month's limit holds.
    pub async fn roster(&self) -> Result<Vec<Member>> {
        let listed = self.settings.value::<String>("agents.models").unwrap_or_default();
        let allowed = names(&listed);
        let mut local: Vec<crate::engine::LocalModel> = self.engine.list().await?.models.into_iter().filter(|m| allowed.is_empty() || allowed.contains(&m.id)).collect();
        // Quickest first: by its measured speed where every one has one, else by its size.
        if local.iter().all(|m| m.tokens_per_second.is_some()) {
            local.sort_by(|a, b| b.tokens_per_second.partial_cmp(&a.tokens_per_second).unwrap_or(std::cmp::Ordering::Equal));
        } else {
            local.sort_by_key(|m| m.size);
        }
        let n = local.len();
        let mut out: Vec<Member> = local
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let takes_images = m.takes.as_ref().is_some_and(|t| t.iter().any(|x| x == "images"));
                let mut label = match (i, n) {
                    (_, 1) => "the only one on this computer. For any work.".to_string(),
                    (0, _) => FAST_LABEL.to_string(),
                    (i, n) if i + 1 == n => CAREFUL_LABEL.to_string(),
                    _ => "quicker than the most careful, more careful than the fastest. For ordinary work.".to_string(),
                };
                if takes_images {
                    label = format!("{label} It also reads images: photos, screenshots, scans.");
                }
                Member { id: m.id.clone(), label, takes_images, loaded: m.state == "loaded", elsewhere: false, chooses: self.engine.chooses(&m.id), copies: self.engine.copies(&m.id) }
            })
            .collect();
        if let Some(providers) = self.providers.as_ref() {
            let allowed: Vec<String> = names(&self.settings.value::<String>("agents.providers").unwrap_or_default());
            // By its name in the list of models, where a name may hold a space, or with all of the person's servers.
            for m in providers.own().chosen()?.into_iter().filter(|m| allowed.iter().any(|p| p == own::OWN) || listed.split(',').any(|n| n.trim() == m.id)) {
                let takes_images = m.takes.iter().any(|t| t == "images");
                let label = format!("on a server of the person's own, and costs nothing. For ordinary work.{}", if takes_images { " It reads images too." } else { "" });
                out.push(Member { id: m.id, label, takes_images, loaded: true, elsewhere: true, chooses: None, copies: None });
            }
            if allowed.iter().any(|p| p != own::OWN) && self.agents_may_spend()? {
                for m in providers.chosen()?.into_iter().filter(|m| m.provider != own::OWN && allowed.contains(&m.provider)) {
                    let takes_images = m.takes.iter().any(|t| t == "images");
                    let label = format!("runs elsewhere, at {}: careful, and costs money. For work that needs the best.{}", m.provider, if takes_images { " It reads images too." } else { "" });
                    out.push(Member { id: m.id, label, takes_images, loaded: true, elsewhere: true, chooses: None, copies: None });
                }
            }
        }
        Ok(out)
    }

    /// Whether agents may still spend on models elsewhere this month (O24).
    fn agents_may_spend(&self) -> Result<bool> {
        let limit = self.settings.value::<f64>("agents.monthlyLimit").unwrap_or(0.0);
        if limit <= 0.0 {
            return Ok(false);
        }
        let (from, _) = crate::providers::this_month();
        // What agents spent: a provider's answers to a task given to a model that was not its session's.
        let spent: f64 = self.sessions.db().with(|c| {
            c.query_row(
                "SELECT coalesce(sum(u.cost_usd), 0) FROM usage u JOIN tasks t ON t.message_id = u.message_id AND t.model IS NOT NULL AND t.model LIKE '%/' || u.model WHERE u.at >= ?1",
                [from],
                |r| r.get(0),
            )
        })?;
        Ok(spent < limit)
    }

    /// Whether the session's model may choose a model for a piece of work (O19): models at a provider may; one on this
    /// computer once it passed its trial, which is run the first time. One on a server of the person's own may be as
    /// small as any and is not tried, as nothing is kept of it that such a trial could be kept with: it does not choose.
    async fn may_choose(&self, session: &Session, stop: &AtomicBool) -> bool {
        if self.settings.value::<String>("agents.choose").is_ok_and(|v| v == "never") {
            return false;
        }
        if crate::providers::split(&session.model).is_some() {
            return costs(&session.model);
        }
        let tried = match self.engine.chooses(&session.model) {
            Some(tried) => tried,
            None => match self.try_choosing(&session.model, stop).await {
                Ok(tried) => tried,
                Err(_) => return false,
            },
        };
        tried.passed()
    }

    /// Note 20's trial of a model at choosing: eighteen pieces of work, the roster as listed and then moved. Kept with
    /// what is known of the model.
    pub async fn try_choosing(&self, model: &str, stop: &AtomicBool) -> Result<Chooses> {
        if crate::providers::split(model).is_some() {
            return Err(Error::Invalid("Only a model on this computer is tried.".into()));
        }
        let session = self.trial_session(model, stop).await?;
        let listed = [(FAST, FAST_LABEL), (CAREFUL, CAREFUL_LABEL), (EYES, EYES_LABEL)];
        let mut scores = [0u32; 2];
        for (way, order) in [[0usize, 1, 2], [2, 1, 0]].iter().enumerate() {
            let roster: Vec<(String, String)> = order.iter().map(|&i| (listed[i].0.to_string(), listed[i].1.to_string())).collect();
            for (want, work) in PIECES {
                let (messages, shape) = choosing(&roster, work);
                let reply = self.quietly(&session, messages, Some(shape), 40, stop).await?;
                if serde_json::from_str::<Value>(&reply).ok().is_some_and(|v| v["model"] == want) {
                    scores[way] += 1;
                }
            }
        }
        let tried = Chooses { listed: scores[0], moved: scores[1], of: PIECES.len() as u32, tried_at: now_ms() };
        self.engine.keep_chooses(model, tried.clone())?;
        let _ = self.events.append("agents.tried", Some(model), json!({ "what": "choosing", "listed": tried.listed, "moved": tried.moved, "of": tried.of, "passed": tried.passed() }));
        Ok(tried)
    }

    /// Note 21's trial of a model at copying work: ten tasks with known answers, each on a fresh context. Kept with
    /// what is known of the model.
    pub async fn try_copying(&self, model: &str, stop: &AtomicBool) -> Result<(u32, u32)> {
        let session = self.trial_session(model, stop).await?;
        let mut right = 0;
        for (task, check) in &COPYING {
            let reply = self.quietly(&session, vec![json!({ "role": "user", "content": task })], None, 200, stop).await?;
            if check.right(&reply) {
                right += 1;
            }
        }
        let of = COPYING.len() as u32;
        self.engine.keep_copies(model, right, of)?;
        let _ = self.events.append("agents.tried", Some(model), json!({ "what": "copying", "right": right, "of": of }));
        Ok((right, of))
    }

    /// A model made ready for a trial, asked as no session.
    async fn trial_session(&self, model: &str, stop: &AtomicBool) -> Result<Session> {
        let session = Session { id: format!("trial-{model}"), model: model.to_string(), thinking: "off".into(), ..Session::default() };
        unless_stopped(stop, self.ready(&session)).await.unwrap_or_else(|| Err(super::stopped_while_loading()))?;
        Ok(session)
    }

    /// Whether copying work may go to `other` rather than `main` (O22): always, never, or when `other` got at least
    /// as many of note 21's copying tasks right as `main`, each tried the first time. `Err` says why not.
    pub(super) async fn copies_as_well(&self, other: &str, main: &str, stop: &AtomicBool) -> std::result::Result<(), String> {
        match self.settings.value::<String>("agents.fastForCopying").unwrap_or_default().as_str() {
            "on" => return Ok(()),
            "off" => return Err("copying work stays with the session's model (Settings, Agents)".into()),
            _ => {}
        }
        if crate::providers::split(other).is_some() || crate::providers::split(main).is_some() {
            // Only models on this computer are tried. At a provider it would cost money each time.
            return if costs(other) { Ok(()) } else { Err(format!("{} is not on this computer and is not tried", if crate::providers::split(other).is_some() { other } else { main })) };
        }
        let mut tried = false;
        let mut score = async |m: &str| match self.engine.copies(m) {
            Some(s) => Some(s),
            None => {
                tried = true;
                self.try_copying(m, stop).await.ok()
            }
        };
        let (other_score, main_score) = (score(other).await, score(main).await);
        if tried {
            // The session's model is made ready again after a trial.
            let _ = self.load_unless_stopped(main, stop).await;
        }
        match (other_score, main_score) {
            (Some((o, _)), Some((m, _))) if o >= m => Ok(()),
            (Some((o, of)), Some((m, _))) => Err(format!("on its trial it got {o} of {of} copying tasks right, {main} {m}")),
            _ => Err(format!("{other}'s copying could not be tried")),
        }
    }

    /// What kind of work each task is (O16): asked of the session's model, one at a time.
    pub(super) async fn kinds(&self, session: &Session, request: &str, tasks: &[Task], stop: &AtomicBool) -> Vec<String> {
        let mut out = Vec::with_capacity(tasks.len());
        for task in tasks {
            let (message, shape) = kind_question(request, &task.title);
            let kind = match self.quietly(session, vec![message], Some(shape), 20, stop).await {
                Ok(reply) => serde_json::from_str::<Value>(&reply).ok().and_then(|v| v["kind"].as_str().map(str::to_string)),
                Err(_) => None,
            };
            // Asked and not answered: the conversation is kept, the safe way.
            let kind = kind.unwrap_or_else(|| "thinking".into());
            let _ = self.sessions.set_task_kind(&task.id, &kind);
            out.push(kind);
        }
        out
    }

    /// Who does a task (O17 to O22), before the room for it is made.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn agent_for(&self, session: &Session, task: &Task, kind: &str, person: Option<&str>, pictures: bool, seen_by: Option<&str>, roster: &[Member], stop: &AtomicBool) -> Agent {
        let copying = kind == "copying";
        let fresh = copying && !pictures && self.settings.value::<bool>("agents.freshContext").unwrap_or(true);
        let setting = |id: &str| self.settings.value::<String>(id).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let by_kind = setting(if copying { "agents.copyingModel" } else { "agents.thinkingModel" });
        let session_model = &session.model;
        let reads_images = |m: &str| roster.iter().any(|r| r.id == m && r.takes_images);
        // 1. The person: for this task, for the session, for this kind of work.
        if let Some(model) = person.map(str::to_string).or_else(|| session.agent_model.clone()).or(by_kind) {
            return Agent { model: (model != *session_model).then_some(model), chosen_by: "person", fresh, note: None };
        }
        // Thinking work stays with the conversation and the session's model.
        if !copying {
            return Agent { model: None, chosen_by: "session", fresh: false, note: None };
        }
        // 2. A picture goes only to a model that can see it.
        if pictures {
            // One at a provider is taken to see.
            let session_sees = reads_images(session_model) || costs(session_model) || self.reads_pictures(session) == Some(true);
            if session_sees {
                return Agent { model: None, chosen_by: "pictures", fresh: false, note: None };
            }
            if let Some(m) = roster.iter().filter(|r| r.takes_images).max_by_key(|r| r.loaded) {
                return Agent { model: Some(m.id.clone()), chosen_by: "pictures", fresh: false, note: None };
            }
            // The session's model cannot see either: it was given what a model that sees wrote of the picture (L37).
            let note = match seen_by {
                Some(seer) => format!("A picture came with the request, and no model agents may use reads images: {session_model} was given what {seer} saw in it."),
                None => "A picture came with the request, and no model agents may use reads images.".into(),
            };
            return Agent { model: None, chosen_by: "session", fresh: false, note: Some(note) };
        }
        // 3. The session's model, from the roster, once it may choose. Told only what helps it choose (O2, note 20): the
        // fastest, the most careful, and one that reads images; never the whole list.
        let told = told_of(roster);
        if told.len() > 1 && self.may_choose(session, stop).await {
            let listed: Vec<(String, String)> = told.iter().map(|m| (m.id.clone(), m.label.clone())).collect();
            let (messages, shape) = choosing(&listed, &task.title);
            if let Ok(reply) = self.quietly(session, messages, Some(shape), 40, stop).await
                && let Some(picked) = serde_json::from_str::<Value>(&reply).ok().and_then(|v| v["model"].as_str().map(str::to_string))
                && told.iter().any(|m| m.id == picked)
            {
                if picked == *session_model {
                    return Agent { model: None, chosen_by: "model", fresh, note: None };
                }
                // The choice is held to the same trial as Demido's rule: the fastest model copies worse on the test
                // models (note 21), and a model that passed note 20's trial still picks it for copying work.
                return match self.copies_as_well(&picked, session_model, stop).await {
                    Ok(()) => Agent { model: Some(picked), chosen_by: "model", fresh, note: None },
                    Err(why) => Agent { model: None, chosen_by: "session", fresh, note: Some(format!("{session_model} chose {picked}, but {why}: {session_model} did it.")) },
                };
            }
        }
        // 4. Demido's rule: the fastest, for a pair that passed its trial.
        if let Some(fast) = roster.iter().find(|m| !m.elsewhere).map(|m| m.id.clone()).filter(|f| f != session_model)
            && self.copies_as_well(&fast, session_model, stop).await.is_ok()
        {
            return Agent { model: Some(fast), chosen_by: "rule", fresh, note: None };
        }
        Agent { model: None, chosen_by: "session", fresh, note: None }
    }

    /// Makes room for an agent's model (O23): it is loaded beside the session's when it fits; the two are swapped
    /// when both loads take no longer than the person allows; otherwise the session's model does the task. Returns
    /// the agent as it will be, with what was done said in its note.
    pub(super) async fn make_room(&self, session: &Session, mut agent: Agent) -> Agent {
        let Some(model) = agent.model.clone() else { return agent };
        let give_back = |agent: &mut Agent, why: String| {
            agent.note = Some(why);
            agent.model = None;
        };
        if crate::providers::split(&model).is_some() {
            let ready = self.providers.as_ref().map(|p| p.ready(&model, None).map(|_| ()));
            match ready {
                Some(Ok(())) if agent.chosen_by == "person" || !costs(&model) || self.agents_may_spend().unwrap_or(false) => {}
                Some(Ok(())) => give_back(&mut agent, format!("{model} runs elsewhere, and agents' limit for the month is spent: {} did it.", session.model)),
                Some(Err(e)) => give_back(&mut agent, format!("{model} cannot be asked ({e}): {} did it.", session.model)),
                None => give_back(&mut agent, format!("{model} runs elsewhere, and no provider is set up: {} did it.", session.model)),
            }
            return agent;
        }
        let list = self.engine.list().await.map(|l| l.models).unwrap_or_default();
        let Some(wished) = list.iter().find(|m| m.id == model) else {
            give_back(&mut agent, format!("{model} is not on this computer any more: {} did it.", session.model));
            return agent;
        };
        if wished.state == "loaded" {
            return agent;
        }
        match self.engine.fits_beside(&model).await {
            Ok(Some(true)) => {
                if let Err(e) = self.load_for(&session.id, &model).await {
                    give_back(&mut agent, format!("{model} could not be loaded ({e}): {} did it.", session.model));
                } else {
                    agent.note = Some(format!("{model} was loaded beside {}.", session.model));
                }
            }
            _ => {
                let main_ms = list.iter().find(|m| m.id == session.model).and_then(|m| m.loads_in_ms);
                let swap_ms = wished.loads_in_ms.zip(main_ms).map(|(a, b)| a + b);
                let at_most = (self.settings.value::<f64>("agents.swapAtMost").unwrap_or(30.0) * 1000.0) as u64;
                match swap_ms {
                    Some(ms) if ms <= at_most => match self.load_for(&session.id, &model).await {
                        Ok(()) => agent.note = Some(format!("{model} did not fit beside {}: they were swapped (about {} s of loading).", session.model, ms.div_ceil(1000))),
                        Err(e) => give_back(&mut agent, format!("{model} could not be loaded ({e}): {} did it.", session.model)),
                    },
                    Some(ms) => give_back(&mut agent, format!("{model} does not fit beside {}, and swapping them would take about {} s: {} did it.", session.model, ms.div_ceil(1000), session.model)),
                    None => give_back(&mut agent, format!("{model} does not fit beside {}, and has not been loaded before to know how long a swap takes: {} did it.", session.model, session.model)),
                }
            }
        }
        agent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trials_are_note_20s_and_note_21s_and_their_answers_are_checked_as_there() {
        assert_eq!(PIECES.iter().filter(|(m, _)| *m == FAST).count(), 6);
        assert_eq!(PIECES.iter().filter(|(m, _)| *m == EYES).count(), 6);
        assert!(COPYING[0].1.right("apple\nbanana\ncherry\nmango\npear") && !COPYING[0].1.right("apple, banana, cherry, mango, pear"));
        assert!(COPYING[0].1.right("- apple\n- banana\n- cherry\n- mango\n- pear"));
        assert!(COPYING[4].1.right("3") && COPYING[4].1.right("There are 3.") && !COPYING[4].1.right("0"));
        assert!(COPYING[6].1.right("50.50") && COPYING[6].1.right("50.5") && !COPYING[6].1.right("49.5"));
        assert!(COPYING[7].1.right("```json\n{\"name\": \"Ada\", \"age\": 36}\n```") && !COPYING[7].1.right("{\"name\": \"Ada\"}"));
        assert!(COPYING[8].1.right("four three two one.") && COPYING[1].1.right("Ana, Bo, Cleo, Dev"));
        let tried = Chooses { listed: 17, moved: 16, of: 18, tried_at: 0 };
        assert!(tried.passed() && !Chooses { moved: 15, ..tried.clone() }.passed());
        let (messages, shape) = choosing(&[("a".into(), "the fastest.".into()), ("b".into(), "the most careful.".into())], "Sort these.");
        assert!(messages[1]["content"].as_str().unwrap().contains("- a: the fastest.\n- b: the most careful."));
        assert_eq!(shape["properties"]["model"]["enum"], json!(["a", "b"]));
        // Told only three: the fastest, the most careful, one that reads images.
        let m = |id: &str, images: bool| Member { id: id.into(), label: String::new(), takes_images: images, loaded: false, elsewhere: false, chooses: None, copies: None };
        let roster = [m("tiny", false), m("small", false), m("eyes", true), m("mid", false), m("big", false)];
        assert_eq!(told_of(&roster).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["tiny", "big", "eyes"]);
        assert_eq!(told_of(&roster[..1]).len(), 1);
    }
}
