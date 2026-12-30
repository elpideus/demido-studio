//! Telegram as the person (DECISIONS G19; research note 37), by MTProto through `grammers` 0.12.
//!
//! Linking: the person's own api_id and api_hash (my.telegram.org, API terms 2.1), their phone number, the code
//! Telegram sends to their Telegram app, and their password if the account has one. Telegram's session (the
//! data centre and its authorization key) is kept in the vault with the api_id, never in a file of its own.
//! Running: the chats (the newest 500 dialogs), each new message, a chat's newest 50 when the window opens it,
//! and sending as the person when they say so. Nothing is marked as read (API terms 1.4). How far Telegram's news was
//! taken in is kept (`Heard::Position`), so that what came while Demido was away is asked for when it is back.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use grammers_client::client::{LoginToken, PasswordToken};
use grammers_client::sender::{ConnectionParams, UpdatesConfiguration};
use grammers_client::update::Update;
use grammers_client::{Client, SenderPool, SignInError};
use grammers_session::storages::{MemorySession, MemorySessionError};
use grammers_session::types::{DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::history::{Mark, Newest};
use super::orders::given_up;
use super::{Heard, Line, NewChat, Order, Step};
use crate::{Error, Result, refused};

/// What is kept in the vault for a Telegram account: the person's api_id and api_hash, and the session.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    api_id: i32,
    api_hash: String,
    home_dc: i32,
    dc_options: Vec<DcOption>,
}

/// Telegram's session in memory, with a copy of what must outlive Demido (the data centres and their keys).
struct KeptSession {
    inner: MemorySession,
    copy: Mutex<Kept>,
    changed: std::sync::atomic::AtomicBool,
}

impl KeptSession {
    fn new(kept: Kept) -> Self {
        let mut data = SessionData { home_dc: kept.home_dc, ..SessionData::default() };
        for dc in &kept.dc_options {
            data.dc_options.insert(dc.id, dc.clone());
        }
        let copy = Kept { dc_options: data.dc_options.values().cloned().collect(), ..kept };
        Self { inner: MemorySession::from(data), copy: Mutex::new(copy), changed: false.into() }
    }

    fn secret(&self) -> String {
        serde_json::to_string(&*self.copy.lock().unwrap_or_else(|e| e.into_inner())).unwrap_or_default()
    }

    /// What changed since it was last kept, if anything.
    fn take_changed(&self) -> Option<String> {
        self.changed.swap(false, std::sync::atomic::Ordering::Relaxed).then(|| self.secret())
    }
}

impl Session for KeptSession {
    type Error = MemorySessionError;

    fn home_dc_id(&self) -> std::result::Result<i32, Self::Error> {
        self.inner.home_dc_id()
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, std::result::Result<(), Self::Error>> {
        self.copy.lock().unwrap_or_else(|e| e.into_inner()).home_dc = dc_id;
        self.changed.store(true, std::sync::atomic::Ordering::Relaxed);
        self.inner.set_home_dc_id(dc_id)
    }

    fn dc_option(&self, dc_id: i32) -> std::result::Result<Option<DcOption>, Self::Error> {
        self.inner.dc_option(dc_id)
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, std::result::Result<(), Self::Error>> {
        {
            let mut copy = self.copy.lock().unwrap_or_else(|e| e.into_inner());
            copy.dc_options.retain(|d| d.id != dc_option.id);
            copy.dc_options.push(dc_option.clone());
        }
        self.changed.store(true, std::sync::atomic::Ordering::Relaxed);
        self.inner.set_dc_option(dc_option)
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, std::result::Result<Option<PeerInfo>, Self::Error>> {
        self.inner.peer(peer)
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, std::result::Result<(), Self::Error>> {
        self.inner.cache_peer(peer)
    }

    fn updates_state(&self) -> BoxFuture<'_, std::result::Result<UpdatesState, Self::Error>> {
        self.inner.updates_state()
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, std::result::Result<(), Self::Error>> {
        self.inner.set_update_state(update)
    }
}

/// How Demido shows itself to Telegram, in the person's list of active sessions.
fn params() -> ConnectionParams {
    ConnectionParams { app_version: format!("Demido Studio {}", crate::VERSION), ..ConnectionParams::default() }
}

/// A connection to Telegram on a session, with what drives it.
pub struct Connected {
    client: Client,
    session: Arc<KeptSession>,
    pool: tokio::task::JoinHandle<()>,
    updates: Option<tokio::sync::mpsc::Receiver<grammers_session::updates::UpdatesLike>>,
}

impl Drop for Connected {
    /// The pool goes on by itself otherwise, connected with nobody to use it.
    fn drop(&mut self) {
        self.client.disconnect();
        self.pool.abort();
    }
}

fn connect(kept: Kept) -> Connected {
    let session = Arc::new(KeptSession::new(kept.clone()));
    let SenderPool { runner, handle, updates } = SenderPool::with_configuration(session.clone(), kept.api_id, params());
    let client = Client::new(handle);
    let pool = tokio::spawn(async move {
        runner.run().await;
    });
    Connected { client, session, pool, updates: Some(updates) }
}

pub enum Login {
    Code(LoginToken),
    Password(PasswordToken),
    /// Telegram refused in a way that cannot go on: the person removes the account and links it again.
    Spent,
}

/// A sign-in under way, waiting for the person's code or password.
pub enum Pending {
    Real {
        connected: Box<Connected>,
        login: Login,
        phone: String,
    },
    #[cfg(any(test, debug_assertions))]
    StandIn {
        asked: &'static str,
        phone: String,
    },
}

/// What came of an answer.
pub enum Went {
    Done { me: String, name: String, handle: String, secret: String },
    Again { pending: Pending, step: Step },
}

fn step(kind: &str, hint: Option<String>, problem: Option<String>) -> Step {
    Step { kind: kind.into(), hint, show: None, problem }
}

fn chat_id(peer: PeerId) -> String {
    peer.bot_api_dialog_id_unchecked().to_string()
}

pub(super) use super::tg::chat_of;

/// Telegram's stand-in for the tests: a sign-in with a known code and password, two chats, what was sent.
#[cfg(any(test, debug_assertions))]
#[derive(Default)]
pub struct StandIn {
    pub code: String,
    pub password: Option<String>,
    pub sent: Mutex<Vec<(String, String)>>,
    pub signed_out: std::sync::atomic::AtomicBool,
    pub asked: Mutex<Vec<serde_json::Value>>,
    /// Also a video, a poll, formatting with a preview and buttons, a service message (the window's trial).
    pub rich: bool,
    /// When the window's trial began: what the chats hold is dated back from it. 0, for the tests: the times are as written.
    pub since: i64,
    /// Charles asks for a secret chat after linking, and writes in it once it is accepted (the window's trial, G45).
    pub secret_ring: bool,
    pub secret_a: Mutex<Option<Vec<u8>>>,
    /// Who the stand-in is, if not Ada ("42"): another phone, for a call between two stand-ins (G49).
    pub me: Option<(String, String)>,
    /// Where calls go: a stand-in of Telegram's side of calls (`core/dev/telegram-calls-stand-in.mjs`) that
    /// carries them between two stand-in accounts.
    pub calls_at: Option<String>,
    /// How many connections fail before one is made (the network is down), and how many were tried.
    pub down: std::sync::atomic::AtomicUsize,
    pub tried: std::sync::atomic::AtomicUsize,
    /// Breaks the connection; with `ended`, because the person signed Demido out on their phone.
    pub breaks: tokio::sync::Notify,
    pub ended: std::sync::atomic::AtomicBool,
    /// What becomes of the next things sent, one after another; those after them go at once.
    pub fates: Mutex<std::collections::VecDeque<Fate>>,
    /// What Telegram has of a chat, the oldest first: its history is then given from here, a page at a time.
    pub history: Mutex<std::collections::HashMap<String, Vec<Line>>>,
    /// What was sent, by the ids it was sent with: Telegram takes one twice for the same message.
    pub by_id: Mutex<std::collections::HashMap<String, serde_json::Value>>,
}

/// What becomes of something sent to the stand-in.
#[cfg(any(test, debug_assertions))]
#[derive(Clone, Debug)]
pub enum Fate {
    /// It arrives, and the connection breaks before the answer.
    Breaks,
    /// It arrives, and the answer takes this long.
    Late(Duration),
    /// Telegram says no.
    No(&'static str),
}

/// A message sent to the stand-in, or its answer when that is what `kept` holds.
#[cfg(any(test, debug_assertions))]
enum Sent {
    Now(serde_json::Value),
    Breaks,
    Later(Duration, serde_json::Value),
    No(&'static str),
}

#[cfg(any(test, debug_assertions))]
impl StandIn {
    fn done(&self) -> Went {
        let (me, name) = self.me.clone().unwrap_or_else(|| ("42".into(), "Ada".into()));
        Went::Done { handle: format!("@{}", name.to_lowercase()), me, name, secret: "{\"stand_in\":true}".into() }
    }

    /// Something is sent: what comes of it, and what Telegram answers. One with an id sent before is that one.
    fn send(&self, what: &serde_json::Value) -> Sent {
        let fate = self.fates.lock().unwrap().pop_front();
        if let Some(Fate::No(why)) = fate {
            return Sent::No(why);
        }
        let sid = what["sid"].as_str().unwrap_or_default().to_string();
        let known = self.by_id.lock().unwrap().get(&sid).cloned();
        let answer = known.unwrap_or_else(|| {
            let plain = ["file", "sticker", "copy", "poll", "contact", "quote", "topic", "emoji", "schedule"].iter().all(|k| what[*k].is_null()) && what["silent"] != true;
            let (chat, text) = (what["chat"].as_str().unwrap_or_default().to_string(), what["text"].as_str().unwrap_or_default().to_string());
            // Plain words are listed as what arrived; the rest as it was asked.
            let id = if plain {
                let mut sent = self.sent.lock().unwrap();
                sent.push((chat.clone(), text.clone()));
                format!("s{}", sent.len())
            } else {
                format!("f{}", self.asked.lock().unwrap().len())
            };
            let media = what["file"]["kind"]
                .as_str()
                .map(|k| serde_json::json!({ "kind": k, "name": what["file"]["name"] }))
                .or_else(|| what["contact"].is_object().then(|| what["contact"].clone()))
                .or_else(|| what["sticker"].as_str().map(|_| serde_json::json!({ "kind": "sticker", "format": "webp", "emoji": "🐦" })));
            // Its formatting comes back with it, as Telegram's does.
            let extra = what["entities"].as_array().filter(|e| !e.is_empty()).map(|e| serde_json::json!({ "entities": e }));
            let answer =
                serde_json::json!({ "line": { "chat": chat, "id": id, "from_id": "42", "from_name": "Ada", "mine": true, "text": text, "at": crate::now_ms(), "state": "sent", "media": media, "extra": extra } });
            // An album: a message for each file, the words under the first.
            let answer = match what["more"].as_array().filter(|m| !m.is_empty()) {
                None => answer,
                Some(more) => {
                    let line = |n: usize, file: &serde_json::Value| {
                        let mut line = answer["line"].clone();
                        line["id"] = serde_json::json!(format!("{id}-{n}"));
                        line["media"] = serde_json::json!({ "kind": file["kind"], "name": file["name"], "width": file["width"], "height": file["height"] });
                        line["extra"] = serde_json::json!({ "album": id });
                        line["text"] = if n == 0 { line["text"].clone() } else { serde_json::json!("") };
                        line
                    };
                    serde_json::json!({ "lines": std::iter::once(&what["file"]).chain(more).enumerate().map(|(n, file)| line(n, file)).collect::<Vec<_>>() })
                }
            };
            if !sid.is_empty() {
                self.by_id.lock().unwrap().insert(sid, answer.clone());
            }
            answer
        });
        match fate {
            Some(Fate::Breaks) => Sent::Breaks,
            Some(Fate::Late(by)) => Sent::Later(by, answer),
            _ => Sent::Now(answer),
        }
    }

    /// One of its made-up messages, with its time.
    fn dated(&self, line: Line) -> Line {
        Line { at: super::stand_in::dated(self.since, line.at), ..line }
    }

    /// A page of a chat's history: its newest, or those before one.
    fn page(&self, what: &serde_json::Value) -> Option<serde_json::Value> {
        let history = self.history.lock().unwrap();
        let topic = what["topic"].as_str();
        let of = |l: &&Line| topic.is_none_or(|t| l.extra.as_ref().and_then(|e| e["topic"].as_str()).unwrap_or("1") == t);
        let before: i64 = what["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or(i64::MAX);
        let all: Vec<&Line> = history.get(what["chat"].as_str()?)?.iter().filter(of).filter(|l| l.id.parse::<i64>().is_ok_and(|i| i < before)).collect();
        let from = all.len().saturating_sub(super::history::PAGE);
        Some(serde_json::json!({ "lines": all[from..].iter().map(|l| super::more::line_json(l)).collect::<Vec<_>>(), "more": from > 0 }))
    }

    /// A call's step on Telegram's side: given to the calls' stand-in when there is one, else answered here as
    /// Telegram would, for the tests (the other phone played by the test).
    async fn call_step(&self, what: &serde_json::Value) -> Result<serde_json::Value> {
        use serde_json::json;
        let me = self.me.clone().map_or_else(|| "42".to_string(), |m| m.0);
        if let Some(at) = &self.calls_at {
            let got = reqwest::Client::new().post(format!("{at}/ask?me={me}")).json(what).send().await.map_err(|e| Error::Net(e.to_string()))?;
            let answer: serde_json::Value = got.json().await.map_err(|e| Error::Net(e.to_string()))?;
            return match answer["error"].as_str() {
                Some(e) => Err(Error::Net(refused::telegram(e, 0))),
                None => Ok(answer),
            };
        }
        Ok(match what["do"].as_str().unwrap_or_default() {
            "call_dh" => {
                use base64::Engine;
                json!({ "g": 3, "p": base64::engine::general_purpose::STANDARD.encode(super::tgcalls::TELEGRAM_PRIME), "random": base64::engine::general_purpose::STANDARD.encode([7u8; 256]) })
            }
            "call_config" => json!({ "data": "{}" }),
            "call_request" => json!({ "call": { "id": "7001", "state": "waiting", "access_hash": "5", "admin": me, "participant": what["user"], "video": what["video"] == true } }),
            "call_accept" => json!({ "call": { "id": what["call"], "state": "waiting", "access_hash": what["access_hash"] } }),
            "call_confirm" => {
                json!({ "call": { "id": what["call"], "state": "active", "access_hash": what["access_hash"], "g_a_or_b": "Yg==", "fingerprint": what["fingerprint"], "p2p": true, "connections": [] } })
            }
            _ => json!({}),
        })
    }

    /// What the calls' stand-in says to this phone, as Telegram's updates, until the account ends.
    async fn hear_calls(at: String, me: String, tx: mpsc::Sender<Heard>) {
        use base64::Engine;
        let client = reqwest::Client::new();
        loop {
            let got = match client.get(format!("{at}/updates?me={me}")).send().await {
                Ok(r) => r.json::<Vec<serde_json::Value>>().await.unwrap_or_default(),
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    continue;
                }
            };
            for u in got {
                let heard = if u["call"].is_object() {
                    Heard::TgCall(u["call"].clone())
                } else {
                    let data = u["signal"]["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).unwrap_or_default();
                    Heard::CallSignal { call: u["signal"]["call"].as_str().unwrap_or_default().to_string(), data }
                };
                if tx.send(heard).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[derive(Clone)]
pub enum Way {
    Real,
    #[cfg(any(test, debug_assertions))]
    StandIn(Arc<StandIn>),
}

/// What went wrong with a sign-in, in words.
fn sign_in_said(e: SignInError) -> String {
    match e {
        SignInError::Other(e) => super::tg::net(e).to_string(),
        e => refused::telegram(&e.to_string(), 0),
    }
}

impl Way {
    /// Asks Telegram to send a code to the person's Telegram app.
    pub async fn begin(&self, api_id: i32, api_hash: &str, phone: &str) -> Result<Pending> {
        match self {
            Way::Real => {
                let connected = connect(Kept { api_id, api_hash: api_hash.into(), home_dc: 2, dc_options: Vec::new() });
                let token = connected.client.request_login_code(phone, api_hash).await.map_err(|e| match super::tg::net(e) {
                    Error::Net(why) => Error::Invalid(format!("Telegram did not send a code. {why}")),
                    e => e,
                })?;
                Ok(Pending::Real { connected: Box::new(connected), login: Login::Code(token), phone: phone.into() })
            }
            #[cfg(any(test, debug_assertions))]
            Way::StandIn(_) => Ok(Pending::StandIn { asked: "code", phone: phone.into() }),
        }
    }

    pub async fn code(&self, pending: Pending, code: &str) -> Went {
        match pending {
            Pending::Real { connected, login: Login::Code(token), phone } => match connected.client.sign_in(&token, code).await {
                Ok(user) => done(&connected, &user, &phone),
                Err(SignInError::PasswordRequired(t)) => {
                    let hint = t.hint().map(str::to_string);
                    Went::Again { pending: Pending::Real { connected, login: Login::Password(t), phone }, step: step("password", hint, None) }
                }
                Err(SignInError::InvalidCode) => {
                    Went::Again { pending: Pending::Real { connected, login: Login::Code(token), phone }, step: step("code", None, Some("That code is not the one Telegram sent.".into())) }
                }
                Err(SignInError::SignUpRequired) => Went::Again {
                    pending: Pending::Real { connected, login: Login::Code(token), phone },
                    step: step("code", None, Some("This number has no Telegram account. Make one in Telegram's own app first.".into())),
                },
                Err(e) => Went::Again { pending: Pending::Real { connected, login: Login::Code(token), phone }, step: step("code", None, Some(sign_in_said(e))) },
            },
            #[cfg(any(test, debug_assertions))]
            Pending::StandIn { asked: "code", phone } => {
                let Way::StandIn(s) = self else { unreachable!() };
                if code != s.code {
                    return Went::Again { pending: Pending::StandIn { asked: "code", phone }, step: step("code", None, Some("That code is not the one Telegram sent.".into())) };
                }
                if s.password.is_some() {
                    return Went::Again { pending: Pending::StandIn { asked: "password", phone }, step: step("password", Some("the heron".into()), None) };
                }
                s.done()
            }
            other => Went::Again { pending: other, step: step("password", None, Some("Telegram asks for the account's password now.".into())) },
        }
    }

    pub async fn password(&self, pending: Pending, password: &str) -> Went {
        match pending {
            Pending::Real { connected, login: Login::Password(token), phone } => match connected.client.check_password(token, password).await {
                Ok(user) => done(&connected, &user, &phone),
                Err(SignInError::InvalidPassword(t)) => {
                    let hint = t.hint().map(str::to_string);
                    Went::Again { pending: Pending::Real { connected, login: Login::Password(t), phone }, step: step("password", hint, Some("That password is not the account's.".into())) }
                }
                Err(e) => Went::Again {
                    pending: Pending::Real { connected, login: Login::Spent, phone },
                    step: step("password", None, Some(format!("{} Remove the account here, and link it again.", sign_in_said(e)))),
                },
            },
            #[cfg(any(test, debug_assertions))]
            Pending::StandIn { asked: "password", phone } => {
                let Way::StandIn(s) = self else { unreachable!() };
                if s.password.as_deref() != Some(password) {
                    return Went::Again {
                        pending: Pending::StandIn { asked: "password", phone },
                        step: step("password", Some("the heron".into()), Some("That password is not the account's.".into())),
                    };
                }
                s.done()
            }
            other => Went::Again { pending: other, step: step("code", None, Some("Give the code Telegram sent first.".into())) },
        }
    }

    /// Runs a linked account: its chats, each new message, and the window's orders, until it ends.
    /// `position`: how far Telegram's news was taken in when it last ran.
    pub async fn run(self, secret: String, position: Option<serde_json::Value>, me: String, tx: mpsc::Sender<Heard>, mut orders: mpsc::Receiver<Order>) -> Result<()> {
        match self {
            Way::Real => {
                let kept: Kept = serde_json::from_str(&secret).map_err(|_| Error::Invalid("This account's sign-in could not be read. Link it again.".into()))?;
                let mut c = connect(kept);
                let ended = run_real(&mut c, position, &me, &tx, &mut orders).await;
                c.client.disconnect();
                if let Some(secret) = c.session.take_changed() {
                    let _ = tx.send(Heard::Keep(secret)).await;
                }
                match ended {
                    Err(Ended::SignedOut) => {
                        let _ = tx.send(Heard::Gone("Telegram ended this sign-in (on the phone, under Devices, or because it was not used). Link the account again.".into())).await;
                        Ok(())
                    }
                    Err(Ended::Broke(e)) => Err(e),
                    Ok(()) => Ok(()),
                }
            }
            #[cfg(any(test, debug_assertions))]
            Way::StandIn(s) => {
                use std::sync::atomic::Ordering::SeqCst;
                s.tried.fetch_add(1, SeqCst);
                if s.down.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok() {
                    return Err(Error::Net("Telegram could not be reached.".into()));
                }
                let _ = tx.send(Heard::Connected).await;
                let chats = vec![
                    NewChat { id: "100".into(), name: "Charles".into(), kind: "direct".into(), ..NewChat::default() },
                    NewChat { id: "-200".into(), name: "Heron Watch".into(), kind: "group".into(), ..NewChat::default() },
                ];
                let _ = tx.send(Heard::Chats(chats)).await;
                // The window's trial has a long group too, written in since the person last looked.
                if s.since > 0 {
                    let survey = NewChat {
                        id: super::stand_in::SURVEY.into(),
                        name: "Marsh survey".into(),
                        kind: "group".into(),
                        about: Some("Counts, tides and who brings what.".into()),
                        members: Some(super::stand_in::members()),
                        unread: Some(6),
                        mentions: Some(1),
                        ..NewChat::default()
                    };
                    let _ = tx.send(Heard::Chats(vec![survey])).await;
                }
                // Each chat's newest as Telegram has it, told before the message itself.
                let newest: Vec<Line> = s.history.lock().unwrap().values().filter_map(|all| all.last().cloned()).collect();
                let _ = tx.send(Heard::Newest(newest.iter().map(|l| Newest { chat: l.chat.clone(), mark: Mark::of(l), given: true, read: None, counted: false }).collect())).await;
                for line in newest {
                    let _ = tx.send(Heard::Said { chat: NewChat { id: line.chat.clone(), weak: true, ..NewChat::default() }, line: Box::new(line), count: false }).await;
                }
                // Another phone than Ada's knows her, to call her (G49).
                if s.me.is_some() {
                    let _ = tx.send(Heard::Chats(vec![NewChat { id: "42".into(), name: "Ada".into(), kind: "direct".into(), ..NewChat::default() }])).await;
                }
                if let Some(at) = s.calls_at.clone() {
                    let me = s.me.clone().map_or_else(|| "42".to_string(), |m| m.0);
                    tokio::spawn(StandIn::hear_calls(at, me, tx.clone()));
                }
                let line = Box::new(s.dated(stand_in_first()));
                let _ = tx.send(Heard::Said { chat: NewChat { id: "100".into(), name: "Charles".into(), kind: "direct".into(), ..NewChat::default() }, line, count: true }).await;
                // What Telegram's messages hold beside words: a video served as it comes, with its thumbnail; a poll;
                // formatting, a link's preview and a bot's buttons; a service message in the group.
                let charles = NewChat { id: "100".into(), name: "Charles".into(), kind: "direct".into(), ..NewChat::default() };
                for line in stand_in_lines().into_iter().filter(|_| s.rich).map(|l| s.dated(l)) {
                    let _ = tx
                        .send(Heard::Said {
                            chat: if line.chat == "100" { charles.clone() } else { NewChat { id: line.chat.clone(), name: "Heron Watch".into(), kind: "group".into(), ..NewChat::default() } },
                            line: Box::new(line),
                            count: false,
                        })
                        .await;
                }
                // A forum group, a message in its General topic and one in a topic; a channel's post with comments
                // (DECISIONS G39).
                if s.rich {
                    use serde_json::json;
                    let forum = NewChat { id: "-400".into(), name: "Birders".into(), kind: "group".into(), extra: Some(json!({ "forum": true })), ..NewChat::default() };
                    let channel = NewChat { id: "-500".into(), name: "Heron Daily".into(), kind: "channel".into(), ..NewChat::default() };
                    let _ = tx.send(Heard::Chats(vec![forum.clone(), channel.clone()])).await;
                    if s.secret_ring {
                        use base64::Engine;
                        let (a, g_a) = super::secret::stand_in_group().half(&[]);
                        *s.secret_a.lock().unwrap() = Some(a);
                        let requested = json!({ "chat": { "kind": "requested", "id": 902, "access_hash": "79", "admin": "100", "participant": "42", "g_a": base64::engine::general_purpose::STANDARD.encode(g_a) } });
                        let _ = tx.send(Heard::Secret(requested)).await;
                    }
                    for line in stand_in_elsewhere().into_iter().map(|l| s.dated(l)) {
                        let chat = if line.chat == channel.id { channel.clone() } else { forum.clone() };
                        let _ = tx.send(Heard::Said { chat, line: Box::new(line), count: false }).await;
                    }
                }
                loop {
                    let order = tokio::select! {
                        order = orders.recv() => match order { Some(order) => order, None => return Ok(()) },
                        _ = s.breaks.notified() => {
                            if s.ended.load(SeqCst) {
                                let _ = tx.send(Heard::Gone("Telegram ended this sign-in.".into())).await;
                                return Ok(());
                            }
                            return Err(Error::Net("The connection to Telegram broke.".into()));
                        }
                    };
                    match order {
                        Order::Tell { .. } => {}
                        Order::SignOut { done } => {
                            s.signed_out.store(true, std::sync::atomic::Ordering::Relaxed);
                            let _ = done.send(());
                            return Ok(());
                        }
                        Order::Fetch { what, chunks } => {
                            s.asked.lock().unwrap().push(what.clone());
                            // A stand-in file of 1.5 MB, given from where it was asked, in three chunks.
                            let from = what["from"].as_u64().unwrap_or(0) as usize;
                            let file: Vec<u8> = (0..1_536_000usize).map(|i| (i % 251) as u8).collect();
                            for part in file[from.min(file.len())..].chunks(512 * 1024) {
                                if chunks.send(Ok(part.to_vec())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Order::Ask { what, done, .. } => {
                            if !done.begin() {
                                continue;
                            }
                            // Charles's phone, when the person accepts his secret chat: the key, and a first message.
                            if what["do"] == "secret_accept"
                                && what["chat"] == 902
                                && let Some(a) = s.secret_a.lock().unwrap().clone()
                            {
                                use super::secret::{Layered, Message, Secret};
                                use base64::Engine;
                                let g_b = what["g_b"].as_str().and_then(|g| base64::engine::general_purpose::STANDARD.decode(g).ok()).unwrap_or_default();
                                if let Ok(key) = super::secret::stand_in_group().key(&a, &g_b) {
                                    let tx = tx.clone();
                                    tokio::spawn(async move {
                                        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                                        let hello = Layered {
                                            layer: super::secret::LAYER,
                                            in_seq: 2,
                                            out_seq: 1,
                                            message: Secret::Message(Box::new(Message { random_id: 990, text: "Hello from a secret chat.".into(), ..Message::default() })),
                                        };
                                        let bytes = super::secret::encrypt(&key, true, &hello.to_bytes());
                                        let news = serde_json::json!({ "message": { "service": false, "random_id": "990", "chat": 902, "date": crate::now_ms() / 1000, "bytes": base64::engine::general_purpose::STANDARD.encode(bytes) }, "qts": 1 });
                                        let _ = tx.send(Heard::Secret(news)).await;
                                    });
                                }
                            }
                            s.asked.lock().unwrap().push(what.clone());
                            if what["do"].as_str().is_some_and(|d| d.starts_with("call_")) {
                                done.send(s.call_step(&what).await);
                                continue;
                            }
                            if what["do"] == "send" {
                                match s.send(&what) {
                                    Sent::Now(answer) => done.send(Ok(answer)),
                                    Sent::Later(by, answer) => {
                                        tokio::spawn(async move {
                                            tokio::time::sleep(by).await;
                                            done.send(Ok(answer));
                                        });
                                    }
                                    Sent::No(why) => done.send(Err(Error::Net(refused::telegram(why, 0)))),
                                    Sent::Breaks => return Err(Error::Net("The connection to Telegram broke.".into())),
                                }
                                continue;
                            }
                            // A secret message has a fate too.
                            let fate = (what["do"] == "secret_send" && what["service"] != true).then(|| s.fates.lock().unwrap().pop_front()).flatten();
                            match fate {
                                Some(Fate::No(why)) => {
                                    done.send(Err(Error::Net(refused::telegram(why, 0))));
                                    continue;
                                }
                                Some(Fate::Breaks) => return Err(Error::Net("The connection to Telegram broke.".into())),
                                _ => {}
                            }
                            let answer = match what["do"].as_str() {
                                Some("history" | "older") if s.page(&what).is_some() => Ok(s.page(&what).unwrap_or_default()),
                                Some("around" | "newer" | "at" | "find" | "people" | "read_by") => Ok(super::stand_in::telegram(&s.history.lock().unwrap(), &what).unwrap_or_else(|| {
                                    let there = what["do"] == "around" || what["do"] == "find" || what["do"] == "newer" || what["do"] == "at";
                                    if there { serde_json::json!({ "lines": [], "more": false, "newer": false }) } else { serde_json::json!({ "people": [], "read": [] }) }
                                })),
                                Some("info") if what["id"] == super::stand_in::SURVEY => {
                                    Ok(serde_json::json!({ "name": "Marsh survey", "about": "Counts, tides and who brings what.", "members": super::stand_in::members() }))
                                }
                                // What it told of the chat, as Telegram would, and one from before.
                                Some("history") => {
                                    let chat = what["chat"].as_str().unwrap_or_default();
                                    let older =
                                        Line { chat: chat.into(), id: "0".into(), from_id: chat.into(), from_name: "Charles".into(), text: "An older message.".into(), at: 500, ..Line::default() };
                                    let rich = stand_in_lines().into_iter().chain(stand_in_elsewhere()).filter(|_| s.rich);
                                    let all = std::iter::once(older).chain(std::iter::once(stand_in_first()).chain(rich).filter(|l| l.chat == chat));
                                    Ok(serde_json::json!({ "lines": all.map(|l| super::more::line_json(&s.dated(l))).collect::<Vec<_>>() }))
                                }
                                // Charles's photo, or one that says whose it is.
                                Some("download") => std::fs::write(what["path"].as_str().unwrap_or_default(), if what["chat"] == "100" { "photo" } else { what["chat"].as_str().unwrap_or_default() })
                                    .map(|_| serde_json::json!({}))
                                    .map_err(Error::from),
                                // A thumbnail Telegram will not give, as it often will not ("-503 Timeout").
                                Some("thumb") if what["id"] == "9" => Err(Error::Net(refused::telegram("Timeout", -503))),
                                Some("thumb" | "sticker_file" | "story_file") => {
                                    std::fs::write(what["path"].as_str().unwrap_or_default(), TINY_JPEG_BYTES).map(|_| serde_json::json!({ "mime": "image/webp" })).map_err(Error::from)
                                }
                                Some("stickers") => Ok(
                                    serde_json::json!({ "recent": [{ "id": "901", "emoji": "👍", "format": "webp" }], "faved": [], "sets": [{ "id": "77", "hash": "1", "title": "Herons", "count": 2 }] }),
                                ),
                                Some("sticker_set") => Ok(serde_json::json!({ "stickers": [{ "id": "902", "emoji": "🐦", "format": "webp" }, { "id": "903", "emoji": "🌿", "format": "webp" }] })),
                                Some("gifs") => Ok(serde_json::json!({ "gifs": [] })),
                                Some("emoji_sets") => Ok(serde_json::json!({ "sets": [{ "id": "88", "hash": "2", "title": "Marsh Emoji", "count": 2 }], "premium": false })),
                                Some("emoji_docs") => Ok(
                                    serde_json::json!({ "docs": what["ids"].as_array().into_iter().flatten().map(|i| serde_json::json!({ "id": i, "emoji": "🐦", "format": "webp", "tinted": i == "906" })).collect::<Vec<_>>() }),
                                ),
                                Some("stories") => Ok(
                                    serde_json::json!({ "stories": [{ "who": "100", "who_name": "Charles", "id": "7", "at": crate::now_ms() - 3_600_000, "expires": crate::now_ms() + 82_800_000, "text": "Morning on the marsh", "media": { "kind": "image", "mime": "image/jpeg", "size": 100 }, "seen": false, "mine": false }] }),
                                ),
                                Some("story_post") => Ok(
                                    serde_json::json!({ "story": { "who": "42", "who_name": "Ada", "id": "8", "at": crate::now_ms(), "expires": crate::now_ms() + 86_400_000, "text": what["text"], "media": { "kind": "image", "mime": "image/jpeg", "size": 100 }, "seen": true, "mine": true } }),
                                ),
                                Some("group_new") => Ok(serde_json::json!({ "chat": "-300" })),
                                Some("group_set") => Ok(serde_json::json!({ "problems": [] })),
                                Some("group_link") => Ok(serde_json::json!({ "link": "https://t.me/+heronwatch" })),
                                Some("profile") => Ok(serde_json::json!({ "name": "Ada", "last_name": "Lovelace", "username": "ada", "phone": "+15550001234", "about": "Engines and herons." })),
                                Some("privacy") => Ok(
                                    serde_json::json!({ "settings": [{ "key": "last", "value": "contacts", "exceptions": false }, { "key": "profile", "value": "all", "exceptions": false }, { "key": "phone", "value": "none", "exceptions": true }] }),
                                ),
                                Some("scheduled") => Ok(
                                    serde_json::json!({ "lines": s.asked.lock().unwrap().iter().filter(|a| a["schedule"].is_u64()).map(|a| serde_json::json!({ "id": s.by_id.lock().unwrap()[a["sid"].as_str().unwrap()]["line"]["id"], "at": a["schedule"].as_u64().unwrap_or(0) * 1000, "text": a["text"] })).collect::<Vec<_>>() }),
                                ),
                                Some("folders") => Ok(serde_json::json!({ "folders": [{ "id": 2, "title": "Birds", "include": ["-200"], "pinned": [], "exclude": [] }] })),
                                Some("pinned") => Ok(match s.history.lock().unwrap().get(what["chat"].as_str().unwrap_or_default()) {
                                    Some(all) => serde_json::json!({ "lines": all.iter().filter(|l| l.pinned).map(super::more::line_json).collect::<Vec<_>>() }),
                                    None => serde_json::json!({ "lines": [super::more::line_json(&s.dated(stand_in_lines()[2].clone()))] }),
                                }),
                                Some("contacts") => Ok(serde_json::json!({ "contacts": [{ "id": "100", "name": "Charles", "phone": "+15550002" }] })),
                                Some("resolve") => Ok(serde_json::json!({ "chat": { "id": "300", "name": "Grace", "kind": "direct" } })),
                                // An open channel by its name, and a private group by its link, whose admins let people in.
                                Some("group_about") if what["link"] == "@tide_tables" => {
                                    Ok(serde_json::json!({ "id": "-1000000000700", "name": "Tide tables", "about": "High and low water, every morning.", "members": 1_240, "inside": false }))
                                }
                                Some("group_about") => Ok(serde_json::json!({ "name": "Night watch", "about": "Those who stay after dark.", "members": 9, "asks": true, "inside": false })),
                                Some("group_join") if what["link"] == "@tide_tables" => {
                                    Ok(serde_json::json!({ "chat": "-1000000000700", "whole": { "id": "-1000000000700", "name": "Tide tables", "kind": "channel", "extra": { "left": false } } }))
                                }
                                Some("group_join") if what["chat"].is_string() => Ok(serde_json::json!({ "chat": what["chat"] })),
                                Some("group_join") => Ok(serde_json::json!({ "waits": true })),
                                Some("press") => Ok(serde_json::json!({ "message": "Booked for four.", "alert": false })),
                                Some("forward") => Ok(
                                    serde_json::json!({ "lines": what["ids"].as_array().into_iter().flatten().enumerate().map(|(i, _)| serde_json::json!({ "chat": what["to"], "id": format!("w{}-{i}", s.asked.lock().unwrap().len()), "from_id": "42", "mine": true, "text": "forwarded", "at": crate::now_ms(), "forwarded": true })).collect::<Vec<_>>() }),
                                ),
                                Some("vote") => {
                                    let mut poll = s.dated(stand_in_lines()[1].clone());
                                    poll.media = Some(
                                        serde_json::json!({ "kind": "poll", "question": "Tea or coffee?", "answers": [{ "text": "Tea", "option": "AA==", "voters": 1, "chosen": what["options"][0] == "AA==" }, { "text": "Coffee", "option": "AQ==", "voters": 1, "chosen": what["options"][0] == "AQ==" }], "total": 2, "voted": !what["options"].as_array().is_none_or(Vec::is_empty) }),
                                    );
                                    Ok(serde_json::json!({ "line": super::more::line_json(&poll) }))
                                }
                                Some("topics") => Ok(serde_json::json!({ "topics": [
                                    { "id": "1", "title": "General", "color": 0, "closed": false, "pinned": false, "hidden": false, "unread": 0, "top": "20" },
                                    { "id": "21", "title": "Sightings", "color": 7_322_096, "closed": false, "pinned": true, "hidden": false, "unread": 2, "top": "22" },
                                ] })),
                                // A topic's newest, then one from before, which says no topic of its own.
                                Some("older") if what["topic"].is_string() => Ok(if what["id"].is_null() {
                                    serde_json::json!({ "lines": [{ "chat": what["chat"], "id": "23", "from_id": "100", "from_name": "Charles", "mine": false, "text": "Two egrets too.", "at": super::stand_in::dated(s.since, 1_650), "extra": { "topic": what["topic"] } }] })
                                } else {
                                    serde_json::json!({ "lines": [{ "chat": what["chat"], "id": "18", "from_id": "100", "from_name": "Charles", "mine": false, "text": "An old sighting.", "at": super::stand_in::dated(s.since, 900) }] })
                                }),
                                // What Telegram says of a call, as the test plays the other phone (G49).
                                Some("stand_in_heard") => {
                                    let _ = tx.send(Heard::TgCall(what["call"].clone())).await;
                                    Ok(serde_json::json!({}))
                                }
                                // Secret chats (G45): Telegram's side only; the other phone is played by the test.
                                Some("secret_dh") => {
                                    use base64::Engine;
                                    let p: Vec<u8> =
                                        (0..super::secret::STAND_IN_PRIME.len()).step_by(2).map(|i| u8::from_str_radix(&super::secret::STAND_IN_PRIME[i..i + 2], 16).unwrap_or(0)).collect();
                                    Ok(serde_json::json!({ "g": 3, "p": base64::engine::general_purpose::STANDARD.encode(p), "random": base64::engine::general_purpose::STANDARD.encode([0u8; 256]) }))
                                }
                                Some("secret_request") => Ok(serde_json::json!({ "chat": { "kind": "waiting", "id": 900, "access_hash": "77", "admin": "42", "participant": what["user"] } })),
                                Some("secret_accept") => Ok(serde_json::json!({ "chat": { "kind": "ready", "id": what["chat"], "access_hash": what["access_hash"] } })),
                                Some("secret_send") => Ok(serde_json::json!({ "date": crate::now_ms() / 1000 })),
                                Some("story_views") => Ok(serde_json::json!({ "count": 2, "reactions": 1, "views": [
                                    { "who": "100", "name": "Charles", "at": crate::now_ms() - 60_000, "reaction": "❤️" },
                                    { "who": "300", "name": "Grace", "at": crate::now_ms() - 30_000, "reaction": null },
                                ] })),
                                Some("gif_search") => Ok(serde_json::json!({ "gifs": [{ "id": "801", "format": "mp4", "width": 320, "height": 240 }], "next": "10" })),
                                Some("sticker_store") => Ok(
                                    serde_json::json!({ "sets": [{ "id": "55", "hash": "9", "title": "Marsh Birds", "count": 12, "installed": false, "covers": [{ "id": "904", "emoji": "🦩", "format": "webp" }] }] }),
                                ),
                                Some("comments") => Ok(serde_json::json!({ "lines": [
                                    { "chat": "-501", "id": "41", "from_id": "100", "from_name": "Charles", "mine": false, "text": "Lovely!", "at": super::stand_in::dated(s.since, 1_800) },
                                    { "chat": "-501", "id": "42", "from_id": "300", "from_name": "Grace", "mine": false, "text": "Where was this?", "at": super::stand_in::dated(s.since, 1_850), "quote": { "id": "41" } },
                                ] })),
                                Some("comment") => Ok(
                                    serde_json::json!({ "line": { "chat": "-501", "id": "43", "from_id": "42", "from_name": "Ada", "mine": true, "text": what["text"], "at": crate::now_ms(), "quote": what["quote"] } }),
                                ),
                                Some("older") => Ok(
                                    serde_json::json!({ "lines": [{ "chat": what["chat"], "id": "-1", "from_id": "100", "from_name": "Charles", "mine": false, "text": "From long ago.", "at": super::stand_in::dated(s.since, 100) }] }),
                                ),
                                Some("picture") => Ok(serde_json::json!({ "url": null })),
                                _ => Ok(serde_json::json!({})),
                            };
                            done.send(answer);
                        }
                    }
                }
            }
        }
    }
}

/// A sign-in done: who the account is, and what to keep of it.
fn done(connected: &Connected, user: &grammers_client::peer::User, phone: &str) -> Went {
    let secret = connected.session.secret();
    let handle = user.username().map(|u| format!("@{u}")).unwrap_or_else(|| phone.to_string());
    Went::Done { me: chat_id(user.id()), name: user.full_name(), handle, secret }
}

/// Why a connection ended by itself.
enum Ended {
    /// The person ended it on their phone, or Telegram did: it is not made again.
    SignedOut,
    Broke(Error),
}

impl From<grammers_client::InvocationError> for Ended {
    fn from(e: grammers_client::InvocationError) -> Self {
        if super::tg::signed_out(&e) { Ended::SignedOut } else { Ended::Broke(super::tg::net(e)) }
    }
}

/// How far an account's news was taken in: Telegram numbers what happens in an account, and in each of its channels.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Position {
    pts: i32,
    qts: i32,
    date: i32,
    seq: i32,
    channels: std::collections::BTreeMap<i64, i32>,
    /// When it was so.
    at: i64,
}

/// An older position is let go of: what was missed is asked for where it is read (`history.rs`), not all at once.
const TOO_OLD: i64 = 3 * 24 * 60 * 60 * 1000;
/// How many channels' missed news is asked for when an account connects, each with a question of its own.
const CHANNELS: usize = 50;

impl Position {
    /// What an update says of it.
    fn took(&mut self, state: &grammers_session::updates::State) {
        use grammers_session::updates::MessageBox;
        if state.date > 0 {
            self.date = state.date;
        }
        if state.seq > 0 {
            self.seq = state.seq;
        }
        match state.message_box {
            Some(MessageBox::Common { pts }) => self.pts = pts,
            Some(MessageBox::Secondary { qts }) => self.qts = qts,
            Some(MessageBox::Channel { channel_id, pts }) => {
                self.channels.insert(channel_id, pts);
            }
            None => {}
        }
    }

    /// Where to begin, and what is asked for then: everything in the account, and in the channels that have news (`now`:
    /// where each is, the newest first).
    fn begin(&mut self, now: &[(i64, i32)]) -> UpdatesState {
        let mut behind = Vec::new();
        let before = std::mem::take(&mut self.channels);
        for (id, pts) in now {
            match before.get(id) {
                Some(had) if had < pts && behind.len() < CHANNELS => {
                    behind.push(grammers_session::types::ChannelState { id: *id, pts: *had });
                    self.channels.insert(*id, *had);
                }
                _ => {
                    self.channels.insert(*id, *pts);
                }
            }
        }
        UpdatesState { pts: self.pts, qts: self.qts, date: self.date, seq: self.seq, channels: behind }
    }
}

/// The task that listens, ended with the connection.
struct Listening(tokio::task::JoinHandle<std::result::Result<(), Ended>>);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn run_real(c: &mut Connected, position: Option<serde_json::Value>, me: &str, tx: &mpsc::Sender<Heard>, orders: &mut mpsc::Receiver<Order>) -> std::result::Result<(), Ended> {
    use super::tg;
    if !c.client.is_authorized().await? {
        return Err(Ended::SignedOut);
    }
    let _ = tx.send(Heard::Connected).await;
    // Where Telegram's news stands now, before the chats are read: what comes from here on is new.
    let mut position = match position.and_then(|p| serde_json::from_value::<Position>(p).ok()).filter(|p| p.pts > 0 && crate::now_ms() - p.at < TOO_OLD) {
        Some(position) => position,
        None => {
            let grammers_client::tl::enums::updates::State::State(s) = c.client.invoke(&grammers_client::tl::functions::updates::GetState {}).await?;
            Position { pts: s.pts, qts: s.qts, date: s.date, seq: s.seq, ..Position::default() }
        }
    };
    // The chats, newest first, with each one's last message, pinned, archived and muted as Telegram has them.
    let known = tg::Known::default();
    let mut dialogs = c.client.iter_dialogs();
    let (mut chats, mut lasts) = (Vec::new(), Vec::new());
    let mut presences = Vec::new();
    // Where each channel's numbering stands, and each chat's newest message: those up to it are in its unread count.
    let (mut channels, mut tops) = (Vec::new(), std::collections::HashMap::new());
    while let Some(dialog) = dialogs.next().await? {
        let chat = tg::chat_of_dialog(&dialog, &known);
        presences.extend(tg::presence_of(dialog.peer()));
        if let grammers_client::tl::enums::Dialog::Dialog(d) = &dialog.raw {
            tops.insert(chat.id.clone(), d.top_message);
            if let (Some(pts), grammers_client::tl::enums::Peer::Channel(p)) = (d.pts, &d.peer) {
                channels.push((p.channel_id, pts));
            }
        }
        if let Some(m) = &dialog.last_message {
            lasts.push((chat.clone(), tg::line_of(m, me, known.read_out(&chat.id))));
        }
        chats.push(chat);
        if chats.len() >= 500 {
            break;
        }
    }
    let _ = tx.send(Heard::Chats(chats)).await;
    for p in presences {
        let _ = tx.send(p).await;
    }
    // What was missed is known by each chat's newest, told before the message itself is kept.
    let _ = tx.send(Heard::Newest(lasts.iter().map(|(chat, line)| Newest { chat: chat.id.clone(), mark: Mark::of(line), given: true, read: None, counted: false }).collect())).await;
    // Each chat's newest, as it was before Demido connected: kept, not counted again.
    for (chat, line) in lasts {
        let _ = tx.send(Heard::Said { chat, line: Box::new(line), count: false }).await;
    }
    let updates = c.updates.take().ok_or_else(|| Ended::Broke(Error::Other("no updates".into())))?;
    let broke = |e: String| {
        tracing::info!("Telegram's news could not be followed: {e}");
        Ended::Broke(Error::Net("The connection to Telegram broke.".into()))
    };
    c.session.set_update_state(UpdateState::All(position.begin(&channels))).await.map_err(|e| broke(e.to_string()))?;
    let stream = c.client.stream_updates(updates, UpdatesConfiguration { catch_up: true }).await.map_err(|e| broke(e.to_string()))?;
    // On a task of its own: an update taken from Telegram is never let go of half read.
    let mut listening = Listening(tokio::spawn(listen(c.client.clone(), stream, position, tops, known.clone(), me.to_string(), tx.clone())));
    let mut keep = tokio::time::interval(Duration::from_secs(30));
    // Every five minutes the counts are looked at again (the first look comes five minutes in: the chats were just read).
    let mut recount = tokio::time::interval_at(tokio::time::Instant::now() + RECOUNT, RECOUNT);
    recount.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ended = &mut listening.0 => return ended.unwrap_or_else(|e| Err(Ended::Broke(Error::Other(e.to_string())))),
            order = orders.recv() => match order {
                // Every order runs on its own, beside the loop (DECISIONS G32): a slow one (a channel's history,
                // a file Telegram is slow to give) keeps nothing else waiting.
                Some(Order::Tell { .. }) => {}
                Some(Order::SignOut { done }) => {
                    let _ = c.client.sign_out().await;
                    let _ = done.send(());
                    return Ok(());
                }
                Some(Order::Ask { what, done, .. }) if tg::alone(&what) => {
                    let chat = what["chat"].as_str().or(what["who"].as_str()).unwrap_or_default().to_string();
                    let who = what["id"].as_str().unwrap_or_default().to_string();
                    let (client, peer, whole, docs) = (c.client.clone(), known.peer_opt(&chat), known.whole(&who), known.docs.clone());
                    tokio::spawn(async move {
                        let got = if done.begin() { tg::ask_alone(client, peer, whole, docs, what).await } else { Err(given_up()) };
                        done.send(got);
                    });
                }
                Some(Order::Ask { what, done, .. }) => {
                    let (client, known, me) = (c.client.clone(), known.clone(), me.to_string());
                    tokio::spawn(async move {
                        let got = tg::ask(&client, &known, &me, &what, &done).await;
                        done.send(got);
                    });
                }
                Some(Order::Fetch { what, chunks }) => {
                    let chat = what["chat"].as_str().unwrap_or_default();
                    match (known.peer_opt(chat), what["id"].as_str().and_then(|i| i.parse::<i32>().ok())) {
                        (Some(peer), Some(id)) => { tokio::spawn(tg::fetch(c.client.clone(), peer, id, what["from"].as_u64().unwrap_or(0), chunks)); }
                        _ => { let _ = chunks.try_send(Err(Error::Invalid("Demido does not know this chat at Telegram yet.".into()))); }
                    }
                }
                None => return Ok(()),
            },
            _ = keep.tick() => {
                if let Some(secret) = c.session.take_changed() {
                    let _ = tx.send(Heard::Keep(secret)).await;
                }
            }
            _ = recount.tick() => {
                let (client, tx) = (c.client.clone(), tx.clone());
                tokio::spawn(async move {
                    for heard in tg::unread_counts(&client, 200).await {
                        let _ = tx.send(heard).await;
                    }
                });
            }
        }
    }
}

/// Takes in Telegram's news, in its order, and says now and then how far it is.
async fn listen(
    client: Client,
    mut stream: grammers_client::client::UpdateStream,
    mut position: Position,
    tops: std::collections::HashMap<String, i32>,
    known: super::tg::Known,
    me: String,
    tx: mpsc::Sender<Heard>,
) -> std::result::Result<(), Ended> {
    use super::tg;
    let mut told = Position::default();
    let mut tell = tokio::time::interval(Duration::from_secs(5));
    tell.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let (update, state, peers) = {
            let next = stream.next_raw();
            tokio::pin!(next);
            loop {
                tokio::select! {
                    // The news first: only when there is none left to take is the position the one all of it was taken up to.
                    biased;
                    got = &mut next => break got?,
                    _ = tell.tick() => {
                        if position != told {
                            told = position.clone();
                            let said = Position { at: crate::now_ms(), ..position.clone() };
                            let _ = tx.send(Heard::Position(serde_json::to_value(said).unwrap_or_default())).await;
                        }
                    }
                }
            }
        };
        position.took(&state);
        match Update::from_raw(&client, update, state, peers) {
            Update::NewMessage(m) => {
                let chat = m.peer().map(chat_of).unwrap_or(NewChat { id: chat_id(m.peer_id()), kind: "direct".into(), ..NewChat::default() });
                if let Ok(Some(r)) = m.peer_ref().await {
                    known.set_peer(chat.id.clone(), r);
                }
                if let Some(p) = m.peer() {
                    known.set_whole(chat.id.clone(), p.clone());
                }
                if let Some(p) = m.sender() {
                    known.whole_if_absent(chat_id(p.id()), p.clone());
                    if let Some(presence) = tg::presence_of(p) {
                        let _ = tx.send(presence).await;
                    }
                }
                let line = tg::line_of(&m, &me, known.read_out(&chat.id));
                // One that was missed, and comes now, is in the chat's count already.
                let count = tops.get(&chat.id).is_none_or(|top| m.id() > *top);
                let _ = tx.send(Heard::Said { chat, line: Box::new(line), count }).await;
            }
            // Telegram calls it an edit also when only the reactions, the views or a link's preview changed.
            Update::MessageEdited(m) => {
                let line = tg::line_of(&m, &me, 0);
                if line.edited {
                    let _ = tx.send(Heard::Edit { chat: line.chat.clone(), id: line.id.clone(), text: line.text.clone(), extra: None }).await;
                }
                // What it no longer has goes: formatting and a link's preview that an edit took away.
                let mut extra = line.extra.clone().unwrap_or_else(|| serde_json::json!({}));
                for gone in ["entities", "link", "buttons"] {
                    extra[gone] = std::mem::take(&mut extra[gone]);
                }
                let _ = tx.send(Heard::Changed { chat: line.chat.clone(), id: line.id.clone(), media: line.media.clone(), extra: Some(extra) }).await;
                let _ = tx.send(Heard::Reactions { chat: line.chat, id: line.id, reactions: line.reactions }).await;
            }
            Update::MessageDeleted(d) => {
                let ids: Vec<String> = d.messages().iter().map(|i| i.to_string()).collect();
                match d.channel_id() {
                    Some(channel) => {
                        for id in ids {
                            let _ = tx.send(Heard::Deleted { chat: chat_id(PeerId::channel_unchecked(channel)), id }).await;
                        }
                    }
                    None => {
                        let _ = tx.send(Heard::DeletedAnywhere { ids }).await;
                    }
                }
            }
            Update::Raw(raw) => {
                for heard in tg::heard_raw(&raw.raw, &known, &me) {
                    let _ = tx.send(heard).await;
                }
            }
            _ => {}
        }
    }
}

/// How often the unread counts are looked at again (DECISIONS G34).
const RECOUNT: Duration = Duration::from_secs(300);

/// A JPEG of one pixel: the stand-in's thumbnails and stickers.
#[cfg(any(test, debug_assertions))]
const TINY_JPEG_BYTES: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08, 0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12, 0x13, 0x0F,
    0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20, 0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27, 0x39, 0x3D,
    0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x2A, 0x9F, 0xFF, 0xD9,
];

/// The stand-in's first message.
#[cfg(any(test, debug_assertions))]
fn stand_in_first() -> Line {
    Line {
        chat: "100".into(),
        id: "1".into(),
        from_id: "100".into(),
        from_name: "Charles".into(),
        text: "The engine is ready.".into(),
        at: 1_000,
        media: Some(serde_json::json!({ "kind": "image", "mime": "image/jpeg" })),
        ..Line::default()
    }
}

/// What its forum group and its channel hold.
#[cfg(any(test, debug_assertions))]
fn stand_in_elsewhere() -> Vec<Line> {
    use serde_json::json;
    let said = |chat: &str, id: &str, text: &str, at: i64, extra: serde_json::Value| Line {
        chat: chat.into(),
        id: id.into(),
        from_id: if chat == "-500" { "-500".into() } else { "100".into() },
        from_name: if chat == "-500" { "Heron Daily".into() } else { "Charles".into() },
        text: text.into(),
        at,
        extra: Some(extra),
        ..Line::default()
    };
    let emoji = json!([{ "kind": "emoji", "offset": 0, "length": 2, "id": "905" }, { "kind": "emoji", "offset": 2, "length": 2, "id": "906" }]);
    vec![
        said("-400", "20", "Welcome, birders.", 1_500, json!({})),
        said("-400", "21", "Charles created the topic “Sightings”", 1_550, json!({ "service": true, "topic": "21" })),
        said("-400", "22", "A heron at the north pool.", 1_600, json!({ "topic": "21" })),
        said("-500", "30", "Herons are back.", 1_700, json!({ "post": true, "views": 120, "comments": { "count": 2, "group": "-501" } })),
        // A post of two custom emoji and nothing else (G51).
        said("-500", "31", "🐦🌿", 1_750, json!({ "post": true, "entities": emoji })),
    ]
}

/// What the stand-in's chats hold beside its first message.
#[cfg(any(test, debug_assertions))]
fn stand_in_lines() -> Vec<Line> {
    use serde_json::json;
    let line = |id: &str, chat: &str, at: i64| Line { chat: chat.into(), id: id.into(), from_id: "100".into(), from_name: "Charles".into(), at, ..Line::default() };
    vec![
        Line {
            text: "The heron, at dawn.".into(),
            media: Some(json!({ "kind": "video", "mime": "video/mp4", "size": 1_536_000, "seconds": 9, "width": 640, "height": 360, "preview": "m", "streaming": true })),
            ..line("2", "100", 1_100)
        },
        Line {
            media: Some(
                json!({ "kind": "poll", "question": "Tea or coffee?", "answers": [{ "text": "Tea", "option": "AA==", "voters": 1 }, { "text": "Coffee", "option": "AQ==", "voters": 0 }], "total": 1 }),
            ),
            ..line("3", "100", 1_200)
        },
        Line {
            text: "Bold words and a link: the marsh.".into(),
            extra: Some(json!({
                "entities": [{ "kind": "bold", "offset": 0, "length": 10 }, { "kind": "link", "offset": 23, "length": 9, "url": "https://example.org/marsh" }],
                "link": { "url": "https://example.org/marsh", "site": "Example", "title": "The marsh", "description": "Where the herons are.", "photo": "m" },
                "buttons": [[{ "text": "Book a walk", "kind": "callback", "data": "Ym9vaw==" }, { "text": "Map", "kind": "url", "url": "https://example.org/map" }]],
            })),
            pinned: true,
            // A custom emoji reaction (G51).
            reactions: vec![json!({ "from_id": "100", "mine": false, "emoji": "custom:906" })],
            ..line("4", "100", 1_300)
        },
        Line { text: "Charles joined the group".into(), extra: Some(json!({ "service": true })), ..line("5", "-200", 1_400) },
        Line { media: Some(json!({ "kind": "document", "mime": "application/pdf", "size": 2_000, "name": "map.pdf", "preview": "m", "thumb": "/9j/AAAA" })), ..line("9", "100", 1_050) },
    ]
}
