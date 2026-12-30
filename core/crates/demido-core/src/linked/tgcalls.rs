//! Calls through the person's Telegram, one to one, voice and video (DECISIONS G49, research note 68), as
//! Telegram Web A makes them (Ajaxy/telegram-tt, GPL-3.0): the window that starts or answers a call runs it, with
//! Telegram Web A's own code ported to Demido's window (`apps/web/src/features/messages/tgcalls`): the key exchange
//! (Diffie-Hellman over Telegram's 2048-bit prime, the key's emojis), the signaling channel (encrypted end to end
//! with the call's key, over a small SCTP of its own) and the call itself (WebRTC, with Telegram's TURN servers).
//!
//! The core only relays: the steps of the key exchange as the window gives them (phone.requestCall, acceptCall,
//! confirmCall), what Telegram says of the call (`updatePhoneCall`), the signaling both ways (sendSignalingData,
//! `updatePhoneCallSignalingData`, over a WebSocket to that window), and the end (discardCall). It never holds the
//! call's key or hears the call: the private halves of the key stay in the window.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use utoipa::ToSchema;

use super::Linked;
use super::calls::{Call, Going, Said};
use crate::{Error, Result, now_ms};

/// The window's part of a Telegram call's key exchange, base64: the hash of its half when it calls, its half when
/// it answers, and, once the other side answered, its half and the key's fingerprint.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct CallKey {
    pub g_a_hash: Option<String>,
    pub g_b: Option<String>,
    pub g_a: Option<String>,
    pub fingerprint: Option<String>,
}

/// What the window says of a Telegram call it runs: its connection (`connected`, `reconnecting`, `failed`), the
/// other side's camera, the key's emojis.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct CallSeen {
    pub connection: Option<String>,
    pub their_camera: Option<String>,
    pub emojis: Option<String>,
}

/// Telegram's 2048-bit safe prime for calls and secret chats, as Telegram gives it and as Telegram Web A checks
/// it (for the stand-ins).
#[cfg(any(test, debug_assertions))]
pub const TELEGRAM_PRIME: [u8; 256] = {
    const HEX: &[u8; 512] = b"c71caeb9c6b1c9048e6c522f70f13f73980d40238e3e21c14934d037563d930f48198a0aa7c14058229493d22530f4dbfa336f6e0ac925139543aed44cce7c3720fd51f69458705ac68cd4fe6b6b13abdc9746512969328454f18faf8c595f642477fe96bb2a941d5bcd1d4ac8cc49880708fa9b378e3c4f3a9060bee67cf9a4a4a695811051907e162753b56b0f6b410dba74d8a84b2a14b3144e0ef1284754fd17ed950d5965b4b9dd46582db1178d169c6bc465b0d6ff9ca3928fef5b9ae4e418fc15e83ebea0f87fa9ff5eed70050ded2849f47bf959d956850ce929851f0d8115f635b105ee2e4e15d04b2454bf6f4fadf034b10403119cd8e3b92fcc5b";
    const fn nib(c: u8) -> u8 {
        if c <= b'9' { c - b'0' } else { c - b'a' + 10 }
    }
    let mut out = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        out[i] = (nib(HEX[2 * i]) << 4) | nib(HEX[2 * i + 1]);
        i += 1;
    }
    out
};

/// Signaling packets on their way to Telegram at once, at most: SCTP sends again what is lost, so more would only
/// pile up while the connection is down (as Telegram Web A keeps them).
const MOST_PENDING: usize = 64;

/// What Telegram says of a call, kept on it: the newest of each, the emojis the window found.
fn merged(old: Option<&Value>, new: &Value) -> Value {
    let mut out = old.cloned().unwrap_or_else(|| json!({}));
    if let (Some(o), Some(n)) = (out.as_object_mut(), new.as_object()) {
        for (k, v) in n {
            if !v.is_null() {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

impl Linked {
    fn telegram_calls(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "telegram" => Ok(()),
            _ => Err(Error::Invalid("That is a Telegram call's step.".into())),
        }
    }

    /// Telegram's numbers for a call's key exchange: its prime, its generator and randomness to mix in. The window
    /// checks the prime is Telegram's own before it uses it.
    pub async fn call_dh(&self, id: &str) -> Result<Value> {
        self.telegram_calls(id)?;
        self.ask(id, json!({ "do": "call_dh" }), Duration::from_secs(20)).await
    }

    /// Telegram's settings for calls (its JSON: whether the signaling goes over SCTP, and its timers).
    pub async fn call_config(&self, id: &str) -> Result<Value> {
        self.telegram_calls(id)?;
        self.ask(id, json!({ "do": "call_config" }), Duration::from_secs(20)).await
    }

    fn telegram_of(&self, id: &str, call: &str) -> Result<(Call, Value)> {
        let c = self.call_of(id, call)?;
        let t = c.telegram.clone().ok_or_else(|| Error::Invalid("That is not a Telegram call.".into()))?;
        Ok((c, t))
    }

    fn peer_of(call: &str, t: &Value) -> Value {
        json!({ "call": call, "access_hash": t["access_hash"] })
    }

    /// The person calls someone on Telegram: the window gave the hash of its half of the key.
    pub(super) async fn tg_call(&self, id: &str, chat: &str, video: bool, key: &CallKey) -> Result<Call> {
        let g_a_hash = key.g_a_hash.clone().ok_or_else(|| Error::Invalid("A Telegram call starts from the window's half of its key.".into()))?;
        if chat.starts_with('-') || chat.starts_with("secret-") {
            return Err(Error::Invalid("Only a person is called from here, not a group.".into()));
        }
        if !self.calls_now().is_empty() {
            return Err(Error::Invalid("There is a call already: end it first.".into()));
        }
        let answer = self.ask(id, json!({ "do": "call_request", "user": chat, "g_a_hash": g_a_hash, "video": video }), Duration::from_secs(30)).await?;
        let said = &answer["call"];
        let call_id = said["id"].as_str().ok_or_else(|| Error::Net("Telegram gave the call no id.".into()))?.to_string();
        let name = self.name_of(id, &[chat.to_string()])?.unwrap_or_else(|| chat.to_string());
        let mut call = Call::new(id, &call_id, chat.into(), name, false, video, now_ms());
        call.service = "telegram".into();
        call.camera = video;
        call.telegram = Some(merged(None, said));
        self.calls_held().insert((id.into(), call_id), Going::new(call.clone()));
        self.events.append("linked.called", Some(id), json!({ "incoming": false }))?;
        self.told(id, &call);
        Ok(call)
    }

    /// The person answers a Telegram call: the window gave its half of the key.
    pub(super) async fn tg_answer(&self, id: &str, call: &str, video: bool, key: &CallKey) -> Result<Call> {
        let g_b = key.g_b.clone().ok_or_else(|| Error::Invalid("A Telegram call is answered with the window's half of its key.".into()))?;
        let (c, t) = self.telegram_of(id, call)?;
        let mut what = Self::peer_of(call, &t);
        what["do"] = "call_accept".into();
        what["g_b"] = g_b.into();
        let answer = self.ask(id, what, Duration::from_secs(30)).await?;
        let camera = video && c.video;
        self.changed(id, call, |c| {
            c.camera = camera;
            if c.state == "ringing" {
                c.state = "connecting".into();
            }
            c.telegram = Some(merged(c.telegram.as_ref(), &answer["call"]));
        })
    }

    /// The other side answered a call the person made: the window gives its half of the key and the key's
    /// fingerprint.
    pub async fn call_confirm(&self, id: &str, call: &str, key: &CallKey) -> Result<Call> {
        let (g_a, fingerprint) =
            key.g_a.clone().zip(key.fingerprint.clone()).ok_or_else(|| Error::Invalid("A call is confirmed with the window's half of its key and the key's fingerprint.".into()))?;
        let (_, t) = self.telegram_of(id, call)?;
        let mut what = Self::peer_of(call, &t);
        what["do"] = "call_confirm".into();
        what["g_a"] = g_a.into();
        what["fingerprint"] = fingerprint.into();
        let answer = self.ask(id, what, Duration::from_secs(30)).await?;
        self.changed(id, call, |c| {
            if c.state == "calling" {
                c.state = "connecting".into();
            }
            c.telegram = Some(merged(c.telegram.as_ref(), &answer["call"]));
        })
    }

    /// What the window that runs a Telegram call says of it. A connection that failed ends the call.
    pub async fn call_seen(&self, id: &str, call: &str, seen: &CallSeen) -> Result<Call> {
        self.telegram_of(id, call)?;
        if seen.connection.as_deref() == Some("failed") {
            self.tg_end(id, call, "disconnect", "the connection failed").await?;
            return self.call_of(id, call).map_err(|_| Error::NotFound("The call ended: its connection failed.".into()));
        }
        let now = now_ms();
        self.changed(id, call, |c| {
            match seen.connection.as_deref() {
                Some("connected") => {
                    c.state = "connected".into();
                    c.connected_at.get_or_insert(now);
                    c.problem = None;
                }
                Some("reconnecting") => c.problem = Some("reconnecting".into()),
                _ => {}
            }
            if let Some(camera) = &seen.their_camera {
                if camera == "on" {
                    c.video = true;
                }
                c.their_camera = camera.clone();
            }
            if let (Some(emojis), Some(t)) = (&seen.emojis, c.telegram.as_mut()) {
                t["emojis"] = emojis.clone().into();
            }
        })
    }

    /// A Telegram call ended by the person: declined (`busy`, as Telegram's apps say it) or hung up, with how long
    /// it went. Ended here whatever Telegram answers.
    pub(super) async fn tg_end(&self, id: &str, call: &str, reason: &str, why: &str) -> Result<()> {
        let (c, t) = self.telegram_of(id, call)?;
        let mut what = Self::peer_of(call, &t);
        what["do"] = "call_discard".into();
        what["reason"] = reason.into();
        what["video"] = c.video.into();
        what["duration"] = c.connected_at.map_or(0, |at| (now_ms() - at).max(0) / 1000).into();
        let went = self.ask(id, what, Duration::from_secs(20)).await;
        self.call_said(id, call, Said::State { state: "ended".into(), why: Some(why.into()) })?;
        went.map(|_| ())
    }

    /// What Telegram says of a call (`updatePhoneCall`). Answers what to ask of Telegram in turn: that a call
    /// ringing reached this device, or that the person is busy in another.
    pub(super) fn tg_call_heard(&self, id: &str, said: Value) -> Result<Option<Value>> {
        let Some(call) = said["id"].as_str().map(str::to_string) else { return Ok(None) };
        let key = (id.to_string(), call.clone());
        let known = self.calls_held().get(&key).map(|g| g.call.clone());
        let state = said["state"].as_str().unwrap_or_default();
        match (state, known) {
            // Someone calls the person: it rings, unless a call goes already.
            ("requested", None) => {
                let peer = json!({ "call": call, "access_hash": said["access_hash"] });
                if !self.calls_now().is_empty() {
                    let mut what = peer;
                    what["do"] = "call_discard".into();
                    what["reason"] = "busy".into();
                    return Ok(Some(what));
                }
                let chat = said["admin"].as_str().unwrap_or_default().to_string();
                let name = self.name_of(id, std::slice::from_ref(&chat))?.unwrap_or_else(|| chat.clone());
                let at = said["date"].as_i64().map_or_else(now_ms, |d| d * 1000);
                let mut c = Call::new(id, &call, chat, name, true, said["video"] == true, at);
                c.service = "telegram".into();
                c.telegram = Some(merged(None, &said));
                self.calls_held().insert(key, Going::new(c.clone()));
                self.events.append("linked.called", Some(id), json!({ "incoming": true }))?;
                self.told(id, &c);
                let mut what = peer;
                what["do"] = "call_received".into();
                Ok(Some(what))
            }
            ("waiting" | "accepted" | "requested", Some(_)) => {
                self.changed(id, &call, |c| c.telegram = Some(merged(c.telegram.as_ref(), &said)))?;
                Ok(None)
            }
            ("active", Some(c)) => {
                // A call that still rang here was answered on another of the person's devices.
                if c.state == "ringing" {
                    self.call_said(id, &call, Said::Elsewhere)?;
                    return Ok(None);
                }
                self.changed(id, &call, |c| {
                    if c.state == "calling" {
                        c.state = "connecting".into();
                    }
                    c.telegram = Some(merged(c.telegram.as_ref(), &said));
                })?;
                Ok(None)
            }
            ("discarded", Some(c)) => {
                let reason = said["reason"].as_str().unwrap_or("hangup");
                let why = match (reason, c.connected_at.is_some(), c.incoming) {
                    ("disconnect", _, _) => "the connection was lost",
                    (_, true, _) => "they hung up",
                    ("missed" | "hangup", false, true) => "missed",
                    ("busy", false, false) => "declined",
                    ("missed", false, false) => "not answered",
                    _ => "declined",
                };
                self.call_said(id, &call, Said::State { state: "ended".into(), why: Some(why.into()) })?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// The other side's signaling in a call, for the window that runs it; kept until that window listens.
    pub(super) fn call_heard_signal(&self, id: &str, call: &str, data: Vec<u8>) {
        if let Some(going) = self.calls_held().get_mut(&(id.to_string(), call.to_string())) {
            if going.signals.receiver_count() == 0 {
                if going.early.len() < 256 {
                    going.early.push(data);
                }
            } else {
                let _ = going.signals.send(data);
            }
        }
    }

    /// The window that runs a Telegram call: its signaling out to Telegram (each message one packet, already
    /// encrypted with the call's key), the other side's in, until the call ends or the window goes (`call_left`).
    pub async fn call_signaling(self: Arc<Self>, mut socket: WebSocket, id: String, call: String) {
        let held = {
            let mut calls = self.calls_held();
            calls.get_mut(&(id.clone(), call.clone())).filter(|g| g.call.telegram.is_some()).map(|g| (g.signals.subscribe(), std::mem::take(&mut g.early), g.call.telegram.clone().unwrap_or_default()))
        };
        let carrying = held.as_ref().and_then(|_| self.call_taken(&id, &call));
        let (Some((mut signals, early, t)), Some(mut carrying)) = (held, carrying) else {
            let _ = socket.send(Message::Text(json!({ "type": "ended" }).to_string().into())).await;
            return;
        };
        for data in early {
            if socket.send(Message::Binary(data.into())).await.is_err() {
                return;
            }
        }
        let pending = Arc::new(AtomicUsize::new(0));
        let peer = Self::peer_of(&call, &t);
        loop {
            tokio::select! {
                from_window = socket.recv() => match from_window {
                    Some(Ok(Message::Binary(packet))) => {
                        if pending.load(Ordering::Relaxed) >= MOST_PENDING {
                            continue;
                        }
                        use base64::Engine;
                        let mut what = peer.clone();
                        what["do"] = "call_signal".into();
                        what["data"] = base64::engine::general_purpose::STANDARD.encode(&packet).into();
                        pending.fetch_add(1, Ordering::Relaxed);
                        let (me, id, pending) = (self.clone(), id.clone(), pending.clone());
                        tokio::spawn(async move {
                            let _ = me.ask(&id, what, Duration::from_secs(20)).await;
                            pending.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
                why = carrying.over() => {
                    let _ = socket.send(why).await;
                    break;
                }
                heard = signals.recv() => match heard {
                    Ok(data) => {
                        if socket.send(Message::Binary(data.into())).await.is_err() {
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
