//! Telegram's threads (DECISIONS G39): a forum group's topics, each with its own history, unread count and
//! reading; and the comments under a channel's post, which live in the channel's discussion group.
//!
//! A forum's messages are kept as the group's, each saying its topic (`extra.topic`; none is the General topic),
//! so the group reads as one chat as well as topic by topic. A post's comments are kept as the discussion group's
//! messages (so their files open), and asked of Telegram each time the comments are opened.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::{LINE_COLUMNS, Line, Linked, line_row};
use crate::{Error, Result};

/// A comment the person writes under a channel's post.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct Comment {
    pub text: String,
    /// The comment it answers, by its id; none answers the post.
    #[serde(default)]
    pub quote: Option<String>,
}

impl Linked {
    fn telegram_only(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "telegram" => Ok(()),
            _ => Err(Error::Invalid("Topics and comments are Telegram's.".into())),
        }
    }

    /// The kept messages of a forum's topic before a time, the oldest first (200 at most).
    fn kept_in_topic(&self, id: &str, chat: &str, topic: &str, before: Option<i64>) -> Result<Vec<Line>> {
        self.db.with(|c| {
            c.prepare(&format!(
                "SELECT {LINE_COLUMNS} FROM (SELECT * FROM linked_messages WHERE account = ?1 AND chat = ?2 AND at < ?3
                   AND COALESCE(json_extract(extra, '$.topic'), '1') = ?4 ORDER BY at DESC LIMIT 200) ORDER BY at"
            ))?
            .query_map(rusqlite::params![id, chat, before.unwrap_or(i64::MAX), topic], line_row)?
            .collect()
        })
    }

    /// A forum group's topics, as Telegram lists them now: each one's id, title, colour, unread count, and whether
    /// it is closed, pinned or hidden.
    pub async fn topics(&self, id: &str, chat: &str) -> Result<Value> {
        self.telegram_only(id)?;
        let answer = self.ask(id, json!({ "do": "topics", "chat": chat }), Duration::from_secs(30)).await?;
        Ok(answer["topics"].clone())
    }

    /// A topic's messages, the oldest first: what was kept, or with `fresh` its newest from Telegram too.
    pub async fn topic_lines(&self, id: &str, chat: &str, topic: &str, fresh: bool) -> Result<Vec<Line>> {
        self.telegram_only(id)?;
        if fresh {
            self.ask_topic(id, chat, topic, None).await?;
        }
        self.kept_in_topic(id, chat, topic, None)
    }

    /// A topic's older messages: the kept ones before a time; when none are left, 50 more from Telegram.
    pub async fn topic_older(&self, id: &str, chat: &str, topic: &str, before: i64) -> Result<Vec<Line>> {
        self.telegram_only(id)?;
        let kept = self.kept_in_topic(id, chat, topic, Some(before))?;
        if !kept.is_empty() {
            return Ok(kept);
        }
        let Some(oldest) = self.kept_in_topic(id, chat, topic, None)?.into_iter().next() else { return Ok(kept) };
        self.ask_topic(id, chat, topic, Some(&oldest.id)).await?;
        self.kept_in_topic(id, chat, topic, Some(before))
    }

    async fn ask_topic(&self, id: &str, chat: &str, topic: &str, before: Option<&str>) -> Result<()> {
        let answer = self.ask(id, json!({ "do": "older", "chat": chat, "topic": topic, "id": before }), Duration::from_secs(60)).await?;
        for l in answer["lines"].as_array().into_iter().flatten() {
            let mut line = super::whatsapp::line_from(l);
            // Asked as a topic's, it is that topic's, whatever it says of itself.
            if topic != "1" && line.extra.as_ref().is_none_or(|e| e["topic"].is_null()) {
                line.extra.get_or_insert_with(|| json!({}))["topic"] = json!(topic);
            }
            self.keep_line(id, &line)?;
        }
        Ok(())
    }

    /// The person opened a forum's topic: Telegram is told it is read up to its newest, on the person's other
    /// devices too, as Telegram's apps read one topic at a time.
    pub async fn read_topic(&self, id: &str, chat: &str, topic: &str) -> Result<()> {
        self.telegram_only(id)?;
        let account = self.get(id)?;
        if !account.send_read {
            return Ok(());
        }
        let Some(newest) = self.kept_in_topic(id, chat, topic, None)?.into_iter().rev().find(|l| !l.mine) else { return Ok(()) };
        self.ask(id, json!({ "do": "read", "chat": chat, "topic": topic, "id": newest.id }), Duration::from_secs(30)).await.map(|_| ())
    }

    /// A channel post's comments, the oldest first: the newest 50, or the 50 before a comment. They are kept as the
    /// discussion group's messages, so that what they carry opens.
    pub async fn comments(&self, id: &str, chat: &str, post: &str, before: Option<&str>) -> Result<Vec<Line>> {
        self.telegram_only(id)?;
        let answer = self.ask(id, json!({ "do": "comments", "chat": chat, "id": post, "before": before }), Duration::from_secs(60)).await?;
        let lines: Vec<Line> = answer["lines"].as_array().into_iter().flatten().map(super::whatsapp::line_from).collect();
        for line in &lines {
            self.keep_line(id, line)?;
        }
        Ok(lines)
    }

    /// A comment under a channel's post, as the person: to the post, or in answer to another comment.
    pub async fn comment(&self, id: &str, chat: &str, post: &str, comment: Comment) -> Result<Line> {
        self.telegram_only(id)?;
        let text = comment.text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        if text.chars().count() > 4096 {
            return Err(Error::Invalid("A comment there is 4096 characters at most.".into()));
        }
        let quote = comment.quote.as_ref().map(|q| json!({ "id": q }));
        let answer = self.ask(id, json!({ "do": "comment", "chat": chat, "id": post, "text": text, "quote": quote }), Duration::from_secs(60)).await?;
        let line = super::whatsapp::line_from(&answer["line"]);
        self.keep_line(id, &line)?;
        // The post's count, one more, until Telegram says it again.
        if let Ok(p) = self.one(id, chat, post)
            && let Some(n) = p.extra.as_ref().and_then(|e| e["comments"]["count"].as_i64())
        {
            let mut comments = p.extra.as_ref().map(|e| e["comments"].clone()).unwrap_or_default();
            comments["count"] = json!(n + 1);
            self.heard(id, super::Heard::Changed { chat: chat.into(), id: post.into(), media: None, extra: Some(json!({ "comments": comments })) })?;
        }
        self.events.append("linked.sent", Some(id), json!({ "chat": chat, "characters": text.chars().count(), "comment": true }))?;
        Ok(line)
    }
}
