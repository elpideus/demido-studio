//! Voice calls through the person's WhatsApp, one to one (DECISIONS G42, research note 40). The helper carries
//! the call (`whatsapp-rust`'s calls, with WhatsApp's own codec); the core keeps which calls are ringing or going,
//! tells every window (`linked.call`), and carries the voices between the helper and the window that answered:
//! the person's microphone in and the other side out, as 16 kHz mono 16-bit PCM over a WebSocket, 60 ms a frame
//! toward WhatsApp. A call that ends leaves a line in its chat, as WhatsApp's apps show one.
//!
//! Video (DECISIONS G46): WhatsApp's pictures are H.264 Constrained Baseline, which the helper carries untouched.
//! The window encodes the person's camera and decodes the other side's (WebCodecs); the core carries each picture
//! between them over a second WebSocket, as it carries the voices.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};
use utoipa::ToSchema;

pub use super::tgcalls::CallKey;
use super::{Heard, Line, Linked, NewChat};
use crate::{Error, Result, now_ms};

/// The bytes of one frame toward WhatsApp: 960 samples of 16-bit PCM, 60 ms at 16 kHz.
pub const FRAME_BYTES: usize = 960 * 2;

/// How long a call goes on with no window carrying it: enough for a page that is loaded again, or for another window to
/// take it, and no longer, since the other side hears nothing meanwhile.
const ALONE: Duration = Duration::from_secs(12);

/// A call ringing or going, as the window shows it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Call {
    pub account: String,
    /// `whatsapp` or `telegram`: who carries the call.
    pub service: String,
    pub id: String,
    /// The chat of the one on the other side.
    pub chat: String,
    pub name: String,
    /// `ringing` (someone calls the person), `calling` (the person calls), `connected`, `ended`.
    pub state: String,
    pub incoming: bool,
    /// A video call: asked for as one, by either side, or turned into one.
    pub video: bool,
    pub at: i64,
    pub connected_at: Option<i64>,
    pub muted: bool,
    /// The person's camera is on.
    pub camera: bool,
    /// The other side's camera: `off`, `on`, `paused`, `asked` (they ask to turn the call to video) or `declined`
    /// (they said no to the person's asking).
    pub their_camera: String,
    /// What went wrong while the call went on, if something did: its connection failing.
    pub problem: Option<String>,
    /// A window carries its sound now. False while none has it yet, and after the one that had it went away.
    pub window: bool,
    /// Why it ended: declined, hung up, missed, taken on another device.
    pub why: Option<String>,
    /// A Telegram call's own state (G49): what Telegram says of it (`tg::phone_call_json`: its access hash, the key
    /// exchange's public values, where to connect) and the key's emojis once the window has them.
    #[schema(value_type = Option<Object>)]
    pub telegram: Option<Value>,
}

impl Call {
    /// A call that rings (someone calls the person) or that the person makes.
    pub(super) fn new(account: &str, id: &str, chat: String, name: String, incoming: bool, video: bool, at: i64) -> Call {
        Call {
            account: account.into(),
            service: "whatsapp".into(),
            id: id.into(),
            chat,
            name,
            state: if incoming { "ringing" } else { "calling" }.into(),
            incoming,
            video,
            at,
            connected_at: None,
            muted: false,
            camera: false,
            their_camera: if video && incoming { "on".into() } else { "off".into() },
            problem: None,
            window: false,
            why: None,
            telegram: None,
        }
    }
}

/// A call Demido knows, and the other side's voice and pictures, for the window that carries it.
pub(crate) struct Going {
    pub call: Call,
    pub voice: broadcast::Sender<Vec<u8>>,
    /// Each picture as `[keyframe 0 or 1][orientation 0 to 3]` then one H.264 access unit, Annex B.
    pub pictures: broadcast::Sender<Vec<u8>>,
    /// A Telegram call's signaling from the other side (G49), for the window that runs it.
    pub signals: broadcast::Sender<Vec<u8>>,
    /// Signaling that came before that window listened: given to it first, in order.
    pub early: Vec<Vec<u8>>,
    /// How often a window has taken it. The one that took it last carries it; one before sees this move on, and stops.
    pub turn: watch::Sender<u64>,
}

/// One window carrying one call, for as long as this is kept: however its socket ends, a sign-in taken away included, the
/// call hears that the window is gone.
pub(super) struct Carrying {
    linked: Arc<Linked>,
    id: String,
    call: String,
    pub turn: u64,
    /// Moves on when another window takes the call; closed when the call is over.
    pub moved: watch::Receiver<u64>,
}

impl Drop for Carrying {
    fn drop(&mut self) {
        let (linked, id, call, turn) = (self.linked.clone(), std::mem::take(&mut self.id), std::mem::take(&mut self.call), self.turn);
        if let Ok(now) = tokio::runtime::Handle::try_current() {
            now.spawn(async move { linked.call_left(&id, &call, turn, ALONE).await });
        }
    }
}

impl Carrying {
    /// Waits until this window no longer carries the call, and says why, for the window: `taken` by another, or `ended`.
    pub async fn over(&mut self) -> Message {
        let why = if self.moved.changed().await.is_ok() { "taken" } else { "ended" };
        Message::Text(json!({ "type": why }).to_string().into())
    }
}

impl Going {
    pub(super) fn new(call: Call) -> Going {
        Going { call, voice: broadcast::channel(64).0, pictures: broadcast::channel(32).0, signals: broadcast::channel(256).0, early: Vec::new(), turn: watch::channel(0).0 }
    }
}

/// What the helper said of a call.
#[derive(Clone, Debug)]
pub enum Said {
    Ringing {
        from: Vec<String>,
        name: Option<String>,
        video: bool,
        at: i64,
    },
    State {
        state: String,
        why: Option<String>,
    },
    Missed {
        from: Vec<String>,
    },
    Elsewhere,
    /// The other side's camera: on, off, paused, asked, declined.
    Video(String),
    /// Something went wrong with the call's connection.
    Problem(String),
}

impl Linked {
    pub(super) fn calls_held(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<(String, String), Going>> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The calls ringing or going now, on every account.
    pub fn calls_now(&self) -> Vec<Call> {
        let mut all: Vec<Call> = self.calls_held().values().map(|g| g.call.clone()).collect();
        all.sort_by_key(|c| c.at);
        all
    }

    pub(super) fn call_of(&self, id: &str, call: &str) -> Result<Call> {
        self.calls_held().get(&(id.to_string(), call.to_string())).map(|g| g.call.clone()).ok_or_else(|| Error::NotFound("There is no such call now.".into()))
    }

    fn whatsapp_calls(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "whatsapp" => Ok(()),
            _ => Err(Error::Invalid("Calls are WhatsApp's here, for now.".into())),
        }
    }

    /// The chat a caller's ids name: one Demido keeps, else their number's, else the first.
    fn chat_of_ids(&self, id: &str, ids: &[String]) -> Result<String> {
        let chats = self.chats(id)?;
        Ok(ids.iter().find(|i| chats.iter().any(|c| &c.id == *i)).or_else(|| ids.iter().find(|i| i.ends_with("@s.whatsapp.net"))).or(ids.first()).cloned().unwrap_or_default())
    }

    pub(super) fn told(&self, id: &str, call: &Call) {
        self.events.tell("linked.call", Some(id), serde_json::to_value(call).unwrap_or_default());
    }

    /// The person calls someone, by their chat; with the camera on, a video call. A Telegram call needs the hash
    /// of the window's half of the key (G49).
    pub async fn call(&self, id: &str, chat: &str, video: bool, key: &CallKey) -> Result<Call> {
        if self.get(id)?.service == "telegram" {
            return self.tg_call(id, chat, video, key).await;
        }
        self.whatsapp_calls(id)?;
        if !chat.ends_with("@s.whatsapp.net") && !chat.ends_with("@lid") {
            return Err(Error::Invalid("Only a person is called from here, not a group.".into()));
        }
        if !self.calls_now().is_empty() {
            return Err(Error::Invalid("There is a call already: end it first.".into()));
        }
        let answer = self.ask(id, json!({ "do": "call", "chat": chat, "video": video }), Duration::from_secs(30)).await?;
        let call_id = answer["call"].as_str().ok_or_else(|| Error::Net("WhatsApp gave the call no id.".into()))?.to_string();
        let name = self.name_of(id, &[chat.to_string()])?.unwrap_or_else(|| chat.split('@').next().unwrap_or(chat).to_string());
        let mut call = Call::new(id, &call_id, chat.into(), name, false, video, now_ms());
        call.camera = video;
        self.calls_held().insert((id.into(), call_id), Going::new(call.clone()));
        self.events.append("linked.called", Some(id), json!({ "incoming": false }))?;
        self.told(id, &call);
        Ok(call)
    }

    /// The person answers a call ringing; a video call with their camera on, or with voice only.
    pub async fn answer_call(&self, id: &str, call: &str, video: bool, key: &CallKey) -> Result<Call> {
        let c = self.call_of(id, call)?;
        if c.state != "ringing" {
            return Err(Error::Invalid("That call is not ringing.".into()));
        }
        if c.service == "telegram" {
            return self.tg_answer(id, call, video, key).await;
        }
        let camera = video && c.video;
        self.ask(id, json!({ "do": "call_accept", "call": call, "video": camera }), Duration::from_secs(30)).await?;
        self.changed(id, call, |c| c.camera = camera)
    }

    /// The person's camera on in a call going, or off. On in a voice call asks the other side to turn it to video,
    /// or says yes to their asking.
    pub async fn camera(&self, id: &str, call: &str, on: bool) -> Result<Call> {
        let c = self.call_of(id, call)?;
        if c.state != "connected" && c.state != "calling" && c.state != "connecting" {
            return Err(Error::Invalid("The camera goes on in a call going.".into()));
        }
        // A Telegram call's camera is the window's own, in its WebRTC connection (G49).
        if c.service == "telegram" {
            return self.changed(id, call, |c| {
                c.camera = on;
                c.video |= on;
            });
        }
        self.ask(id, json!({ "do": "call_camera", "call": call, "on": on }), Duration::from_secs(20)).await?;
        self.changed(id, call, |c| {
            c.camera = on;
            if on {
                c.video = true;
                if c.their_camera == "asked" {
                    c.their_camera = "on".into();
                }
            }
        })
    }

    /// A call changed here, and every window told.
    pub(super) fn changed(&self, id: &str, call: &str, change: impl FnOnce(&mut Call)) -> Result<Call> {
        let mut held = self.calls_held();
        let going = held.get_mut(&(id.to_string(), call.to_string())).ok_or_else(|| Error::NotFound("There is no such call now.".into()))?;
        change(&mut going.call);
        let c = going.call.clone();
        drop(held);
        self.told(id, &c);
        Ok(c)
    }

    /// The person declines a call ringing.
    pub async fn decline_call(&self, id: &str, call: &str) -> Result<()> {
        if self.call_of(id, call)?.service == "telegram" {
            return self.tg_end(id, call, "busy", "declined").await;
        }
        self.ask(id, json!({ "do": "call_decline", "call": call }), Duration::from_secs(30)).await.map(|_| ())
    }

    /// The person hangs up, or stops calling.
    pub async fn hang_up(&self, id: &str, call: &str) -> Result<()> {
        self.end_call(id, call, "you hung up").await
    }

    async fn end_call(&self, id: &str, call: &str, why: &str) -> Result<()> {
        if self.call_of(id, call)?.service == "telegram" {
            return self.tg_end(id, call, "hangup", why).await;
        }
        let went = self.ask(id, json!({ "do": "call_hangup", "call": call }), Duration::from_secs(30)).await;
        // Ended here whatever WhatsApp answered: the person asked for it, or nobody is there any more.
        self.call_said(id, call, Said::State { state: "ended".into(), why: Some(why.into()) })?;
        went.map(|_| ())
    }

    /// A window takes a call: it carries it from now on, and the one that did before gives it up. None: there is no such
    /// call any more.
    pub(super) fn call_taken(self: &Arc<Self>, id: &str, call: &str) -> Option<Carrying> {
        let mut held = self.calls_held();
        let going = held.get_mut(&(id.to_string(), call.to_string()))?;
        going.turn.send_modify(|n| *n += 1);
        let moved = going.turn.subscribe();
        let turn = *moved.borrow();
        going.call.window = true;
        let now = going.call.clone();
        drop(held);
        self.told(id, &now);
        Some(Carrying { linked: self.clone(), id: id.into(), call: call.into(), turn, moved })
    }

    /// The window that carried a call is gone. A page that was loaded again comes back to it in a moment, and another
    /// window may take it; when none has by `wait`, it is hung up: nobody is left talking to an empty room.
    pub(super) async fn call_left(&self, id: &str, call: &str, turn: u64, wait: Duration) {
        let key = (id.to_string(), call.to_string());
        let left = {
            let mut held = self.calls_held();
            held.get_mut(&key).filter(|g| *g.turn.borrow() == turn).map(|g| {
                g.call.window = false;
                g.call.clone()
            })
        };
        let Some(left) = left else { return };
        self.told(id, &left);
        tokio::time::sleep(wait).await;
        if self.calls_held().get(&key).is_some_and(|g| *g.turn.borrow() == turn) {
            let _ = self.end_call(id, call, "its window was closed").await;
        }
    }

    /// An account's calls are over with what carried them. One that stayed would ring for good: nobody could be called any
    /// more, and Telegram's calls would be answered as busy.
    pub(super) fn calls_over(&self, id: &str) {
        let over: Vec<String> = self.calls_held().keys().filter(|(account, _)| account == id).map(|(_, call)| call.clone()).collect();
        for call in over {
            if let Err(e) = self.call_said(id, &call, Said::State { state: "ended".into(), why: Some("its connection ended".into()) }) {
                tracing::warn!("a call that ended with its connection left no line in its chat: {e}");
            }
        }
    }

    /// The person's microphone muted in a call, or not.
    pub async fn mute_call(&self, id: &str, call: &str, muted: bool) -> Result<Call> {
        if self.call_of(id, call)?.service == "telegram" {
            return self.changed(id, call, |c| c.muted = muted);
        }
        self.ask(id, json!({ "do": "call_mute", "call": call, "muted": muted }), Duration::from_secs(10)).await?;
        self.changed(id, call, |c| c.muted = muted)
    }

    /// What the helper said of a call (`heard`).
    pub(super) fn call_said(&self, id: &str, call: &str, said: Said) -> Result<()> {
        let key = (id.to_string(), call.to_string());
        let now = now_ms();
        let changed = match said {
            Said::Ringing { from, name, video, at } => {
                let chat = self.chat_of_ids(id, &from)?;
                let name = self.name_of(id, &from)?.or(name.filter(|n| !n.trim().is_empty())).unwrap_or_else(|| chat.split('@').next().unwrap_or(&chat).to_string());
                let call = Call::new(id, call, chat, name, true, video, at);
                self.calls_held().insert(key.clone(), Going::new(call.clone()));
                self.events.append("linked.called", Some(id), json!({ "incoming": true }))?;
                Some(call)
            }
            Said::State { state, why } => {
                let mut held = self.calls_held();
                let Some(going) = held.get_mut(&key) else { return Ok(()) };
                if going.call.state == "ended" {
                    return Ok(());
                }
                going.call.state = state.clone();
                going.call.why = why;
                if state == "connected" && going.call.connected_at.is_none() {
                    going.call.connected_at = Some(now);
                }
                Some(going.call.clone())
            }
            Said::Missed { from } => {
                let mut c = match self.calls_held().get(&key) {
                    Some(g) => g.call.clone(),
                    None => {
                        let chat = self.chat_of_ids(id, &from)?;
                        let name = self.name_of(id, &from)?.unwrap_or_default();
                        Call::new(id, call, chat, name, true, false, now)
                    }
                };
                c.state = "ended".into();
                c.why = Some("missed".into());
                Some(c)
            }
            Said::Elsewhere => {
                let mut held = self.calls_held();
                let Some(going) = held.get_mut(&key) else { return Ok(()) };
                going.call.state = "ended".into();
                going.call.why = Some("taken on another device".into());
                Some(going.call.clone())
            }
            Said::Video(state) => {
                let mut held = self.calls_held();
                let Some(going) = held.get_mut(&key) else { return Ok(()) };
                if state == "on" || state == "asked" {
                    going.call.video = true;
                }
                going.call.their_camera = state;
                Some(going.call.clone())
            }
            Said::Problem(text) => {
                let mut held = self.calls_held();
                let Some(going) = held.get_mut(&key) else { return Ok(()) };
                going.call.problem = Some(text);
                Some(going.call.clone())
            }
        };
        let Some(c) = changed else { return Ok(()) };
        self.told(id, &c);
        if c.state == "ended" {
            // Its voice ends with it; its line stays in the chat.
            self.calls_held().remove(&key);
            self.call_line(id, &c, now)?;
        }
        Ok(())
    }

    /// The line a call leaves in its chat, as WhatsApp's apps show it; a call missed counts as unread.
    fn call_line(&self, id: &str, c: &Call, now: i64) -> Result<()> {
        if c.chat.is_empty() {
            return Ok(());
        }
        let seconds = c.connected_at.map(|t| (now - t).max(0) / 1000);
        let missed = c.incoming && seconds.is_none() && c.why.as_deref() != Some("taken on another device");
        if missed {
            self.events.append("linked.missed", Some(id), json!({ "chat": c.chat, "video": c.video }))?;
        }
        let (kind, lower) = if c.video { ("Video call", "video call") } else { ("Voice call", "voice call") };
        let text = match (seconds, c.incoming, c.why.as_deref()) {
            (Some(s), _, _) => format!("{kind} · {}", if s < 60 { format!("{s} s") } else { format!("{} min", (s + 30) / 60) }),
            (None, true, Some("declined")) => format!("{kind} declined"),
            (None, true, Some("taken on another device")) => format!("{kind}, answered on another device"),
            (None, true, _) => format!("Missed {lower}"),
            (None, false, _) => format!("{kind}, not answered"),
        };
        let line = Line {
            chat: c.chat.clone(),
            id: format!("call-{}", c.id),
            from_id: if c.incoming { c.chat.clone() } else { String::new() },
            from_name: if c.incoming { c.name.clone() } else { String::new() },
            mine: !c.incoming,
            text,
            at: c.at,
            extra: Some(json!({ "service": true, "call": { "incoming": c.incoming, "seconds": seconds, "missed": missed, "video": c.video } })),
            ..Line::default()
        };
        self.heard(id, Heard::Said { chat: NewChat { id: c.chat.clone(), name: c.name.clone(), kind: "direct".into(), weak: true, ..NewChat::default() }, line: Box::new(line), count: missed })
    }

    /// The other side's voice, as the helper heard it, for the window that carries the call.
    pub(super) fn call_heard_voice(&self, id: &str, call: &str, pcm: Vec<u8>) {
        if let Some(going) = self.calls_held().get(&(id.to_string(), call.to_string())) {
            let _ = going.voice.send(pcm);
        }
    }

    /// A picture of the other side's camera, as the helper heard it, for the window that carries the call.
    pub(super) fn call_heard_picture(&self, id: &str, call: &str, picture: Vec<u8>) {
        if let Some(going) = self.calls_held().get(&(id.to_string(), call.to_string())) {
            let _ = going.pictures.send(picture);
        }
    }

    /// Something said to the helper about a call going, unanswered.
    fn call_tell(&self, id: &str, what: Value) -> Result<()> {
        self.tell_connection(id, what)
    }

    /// A frame of the person's voice for a call going, unanswered.
    pub(super) fn call_say(&self, id: &str, call: &str, frame: &[u8]) -> Result<()> {
        use base64::Engine;
        let pcm = base64::engine::general_purpose::STANDARD.encode(frame);
        self.call_tell(id, json!({ "do": "call_audio", "call": call, "pcm": pcm }))
    }

    /// A picture of the person's camera for a call going, as the window sends it (`[keyframe 0 or 1]` then one
    /// access unit), unanswered.
    pub(super) fn call_show(&self, id: &str, call: &str, picture: &[u8]) -> Result<()> {
        use base64::Engine;
        let Some((key, au)) = picture.split_first() else { return Ok(()) };
        let au = base64::engine::general_purpose::STANDARD.encode(au);
        self.call_tell(id, json!({ "do": "call_video", "call": call, "au": au, "key": *key == 1 }))
    }

    /// The window that carries a call: the person's microphone in (16 kHz mono 16-bit PCM, any length a
    /// message), the other side's voice out (60 ms a message), until the call ends, another window takes it, or the
    /// window goes (`call_left`).
    pub async fn call_voice(self: Arc<Self>, mut socket: WebSocket, id: String, call: String) {
        let voice = self.calls_held().get(&(id.clone(), call.clone())).map(|g| g.voice.subscribe());
        let (Some(mut voice), Some(mut carrying)) = (voice, self.call_taken(&id, &call)) else {
            let _ = socket.send(Message::Text(json!({ "type": "ended" }).to_string().into())).await;
            return;
        };
        let mut held: Vec<u8> = Vec::with_capacity(FRAME_BYTES * 2);
        loop {
            tokio::select! {
                from_window = socket.recv() => match from_window {
                    Some(Ok(Message::Binary(sound))) => {
                        held.extend_from_slice(&sound);
                        while held.len() >= FRAME_BYTES {
                            let frame: Vec<u8> = held.drain(..FRAME_BYTES).collect();
                            if self.call_say(&id, &call, &frame).is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
                why = carrying.over() => {
                    let _ = socket.send(why).await;
                    break;
                }
                heard = voice.recv() => match heard {
                    Ok(pcm) => {
                        if socket.send(Message::Binary(pcm.into())).await.is_err() {
                            break;
                        }
                    }
                    // A window that fell behind skips what it missed: a call is live.
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        let _ = socket.send(Message::Text(json!({ "type": "ended" }).to_string().into())).await;
                        break;
                    }
                },
            }
        }
    }

    /// The window that carries a video call's pictures: the person's camera in (each message `[keyframe 0 or 1]`
    /// then one H.264 access unit, Annex B), the other side's out (`[keyframe][orientation]` then the access unit),
    /// until the call ends or the window goes. A window that falls behind skips pictures, never the call.
    pub async fn call_pictures(&self, mut socket: WebSocket, id: String, call: String) {
        let Some(mut pictures) = self.calls_held().get(&(id.clone(), call.clone())).map(|g| g.pictures.subscribe()) else {
            let _ = socket.send(Message::Text(json!({ "type": "ended" }).to_string().into())).await;
            return;
        };
        loop {
            tokio::select! {
                from_window = socket.recv() => match from_window {
                    Some(Ok(Message::Binary(picture))) => {
                        if self.call_show(&id, &call, &picture).is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
                heard = pictures.recv() => match heard {
                    Ok(picture) => {
                        if socket.send(Message::Binary(picture.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        let _ = socket.send(Message::Text(json!({ "type": "ended" }).to_string().into())).await;
                        break;
                    }
                },
            }
        }
    }
}

/// The helper's words for a call, as the store hears them.
pub(super) fn heard_of(v: &Value) -> Option<Heard> {
    let ids = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
    let call = v["call"].as_str()?.to_string();
    let said = match v["event"].as_str()? {
        "call_incoming" => Said::Ringing { from: ids("from"), name: v["name"].as_str().map(str::to_string), video: v["video"] == true, at: v["at"].as_i64().unwrap_or_else(now_ms) },
        "call_state" => Said::State { state: v["state"].as_str()?.to_string(), why: v["why"].as_str().map(str::to_string) },
        "call_missed" => Said::Missed { from: ids("from") },
        "call_elsewhere" => Said::Elsewhere,
        "call_video_state" => Said::Video(v["state"].as_str()?.to_string()),
        "call_problem" => Said::Problem(v["text"].as_str().unwrap_or("the call's connection failed").to_string()),
        "call_video" => {
            use base64::Engine;
            let au = base64::engine::general_purpose::STANDARD.decode(v["au"].as_str()?).ok()?;
            let mut picture = Vec::with_capacity(au.len() + 2);
            picture.push(u8::from(v["key"] == true));
            picture.push(v["orientation"].as_u64().unwrap_or(0).min(3) as u8);
            picture.extend_from_slice(&au);
            return Some(Heard::CallPicture { call, picture });
        }
        "call_audio" => {
            use base64::Engine;
            let pcm = base64::engine::general_purpose::STANDARD.decode(v["pcm"].as_str()?).ok()?;
            return Some(Heard::CallVoice { call, pcm });
        }
        _ => return None,
    };
    Some(Heard::Call { call, said })
}
