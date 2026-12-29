//! One spoken conversation: the window on one side of a WebSocket, `demido voice-engine` on the other, and a
//! session between them (DECISIONS V1 to V7).
//!
//! From the window: sound (16 kHz, mono, 16-bit) as binary messages; and as text, `{"type":"answer_now"}`,
//! `{"type":"playing","on":true}` (Demido's voice is being played), `{"type":"played","message":id,"sentence":n,"ms":t}`
//! (after `stop_playback`, which names the answer: how much of its sentence `n` was heard) and `{"type":"stop"}`
//! (stop speaking).
//! To the window: Demido's sound as binary messages (the sentence's number, four bytes, then 24 kHz mono 16-bit),
//! and as text what happens: `ready`, `speech`, `waiting`, `heard`, `heard_nothing`, `thinking`, `say`, `said`,
//! `answered`, `stop_playback`, `cut`, `error`.

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::broadcast::error::RecvError;

use super::{Saying, Voice, engine_args, event_of, heard_of};
use crate::Error;
use crate::characters::Characters;
use crate::chat::Chat;
use crate::events::{Event, EventLog};
use crate::sessions::Sessions;

/// What a conversation is asked for, from the address the window opens.
#[derive(Clone, Debug, Default, serde::Deserialize, utoipa::IntoParams)]
pub struct Opened {
    /// The session to talk in. Left out: a new one.
    pub session: Option<String>,
    /// The voice, by its id. Left out: the first.
    pub voice: Option<String>,
    /// "Stop when I speak" (V3): on unless `false`.
    pub barge_in: Option<bool>,
    /// The model, for a new session. Left out: one that is loaded, or else the first on this computer.
    pub model: Option<String>,
    /// A character to talk with, by its id (DECISIONS E7): a new session set to it, in its voice.
    pub character: Option<String>,
    /// The window of Demido this is said from, by its own name (DECISIONS I42): what is said may then use the windows of the
    /// person who speaks. Heeded only from a browser that is signed in.
    pub window: Option<String>,
}

/// The answer being spoken.
#[derive(Default)]
struct Answer {
    id: String,
    /// Its text, as it is written and said.
    saying: Saying,
    /// The sentences sent, in order, with their sound's length once it is known (24 kHz samples).
    sentences: Vec<(u32, String, u64)>,
    /// The number of the last sentence the engine has finished saying.
    said: u32,
    /// Some of its sound has gone to the window: what was heard of it is the window's to say.
    voiced: bool,
}

impl Answer {
    /// All of it has been said: the model has finished writing, and the engine saying.
    fn all_said(&self) -> bool {
        self.saying.all_taken() && self.sentences.last().is_none_or(|(no, _, _)| *no <= self.said)
    }
}

async fn send_frame(stdin: &mut ChildStdin, kind: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 5);
    frame.push(kind);
    frame.extend((payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    stdin.write_all(&frame).await?;
    stdin.flush().await
}

async fn read_frame(stdout: &mut ChildStdout) -> std::io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 5];
    stdout.read_exact(&mut head).await?;
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    let mut payload = vec![0u8; len];
    stdout.read_exact(&mut payload).await?;
    Ok((head[0], payload))
}

async fn tell(socket: &mut WebSocket, what: Value) -> bool {
    socket.send(Message::Text(what.to_string().into())).await.is_ok()
}

/// Starts the engine for a voice. `Err`: why it cannot.
pub fn start_engine(voice: &Voice, voice_id: &str) -> Result<Child, String> {
    start_part(voice, voice_id, None)
}

/// The engine, with only one of its halves when `only` says so: `speak` or `hear`.
fn start_part(voice: &Voice, voice_id: &str, only: Option<&str>) -> Result<Child, String> {
    let program = voice.program().ok_or("Voice runs in Demido's own program (demido voice-engine), and it was not found beside this server.")?;
    let wav = voice.voice_path(voice_id).filter(|p| p.is_file()).ok_or_else(|| format!("The voice {voice_id} is not downloaded."))?;
    let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() as u32 / 4).clamp(2, 4));
    let mut args = engine_args(voice.dir(), &wav, threads);
    if let Some(only) = only {
        args.extend(["--only".to_string(), only.to_string()]);
    }
    tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("The voice engine could not be started: {e}"))
}

/// Says why there is nothing to hear, and no more.
pub async fn refuse(mut socket: WebSocket, why: String) {
    tell(&mut socket, json!({ "type": "error", "message": why })).await;
}

/// The session a talk with a character is in (E7): a new one set to it, with its model and thinking where it has them.
/// `Err`: why there is none, in words for the window. A talk never goes on without the character it was begun with.
pub async fn begin_with(chat: &Chat, sessions: &Sessions, characters: &Characters, character: &str, model: Option<&str>) -> std::result::Result<String, String> {
    let character = characters.get(character).map_err(|_| "This character was deleted. Choose another to talk with.".to_string())?;
    let name = &character.name;
    let its_own = character.model.as_deref().filter(|_| model.is_none());
    let session = match chat.start(Some(&format!("Talking with {name}")), model.or(its_own)).await {
        Ok(session) => session,
        Err(Error::NotFound(_)) if its_own.is_some() => {
            return Err(format!("{name}'s model, {}, is not on this computer any more. Choose another for it on the Characters screen.", its_own.unwrap_or_default()));
        }
        Err(e) if its_own.is_some() => return Err(format!("{name}'s model cannot be used now: {e}")),
        Err(e) => return Err(e.to_string()),
    };
    if let Err(e) = sessions.set_character(&session.id, Some(&character.id)) {
        let _ = chat.delete(&session.id);
        return Err(format!("The conversation could not be begun with {name}: {e}"));
    }
    // A model that does not think that way answers as it does by itself.
    if let Some(thinking) = character.thinking.as_deref() {
        let _ = chat.change(&session.id, None, None, Some(thinking)).await;
    }
    Ok(session.id)
}

/// Runs one conversation until the window closes it.
pub async fn run(mut socket: WebSocket, voice: Arc<Voice>, chat: Arc<Chat>, sessions: Arc<Sessions>, events: Arc<EventLog>, opened: Opened) {
    let _in_use = voice.in_use();
    if let Some(why) = voice.not_ready() {
        return refuse(socket, why).await;
    }
    let voice_id = opened.voice.clone().filter(|v| super::VOICES.iter().any(|x| x.id == v)).unwrap_or_else(|| super::VOICES[0].id.to_string());
    let session = match opened.session.as_deref() {
        Some(id) => match sessions.get(id) {
            Ok(s) => s,
            Err(e) => {
                tell(&mut socket, json!({ "type": "error", "message": e.to_string() })).await;
                return;
            }
        },
        None => match chat.start(Some("Spoken conversation"), opened.model.as_deref()).await {
            // A name to begin with: what is talked about names it after the first answer (DECISIONS S13).
            Ok(s) => sessions.set_title(&s.id, &s.title, "first").unwrap_or(s),
            Err(e) => {
                tell(&mut socket, json!({ "type": "error", "message": e.to_string() })).await;
                return;
            }
        },
    };
    let mut engine = match start_engine(&voice, &voice_id) {
        Ok(child) => child,
        Err(why) => {
            tell(&mut socket, json!({ "type": "error", "message": why })).await;
            return;
        }
    };
    let (Some(mut stdin), Some(mut stdout)) = (engine.stdin.take(), engine.stdout.take()) else {
        tell(&mut socket, json!({ "type": "error", "message": "The voice engine could not be talked to." })).await;
        return;
    };
    let barge_in = opened.barge_in.unwrap_or(true);
    let _ = events.append("voice.started", Some(&session.id), json!({ "voice": voice_id }));
    tell(&mut socket, json!({ "type": "ready", "session": session.id, "voice": voice_id, "model": session.model, "sample_rate": 24000 })).await;

    // The engine's frames, read on their own task, so that a long sentence never holds the window's sound up.
    let (frames_tx, mut frames) = tokio::sync::mpsc::channel::<(u8, Vec<u8>)>(256);
    let reader = tokio::spawn(async move {
        while let Ok(frame) = read_frame(&mut stdout).await {
            if frames_tx.send(frame).await.is_err() {
                break;
            }
        }
    });
    let mut news = events.listen();
    let mut answer: Option<Answer> = None;
    let mut sentence_no: u32 = 0;
    let mut playing = false;
    // A cut answer waits for the window to say how much of it was heard.
    let mut cut_pending: Option<Answer> = None;
    // How many things the person said wait for the answer before them to end.
    let mut awaited: u32 = 0;

    loop {
        tokio::select! {
            from_window = socket.recv() => {
                let Some(Ok(message)) = from_window else { break };
                match message {
                    Message::Binary(sound) => {
                        if send_frame(&mut stdin, b'a', &sound).await.is_err() { break }
                    }
                    Message::Text(text) => {
                        let said: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                        match said["type"].as_str() {
                            Some("answer_now") => { let _ = send_frame(&mut stdin, b'n', &[]).await; }
                            Some("playing") => {
                                playing = said["on"].as_bool().unwrap_or(false);
                                let _ = send_frame(&mut stdin, b'p', &[u8::from(playing)]).await;
                            }
                            Some("stop") => {
                                if let Some(a) = answer.take() {
                                    interrupt(&mut stdin, &chat, &sessions, &mut socket, &session.id, a, &mut cut_pending).await;
                                }
                            }
                            Some("played") => {
                                let about = said["message"].as_str();
                                if let Some(a) = cut_pending.take_if(|a| about.is_none_or(|m| m == a.id)) {
                                    let at = said["sentence"].as_u64().unwrap_or(0) as u32;
                                    let ms = said["ms"].as_u64().unwrap_or(0);
                                    settle(&chat, &sessions, &mut socket, &session.id, a, Some((at, ms))).await;
                                }
                            }
                            _ => {}
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            frame = frames.recv() => {
                let Some((kind, payload)) = frame else {
                    tell(&mut socket, json!({ "type": "error", "message": "The voice engine stopped." })).await;
                    break;
                };
                if kind == b'o' {
                    if payload.len() >= 4 && let Some(a) = answer.as_mut() {
                        let n = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
                        if a.sentences.iter().any(|(no, _, _)| *no == n) { a.voiced = true; }
                    }
                    if socket.send(Message::Binary(payload.into())).await.is_err() { break }
                    continue;
                }
                let e = event_of(&payload);
                match e["event"].as_str().unwrap_or_default() {
                    "heard" => {
                        let text = e["text"].as_str().unwrap_or_default().to_string();
                        tell(&mut socket, json!({ "type": "heard", "text": text, "by": e["by"] })).await;
                        // What is said over an answer still being written ends that answer first.
                        if let Some(a) = answer.take() {
                            interrupt(&mut stdin, &chat, &sessions, &mut socket, &session.id, a, &mut cut_pending).await;
                        }
                        for _ in 0..100 {
                            if !chat.answering(&session.id) { break }
                            tokio::time::sleep(Duration::from_millis(30)).await;
                        }
                        match chat.say_from(&session.id, &text, false, false, &[], opened.window.as_deref()) {
                            Ok(turn) => {
                                answer = Some(Answer { id: turn.answer.id.clone(), ..Answer::default() });
                                tell(&mut socket, json!({ "type": "thinking", "message": turn.answer.id })).await;
                            }
                            // The answer before it is still ending (a tool that takes its time, a session being made
                            // shorter): what the person said is not lost. It waits, and goes first (L25).
                            Err(Error::Busy(_)) => match chat.queue_from(&session.id, &text, false, &[], opened.window.as_deref()) {
                                Ok(queued) => {
                                    awaited += 1;
                                    // Said already, when the session became free just now.
                                    let _ = chat.send_now(&session.id, &queued.id);
                                }
                                Err(err) => { tell(&mut socket, json!({ "type": "error", "message": err.to_string() })).await; }
                            },
                            Err(err) => { tell(&mut socket, json!({ "type": "error", "message": err.to_string() })).await; }
                        }
                    }
                    "speech" => {
                        let over = e["over_demido"].as_bool().unwrap_or(false) || playing;
                        tell(&mut socket, json!({ "type": "speech" })).await;
                        // Speaking over Demido stops it at once (V3): unless the person turned that off.
                        if barge_in
                            && over
                            && let Some(a) = answer.take()
                        {
                            interrupt(&mut stdin, &chat, &sessions, &mut socket, &session.id, a, &mut cut_pending).await;
                        }
                    }
                    "waiting" => {
                        let _ = events.append("voice.turn", Some(&session.id), json!({ "probability": e["probability"], "seconds": e["seconds"], "decided": if e["maybe"] == true { "maybe" } else { "waits" } }));
                        tell(&mut socket, json!({ "type": "waiting", "probability": e["probability"], "maybe": e["maybe"] })).await;
                    }
                    "finished" => {
                        let decided = if e["after_silence_s"].is_null() { "finished" } else { "finished after more silence" };
                        let _ = events.append("voice.turn", Some(&session.id), json!({ "probability": e["probability"], "seconds": e["seconds"], "after_silence_s": e["after_silence_s"], "decided": decided }));
                        tell(&mut socket, json!({ "type": "finished" })).await;
                    }
                    "heard_nothing" => { tell(&mut socket, json!({ "type": "heard_nothing" })).await; }
                    // A sound over Demido that was no words (IDEAS 41): it went on. Kept in the log, to tune by.
                    "not_over" => { let _ = events.append("voice.not_over", Some(&session.id), json!({ "seconds": e["seconds"] })); }
                    "speaking" => { tell(&mut socket, json!({ "type": "speaking", "sentence": e["sentence"], "first_ms": e["first_ms"] })).await; }
                    "said" => {
                        let n = e["sentence"].as_u64().unwrap_or(0) as u32;
                        let samples = e["samples"].as_u64().unwrap_or(0);
                        if let Some(a) = answer.as_mut()
                            && let Some(s) = a.sentences.iter_mut().find(|(no, _, _)| *no == n)
                        {
                            s.2 = samples;
                            a.said = a.said.max(n);
                        }
                        tell(&mut socket, json!({ "type": "said", "sentence": n })).await;
                        if answer.as_ref().is_some_and(Answer::all_said) {
                            answer = None;
                            tell(&mut socket, json!({ "type": "answered" })).await;
                        }
                    }
                    "error" => { tell(&mut socket, json!({ "type": "error", "message": e["message"] })).await; }
                    _ => {}
                }
            }
            heard = news.recv() => {
                let event = match heard {
                    Ok(event) => event,
                    // Too much was said at once, and some of it was not heard here: the answer is read as it is now.
                    Err(RecvError::Lagged(_)) => {
                        // What waited may have begun to be answered in that moment.
                        if awaited > 0
                            && chat.queued(&session.id).is_ok_and(|waiting| waiting.is_empty())
                            && let Some(now) = chat.unfinished(&session.id)
                        {
                            awaited = 0;
                            tell(&mut socket, json!({ "type": "thinking", "message": now.message })).await;
                            answer = Some(Answer { id: now.message, ..Answer::default() });
                        }
                        if let Some(a) = answer.as_mut() { catches_up(a, &chat, &sessions, &session.id) }
                        Event::default()
                    }
                    Err(RecvError::Closed) => break,
                };
                if awaited > 0 && event.subject.as_deref() == Some(session.id.as_str()) {
                    match event.kind.as_str() {
                        // What waited is said now.
                        "message.added" => {
                            awaited -= 1;
                            let id = event.data["answer"].as_str().unwrap_or_default().to_string();
                            tell(&mut socket, json!({ "type": "thinking", "message": id })).await;
                            answer = Some(Answer { id, ..Answer::default() });
                        }
                        "message.queue_failed" => {
                            awaited -= 1;
                            tell(&mut socket, json!({ "type": "error", "message": event.data["problem"] })).await;
                        }
                        _ => {}
                    }
                }
                let Some(a) = answer.as_mut() else { continue };
                if !event.kind.is_empty() {
                    if event.data["message"].as_str() != Some(a.id.as_str()) { continue }
                    match event.kind.as_str() {
                        "message.delta" => {
                            let text = event.data["text"].as_str().unwrap_or_default();
                            if !text.is_empty() && !a.saying.write(event.data["text_at"].as_u64().unwrap_or_default(), text) {
                                catches_up(a, &chat, &sessions, &session.id);
                            }
                        }
                        "message.done" | "message.stopped" | "message.failed" => a.saying.end(|| sessions.message(&a.id).ok().map(|m| m.content)),
                        _ => continue,
                    }
                }
                // Every finished sentence is said as soon as it is written; at the end, the rest.
                while let Some(spoken) = a.saying.next_sentence() {
                    sentence_no += 1;
                    a.sentences.push((sentence_no, spoken.clone(), 0));
                    let mut payload = sentence_no.to_le_bytes().to_vec();
                    payload.extend(spoken.as_bytes());
                    let _ = send_frame(&mut stdin, b's', &payload).await;
                    tell(&mut socket, json!({ "type": "say", "message": a.id, "sentence": sentence_no, "text": spoken })).await;
                }
                // Nothing to say, or all of it said before the model had finished.
                if a.all_said() {
                    answer = None;
                    tell(&mut socket, json!({ "type": "answered" })).await;
                }
            }
        }
    }
    let _ = send_frame(&mut stdin, b'q', &[]).await;
    drop(stdin);
    if tokio::time::timeout(Duration::from_secs(5), engine.wait()).await.is_err() {
        let _ = engine.kill().await;
    }
    reader.abort();
    let _ = events.append("voice.ended", Some(&session.id), json!({}));
}

/// Reads an answer as it is now, when some of it was not heard as it was written: from the answer being written, or
/// from the store when it has ended.
fn catches_up(a: &mut Answer, chat: &Chat, sessions: &Sessions, session: &str) {
    match chat.unfinished(session).filter(|now| now.message == a.id) {
        Some(now) => a.saying.catches_up(&now.text),
        None => {
            if let Ok(m) = sessions.message(&a.id) {
                a.saying.catches_up(&m.content);
                a.saying.end(|| None);
            }
        }
    }
}

/// Stops an answer: the engine's sentences, and the answer being written (V3). When some of its sound went to
/// the window, the window is asked how far it got (`stop_playback`, answered by `played`); when none did, nothing
/// of it was heard, and it is cut at once. A cut still waiting for its answer is settled first, as it stands.
#[allow(clippy::too_many_arguments)]
async fn interrupt(stdin: &mut ChildStdin, chat: &Chat, sessions: &Sessions, socket: &mut WebSocket, session: &str, answer: Answer, cut_pending: &mut Option<Answer>) {
    let _ = send_frame(stdin, b'x', &[]).await;
    chat.stop(session);
    if let Some(earlier) = cut_pending.take() {
        settle(chat, sessions, socket, session, earlier, None).await;
    }
    if answer.voiced {
        tell(socket, json!({ "type": "stop_playback", "message": answer.id })).await;
        *cut_pending = Some(answer);
    } else {
        settle(chat, sessions, socket, session, answer, None).await;
    }
}

/// Takes out of an answer what the person did not hear: `played`, the sentence that was playing and how far
/// into it (in milliseconds); `None`, nothing was heard. Waits for the stopped answer to be stored first, so
/// that its storing does not undo the cut.
async fn settle(chat: &Chat, sessions: &Sessions, socket: &mut WebSocket, session: &str, a: Answer, played: Option<(u32, u64)>) {
    let heard = match played {
        Some((at, ms)) => {
            let spoken: Vec<(String, u64)> = a.sentences.iter().map(|(_, t, n)| (t.clone(), *n)).collect();
            let index = a.sentences.iter().position(|(n, _, _)| *n == at).unwrap_or(spoken.len());
            heard_of(&spoken, index, ms * 24)
        }
        None => String::new(),
    };
    for _ in 0..250 {
        if !chat.answering(session) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    let _ = sessions.cut_spoken(&a.id, &heard);
    tell(socket, json!({ "type": "cut", "message": a.id, "heard": heard })).await;
}

/// What reading aloud and dictation are asked for, from the address the window opens.
#[derive(Clone, Debug, Default, serde::Deserialize, utoipa::IntoParams)]
pub struct ReadOpened {
    /// The answer to read aloud (for dictation: none).
    pub message: Option<String>,
    /// Or a sentence, to hear a voice say it before it is chosen: 300 characters at most, and kept nowhere.
    pub say: Option<String>,
    /// The voice, by its id. Left out: the first.
    pub voice: Option<String>,
    /// For dictation: the session whose message box it writes in, whose model may tidy it (V17).
    pub session: Option<String>,
}

/// The voice files are there, and the engine can be started with one of its halves; or why not, said to the window.
async fn engine_for(socket: &mut WebSocket, voice: &Voice, voice_id: Option<&str>, only: &str) -> Option<(Child, ChildStdin, ChildStdout, String)> {
    if let Some(why) = voice.not_ready() {
        tell(socket, json!({ "type": "error", "message": why })).await;
        return None;
    }
    let voice_id = voice_id.filter(|v| super::VOICES.iter().any(|x| x.id == *v)).unwrap_or(super::VOICES[0].id).to_string();
    let mut engine = match start_part(voice, &voice_id, Some(only)) {
        Ok(child) => child,
        Err(why) => {
            tell(socket, json!({ "type": "error", "message": why })).await;
            return None;
        }
    };
    let (Some(stdin), Some(stdout)) = (engine.stdin.take(), engine.stdout.take()) else {
        tell(socket, json!({ "type": "error", "message": "The voice engine could not be talked to." })).await;
        return None;
    };
    Some((engine, stdin, stdout, voice_id))
}

async fn end_engine(mut engine: Child, mut stdin: ChildStdin) {
    let _ = send_frame(&mut stdin, b'q', &[]).await;
    drop(stdin);
    if tokio::time::timeout(Duration::from_secs(5), engine.wait()).await.is_err() {
        let _ = engine.kill().await;
    }
}

/// How long a speaking engine is kept ready after a read, or after the window said one may come, with none.
const READY_FOR: Duration = Duration::from_secs(180);

/// A speaking engine (`--only speak`) kept ready for reading aloud (DECISIONS V15): getting one ready takes most of a
/// second (Pocket opened, the voice read, a first saying), which a press of the speaker would wait for each time.
pub(crate) struct Speaker {
    engine: Child,
    stdin: ChildStdin,
    frames: tokio::sync::mpsc::Receiver<(u8, Vec<u8>)>,
    reader: tokio::task::JoinHandle<()>,
    voice_id: String,
    /// The next sentence's number. They go on from one read to the next, so that what a stopped read left behind
    /// (its last piece of sound, made as it was stopped) is told apart and dropped.
    next: u32,
}

impl Speaker {
    fn start(voice: &Voice, voice_id: &str) -> std::result::Result<Self, String> {
        let mut engine = start_part(voice, voice_id, Some("speak"))?;
        let (Some(stdin), Some(mut stdout)) = (engine.stdin.take(), engine.stdout.take()) else {
            return Err("The voice engine could not be talked to.".into());
        };
        let (tx, frames) = tokio::sync::mpsc::channel::<(u8, Vec<u8>)>(256);
        let reader = tokio::spawn(async move {
            while let Ok(frame) = read_frame(&mut stdout).await {
                if tx.send(frame).await.is_err() {
                    break;
                }
            }
        });
        Ok(Self { engine, stdin, frames, reader, voice_id: voice_id.into(), next: 1 })
    }

    fn running(&mut self) -> bool {
        matches!(self.engine.try_wait(), Ok(None))
    }

    pub(super) async fn end(self) {
        self.reader.abort();
        end_engine(self.engine, self.stdin).await;
    }
}

/// The speaker kept ready for this voice, if one is and it still runs; else a new one. `true` with it: it was ready.
fn take_speaker(voice: &Voice, voice_id: &str) -> std::result::Result<(Speaker, bool), String> {
    let kept = voice.speaker.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(mut s) = kept {
        if s.voice_id == voice_id && s.running() {
            return Ok((s, true));
        }
        tokio::spawn(s.end());
    }
    Speaker::start(voice, voice_id).map(|s| (s, false))
}

/// Keeps a speaker ready for the next read, and ends it after `READY_FOR` with none. One is kept: a second is ended.
fn keep_speaker(voice: &Arc<Voice>, speaker: Speaker) {
    let mark = {
        let mut slot = voice.speaker.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            drop(slot);
            tokio::spawn(speaker.end());
            return;
        }
        *slot = Some(speaker);
        voice.speaker_kept.fetch_add(1, Ordering::Relaxed) + 1
    };
    let voice = voice.clone();
    tokio::spawn(async move {
        tokio::time::sleep(READY_FOR).await;
        let unused = {
            let mut slot = voice.speaker.lock().unwrap_or_else(|e| e.into_inner());
            if voice.speaker_kept.load(Ordering::Relaxed) == mark { slot.take() } else { None }
        };
        if let Some(s) = unused {
            s.end().await;
        }
    });
}

/// Gets a speaker ready for a read that may come (the pointer is over a speaker), or keeps the one that is ready a
/// while longer. Nothing when voice's files are not all there. `true`: one is ready or getting ready.
pub fn get_ready(voice: &Arc<Voice>, voice_id: Option<&str>) -> bool {
    if !voice.status().ready {
        return false;
    }
    let voice_id = voice_id.filter(|v| super::VOICES.iter().any(|x| x.id == *v)).unwrap_or(super::VOICES[0].id);
    match take_speaker(voice, voice_id) {
        Ok((speaker, _)) => {
            keep_speaker(voice, speaker);
            true
        }
        Err(_) => false,
    }
}

/// The longest sentence a voice says to be heard before it is chosen, in characters.
const LONGEST_TRY: usize = 300;

/// The words to read aloud: an answer's, with the answer; or a sentence said only to hear the voice (V19).
fn what_to_read(opened: &ReadOpened, sessions: &Sessions) -> std::result::Result<(String, Option<crate::sessions::Message>), String> {
    if let Some(id) = opened.message.as_deref() {
        return sessions.message(id).map(|m| (m.content.clone(), Some(m))).map_err(|e| e.to_string());
    }
    match opened.say.as_deref().map(str::trim).filter(|say| !say.is_empty()) {
        Some(say) if say.chars().count() > LONGEST_TRY => Err(format!("A voice says {LONGEST_TRY} characters at most to be heard.")),
        Some(say) => Ok((say.to_string(), None)),
        None => Err("Say which answer to read aloud.".into()),
    }
}

/// Reads one answer aloud, with voice mode's voice: a sentence at a time, sent to the window as it is made
/// (24 kHz mono 16-bit, after the sentence's number in four bytes). `{"type":"stop"}` from the window, or its
/// closing, stops it at once. To the window: `ready`, `say` (each sentence and its text), `said`, `done`, `error`.
pub async fn read_aloud(mut socket: WebSocket, voice: Arc<Voice>, sessions: Arc<Sessions>, events: Arc<EventLog>, opened: ReadOpened) {
    let (words, message) = match what_to_read(&opened, &sessions) {
        Ok(found) => found,
        Err(why) => return refuse(socket, why).await,
    };
    let sentences = super::sentences_of(&words);
    if sentences.is_empty() {
        tell(&mut socket, json!({ "type": "done" })).await;
        return;
    }
    let _in_use = voice.in_use();
    if let Some(why) = voice.not_ready() {
        return refuse(socket, why).await;
    }
    let voice_id = opened.voice.as_deref().filter(|v| super::VOICES.iter().any(|x| x.id == *v)).unwrap_or(super::VOICES[0].id).to_string();
    // Another speaker pressed while one reads stops that read and starts this one at once: its speaker is being put
    // back, and is waited for a moment rather than another started.
    for _ in 0..25 {
        if voice.speakers_out.load(Ordering::Relaxed) == 0 || voice.speaker.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (mut speaker, was_ready) = match take_speaker(&voice, &voice_id) {
        Ok(s) => s,
        Err(why) => {
            tell(&mut socket, json!({ "type": "error", "message": why })).await;
            return;
        }
    };
    voice.speakers_out.fetch_add(1, Ordering::Relaxed);
    if let Some(message) = message {
        let _ = events.append("voice.read_aloud", Some(&message.session_id), json!({ "message": message.id, "voice": voice_id, "sentences": sentences.len(), "ready": was_ready }));
    }
    tell(&mut socket, json!({ "type": "ready", "sentences": sentences.len(), "sample_rate": 24000 })).await;
    // This read's sentences are numbered on from the last read's.
    let first = speaker.next;
    for (i, text) in sentences.iter().enumerate() {
        let mut payload = (first + i as u32).to_le_bytes().to_vec();
        payload.extend(text.as_bytes());
        let _ = send_frame(&mut speaker.stdin, b's', &payload).await;
    }
    let last = first + sentences.len() as u32 - 1;
    speaker.next = last + 1;
    let ours = |n: u32| (first..=last).contains(&n);
    let mut broken = false;
    loop {
        tokio::select! {
            from_window = socket.recv() => {
                match from_window {
                    Some(Ok(Message::Text(text))) if serde_json::from_str::<Value>(&text).ok().and_then(|v| v["type"].as_str().map(str::to_string)).as_deref() == Some("stop") => {
                        let _ = send_frame(&mut speaker.stdin, b'x', &[]).await;
                        break;
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                        let _ = send_frame(&mut speaker.stdin, b'x', &[]).await;
                        break;
                    }
                    _ => {}
                }
            }
            frame = speaker.frames.recv() => {
                let Some((kind, payload)) = frame else {
                    tell(&mut socket, json!({ "type": "error", "message": "The voice engine stopped." })).await;
                    broken = true;
                    break;
                };
                if kind == b'o' {
                    let n = payload.get(..4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                    if !ours(n) {
                        continue; // left behind by a read that was stopped
                    }
                    if socket.send(Message::Binary(payload.into())).await.is_err() { break }
                    continue;
                }
                let e = event_of(&payload);
                let n = e["sentence"].as_u64().unwrap_or(0) as u32;
                match e["event"].as_str().unwrap_or_default() {
                    "speaking" if ours(n) => {
                        tell(&mut socket, json!({ "type": "say", "sentence": n - first + 1, "text": sentences.get((n - first) as usize) })).await;
                    }
                    "said" if ours(n) => {
                        tell(&mut socket, json!({ "type": "said", "sentence": n - first + 1 })).await;
                        if n >= last {
                            tell(&mut socket, json!({ "type": "done" })).await;
                            break;
                        }
                    }
                    "error" => { tell(&mut socket, json!({ "type": "error", "message": e["message"] })).await; }
                    _ => {}
                }
            }
        }
    }
    voice.speakers_out.fetch_sub(1, Ordering::Relaxed);
    if broken || !speaker.running() {
        speaker.end().await;
    } else {
        keep_speaker(&voice, speaker);
    }
}

/// Dictation into the message box, with voice mode's ears: the window sends the microphone's sound (16 kHz mono
/// 16-bit) as binary messages, and is told each sentence once it is finished (`heard`, tidied as the person chose,
/// with what was `said` and what was `cut`), to put into the box.
/// Nothing is said in a session: the person sends it, or not. `{"type":"answer_now"}` ends the sentence being
/// spoken; closing the socket ends dictation. To the window: `ready`, `speech`, `waiting`, `heard`,
/// `heard_nothing`, `error`.
pub async fn dictate(mut socket: WebSocket, voice: Arc<Voice>, events: Arc<EventLog>, chat: Arc<crate::chat::Chat>, opened: ReadOpened) {
    let _in_use = voice.in_use();
    let Some((engine, mut stdin, mut stdout, _)) = engine_for(&mut socket, &voice, opened.voice.as_deref(), "hear").await else { return };
    let _ = events.append("voice.dictation", None, json!({}));
    tell(&mut socket, json!({ "type": "ready" })).await;
    let (frames_tx, mut frames) = tokio::sync::mpsc::channel::<(u8, Vec<u8>)>(256);
    let reader = tokio::spawn(async move {
        while let Ok(frame) = read_frame(&mut stdout).await {
            if frames_tx.send(frame).await.is_err() {
                break;
            }
        }
    });
    loop {
        tokio::select! {
            from_window = socket.recv() => {
                match from_window {
                    Some(Ok(Message::Binary(sound))) => {
                        if send_frame(&mut stdin, b'a', &sound).await.is_err() { break }
                    }
                    Some(Ok(Message::Text(text))) => {
                        if serde_json::from_str::<Value>(&text).ok().and_then(|v| v["type"].as_str().map(str::to_string)).as_deref() == Some("answer_now") {
                            let _ = send_frame(&mut stdin, b'n', &[]).await;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            frame = frames.recv() => {
                let Some((kind, payload)) = frame else {
                    tell(&mut socket, json!({ "type": "error", "message": "The voice engine stopped." })).await;
                    break;
                };
                if kind != b'e' { continue }
                let e = event_of(&payload);
                let kind = e["event"].as_str().unwrap_or_default().to_string();
                match kind.as_str() {
                    // Tidied as the person chose (V16, V17): what was taken out goes with it, and what was said.
                    "heard" => {
                        let said = e["text"].as_str().unwrap_or_default().to_string();
                        let how = chat.dictation_tidied();
                        let tidied = if how == "off" { crate::voice::tidy::Tidied { text: said.clone(), ..Default::default() } } else { chat.tidy_dictation(&said, opened.session.as_deref(), None, how == "model").await };
                        tell(&mut socket, json!({ "type": "heard", "text": tidied.text, "said": said, "cut": tidied.cut, "by": tidied.by })).await;
                    }
                    "speech" | "waiting" | "finished" | "heard_nothing" => { tell(&mut socket, json!({ "type": kind })).await; }
                    "error" => { tell(&mut socket, json!({ "type": "error", "message": e["message"] })).await; }
                    _ => {}
                }
            }
        }
    }
    reader.abort();
    end_engine(engine, stdin).await;
}
