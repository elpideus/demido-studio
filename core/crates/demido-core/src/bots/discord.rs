//! Discord's API, the part a bot of Demido's needs (https://discord.com/developers/docs, read 2026-11-24): its
//! own name (`GET /users/@me`), where its Gateway is (`GET /gateway/bot`), sending (`POST
//! /channels/{id}/messages`), and the Gateway, a WebSocket that tells it of messages: Hello, then a heartbeat
//! at the interval it gives, Identify, and `MESSAGE_CREATE`. Only direct messages are asked for (the
//! `DIRECT_MESSAGES` intent): that is where the owner talks to it, and it needs no privileged intent.
//!
//! [`Gateway`] is the Gateway for both the bots and the person's own account (`linked::discord`): it notices a
//! connection that went silent (a heartbeat Discord did not answer), and where one broke it goes on (Resume), so
//! that Discord tells again what was missed meanwhile.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_rustls::rustls;
use tokio_tungstenite::tungstenite::Message;

use super::{Came, Incoming};
use crate::{Error, Result};

pub const API: &str = "https://discord.com/api/v10";
/// Direct messages only (1 << 12).
const INTENTS: u64 = 1 << 12;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    token: String,
}

fn said(e: reqwest::Error) -> Error {
    Error::Net(format!("Discord could not be reached ({}).", e.without_url()))
}

impl Client {
    pub fn new(api: &str, token: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(format!("DiscordBot (https://github.com/elpideus/demido-studio, {})", crate::VERSION))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("a client can be made");
        Self { http, base: api.trim_end_matches('/').to_string(), token: token.into() }
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let got = match patiently(self.http.get(format!("{}{path}", self.base)).header("authorization", format!("Bot {}", self.token))).await.map_err(said)? {
            Went::Answered(got) => got,
            Went::TooFast(wait) => return Err(Error::too_fast("Discord", wait)),
        };
        if got.status() == 401 {
            return Err(Error::Invalid("Discord says this is not a bot's token (401). Copy it again from the Developer Portal, under Bot.".into()));
        }
        let status = got.status();
        let body: Value = got.json().await.map_err(said)?;
        if !status.is_success() {
            return Err(Error::Net(format!("Discord said no ({status}): {}", body["message"].as_str().unwrap_or("no reason given"))));
        }
        Ok(body)
    }

    /// The bot's own name: which also proves the token is a bot's.
    pub async fn me(&self) -> Result<String> {
        let me = self.get("/users/@me").await?;
        if me["bot"] != true {
            return Err(Error::Invalid("That token is a person's, not a bot's. Demido never acts as a Discord account (Discord forbids it): make a bot in the Developer Portal.".into()));
        }
        Ok(me["username"].as_str().unwrap_or("bot").to_string())
    }

    /// Where the Gateway is, with the version and the encoding Demido speaks.
    pub async fn gateway(&self) -> Result<String> {
        let at = self.get("/gateway/bot").await?;
        Ok(format!("{}/?v=10&encoding=json", at["url"].as_str().unwrap_or("wss://gateway.discord.gg").trim_end_matches('/')))
    }

    /// What people wrote in a channel after a message, the oldest first: a few hundred at most.
    pub async fn since(&self, channel: &str, mut after: i64) -> Result<Vec<Incoming>> {
        let mut out = Vec::new();
        for _ in 0..5 {
            let page = self.get(&format!("/channels/{channel}/messages?limit=100&after={after}")).await?;
            let page = page.as_array().map(Vec::as_slice).unwrap_or_default();
            let mut lines: Vec<(i64, Option<Incoming>)> = page.iter().map(|m| (number(m), incoming(m))).collect();
            lines.sort_by_key(|(n, _)| *n);
            after = lines.last().map_or(after, |(n, _)| *n);
            out.extend(lines.into_iter().filter_map(|(_, m)| m));
            if page.len() < 100 {
                break;
            }
        }
        Ok(out)
    }

    /// Sends a message. `nonce`: its own id, the same when it is sent again, for which Discord keeps one message and
    /// not two. An error is `Unsure` when the message may have arrived, and any other when it did not.
    pub async fn send(&self, channel: &str, text: &str, nonce: &str) -> Result<()> {
        let request = self
            .http
            .post(format!("{}/channels/{channel}/messages", self.base))
            .header("authorization", format!("Bot {}", self.token))
            .json(&json!({ "content": text, "allowed_mentions": { "parse": [] }, "nonce": nonce, "enforce_nonce": true }));
        send_once(request).await.map(|_| ())
    }
}

/// How long is waited, in all, for what Discord says was too fast. A longer wait is the asker's to know of.
const PATIENCE: Duration = Duration::from_secs(60);

/// What Discord answered, or for how long it is not to be asked (429: nothing was done).
pub(crate) enum Went {
    Answered(reqwest::Response),
    TooFast(Duration),
}

/// Asks Discord, waiting exactly as long as it says when that was too fast, a few times and a minute at most; it is
/// never asked again before the time it gives.
pub(crate) async fn patiently(mut request: reqwest::RequestBuilder) -> std::result::Result<Went, reqwest::Error> {
    let (mut left, mut turn) = (PATIENCE, 0);
    loop {
        turn += 1;
        // A file being sent cannot be sent twice from here.
        let again = request.try_clone().filter(|_| turn < 4);
        let got = request.send().await?;
        if got.status() != 429 {
            return Ok(Went::Answered(got));
        }
        let header = got.headers().get("retry-after").and_then(|h| h.to_str().ok()).and_then(|h| h.parse::<f64>().ok());
        let said: Value = got.json().await.unwrap_or(Value::Null);
        let wait = said["retry_after"].as_f64().or(header).filter(|w| w.is_finite()).unwrap_or(2.0);
        let wait = Duration::from_secs_f64(wait.clamp(0.1, 7.0 * 86_400.0));
        match again {
            Some(again) if wait <= left => {
                tokio::time::sleep(wait).await;
                left -= wait;
                request = again;
            }
            _ => return Ok(Went::TooFast(wait)),
        }
    }
}

/// Sends a message (with its nonce in it), and answers Discord's copy of it. A connection that breaks before the
/// answer leaves it unknown whether the message arrived: it is sent again with the same nonce, for which Discord
/// answers the message it has; only when that does not go either is it `Unsure`.
pub(crate) async fn send_once(request: reqwest::RequestBuilder) -> Result<Value> {
    let mut unsure = false;
    let mut request = request;
    for turn in 0..3u32 {
        let again = request.try_clone();
        let went = patiently(request).await;
        let problem = match went {
            // Not at this try; an earlier one may have arrived all the same.
            Ok(Went::TooFast(_)) if unsure => return Err(unsure_words("then it said this was too fast (429)")),
            Ok(Went::TooFast(wait)) => return Err(Error::too_fast("Discord", wait)),
            Ok(Went::Answered(got)) if got.status().is_success() => match got.json::<Value>().await {
                Ok(message) if message["id"].is_string() => return Ok(message),
                _ => "its answer did not come whole".to_string(),
            },
            Ok(Went::Answered(got)) if got.status().is_server_error() => format!("it answered {}", got.status()),
            Ok(Went::Answered(got)) => {
                let status = got.status();
                let body: Value = got.json().await.unwrap_or(Value::Null);
                return Err(match status.as_u16() {
                    // An earlier try may have arrived all the same.
                    _ if unsure => unsure_words(&format!("then it said no ({status})")),
                    401 => Error::Invalid("Discord says this token is not valid any more (401), so the message was not sent.".into()),
                    _ => Error::Net(format!("Discord did not take the message ({status}): {}", body["message"].as_str().unwrap_or("no reason given"))),
                });
            }
            // Never reached: it was not sent, unless an earlier try was.
            Err(e) if (e.is_connect() || e.is_builder()) && !unsure => return Err(Error::Net(format!("Discord could not be reached, so the message was not sent ({}).", e.without_url()))),
            Err(e) => e.without_url().to_string(),
        };
        unsure = true;
        match again {
            Some(again) if turn < 2 => {
                tokio::time::sleep(Duration::from_secs(1 << turn)).await;
                request = again;
            }
            _ => return Err(unsure_words(&problem)),
        }
    }
    Err(unsure_words("it did not answer"))
}

fn unsure_words(problem: &str) -> Error {
    Error::Unsure(format!("The connection to Discord broke while the message was being sent ({problem}), so it is not known whether it arrived. Look in the chat before you send it again."))
}

/// The Gateway's WebSocket, over TLS checked against the system's certificates (or in the clear, for a stand-in).
async fn open_gateway(gateway: &str) -> Result<tokio_tungstenite::WebSocketStream<Box<dyn crate::email::Stream>>> {
    let url = url::Url::parse(gateway).map_err(|_| Error::Invalid("Discord's Gateway address is wrong.".into()))?;
    let host = url.host_str().unwrap_or_default().to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let tcp = tokio::net::TcpStream::connect((host.as_str(), port)).await.map_err(|e| Error::Net(format!("Discord's Gateway could not be reached ({e}).")))?;
    let stream: Box<dyn crate::email::Stream> = if url.scheme() == "wss" {
        use rustls_platform_verifier::BuilderVerifierExt;
        let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .and_then(|b| b.with_platform_verifier())
            .map_err(|e| Error::Other(format!("TLS could not be set up ({e})")))?
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.clone()).map_err(|_| Error::Invalid("Discord's Gateway has no proper name.".into()))?;
        Box::new(tokio_rustls::TlsConnector::from(std::sync::Arc::new(config)).connect(name, tcp).await.map_err(|e| Error::Net(format!("Discord's Gateway could not be reached over TLS ({e}).")))?)
    } else {
        Box::new(tcp)
    };
    let (ws, _) = tokio_tungstenite::client_async(gateway, stream).await.map_err(|e| Error::Net(format!("Discord's Gateway refused the connection ({e}).")))?;
    Ok(ws)
}

type Socket = tokio_tungstenite::WebSocketStream<Box<dyn crate::email::Stream>>;

/// What it takes to go on where a connection to the Gateway broke.
#[derive(Clone, Debug, Default)]
pub struct Session {
    id: String,
    /// Where Discord says to go on.
    at: Option<String>,
    last: Value,
}

/// A bot's or an account's last session with the Gateway, kept from one connection to the next.
pub type Kept = Arc<Mutex<Option<Session>>>;

/// How long the Gateway may take to be reached, and to say hello.
const OPENING: Duration = Duration::from_secs(30);

/// A connection to the Gateway: signed in, or gone on with where the last one broke; its heartbeats sent, and their
/// answers looked for.
pub struct Gateway {
    out: SplitSink<Socket, Message>,
    inn: SplitStream<Socket>,
    beat: tokio::time::Interval,
    /// Whether Discord answered the last heartbeat. One it did not answer means the connection is dead, though
    /// nothing closed it.
    answered: bool,
    kept: Kept,
    last: Value,
    /// What else is to be told to Discord (`taking`).
    ops: mpsc::UnboundedReceiver<Value>,
}

fn net(e: impl std::fmt::Display) -> Error {
    Error::Net(format!("Discord's Gateway closed ({e})."))
}

/// What a close means: a refusal, which only the person can do something about, or a connection to make again.
fn closed(code: Option<u16>) -> Error {
    match code {
        Some(4004) => {
            Error::Invalid("Discord says the token is not valid any more: it changes when the password does, or when it is made anew. Remove it here, and add it again with the new one.".into())
        }
        Some(4013 | 4014) => Error::Invalid(format!("Discord does not let this bot hear what it asks for ({}). Look at its Intents in the Developer Portal.", code.unwrap_or_default())),
        Some(4010..=4012) => Error::Invalid(format!("Discord does not take the way Demido connects any more ({}): a newer Demido may.", code.unwrap_or_default())),
        Some(code) => Error::Net(format!("Discord's Gateway closed the connection ({code}).")),
        None => Error::Net("Discord's Gateway closed the connection.".into()),
    }
}

impl Gateway {
    /// Connects: `identify` is what is said to sign in anew; with a session kept, it goes on with that instead.
    pub async fn open(gateway: &str, token: &str, identify: Value, kept: Kept) -> Result<Self> {
        let session = kept.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // Where Discord says to go on, in the version and the encoding Demido speaks; never in the clear when the
        // Gateway itself is not.
        let at = match session.as_ref().and_then(|s| s.at.as_deref()) {
            Some(at) if at.starts_with("wss://") || !gateway.starts_with("wss://") => format!("{}/?v=10&encoding=json", at.trim_end_matches('/')),
            _ => gateway.to_string(),
        };
        let late = || Error::Net("Discord's Gateway did not answer.".into());
        let opened = tokio::time::timeout(OPENING, open_gateway(&at)).await.map_err(|_| late());
        let socket = match opened.and_then(|o| o) {
            Ok(socket) => socket,
            Err(e) => {
                // Where to go on is not there any more: the next try goes by the front door, with the same session.
                if let Some(s) = kept.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    s.at = None;
                }
                return Err(e);
            }
        };
        let (mut out, mut inn) = socket.split();
        // Hello first: how often to beat.
        let hello: Value = match tokio::time::timeout(OPENING, inn.next()).await.map_err(|_| late())? {
            Some(Ok(Message::Text(t))) => serde_json::from_str(&t).unwrap_or(Value::Null),
            Some(Ok(Message::Close(frame))) => return Err(closed(frame.map(|f| f.code.into()))),
            _ => return Err(Error::Net("Discord's Gateway said no hello.".into())),
        };
        let every = Duration::from_millis(hello.pointer("/d/heartbeat_interval").and_then(Value::as_u64).unwrap_or(41_250).max(1));
        let last = session.as_ref().map_or(Value::Null, |s| s.last.clone());
        let first = match &session {
            Some(s) => json!({ "op": 6, "d": { "token": token, "session_id": s.id, "seq": s.last } }),
            None => identify,
        };
        out.send(Message::Text(first.to_string().into())).await.map_err(net)?;
        let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        Ok(Self { out, inn, beat, answered: true, kept, last, ops: mpsc::unbounded_channel().1 })
    }

    /// Tells Discord what comes from there too, in between.
    pub fn taking(self, ops: mpsc::UnboundedReceiver<Value>) -> Self {
        Self { ops, ..self }
    }

    async fn send(&mut self, op: &Value) -> Result<()> {
        self.out.send(Message::Text(op.to_string().into())).await.map_err(net)
    }

    /// The next thing that happened, by its name; `READY` or `RESUMED` first. An error is how the connection ended.
    pub async fn next(&mut self) -> Result<(String, Value)> {
        loop {
            let message = tokio::select! {
                _ = self.beat.tick() => {
                    if !std::mem::replace(&mut self.answered, false) {
                        return Err(Error::Net("Discord's Gateway stopped answering.".into()));
                    }
                    let beat = json!({ "op": 1, "d": self.last });
                    self.send(&beat).await?;
                    continue;
                }
                Some(op) = self.ops.recv() => {
                    self.send(&op).await?;
                    continue;
                }
                got = self.inn.next() => match got {
                    Some(Ok(message)) => message,
                    Some(Err(e)) => return Err(net(e)),
                    None => return Err(closed(None)),
                },
            };
            let text = match message {
                Message::Text(text) => text,
                Message::Close(frame) => {
                    let code = frame.map(|f| u16::from(f.code));
                    // A session Discord no longer knows, or refuses: the next connection signs in anew.
                    if matches!(code, Some(4003 | 4004 | 4007 | 4009..=4014)) {
                        self.forget();
                    }
                    return Err(closed(code));
                }
                _ => continue,
            };
            let mut e: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if !e["s"].is_null() {
                self.last = e["s"].clone();
                if let Some(s) = self.kept.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    s.last = self.last.clone();
                }
            }
            match e["op"].as_u64() {
                Some(0) => {
                    let (name, d) = (e["t"].as_str().unwrap_or_default().to_string(), e["d"].take());
                    if name == "READY" {
                        let session = d["session_id"].as_str().map(|id| Session { id: id.into(), at: d["resume_gateway_url"].as_str().map(str::to_string), last: self.last.clone() });
                        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = session;
                    }
                    return Ok((name, d));
                }
                // Asked to beat now.
                Some(1) => {
                    let beat = json!({ "op": 1, "d": self.last });
                    self.send(&beat).await?;
                }
                Some(11) => self.answered = true,
                // Asked to connect again: a matter of routine. The session goes on.
                Some(7) => return Err(Error::Net("Discord asked to connect again.".into())),
                // The session is not valid; `true` says it can still be gone on with.
                Some(9) => {
                    if e["d"] != true {
                        self.forget();
                    }
                    return Err(Error::Net("Discord asked to sign in again.".into()));
                }
                _ => {}
            }
        }
    }

    /// The session cannot be gone on with.
    fn forget(&self) {
        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// A message's own number: Discord's ids grow with time.
fn number(m: &Value) -> i64 {
    m["id"].as_str().and_then(|id| id.parse().ok()).unwrap_or(0)
}

/// The number of a message written at a time (Discord counts from 2015).
pub(super) fn number_at(ms: i64) -> i64 {
    (ms - 1_420_070_400_000).max(0) << 22
}

/// A message to a bot, as Discord tells it. None for a bot's own, and for what is no message (a call, a pin).
fn incoming(d: &Value) -> Option<Incoming> {
    let text = d["content"].as_str().unwrap_or_default();
    let carries = ["attachments", "sticker_items"].iter().any(|k| d[*k].as_array().is_some_and(|a| !a.is_empty())) || d["poll"].is_object();
    if d.pointer("/author/bot") == Some(&Value::Bool(true)) || (text.is_empty() && !carries) {
        return None;
    }
    Some(Incoming {
        number: number(d),
        chat: d["channel_id"].as_str().unwrap_or_default().into(),
        from: d.pointer("/author/id").and_then(Value::as_str).unwrap_or_default().into(),
        from_name: d.pointer("/author/username").and_then(Value::as_str).unwrap_or_default().into(),
        text: text.into(),
        carries,
        private: d["guild_id"].is_null(),
    })
}

/// Listens on the Gateway and passes on every direct message, until the connection ends. `connected`: called when
/// Discord has taken the bot in.
pub async fn listen(gateway: String, token: String, kept: Kept, connected: impl Fn(), to: mpsc::UnboundedSender<Came>) -> Result<()> {
    let identify = json!({ "op": 2, "d": { "token": token, "intents": INTENTS, "properties": { "os": std::env::consts::OS, "browser": "DemidoStudio", "device": "DemidoStudio" } } });
    let mut gateway = Gateway::open(&gateway, &token, identify, kept).await?;
    loop {
        let (name, d) = gateway.next().await?;
        let came = match name.as_str() {
            // Gone on with where it broke: Discord tells what was missed by itself.
            "RESUMED" => {
                connected();
                continue;
            }
            "READY" => {
                connected();
                Came::Behind
            }
            "MESSAGE_CREATE" => {
                connected();
                match incoming(&d) {
                    Some(message) => Came::Message(message),
                    None => continue,
                }
            }
            _ => continue,
        };
        if to.send(came).is_err() {
            return Err(Error::Other("nobody listens to the bot any more".into()));
        }
    }
}
