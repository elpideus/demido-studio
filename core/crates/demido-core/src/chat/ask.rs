//! One ask panel everywhere (IDEAS 66, DECISIONS I26): a question about the thing in front of the person (a chat, a
//! mail, a file, a page, a chart), asked in a session of its own that the window shows beside the thing.
//!
//! The thing is never put in the person's own words, where what it says could pass for theirs. Nor is what it is called:
//! a mail's subject, a page's title and a group's name are written by anyone. So the thing is kept with the session as
//! something shown (`Sessions::show`), the person's message says only its number, and what it is called comes with what
//! it says, as someone else's words: with `read_mail` for a mail, and with `read_shown` for the rest.

use std::sync::Arc;

use serde_json::json;

use super::Chat;
use crate::sessions::Session;
use crate::{Error, Result};

/// The most of a thing's text that is kept with the session: as much as a page's (`web`).
const MOST_SHOWN: usize = 400_000;

/// A thing shown with a question.
pub struct Thing {
    /// `file`, `page`, `chart` or `server`: what an MCP server gave.
    pub kind: &'static str,
    pub title: String,
    /// Where it is: a file's path, a page's address, a chart's symbol and interval.
    pub address: Option<String>,
    pub text: String,
}

impl Chat {
    fn asked(question: &str) -> Result<&str> {
        let question = question.trim();
        if question.is_empty() {
            return Err(Error::Invalid("Say what you want to know about it.".into()));
        }
        Ok(question)
    }

    /// A question about a file, a page or a chart: a session of its own, the thing shown to its model, and the
    /// question, which says how to read it.
    pub async fn ask_about_shown(self: &Arc<Self>, thing: Thing, question: &str, model: Option<&str>) -> Result<Session> {
        let question = Self::asked(question)?;
        if model.and_then(crate::providers::split).is_some_and(|(d, _)| d.program) {
            return Err(Error::Invalid("Claude Code and OpenCode work with their own tools: choose a model on this computer or at a provider for this.".into()));
        }
        if thing.text.trim().is_empty() {
            return Err(Error::Invalid(format!("{} has no text to show a model.", thing.title)));
        }
        let mut text = thing.text;
        if let Some((at, _)) = text.char_indices().nth(MOST_SHOWN) {
            text.truncate(at);
        }
        let short: String = thing.title.chars().take(60).collect();
        let session = self.start(Some(&format!("About: {short}")), model).await?;
        let n = self.sessions.show(&session.id, thing.kind, &thing.title, thing.address.as_deref(), &text)?;
        // What it is called is not said here: a title is as much someone else's words as the rest.
        let what = match thing.kind {
            "file" => "a file of mine",
            "page" => "the page I have open in Demido's browser",
            "chart" => "the chart I have open in Markets",
            _ => "something I am looking at",
        };
        let said = format!("{question}\n\n(This is about {what}. It is shown to you as number {n}: read it with read_shown({n}).)");
        self.say_watched(&session.id, &said, false, true, &[])?;
        self.events.append("ask.asked", Some(&session.id), json!({ "kind": thing.kind, "title": thing.title, "characters": text.chars().count() }))?;
        self.sessions.get(&session.id)
    }

    /// A question about one of the person's chats (G28), by its service and its id or name there (`whatsapp:Ana`), and by
    /// its account too (`telegram/<account>:-77`), as one group can be in two of them. Its model reads it as it is when it
    /// reads it.
    pub async fn ask_about_chat(self: &Arc<Self>, named: &str, title: &str, question: &str, model: Option<&str>) -> Result<Session> {
        let question = Self::asked(question)?;
        if !self.settings.value::<bool>("linked.models").unwrap_or(true) {
            return Err(Error::Invalid("Models may not read your chats: turn on \"Let models read your chats\" in Settings first.".into()));
        }
        if model.and_then(crate::providers::split).is_some_and(|(d, _)| d.program) {
            return Err(Error::Invalid("Claude Code and OpenCode have no tools for chats: choose a model on this computer or at a provider for this.".into()));
        }
        let linked = self.linked().ok_or_else(|| Error::Invalid("There are no linked chats that models may read.".into()))?;
        let (account, chat) = linked.find_chat(named).map_err(|e| match e {
            Error::NotFound(_) => Error::NotFound(format!("The chat \"{title}\" is not among those that models may read.")),
            other => other,
        })?;
        let short: String = title.chars().take(60).collect();
        let session = self.start(Some(&format!("About: {short}")), model).await?;
        let n = self.sessions.show(&session.id, "chat", title, Some(&format!("{}/{}:{}", account.service, account.id, chat.id)), "")?;
        self.say_watched(&session.id, &format!("{question}\n\n(This is about one of my chats. It is shown to you as number {n}: read it with read_shown({n}).)"), false, true, &[])?;
        self.events.append("ask.asked", Some(&session.id), json!({ "kind": "chat" }))?;
        self.sessions.get(&session.id)
    }
}
