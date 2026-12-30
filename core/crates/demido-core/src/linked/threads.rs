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

use super::sends::Sending;
use super::{Line, Linked};
use crate::{Error, Result};

/// A comment the person writes under a channel's post.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct Comment {
    pub text: String,
    /// The formatting of its words, and whom they name (`Outgoing.entities`).
    #[serde(default)]
    pub entities: Vec<super::more::Mark>,
    /// The comment it answers, by its id; none answers the post.
    #[serde(default)]
    pub quote: Option<String>,
    /// The window's own id for this comment, the same when it is sent again: it then arrives once.
    #[serde(default)]
    pub key: Option<String>,
}

impl Linked {
    fn telegram_only(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "telegram" => Ok(()),
            _ => Err(Error::Invalid("Topics and comments are Telegram's.".into())),
        }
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
        self.read_lines(id, chat, Some(topic), fresh).await
    }

    /// A topic's older messages: the kept ones before a time; where some are missing, or none are left, Telegram is
    /// asked first.
    pub async fn topic_older(&self, id: &str, chat: &str, topic: &str, before: i64) -> Result<Vec<Line>> {
        self.telegram_only(id)?;
        self.read_older(id, chat, Some(topic), before).await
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
        let lines = Self::lines_of(&answer);
        for line in &lines {
            self.keep_alone(id, line)?;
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
        let what = json!({ "do": "comment", "chat": chat, "id": post, "text": text, "quote": quote, "entities": super::more::marks_of(&comment.text, &comment.entities) });
        // It goes to the channel's discussion group, whose id Telegram says: the post is what it is known by here.
        let draft = Line { chat: format!("{chat}/{post}"), text: text.into(), mine: true, at: crate::now_ms(), ..Line::default() };
        let account = id.to_string();
        let sending = Sending::new(&draft.chat.clone(), comment.key.clone(), Duration::from_secs(60), what, move |me, _, answer| {
            let line = super::whatsapp::line_from(&answer["line"]);
            me.keep_alone(&account, &line)?;
            Ok((line.chat, line.id))
        })
        .draft(draft);
        let (group, msg) = self.send_once(id, sending).await?;
        let line = self.one(id, &group, &msg)?;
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
