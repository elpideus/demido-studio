//! Running a turn: what the person wrote goes to the model, and its answer comes back piece by piece.
//!
//! The core runs the turn, not the window (DECISIONS L2). `say` writes down what was said, starts the answer
//! and returns at once. The answer is then written in the background: told piece by piece as news that is
//! not kept (`message.delta`), and stored whole when it is complete (`message.done`). A window that closes
//! mid-answer loses nothing, and one that opens late is given what was written until then. An answer that is being
//! written has one owner (`live`), which stores it however it ends: broken off, stopped, or with Demido itself.
//!
//! The prompt always begins with the same instructions and then has the conversation, oldest first, only
//! ever added to (L4). The runtime keeps what it has read of a prompt, so an unchanged beginning is not read
//! again: each turn costs the new words, not the whole conversation.
//!
//! Thinking (brief 4.9) is a choice of the session: off, on, or one of the model's own levels, for the models
//! the runtime says can think. It is off unless the person turns it on (L6): measured, it costs seconds and
//! on easy requests buys nothing. A thought that runs long can be ended from outside ("Answer now"), and
//! the model then goes on to its answer.
//!
//! A conversation that nears what the model can hold is made shorter (brief 4.15): the model writes a short
//! account of the older part, and from then on it is given that account in place of those messages. The
//! messages stay in the session for the person to read. It happens by itself before a turn that would not
//! fit comfortably, and by hand whenever the person asks. How long a conversation is, is not asked of
//! anyone: the runtime said how many tokens the last turn was, and that is counted on from.
//!
//! Before an answer is written, the model is asked whether it needs a tool, and work can be split into
//! tasks that Demido walks one by one. That part is in `turn.rs`, with what was measured to shape it.
//!
//! A session's model may run elsewhere (`provider/model`, see `providers`): the turn is the same, and only
//! the asking goes to the provider. A model elsewhere is not loaded; it is checked (chosen, key kept, the
//! month's limit not reached) instead. A model run by a program on this computer (Claude Code, OpenCode) is
//! given the message and watched: its turn is in `program.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::engine::{Answer, Engine, Piece, ThoughtEnded};
use crate::events::EventLog;
use crate::permissions::{self, Level, Said};
use crate::providers::own;
use crate::sessions::{Change, Message, Session, Sessions, Summary, title_from};
use crate::settings::Settings;
use crate::stopping::unless_stopped;
use crate::tools;
use crate::{Error, Result};

mod agents;
mod apps;
mod ask;
mod charts;
mod desk;
pub mod dictation;
mod external;
pub mod live;
mod look;
pub mod made;
mod mail;
pub mod naming;
mod notes;
mod obeyed;
mod program;
mod program_tools;
mod sight;
pub mod tools_look;
pub use sight::{Seer, Seers};
mod trial;
mod turn;
mod window;

use live::{Phase, Place};

/// What every model is told first, in every session. The answer style of the brief (4.14): the answer
/// first, short, like a manual. What the person asks for goes before it: asked for one sentence, a small model gave
/// steps too, because this spoke of them. Kept short itself, and it never changes within a session.
pub const INSTRUCTIONS: &str = "Answer first. Then numbered steps, only if steps are needed. One idea per sentence. Exact values with units. No filler, no praise. Do not repeat the question. If the person says how to answer, do that instead.";

/// What the model is told when it writes the account that will stand for the older part of a conversation.
///
/// The order is the point. The conversation comes first, fenced off as material; what to do with it comes
/// after it. Measured on the two test models (`core/dev/account-trial.py`, research note 13): told what to do
/// first and then shown the conversation, they went on with the conversation and kept 1 and 3 of 15 facts.
/// Told last, they kept 13 and 14.
pub const ACCOUNT_ROLE: &str = "You write notes on conversations. You never continue or answer them.";
pub const ACCOUNT_INSTRUCTIONS: &str = "Above is a conversation between a person and a model. Do not continue it and do not answer it. Write notes on it for someone who takes over: who the person is, what they want, every fact and number they gave, what was decided, and what is still open. Short lines.";

/// An account may be this long, in tokens.
const ACCOUNT_AT_MOST: u64 = 400;
/// When a conversation is made shorter, the newest messages stay word for word: about this share of the
/// size at which it is made shorter.
const KEPT_WORD_FOR_WORD: f64 = 0.4;

/// How much of what the model can hold a session is using.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct ContextUse {
    /// About how many tokens the next prompt will be. From the runtime's own count of the last turn, plus
    /// an estimate for what was said since.
    pub used: u64,
    /// How many tokens the model is loaded with room for.
    pub limit: u64,
    /// At this many, the older part of the conversation is replaced by an account.
    pub compact_at: u64,
    /// Whether that happens by itself.
    pub auto: bool,
}

fn stopped_while_loading() -> Error {
    Error::Stopped("Stopped while its model was being loaded.".into())
}

/// About how many tokens a text is, when nothing has counted it. On the generous side.
fn roughly(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(3)
}

/// Pieces of an answer are gathered and passed on about this often: often enough to read as writing,
/// not so often that the window does nothing else.
const TELL_EVERY: Duration = Duration::from_millis(33);

/// What `say` gives back at once: what the person said, and the answer that is now being written.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = SessionTurn)]
pub struct Turn {
    pub said: Message,
    /// Empty and `answering` at this moment. Its text arrives as `message.delta` news and is stored at `message.done`.
    pub answer: Message,
}

pub struct Chat {
    sessions: Arc<Sessions>,
    engine: Arc<Engine>,
    events: Arc<EventLog>,
    settings: Arc<Settings>,
    /// What time and what day it is. A test gives its own.
    clock: tools::Clock,
    /// The sessions that are being answered right now, or made shorter: what each is doing (`live`).
    turns: Mutex<HashMap<String, Arc<live::Live>>>,
    /// Set when Demido is stopping: no answer is begun from then on.
    closing: AtomicBool,
    /// The uses of a tool that are waiting for the person's yes, by session. One at a time in a session.
    asking: Mutex<HashMap<String, Waiting>>,
    /// The answers the person let go past the ceiling for one answer (U47): not asked again.
    beyond: Mutex<std::collections::HashSet<String>>,
    /// The plans waiting for the person's yes, by session.
    plans: Mutex<HashMap<String, PlanWaiting>>,
    /// Files that other programs obey which the person said a program's own tool may change, by answer, until it has.
    yes_to: Mutex<HashMap<String, HashSet<std::path::PathBuf>>>,
    /// The tools the person said need not ask again, by session, each with what it was then (`as_it_is`). Kept while Demido
    /// runs, and no longer.
    granted: Mutex<HashMap<String, HashMap<String, String>>>,
    /// The trials of models running now (L30), each with how to stop it.
    trials: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// The mail each session's model was last shown, as numbered for `read_mail` (Y16): account, mailbox, UID.
    mail_listed: Mutex<HashMap<String, Vec<crate::email::Summary>>>,
    /// How many turns were begun: a trial Demido started by itself gives way when this moves.
    turns_started: std::sync::atomic::AtomicU64,
    /// The sessions being named now (S13), each with how to stop it: it gives way to whatever is said.
    naming_stops: Mutex<Vec<std::sync::Weak<AtomicBool>>>,
    /// How naming the older sessions stands.
    naming_older: Mutex<naming::Naming>,
    /// Sessions written in by a loop of Demido's own that wants text back (a script for the chart, M28): their
    /// model is offered no tools while it runs.
    bare: Mutex<HashSet<String>>,
    /// The sandbox this computer has for running programs, found once.
    /// Replaced when the person sets one up (Windows).
    sandbox: std::sync::RwLock<crate::sandbox::Sandbox>,
    /// Where folders are saved before a program runs in them.
    kept_in: std::path::PathBuf,
    /// The one way a model reads from the internet.
    web: Arc<crate::web::Web>,
    /// The browser a model drives (DECISIONS Z), when Demido has one.
    browser: Option<Arc<crate::browser::Browser>>,
    /// The person's mail (DECISIONS Y), when Demido has it.
    mail: Option<Arc<crate::email::Mail>>,
    /// The person's own chat accounts (DECISIONS G28), when Demido has them.
    linked: Option<Arc<crate::linked::Linked>>,
    /// Where schedules a model makes are kept (DECISIONS J13).
    schedules: Option<Arc<crate::schedules::Schedules>>,
    /// The person's characters (DECISIONS E).
    characters: Option<Arc<crate::characters::Characters>>,
    /// The tools the person installed (DECISIONS C6).
    packages: Option<Arc<crate::packages::Packages>>,
    /// The servers models started (brief 4.26, DECISIONS T32), when Demido has them.
    servers: Option<Arc<crate::servers::Servers>>,
    /// The themes the person added (DECISIONS I7): a model can add one when asked.
    themes: Option<Arc<crate::themes::Themes>>,
    /// The pictures the person added as wallpapers (DECISIONS I12): a model can add one when asked.
    wallpapers: Option<Arc<crate::wallpaper::Pictures>>,
    /// The person's apps (DECISIONS I14): a model can make or change one when asked.
    apps: Option<Arc<crate::apps::Apps>>,
    /// The windows of Demido that are open (DECISIONS I42): what a model arranges for the person who asked from one.
    desk: Option<Arc<crate::desk::Desk>>,
    /// From which window what waits to be sent was sent, by its id: kept in memory only, so that what is said after a
    /// restart was said from none. It is still said when that window's browser was signed out, but moves no window then
    /// (`Desk::signed_out`).
    queued_at: Mutex<HashMap<String, String>>,
    /// Changes to the window (DECISIONS I21): a model finds, reads and changes its parts when the person asks. Set by
    /// the server.
    adapt: std::sync::OnceLock<Arc<crate::adapt::Adapt>>,
    /// The places and vaults (DECISIONS I8 to I11): the person's notes, as a model's memory.
    vaults: Option<Arc<crate::vaults::Vaults>>,
    /// Where the whole of what programs printed is kept, a folder for each session.
    outputs: std::path::PathBuf,
    /// Where the pictures people give with their messages are kept, a folder for each session (L27).
    pictures: std::path::PathBuf,
    /// Models elsewhere, and the keys for them. `None` in a test that has none.
    providers: Option<Arc<crate::providers::Providers>>,
    /// Where this server answers, for a program's approval tool. Set when the server starts.
    address: std::sync::OnceLock<String>,
    /// The turns programs are running now, by the token their approval tool carries.
    programs_live: Mutex<HashMap<String, program::Live>>,
    /// Where a program works for a session without a folder: a folder of its own for each session.
    programs_in: std::path::PathBuf,
}

/// A conversation with a model elsewhere is given at most this many tokens of it, however much the model
/// can hold: each turn sends the whole of it again, and is paid for.
const REMOTE_MOST_IN_VIEW: u64 = 200_000;

/// About what a picture takes of a model's room, in tokens (Anthropic's own reckoning for a picture of about a
/// million pixels is 1,334; local models take 256 to 1,000): enough to make a conversation shorter in time.
pub(crate) const PICTURE_TOKENS: u64 = 1_200;

/// The most a picture given with a message may be: what Anthropic takes for one, the strictest provider.
const PICTURE_AT_MOST: usize = 5 * 1024 * 1024;

/// What a picture is, by its first bytes: never by what the window says it is.
fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// A message's text with its pictures, as models take them (the OpenAI form, which the runtime, OpenRouter and
/// Gemini read; Anthropic's is made from it): the text first, then each picture as a `data:` address.
fn with_pictures(text: Value, pictures: &[(String, Vec<u8>)]) -> Value {
    use base64::Engine;
    if pictures.is_empty() {
        return text;
    }
    let mut parts = vec![json!({ "type": "text", "text": text })];
    for (mime, bytes) in pictures {
        parts.push(json!({ "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)) } }));
    }
    Value::Array(parts)
}

/// Makes the messages of a request take turns, the person's first: neighbours of one side become one message, with a
/// blank line between them, and where the model's would come first after what it is told, a short line of the
/// person's goes before it. An answer that was stopped before its first word is left out of what the model is given,
/// so two messages of the person follow each other; and after a conversation was made shorter, the first message left
/// may be the model's. The templates of some models refuse either, and would refuse every later turn of that session.
/// What it does rests only on the messages themselves, so the beginning of a prompt stays as it was (L4).
fn taking_turns(messages: Vec<Value>) -> Vec<Value> {
    fn parts_of(content: Value) -> (String, Vec<Value>) {
        match content {
            Value::Array(parts) => {
                let (texts, others): (Vec<Value>, Vec<Value>) = parts.into_iter().partition(|p| p["type"] == "text");
                (texts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n\n"), others)
            }
            Value::String(text) => (text, Vec::new()),
            _ => (String::new(), Vec::new()),
        }
    }
    let mut out: Vec<Value> = Vec::with_capacity(messages.len());
    for mut m in messages {
        if m["role"] == "assistant" && out.last().is_none_or(|before| before["role"] == "system") {
            out.push(json!({ "role": "user", "content": "(The conversation goes on from here.)" }));
        }
        match out.last_mut().filter(|before| before["role"] == m["role"] && before["role"] != "system" && before["tool_calls"].is_null() && m["tool_calls"].is_null()) {
            Some(before) => {
                let ((said, mut with), (more, more_with)) = (parts_of(before["content"].take()), parts_of(m["content"].take()));
                with.extend(more_with);
                let text = json!([said, more].iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("\n\n"));
                before["content"] = if with.is_empty() { text } else { Value::Array(std::iter::once(json!({ "type": "text", "text": text })).chain(with).collect()) };
            }
            None => out.push(m),
        }
    }
    out
}

/// The picture of the page after the newest of a request's steps that took one, put with that step's result (Z22).
/// `from`: where the request's messages start (the request, then each step's call and result); `picture`: a picture's
/// bytes by its name.
fn page_picture_into(steps: &[tools::Step], messages: &mut [Value], from: usize, picture: impl Fn(&str) -> Option<Vec<u8>>) {
    let shown: Vec<&tools::Step> = steps.iter().filter(|s| s.state != "running" && s.state != "waiting").collect();
    let Some(i) = shown.iter().rposition(|s| s.picture.is_some() && tools::of_the_browser(&s.tool)) else { return };
    let Some(bytes) = shown[i].picture.as_deref().and_then(&picture) else { return };
    let Some(m) = messages.get_mut(from + 2 + 2 * i) else { return };
    let Some(text) = m["content"].as_str().map(str::to_string) else { return };
    m["content"] = with_pictures(json!(format!("{text}\n\nWith it, a picture of the page as the browser showed it then.")), &[("image/jpeg".to_string(), bytes)]);
}

#[cfg(test)]
mod turns_taken {
    use super::*;

    fn said(role: &str, content: Value) -> Value {
        json!({ "role": role, "content": content })
    }

    #[test]
    fn neighbours_of_one_side_become_one_and_the_person_comes_first() {
        let shape = |messages: Vec<Value>| taking_turns(messages).iter().map(|m| (m["role"].as_str().unwrap().to_string(), m["content"].clone())).collect::<Vec<_>>();
        // An answer stopped before its first word was left out between these two.
        let two = shape(vec![said("system", json!("be brief")), said("user", json!("One?")), said("user", json!("Two?")), said("assistant", json!("Two."))]);
        assert_eq!(two, [("system".to_string(), json!("be brief")), ("user".into(), json!("One?\n\nTwo?")), ("assistant".into(), json!("Two."))]);
        // After it was made shorter, the first one left is the model's.
        let shorter = shape(vec![said("system", json!("in short: …")), said("assistant", json!("Yes.")), said("user", json!("And then?"))]);
        assert_eq!(shorter.iter().map(|(role, _)| role.as_str()).collect::<Vec<_>>(), ["system", "user", "assistant", "user"]);
        // The pictures of both stay, after the text of both.
        let picture = |n: u8| json!({ "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{n}") } });
        let seen =
            shape(vec![said("user", json!([{ "type": "text", "text": "This" }, picture(1)])), said("user", json!("or")), said("user", json!([{ "type": "text", "text": "that?" }, picture(2)]))]);
        assert_eq!(seen, [("user".to_string(), json!([{ "type": "text", "text": "This\n\nor\n\nthat?" }, picture(1), picture(2)]))]);
        // What takes turns already is left as it is, to the letter: its beginning was read before.
        let fine = vec![said("system", json!("be brief")), said("user", json!("One?")), said("assistant", json!("One."))];
        assert_eq!(taking_turns(fine.clone()), fine);
    }
}

#[cfg(test)]
mod page_pictures {
    use super::*;

    #[test]
    fn only_the_newest_page_picture_goes_with_its_steps_result() {
        let step =
            |tool: &str, picture: Option<&str>| tools::Step { tool: tool.into(), state: "done".into(), result: format!("{tool} gave"), picture: picture.map(str::to_string), ..tools::Step::default() };
        let steps = vec![step("open_page", Some("a.jpg")), step("press", Some("b.jpg")), step("read_file", None)];
        let words = turn::Words::request("look at the page");
        let mut messages = vec![json!({ "role": "system", "content": "be brief" })];
        messages.extend(turn::request_messages("look at the page", &steps, &turn::End::Answer, &words));
        page_picture_into(&steps, &mut messages, 1, |name| Some(name.as_bytes().to_vec()));
        // The press's result (the request, then a call and a result for each step: its result is the fifth after it).
        let with = &messages[1 + 4]["content"];
        assert!(with[0]["text"].as_str().unwrap().contains("press gave") && with[0]["text"].as_str().unwrap().ends_with("a picture of the page as the browser showed it then."), "{with}");
        assert_eq!(with[1]["image_url"]["url"], json!(format!("data:image/jpeg;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"b.jpg"))));
        // Only that one: the first page's result stays text.
        assert!(messages[1 + 2]["content"].is_string());
        assert_eq!(messages.iter().filter(|m| m["content"].is_array()).count(), 1);
    }
}

/// Of the outputs a session's programs printed, the newest this many are kept.
const OUTPUTS_KEPT: usize = 50;

/// The saved folders of a session that are kept: the newest ones. An older run of a program can then no
/// longer be undone.
const SAVED_FOLDERS_KEPT: usize = 10;

/// A plan waiting for the person's yes (DECISIONS L26): its tasks, as the model listed them.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct PlanProposal {
    pub session_id: String,
    /// The answer that will carry it out.
    pub message_id: String,
    pub steps: Vec<String>,
    /// When it was shown, in milliseconds since 1970.
    pub asked_at: i64,
}

/// A plan as the person agreed to it: its tasks, and for each the model they chose for it, if they chose one (O20).
type Agreed = (Vec<String>, Vec<Option<String>>);

/// A plan that is waiting, and the way to answer it: the tasks to do, or nothing to stop.
struct PlanWaiting {
    proposal: PlanProposal,
    answer: Option<tokio::sync::oneshot::Sender<Option<Agreed>>>,
}

/// A use of a tool that is waiting, and the way to answer it.
struct Waiting {
    request: permissions::Request,
    answer: Option<tokio::sync::oneshot::Sender<Said>>,
}

/// How a turn goes: a new request, or one task of the last answer done again (L33).
enum How {
    Say { plan: bool, watched: bool },
    Again { task: String, said: String },
}

impl Chat {
    pub fn new(sessions: Arc<Sessions>, engine: Arc<Engine>, events: Arc<EventLog>, settings: Arc<Settings>) -> Self {
        Self {
            sessions,
            engine,
            events,
            settings,
            clock: tools::here,
            turns: Mutex::default(),
            closing: AtomicBool::new(false),
            asking: Mutex::default(),
            beyond: Mutex::default(),
            plans: Mutex::default(),
            yes_to: Mutex::default(),
            granted: Mutex::default(),
            trials: Mutex::default(),
            turns_started: std::sync::atomic::AtomicU64::new(0),
            naming_stops: Mutex::default(),
            naming_older: Mutex::default(),
            bare: Mutex::default(),
            // Looked for where the server starts, once (`with_sandbox`): looking starts a program.
            sandbox: std::sync::RwLock::new(crate::sandbox::Sandbox::not_looked_for()),
            kept_in: std::env::temp_dir().join("demido-saved-folders"),
            // Keeps nothing on disk until the server says where (`with_web`).
            web: Arc::new(crate::web::Web::new(None)),
            browser: None,
            mail_listed: Mutex::default(),
            mail: None,
            linked: None,
            schedules: None,
            characters: None,
            packages: None,
            servers: None,
            themes: None,
            wallpapers: None,
            apps: None,
            desk: None,
            queued_at: Mutex::default(),
            adapt: std::sync::OnceLock::new(),
            vaults: None,
            outputs: std::env::temp_dir().join("demido-outputs"),
            pictures: std::env::temp_dir().join("demido-pictures"),
            providers: None,
            address: std::sync::OnceLock::new(),
            programs_live: Mutex::default(),
            programs_in: std::env::temp_dir().join("demido-programs"),
        }
    }

    /// The same, giving a program a folder under `place` for each session that has none.
    pub fn keeping_programs_in(mut self, place: std::path::PathBuf) -> Self {
        // What turns that a crash ended left behind: the addresses in it lead nowhere any more.
        let _ = std::fs::remove_dir_all(place.join(program::ASKING));
        self.programs_in = place;
        self
    }

    /// The same, able to ask models elsewhere, with the keys their vault keeps.
    pub fn with_providers(mut self, providers: Arc<crate::providers::Providers>) -> Self {
        self.providers = Some(providers);
        self
    }

    /// Whether the vault is locked, so that what needs a provider's key would wait (U43).
    pub fn vault_locked(&self) -> bool {
        self.providers.as_ref().is_some_and(|p| p.vault().is_locked())
    }

    fn providers(&self) -> Result<&Arc<crate::providers::Providers>> {
        self.providers.as_ref().ok_or_else(|| Error::Invalid("This Demido cannot ask models elsewhere.".into()))
    }

    /// Whether a model is asked with a key from the vault.
    pub(crate) fn needs_a_key(&self, model: &str) -> bool {
        match own::parts(model) {
            Some((server, _)) => self.providers.as_ref().is_some_and(|p| p.own().has_a_key(server)),
            None => crate::providers::split(model).is_some(),
        }
    }

    /// Whether the server of the person's own that a model is on answers now, for work that can as well be done later.
    /// `Err`: why not. Any other model has none to ask.
    pub(crate) async fn its_server_answers(&self, model: &str) -> std::result::Result<(), String> {
        match &self.providers {
            Some(p) => p.own().answers(model).await,
            None => Ok(()),
        }
    }

    /// What keeps a model from being asked at all, for work with nobody there to see it refused (J19): it is not here any
    /// more, or the month's money is spent. Anything else is known only by asking.
    pub(crate) async fn cannot_be_asked(&self, model: &str) -> Option<(crate::schedules::Why, String)> {
        use crate::schedules::Why;
        let Some((def, _)) = crate::providers::split(model) else {
            let models = self.engine.list().await.ok()?.models;
            return (!models.iter().any(|m| m.id == model)).then(|| (Why::Model, format!("Its model, {model}, is not on this computer any more. Choose another for it.")));
        };
        let providers = self.providers.as_ref()?;
        if providers.chosen_one(model).ok()?.is_none() {
            return Some((Why::Model, format!("Its model, {model}, is not among those you chose any more. Choose another for it.")));
        }
        if def.id == own::OWN { None } else { providers.spent_out(model).map(|said| (Why::Limit, said)) }
    }

    /// The text with every key Demido keeps taken out.
    pub(crate) fn hide(&self, text: &str) -> String {
        match &self.providers {
            Some(p) => p.vault().hide_in(text),
            None => text.to_string(),
        }
    }

    /// Whether the text holds a key Demido keeps.
    pub(crate) fn holds_a_key(&self, text: &str) -> bool {
        self.providers.as_ref().is_some_and(|p| p.vault().holds_one(text))
    }

    /// Makes a session's model ready: loads one on this computer, checks one elsewhere and its account. While the
    /// session is being answered, a stop ends the waiting.
    async fn ready(&self, session: &Session) -> Result<()> {
        if crate::providers::split(&session.model).is_some() {
            if let Some(live) = self.running_in(&session.id) {
                live.asks(&session.model);
            }
            self.providers()?.ready(&session.model, session.account.as_deref()).map(|_| ())
        } else {
            self.load_for(&session.id, &session.model).await
        }
    }

    /// Whether a session's model could be asked now, as far as that can be said at once: it is on this computer, or it
    /// is chosen, with a key and room under the month's limit.
    fn can_be_asked(&self, session: &Session) -> Result<()> {
        if crate::providers::split(&session.model).is_some() {
            return self.providers()?.ready(&session.model, session.account.as_deref()).map(|_| ());
        }
        if !self.engine.is_here(&session.model) {
            return Err(Error::NotFound(format!("The model of this session, \"{}\", is not on this computer any more. Choose another one for it.", session.model)));
        }
        Ok(())
    }

    /// Loads a model on this computer for a session. While the session is being answered, the windows are told when that
    /// takes a moment, and a stop ends it at once: the load too, unless someone else waits for the same model.
    async fn load_for(&self, session_id: &str, model: &str) -> Result<()> {
        let Some(live) = self.running_in(session_id) else { return self.engine.load(model).await.map(|_| ()) };
        live.asks(model);
        let mut loading = std::pin::pin!(self.engine.load(model));
        // One that is loaded is ready in a few milliseconds, and nothing is told of that.
        tokio::select! {
            done = &mut loading => return done.map(|_| ()),
            _ = tokio::time::sleep(Duration::from_millis(150)) => live.does(Phase::Loading, None),
        }
        unless_stopped(&live.stop, loading).await.unwrap_or_else(|| Err(stopped_while_loading())).map(|_| ())
    }

    /// Loads a model on this computer for work that `stop` ends.
    async fn load_unless_stopped(&self, model: &str, stop: &AtomicBool) -> Result<()> {
        unless_stopped(stop, self.engine.load(model)).await.unwrap_or_else(|| Err(stopped_while_loading())).map(|_| ())
    }

    /// Asks a session's model, wherever it runs. A provider's cost is counted against the answer being written.
    ///
    /// A model on this computer is loaded again when it was unloaded meanwhile: the person may take an hour to say yes
    /// to a tool, and a model nobody uses does not stay in memory that long. Only for an answer that is being written:
    /// nothing loads a model for work of Demido's own.
    pub(crate) async fn ask(&self, session: &Session, mut body: Value, stop: &AtomicBool, heard: &mut (dyn FnMut(Piece) + Send)) -> Result<Answer> {
        if let Value::Array(messages) = body["messages"].take() {
            body["messages"] = Value::Array(taking_turns(messages));
        }
        let live = self.running_in(&session.id);
        // While the conversation is made shorter, that is what the person is told, whatever the model does for it.
        let within = live.as_ref().map(|l| l.phase()).filter(|p| *p == Phase::Shortening);
        let does = |phase: Phase, note: Option<&str>| {
            if let Some(live) = &live {
                live.does(within.unwrap_or(phase), note);
            }
        };
        if let Some(live) = &live {
            live.asks(&session.model);
        }
        let here = crate::providers::split(&session.model).is_none();
        let stopped = || Ok(Answer { stopped: true, ..Answer::default() });
        if here && live.is_some() {
            match unless_stopped(stop, self.engine.is_loaded(&session.model)).await {
                Some(true) => {}
                Some(false) => match self.load_for(&session.id, &session.model).await {
                    // Not when it was the model that was unloaded: the person is told why there is no answer.
                    Err(Error::Stopped(_)) if stop.load(Ordering::Relaxed) => return stopped(),
                    loaded => loaded?,
                },
                None => return stopped(),
            }
        }
        let answer = live.as_ref().and_then(|l| l.answer());
        if !here && let Some(answer) = answer.as_deref() {
            self.within_ceiling(session, answer, &body, stop).await?;
        }
        does(Phase::Waiting, None);
        let mut heard = |piece: Piece| {
            match &piece {
                Piece::Begun => does(Phase::Reading, None),
                Piece::Busy(why) => does(Phase::Retrying, Some(why)),
                _ => {}
            }
            let said = matches!(piece, Piece::Text(_) | Piece::Thought(_));
            heard(piece);
            // Whoever writes the answer itself has said so by now. For the rest, the model is at work.
            if said && let Some(live) = &live {
                live.has_begun();
            }
        };
        if here {
            return self.engine.answer(&session.model, body, stop, &mut heard).await;
        }
        let asking = crate::providers::For { session: Some(&session.id), message: answer.as_deref(), account: session.account.as_deref() };
        self.providers()?.answer(&session.model, body, stop, &mut heard, asking).await
    }

    /// The ceiling for one answer (DECISIONS U47): before a request to a paid model would take the answer past it, the
    /// person is asked, as for a tool; their yes holds for the rest of that answer, their no stops it.
    async fn within_ceiling(&self, session: &Session, answer: &str, body: &Value, stop: &AtomicBool) -> Result<()> {
        let Some(ceiling) = self.settings.value::<String>("providers.answerLimit").ok().and_then(|v| v.parse::<f64>().ok()) else { return Ok(()) };
        let providers = self.providers()?;
        let Some(at_least) = providers.least_cost(&session.model, body) else { return Ok(()) };
        if self.beyond.lock().unwrap_or_else(|e| e.into_inner()).contains(answer) {
            return Ok(());
        }
        let so_far = providers.spent_on(answer)?;
        if so_far + at_least <= ceiling {
            return Ok(());
        }
        let mut args = serde_json::Map::new();
        for (k, v) in [("model", json!(session.model)), ("so_far_usd", json!(so_far)), ("at_least_usd", json!(at_least)), ("ceiling_usd", json!(ceiling))] {
            args.insert(k.into(), v);
        }
        let what = format!("Go on with this answer past ${ceiling:.2}: it has cost ${so_far:.2} so far, and the next request to {} costs at least ${at_least:.2}", session.model);
        let why = "You asked to be asked before one answer costs more than this (Settings: \"Ask me before one answer costs more than\"). Your yes is for the rest of this answer.".to_string();
        let said = self.ask_person(session, answer, "spend_more", &args, tools::Reach::Nothing, why, true, stop, Some(what)).await?;
        if said == crate::permissions::Said::No {
            return Err(Error::Invalid(format!("Not sent: this answer would cost more than ${ceiling:.2}, the most you set for one answer, and you said no.")));
        }
        self.beyond.lock().unwrap_or_else(|e| e.into_inner()).insert(answer.to_string());
        Ok(())
    }

    /// What thinking can be set to for a model, besides off: as its runtime or its provider says. `None`
    /// until a model on this computer has been loaded once, and for one whose server does not say.
    pub async fn thinking_choices(&self, model: &str) -> Result<Option<Vec<String>>> {
        if crate::providers::split(model).is_some() {
            return Ok(self.providers()?.chosen_one(model)?.filter(|m| !m.unknown.iter().any(|u| u == "thinking")).map(|m| m.thinking));
        }
        Ok(self.engine.list().await?.models.into_iter().find(|m| m.id == model).and_then(|m| m.thinking))
    }

    /// The same, keeping the pictures people give with their messages under `place`.
    pub fn keeping_pictures_in(mut self, place: std::path::PathBuf) -> Self {
        self.pictures = place;
        self
    }

    /// Keeps a picture a person gives a session, before the message it goes with is sent (L27). Only a PNG,
    /// JPEG, WebP or GIF, by what its bytes say it is, and at most 5 MB, as every provider takes.
    pub fn keep_picture(&self, session_id: &str, bytes: &[u8]) -> Result<crate::sessions::Picture> {
        self.sessions.get(session_id)?;
        let mime = picture_kind(bytes).ok_or_else(|| Error::Invalid("Only a PNG, JPEG, WebP or GIF picture can be given here.".into()))?;
        if bytes.len() > PICTURE_AT_MOST {
            return Err(Error::Invalid(format!("A picture can be at most 5 MB; this one is {:.1} MB.", bytes.len() as f64 / 1e6)));
        }
        let picture = crate::sessions::Picture { id: uuid::Uuid::now_v7().simple().to_string(), mime: mime.into(), size: bytes.len() as u64, described: None };
        let folder = self.pictures.join(session_id);
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(&picture.id), bytes)?;
        Ok(picture)
    }

    /// A kept picture of a session: its bytes and what it is.
    pub fn picture(&self, session_id: &str, id: &str) -> Result<(Vec<u8>, &'static str)> {
        let gone = || Error::NotFound("There is no such picture in this session.".into());
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(gone());
        }
        let bytes = std::fs::read(self.pictures.join(session_id).join(id)).map_err(|_| gone())?;
        let mime = picture_kind(&bytes).ok_or_else(gone)?;
        Ok((bytes, mime))
    }

    /// What a model that sees wrote of a kept picture (L37), kept beside it so that a picture said again is not
    /// described twice.
    pub(crate) fn description_of(&self, session_id: &str, id: &str) -> Option<crate::sessions::Described> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        std::fs::read(self.pictures.join(session_id).join(format!("{id}.described.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    pub(crate) fn keep_description(&self, session_id: &str, id: &str, described: &crate::sessions::Described) {
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()) {
            let _ = crate::files::write(&self.pictures.join(session_id).join(format!("{id}.described.json")), serde_json::to_vec(described).unwrap_or_default());
        }
    }

    /// Lets go of a session's pictures: when it is deleted.
    pub fn forget_pictures(&self, session_id: &str) {
        if !session_id.is_empty() && !session_id.contains(['/', '\\', '.']) {
            let _ = std::fs::remove_dir_all(self.pictures.join(session_id));
        }
    }

    /// Whether a session's model reads pictures: `Some(false)` when it is known not to, `None` when it is not
    /// known yet (a model on this computer never loaded, or one whose server does not say).
    fn reads_pictures(&self, session: &Session) -> Option<bool> {
        if let Some((d, _)) = crate::providers::split(&session.model) {
            // Claude Code's models all read pictures; OpenCode's depend on the model chosen in it, which Demido
            // cannot tell (DECISIONS L31).
            if d.program {
                return (d.id == "claude-code").then_some(true);
            }
            let model = self.providers.as_ref().and_then(|p| p.chosen_one(&session.model).ok().flatten())?;
            return (!model.unknown.iter().any(|u| u == "images")).then(|| model.takes.iter().any(|t| t == "images"));
        }
        self.engine.sees(&session.model)
    }

    /// The same, keeping the whole of what programs printed under `place`.
    pub fn keeping_outputs_in(mut self, place: std::path::PathBuf) -> Self {
        self.outputs = place;
        self
    }

    /// Keeps the whole of what a program printed, and gives back its id. `None` when it printed nothing, or
    /// when it could not be written down. Only the newest `OUTPUTS_KEPT` of a session are kept.
    pub(crate) fn keep_output(&self, session_id: &str, whole: &str) -> Option<String> {
        if whole.trim().is_empty() {
            return None;
        }
        let (id, dir) = (uuid::Uuid::now_v7().to_string(), self.outputs.join(session_id));
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(dir.join(format!("{id}.txt")), whole).ok()?;
        // The ids are in the order they were made, so the oldest sort first.
        let mut kept: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        kept.sort();
        for old in kept.iter().take(kept.len().saturating_sub(OUTPUTS_KEPT)) {
            let _ = std::fs::remove_file(old);
        }
        Some(id)
    }

    /// The whole of what a program printed in a session, by the id its step holds.
    pub fn output(&self, session_id: &str, id: &str) -> Result<String> {
        // An id is letters, digits and dashes: nothing that could name another file.
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || !session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(crate::Error::NotFound(format!("There is no output \"{id}\".")));
        }
        std::fs::read_to_string(self.outputs.join(session_id).join(format!("{id}.txt")))
            .map_err(|_| crate::Error::NotFound(format!("That output is no longer kept: only the {OUTPUTS_KEPT} newest of a session are.")))
    }

    /// What a change of a session changed, as a diff.
    pub fn change_diff(&self, session_id: &str, change_id: &str) -> Result<String> {
        self.sessions.diff_of(session_id, change_id)?.ok_or_else(|| crate::Error::NotFound("This change was made before Demido kept what changes changed.".into()))
    }

    /// The same, reading from the internet through `web`: the one that keeps what it read, or, in a test,
    /// one that asks a stand-in.
    pub fn with_web(mut self, web: Arc<crate::web::Web>) -> Self {
        self.web = web;
        self
    }

    /// Where sessions and their messages are kept.
    pub fn sessions(&self) -> &Arc<Sessions> {
        &self.sessions
    }

    /// The client that reads from the internet.
    pub fn web(&self) -> &Arc<crate::web::Web> {
        &self.web
    }

    /// The same, with the browser a model drives.
    pub fn with_browser(mut self, browser: Arc<crate::browser::Browser>) -> Self {
        self.browser = Some(browser);
        self
    }

    pub(crate) fn browser(&self) -> Option<&Arc<crate::browser::Browser>> {
        self.browser.as_ref()
    }

    /// The same, with the tools the person installed.
    pub fn with_servers(mut self, servers: Arc<crate::servers::Servers>) -> Self {
        self.servers = Some(servers);
        self
    }

    pub fn servers(&self) -> Option<&Arc<crate::servers::Servers>> {
        self.servers.as_ref()
    }

    pub fn with_packages(mut self, packages: Arc<crate::packages::Packages>) -> Self {
        self.packages = Some(packages);
        self
    }

    pub(crate) fn packages(&self) -> Option<&Arc<crate::packages::Packages>> {
        self.packages.as_ref()
    }

    /// A tool by its name: one of Demido's own, or one the person installed.
    pub(crate) fn named(&self, name: &str) -> Option<&'static tools::Tool> {
        tools::named(name).or_else(|| self.packages.as_ref().and_then(|p| p.tool(name)))
    }

    /// Offers a session's model no tools, or its tools again (M28): for a loop of Demido's own that wants the
    /// answer itself, where a small model offered tools would use them instead (Granite 3.3 wrote its strategies
    /// into the person's notes).
    pub fn without_tools(&self, session_id: &str, bare: bool) {
        let mut all = self.bare.lock().unwrap_or_else(|e| e.into_inner());
        if bare {
            all.insert(session_id.to_string());
        } else {
            all.remove(session_id);
        }
    }

    /// Every tool a session is offered: Demido's own as the settings and the session allow, and the installed
    /// ones whose reach the session has (a folder for those that ask for one, the internet for those that read it).
    pub(crate) fn offer(&self, session: &Session, may_plan: bool) -> Vec<&'static tools::Tool> {
        self.offer_to(session, may_plan, self.at_a_window(session))
    }

    /// The same, said whether the person is at a window of Demido.
    fn offer_to(&self, session: &Session, may_plan: bool, at_a_window: bool) -> Vec<&'static tools::Tool> {
        if self.bare.lock().unwrap_or_else(|e| e.into_inner()).contains(&session.id) {
            return Vec::new();
        }
        let has_folder = session.folder.is_some();
        let mut all = tools::offered_all(has_folder, may_plan, self.internet(), self.artifacts(has_folder), self.browsing(), self.mail_account().is_some(), !self.others_in_folder(session).is_empty());
        // A schedule is made from a person's own session: never from a schedule's run, which would then make more.
        if self.schedules.is_some() && session.schedule_id.is_none() {
            let at = all.iter().position(|t| t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            all.extend(tools::named(tools::SCHEDULE));
            let made = all.pop().expect("just put there");
            all.insert(at, made);
        }
        // The person's notes, before the tools that end a request, where a vault is the models' (I11).
        if self.notes_vault().is_some() {
            let at = all.iter().position(|t| t.name == tools::SCHEDULE || t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            let notes: Vec<&'static tools::Tool> = [tools::SEARCH_NOTES, tools::READ_NOTE, tools::WRITE_NOTE, tools::ADD_TO_NOTE].iter().filter_map(|n| tools::named(n)).collect();
            all.splice(at..at, notes);
        }
        // A theme, from a person's own session where Demido keeps themes (I7): never from a schedule's run.
        if self.themes.is_some() && session.schedule_id.is_none() {
            let at = all.iter().position(|t| t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            for name in [tools::SET_WALLPAPER, tools::INSTALL_THEME] {
                if let Some(tool) = tools::named(name) {
                    all.insert(at, tool);
                }
            }
        }
        // Demido's own window, changed when the person asks (I21): from a person's own session, never a schedule's run,
        // where this Demido has its window's source.
        if session.schedule_id.is_none() && self.adapt().is_some_and(|a| a.source().is_some()) {
            let at = all.iter().position(|t| t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            let window: Vec<&'static tools::Tool> = [tools::FIND_IN_WINDOW, tools::READ_WINDOW_FILE, tools::CHANGE_WINDOW].iter().filter_map(|n| tools::named(n)).collect();
            all.splice(at..at, window);
        }
        // Demido's windows, for an answer to someone at one of them (I42).
        if at_a_window {
            let desk: Vec<&'static tools::Tool> = [tools::SEE_DESKTOP, tools::ARRANGE_WINDOWS, tools::CHANGE_DESKTOP].iter().filter_map(|n| tools::named(n)).collect();
            let at = all.iter().position(|t| t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            all.splice(at..at, desk);
        }
        // Apps, from a person's own session where Demido keeps them (I14): never from a schedule's run.
        if self.apps.is_some() && session.schedule_id.is_none() {
            let at = all.iter().position(|t| t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            for name in [tools::CHANGE_APP, tools::READ_APP, tools::MAKE_APP] {
                if let Some(tool) = tools::named(name) {
                    all.insert(at, tool);
                }
            }
        }
        // The person's chats, after the mail tools, where they linked an account (G28).
        if self.linked().is_some() {
            let at = all.iter().position(|t| t.name == tools::SCHEDULE || t.name == tools::READ_OUTPUT || t.name == tools::GIVE || t.name == tools::PLAN).unwrap_or(all.len());
            let chats: Vec<&'static tools::Tool> = [tools::LIST_CHATS, tools::READ_CHAT, tools::SEARCH_CHATS, tools::FIND_IN_CHATS, tools::SEND_CHAT, tools::REACT_CHAT, tools::MARK_CHAT_READ]
                .iter()
                .chain(has_folder.then_some(&tools::SAVE_CHAT_FILE))
                .filter_map(|n| tools::named(n))
                .collect();
            all.splice(at..at, chats);
        }
        // Servers, after running a command, where this computer can shut one in (T33): never from a schedule's run. Reading
        // and stopping one, once the session has one.
        if has_folder
            && session.schedule_id.is_none()
            && let Some(servers) = self.servers()
            && servers.why_not(&self.sandbox()).is_none()
        {
            let at = all.iter().position(|t| t.name == tools::RUN).map(|i| i + 1).unwrap_or(all.len());
            let started = !servers.of(&session.id).is_empty();
            let more: Vec<&'static tools::Tool> =
                std::iter::once(tools::START_SERVER).chain(started.then_some([tools::SERVER_LOG, tools::STOP_SERVER]).into_iter().flatten()).filter_map(tools::named).collect();
            all.splice(at..at, more);
        }
        // What the person showed with a question (I26), first: it is what the question is about. A mail has a tool of its own.
        if self.sessions.shown(&session.id).is_ok_and(|s| s.iter().any(|s| s.kind != "mail")) {
            all.splice(0..0, tools::named(tools::READ_SHOWN));
        }
        if let Some(p) = &self.packages {
            all.extend(p.tools_for(has_folder, self.internet()));
        }
        let is_on = self.switched_on(&session.id);
        all.retain(|t| is_on(t.name));
        // A character may have fewer tools than all that, never more (E11).
        if let Some(kinds) = self.character_of(session).and_then(|c| c.tools) {
            all.retain(|t| crate::characters::may_use(&kinds, t.name));
        }
        all
    }

    /// What the person switched off, everywhere or in a session (C27).
    pub(super) fn off_in(&self, session_id: &str) -> Result<std::collections::BTreeSet<String>> {
        let mut off = self.sessions.tools_off(session_id)?;
        if let Some(p) = &self.packages {
            off.extend(p.off()?);
        }
        Ok(off)
    }

    /// Tells of a tool whether it is on in a session, as it is now. Where that cannot be read, nothing of others is:
    /// something the person switched off could be among it.
    pub(super) fn switched_on(&self, session_id: &str) -> impl Fn(&str) -> bool + '_ {
        let off = self.off_in(session_id).inspect_err(|e| tracing::error!("What is switched off could not be read: {e}"));
        move |tool| match (&off, &self.packages) {
            (Ok(off), Some(p)) => !p.is_off(tool, off),
            (Err(_), Some(_)) => tools::named(tool).is_some(),
            (_, None) => true,
        }
    }

    /// The same, with the person's characters (DECISIONS E).
    pub fn with_characters(mut self, characters: Arc<crate::characters::Characters>) -> Self {
        self.characters = Some(characters);
        self
    }

    /// The character a session is set to, if it is set to one that is still there.
    pub(crate) fn character_of(&self, session: &Session) -> Option<crate::characters::Character> {
        let id = session.character_id.as_deref()?;
        self.characters.as_ref()?.get(id).ok()
    }

    /// The same, able to make schedules (DECISIONS J13).
    pub fn with_schedules(mut self, schedules: Arc<crate::schedules::Schedules>) -> Self {
        self.schedules = Some(schedules);
        self
    }

    pub(crate) fn schedules(&self) -> Option<&Arc<crate::schedules::Schedules>> {
        self.schedules.as_ref()
    }

    /// A schedule a model asked for, read as the Schedules screen reads a sentence (J11): what to do, and when
    /// in Demido's own words. What code cannot read goes back to the model, with how to say it.
    pub(crate) fn schedule_from(&self, session: &Session, args: &serde_json::Map<String, serde_json::Value>) -> std::result::Result<(crate::schedules::New, String), String> {
        let Some(store) = self.schedules() else { return Err("schedules cannot be made from here".into()) };
        let text = |k: &str| args.get(k).and_then(serde_json::Value::as_str).unwrap_or_default().trim().to_string();
        let (what, when) = (text("what"), text("when"));
        let said = format!("{what} {when}").trim().to_string();
        // The time from its own words first: then what to do is the model's words for it, with no time left in
        // them ("8:00 AM daily" stayed in a name when both were read as one). A monitor's watch is read from both.
        let (now, tz) = (crate::now_ms(), store.tz());
        let alone = crate::schedules::when::understand(&when, now, &tz);
        let whole = crate::schedules::when::understand(&said, now, &tz);
        // What is new for its runs, as both together ask for it (J18), and only what the person has here.
        let gives = self.has_news_of(whole.gives.clone());
        let (read, what) = match alone.when.is_some() && whole.watch.is_none() {
            true => (alone, what.trim_end_matches(['.', ',', ';', ':', ' ']).to_string()),
            false => {
                let what = if whole.what.trim().is_empty() { what } else { whole.what.trim().to_string() };
                (whole, what)
            }
        };
        let (Some(rule), Some(when_said)) = (read.when, read.when_said) else {
            return Err(format!("the time cannot be read from \"{when}\". Say it as a person would: every day at 8am, on weekdays at 9:30, every 2 hours, tomorrow at 9, in 20 minutes"));
        };
        if what.is_empty() && read.watch.is_none() {
            return Err("say what the schedule should do".into());
        }
        // Named as the Schedules screen names one: with a capital.
        let mut letters = what.chars();
        let what = letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>()).unwrap_or_default();
        // All of Demido's own reading, for the person who says yes: when, until when, and what it is given of theirs.
        let mut read_as = when_said;
        if let Some(end) = read.ends_at.and_then(|end| jiff::Timestamp::from_millisecond(end).ok()) {
            read_as.push_str(&format!(", until {}", end.to_zoned_datetime(tz).strftime("%-d %B %Y")));
        }
        if !gives.is_empty() {
            read_as.push_str(&format!("; each run is given {}", gives.iter().map(crate::schedules::Source::said).collect::<Vec<_>>().join(" and ")));
        }
        let new = crate::schedules::New { said, what, when: rule, watch: read.watch, model: Some(session.model.clone()), ends_at: read.ends_at, gives, ..crate::schedules::New::default() };
        Ok((new, read_as))
    }

    /// Of the sources a sentence seems to ask for (J18), those there are: no mail where no account is, or where models
    /// may not read it.
    pub(crate) fn has_news_of(&self, sources: Vec<crate::schedules::Source>) -> Vec<crate::schedules::Source> {
        use crate::schedules::Source;
        sources
            .into_iter()
            .filter(|s| match s {
                Source::Mail { .. } => self.mail_account().is_some(),
                Source::Chats { .. } => self.linked().is_some(),
                Source::Folder { .. } | Source::Page { .. } => true,
            })
            .collect()
    }

    /// The same, with the person's mail.
    pub fn with_mail(mut self, mail: Arc<crate::email::Mail>) -> Self {
        self.mail = Some(mail);
        self
    }

    /// The same, with the person's chats on WhatsApp, Telegram and Discord (DECISIONS G28).
    pub fn with_linked(mut self, linked: Arc<crate::linked::Linked>) -> Self {
        self.linked = Some(linked);
        self
    }

    /// The person's chats, when they linked an account and let models use it.
    pub(crate) fn linked(&self) -> Option<Arc<crate::linked::Linked>> {
        if !self.settings.value::<bool>("linked.models").unwrap_or(true) {
            return None;
        }
        self.linked.clone().filter(|l| l.any_for_models())
    }

    /// The other sessions that have the same folder as this one (DECISIONS S5): those a model may message, and
    /// those told when this one changes a file there. Schedules' sessions are among them.
    pub(crate) fn others_in_folder(&self, session: &Session) -> Vec<Session> {
        let Some(folder) = session.folder.as_deref() else { return Vec::new() };
        self.sessions.in_folder(folder).unwrap_or_default().into_iter().filter(|s| s.id != session.id).collect()
    }

    /// Puts a message into another session, from `from` (a session's title, or Demido's own note), as text from
    /// outside: shown in the window as such, and given to its model before its next request, fenced.
    pub fn tell_session(&self, to: &str, from: &str, text: &str) -> Result<Message> {
        let text: String = tools::clean(text).chars().take(2_000).collect();
        let said = self.sessions.add(to, "session", &format!("{from}\n{text}"), "done", None)?;
        self.events.tell("session.message", Some(to), json!({ "from": from, "message": said.id }));
        let _ = self.events.append("session.told", Some(to), json!({ "from": from, "characters": text.chars().count() }));
        Ok(said)
    }

    /// After a turn that changed files in its folder, tells every other session with the same folder which
    /// (DECISIONS S5): by code, so that a session does not overwrite what another just did without knowing.
    pub(crate) fn tell_others_of_changes(&self, session: &Session, steps: &[tools::Step]) {
        let mut changed: Vec<String> = Vec::new();
        for step in steps.iter().filter(|s| s.state == "done" && s.change.is_some()) {
            let what = step.args.get("path").and_then(|p| p.as_str()).map(str::to_string).unwrap_or_else(|| "files, by a command".into());
            if !changed.contains(&what) {
                changed.push(what);
            }
        }
        if changed.is_empty() {
            return;
        }
        for other in self.others_in_folder(session) {
            let _ = self.tell_session(
                &other.id,
                &format!("Demido's note, about the session \"{}\"", session.title),
                &format!("It changed {} in the folder just now. Read a file again before you change it.", changed.join(", ")),
            );
        }
    }

    /// The account models use, when there is one and the person lets models use their mail: the one they put first.
    pub(crate) fn mail_account(&self) -> Option<(Arc<crate::email::Mail>, crate::email::Account)> {
        if !self.settings.value::<bool>("email.models").unwrap_or(true) {
            return None;
        }
        let mail = self.mail.clone()?;
        let account = mail.accounts_for_models().ok()?.into_iter().next()?;
        Some((mail, account))
    }

    /// Whether models may use Demido's browser: there is one, downloaded, the internet is on, and so is the setting.
    pub(crate) fn browsing(&self) -> bool {
        self.internet() && self.settings.value::<bool>("web.browser").unwrap_or(true) && self.browser.as_ref().is_some_and(|b| b.ready())
    }

    /// Whether models may read from the internet at all: the person's setting.
    pub(crate) fn internet(&self) -> bool {
        self.settings.value::<bool>("web.use").unwrap_or(true)
    }

    /// Whether models may give the person artifacts in a session with or without a folder (DECISIONS Q14).
    /// By default only without one: asked to add a file to the folder, a real model gave an artifact instead.
    pub(crate) fn artifacts(&self, has_folder: bool) -> bool {
        match self.settings.value::<String>("tools.artifacts").as_deref() {
            Ok("always") => true,
            Ok("never") => false,
            _ => !has_folder,
        }
    }

    /// The same, saving folders under `place` before a program runs in them.
    pub fn keeping_in(mut self, place: std::path::PathBuf) -> Self {
        self.kept_in = place;
        self
    }

    /// The same, with this sandbox for the programs a model runs: the one found on this computer, or, in a
    /// test, one said to be so.
    pub fn with_sandbox(self, sandbox: crate::sandbox::Sandbox) -> Self {
        self.set_sandbox(sandbox);
        self
    }

    /// The sandbox programs are run in on this computer, or why there is none.
    /// Changes to the window, given by the server (DECISIONS I21).
    pub fn set_adapt(&self, adapt: Arc<crate::adapt::Adapt>) {
        let _ = self.adapt.set(adapt);
    }

    pub(crate) fn adapt(&self) -> Option<&Arc<crate::adapt::Adapt>> {
        self.adapt.get()
    }

    pub fn sandbox(&self) -> crate::sandbox::Sandbox {
        self.sandbox.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Another sandbox from now on: the one the person has just set up.
    pub fn set_sandbox(&self, sandbox: crate::sandbox::Sandbox) {
        *self.sandbox.write().unwrap_or_else(|e| e.into_inner()) = sandbox;
    }

    /// Takes `folder` back from the sandbox, unless a session still has it (`sandbox::give_back`).
    fn give_back(&self, folder: Option<&str>) {
        let Some(folder) = folder else { return };
        let still = self.sessions.list().map(|all| all.iter().any(|s| s.folder.as_deref() == Some(folder))).unwrap_or(true);
        if !still {
            self.sandbox().give_back(std::path::Path::new(folder));
        }
    }

    /// The same, telling the time and the day from `clock`: for tests.
    pub fn with_clock(mut self, clock: tools::Clock) -> Self {
        self.clock = clock;
        self
    }

    /// What the model is loaded with room for, and the size at which a conversation is made shorter. A model
    /// elsewhere holds what its provider says, up to `REMOTE_MOST_IN_VIEW`: past that, every turn costs a lot.
    fn limits(&self, model: &str) -> (u64, u64) {
        let remote = crate::providers::split(model).and(self.providers.as_ref()).and_then(|p| p.chosen_one(model).ok().flatten());
        let limit = match remote {
            // On a server of the person's own a long conversation costs nothing, and one longer than the model holds is
            // cut without a word by some: not known is taken to be little.
            Some(m) if m.provider == own::OWN => m.context_length.unwrap_or(own::HOLDS_AT_LEAST),
            Some(m) => m.context_length.unwrap_or(REMOTE_MOST_IN_VIEW).min(REMOTE_MOST_IN_VIEW),
            // A model on this computer: what it is loaded with room for, its own or the one for every model.
            None => self.engine.context_of(model),
        };
        // Three quarters, so there is always room for the answer. A size chosen by hand never goes above that.
        let most = limit * 3 / 4;
        let chosen = self.settings.value::<String>("context.compactAt").ok().and_then(|v| v.parse::<u64>().ok());
        (limit, chosen.map_or(most, |c| c.min(most)))
    }

    /// The messages the model is still given word for word: the ones after the last account.
    fn in_view(&self, session_id: &str) -> Result<(Option<Summary>, Vec<Message>)> {
        let account = self.sessions.summaries(session_id)?.pop();
        let after = account.as_ref().map_or(0, |a| a.upto_seq);
        Ok((account, self.sessions.messages(session_id)?.into_iter().filter(|m| m.seq > after).collect()))
    }

    /// What the person pinned (L32) that an account now stands for: given word for word after the account, oldest
    /// first. Empty without an account: every message is still given word for word then.
    fn pinned_told(&self, session_id: &str, account: &Option<Summary>) -> String {
        let Some(account) = account else { return String::new() };
        let pinned: Vec<Message> = self.sessions.messages(session_id).unwrap_or_default().into_iter().filter(|m| m.pinned && m.seq <= account.upto_seq && !m.content.trim().is_empty()).collect();
        if pinned.is_empty() {
            return String::new();
        }
        let said = pinned.iter().map(|m| format!("{}:\n{}", if m.role == "assistant" { "You answered" } else { "The person said" }, tools::clean(&m.content))).collect::<Vec<_>>().join("\n\n");
        format!("\n\nPinned by the person, word for word, however short this conversation is made:\n\n{said}")
    }

    /// About how many tokens a message is as the model is given it (`before`): what was said, its pictures, and, for an
    /// answer, the tools it used with what each gave, which is often the most of it.
    fn size_of(m: &Message) -> u64 {
        // An answer that never came to its first word is left out, with all it did.
        if m.role == "assistant" && m.content.trim().is_empty() {
            return 0;
        }
        let tools: u64 = turn::after_request(&m.steps, &turn::End::Answer, &turn::Words::request("")).iter().map(|told| roughly(told["content"].as_str().unwrap_or_default()) + 4).sum();
        roughly(&m.content) + 4 + m.pictures.len() as u64 * PICTURE_TOKENS + tools
    }

    /// About how many tokens the next prompt of a session will be.
    fn tokens_in_view(account: &Option<Summary>, messages: &[Message], pinned: u64) -> u64 {
        // The last answer the runtime timed says exactly how long the conversation was up to and including it,
        // as long as nothing was made shorter since. From there on it is an estimate. One that failed, or was stopped
        // before the model began, was not counted.
        let counted = messages.iter().rposition(|m| m.state != "failed" && m.timings.as_ref().is_some_and(|t| t.reused + t.read > 0));
        match counted {
            Some(at) => {
                let t = messages[at].timings.as_ref().expect("just found");
                // What it thought was written too, and is never given to the model again.
                let (said, thought) = (roughly(&messages[at].content), roughly(messages[at].thought.as_deref().unwrap_or_default()));
                let kept = if thought == 0 { t.written } else { t.written * said / (said + thought) };
                t.reused + t.read + kept + messages[at + 1..].iter().map(Self::size_of).sum::<u64>()
            }
            None => roughly(INSTRUCTIONS) + account.as_ref().map_or(0, |a| roughly(&a.content)) + pinned + messages.iter().map(Self::size_of).sum::<u64>(),
        }
    }

    /// How much of what the model can hold this session is using.
    pub fn context_use(&self, session_id: &str) -> Result<ContextUse> {
        let (account, messages) = self.in_view(session_id)?;
        let pinned = roughly(&self.pinned_told(session_id, &account));
        let (limit, compact_at) = self.limits(&self.sessions.get(session_id)?.model);
        // An account made after the last timed answer makes that count too high: estimate from scratch then.
        let stale = account.as_ref().is_some_and(|a| messages.iter().all(|m| m.timings.is_none() || m.created_at < a.created_at));
        let used = if stale {
            Self::tokens_in_view(
                &account,
                &messages
                    .iter()
                    .cloned()
                    .map(|mut m| {
                        m.timings = None;
                        m
                    })
                    .collect::<Vec<_>>(),
                pinned,
            )
        } else {
            Self::tokens_in_view(&account, &messages, pinned)
        };
        Ok(ContextUse { used, limit, compact_at, auto: self.settings.value::<bool>("context.autoCompact").unwrap_or(true) })
    }

    /// Makes a session shorter for the model: writes an account of its older part and gives the model that
    /// account from now on, in place of those messages. The messages stay. `why` is `asked` or `auto`.
    ///
    /// Nothing can be said in the session meanwhile: it would be in neither the account nor what follows it. What the
    /// person sends waits, and is said after. Stopped like an answer, and the conversation is then as it was.
    pub async fn compact(self: &Arc<Self>, session_id: &str, why: &str) -> Result<Summary> {
        let session = self.sessions.get(session_id)?;
        let place = self.take_place(session_id)?;
        let live = place.live.clone();
        let shorter = self.account_of(&session, why, None, &live.stop).await;
        drop(place);
        self.after_a_turn(session_id, !live.stopped());
        shorter
    }

    /// The files read and changed in a session up to a message, from the tools' own record, as lines for an
    /// account (research note 42, from pi's compaction): the model goes on knowing which files it touched. A change
    /// undone since is not counted. `None` when there were none.
    fn files_of(&self, session_id: &str, upto_seq: u32) -> Option<String> {
        let answers: Vec<Message> = self.sessions.messages(session_id).ok()?.into_iter().filter(|m| m.seq <= upto_seq && m.role == "assistant").collect();
        let ids: HashSet<&str> = answers.iter().map(|m| m.id.as_str()).collect();
        let tasks = self.sessions.tasks(session_id).unwrap_or_default();
        let steps = answers.iter().flat_map(|m| m.steps.iter()).chain(tasks.iter().filter(|t| ids.contains(t.message_id.as_str())).flat_map(|t| t.steps.iter()));
        let mut read: Vec<String> = Vec::new();
        for step in steps.filter(|s| s.tool == "read_file" && s.state == "done") {
            if let Some(path) = step.args["path"].as_str().map(str::trim).filter(|p| !p.is_empty())
                && !read.iter().any(|r| r == path)
            {
                read.push(path.to_string());
            }
        }
        let (mut changed, mut programs): (Vec<String>, bool) = (Vec::new(), false);
        for change in self.sessions.changes(session_id).unwrap_or_default().into_iter().filter(|c| c.undone_at.is_none() && ids.contains(c.message_id.as_str())) {
            if change.whole_folder {
                programs = true;
                continue;
            }
            let named = if change.created { format!("{} (made)", change.path) } else { change.path.clone() };
            if !changed.iter().any(|c| c == &named || c.strip_suffix(" (made)") == Some(change.path.as_str())) {
                changed.push(named);
            }
        }
        let listed = |what: &str, names: &[String]| -> Option<String> {
            const MOST: usize = 40;
            (!names.is_empty()).then(|| {
                let more = names.len().saturating_sub(MOST);
                let shown = names.iter().take(MOST).cloned().collect::<Vec<_>>().join(", ");
                if more > 0 { format!("{what}: {shown}, and {more} more.") } else { format!("{what}: {shown}.") }
            })
        };
        let lines: Vec<String> =
            [listed("Files read", &read), listed("Files changed", &changed), programs.then(|| "Programs were run in the folder and changed it.".to_string())].into_iter().flatten().collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// Writes the account. `still_to_answer` is the answer about to be written, when this happens inside a turn.
    /// It can be stopped, and then nothing is changed.
    async fn account_of(&self, session: &Session, why: &str, still_to_answer: Option<&str>, stop: &AtomicBool) -> Result<Summary> {
        let (before, messages) = self.in_view(&session.id)?;
        let said: Vec<&Message> = messages.iter().filter(|m| Some(m.id.as_str()) != still_to_answer && !(m.role == "assistant" && m.content.trim().is_empty())).collect();
        let (limit, compact_at) = self.limits(&session.model);
        let tokens_before = self.context_use(&session.id)?.used;
        // The newest messages stay word for word, and never fewer than the last thing the person said and, if
        // it was answered, its answer. When it happens by itself, as many more as fit in a share of the
        // size. When the person asks, only those two: they asked for it to be as short as it gets; and when the
        // conversation no longer fitted the model (`overflow`), the same. But one of those two that is most of the
        // conversation by itself (an answer whose tools gave long texts) goes into the account too: kept, the
        // conversation would be as long after as before. What is still to be answered always stays.
        let room = if why == "asked" || why == "overflow" { 0 } else { (compact_at as f64 * KEPT_WORD_FOR_WORD) as u64 };
        let (mut keep, mut kept_tokens) = (0, 0);
        for m in said.iter().rev() {
            let size = Self::size_of(m);
            let most = if keep < 2 { compact_at / 2 } else { room };
            let to_answer = keep == 0 && still_to_answer.is_some();
            if kept_tokens + size > most && !to_answer {
                break;
            }
            keep += 1;
            kept_tokens += size;
        }
        let older = &said[..said.len() - keep];
        let Some(last_covered) = older.last() else {
            return Err(Error::Invalid("There is nothing to make shorter yet: the conversation is only a few messages long.".into()));
        };
        self.events.tell("session.compacting", Some(&session.id), json!({ "why": why, "messages": older.len() }));
        let was = self.running_in(&session.id).map(|live| (live.phase(), live));
        if let Some((_, live)) = &was {
            live.does(Phase::Shortening, None);
        }
        let shorter = self.written_account(session, why, before.as_ref(), older, last_covered.seq, limit, tokens_before, stop).await;
        if let Some((phase, live)) = &was {
            live.does(*phase, None);
        }
        // The windows were told that it began: they are told that it is over, too.
        if let Err(e) = &shorter {
            self.events.tell("session.compacted", Some(&session.id), json!({ "why": why, "summary": null, "problem": e.to_string() }));
        }
        shorter
    }

    /// Has the model write the account of `older`, and stores it.
    #[allow(clippy::too_many_arguments)]
    async fn written_account(&self, session: &Session, why: &str, before: Option<&Summary>, older: &[&Message], upto_seq: u32, limit: u64, tokens_before: u64, stop: &AtomicBool) -> Result<Summary> {
        // What the account is written from must fit the model too: newest first, as much as fits, and the oldest
        // left out when it does not, said to be.
        let mut budget = limit.saturating_sub(ACCOUNT_AT_MOST + 600);
        let notes = before.map(|earlier| format!("Notes on what came before:\n{}\n\n", earlier.content.trim())).unwrap_or_default();
        budget = budget.saturating_sub(roughly(&notes));
        let mut pieces: Vec<String> = Vec::new();
        for m in older.iter().rev() {
            let who = if m.role == "user" {
                "Person"
            } else if m.role == "session" {
                "Another session"
            } else {
                "Model"
            };
            // What its tools found is part of what is known: a line for each, or it would be gone from the account.
            let tools: String = m.steps.iter().map(|s| format!("({})\n", turn::in_a_line(s))).collect();
            let piece = format!("{tools}{who}: {}\n\n", m.content.trim());
            let size = roughly(&piece);
            if size > budget && !pieces.is_empty() {
                pieces.push("(Older messages are left out here: they were too long to read with the rest.)\n\n".into());
                break;
            }
            budget = budget.saturating_sub(size);
            pieces.push(piece);
        }
        let transcript = format!("{notes}{}", pieces.iter().rev().map(String::as_str).collect::<String>());
        // The material first, fenced. What to do with it, last.
        let asked = format!("<conversation>\n{}\n</conversation>\n\n{ACCOUNT_INSTRUCTIONS}", transcript.trim_end());
        self.ready(session).await?;
        let body = json!({
            "model": session.model,
            "messages": [{ "role": "system", "content": ACCOUNT_ROLE }, { "role": "user", "content": asked }],
            "stream": true,
            "max_tokens": ACCOUNT_AT_MOST,
            "temperature": 0.2,
            "chat_template_kwargs": { "enable_thinking": false },
            "reasoning_effort": "none",
        });
        let written = self.ask(session, body, stop, &mut |_| {}).await?;
        if written.stopped || stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped("Stopped. The conversation was left as it was.".into()));
        }
        // Half an account would stand for the whole of what it leaves out. One that is as long as it was let be is
        // whole; one that ended before that for want of room, or for a rule of the provider, is not.
        if written.declined || (written.ran_out && written.timings.written > 0 && written.timings.written + 8 < ACCOUNT_AT_MOST) {
            return Err(Error::Other("The model could not write the whole account of the conversation, so nothing was made shorter.".into()));
        }
        let account = written.content.trim();
        if account.is_empty() {
            return Err(Error::Other("The model wrote nothing when asked for an account of the conversation, so nothing was made shorter.".into()));
        }
        // Which files were read and changed is not left to the model's notes: it is in the tools' own record.
        let account = match self.files_of(&session.id, upto_seq) {
            Some(files) => format!("{account}\n\n{files}"),
            None => account.to_string(),
        };
        let summary = self.sessions.summarise(&session.id, upto_seq, &account, why, tokens_before)?;
        self.events.append(
            "session.compacted",
            Some(&session.id),
            json!({ "summary": summary.id, "why": why, "upto_seq": summary.upto_seq, "messages": older.len(), "tokens_before": tokens_before }),
        )?;
        Ok(summary)
    }

    fn turns(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<live::Live>>> {
        self.turns.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether this session is being answered right now, or made shorter: nothing else can be said in it then.
    pub fn answering(&self, session_id: &str) -> bool {
        self.turns().contains_key(session_id)
    }

    /// Whether any session is being answered right now, wherever its model runs, and also while it waits for the person.
    /// What asks whether a model on this computer is free asks `models_in_use`.
    pub fn anyone_answering(&self) -> bool {
        !self.turns().is_empty()
    }

    /// Whether a model on this computer is loaded now. A model elsewhere is never loaded here.
    pub async fn loaded(&self, model: &str) -> bool {
        crate::providers::split(model).is_none() && self.engine.list().await.is_ok_and(|list| list.models.iter().any(|m| m.id == model && m.state == "loaded"))
    }

    /// Unloads a model that a schedule's run loaded, once the run is over (J7): unless an answer being written uses it
    /// by then.
    pub async fn unload_after_a_run(&self, model: &str) {
        if !self.models_in_use().iter().any(|m| m == model) && self.engine.answering(model).await == 0 && self.loaded(model).await {
            let _ = self.engine.unload(model, "a schedule's run that loaded it ended").await;
        }
    }

    /// The shop's own offers on a page, for a monitor (J5): read by code, never by a model. The address is the
    /// person's own, so this computer's network is read when they turned that on, as for a page they named.
    pub async fn offers_at(&self, url: &str, stop: &AtomicBool) -> std::result::Result<(Vec<crate::web::page::Offer>, String), String> {
        let may_be_local = self.settings.value::<bool>("web.local").unwrap_or(false);
        self.web.offers(url, may_be_local, stop).await
    }

    /// The whole text of a page the person named, and where it really was, for what is new on it (J18).
    pub(crate) async fn whole_page(&self, url: &str, stop: &AtomicBool) -> std::result::Result<(String, String), String> {
        let may_be_local = self.settings.value::<bool>("web.local").unwrap_or(false);
        self.web.whole(url, may_be_local, stop).await
    }

    /// Starts a session. With no model named, it takes one that is loaded, or the one last talked to, or one that fits
    /// this computer (`Engine::first_of`).
    /// A model elsewhere is taken only when it is named, and only once it is chosen.
    pub async fn start(&self, title: Option<&str>, model: Option<&str>) -> Result<Session> {
        if let Some(named) = model.filter(|m| crate::providers::split(m).is_some()) {
            self.providers()?.usable(named)?;
            return self.started(title, named);
        }
        let on_disk = self.engine.list().await?;
        let model = match model {
            Some(named) => on_disk
                .models
                .iter()
                .find(|m| m.id == named)
                .ok_or_else(|| Error::NotFound(format!("There is no model called \"{named}\" in {}. `demido models` lists what is there.", on_disk.folder)))?,
            None => self.engine.first_of(&on_disk.models, &self.sessions.last_models()?).ok_or_else(|| {
                Error::Invalid(format!(
                    "There is no model on this computer to talk to yet. Download one on the Models screen (or put a GGUF file in {}), or name a model you chose on the Providers screen.",
                    on_disk.folder
                ))
            })?,
        };
        let id = model.id.clone();
        self.started(title, &id)
    }

    /// Starts a session for a person who is there: with the model named, or the one they chose to begin with
    /// (`sessions.model`), or, where that is not there now, as [`Self::start`] picks. Bots and schedules do not come this way.
    pub async fn start_as_chosen(&self, title: Option<&str>, model: Option<&str>) -> Result<Session> {
        let chosen = self.settings.value::<String>("sessions.model").unwrap_or_default();
        if model.is_none() && !chosen.trim().is_empty() {
            match self.start(title, Some(chosen.trim())).await {
                // Deleted, turned off at its provider, or its server taken out.
                Err(Error::NotFound(_) | Error::Invalid(_)) => {}
                other => return other,
            }
        }
        self.start(title, model).await
    }

    /// The model [`Self::start_as_chosen`] would begin a session with now, and whether it is the one the person chose.
    /// `None` when nobody could answer.
    pub async fn begins_with(&self) -> Result<(Option<String>, bool)> {
        let here = self.engine.list().await?.models;
        let chosen = self.settings.value::<String>("sessions.model").unwrap_or_default().trim().to_string();
        let is_there = match crate::providers::split(&chosen) {
            Some(_) => self.providers().is_ok_and(|p| p.usable(&chosen).is_ok()),
            None => here.iter().any(|m| m.id == chosen),
        };
        if is_there {
            return Ok((Some(chosen), true));
        }
        Ok((self.engine.first_of(&here, &self.sessions.last_models()?).map(|m| m.id.clone()), false))
    }

    fn started(&self, title: Option<&str>, model: &str) -> Result<Session> {
        let session = self.sessions.create(title, model)?;
        // A new session starts at the level the person chose for new sessions.
        let level = self.settings.value::<String>("permissions.level").ok().filter(|l| Level::from(l).is_some());
        let session = match level {
            Some(level) if level != session.permission => self.sessions.set_permission(&session.id, &level)?,
            _ => session,
        };
        self.events.append("session.created", Some(&session.id), json!({ "title": session.title, "model": session.model }))?;
        Ok(session)
    }

    /// Deletes a session and everything said in it. An answer being written in it is stopped first.
    pub fn delete(&self, session_id: &str) -> Result<Session> {
        self.stop(session_id);
        let gone = self.sessions.delete(session_id)?;
        self.give_back(gone.folder.as_deref());
        // The folders saved for undoing its programs go with it, and what its programs printed.
        let _ = std::fs::remove_dir_all(self.kept_in.join(session_id));
        let _ = std::fs::remove_dir_all(self.outputs.join(session_id));
        let _ = std::fs::remove_dir_all(self.programs_in.join(session_id));
        self.events.append("session.deleted", Some(&gone.id), json!({ "title": gone.title }))?;
        Ok(gone)
    }

    /// Says one of the person's messages again, as it was or edited: the session is taken back to before it
    /// (it and everything after it go, `Sessions::begin`) and it is said anew. Not while the session is being
    /// answered. Nothing goes before it is sure that it can be said: the session is this turn's from the first moment,
    /// its pictures are there, its model can be asked, and what goes and what comes are stored in one go.
    pub fn again(self: &Arc<Self>, session_id: &str, message_id: &str, content: Option<&str>, plan: bool) -> Result<Turn> {
        self.again_from(session_id, message_id, content, plan, None)
    }

    /// The same, said from a window of Demido (`say_from`).
    pub fn again_from(self: &Arc<Self>, session_id: &str, message_id: &str, content: Option<&str>, plan: bool, window: Option<&str>) -> Result<Turn> {
        let place = self.take_place(session_id)?;
        place.live.is_from(window);
        let message = self.sessions.message(message_id)?;
        if message.session_id != session_id || message.role != "user" {
            return Err(Error::Invalid("Only a message you wrote in this session can be said again.".into()));
        }
        self.can_be_asked(&self.sessions.get(session_id)?)?;
        let text = content.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&message.content).to_string();
        // Its pictures go with it again (L27).
        let pictures: Vec<String> = message.pictures.iter().map(|p| p.id.clone()).collect();
        self.begin(place, &text, How::Say { plan, watched: false }, &pictures, Some(&message))
    }

    /// Does one task of the session's last answer again (IDEAS 100, DECISIONS L33), by itself: with what the person
    /// says was wrong, on the model it was done on; the tasks before it are not done again, and the answer is then
    /// written anew from the results. Returns the answer, being written again; the rest follows as news.
    pub fn task_again(self: &Arc<Self>, session_id: &str, task_id: &str, said: &str) -> Result<Message> {
        let place = self.take_place(session_id)?;
        let task = self.sessions.task(task_id)?;
        if task.session_id != session_id {
            return Err(Error::NotFound("There is no such task in this session.".into()));
        }
        let last = self.sessions.messages(session_id)?.into_iter().rev().find(|m| m.role == "assistant");
        if last.as_ref().map(|m| m.id.as_str()) != Some(task.message_id.as_str()) {
            return Err(Error::Invalid("Only a task of the last answer can be done again: what was said after it rests on it.".into()));
        }
        let session = self.sessions.get(session_id)?;
        self.can_be_asked(&session)?;
        self.sessions.drop_parts(task_id)?;
        let answer = self.sessions.reopen(&task.message_id)?;
        place.live.writes(&answer.id);
        self.events.append("message.again", Some(session_id), json!({ "answer": answer.id, "task": task_id, "said": !said.trim().is_empty() }))?;
        let how = How::Again { task: task_id.to_string(), said: said.trim().to_string() };
        let (me, answer_id) = (self.clone(), answer.id.clone());
        tokio::spawn(async move { me.write_answer(session, answer_id, place, how).await });
        Ok(answer)
    }

    /// Writes down what the person said and starts the answer. Returns at once; the answer follows as news.
    pub fn say(self: &Arc<Self>, session_id: &str, text: &str) -> Result<Turn> {
        self.say_with(session_id, text, false)
    }

    /// The same. With `plan`, the model is first asked for the steps of the request, and Demido then has it
    /// do them one at a time.
    pub fn say_with(self: &Arc<Self>, session_id: &str, text: &str, plan: bool) -> Result<Turn> {
        self.say_watched(session_id, text, plan, false, &[])
    }

    /// The same, said where the person can answer (the window): with `watched`, a plan waits for their yes
    /// first, as the setting says (DECISIONS L26). Not from the command line or a schedule, where nobody would.
    /// `pictures`: kept first (`keep_picture`), by their ids; they go with the message to a model that reads them.
    pub fn say_watched(self: &Arc<Self>, session_id: &str, text: &str, plan: bool, watched: bool, pictures: &[String]) -> Result<Turn> {
        self.say_from(session_id, text, plan, watched, pictures, None)
    }

    /// The same, said from a window of Demido (`AtWindow` in the API): for this one answer, its model may use the windows
    /// of the person who asked (DECISIONS I42). `None` for everyone else: a bot, a schedule, a program with the key.
    pub fn say_from(self: &Arc<Self>, session_id: &str, text: &str, plan: bool, watched: bool, pictures: &[String], window: Option<&str>) -> Result<Turn> {
        let place = self.take_place(session_id)?;
        place.live.is_from(window);
        self.begin(place, text, How::Say { plan, watched }, pictures, None)
    }

    /// Writes down what the person said, in place of `instead_of` and what followed it where that is said again, and
    /// starts the answer.
    fn begin(self: &Arc<Self>, place: Place, text: &str, how: How, pictures: &[String], instead_of: Option<&Message>) -> Result<Turn> {
        let session_id = place.live.session.clone();
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("Nothing was written.".into()));
        }
        let session = self.sessions.get(&session_id)?;
        let mut given = Vec::new();
        for id in pictures {
            let (bytes, mime) = self.picture(&session_id, id)?;
            // A picture said again keeps what a model that sees wrote of it (L37): it is not described twice.
            given.push(crate::sessions::Picture { id: id.clone(), mime: mime.into(), size: bytes.len() as u64, described: self.description_of(&session_id, id) });
        }
        let (said, answer, gone) = self.sessions.begin(&session_id, instead_of.map(|m| i64::from(m.seq)), text, &given, &session.model)?;
        // From here on the answer is the place's: whatever goes wrong, it is not left unfinished.
        place.live.writes(&answer.id);
        if let Some(m) = instead_of {
            self.events.append("session.rewound", Some(&session_id), json!({ "from": m.seq, "messages": gone, "edited": text != m.content }))?;
        }
        if session.messages == 0 && session.title == "New session" {
            self.sessions.set_title(&session_id, &title_from(text), "first")?;
        }
        self.events.append("message.added", Some(&session_id), json!({ "message": said.id, "answer": answer.id }))?;
        let turn = Turn { said, answer };
        let (me, answer_id) = (self.clone(), turn.answer.id.clone());
        tokio::spawn(async move { me.write_answer(session, answer_id, place, how).await });
        Ok(turn)
    }

    /// Keeps what the person sent while the model works (DECISIONS L25): it waits under the answer, and is said when
    /// the answer comes to its end. With no answer being written it is said at once. Every window is told.
    pub fn queue(self: &Arc<Self>, session_id: &str, text: &str, plan: bool, pictures: &[String]) -> Result<crate::sessions::Queued> {
        self.queue_from(session_id, text, plan, pictures, None)
    }

    /// The same, sent from a window of Demido (`say_from`).
    pub fn queue_from(self: &Arc<Self>, session_id: &str, text: &str, plan: bool, pictures: &[String], window: Option<&str>) -> Result<crate::sessions::Queued> {
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("Nothing was written.".into()));
        }
        self.sessions.get(session_id)?;
        for id in pictures {
            self.picture(session_id, id)?;
        }
        let queued = self.sessions.queue(session_id, text, plan, pictures)?;
        if let Some(window) = window {
            self.queued_at().insert(queued.id.clone(), window.to_string());
        }
        self.tell_queued(session_id);
        if !self.answering(session_id) {
            self.say_queued(session_id, false);
        }
        Ok(queued)
    }

    /// What waits in a session, in the order it will be said.
    pub fn queued(&self, session_id: &str) -> Result<Vec<crate::sessions::Queued>> {
        self.sessions.queued(session_id)
    }

    /// Sends one that waits at once: the answer being written is stopped where it is, what it wrote stays, and this
    /// is said next, with that answer before it.
    pub fn send_now(self: &Arc<Self>, session_id: &str, id: &str) -> Result<()> {
        self.sessions.queued_now(session_id, id)?;
        self.tell_queued(session_id);
        if !self.stop(session_id) {
            self.say_queued(session_id, true);
        }
        Ok(())
    }

    /// Takes one that waits back, unsent, and gives it back (the window puts its words in the box again).
    pub fn unqueue(&self, session_id: &str, id: &str) -> Result<crate::sessions::Queued> {
        let taken = self.sessions.unqueue(session_id, id)?;
        self.queued_at().remove(id);
        self.tell_queued(session_id);
        Ok(taken)
    }

    fn queued_at(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.queued_at.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell_queued(&self, session_id: &str) {
        let queued = self.sessions.queued(session_id).unwrap_or_default();
        self.events.tell("message.queued", Some(session_id), json!({ "queued": queued }));
    }

    /// Says the first that waits, if any: one the person asked for at once, or, unless `only_now`, the oldest that
    /// is not held for them. It is taken out first, so that no two answers' ends say it twice, and put back when it
    /// cannot be said now.
    fn say_queued(self: &Arc<Self>, session_id: &str, only_now: bool) {
        let waiting = self.sessions.queued(session_id).unwrap_or_default();
        let Some(next) = waiting.into_iter().find(|q| q.now || (!only_now && !q.held)) else { return };
        // Taken by another end already.
        if self.sessions.unqueue(session_id, &next.id).is_err() {
            return;
        }
        let window = self.queued_at().remove(&next.id);
        match self.say_from(session_id, &next.content, next.plan, true, &next.pictures, window.as_deref()) {
            Ok(_) => self.tell_queued(session_id),
            Err(e) => {
                if let Some(window) = window {
                    self.queued_at().insert(next.id.clone(), window);
                }
                let _ = self.sessions.requeue(&next);
                self.tell_queued(session_id);
                // Busy: another answer began meanwhile, and this goes after it. Anything else, the person is told,
                // and it waits for them (its pictures are gone, the model does not read them).
                if !matches!(e, Error::Busy(_)) {
                    self.events.tell("message.queue_failed", Some(session_id), json!({ "queued": next.id, "problem": e.to_string() }));
                }
            }
        }
    }

    /// What the model of a session is told first, word for word: what day it is, and how to answer. A model
    /// does not know the date, and does not know that it does not: asked how long until Christmas, one made
    /// a date up and counted from that. The day is the day the session started, so these words never
    /// change, and the runtime reads them once. The date comes first and the way to answer last: with the
    /// date last, one model began its answers with it.
    /// A session set to a character is told its instructions after Demido's own, as the person's (DECISIONS E2).
    pub fn told_first(&self, session: &Session) -> String {
        let first = format!("Today's date: {}.\n\n{INSTRUCTIONS}", (self.clock)(session.created_at).day);
        match self.character_of(session) {
            Some(character) => format!("{first}\n\n{}", crate::characters::Characters::told(&character)),
            None => first,
        }
    }

    /// What a model is shown before each answer when it may use tools, word for word. `None` when tools are
    /// off. A session with a folder is shown the tools that reach into it too.
    pub fn tools_told(&self, session: &Session) -> Option<String> {
        self.settings.value::<bool>("tools.use").unwrap_or(true).then(|| {
            turn::told_about_tools(session.folder.is_some(), self.settings.value::<bool>("tools.folderNotes").unwrap_or(true), &self.offer_to(session, true, self.may_be_at_a_window(session)))
        })
    }

    fn asking(&self) -> std::sync::MutexGuard<'_, HashMap<String, Waiting>> {
        self.asking.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn granted_in(&self) -> std::sync::MutexGuard<'_, HashMap<String, HashMap<String, String>>> {
        self.granted.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What a tool is behind its name. That it need not ask was said of this one: another server under the same name, or
    /// one of its tools once it changed (C25), asks again. Nothing for Demido's own.
    fn as_it_is(&self, tool: &str) -> String {
        self.packages().and_then(|p| p.as_it_is(tool)).unwrap_or_default()
    }

    fn granted(&self, session_id: &str, tool: &str) -> bool {
        let now = self.as_it_is(tool);
        self.granted_in().get(session_id).is_some_and(|tools| tools.get(tool) == Some(&now))
    }

    fn plans(&self) -> std::sync::MutexGuard<'_, HashMap<String, PlanWaiting>> {
        self.plans.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The plan waiting for the person's yes in a session, if one is.
    pub fn plan_waiting(&self, session_id: &str) -> Option<PlanProposal> {
        self.plans().get(session_id).map(|w| w.proposal.clone())
    }

    /// Answers the plan waiting in a session: its tasks as the person left them, to be done in that order, or
    /// `None` to stop the answer with nothing done. A task is one line; empty ones are let go.
    pub fn answer_plan(&self, session_id: &str, steps: Option<Vec<String>>, models: Option<Vec<Option<String>>>) -> Result<()> {
        let steps = match steps {
            Some(steps) => {
                // The person's model for each task (O20) goes with its task; an empty task goes with its model.
                let models = models.unwrap_or_default();
                let paired: Vec<(String, Option<String>)> = steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (s.split_whitespace().collect::<Vec<_>>().join(" "), models.get(i).cloned().flatten().map(|m| m.trim().to_string()).filter(|m| !m.is_empty())))
                    .filter(|(s, _)| !s.is_empty())
                    .collect();
                let kept: Vec<String> = paired.iter().map(|(s, _)| s.clone()).collect();
                let chosen: Vec<Option<String>> = paired.into_iter().map(|(_, m)| m).collect();
                if kept.is_empty() {
                    return Err(Error::Invalid("A plan needs at least one task. Cancel stops the answer instead.".into()));
                }
                if kept.len() > tools::MOST_STEPS_IN_A_PLAN {
                    return Err(Error::Invalid(format!("A plan has at most {} tasks.", tools::MOST_STEPS_IN_A_PLAN)));
                }
                if kept.iter().any(|s| s.chars().count() > 300) {
                    return Err(Error::Invalid("A task is a line of at most 300 characters.".into()));
                }
                Some((kept, chosen))
            }
            None => None,
        };
        let sender = self.plans().get_mut(session_id).and_then(|w| w.answer.take());
        match sender {
            Some(answer) => {
                let _ = answer.send(steps);
                Ok(())
            }
            None => Err(Error::NotFound("No plan is waiting in this session.".into())),
        }
    }

    /// The use of a tool that is waiting for the person's yes in a session, if one is.
    pub fn waiting_for(&self, session_id: &str) -> Option<permissions::Request> {
        self.asking().get(session_id).map(|w| w.request.clone())
    }

    /// The tools that need not ask again in a session, because the person said so.
    pub fn need_not_ask(&self, session_id: &str) -> Vec<String> {
        let mut tools: Vec<String> = self.granted_in().get(session_id).map(|t| t.iter().filter(|(tool, was)| self.as_it_is(tool) == **was).map(|(tool, _)| tool.clone()).collect()).unwrap_or_default();
        tools.sort();
        tools
    }

    /// The person's answer to a use of a tool that is waiting.
    pub fn answer_request(&self, session_id: &str, request_id: &str, said: Said) -> Result<()> {
        let mut asking = self.asking();
        let waiting = asking
            .get_mut(session_id)
            .filter(|w| w.request.id == request_id)
            .ok_or_else(|| Error::NotFound("Nothing is waiting for that answer. It may have been answered already, or the answer was stopped.".into()))?;
        if let Some(answer) = waiting.answer.take() {
            let _ = answer.send(said);
        }
        Ok(())
    }

    /// Gives a session the folder its tools may work in, or takes it away (`None`). The folder must be
    /// there. Not while an answer is being written: the tools in view would change under it.
    pub fn set_folder(&self, session_id: &str, folder: Option<&str>) -> Result<Session> {
        if self.answering(session_id) {
            return Err(Error::Busy("This session is writing an answer. Wait for it, or stop it, and then change its folder.".into()));
        }
        let folder = match folder.map(str::trim).filter(|f| !f.is_empty()) {
            None => None,
            Some(named) => {
                let path = std::path::Path::new(named);
                if !path.is_absolute() {
                    return Err(Error::Invalid(format!("\"{named}\" is not a full path. Write it from the root, like /home/you/project.")));
                }
                let real = path.canonicalize().map_err(|_| Error::Invalid(format!("There is no folder \"{named}\" on this computer.")))?;
                if !real.is_dir() {
                    return Err(Error::Invalid(format!("\"{named}\" is a file, not a folder.")));
                }
                if real.parent().is_none() {
                    return Err(Error::Invalid("The whole computer cannot be a session's folder. Choose a folder inside it.".into()));
                }
                // Their keys, passwords and mail are in it, and what starts when they sign in.
                if crate::places::holds_the_home(&real) {
                    return Err(Error::Invalid("That is your whole home folder, with your passwords and keys in it. Choose a folder inside it, or make a new one for this.".into()));
                }
                if crate::places::is_demidos_own(&real) {
                    return Err(Error::Invalid("That is Demido's own folder, where it keeps your sessions and keys. Choose another one.".into()));
                }
                Some(real.to_string_lossy().into_owned())
            }
        };
        let before = self.sessions.get(session_id)?.folder;
        let session = self.sessions.set_folder(session_id, folder.as_deref())?;
        if before != session.folder {
            self.give_back(before.as_deref());
        }
        self.events.append("session.changed", Some(session_id), json!({ "folder": session.folder }))?;
        Ok(session)
    }

    /// Sets how much a session may do without asking. What the person had said need not ask again is
    /// forgotten: it was said under the old level.
    pub fn set_permission(&self, session_id: &str, level: &str) -> Result<Session> {
        if Level::from(level).is_none() {
            return Err(Error::Invalid(format!("A session can be: {}. \"{level}\" is not one of them.", permissions::LEVELS.join(", "))));
        }
        let session = self.sessions.set_permission(session_id, level)?;
        self.granted_in().remove(session_id);
        self.events.append("session.changed", Some(session_id), json!({ "permission": session.permission }))?;
        Ok(session)
    }

    /// Undoes a change a tool made to a file: puts back what the file held, or removes a file the change
    /// created. What is in the file now is lost; that is what undoing means.
    pub async fn undo(&self, session_id: &str, change_id: &str) -> Result<Change> {
        if self.answering(session_id) {
            return Err(Error::Busy("This session is writing an answer. Wait for it, or stop it, and then undo.".into()));
        }
        let session = self.sessions.get(session_id)?;
        let (change, before) = self.sessions.change_with_before(change_id)?;
        if change.session_id != session_id {
            return Err(Error::NotFound(format!("There is no change \"{change_id}\" in this session.")));
        }
        if change.undone_at.is_some() {
            return Err(Error::Invalid(format!("The change to {} was undone already.", change.path)));
        }
        // A change to one of the person's notes: put back in its vault (I11).
        if change.path.starts_with(notes::MARK) {
            self.put_note_back(&change.path, before).map_err(Error::Invalid)?;
            self.sessions.mark_undone(change_id)?;
            self.events.append("change.undone", Some(session_id), json!({ "change": change_id, "path": change.path }))?;
            return self.sessions.change_with_before(change_id).map(|(change, _)| change);
        }
        let Some(folder) = session.folder else {
            return Err(Error::Invalid("This session has no folder any more, so there is nowhere to put the file back.".into()));
        };
        if change.whole_folder {
            // Everything a program did: the folder goes back to how it was saved before the program ran.
            let Some(place) = self.sessions.checkpoint_of(change_id)? else {
                return Err(Error::Invalid("The folder as it was before that command is no longer kept.".into()));
            };
            // A server at work in the folder would write into it while it is put back.
            if let Some(servers) = &self.servers {
                servers.end_in(std::path::Path::new(&folder), "The folder was put back as it was before, so it was stopped.").await;
            }
            let into = folder.clone();
            crate::aside::aside(move || {
                crate::checkpoint::restore(std::path::Path::new(&into), std::path::Path::new(&place)).map_err(Error::Invalid)?;
                let _ = std::fs::remove_dir_all(&place);
                Ok(())
            })
            .await?;
        } else {
            tools::files::put_back(std::path::Path::new(&folder), &tools::files::Changed { path: change.path.clone(), before }).map_err(Error::Invalid)?;
        }
        self.sessions.mark_undone(change_id)?;
        self.events.append("change.undone", Some(session_id), json!({ "change": change_id, "path": change.path }))?;
        self.sessions.change_with_before(change_id).map(|(change, _)| change)
    }

    /// Changes a session: its title, its model, whether the model thinks first. A model must be one that is
    /// on this computer; a way of thinking must be one the model has.
    pub async fn change(&self, session_id: &str, title: Option<&str>, model: Option<&str>, thinking: Option<&str>) -> Result<Session> {
        let before = self.sessions.get(session_id)?;
        if let Some(named) = model {
            if crate::providers::split(named).is_some() {
                self.providers()?.usable(named)?;
            } else if !self.engine.list().await?.models.iter().any(|m| m.id == named) {
                return Err(Error::NotFound(format!("There is no model called \"{named}\" on this computer.")));
            }
        }
        if let Some(wanted) = thinking.filter(|t| *t != "off") {
            // What the session's model (the new one, if it is being changed) can be set to. Not known until
            // the model has been loaded once; then "on" is taken on trust and the runtime decides.
            let choices = self.thinking_choices(model.unwrap_or(&before.model)).await?;
            match choices {
                Some(can) if can.is_empty() => return Err(Error::Invalid(format!("{} does not think before it answers, so there is nothing to turn on.", model.unwrap_or(&before.model)))),
                Some(can) if !can.iter().any(|c| c == wanted) => return Err(Error::Invalid(format!("Thinking can be: off, {}. \"{wanted}\" is not one of them.", can.join(", ")))),
                None if wanted != "on" && own::parts(model.unwrap_or(&before.model)).is_some() => {
                    return Err(Error::Invalid("The server does not say how this model thinks, so thinking can only be off or on.".into()));
                }
                None if wanted != "on" => return Err(Error::Invalid("Until this model has been loaded once, thinking can only be off or on.".into())),
                _ => {}
            }
        }
        let mut changed = self.sessions.change(session_id, title, model, thinking)?;
        // An account belongs to one provider: a model of another goes through that one's default.
        let provider_of = |model: &str| crate::providers::split(model).map(|(d, _)| d.id);
        if changed.account.is_some() && provider_of(&changed.model) != provider_of(&before.model) {
            changed = self.sessions.set_account(session_id, None)?;
        }
        self.events.append("session.changed", Some(session_id), json!({ "title": changed.title, "model": changed.model, "thinking": changed.thinking, "account": changed.account }))?;
        Ok(changed)
    }

    /// Sets the account a session goes through: one of its model's provider's, or (`None`) the default.
    pub fn set_account(&self, session_id: &str, account: Option<&str>) -> Result<Session> {
        let session = self.sessions.get(session_id)?;
        if let Some(account) = account {
            let Some((def, _)) = crate::providers::split(&session.model).filter(|(d, _)| d.id != own::OWN) else {
                return Err(Error::Invalid("This session's model is not at a provider: it has no account.".into()));
            };
            if !self.providers()?.account_rows(Some(def.id))?.iter().any(|a| a.id == account) {
                return Err(Error::NotFound(format!("{} has no account \"{account}\" in Demido.", def.name)));
            }
        }
        let changed = self.sessions.set_account(session_id, account)?;
        self.events.append("session.changed", Some(session_id), json!({ "title": changed.title, "model": changed.model, "thinking": changed.thinking, "account": changed.account }))?;
        Ok(changed)
    }

    /// Ends the thought the model is in, so that it goes on to its answer. False when it was not thinking.
    pub async fn answer_now(&self, session_id: &str) -> Result<bool> {
        let named = self.running_in(session_id).and_then(|live| live.named());
        let Some(named) = named else { return Ok(false) };
        let session = self.sessions.get(session_id)?;
        // A provider's model cannot be told this from outside.
        if crate::providers::split(&session.model).is_some() {
            return Ok(false);
        }
        self.engine.end_thought(&session.model, &named).await
    }

    /// Stops the answer being written in a session, or its being made shorter. What was written so far is kept. False if
    /// there was nothing to stop.
    pub fn stop(&self, session_id: &str) -> bool {
        match self.running_in(session_id) {
            Some(live) => {
                live.stop.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// What comes before the request of a turn: what the model is told first, then what was said, oldest
    /// first. And the request itself: the last thing the person said. Nothing that was in an earlier prompt
    /// is changed or left out later, so the runtime never reads it twice. The one exception is when the
    /// conversation is made shorter: then the older messages give way to an account of them, once, and the
    /// prompt is stable again from there.
    fn before(&self, session: &Session, answer_id: &str) -> Result<(Vec<Value>, String)> {
        let (account, in_view) = self.in_view(&session.id)?;
        let told = match &account {
            Some(summary) => format!("{}\n\nEarlier in this conversation, in short:\n{}{}", self.told_first(session), tools::clean(&summary.content), self.pinned_told(&session.id, &account)),
            None => self.told_first(session),
        };
        let mut messages = vec![json!({ "role": "system", "content": told })];
        // The day is said once, at the start. When the person speaks again on a later day, that is said too.
        // From what is stored, so it reads the same in every later prompt.
        let mut day = (self.clock)(session.created_at).date;
        let mut dated = |m: &Message| {
            let at = (self.clock)(m.created_at);
            // What the person wrote may be pasted from anywhere. It cannot carry a turn marker either.
            let said = tools::clean(&m.content);
            if at.date == day {
                return said;
            }
            day = at.date;
            format!("Today's date is now {}.\n\n{said}", at.day)
        };
        // What a past answer's tools were followed by names the request they were used for.
        let mut asked = String::new();
        // The answer about to be written is not part of its own question.
        let upto = in_view.iter().position(|m| m.id == answer_id).unwrap_or(in_view.len());
        let request_at = in_view[..upto].iter().rposition(|m| m.role == "user");
        // What other sessions said (S5) goes with the person's next message, fenced as text from outside: a model's
        // template has no turn of its own for it.
        let mut from_others = String::new();
        let mut before_request = String::new();
        for (i, m) in in_view[..upto].iter().enumerate() {
            if m.role == "session" {
                let (from, text) = m.content.split_once('\n').unwrap_or(("Another session", &m.content));
                from_others.push_str(&format!("<from another session: {from}>\n{}\n</from another session>\n\n", tools::clean(text)));
                continue;
            }
            if Some(i) == request_at {
                before_request = std::mem::take(&mut from_others);
            }
            // An answer that failed or was stopped before its first word said nothing.
            if Some(i) == request_at || (m.role == "assistant" && m.content.trim().is_empty()) {
                continue;
            }
            if m.role == "assistant" {
                // The tools an answer used are part of what led to it: each call and its result, as they were.
                messages.extend(turn::after_request(&m.steps, &turn::End::Answer, &turn::Words::request(&asked)));
                messages.push(json!({ "role": m.role, "content": m.content }));
            } else {
                asked = dated(m);
                let with_others = format!("{}{asked}", std::mem::take(&mut from_others));
                messages.push(json!({ "role": m.role, "content": self.as_seen(session, with_others, m) }));
            }
        }
        Ok((messages, request_at.map(|i| format!("{before_request}{}", dated(&in_view[i]))).unwrap_or_default()))
    }

    /// The prompt for the answer itself: everything before, the request, and the tools used for it. The
    /// request's pictures go with it (L27), in the first message after what came before.
    fn prompt(&self, session: &Session, answer_id: &str) -> Result<Vec<Value>> {
        let (mut messages, request) = self.before(session, answer_id)?;
        let steps = self.sessions.message(answer_id)?.steps;
        let from = messages.len();
        messages.extend(turn::request_messages(&request, &steps, &turn::End::Answer, &turn::Words::request(&request)));
        let (_, in_view) = self.in_view(&session.id)?;
        let upto = in_view.iter().position(|m| m.id == answer_id).unwrap_or(in_view.len());
        if let Some(asked) = in_view[..upto].iter().rev().find(|m| m.role == "user")
            && let Some(first) = messages.get_mut(from)
        {
            let text = first["content"].as_str().unwrap_or_default().to_string();
            first["content"] = self.as_seen(session, text, asked);
        }
        self.with_page_picture(session, &steps, &mut messages, from);
        Ok(messages)
    }

    /// The page as the browser showed it after the newest of a request's steps that took a picture of one, given with
    /// that step's result to a model that reads pictures (DECISIONS Z22). Only the newest: each is large. `from`:
    /// where the request's messages start (the request, then each step's call and result).
    pub(crate) fn with_page_picture(&self, session: &Session, steps: &[tools::Step], messages: &mut [Value], from: usize) {
        if self.reads_pictures(session) != Some(true) {
            return;
        }
        let Some(browser) = self.browser() else { return };
        page_picture_into(steps, messages, from, |name| browser.picture(&session.id, name));
    }

    /// A person's message as the session's model is given it: with its pictures where the model reads them;
    /// where it is known not to (the session's model was changed since), a word that one was there.
    fn as_seen(&self, session: &Session, text: String, m: &Message) -> Value {
        let text = if m.role == "user" { self.with_chart_form(session, text, &m.content) } else { text };
        if m.pictures.is_empty() {
            return json!(text);
        }
        // A model that cannot see is given what a model that sees wrote of each (L37).
        if self.reads_pictures(session) == Some(false) {
            return json!(format!("{text}{}", sight::pictures_told(m)));
        }
        with_pictures(json!(text), &self.pictures_of(m))
    }

    /// The pictures a message carries, read from where they are kept. One that is gone is left out.
    fn pictures_of(&self, m: &Message) -> Vec<(String, Vec<u8>)> {
        m.pictures.iter().filter_map(|p| self.picture(&m.session_id, &p.id).ok().map(|(bytes, mime)| (mime.to_string(), bytes))).collect()
    }

    /// Writes an answer, from its model being made ready to its end being stored. `place`: the session's, held until
    /// the answer is in the store.
    async fn write_answer(self: Arc<Self>, session: Session, answer_id: String, place: Place, how: How) {
        self.turns_started.fetch_add(1, Ordering::Relaxed);
        self.stop_naming();
        let live = place.live.clone();
        // What was written before, where an answer is written again: it is put back when nothing comes in its place.
        let was = self.sessions.message(&answer_id).ok().filter(|m| !m.content.is_empty());
        // Told to the windows as it arrives, every few tens of milliseconds, and stored every few seconds.
        let tell = || {
            if live.tell(false) {
                self.save_so_far(&live);
            }
        };
        // A conversation too long for the model is made as short as it gets, once, and the answer tried again, if
        // nothing was done for it yet: a tool that ran is not run twice (research note 42, from pi).
        let mut made_shorter = false;
        let outcome: Result<Answer> = loop {
            let tried: Result<Answer> = async {
                // The model is loaded if it is not: its loading is told by the engine's own news. One elsewhere is checked.
                self.ready(&session).await?;
                // A picture for a model that cannot see is described first, by one that sees (L37).
                self.see_for(&session, &answer_id, &live.stop).await?;
                // A program on this computer runs its own loop: it is given the message, and watched.
                if crate::providers::split(&session.model).is_some_and(|(d, _)| d.program) {
                    let mut heard = |piece: Piece| {
                        match piece {
                            Piece::Text(text) => live.write(text, |_| true, |_| ()),
                            Piece::Thought(text) => live.think(text, |_| ()),
                            Piece::Begun => live.does(Phase::Working, None),
                            Piece::Busy(why) => live.does(Phase::Retrying, Some(why)),
                            // A program says itself which of its words are its thought.
                            Piece::Started(_) | Piece::WasThought => {}
                        }
                        tell();
                    };
                    return self.program_answer(&session, &answer_id, &live, &mut heard).await;
                }
                // A conversation that has grown past the set size is made shorter first, so that this answer has room.
                let room = self.context_use(&session.id)?;
                if room.auto && room.used > room.compact_at {
                    match self.account_of(&session, "auto", Some(&answer_id), &live.stop).await {
                        Ok(_) | Err(Error::Invalid(_)) => {}
                        Err(Error::Stopped(_)) if live.stopped() => return Ok(Answer { stopped: true, ..Answer::default() }),
                        // Its model was unloaded while it was being loaded: it is not loaded again for the answer.
                        Err(why @ Error::Stopped(_)) => return Err(why),
                        // If the account cannot be written, the answer is still tried: the runtime says no if it truly does not fit.
                        Err(e) => tracing::warn!("A session could not be made shorter: {e}"),
                    }
                }
                // What the model needs before it can answer: a tool, or the work split into tasks and done.
                match &how {
                    How::Say { plan, watched } => {
                        if self.settings.value::<bool>("tools.use").unwrap_or(true) {
                            self.work(&session, &answer_id, *plan, *watched, &live.stop).await?;
                        }
                    }
                    How::Again { task, said } => self.redo_task(&session, &answer_id, task, said, &live.stop).await?,
                }
                // What was changed in Demido's window waits for the person's yes: all of it at once (I23).
                self.window_for_yes(&session, &answer_id, &live.stop).await?;
                // And what its servers did to files that other programs obey.
                self.servers_for_yes(&session, &answer_id, &live.stop).await?;
                if live.stopped() {
                    return Ok(Answer { stopped: true, ..Answer::default() });
                }
                let thinks = session.thinking != "off";
                let mut body = json!({
                    "model": session.model,
                    "messages": self.prompt(&session, &answer_id)?,
                    "stream": true,
                    "stream_options": { "include_usage": true },
                    // Said both ways: the first is how this family of templates is told, the second how the runtime is.
                    "chat_template_kwargs": { "enable_thinking": thinks },
                });
                if !thinks {
                    body["reasoning_effort"] = json!("none");
                } else {
                    // So that a thought that runs long can be ended from outside.
                    body["reasoning_control"] = json!(true);
                    if session.thinking != "on" {
                        body["reasoning_effort"] = json!(session.thinking);
                    }
                }
                // How a model on this computer picks its words: the person's settings for it, or its maker's,
                // for this way of answering (`engine::sampling`). A model elsewhere is left to its provider.
                if crate::providers::split(&session.model).is_none() {
                    self.engine.sampling_in(&session.id, &session.model, thinks).into_request(&mut body);
                }
                // A character's temperature is the person's choice for it, here as at a provider (E3).
                if let Some(t) = self.character_of(&session).and_then(|c| c.temperature) {
                    body["temperature"] = json!(t);
                }
                // After a tool was used, a small model sometimes hands its answer back wrapped the way the tool's
                // result came to it: {"result": "..."}. And with a tool or without, one sometimes writes a request for
                // a tool where its answer should be, with a result it made up after it (Granite 3.3, asked "Ready?" in
                // voice mode). An answer that starts like either is held back until it is whole, and then unwrapped
                // (`turn::unwrapped`), tried again (T17) or shown as it is.
                let used_a_tool = !self.sessions.message(&answer_id)?.steps.is_empty();
                let held = |w: &str| {
                    let w = w.trim_start();
                    w.starts_with('{') || w.starts_with("<result>") || (!w.is_empty() && "<result>".starts_with(w))
                };
                // The answer so far, and the thought before it, looked at now and then: a model that goes round is
                // stopped (`turn::going_round`).
                let (mut answer_looked, mut thought_looked) = (Looked::default(), Looked::default());
                let mut ends_at = None;
                // A thought that goes round, or that takes all the room there is, is ended first, so that the model goes
                // on to its answer: what the person's "Answer now" does. Only one that goes on all the same is stopped.
                let mut thought = Thoughts { room: self.room_to_think(&session)?, ..Thoughts::default() };
                let mut heard = |piece: Piece| {
                    match piece {
                        Piece::Started(name) => live.is_named(name),
                        Piece::Text(text) => {
                            let end = live.write(text, |whole| !held(whole), |whole| if ends_at.is_none() && answer_looked.is_time(whole) { turn::going_round(whole) } else { None });
                            if end.is_some() {
                                ends_at = end;
                                live.stop.store(true, Ordering::Relaxed);
                            }
                        }
                        Piece::Thought(text) => {
                            // The runtime sends a thought token by token.
                            thought.tokens += 1;
                            let no_room = thought.room.is_some_and(|room| thought.tokens > room);
                            let look = |whole: &str| (thought_looked.is_time(whole) && thought.stopped_at.is_none()).then(|| (whole.len(), turn::going_round(whole)));
                            if let Some((len, round)) = live.think(text, look)
                                && (round.is_some() || no_room)
                            {
                                match (thought.ended_at, live.named().filter(|_| thought.room.is_some())) {
                                    (None, Some(named)) => {
                                        thought.ended_at = Some(len);
                                        thought.for_room = round.is_none();
                                        let (me, model) = (self.clone(), session.model.clone());
                                        tokio::spawn(async move { me.engine.end_thought(&model, &named).await });
                                    }
                                    // It was told a moment ago, and what it had begun to say may still be coming.
                                    (Some(ended), _) if len < ended + 600 => {}
                                    _ if round.is_some() || thought.ended_at.is_some() => {
                                        thought.stopped_at = Some(round.unwrap_or(len));
                                        live.stop.store(true, Ordering::Relaxed);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Piece::WasThought => {
                            live.was_thought();
                            (answer_looked, ends_at) = (Looked::default(), None);
                        }
                        // What the model is doing before it writes is told by whoever asks it (`Chat::ask`).
                        Piece::Begun | Piece::Busy(_) => {}
                    }
                    tell();
                };
                let mut answer = self.ask(&session, body.clone(), &live.stop, &mut heard).await?;
                // A request for a tool where the answer should be: the asking is over, so nothing more is run. The
                // model is told so once and tries again. (Tried on a real model: after a command that printed
                // nothing, it wrote the same request again as its answer. Granite, with no tool needed, asked for
                // one and wrote a made-up result under it: what it is shown again is the request alone.)
                if !answer.stopped
                    && let Some(request) = turn::request_of(&answer.content)
                {
                    let mut messages = body["messages"].as_array().cloned().unwrap_or_default();
                    messages.push(json!({ "role": "assistant", "content": request }));
                    messages.push(
                        json!({ "role": "user", "content": "That is a request for a tool, not an answer. No more tools can be used now. Answer the person in plain words, from what you have." }),
                    );
                    body["messages"] = Value::Array(messages);
                    // What it wrote at the first try is let go of.
                    live.begins_again();
                    answer = self.ask(&session, body, &live.stop, &mut heard).await?;
                }
                if held(&answer.content) {
                    if let Some(inside) = turn::unwrapped(&answer.content).filter(|_| used_a_tool) {
                        answer.content = inside;
                    } else if turn::request_of(&answer.content).is_some() {
                        answer.not_an_answer = true;
                    }
                    // Held back while it was written; told now, whole.
                    live.shows(&answer.content);
                }
                // A chart that cannot be drawn is written again by the model, once (L36).
                if !answer.stopped
                    && ends_at.is_none()
                    && !answer.not_an_answer
                    && let Some(again) = self.charts_again(&session, &answer.content, &live.stop).await
                {
                    answer.content = again;
                    answer.chart_again = true;
                }
                if let Some(end) = ends_at {
                    // Kept up to the first of the repeats. The rest said nothing new.
                    answer.content.truncate(end.min(answer.content.len()));
                    answer.went_round = true;
                }
                if let Some(end) = thought.stopped_at {
                    answer.thought.truncate(end.min(answer.thought.len()));
                    answer.went_round = true;
                }
                if thought.ended_at.is_some() {
                    answer.thought_ended = Some(if thought.for_room { ThoughtEnded::NoRoom } else { ThoughtEnded::WentRound });
                }
                Ok(answer)
            }
            .await;
            match tried {
                Err(Error::TooLong(why)) if !made_shorter && !live.stopped() => {
                    made_shorter = true;
                    let nothing_done =
                        self.sessions.message(&answer_id).is_ok_and(|m| m.steps.is_empty()) && self.sessions.tasks(&session.id).is_ok_and(|t| !t.iter().any(|t| t.message_id == answer_id));
                    match self.account_of(&session, "overflow", Some(&answer_id), &live.stop).await {
                        Ok(_) if nothing_done => {
                            live.begins_again();
                            continue;
                        }
                        Ok(_) => break Err(Error::TooLong("The conversation grew too long for the model with what the tools gave. It has been made shorter: ask again.".into())),
                        Err(e) => {
                            tracing::info!("A conversation too long for its model could not be made shorter: {e}");
                            break Err(Error::TooLong(why));
                        }
                    }
                }
                other => break other,
            }
        };
        live.tell(true);
        // What the answer cost elsewhere, with everything asked for it (the tools it chose, its tasks).
        let cost = self.providers.as_ref().filter(|_| crate::providers::split(&session.model).is_some()).and_then(|p| p.cost_of(&answer_id).ok().flatten());
        let ending = self.ending(&live, outcome, was);
        let mut timings = ending.timings;
        if let Some((usd, exact)) = cost {
            // Also for one that broke off: it was paid for, and shows what for.
            let t = timings.get_or_insert_with(|| self.providers.as_ref().and_then(|p| p.tokens_for(&answer_id).ok()).unwrap_or_default());
            (t.cost_usd, t.cost_exact) = (Some(usd), Some(exact));
        }
        let why = ending.why.as_deref();
        let ended = self.sessions.finish(&answer_id, &ending.content, Some(&ending.thought), ending.state, why, timings.as_ref()).map(|_| {
            // Stored: from here on there is nothing left to lose.
            live.is_stored();
            if let (Some((_, false)), Some(p)) = (cost, &self.providers)
                && let Err(e) = p.put_cost_right(&answer_id)
            {
                tracing::warn!("What an answer cost could not be written on it: {e}");
            }
            let kind = match ending.state {
                "stopped" => "message.stopped",
                "failed" => "message.failed",
                _ => "message.done",
            };
            let t = timings.unwrap_or_default();
            (kind, json!({ "message": answer_id, "written": t.written, "per_second": t.per_second, "reused": t.reused, "read": t.read, "problem": why }))
        });
        // A model on this computer that answered and was never tried is tried on its use of tools (L30), giving way as
        // soon as anyone asks it anything.
        let answered = matches!(ended, Ok(("message.done", _)));
        let try_it = answered
            && crate::providers::split(&session.model).is_none()
            && self.settings.value::<bool>("models.tryTools").unwrap_or(true)
            && self.settings.value::<bool>("tools.use").unwrap_or(true)
            && self.engine.tried(&session.model).is_none();
        // A change to the window that the person was not asked about, as the answer was stopped or failed before that,
        // is not used (I23).
        if let Some(adapt) = self.adapt()
            && let Err(e) = adapt.set_aside(&session.id, "The answer ended before you were asked about this change, so it is not used.")
        {
            tracing::warn!("A change to the window could not be set aside: {e}");
        }
        // The session is free from here on, and a window that is told so finds it free.
        drop(place);
        let finished = match ended {
            Ok((kind, data)) => {
                let _ = self.events.append(kind, Some(&session.id), data);
                Some(kind)
            }
            // The session was deleted while its answer was being written: there is nowhere to write it.
            Err(Error::NotFound(_)) => None,
            // The disk is full, or worse. `Place` tried once more, and said so when it could.
            Err(_) if self.sessions.message(&answer_id).is_ok_and(|m| m.state != "answering") => None,
            // The person is told, and has the words on the screen.
            Err(e) => {
                tracing::error!("An answer could not be stored: {e}");
                self.events.tell(
                    "message.failed",
                    Some(&session.id),
                    json!({ "message": answer_id, "problem": format!("The answer could not be stored. Copy it before you close this window. ({e})") }),
                );
                None
            }
        };
        // The other sessions in this folder are told which files this turn changed (S5).
        if let Ok(done) = self.sessions.message(&answer_id) {
            self.tell_others_of_changes(&session, &done.steps);
        }
        self.after_a_turn(&session.id, finished == Some("message.done"));
        // The session is named and tagged once its first answer is there (S13), a moment's work; then the trial, which
        // is minutes. Not when the next answer has begun already: both are for when nobody waits.
        if answered && !self.answering(&session.id) {
            tokio::spawn(async move {
                self.name_after(&session.id).await;
                if try_it {
                    self.start_trial(&session.model, true);
                }
            });
        }
    }

    /// Says what the person sent meanwhile, or holds it (DECISIONS L25): said after an answer that came to its end, or
    /// after one stopped for what they asked for at once, which goes first. After a plain stop or a failure, what waits
    /// is held for them, to send or take back.
    fn after_a_turn(self: &Arc<Self>, session_id: &str, came_to_its_end: bool) {
        let stopped_for_one = self.sessions.queued(session_id).is_ok_and(|q| q.iter().any(|q| q.now));
        if came_to_its_end || stopped_for_one {
            self.say_queued(session_id, false);
        } else if self.sessions.hold_queued(session_id).is_ok() {
            self.tell_queued(session_id);
        }
    }

    /// How many tokens a model on this computer may think before it leaves itself no room for its answer: what the
    /// conversation leaves free, less an eighth of the whole. `None` for a model elsewhere, whose provider sees to it,
    /// and where there is too little room to say.
    fn room_to_think(&self, session: &Session) -> Result<Option<u64>> {
        if session.thinking == "off" || crate::providers::split(&session.model).is_some() {
            return Ok(None);
        }
        let now = self.context_use(&session.id)?;
        Ok(Some(now.limit.saturating_sub(now.limit / 8 + now.used).max(256)))
    }

    /// How an answer ended, for the store and for the person. However that was, what was written until then is in it.
    fn ending(&self, live: &live::Live, outcome: Result<Answer>, was: Option<Message>) -> Ending {
        let stopped_with_demido = || self.closing.load(Ordering::Relaxed).then(|| live::STOPPED_WITH_DEMIDO.to_string());
        let ending = match outcome {
            Ok(answer) => {
                let nothing = answer.content.trim().is_empty();
                // A program may end with what it did, and no word about it. A model that was asked for an answer may not.
                let silent = nothing && !answer.stopped && !answer.by_a_program;
                // A request for a tool where the answer should be is shown, and said to be no answer.
                let state = if answer.stopped {
                    "stopped"
                } else if answer.not_an_answer || silent {
                    "failed"
                } else {
                    "done"
                };
                let why = if answer.went_round && nothing && answer.thought_ended == Some(ThoughtEnded::NoRoom) {
                    Some("The model used all its room on thinking, and wrote no answer. Ask again with thinking lower, or start a new session.")
                } else if answer.went_round && nothing {
                    Some("The model kept thinking in circles, so Demido stopped it. Ask again, or try another model.")
                } else if answer.went_round {
                    Some("The model began to repeat itself, so Demido stopped it here.")
                } else if answer.stopped {
                    None
                } else if answer.not_an_answer {
                    Some("The model wrote a request for a tool where its answer should be. Nothing more was run. Ask again, or try another model.")
                } else if silent && answer.ran_out {
                    Some("The model used all its room on thinking, and wrote no answer. Ask again with thinking lower, or start a new session.")
                } else if silent {
                    Some("The model ended without writing an answer. Ask again, or try another model.")
                } else if answer.declined {
                    Some("The provider's own safety rules stopped the answer here.")
                } else if answer.ran_out {
                    Some("The answer stops here because the model ran out of room, not because it was done. Write \"Go on\" to get the rest.")
                } else if answer.chart_again {
                    Some("A chart in this answer could not be drawn as it was first written, so the model wrote it again.")
                } else {
                    match answer.thought_ended {
                        Some(ThoughtEnded::WentRound) => Some("The model began to think in circles, so Demido ended the thought and had it answer."),
                        Some(ThoughtEnded::NoRoom) => Some("The thought was taking up all the model's room, so Demido ended it and had the model answer."),
                        None => None,
                    }
                };
                Ending {
                    content: answer.content,
                    thought: answer.thought,
                    state,
                    why: why.map(str::to_string).or_else(|| if answer.stopped { stopped_with_demido() } else { None }),
                    timings: Some(answer.timings),
                }
            }
            Err(why) => {
                let (content, thought) = live.so_far();
                // What a stop broke off was stopped, whatever words it broke off with.
                let (state, why) = if live.stopped() { ("stopped", stopped_with_demido()) } else { ("failed", Some(why.to_string())) };
                Ending { content, thought, state, why, timings: None }
            }
        };
        match was {
            // An answer that was to be written again, and was not: the one there was stays.
            Some(was) if ending.state != "done" && ending.content.trim().is_empty() => Ending {
                content: was.content,
                thought: was.thought.unwrap_or_default(),
                state: "done",
                why: Some(match ending.why {
                    Some(why) => format!("It could not be written again, so this is the answer as it was. {why}"),
                    None => "It was stopped before it was written again, so this is the answer as it was.".into(),
                }),
                timings: was.timings,
            },
            _ => ending,
        }
    }
}

/// How an answer ended, as it is stored.
struct Ending {
    content: String,
    thought: String,
    /// `done`, `stopped` or `failed`.
    state: &'static str,
    /// What the person is told of it.
    why: Option<String>,
    timings: Option<crate::sessions::Timings>,
}

/// When a text that grows was last looked through for a model going round: not at each word.
struct Looked {
    next: usize,
    len: usize,
}

impl Default for Looked {
    fn default() -> Self {
        Self { next: 400, len: 0 }
    }
}

impl Looked {
    fn is_time(&mut self, whole: &str) -> bool {
        // Shorter than it was: it was begun again.
        if whole.len() < self.len {
            *self = Self::default();
        }
        self.len = whole.len();
        let now = whole.len() >= self.next;
        if now {
            self.next = whole.len() + 200;
        }
        now
    }
}

/// How the thought before an answer goes.
#[derive(Default)]
struct Thoughts {
    tokens: u64,
    /// How many there is room for. `None` where the model cannot be told to end its thought.
    room: Option<u64>,
    /// How long the thought was when the model was told to end it.
    ended_at: Option<usize>,
    /// It was told so for want of room, not for going round.
    for_room: bool,
    /// Where the thought is cut: the model went on thinking all the same, and was stopped.
    stopped_at: Option<usize>,
}

#[cfg(test)]
mod tests;

pub use agents::Member;
pub use ask::Thing;
pub use mail::{MailHelp, MailHelped};
