//! Telegram as the person (DECISIONS G19; research note 37), by MTProto through `grammers` 0.12.
//!
//! Linking: the person's own api_id and api_hash (my.telegram.org, API terms 2.1), their phone number, the code
//! Telegram sends to their Telegram app, and their password if the account has one. Telegram's session (the
//! data centre and its authorization key) is kept in the vault with the api_id, never in a file of its own.
//! Running: the chats (the newest 200 dialogs), each new message, a chat's newest 50 when the window opens it,
//! and sending as the person when they say so. Nothing is marked as read (API terms 1.4).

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

use super::{Heard, Line, NewChat, Order, Step};
use crate::{Error, Result};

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

fn net(e: impl std::fmt::Display) -> Error {
    Error::Net(format!("Telegram said no ({e})."))
}

/// A connection to Telegram on a session, with what drives it.
pub struct Connected {
    client: Client,
    session: Arc<KeptSession>,
    pool: tokio::task::JoinHandle<()>,
    updates: Option<tokio::sync::mpsc::Receiver<grammers_session::updates::UpdatesLike>>,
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
    /// Charles asks for a secret chat after linking, and writes in it once it is accepted (the window's trial, G45).
    pub secret_ring: bool,
    pub secret_a: Mutex<Option<Vec<u8>>>,
    /// Who the stand-in is, if not Ada ("42"): another phone, for a call between two stand-ins (G49).
    pub me: Option<(String, String)>,
    /// Where calls go: a stand-in of Telegram's side of calls (`core/dev/telegram-calls-stand-in.mjs`) that
    /// carries them between two stand-in accounts.
    pub calls_at: Option<String>,
}

#[cfg(any(test, debug_assertions))]
impl StandIn {
    fn done(&self) -> Went {
        let (me, name) = self.me.clone().unwrap_or_else(|| ("42".into(), "Ada".into()));
        Went::Done { handle: format!("@{}", name.to_lowercase()), me, name, secret: "{\"stand_in\":true}".into() }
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
                Some(e) => Err(Error::Net(format!("Telegram said no ({e})."))),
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

impl Way {
    /// Asks Telegram to send a code to the person's Telegram app.
    pub async fn begin(&self, api_id: i32, api_hash: &str, phone: &str) -> Result<Pending> {
        match self {
            Way::Real => {
                let connected = connect(Kept { api_id, api_hash: api_hash.into(), home_dc: 2, dc_options: Vec::new() });
                let token = connected
                    .client
                    .request_login_code(phone, api_hash)
                    .await
                    .map_err(|e| Error::Invalid(format!("Telegram did not send a code ({e}). Check the api_id, the api_hash and the number, with its country code.")))?;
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
                Err(e) => Went::Again { pending: Pending::Real { connected, login: Login::Code(token), phone }, step: step("code", None, Some(format!("Telegram said no ({e})."))) },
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
                    step: step("password", None, Some(format!("Telegram said no ({e}). Remove the account and link it again."))),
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
    pub async fn run(self, secret: String, me: String, tx: mpsc::Sender<Heard>, mut orders: mpsc::Receiver<Order>) -> Result<()> {
        match self {
            Way::Real => {
                let kept: Kept = serde_json::from_str(&secret).map_err(|_| Error::Invalid("This account's sign-in could not be read. Link it again.".into()))?;
                let mut c = connect(kept);
                let ended = run_real(&mut c, &me, &tx, &mut orders).await;
                c.client.disconnect();
                c.pool.abort();
                if let Some(secret) = c.session.take_changed() {
                    let _ = tx.send(Heard::Keep(secret)).await;
                }
                ended
            }
            #[cfg(any(test, debug_assertions))]
            Way::StandIn(s) => {
                let chats = vec![
                    NewChat { id: "100".into(), name: "Charles".into(), kind: "direct".into(), ..NewChat::default() },
                    NewChat { id: "-200".into(), name: "Heron Watch".into(), kind: "group".into(), ..NewChat::default() },
                ];
                let _ = tx.send(Heard::Chats(chats)).await;
                // Another phone than Ada's knows her, to call her (G49).
                if s.me.is_some() {
                    let _ = tx.send(Heard::Chats(vec![NewChat { id: "42".into(), name: "Ada".into(), kind: "direct".into(), ..NewChat::default() }])).await;
                }
                if let Some(at) = s.calls_at.clone() {
                    let me = s.me.clone().map_or_else(|| "42".to_string(), |m| m.0);
                    tokio::spawn(StandIn::hear_calls(at, me, tx.clone()));
                }
                let line = Line {
                    chat: "100".into(),
                    id: "1".into(),
                    from_id: "100".into(),
                    from_name: "Charles".into(),
                    mine: false,
                    text: "The engine is ready.".into(),
                    at: 1_000,
                    media: Some(serde_json::json!({ "kind": "image", "mime": "image/jpeg" })),
                    ..Line::default()
                };
                let _ = tx.send(Heard::Said { chat: NewChat { id: "100".into(), name: "Charles".into(), kind: "direct".into(), ..NewChat::default() }, line: Box::new(line), count: true }).await;
                // What Telegram's messages hold beside words: a video served as it comes, with its thumbnail; a poll;
                // formatting, a link's preview and a bot's buttons; a service message in the group.
                let charles = NewChat { id: "100".into(), name: "Charles".into(), kind: "direct".into(), ..NewChat::default() };
                for line in stand_in_lines().into_iter().filter(|_| s.rich) {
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
                    for (chat, line) in [
                        (&forum, said("-400", "20", "Welcome, birders.", 1_500, json!({}))),
                        (&forum, said("-400", "21", "Charles created the topic “Sightings”", 1_550, json!({ "service": true, "topic": "21" }))),
                        (&forum, said("-400", "22", "A heron at the north pool.", 1_600, json!({ "topic": "21" }))),
                        (&channel, said("-500", "30", "Herons are back.", 1_700, json!({ "post": true, "views": 120, "comments": { "count": 2, "group": "-501" } }))),
                        // A post of two custom emoji and nothing else (G51).
                        (
                            &channel,
                            said(
                                "-500",
                                "31",
                                "🐦🌿",
                                1_750,
                                json!({ "post": true, "entities": [{ "kind": "emoji", "offset": 0, "length": 2, "id": "905" }, { "kind": "emoji", "offset": 2, "length": 2, "id": "906" }] }),
                            ),
                        ),
                    ] {
                        let _ = tx.send(Heard::Said { chat: chat.clone(), line: Box::new(line), count: false }).await;
                    }
                }
                while let Some(order) = orders.recv().await {
                    match order {
                        Order::Send { chat, text, done } => {
                            s.sent.lock().unwrap().push((chat.clone(), text.clone()));
                            let n = s.sent.lock().unwrap().len();
                            let _ = done.send(Ok(Line { chat, id: format!("s{n}"), from_id: "42".into(), from_name: "Ada".into(), mine: true, text, at: crate::now_ms(), ..Line::default() }));
                        }
                        Order::History { chat, done } => {
                            let _ = done.send(Ok(vec![Line {
                                chat: chat.clone(),
                                id: "0".into(),
                                from_id: chat,
                                from_name: "Charles".into(),
                                mine: false,
                                text: "An older message.".into(),
                                at: 500,
                                ..Line::default()
                            }]));
                        }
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
                        Order::Ask { what, done } => {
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
                                let _ = done.send(s.call_step(&what).await);
                                continue;
                            }
                            let answer = match what["do"].as_str() {
                                Some("download") => std::fs::write(what["path"].as_str().unwrap_or_default(), b"photo").map(|_| serde_json::json!({})).map_err(Error::from),
                                // A thumbnail Telegram will not give, as it often will not ("-503 Timeout").
                                Some("thumb") if what["id"] == "9" => Err(Error::Net("Telegram said no (rpc error -503: Timeout caused by upload.getFile).".into())),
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
                                    serde_json::json!({ "lines": s.asked.lock().unwrap().iter().filter(|a| a["schedule"].is_u64()).enumerate().map(|(i, a)| serde_json::json!({ "id": format!("sch{i}"), "at": a["schedule"].as_u64().unwrap_or(0) * 1000, "text": a["text"] })).collect::<Vec<_>>() }),
                                ),
                                Some("folders") => Ok(serde_json::json!({ "folders": [{ "id": 2, "title": "Birds", "include": ["-200"], "pinned": [], "exclude": [] }] })),
                                Some("pinned") => Ok(serde_json::json!({ "lines": [super::more::line_json(&stand_in_lines()[2])] })),
                                Some("contacts") => Ok(serde_json::json!({ "contacts": [{ "id": "100", "name": "Charles", "phone": "+15550002" }] })),
                                Some("resolve") => Ok(serde_json::json!({ "chat": { "id": "300", "name": "Grace", "kind": "direct" } })),
                                Some("press") => Ok(serde_json::json!({ "message": "Booked for four.", "alert": false })),
                                Some("forward") => Ok(
                                    serde_json::json!({ "lines": what["to"].as_array().into_iter().flatten().map(|to| serde_json::json!({ "chat": to, "id": format!("w{}", s.asked.lock().unwrap().len()), "from_id": "42", "mine": true, "text": "forwarded", "at": crate::now_ms(), "forwarded": true })).collect::<Vec<_>>() }),
                                ),
                                Some("vote") => {
                                    let mut poll = stand_in_lines()[1].clone();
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
                                    serde_json::json!({ "lines": [{ "chat": what["chat"], "id": "23", "from_id": "100", "from_name": "Charles", "mine": false, "text": "Two egrets too.", "at": 1_650, "extra": { "topic": what["topic"] } }] })
                                } else {
                                    serde_json::json!({ "lines": [{ "chat": what["chat"], "id": "18", "from_id": "100", "from_name": "Charles", "mine": false, "text": "An old sighting.", "at": 900 }] })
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
                                    { "chat": "-501", "id": "41", "from_id": "100", "from_name": "Charles", "mine": false, "text": "Lovely!", "at": 1_800 },
                                    { "chat": "-501", "id": "42", "from_id": "300", "from_name": "Grace", "mine": false, "text": "Where was this?", "at": 1_850, "quote": { "id": "41" } },
                                ] })),
                                Some("comment") => Ok(
                                    serde_json::json!({ "line": { "chat": "-501", "id": "43", "from_id": "42", "from_name": "Ada", "mine": true, "text": what["text"], "at": crate::now_ms(), "quote": what["quote"] } }),
                                ),
                                Some("older") => Ok(
                                    serde_json::json!({ "lines": [{ "chat": what["chat"], "id": "-1", "from_id": "100", "from_name": "Charles", "mine": false, "text": "From long ago.", "at": 100 }] }),
                                ),
                                Some("picture") => Ok(serde_json::json!({ "url": null })),
                                Some("send") => Ok(
                                    serde_json::json!({ "line": { "chat": what["chat"], "id": format!("f{}", s.asked.lock().unwrap().len()), "from_id": "42", "from_name": "Ada", "mine": true, "text": what["text"], "at": crate::now_ms(), "state": "sent", "media": what["file"]["kind"].as_str().map(|k| serde_json::json!({ "kind": k, "name": what["file"]["name"] })).or_else(|| what["sticker"].as_str().map(|_| serde_json::json!({ "kind": "sticker", "format": "webp", "emoji": "🐦" }))) } }),
                                ),
                                _ => Ok(serde_json::json!({})),
                            };
                            let _ = done.send(answer);
                        }
                    }
                }
                Ok(())
            }
        }
    }
}

/// A sign-in done: who the account is, and what to keep of it.
fn done(connected: &Connected, user: &grammers_client::peer::User, phone: &str) -> Went {
    let secret = connected.session.secret();
    connected.client.disconnect();
    connected.pool.abort();
    let handle = user.username().map(|u| format!("@{u}")).unwrap_or_else(|| phone.to_string());
    Went::Done { me: chat_id(user.id()), name: user.full_name(), handle, secret }
}

async fn run_real(c: &mut Connected, me: &str, tx: &mpsc::Sender<Heard>, orders: &mut mpsc::Receiver<Order>) -> Result<()> {
    use super::tg;
    if !c.client.is_authorized().await.map_err(net)? {
        let _ = tx.send(Heard::Gone("Telegram ended this sign-in (on the phone, under Devices, or because it was not used). Link the account again.".into())).await;
        return Ok(());
    }
    // The chats, newest first, with each one's last message, pinned, archived and muted as Telegram has them.
    let known = tg::Known::default();
    let mut dialogs = c.client.iter_dialogs();
    let (mut chats, mut lasts) = (Vec::new(), Vec::new());
    let mut presences = Vec::new();
    while let Some(dialog) = dialogs.next().await.map_err(net)? {
        let chat = tg::chat_of_dialog(&dialog, &known);
        presences.extend(tg::presence_of(dialog.peer()));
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
    // Each chat's newest, as it was before Demido connected: kept, not counted again.
    for (chat, line) in lasts {
        let _ = tx.send(Heard::Said { chat, line: Box::new(line), count: false }).await;
    }
    let updates = c.updates.take().ok_or_else(|| Error::Other("no updates".into()))?;
    let mut stream = c.client.stream_updates(updates, UpdatesConfiguration { catch_up: true }).await.map_err(net)?;
    let mut keep = tokio::time::interval(Duration::from_secs(30));
    // Every five minutes the counts are looked at again (the first look comes five minutes in: the chats were just read).
    let mut recount = tokio::time::interval_at(tokio::time::Instant::now() + RECOUNT, RECOUNT);
    recount.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            update = stream.next() => match update.map_err(net)? {
                Update::NewMessage(m) => {
                    let chat = m.peer().map(chat_of).unwrap_or(NewChat { id: chat_id(m.peer_id()), kind: "direct".into(), ..NewChat::default() });
                    if let Ok(Some(r)) = m.peer_ref().await { known.set_peer(chat.id.clone(), r); }
                    if let Some(p) = m.peer() { known.set_whole(chat.id.clone(), p.clone()); }
                    if let Some(p) = m.sender() {
                        known.whole_if_absent(chat_id(p.id()), p.clone());
                        if let Some(presence) = tg::presence_of(p) { let _ = tx.send(presence).await; }
                    }
                    let line = tg::line_of(&m, me, known.read_out(&chat.id));
                    let _ = tx.send(Heard::Said { chat, line: Box::new(line), count: true }).await;
                }
                Update::MessageEdited(m) => {
                    let line = tg::line_of(&m, me, 0);
                    let _ = tx.send(Heard::Edit { chat: line.chat.clone(), id: line.id.clone(), text: line.text.clone() }).await;
                    let _ = tx.send(Heard::Changed { chat: line.chat.clone(), id: line.id.clone(), media: line.media.clone(), extra: line.extra.clone() }).await;
                    let _ = tx.send(Heard::Reactions { chat: line.chat, id: line.id, reactions: line.reactions }).await;
                }
                Update::MessageDeleted(d) => {
                    let ids: Vec<String> = d.messages().iter().map(|i| i.to_string()).collect();
                    match d.channel_id() {
                        Some(channel) => for id in ids {
                            let _ = tx.send(Heard::Deleted { chat: chat_id(PeerId::channel_unchecked(channel)), id }).await;
                        },
                        None => { let _ = tx.send(Heard::DeletedAnywhere { ids }).await; }
                    }
                }
                Update::Raw(raw) => {
                    for heard in tg::heard_raw(&raw.raw, &known, me) {
                        let _ = tx.send(heard).await;
                    }
                }
                _ => {}
            },
            order = orders.recv() => match order {
                // Every order runs on its own, beside the loop (DECISIONS G32): a slow one (a channel's history,
                // a file Telegram is slow to give) keeps nothing else waiting, and the loop always reads updates.
                Some(Order::Send { chat, text, done }) => {
                    let (client, known, me) = (c.client.clone(), known.clone(), me.to_string());
                    tokio::spawn(async move {
                        let went = match known.peer(&chat) {
                            Ok(peer) => client.send_message(peer, text.as_str()).await.map(|m| tg::line_of(&m, &me, 0)).map_err(net),
                            Err(e) => Err(e),
                        };
                        let _ = done.send(went);
                    });
                }
                Some(Order::History { chat, done }) => {
                    let (client, known, me) = (c.client.clone(), known.clone(), me.to_string());
                    tokio::spawn(async move {
                        let went = match known.peer(&chat) {
                            Ok(peer) => {
                                let up_to = known.read_out(&chat);
                                let mut messages = client.iter_messages(peer).limit(50);
                                let mut lines = Vec::new();
                                loop {
                                    match messages.next().await {
                                        Ok(Some(m)) => lines.push(tg::line_of(&m, &me, up_to)),
                                        Ok(None) => break Ok(lines.into_iter().rev().collect()),
                                        Err(e) => break Err(net(e)),
                                    }
                                }
                            }
                            Err(e) => Err(e),
                        };
                        let _ = done.send(went);
                    });
                }
                Some(Order::Tell { .. }) => {}
                Some(Order::SignOut { done }) => {
                    let _ = c.client.sign_out().await;
                    let _ = done.send(());
                    return Ok(());
                }
                Some(Order::Ask { what, done }) if tg::alone(&what) => {
                    let chat = what["chat"].as_str().or(what["who"].as_str()).unwrap_or_default().to_string();
                    let who = what["id"].as_str().unwrap_or_default().to_string();
                    let (client, peer, whole, docs) = (c.client.clone(), known.peer_opt(&chat), known.whole(&who), known.docs.clone());
                    tokio::spawn(async move { let _ = done.send(tg::ask_alone(client, peer, whole, docs, what).await); });
                }
                Some(Order::Ask { what, done }) => {
                    let (client, known, me) = (c.client.clone(), known.clone(), me.to_string());
                    tokio::spawn(async move { let _ = done.send(tg::ask(&client, &known, &me, &what).await); });
                }
                Some(Order::Fetch { what, chunks }) => {
                    let chat = what["chat"].as_str().unwrap_or_default();
                    match (known.peer_opt(chat), what["id"].as_str().and_then(|i| i.parse::<i32>().ok())) {
                        (Some(peer), Some(id)) => { tokio::spawn(tg::fetch(c.client.clone(), peer, id, what["from"].as_u64().unwrap_or(0), chunks)); }
                        _ => { let _ = chunks.send(Err(Error::Invalid("Demido does not know this chat at Telegram yet.".into()))).await; }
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
