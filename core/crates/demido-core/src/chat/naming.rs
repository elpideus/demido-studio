//! A session named and tagged by a model after its first answer (brief 4.21, DECISIONS S13).
//!
//! The model is shown a short copy of how the conversation began, fenced, on a context of its own, and asked what it
//! is about: a title and one to three tags, held to that shape. Measured on the four test models (research note 61,
//! `core/dev/naming-trial.py`): 52 of 56 titles named the subject and 55 of 56 conversations got a fitting tag. Told
//! the tags the person has already, they did worse and put "italian" on a broken boiler, so a new tag is matched to
//! one in use by code (`tag_key`), not by the model.
//!
//! It is free and never in the way: a model on this computer does it, the session's own or one that is loaded, and
//! none is loaded for it; it stops as soon as anyone says anything anywhere, and is then tried after the next answer.
//! What the person named or tagged is never changed.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use super::{Chat, agents};
use crate::sessions::groups::{TAG_AT_MOST, tag_from, tag_key};
use crate::sessions::{Message, Session, title_from};
use crate::{Error, Result};

/// What the model is told, word for word, before and after the beginning of the conversation.
pub const ROLE: &str = "You name conversations. You never continue or answer them.";
pub const QUESTION: &str = "Above is a conversation between a person and a model. Do not answer it or go on with it. Give it a title for a list of conversations: what it is about, in 2 to 6 words, in the person's language. Then 1 to 3 tags: general subjects, one lowercase word each. Reply with one JSON object: {\"title\": \"…\", \"tags\": [\"…\"]}";

/// How much of the first thing said, and of its answer, the model is shown, in characters.
const SAID_AT_MOST: usize = 1000;
const ANSWER_AT_MOST: usize = 600;
/// Fewer words than this from the person ("hi") say nothing of what a conversation is about: it waits for more.
const WORDS_AT_LEAST: usize = 3;
const TITLE_AT_MOST: usize = 60;

#[derive(Deserialize)]
struct Named {
    title: String,
    tags: Vec<String>,
}

/// How naming the older sessions stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Naming {
    /// It is being done now.
    pub running: bool,
    pub done: u32,
    pub of: u32,
}

/// A title as it is kept: on one line, without quotes or marks around it, beginning with a capital, and cut where it
/// is long. `None`: it says nothing.
fn tidy(title: &str) -> Option<String> {
    let line = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_matches(|c: char| matches!(c, '"' | '\'' | '“' | '”' | '«' | '»' | '*' | '#' | '`' | '.' | ',' | ':' | ';') || c.is_whitespace());
    if line.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
        return None;
    }
    // Written whole in capitals, with more than one word: as a sentence. One word may be a name ("HTML").
    let line = if line.contains(' ') && !line.chars().any(char::is_lowercase) && line.chars().any(char::is_uppercase) { line.to_lowercase() } else { line.to_string() };
    // A long title often has a short one before its colon.
    let line = match line.split_once(": ") {
        Some((head, _)) if line.chars().count() > TITLE_AT_MOST && head.split_whitespace().count() >= 2 => head.to_string(),
        _ => line,
    };
    let mut chars = line.chars();
    let first = chars.next()?;
    Some(title_from(&format!("{}{}", first.to_uppercase(), chars.as_str())))
}

/// The tags a model gave, each written as one in use when it means the same, each once, the best three.
fn tags_of(given: &[String], in_use: &[(String, u32)]) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in given.iter().filter_map(|t| tag_from(t)).filter(|t| t.chars().count() <= TAG_AT_MOST && t.split(' ').count() <= 3) {
        let key = tag_key(&tag);
        let tag = in_use.iter().find(|(used, _)| tag_key(used) == key).map_or(tag, |(used, _)| used.clone());
        if !tags.iter().any(|t| tag_key(t) == key) {
            tags.push(tag);
        }
    }
    tags.truncate(3);
    tags
}

fn start_of(text: &str, at_most: usize) -> String {
    text.trim().chars().take(at_most).collect()
}

impl Chat {
    /// How sessions are named: `local` (by a model on this computer), `any` (or the session's own, elsewhere), `never`.
    fn naming(&self) -> String {
        self.settings.value::<String>("sessions.name").unwrap_or_else(|_| "local".into())
    }

    /// Whether a session's title is Demido's to change: the first line said, or a model's, or one from before Demido
    /// kept who gave it that is that first line still. Not one the person wrote, nor what Demido made a session for.
    fn title_is_ours(&self, session: &Session, messages: &[Message]) -> bool {
        match session.title_by.as_deref() {
            Some("first" | "model") => true,
            Some(_) => false,
            None => session.title == "New session" || messages.iter().find(|m| m.role == "user").is_some_and(|m| session.title == title_from(&m.content)),
        }
    }

    /// The model that names a session: its own when it is on this computer or on a server at home, else one that is
    /// loaded here; with `any` its own elsewhere, when no program runs it. `None`: there is none to ask now.
    async fn namer(&self, session: &Session, any: bool) -> Option<Session> {
        let at = crate::providers::split(&session.model);
        let here = self.engine.list().await.ok()?.models;
        if (at.is_none() && here.iter().any(|m| m.id == session.model)) || self.providers.as_ref().is_some_and(|p| p.own().is_near(&session.model)) {
            return Some(session.clone());
        }
        if let Some(loaded) = here.iter().find(|m| m.state == "loaded") {
            return Some(agents::as_agent(session, &loaded.id));
        }
        (any && at.is_some_and(|(d, _)| !d.program)).then(|| session.clone())
    }

    /// Names and tags a session after an answer, when that is due: once, when enough was said, and only what is not
    /// the person's. Whether it was done.
    pub(super) async fn name_after(self: &Arc<Self>, session_id: &str) -> bool {
        let how = self.naming();
        let due = || -> Result<bool> { Ok(how != "never" && !self.sessions.named(session_id)?.0 && !self.sessions.runs_by_itself(session_id)?) };
        if !due().unwrap_or(false) {
            return false;
        }
        let Ok(session) = self.sessions.get(session_id) else { return false };
        // Only a model that is ready: none is loaded for this.
        let Some(asked) = self.namer(&session, how == "any").await else { return false };
        // One elsewhere is checked as before an answer: still chosen, its key kept, the month's limit not reached.
        if crate::providers::split(&asked.model).is_some() && self.ready(&asked).await.is_err() {
            return false;
        }
        match self.name_with(&session, &asked, false).await {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(e) => {
                tracing::debug!("A session was not named: {e}");
                false
            }
        }
    }

    /// Names and tags a session now, because the person asked: its title too, whoever gave it, and its tags. Its model
    /// is loaded when it must be.
    pub async fn name_now(self: &Arc<Self>, session_id: &str) -> Result<Session> {
        let session = self.sessions.get(session_id)?;
        if self.answering(session_id) {
            return Err(Error::Busy("This session is writing an answer. Wait for it, or stop it, and then name it.".into()));
        }
        let asked = match self.namer(&session, true).await {
            Some(asked) => asked,
            // A session of a program's (Claude Code, OpenCode), with no model loaded here: the one a new session gets.
            None => match self.engine.list().await?.models.first() {
                Some(m) => agents::as_agent(&session, &m.id),
                None => return Err(Error::Invalid("There is no model to ask for a name: download one on the Models screen, or write the name yourself.".into())),
            },
        };
        self.ready(&asked).await?;
        self.name_with(&session, &asked, true).await?.ok_or_else(|| Error::Invalid("There is too little in this session to name it by, or the model gave no name. Write one yourself.".into()))
    }

    /// Asks a model for a session's title and tags and keeps them. `asked_for`: the person asked, so what is there is
    /// replaced. `None`: too little was said yet, the model gave nothing, or it gave way.
    async fn name_with(self: &Arc<Self>, session: &Session, asked: &Session, asked_for: bool) -> Result<Option<Session>> {
        let messages = self.sessions.messages(&session.id)?;
        let said: Vec<&Message> = messages.iter().filter(|m| m.role == "user").collect();
        let Some(answer) = messages.iter().find(|m| m.role == "assistant" && m.state == "done" && !m.content.trim().is_empty()) else { return Ok(None) };
        if said.iter().flat_map(|m| m.content.split_whitespace()).take(WORDS_AT_LEAST).count() < WORDS_AT_LEAST {
            return Ok(None);
        }
        // From the first message with something in it: "hi" is shown only with what came after.
        let about = said.iter().map(|m| m.content.as_str()).scan(0, |words, text| {
            let before = *words;
            *words += text.split_whitespace().count();
            (before < WORDS_AT_LEAST).then_some(text)
        });
        let about = about.collect::<Vec<_>>().join("\n");
        let shown = format!(
            "<conversation>\nPerson: {}\n\nModel: {}\n</conversation>\n\n{QUESTION}",
            crate::tools::clean(&start_of(&about, SAID_AT_MOST)),
            crate::tools::clean(&start_of(&answer.content, ANSWER_AT_MOST))
        );
        let shape = json!({ "type": "object", "additionalProperties": false, "required": ["title", "tags"], "properties": {
            "title": { "type": "string", "maxLength": 90 },
            "tags": { "type": "array", "minItems": 1, "maxItems": 3, "items": { "type": "string", "maxLength": 24 } } } });
        let stop = Arc::new(AtomicBool::new(false));
        if !asked_for {
            self.naming_stops.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::downgrade(&stop));
        }
        let reply = self.quietly(asked, vec![json!({ "role": "system", "content": ROLE }), json!({ "role": "user", "content": shown })], Some(shape), 120, &stop).await?;
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let Ok(named) = serde_json::from_str::<Named>(&reply) else {
            // It answered, and not with a name: asking again would give the same.
            self.sessions.mark_named(&session.id)?;
            return Ok(None);
        };
        // Read again: the person may have named or tagged it while the model wrote.
        let now = self.sessions.get(&session.id)?;
        let tags_by = self.sessions.named(&session.id)?.1;
        let title = tidy(&named.title).filter(|_| asked_for || self.title_is_ours(&now, &messages));
        let tags = if asked_for || tags_by.as_deref() != Some("person") { tags_of(&named.tags, &self.sessions.tags()?) } else { Vec::new() };
        self.sessions.mark_named(&session.id)?;
        if title.is_none() && tags.is_empty() {
            return Ok(None);
        }
        if let Some(title) = &title {
            self.sessions.set_title(&session.id, title, "model")?;
        }
        if !tags.is_empty() {
            self.sessions.set_tags(&session.id, &tags, "model")?;
        }
        let done = self.sessions.get(&session.id)?;
        self.events.append("session.changed", Some(&session.id), json!({ "title": done.title, "tags": done.tags, "named_by": asked.model }))?;
        Ok(Some(done))
    }

    /// Somebody said something: whatever is being named gives way.
    pub(super) fn stop_naming(&self) {
        for stop in self.naming_stops.lock().unwrap_or_else(|e| e.into_inner()).drain(..).filter_map(|s| s.upgrade()) {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// The sessions that were never named by a model and may be: the older ones, newest first.
    fn unnamed(&self) -> Result<Vec<Session>> {
        let mut unnamed = Vec::new();
        for s in self.sessions.list()? {
            let (named, tags_by) = self.sessions.named(&s.id)?;
            if !named && tags_by.is_none() && s.messages >= 2 && !self.sessions.runs_by_itself(&s.id)? {
                unnamed.push(s);
            }
        }
        Ok(unnamed)
    }

    /// How naming the older sessions stands: running, or how many are left to do.
    pub fn naming_older(&self) -> Result<Naming> {
        let now = self.naming_older.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Ok(if now.running { now } else { Naming { running: false, done: 0, of: self.unnamed()?.len() as u32 } })
    }

    /// Names and tags the older sessions, one by one, in the background, because the person asked. One model on this
    /// computer does all of them (loaded if none is), waiting while anything is being answered. Told as it goes
    /// (`sessions.naming`). False when it runs already or there is nothing to do.
    pub async fn name_older(self: &Arc<Self>) -> Result<bool> {
        let todo = self.unnamed()?;
        if todo.is_empty() || self.naming_older.lock().unwrap_or_else(|e| e.into_inner()).running {
            return Ok(false);
        }
        let here = self.engine.list().await?.models;
        // One that is loaded; else the one the newest of them talked to that is still here; else any.
        let talked_to = || todo.iter().find_map(|s| here.iter().find(|m| m.id == s.model));
        let Some(model) = here.iter().find(|m| m.state == "loaded").or_else(talked_to).or(here.first()).map(|m| m.id.clone()) else {
            return Err(Error::Invalid("Naming them takes a model on this computer, and there is none yet. Download one on the Models screen.".into()));
        };
        {
            let mut now = self.naming_older.lock().unwrap_or_else(|e| e.into_inner());
            if now.running {
                return Ok(false);
            }
            *now = Naming { running: true, done: 0, of: todo.len() as u32 };
        }
        let me = self.clone();
        tokio::spawn(async move {
            me.events.tell("sessions.naming", None, json!({ "running": true, "done": 0, "of": todo.len() }));
            let mut why = None;
            for (i, session) in todo.iter().enumerate() {
                if !me.naming_older.lock().unwrap_or_else(|e| e.into_inner()).running {
                    break;
                }
                // Given way to whatever is being answered, and done again when it was cut short for it.
                loop {
                    while !me.turns().is_empty() {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    let asked = agents::as_agent(session, &model);
                    let tried = match me.ready(&asked).await {
                        Ok(()) => me.name_with(session, &asked, false).await,
                        Err(e) => {
                            why = Some(e.to_string());
                            break;
                        }
                    };
                    match tried {
                        Ok(None) if !me.turns().is_empty() => continue,
                        Ok(_) => {}
                        Err(e) => tracing::debug!("An older session was not named: {e}"),
                    }
                    // Too little was said in it, or the model gave nothing: it is not asked about again by this.
                    let _ = me.sessions.mark_named(&session.id);
                    break;
                }
                if why.is_some() {
                    break;
                }
                me.naming_older.lock().unwrap_or_else(|e| e.into_inner()).done = i as u32 + 1;
                me.events.tell("sessions.naming", None, json!({ "running": true, "done": i + 1, "of": todo.len() }));
            }
            me.naming_older.lock().unwrap_or_else(|e| e.into_inner()).running = false;
            me.events.tell("sessions.naming", None, json!({ "running": false, "problem": why }));
        });
        Ok(true)
    }

    /// Stops naming the older sessions after the one in hand. Those named stay named.
    pub fn stop_naming_older(&self) {
        self.naming_older.lock().unwrap_or_else(|e| e.into_inner()).running = false;
        self.stop_naming();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_models_title_is_tidied() {
        assert_eq!(tidy("\"winter sea poem.\"").as_deref(), Some("Winter sea poem"));
        assert_eq!(tidy("BOILER BREAKDOWN").as_deref(), Some("Boiler breakdown"));
        assert_eq!(tidy("HTML").as_deref(), Some("HTML"));
        assert_eq!(tidy("Canon R6 II vs Sony A7 IV for weddings: R6 II is faster and better in low").as_deref(), Some("Canon R6 II vs Sony A7 IV for weddings"));
        assert!(tidy(&"long ".repeat(18)).unwrap().ends_with('…'));
        assert_eq!(tidy(" \"\" "), None);
        assert_eq!(tidy("…"), None);
    }

    #[test]
    fn a_models_tags_are_written_as_the_ones_in_use() {
        let used = [("recipes".to_string(), 4), ("web server".to_string(), 1)];
        let given = |t: &[&str]| t.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(tags_of(&given(&["Recipe", "web-server", "recipes"]), &used), ["recipes", "web server"]);
        assert_eq!(tags_of(&given(&["travel", "Travel", "a b c d", "#Lisbon"]), &[]), ["travel", "lisbon"]);
    }
}
