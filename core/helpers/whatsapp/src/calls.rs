//! Voice calls, one to one (DECISIONS G42, research note 40): ringing, answered or declined; started from Demido;
//! the person's voice in and the other side's out, as 60 ms frames of 16 kHz mono 16-bit PCM, through the core.
//!
//! The core is told `call_incoming`, `call_state` (calling, connected, ended), `call_missed`, `call_elsewhere`
//! (answered or declined on another of the person's devices) and `call_audio` (the other side's voice, in
//! base64). It asks `call`, `call_accept`, `call_decline`, `call_hangup`, `call_mute`, and says `call_audio` (the
//! person's voice, 960 samples a frame, unanswered).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use base64::Engine;
use serde_json::{Value, json};
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::call::{CallAction, IncomingCall};
use whatsapp_rust::voip::CallHandle;

use crate::say;

/// A call Demido knows: ringing (its offer kept to answer it), or going (its handle and the microphone's way in).
#[derive(Default)]
struct Slot {
    incoming: Option<IncomingCall>,
    handle: Option<Arc<CallHandle>>,
    mic: Option<async_channel::Sender<Vec<i16>>>,
    outgoing: bool,
}

static CALLS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Mutex::default);

fn calls() -> std::sync::MutexGuard<'static, HashMap<String, Slot>> {
    CALLS.lock().unwrap_or_else(|e| e.into_inner())
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// What WhatsApp said of a call: someone rings, the person's call is answered, a call ends.
pub async fn heard(client: &Client, c: &IncomingCall) {
    match &c.action {
        // A one-to-one call ringing now (one drained from the queue while Demido was away has ended already).
        CallAction::Offer { call_id, caller_pn, is_video, group_jid: None, .. } if !c.offline => {
            calls().insert(call_id.clone(), Slot { incoming: Some(c.clone()), ..Slot::default() });
            let mut ids = vec![c.from.to_non_ad().to_string()];
            ids.extend(caller_pn.as_ref().map(|p| p.to_non_ad().to_string()));
            let from = crate::all_ids(client, &ids).await;
            say(json!({ "event": "call_incoming", "call": call_id, "from": from, "name": c.notify, "video": is_video, "at": c.timestamp.timestamp_millis() }));
        }
        CallAction::Accept { call_id, .. } if calls().get(call_id).is_some_and(|s| s.outgoing) => {
            say(json!({ "event": "call_state", "call": call_id, "state": "connected" }));
        }
        CallAction::Reject { call_id, .. } if calls().remove(call_id).is_some() => {
            say(json!({ "event": "call_state", "call": call_id, "state": "ended", "why": "declined" }));
        }
        CallAction::Terminate { call_id, .. } if calls().remove(call_id).is_some() => {
            say(json!({ "event": "call_state", "call": call_id, "state": "ended", "why": "hung up" }));
        }
        _ => {}
    }
}

/// A call ringing that was not answered, here or anywhere.
pub async fn missed(client: &Client, call: &str, from: &Jid) {
    calls().remove(call);
    let from = crate::all_ids(client, &[from.to_non_ad().to_string()]).await;
    say(json!({ "event": "call_missed", "call": call, "from": from }));
}

/// A call answered or declined on another of the person's devices: it stops ringing here.
pub fn elsewhere(call: &str) {
    calls().remove(call);
    say(json!({ "event": "call_elsewhere", "call": call }));
}

/// A call going: the other side's voice to the core as it comes, and the call's end when it ends.
fn going(call: &str, handle: CallHandle, mic: async_channel::Sender<Vec<i16>>, speaker: async_channel::Receiver<Vec<i16>>, outgoing: bool) {
    let handle = Arc::new(handle);
    calls().insert(call.to_string(), Slot { incoming: None, handle: Some(handle.clone()), mic: Some(mic), outgoing });
    let id = call.to_string();
    tokio::spawn(async move {
        while let Ok(frame) = speaker.recv().await {
            let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
            say(json!({ "event": "call_audio", "call": id, "pcm": b64(&bytes) }));
        }
    });
    let id = call.to_string();
    tokio::spawn(async move {
        handle.wait_ended().await;
        if calls().remove(&id).is_some() {
            say(json!({ "event": "call_state", "call": id, "state": "ended", "why": "ended" }));
        }
    });
}

/// The person answers a call ringing.
pub async fn accept(client: &Client, v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default().to_string();
    let incoming = calls().get(&call).and_then(|s| s.incoming.clone()).ok_or("that call is not ringing now")?;
    let (mic, mic_rx) = async_channel::bounded::<Vec<i16>>(32);
    let (speaker_tx, speaker) = async_channel::bounded::<Vec<i16>>(32);
    let handle = client.voip().accept(&incoming).audio(mic_rx, speaker_tx).start().await.map_err(|e| e.to_string())?;
    going(&call, handle, mic, speaker, false);
    say(json!({ "event": "call_state", "call": call, "state": "connected" }));
    Ok(json!({}))
}

/// The person declines a call ringing.
pub async fn decline(client: &Client, v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default().to_string();
    let incoming = calls().remove(&call).and_then(|s| s.incoming).ok_or("that call is not ringing now")?;
    client.voip().reject(&incoming).await.map_err(|e| e.to_string())?;
    say(json!({ "event": "call_state", "call": call, "state": "ended", "why": "declined" }));
    Ok(json!({}))
}

/// The person calls someone.
pub async fn start(client: &Client, v: &Value) -> Result<Value, String> {
    let to: Jid = v["chat"].as_str().unwrap_or_default().parse().map_err(|_| "not someone to call")?;
    let (mic, mic_rx) = async_channel::bounded::<Vec<i16>>(32);
    let (speaker_tx, speaker) = async_channel::bounded::<Vec<i16>>(32);
    let handle = client.voip().call(&to).audio(mic_rx, speaker_tx).start().await.map_err(|e| e.to_string())?;
    let call = handle.call_id().to_string();
    going(&call, handle, mic, speaker, true);
    say(json!({ "event": "call_state", "call": call, "state": "calling" }));
    Ok(json!({ "call": call }))
}

/// The person hangs up (or stops calling before it is answered).
pub async fn hangup(client: &Client, v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default().to_string();
    let Some(handle) = calls().remove(&call).and_then(|s| s.handle) else { return Ok(json!({})) };
    let ended = client.voip().terminate(handle.call_id(), &handle.peer_jid(), handle.call_creator()).await.map_err(|e| e.to_string());
    handle.hangup().await;
    say(json!({ "event": "call_state", "call": call, "state": "ended", "why": "you hung up" }));
    ended.map(|_| json!({}))
}

/// The person's microphone muted for the call, or not.
pub fn mute(v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default();
    let handle = calls().get(call).and_then(|s| s.handle.clone()).ok_or("that call is not going now")?;
    handle.set_muted(v["muted"] == true);
    Ok(json!({}))
}

/// A frame of the person's voice, 960 samples, for a call going. Dropped when the call is behind: a call is
/// live, not kept.
pub fn audio(v: &Value) {
    let Some(call) = v["call"].as_str() else { return };
    let Some(bytes) = v["pcm"].as_str().and_then(|p| base64::engine::general_purpose::STANDARD.decode(p).ok()) else { return };
    let frame: Vec<i16> = bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    if frame.len() != whatsapp_rust::voip::audio::WA_FRAME_SAMPLES {
        return;
    }
    if let Some(mic) = calls().get(call).and_then(|s| s.mic.clone()) {
        let _ = mic.try_send(frame);
    }
}
