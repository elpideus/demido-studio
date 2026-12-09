//! Voice calls, one to one (DECISIONS G42, research note 40): ringing, answered or declined; started from Demido;
//! the person's voice in and the other side's out, as 60 ms frames of 16 kHz mono 16-bit PCM, through the core.
//!
//! The core is told `call_incoming`, `call_state` (calling, connected, ended), `call_missed`, `call_elsewhere`
//! (answered or declined on another of the person's devices), `call_audio` (the other side's voice, in
//! base64), `call_video` (a picture of the other side's, an H.264 access unit) and `call_video_state` (their camera
//! on, off, paused, or asking for the person's). It asks `call`, `call_accept` (each with `video`),
//! `call_decline`, `call_hangup`, `call_mute`, `call_camera` (the person's camera on or off), and says
//! `call_audio` (the person's voice, 960 samples a frame) and `call_video` (a picture of the person's), both
//! unanswered.
//!
//! Video (DECISIONS G46): WhatsApp's is H.264 Constrained Baseline, which whatsapp-rust carries and never touches;
//! the window encodes the person's camera and decodes the other side's, with WebCodecs.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use base64::Engine;
use serde_json::{Value, json};
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::call::{CallAction, IncomingCall};
use whatsapp_rust::voip::{CallEvent, CallHandle, VideoFrame, VideoState, VideoUpgradeToken};

use crate::say;

/// A call Demido knows: ringing (its offer kept to answer it), or going (its handle and the microphone's way in).
#[derive(Default)]
struct Slot {
    incoming: Option<IncomingCall>,
    handle: Option<Arc<CallHandle>>,
    mic: Option<async_channel::Sender<Vec<i16>>>,
    /// The person's camera, while it is on: encoded pictures in.
    camera: Option<async_channel::Sender<Vec<u8>>>,
    /// The other side asked to turn the call to video: what accepting it names.
    asked: Option<VideoUpgradeToken>,
    outgoing: bool,
}

/// A call's video, both ways: the person's pictures in (to keep while the camera is on), the library's source and
/// sink, and the other side's pictures out to the core as they come.
fn video_ends(call: &str) -> (async_channel::Sender<Vec<u8>>, async_channel::Receiver<Vec<u8>>, async_channel::Sender<VideoFrame>) {
    let (camera, source) = async_channel::bounded::<Vec<u8>>(8);
    let (sink, pictures) = async_channel::bounded::<VideoFrame>(8);
    let id = call.to_string();
    tokio::spawn(async move {
        while let Ok(f) = pictures.recv().await {
            say(json!({ "event": "call_video", "call": id, "au": b64(&f.data), "key": f.keyframe, "orientation": f.orientation }));
        }
    });
    (camera, source, sink)
}

/// The other side's camera, as WhatsApp says it.
fn video_said(state: &VideoState) -> &'static str {
    match state {
        VideoState::UpgradeRequest | VideoState::UpgradeRequestV2 => "asked",
        VideoState::UpgradeReject | VideoState::UpgradeRejectByTimeout => "declined",
        VideoState::Enabled | VideoState::UpgradeAccept => "on",
        VideoState::Paused => "paused",
        // Stopped, disabled, an asking withdrawn, an error, a state not known yet.
        _ => "off",
    }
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
            say(json!({ "event": "call_incoming", "call": call_id, "from": from, "name": c.notify, "video": is_video, "at": c.timestamp.map(|t| t.as_millis()) }));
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
fn going(call: &str, handle: CallHandle, mic: async_channel::Sender<Vec<i16>>, speaker: async_channel::Receiver<Vec<i16>>, camera: Option<async_channel::Sender<Vec<u8>>>, outgoing: bool) {
    let handle = Arc::new(handle);
    calls().insert(call.to_string(), Slot { incoming: None, handle: Some(handle.clone()), mic: Some(mic), camera, asked: None, outgoing });
    // What the call says of itself: the other side's camera, a connection that failed.
    let (id, events, weak) = (call.to_string(), handle.take_events(), Arc::downgrade(&handle));
    tokio::spawn(async move {
        // The call's events have one reader, this one.
        let Some(mut events) = events else { return };
        while let Ok(e) = events.recv().await {
            match e {
                CallEvent::PeerVideoStateChanged { state, upgrade_token, .. } => {
                    // The other side said yes to the person's asking: the person's video is said to be on, as
                    // WhatsApp's apps say it after turning a call to video.
                    if state == VideoState::UpgradeAccept
                        && let Some(handle) = weak.upgrade()
                    {
                        tokio::spawn(async move {
                            let _ = handle.announce_video_enabled().await;
                        });
                    }
                    let said = video_said(&state);
                    if let Some(slot) = calls().get_mut(&id) {
                        slot.asked = if said == "asked" { upgrade_token } else { None };
                    }
                    say(json!({ "event": "call_video_state", "call": id, "state": said }));
                }
                CallEvent::RelayAllocateFailed(_) | CallEvent::RelayAllocateTimedOut | CallEvent::RelayReconnectTimedOut => {
                    say(json!({ "event": "call_problem", "call": id, "text": "the call's connection failed" }));
                }
                _ => {}
            }
        }
    });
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
    let voip = client.voip();
    let mut answer = voip.accept(&incoming).audio(mic_rx, speaker_tx);
    // A video call answered with the camera on: pictures both ways from the start.
    let mut camera = None;
    if v["video"] == true {
        let (cam, source, sink) = video_ends(&call);
        answer = answer.video(source, sink);
        camera = Some(cam);
    }
    let handle = answer.start().await.map_err(|e| e.to_string())?;
    going(&call, handle, mic, speaker, camera, false);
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
    let voip = client.voip();
    let mut builder = voip.call(&to).audio(mic_rx, speaker_tx);
    // A video call: the camera's pictures go from the start. The call's id is not known before it starts, so its
    // pictures out are named once it is.
    let video = (v["video"] == true).then(|| {
        let (camera, source) = async_channel::bounded::<Vec<u8>>(8);
        let (sink, pictures) = async_channel::bounded::<VideoFrame>(8);
        (camera, source, sink, pictures)
    });
    let mut pictures = None;
    let mut camera = None;
    if let Some((cam, source, sink, pics)) = video {
        builder = builder.video(source, sink);
        pictures = Some(pics);
        camera = Some(cam);
    }
    let handle = builder.start().await.map_err(|e| e.to_string())?;
    let call = handle.call_id().to_string();
    if let Some(pictures) = pictures {
        let id = call.clone();
        tokio::spawn(async move {
            while let Ok(f) = pictures.recv().await {
                say(json!({ "event": "call_video", "call": id, "au": b64(&f.data), "key": f.keyframe, "orientation": f.orientation }));
            }
        });
    }
    going(&call, handle, mic, speaker, camera, true);
    say(json!({ "event": "call_state", "call": call, "state": "calling" }));
    Ok(json!({ "call": call }))
}

/// The person hangs up (or stops calling before it is answered).
pub async fn hangup(client: &Client, v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default().to_string();
    let Some(handle) = calls().remove(&call).and_then(|s| s.handle) else { return Ok(json!({})) };
    // The other side is told, and the call is torn down here whatever came of telling it.
    let _ = client;
    let ended = handle.terminate().await;
    say(json!({ "event": "call_state", "call": call, "state": "ended", "why": "you hung up" }));
    match ended {
        whatsapp_rust::voip::CallTermination::LocalOnly(e) => Err(e.to_string()),
        _ => Ok(json!({})),
    }
}

/// The person's microphone muted for the call, or not.
pub async fn mute(v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default();
    let handle = calls().get(call).and_then(|s| s.handle.clone()).ok_or("that call is not going now")?;
    handle.set_muted(v["muted"] == true).await.map_err(|e| e.to_string())?;
    Ok(json!({}))
}

/// The person's camera on (turning the call to video, or accepting the other side's asking) or off.
pub async fn camera(v: &Value) -> Result<Value, String> {
    let call = v["call"].as_str().unwrap_or_default().to_string();
    let (handle, asked) = {
        let held = calls();
        let slot = held.get(&call).ok_or("that call is not going now")?;
        (slot.handle.clone().ok_or("that call is not going now")?, slot.asked)
    };
    if v["on"] == true {
        let (camera, source, sink) = video_ends(&call);
        match asked {
            Some(token) => handle.accept_video(token, source, sink).await.map_err(|e| e.to_string())?,
            None => handle.start_video(source, sink).await.map_err(|e| e.to_string())?,
        }
        if let Some(slot) = calls().get_mut(&call) {
            slot.camera = Some(camera);
            slot.asked = None;
        }
    } else {
        handle.stop_video().await.map_err(|e| e.to_string())?;
        if let Some(slot) = calls().get_mut(&call) {
            slot.camera = None;
        }
    }
    Ok(json!({}))
}

/// A picture of the person's camera, one H.264 access unit, for a call going. Dropped when the call is behind.
pub fn video(v: &Value) {
    let Some(call) = v["call"].as_str() else { return };
    let Some(au) = v["au"].as_str().and_then(|p| base64::engine::general_purpose::STANDARD.decode(p).ok()) else { return };
    if let Some(camera) = calls().get(call).and_then(|s| s.camera.clone()) {
        let _ = camera.try_send(au);
    }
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
