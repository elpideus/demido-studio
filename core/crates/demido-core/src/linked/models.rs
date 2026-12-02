//! The person's chats for a model (DECISIONS G28): a model lists them (unread first), reads one, searches them,
//! and writes, replies, reacts and marks read in the person's name, as the person would in the window. What other
//! people wrote is text from outside (it can never give a model orders); writing, reacting and marking read go
//! to the people in the chat, so they ask the person at Cautious and Balanced (permissions, `Reach::Sends`).
//!
//! A chat is named as the person would: `Mary`, `whatsapp:Mary`, or its id; a message by the id each line shows.

use serde_json::Value;

use super::{Account, Chat, Line, Linked};
use crate::{Error, Result};

/// How many chats a list gives a model, and how many messages a read.
const LISTED: usize = 40;
const READ: usize = 40;

fn service_name(s: &str) -> &'static str {
    match s {
        "whatsapp" => "WhatsApp",
        "telegram" => "Telegram",
        _ => "Discord",
    }
}

/// A time as the person reads one, in their own time zone.
fn when(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%a %-d %b %H:%M").to_string()).unwrap_or_default()
}

/// What a message carries, in words.
fn carried(media: &Value) -> String {
    let kind = media["kind"].as_str().unwrap_or("file");
    let seconds = media["seconds"].as_u64().map(|s| format!(", {}:{:02}", s / 60, s % 60)).unwrap_or_default();
    match kind {
        "image" => "[a photo]".into(),
        "video" | "gif" => format!("[a video{seconds}]"),
        "voice" => format!("[a voice message{seconds}]"),
        "audio" => format!("[audio{seconds}]"),
        "document" => format!("[a document: {}]", media["name"].as_str().unwrap_or("file")),
        "sticker" => "[a sticker]".into(),
        "location" => format!("[a place: {}]", media["name"].as_str().or(media["address"].as_str()).unwrap_or("")),
        "contact" => format!("[a contact: {}]", media["name"].as_str().unwrap_or("")),
        other => format!("[{other}]"),
    }
}

fn line_for_model(l: &Line, chat: &Chat) -> String {
    let who = if l.mine {
        "you".to_string()
    } else if l.from_name.trim().is_empty() || super::is_placeholder(&l.from_name, &l.from_id) {
        chat.name.clone()
    } else {
        l.from_name.clone()
    };
    let mut said = if l.deleted { "(deleted)".to_string() } else { l.text.replace('\n', " ") };
    if let Some(m) = &l.media {
        said = format!("{} {said}", carried(m)).trim().to_string();
    }
    let reply = l.quote.as_ref().and_then(|q| q["id"].as_str()).map(|q| format!(" (answering {q})")).unwrap_or_default();
    let reactions: Vec<&str> = l.reactions.iter().filter_map(|r| r["emoji"].as_str()).collect();
    let reacted = if reactions.is_empty() { String::new() } else { format!(" [reactions: {}]", reactions.join(" ")) };
    let state = if l.mine { l.state.as_deref().map(|s| format!(" ({s})")).unwrap_or_default() } else { String::new() };
    format!("[{}] {} · {who}{reply}: {said}{reacted}{state}", l.id, when(l.at))
}

impl Linked {
    /// The accounts a model may use: those linked and connected or kept.
    fn usable(&self) -> Result<Vec<Account>> {
        Ok(self.all()?.into_iter().filter(|a| a.state == "linked").collect())
    }

    /// Whether a model has any chats to use.
    pub fn any_for_models(&self) -> bool {
        self.usable().is_ok_and(|a| !a.is_empty())
    }

    /// A chat, as a model named it.
    pub fn find_chat(&self, said: &str) -> Result<(Account, Chat)> {
        let said = said.trim();
        let (service, name) = match said.split_once(':') {
            Some((s, n)) if ["whatsapp", "telegram", "discord"].contains(&s.trim().to_lowercase().as_str()) => (Some(s.trim().to_lowercase()), n.trim()),
            _ => (None, said),
        };
        let mut found: Vec<(Account, Chat)> = Vec::new();
        for account in self.usable()? {
            if service.as_deref().is_some_and(|s| s != account.service) {
                continue;
            }
            for chat in self.chats(&account.id)? {
                if chat.id == name || chat.name.eq_ignore_ascii_case(name) {
                    found.push((account.clone(), chat));
                }
            }
        }
        if found.is_empty() {
            // A part of a name, where only one chat has it.
            for account in self.usable()? {
                if service.as_deref().is_some_and(|s| s != account.service) {
                    continue;
                }
                for chat in self.chats(&account.id)? {
                    if chat.name.to_lowercase().contains(&name.to_lowercase()) {
                        found.push((account.clone(), chat));
                    }
                }
            }
        }
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(Error::NotFound(format!("No chat is called \"{said}\". list_chats shows them."))),
            n => Err(Error::Invalid(format!(
                "{n} chats are called \"{said}\": {}. Say which, as service:name or by its id.",
                found.iter().take(8).map(|(a, c)| format!("{}:{} (id {})", a.service, c.name, c.id)).collect::<Vec<_>>().join(", ")
            ))),
        }
    }

    /// The chats, for a model: those with unread messages first, then the newest.
    pub fn listed_for_model(&self) -> Result<String> {
        let accounts = self.usable()?;
        if accounts.is_empty() {
            return Err(Error::Invalid("The person has linked no chat account (WhatsApp, Telegram or Discord) in Demido.".into()));
        }
        let mut all: Vec<(Account, Chat)> = Vec::new();
        for a in &accounts {
            all.extend(self.chats(&a.id)?.into_iter().filter(|c| !c.archived).map(|c| (a.clone(), c)));
        }
        all.sort_by_key(|(_, c)| (c.unread == 0, std::cmp::Reverse(c.last_at.unwrap_or(0))));
        let unread: i64 = all.iter().map(|(_, c)| c.unread).sum();
        let mut out = format!("{} chats, {unread} unread messages. Each: service:name, unread, when, the newest.\n", all.len());
        for (a, c) in all.iter().take(LISTED) {
            let new = if c.unread > 0 { format!(" — {} unread", c.unread) } else { String::new() };
            let kind = if c.kind == "group" {
                " (group)"
            } else if c.kind == "channel" {
                " (channel)"
            } else {
                ""
            };
            out.push_str(&format!("{}:{}{kind}{new} — {} — {}\n", a.service, c.name, c.last_at.map(when).unwrap_or_default(), c.last_text.replace('\n', " ")));
        }
        Ok(out)
    }

    /// One chat's newest messages, for a model, each with the id that answers or reacts to it.
    pub async fn read_for_model(&self, said: &str) -> Result<String> {
        let (account, chat) = self.find_chat(said)?;
        let mut lines = self.kept(&account.id, &chat.id, None)?;
        if lines.len() < 10
            && let Ok(fresh) = self.lines(&account.id, &chat.id, true).await
        {
            lines = fresh;
        }
        let start = lines.len().saturating_sub(READ);
        let mut out = format!(
            "{}:{} ({}{}), the newest {} messages, oldest first. Lines are [id] when · who: what.\n",
            account.service,
            chat.name,
            service_name(&account.service),
            if chat.kind == "group" { ", a group" } else { "" },
            lines.len() - start
        );
        for l in &lines[start..] {
            out.push_str(&line_for_model(l, &chat));
            out.push('\n');
        }
        if chat.unread > 0 {
            out.push_str(&format!("{} of them are unread; reading them here does not mark them read (mark_chat_read does).\n", chat.unread));
        }
        Ok(out)
    }

    /// The kept messages that hold some words, in every chat, for a model.
    pub fn search_for_model(&self, words: &str) -> Result<String> {
        let mut out = String::new();
        let mut n = 0;
        for a in self.usable()? {
            let chats = self.chats(&a.id)?;
            for l in self.search(&a.id, words)?.into_iter().take(30) {
                let chat = chats.iter().find(|c| c.id == l.chat).cloned().unwrap_or_else(|| Chat { name: l.chat.clone(), ..Chat::default() });
                out.push_str(&format!("{}:{} {}\n", a.service, chat.name, line_for_model(&l, &chat)));
                n += 1;
            }
        }
        Ok(if n == 0 { format!("No message holds \"{words}\".") } else { format!("{n} messages hold \"{words}\", newest first:\n{out}") })
    }

    /// Writes in a chat in the person's name, perhaps in answer to one message.
    pub async fn send_for_model(&self, said: &str, text: &str, reply_to: Option<&str>) -> Result<String> {
        let (account, chat) = self.find_chat(said)?;
        let reply = reply_to.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
        let line = self.send_full(&account.id, &chat.id, super::more::Outgoing { text: text.into(), quote: reply.clone(), ..super::more::Outgoing::default() }).await?;
        Ok(format!("Sent to {}:{} as the person{}: \"{}\" (id {}).", account.service, chat.name, reply.map(|r| format!(", answering {r}")).unwrap_or_default(), line.text, line.id))
    }

    /// Reacts to a message in the person's name (an empty emoji takes it away).
    pub async fn react_for_model(&self, said: &str, msg: &str, emoji: &str) -> Result<String> {
        let (account, chat) = self.find_chat(said)?;
        self.react(&account.id, &chat.id, msg.trim(), emoji.trim()).await?;
        Ok(if emoji.trim().is_empty() { format!("The person's reaction to {msg} in {} is taken away.", chat.name) } else { format!("Reacted {emoji} to {msg} in {}:{}.", account.service, chat.name) })
    }

    /// Marks a chat read, at the service: the people in it see it was read.
    pub async fn mark_read_for_model(&self, said: &str) -> Result<String> {
        let (account, chat) = self.find_chat(said)?;
        // The person's own switch for read receipts is kept: with it off, only Demido's count is cleared.
        self.read(&account.id, &chat.id).await?;
        Ok(if account.send_read {
            format!("{}:{} is marked read; the people in it can see that.", account.service, chat.name)
        } else {
            format!("{}:{} is marked read in Demido. Read receipts are off for this account, so nobody is told.", account.service, chat.name)
        })
    }
}
