//! Telegram's Bot API, the part a bot of Demido's needs: `getMe`, `getUpdates` with long polling, and
//! `sendMessage` (https://core.telegram.org/bots/api, read 2026-11-24). The token is in the address Telegram
//! asks for, so no error here ever carries the address.

use std::time::Duration;

use serde_json::{Value, json};

use super::Incoming;
use crate::{Error, Result};

pub const API: &str = "https://api.telegram.org";
/// How long one `getUpdates` waits on Telegram's side for something to come.
const WAIT_S: u64 = 50;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    /// `<api>/bot<token>`: never shown.
    base: String,
}

fn said(e: reqwest::Error) -> Error {
    Error::Net(format!("Telegram could not be reached ({}).", e.without_url()))
}

impl Client {
    pub fn new(api: &str, token: &str) -> Self {
        let http = reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(WAIT_S + 20)).build().expect("a client can be made");
        Self { http, base: format!("{}/bot{token}", api.trim_end_matches('/')) }
    }

    async fn call(&self, method: &str, body: Value) -> Result<Value> {
        let got: Value = self.http.post(format!("{}/{method}", self.base)).json(&body).send().await.map_err(said)?.json().await.map_err(said)?;
        self.answer(got)
    }

    fn answer(&self, got: Value) -> Result<Value> {
        if got["ok"] == true {
            return Ok(got["result"].clone());
        }
        let code = got["error_code"].as_i64().unwrap_or(0);
        Err(match code {
            // It says how long to wait, and is not asked again before.
            429 => Error::too_fast("Telegram", Duration::from_secs(got.pointer("/parameters/retry_after").and_then(Value::as_u64).unwrap_or(5))),
            401 | 404 => Error::Invalid("Telegram says this is not a bot's token (401). Copy it again from @BotFather.".into()),
            409 => Error::Net("Another program is reading this bot's messages now, and Telegram gives them to one at a time (409). Close it, or give Demido a bot of its own.".into()),
            _ => Error::Net(format!("Telegram said no ({code}): {}", got["description"].as_str().unwrap_or("no reason given"))),
        })
    }

    /// The bot's own name, `@…`: which also proves the token is a bot's.
    pub async fn me(&self) -> Result<String> {
        let me = self.call("getMe", json!({})).await?;
        Ok(format!("@{}", me["username"].as_str().unwrap_or("bot")))
    }

    /// What came from the update `offset` on, waiting up to 50 s for one: each update's number, and its message when it
    /// is one somebody wrote. Telegram forgets the earlier ones then.
    pub async fn updates(&self, offset: i64) -> Result<Vec<(i64, Option<Incoming>)>> {
        let updates = self.call("getUpdates", json!({ "offset": offset, "timeout": WAIT_S, "allowed_updates": ["message"] })).await?;
        let mut out = Vec::new();
        for u in updates.as_array().into_iter().flatten() {
            let number = u["update_id"].as_i64().unwrap_or(0);
            let m = &u["message"];
            // A picture's words are its caption; what has neither is one only when it brings something.
            let carries = ["photo", "video", "video_note", "animation", "voice", "audio", "document", "sticker", "location", "venue", "contact", "poll", "dice"].iter().any(|k| !m[*k].is_null());
            let words = m["text"].as_str().or(m["caption"].as_str()).or(carries.then_some(""));
            let (Some(text), Some(chat), Some(from)) = (words, m.pointer("/chat/id").and_then(Value::as_i64), m.pointer("/from/id").and_then(Value::as_i64)) else {
                out.push((number, None));
                continue;
            };
            let name = m
                .pointer("/from/username")
                .and_then(Value::as_str)
                .map(|u| format!("@{u}"))
                .or_else(|| m.pointer("/from/first_name").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| from.to_string());
            let private = m.pointer("/chat/type").and_then(Value::as_str) == Some("private");
            out.push((number, Some(Incoming { number: 0, chat: chat.to_string(), from: from.to_string(), from_name: name, text: text.to_string(), carries, private })));
        }
        Ok(out)
    }

    /// Sends a message. Telegram has no way to say that a message is one sent before, so an error is `Unsure` when it
    /// may have arrived (then it must not be sent again), and any other when it did not.
    pub async fn send(&self, chat: &str, text: &str) -> Result<()> {
        let unsure = |e: String| Error::Unsure(format!("The connection to Telegram broke while the message was being sent ({e}), so it is not known whether it arrived."));
        let got = match self.http.post(format!("{}/sendMessage", self.base)).timeout(Duration::from_secs(30)).json(&json!({ "chat_id": chat, "text": text })).send().await {
            Ok(got) => got,
            Err(e) if e.is_connect() || e.is_builder() => return Err(said(e)),
            Err(e) => return Err(unsure(e.without_url().to_string())),
        };
        if got.status().is_server_error() {
            return Err(unsure(format!("it answered {}", got.status())));
        }
        let got: Value = got.json().await.map_err(|e| unsure(e.without_url().to_string()))?;
        match got["error_code"].as_i64() {
            // It was reached and said no for good: the chat is gone, or the person stopped the bot.
            Some(code @ (400 | 403)) => Err(Error::Invalid(format!("Telegram did not take the message ({code}): {}", got["description"].as_str().unwrap_or("no reason given")))),
            _ => self.answer(got).map(|_| ()),
        }
    }
}
