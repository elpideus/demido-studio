//! Voice calls through the person's WhatsApp, one to one (DECISIONS G42, research note 40). The helper carries
//! the call (`whatsapp-rust`'s calls, with WhatsApp's own codec); the core keeps which calls are ringing or going,
//! tells every window (`linked.call`), and carries the voices between the helper and the window that answered:
//! the person's microphone in and the other side out, as 16 kHz mono 16-bit PCM over a WebSocket, 60 ms a frame
//! toward WhatsApp. A call that ends leaves a line in its chat, as WhatsApp's apps show one.

use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use utoipa::ToSchema;

use super::{Heard, Line, Linked, NewChat, Order};
use crate::{Error, Result, now_ms};

/// The bytes of one frame toward WhatsApp: 960 samples of 16-bit PCM, 60 ms at 16 kHz.
pub const FRAME_BYTES: usize = 960 * 2;

/// A call ringing or going, as the window shows it.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Call {
    pub account: String,
    pub id: String,
    /// The chat of the one on the other side.
    pub chat: String,
    pub name: String,
    /// `ringing` (someone calls the person), `calling` (the person calls), `connected`, `ended`.
    pub state: String,
    pub incoming: bool,
    /// The other side asked for video; Demido answers with voice only.
    pub video: bool,
    pub at: i64,
    pub connected_at: Option<i64>,
    pub muted: bool,
    /// Why it ended: declined, hung up, missed, taken on another device.
    pub why: Option<String>,
}

/// A call Demido knows, and the other side's voice, for the window that carries it.
pub(crate) struct Going {
    pub call: Call,
    pub voice: broadcast::Sender<Vec<u8>>,
}

/// What the helper said of a call.
#[derive(Debug)]
pub enum Said {
    Ringing { from: Vec<String>, name: Option<String>, video: bool, at: i64 },
    State { state: String, why: Option<String> },
    Missed { from: Vec<String> },
    Elsewhere,
}

impl Linked {
    fn calls_held(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<(String, String), Going>> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The calls ringing or going now, on every account.
    pub fn calls_now(&self) -> Vec<Call> {
        let mut all: Vec<Call> = self.calls_held().values().map(|g| g.call.clone()).collect();
        all.sort_by_key(|c| c.at);
        all
    }

    fn call_of(&self, id: &str, call: &str) -> Result<Call> {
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

    fn told(&self, id: &str, call: &Call) {
        self.events.tell("linked.call", Some(id), serde_json::to_value(call).unwrap_or_default());
    }

    /// The person calls someone, by their chat.
    pub async fn call(&self, id: &str, chat: &str) -> Result<Call> {
        self.whatsapp_calls(id)?;
        if !chat.ends_with("@s.whatsapp.net") && !chat.ends_with("@lid") {
            return Err(Error::Invalid("Only a person is called from here, not a group.".into()));
        }
        if !self.calls_now().is_empty() {
            return Err(Error::Invalid("There is a call already: end it first.".into()));
        }
        let answer = self.ask(id, json!({ "do": "call", "chat": chat }), Duration::from_secs(30)).await?;
        let call_id = answer["call"].as_str().ok_or_else(|| Error::Net("WhatsApp gave the call no id.".into()))?.to_string();
        let name = self.name_of(id, &[chat.to_string()])?.unwrap_or_else(|| chat.split('@').next().unwrap_or(chat).to_string());
        let call = Call {
            account: id.into(),
            id: call_id.clone(),
            chat: chat.into(),
            name,
            state: "calling".into(),
            incoming: false,
            video: false,
            at: now_ms(),
            connected_at: None,
            muted: false,
            why: None,
        };
        let (voice, _) = broadcast::channel(64);
        self.calls_held().insert((id.into(), call_id), Going { call: call.clone(), voice });
        self.events.append("linked.called", Some(id), json!({ "incoming": false }))?;
        self.told(id, &call);
        Ok(call)
    }

    /// The person answers a call ringing.
    pub async fn answer_call(&self, id: &str, call: &str) -> Result<Call> {
        let c = self.call_of(id, call)?;
        if c.state != "ringing" {
            return Err(Error::Invalid("That call is not ringing.".into()));
        }
        self.ask(id, json!({ "do": "call_accept", "call": call }), Duration::from_secs(30)).await?;
        self.call_of(id, call)
    }

    /// The person declines a call ringing.
    pub async fn decline_call(&self, id: &str, call: &str) -> Result<()> {
        self.call_of(id, call)?;
        self.ask(id, json!({ "do": "call_decline", "call": call }), Duration::from_secs(30)).await.map(|_| ())
    }

    /// The person hangs up, or stops calling.
    pub async fn hang_up(&self, id: &str, call: &str) -> Result<()> {
        self.call_of(id, call)?;
        let went = self.ask(id, json!({ "do": "call_hangup", "call": call }), Duration::from_secs(30)).await;
        // Ended here whatever WhatsApp answered: the person asked for it.
        self.call_said(id, call, Said::State { state: "ended".into(), why: Some("you hung up".into()) })?;
        went.map(|_| ())
    }

    /// The person's microphone muted in a call, or not.
    pub async fn mute_call(&self, id: &str, call: &str, muted: bool) -> Result<Call> {
        self.call_of(id, call)?;
        self.ask(id, json!({ "do": "call_mute", "call": call, "muted": muted }), Duration::from_secs(10)).await?;
        let mut held = self.calls_held();
        let going = held.get_mut(&(id.to_string(), call.to_string())).ok_or_else(|| Error::NotFound("There is no such call now.".into()))?;
        going.call.muted = muted;
        let c = going.call.clone();
        drop(held);
        self.told(id, &c);
        Ok(c)
    }

    /// What the helper said of a call (`heard`).
    pub(super) fn call_said(&self, id: &str, call: &str, said: Said) -> Result<()> {
        let key = (id.to_string(), call.to_string());
        let now = now_ms();
        let changed = match said {
            Said::Ringing { from, name, video, at } => {
                let chat = self.chat_of_ids(id, &from)?;
                let name = self.name_of(id, &from)?.or(name.filter(|n| !n.trim().is_empty())).unwrap_or_else(|| chat.split('@').next().unwrap_or(&chat).to_string());
                let call = Call { account: id.into(), id: call.into(), chat, name, state: "ringing".into(), incoming: true, video, at, connected_at: None, muted: false, why: None };
                let (voice, _) = broadcast::channel(64);
                self.calls_held().insert(key.clone(), Going { call: call.clone(), voice });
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
                        Call { account: id.into(), id: call.into(), chat, name, state: "ringing".into(), incoming: true, video: false, at: now, connected_at: None, muted: false, why: None }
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
        let text = match (seconds, c.incoming, c.why.as_deref()) {
            (Some(s), _, _) => format!("Voice call · {}", if s < 60 { format!("{s} s") } else { format!("{} min", (s + 30) / 60) }),
            (None, true, Some("declined")) => "Voice call declined".to_string(),
            (None, true, Some("taken on another device")) => "Voice call, answered on another device".to_string(),
            (None, true, _) => "Missed voice call".to_string(),
            (None, false, _) => "Voice call, not answered".to_string(),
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

    /// A frame of the person's voice for a call going, unanswered.
    pub(super) async fn call_say(&self, id: &str, call: &str, frame: &[u8]) -> Result<()> {
        use base64::Engine;
        let orders = self.lock().orders.get(id).cloned().ok_or_else(|| Error::Invalid("The account is not connected now.".into()))?;
        let pcm = base64::engine::general_purpose::STANDARD.encode(frame);
        orders.send(Order::Tell { what: json!({ "do": "call_audio", "call": call, "pcm": pcm }) }).await.map_err(|_| Error::Invalid("The account is not connected now.".into()))
    }

    /// The window that carries a call: the person's microphone in (16 kHz mono 16-bit PCM, any length a
    /// message), the other side's voice out (60 ms a message), until the call ends or the window goes.
    pub async fn call_voice(&self, mut socket: WebSocket, id: String, call: String) {
        let Some(mut voice) = self.calls_held().get(&(id.clone(), call.clone())).map(|g| g.voice.subscribe()) else {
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
                            if self.call_say(&id, &call, &frame).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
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
        "call_audio" => {
            use base64::Engine;
            let pcm = base64::engine::general_purpose::STANDARD.decode(v["pcm"].as_str()?).ok()?;
            return Some(Heard::CallVoice { call, pcm });
        }
        _ => return None,
    };
    Some(Heard::Call { call, said })
}
