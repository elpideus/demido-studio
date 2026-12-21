//! WhatsApp as the person (DECISIONS G20; research note 37): a linked device, through `demido-whatsapp`, a helper
//! program beside the core built on `whatsapp-rust` (MIT). Its library cannot be built into the core: only one
//! SQLite may be linked into a program, and its store's is not the core's.
//!
//! The helper keeps WhatsApp's keys in the account's own folder (`linked/<id>/whatsapp.db`, readable by the
//! person's user only), and speaks to the core in lines of JSON, one a message:
//!
//! - the core says `{"do":"send","n":1,"chat":"<jid>","text":"…"}` and `{"do":"sign_out"}`;
//! - the helper says `{"event":"qr","code":"…"}` (to scan, a new one now and then), `{"event":"pair_code",
//!   "code":"ABCD-EFGH"}` (to type on the phone), `{"event":"linked","id","name","phone"}`, `{"event":"chat",
//!   "id","name","kind"}`, `{"event":"message","chat","chat_name","kind","id","from_id","from_name","mine","text",
//!   "at"}`, `{"event":"answer","n":1,"line":{…}}` or `{"event":"answer","n":1,"error":"…"}`, and
//!   `{"event":"gone","why":"…"}` when the phone unlinked it.
//!
//! WhatsApp gives no chat's history on demand: what came since linking (and what the phone sent at linking) is
//! what there is.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

use super::{Heard, Line, NewChat, Order, Step};
use crate::{Error, Result};

const NAME: &str = if cfg!(windows) { "demido-whatsapp.exe" } else { "demido-whatsapp" };

/// Where the helper is: beside the `demido` program; in a development build, also in its own workspace's build.
pub fn helper_beside(exe: Option<PathBuf>) -> Option<PathBuf> {
    let exe = exe?;
    let dir = exe.parent()?;
    let beside = dir.join(NAME);
    if beside.is_file() {
        return Some(beside);
    }
    #[cfg(debug_assertions)]
    for up in dir.ancestors() {
        for kind in ["debug", "release"] {
            let built = up.join("helpers").join("whatsapp").join("target").join(kind).join(NAME);
            if built.is_file() {
                return Some(built);
            }
        }
    }
    None
}

/// A QR code as an SVG picture the window shows as it is.
fn qr_svg(code: &str) -> Option<String> {
    let qr = qrcode::QrCode::new(code.as_bytes()).ok()?;
    Some(qr.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).quiet_zone(true).build())
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

pub(super) fn line_from(v: &Value) -> Line {
    let some = |key: &str| Some(v[key].clone()).filter(|x| !x.is_null());
    Line {
        chat: text(v, "chat"),
        id: text(v, "id"),
        from_id: text(v, "from_id"),
        from_name: text(v, "from_name"),
        mine: v["mine"].as_bool().unwrap_or(false),
        text: text(v, "text"),
        at: v["at"].as_i64().unwrap_or_else(crate::now_ms),
        media: some("media"),
        quote: some("quote"),
        reactions: v["reactions"].as_array().cloned().unwrap_or_default(),
        forwarded: v["forwarded"] == true,
        state: v["state"].as_str().map(str::to_string),
        raw: v["raw"].as_str().map(str::to_string),
        extra: some("extra"),
        pinned: v["pinned"] == true,
        ..Line::default()
    }
}

/// What the helper said, as the store hears it. `None`: nothing for the store.
pub(super) fn heard_of(v: &Value) -> Option<Heard> {
    // A call: ringing, answered, ended, its voice (G42).
    if v["event"].as_str().is_some_and(|e| e.starts_with("call_")) {
        return super::calls::heard_of(v);
    }
    // A status is not a chat: it is someone's for a day (DECISIONS G31).
    let status = v["chat"] == "status@broadcast" || v["id"] == "status@broadcast";
    match v["event"].as_str()? {
        "chat" | "chat_state" if status => None,
        "message" if status => {
            let line = line_from(v);
            Some(Heard::Story(Box::new(super::Story {
                who: line.from_id,
                who_name: line.from_name,
                id: line.id,
                at: line.at,
                expires: line.at + 24 * 60 * 60 * 1000,
                text: line.text,
                media: line.media,
                extra: line.extra,
                seen: false,
                mine: line.mine,
                file: false,
                raw: line.raw,
            })))
        }
        "deleted" if status => Some(Heard::StoryGone { who: text(v, "from_id"), id: text(v, "id") }),
        "story_viewed" => Some(Heard::StoryViewed {
            ids: v["ids"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            who: v["who"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            at: v["at"].as_i64().unwrap_or_else(crate::now_ms),
        }),
        "receipt" | "reaction" | "edit" | "typing" if status => None,
        "qr" => Some(Heard::Step(Step { kind: "qr".into(), hint: None, show: qr_svg(v["code"].as_str()?), problem: None })),
        "pair_code" => Some(Heard::Step(Step { kind: "pair_code".into(), hint: None, show: Some(text(v, "code")), problem: None })),
        "linked" => Some(Heard::Linked { me: text(v, "id"), name: v["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("WhatsApp").to_string(), handle: text(v, "phone") }),
        "chat" => Some(Heard::Chats(vec![NewChat {
            id: text(v, "id"),
            name: text(v, "name"),
            kind: text(v, "kind"),
            unread: v["unread"].as_i64(),
            pinned: v["pinned"].as_bool(),
            archived: v["archived"].as_bool(),
            muted_until: v["muted_until"].as_i64().map(|t| if t > 0 { t * 1000 } else { t }),
            about: v["about"].as_str().map(str::to_string),
            members: Some(v["members"].clone()).filter(Value::is_array),
            // A community's group says its community; a channel says its followers and the person's role in it (G38).
            place: v["place"].as_str().filter(|p| !p.is_empty()).map(str::to_string),
            extra: Some(v["extra"].clone()).filter(Value::is_object),
            ..NewChat::default()
        }])),
        // A chat marked unread on the phone: only a chat kept here is marked (one id of the two may name none).
        "chat_state" if v["marked"].is_boolean() => Some(Heard::MarkedIs { chat: text(v, "id"), marked: v["marked"] == true }),
        "chat_state" => Some(Heard::Chats(vec![NewChat {
            id: text(v, "id"),
            pinned: v["pinned"].as_bool(),
            archived: v["archived"].as_bool(),
            muted_until: v["muted_until"].as_i64().map(|t| if t > 0 { t * 1000 } else { t }),
            ..NewChat::default()
        }])),
        "reaction" => {
            Some(Heard::Reaction { chat: text(v, "chat"), id: text(v, "id"), from_id: text(v, "from_id"), from_name: text(v, "from_name"), mine: v["mine"] == true, emoji: text(v, "emoji") })
        }
        "edit" => Some(Heard::Edit { chat: text(v, "chat"), id: text(v, "id"), text: text(v, "text") }),
        "deleted" => Some(Heard::Deleted { chat: text(v, "chat"), id: text(v, "id") }),
        // A channel's post: its reaction counts as they are now (G38).
        "changed" => Some(Heard::Changed { chat: text(v, "chat"), id: text(v, "id"), media: None, extra: Some(v["extra"].clone()).filter(Value::is_object) }),
        "receipt" => Some(Heard::Receipt { chat: text(v, "chat"), ids: v["ids"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(), state: text(v, "state") }),
        "typing" => Some(Heard::Typing { chat: text(v, "chat"), from_id: text(v, "from_id"), state: text(v, "state") }),
        "picture" => Some(Heard::Picture { id: text(v, "id") }),
        "read_elsewhere" => Some(Heard::ReadElsewhere { chat: text(v, "chat") }),
        "pinned" => Some(Heard::Pinned { chat: text(v, "chat"), ids: v["ids"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(), pinned: v["pinned"] == true }),
        "starred" => Some(Heard::Starred { chat: text(v, "chat"), id: text(v, "id"), starred: v["starred"] == true }),
        "sticker_faved" => Some(Heard::Faved(super::Faved {
            hash: text(v, "hash"),
            on: v["on"] == true,
            raw: text(v, "raw"),
            width: v["width"].as_i64(),
            height: v["height"].as_i64(),
            lottie: v["lottie"] == true,
            at: v["at"].as_i64().unwrap_or_else(crate::now_ms),
        })),
        "deleted_for_me" => Some(Heard::Gone4Me { chat: text(v, "chat"), id: text(v, "id") }),
        "cleared" => Some(Heard::Cleared { chat: text(v, "chat"), delete: v["delete"] == true }),
        "presence" => Some(Heard::Presence { who: text(v, "who"), online: v["online"] == true, last_seen: v["last_seen"].as_i64() }),
        "poll_vote" => {
            Some(Heard::PollVote { chat: text(v, "chat"), poll: text(v, "poll"), vote: json!({ "voter": v["voter"], "mine": v["mine"], "payload": v["payload"], "iv": v["iv"], "at": v["at"] }) })
        }
        // A message's chat is named only by what it says of itself (a group's name stays the group's); a sender's
        // own name stands in for a direct chat's until the address book names it.
        "message" => {
            let line = line_from(v);
            let kind = v["kind"].as_str().unwrap_or("direct").to_string();
            let name = text(v, "chat_name");
            let chat = NewChat { id: line.chat.clone(), name, kind, weak: true, ..NewChat::default() };
            Some(Heard::Said { chat, line: Box::new(line), count: v["old"] != true })
        }
        "name" => {
            let ids: Vec<String> = v["ids"].as_array()?.iter().filter_map(Value::as_str).filter(|i| !i.is_empty()).map(str::to_string).collect();
            let name = text(v, "name");
            (!ids.is_empty() && !name.trim().is_empty()).then(|| Heard::Name { ids, name, weak: v["weak"] == true })
        }
        "gone" => Some(Heard::Gone(v["why"].as_str().unwrap_or("WhatsApp unlinked this device.").to_string())),
        _ => None,
    }
}

/// What waits for the helper's answer: a message sent, or anything else asked.
enum Waiting {
    Line(oneshot::Sender<Result<Line>>),
    Value(oneshot::Sender<Result<Value>>),
}

/// Speaks with the helper until it ends.
async fn talk<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(read: R, mut write: W, tx: mpsc::Sender<Heard>, mut orders: mpsc::Receiver<Order>) -> Result<()> {
    let mut lines = read.lines();
    let mut waiting: HashMap<u64, Waiting> = HashMap::new();
    let mut n = 0u64;
    loop {
        tokio::select! {
            got = lines.next_line() => {
                let Some(line) = got.map_err(|e| Error::Net(format!("WhatsApp's helper could not be read ({e}).")))? else {
                    return Err(Error::Net("WhatsApp's helper stopped.".into()));
                };
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if v["event"] == "answer" {
                    let error = v["error"].as_str().map(|e| Error::Net(format!("WhatsApp did not do it: {e}")));
                    match v["n"].as_u64().and_then(|n| waiting.remove(&n)) {
                        Some(Waiting::Line(done)) => { let _ = done.send(match error { Some(e) => Err(e), None => Ok(line_from(&v["line"])) }); }
                        Some(Waiting::Value(done)) => { let _ = done.send(match error { Some(e) => Err(e), None => Ok(v) }); }
                        None => {}
                    }
                    continue;
                }
                if v["event"] == "problem" {
                    tracing::warn!("WhatsApp's helper: {}", v["text"].as_str().unwrap_or_default());
                    continue;
                }
                if let Some(heard) = heard_of(&v) && tx.send(heard).await.is_err() {
                    return Ok(());
                }
            }
            order = orders.recv() => match order {
                Some(Order::Send { chat, text, done }) => {
                    n += 1;
                    let said = json!({ "do": "send", "n": n, "chat": chat, "text": text }).to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        let _ = done.send(Err(Error::Net("WhatsApp's helper stopped.".into())));
                        return Err(Error::Net("WhatsApp's helper stopped.".into()));
                    }
                    waiting.insert(n, Waiting::Line(done));
                }
                Some(Order::Ask { mut what, done }) => {
                    n += 1;
                    what["n"] = json!(n);
                    let said = what.to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        let _ = done.send(Err(Error::Net("WhatsApp's helper stopped.".into())));
                        return Err(Error::Net("WhatsApp's helper stopped.".into()));
                    }
                    waiting.insert(n, Waiting::Value(done));
                }
                Some(Order::Tell { what }) => {
                    let said = what.to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        return Err(Error::Net("WhatsApp's helper stopped.".into()));
                    }
                }
                // WhatsApp gives no history on demand: what was kept is all there is.
                Some(Order::History { done, .. }) => { let _ = done.send(Ok(Vec::new())); }
                // A file is fetched whole into its place by the helper, which writes it as it comes (`stream.rs`).
                Some(Order::Fetch { chunks, .. }) => { let _ = chunks.send(Err(Error::Invalid("WhatsApp's files are fetched whole.".into()))).await; }
                Some(Order::SignOut { done }) => {
                    let _ = write.write_all(b"{\"do\":\"sign_out\"}\n").await;
                    let _ = write.flush().await;
                    // The helper says it is gone, or stops.
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(8), async { while let Ok(Some(_)) = lines.next_line().await {} }).await;
                    let _ = done.send(());
                    return Ok(());
                }
                None => return Ok(()),
            },
        }
    }
}

/// The helper's stand-in for the tests: it links when told, has a chat, and answers what is sent.
#[cfg(any(test, debug_assertions))]
#[derive(Default)]
pub struct StandIn {
    pub sent: std::sync::Mutex<Vec<(String, String)>>,
    pub signed_out: std::sync::atomic::AtomicBool,
    /// Every order other than sending words, as it came.
    pub asked: std::sync::Mutex<Vec<Value>>,
    pub sent_ids: std::sync::Mutex<Vec<String>>,
    /// What each message sent answered, and the files sent.
    pub quoted: std::sync::Mutex<Vec<Value>>,
    pub files: std::sync::Mutex<Vec<Value>>,
    /// What each message sent again carried (a sticker, a GIF, a favourite).
    pub copied: std::sync::Mutex<Vec<Value>>,
    /// Also a poll with a vote, a big video, a sticker, a link's preview and a pinned message (the window's trial).
    pub rich: bool,
    /// Charles calls a few seconds after linking (the window's trial of calls, G42).
    pub ring: bool,
}

#[cfg(any(test, debug_assertions))]
async fn stand_in(s: std::sync::Arc<StandIn>, phone: Option<String>, side: tokio::io::DuplexStream) {
    let (read, mut write) = tokio::io::split(side);
    let out = |v: Value| v.to_string() + "\n";
    let first = match &phone {
        Some(_) => json!({ "event": "pair_code", "code": "HERO-N123" }),
        None => json!({ "event": "qr", "code": "2@stand-in,qr" }),
    };
    let rich = s.rich;
    for v in [
        first,
        json!({ "event": "linked", "id": "15550001@s.whatsapp.net", "name": "Ada", "phone": "+15550001" }),
        json!({ "event": "chat", "id": "15550002@s.whatsapp.net", "name": "Charles", "kind": "direct" }),
        json!({ "event": "message", "chat": "15550002@s.whatsapp.net", "chat_name": "Charles", "kind": "direct", "id": "m1", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "text": "Tea at four?", "at": 2_000 }),
        // History, as the phone sends it at linking: a chat with no name of its own and WhatsApp's unread count,
        // an old message in it, then names: the address book's, and a name someone gave themselves.
        json!({ "event": "chat", "id": "15550003@s.whatsapp.net", "name": "", "kind": "direct", "unread": 3 }),
        json!({ "event": "message", "chat": "15550003@s.whatsapp.net", "chat_name": "", "kind": "direct", "id": "h1", "from_id": "15550003@s.whatsapp.net", "from_name": "", "mine": false, "text": "Hello from before.", "at": 1_000, "old": true }),
        json!({ "event": "name", "ids": ["15550003@s.whatsapp.net", "999@lid"], "name": "Mary" }),
        json!({ "event": "name", "ids": ["15550002@s.whatsapp.net"], "name": "Chuck", "weak": true }),
        // A voice message, in answer to the first; a reaction to it; a receipt for one of the person's own.
        json!({ "event": "message", "chat": "15550002@s.whatsapp.net", "chat_name": "", "kind": "direct", "id": "m2", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "text": "", "at": 2_500,
               "media": { "kind": "voice", "mime": "audio/ogg; codecs=opus", "seconds": 4, "size": 6 }, "raw": "cmF3", "quote": { "id": "m1", "from_id": "15550002@s.whatsapp.net", "text": "Tea at four?" } }),
        json!({ "event": "reaction", "chat": "15550002@s.whatsapp.net", "id": "m1", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "emoji": "👍" }),
        json!({ "event": "chat_state", "id": "15550002@s.whatsapp.net", "pinned": true }),
        // A sticker the person made a favourite on their phone, synced (G50); and one drawn in Lottie, which is not shown.
        json!({ "event": "sticker_faved", "hash": "ZmF2b3VyaXRl", "on": true, "raw": "ZmF2cmF3", "width": 512, "height": 512, "lottie": false, "at": 2_760 }),
        json!({ "event": "sticker_faved", "hash": "bG90dGll", "on": true, "raw": "bG90cmF3", "lottie": true, "at": 2_770 }),
        // A poll and a vote in it, a video big enough to be served as it comes, a sticker, a link's preview with
        // formatting and a mention, a message pinned.
        json!({ "event": "message", "chat": "15550002@s.whatsapp.net", "chat_name": "", "kind": "direct", "id": "p1", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "text": "", "at": 2_600, "raw": "cmF3",
               "media": { "kind": "poll", "question": "Tea or coffee?", "answers": [{ "text": "Tea", "voters": 0 }, { "text": "Coffee", "voters": 0 }], "multiple": false, "total": 0 } }),
        json!({ "event": "poll_vote", "chat": "15550002@s.whatsapp.net", "poll": "p1", "voter": "15550002@s.whatsapp.net", "mine": false, "payload": "AA==", "iv": "AA==", "at": 2_650 }),
        json!({ "event": "message", "chat": "15550002@s.whatsapp.net", "chat_name": "", "kind": "direct", "id": "v1", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "text": "The heron", "at": 2_700, "raw": "cmF3",
               "media": { "kind": "video", "mime": "video/mp4", "size": 1_200_000, "seconds": 12, "width": 640, "height": 360 } }),
        json!({ "event": "message", "chat": "15550002@s.whatsapp.net", "chat_name": "", "kind": "direct", "id": "k1", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "text": "", "at": 2_750, "raw": "cmF3",
               "media": { "kind": "sticker", "mime": "image/webp", "size": 30, "format": "webp", "sha": "c3RpY2tlcg==" } }),
        json!({ "event": "message", "chat": "15550002@s.whatsapp.net", "chat_name": "", "kind": "direct", "id": "l1", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "at": 2_800, "raw": "cmF3",
               "text": "*Look* at this, @15550001: https://example.org/herons", "extra": { "link": { "url": "https://example.org/herons", "title": "Herons of the marsh", "description": "Where they nest." }, "mentions": ["15550001@s.whatsapp.net"] } }),
        json!({ "event": "pinned", "chat": "15550002@s.whatsapp.net", "ids": ["l1"], "pinned": true }),
        // Charles's status: words on a colour, and a photo; as WhatsApp sends one, in its own place.
        json!({ "event": "message", "chat": "status@broadcast", "kind": "direct", "id": "st-a", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "at": crate::now_ms() - 3_600_000, "raw": "cmF3",
               "text": "Herons at the north pool today", "extra": { "background": 0xFF1E_6E4Fu32, "font": 0 } }),
        json!({ "event": "message", "chat": "status@broadcast", "kind": "direct", "id": "st-b", "from_id": "15550002@s.whatsapp.net", "from_name": "Charles", "mine": false, "at": crate::now_ms() - 1_800_000, "raw": "cmF3",
               "text": "The nest", "media": { "kind": "image", "mime": "image/jpeg", "size": 6 } }),
        // A community, its announcements and a group of its own; a channel the person follows (G38).
        json!({ "event": "chat", "id": "120363000000000100@g.us", "name": "Marsh Friends", "kind": "community", "about": "Everyone at the marsh." }),
        json!({ "event": "chat", "id": "120363000000000101@g.us", "name": "Marsh Friends", "kind": "group", "place": "Marsh Friends",
               "extra": { "community": "120363000000000100@g.us", "announcements": true, "general": false } }),
        json!({ "event": "chat", "id": "120363000000000102@g.us", "name": "Night walks", "kind": "group", "place": "Marsh Friends",
               "extra": { "community": "120363000000000100@g.us", "announcements": false, "general": false } }),
        json!({ "event": "chat", "id": "120363000000000200@newsletter", "name": "Heron News", "kind": "channel", "about": "News of herons.",
               "extra": { "followers": 1_250, "verified": true, "role": "subscriber" } }),
    ]
    .into_iter()
    .enumerate()
    .filter(|(i, _)| rich || *i < 13)
    .map(|(_, v)| v)
    {
        let _ = write.write_all(out(v).as_bytes()).await;
    }
    // A call, ringing on its own a few seconds after linking (the window's trial), or when a test asks.
    let ring =
        |call: &str, video: bool| out(json!({ "event": "call_incoming", "call": call, "from": ["999@lid", "15550002@s.whatsapp.net"], "name": "Charles", "video": video, "at": crate::now_ms() }));
    // A picture of Charles's camera (G46): not real H.264, only bytes to carry.
    let picture = |call: &str| {
        out(json!({ "event": "call_video", "call": call, "au": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [0u8, 0, 0, 1, 0x65, 9]), "key": true, "orientation": 1 }))
    };
    let (rang_tx, mut rang) = tokio::sync::mpsc::channel::<String>(4);
    if s.ring {
        let rang_tx = rang_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            let _ = rang_tx.send("c-window".into()).await;
        });
    }
    let read = tokio::io::BufReader::new(read);
    let mut lines = read.lines();
    loop {
        let line = tokio::select! {
            got = lines.next_line() => match got { Ok(Some(line)) => line, _ => break },
            Some(call) = rang.recv() => {
                let _ = write.write_all(ring(&call, false).as_bytes()).await;
                continue;
            }
        };
        let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        match v["do"].as_str() {
            // A frame of the person's voice in a call: kept to be looked at, unanswered.
            Some("call_audio") => s.asked.lock().unwrap().push(v.clone()),
            // A picture of the person's camera: kept, and shown back as Charles's, so a window's trial sees its own
            // pictures go all the way round (G46).
            Some("call_video") => {
                s.asked.lock().unwrap().push(v.clone());
                let back = json!({ "event": "call_video", "call": v["call"], "au": v["au"], "key": v["key"], "orientation": 0 });
                let _ = write.write_all(out(back).as_bytes()).await;
            }
            Some("stand_in_ring") => {
                let _ = write.write_all(ring(v["call"].as_str().unwrap_or("c-in"), v["video"] == true).as_bytes()).await;
                let _ = write.write_all(out(json!({ "event": "answer", "n": v["n"] })).as_bytes()).await;
            }
            // Charles asks to turn a voice call to video.
            Some("stand_in_ask_video") => {
                let asked = json!({ "event": "call_video_state", "call": v["call"], "state": "asked" });
                let _ = write.write_all(out(asked).as_bytes()).await;
                let _ = write.write_all(out(json!({ "event": "answer", "n": v["n"] })).as_bytes()).await;
            }
            Some("stand_in_miss") => {
                let missed = json!({ "event": "call_missed", "call": v["call"], "from": ["15550002@s.whatsapp.net"] });
                let _ = write.write_all(out(missed).as_bytes()).await;
                let _ = write.write_all(out(json!({ "event": "answer", "n": v["n"] })).as_bytes()).await;
            }
            Some("send") => {
                s.sent.lock().unwrap().push((text(&v, "chat"), text(&v, "text")));
                s.sent_ids.lock().unwrap().push(format!("s{}", v["n"]));
                if v["quote"].is_object() {
                    s.quoted.lock().unwrap().push(v["quote"].clone());
                }
                if v["file"].is_object() {
                    s.files.lock().unwrap().push(v["file"].clone());
                }
                if v["copy"].is_object() {
                    s.copied.lock().unwrap().push(v["copy"].clone());
                }
                let answer = json!({ "event": "answer", "n": v["n"], "line": { "chat": v["chat"], "id": format!("s{}", v["n"]), "from_id": "15550001@s.whatsapp.net", "from_name": "Ada", "mine": true, "text": v["text"], "at": 3_000 } });
                let _ = write.write_all(out(answer).as_bytes()).await;
            }
            Some("sign_out") => {
                s.signed_out.store(true, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            Some(what) => {
                s.asked.lock().unwrap().push(v.clone());
                let mut answer = json!({ "event": "answer", "n": v["n"] });
                match what {
                    // A small file at once; a big one written as it comes, as the helper decrypts one.
                    "download" if text(&v, "id") == "v1" => {
                        use tokio::io::AsyncWriteExt as _;
                        if let Ok(mut f) = tokio::fs::File::create(text(&v, "path")).await {
                            for part in 0..5u8 {
                                let _ = f.write_all(&vec![part; 240_000]).await;
                                let _ = f.flush().await;
                                tokio::time::sleep(std::time::Duration::from_millis(60)).await;
                            }
                        }
                    }
                    "download" => {
                        let _ = tokio::fs::write(text(&v, "path"), b"OggS..").await;
                    }
                    "status_post" => {
                        answer["story"] = json!({ "who": "", "who_name": "Ada", "id": format!("my-{}", v["n"]), "at": crate::now_ms(), "expires": crate::now_ms() + 86_400_000, "text": v["text"], "seen": true, "mine": true, "raw": "cmF3" })
                    }
                    // The hash WhatsApp names a sticker by: the favourite's, or the sticker's in Charles's chat.
                    "sticker_fave" => answer["hash"] = json!(if text(&v, "raw") == "ZmF2cmF3" { "ZmF2b3VyaXRl" } else { "c3RpY2tlcg==" }),
                    "group_new" => answer["chat"] = json!("120363000000000001@g.us"),
                    "group_set" => answer["problems"] = json!([]),
                    "group_link" => answer["link"] = json!("https://chat.whatsapp.com/HERONWATCH"),
                    "profile" => {
                        answer["name"] = json!("Ada");
                        answer["about"] = json!("Herons and coffee.");
                        answer["phone"] = json!("+15550001");
                    }
                    "privacy" => {
                        answer["settings"] = json!([{ "key": "last", "value": "contacts" }, { "key": "online", "value": "all" }, { "key": "profile", "value": "contacts" }, { "key": "status", "value": "contacts" }, { "key": "groupadd", "value": "all" }, { "key": "readreceipts", "value": "all" }])
                    }
                    "tally" => answer["answers"] = json!([{ "text": "Tea", "by": ["15550002@s.whatsapp.net"] }, { "text": "Coffee", "by": [] }]),
                    "check" => answer["id"] = json!(format!("{}@s.whatsapp.net", text(&v, "phone").chars().filter(char::is_ascii_digit).collect::<String>())),
                    "forward" => {
                        let lines: Vec<Value> = v["to"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|to| json!({ "chat": to, "id": format!("f{}", v["n"]), "from_id": "15550001@s.whatsapp.net", "mine": true, "text": "forwarded", "at": 3_500, "forwarded": true }))
                            .collect();
                        answer["lines"] = json!(lines);
                    }
                    "picture" => answer["url"] = Value::Null,
                    "info" => {
                        answer["name"] = json!("Heron Watch");
                        answer["about"] = json!("Birds on Saturdays.");
                        answer["members"] = json!([{ "id": "15550002@s.whatsapp.net", "admin": true }, { "id": "15550009@s.whatsapp.net", "admin": false }]);
                    }
                    "edit" if text(&v, "text") == "fail" => answer["error"] = json!("refused"),
                    "call" => answer["call"] = json!("c-out"),
                    // A channel's newest posts, by server id, with their reactions counted; then 50 before one.
                    "channel_posts" => {
                        let post = |id: u64, text: &str, at: i64, counts: Value| json!({ "chat": v["chat"], "id": id.to_string(), "from_id": v["chat"], "mine": false, "text": text, "at": at, "raw": "cmF3", "extra": { "counts": counts } });
                        answer["lines"] = json!([post(101, "Herons nest early this year.", 5_000, json!([{ "emoji": "👍", "count": 40 }])), post(102, "A grey heron at dawn.", 6_000, json!([]))]);
                    }
                    "older" if text(&v, "chat").ends_with("@newsletter") => {
                        answer["lines"] = json!([{ "chat": v["chat"], "id": "100", "from_id": v["chat"], "mine": false, "text": "Welcome to Heron News.", "at": 4_000 }]);
                    }
                    _ => {}
                }
                let _ = write.write_all(out(answer).as_bytes()).await;
                // Calls (G42): answered at the other end a moment later, with a frame of its voice; answered,
                // declined or hung up here.
                let call = v["call"].as_str().unwrap_or("c-out").to_string();
                let state = |state: &str, why: Option<&str>| out(json!({ "event": "call_state", "call": call, "state": state, "why": why }));
                match what {
                    "call" | "call_accept" => {
                        if what == "call" {
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                        let _ = write.write_all(state("connected", None).as_bytes()).await;
                        let voice = json!({ "event": "call_audio", "call": call, "pcm": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [7u8; 1920]) });
                        let _ = write.write_all(out(voice).as_bytes()).await;
                        if v["video"] == true {
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            let _ = write.write_all(out(json!({ "event": "call_video_state", "call": call, "state": "on" })).as_bytes()).await;
                            let _ = write.write_all(picture(&call).as_bytes()).await;
                        }
                    }
                    // The person's camera on: Charles's comes on too, with a picture.
                    "call_camera" if v["on"] == true => {
                        let _ = write.write_all(out(json!({ "event": "call_video_state", "call": call, "state": "on" })).as_bytes()).await;
                        let _ = write.write_all(picture(&call).as_bytes()).await;
                    }
                    "call_decline" => {
                        let _ = write.write_all(state("ended", Some("declined")).as_bytes()).await;
                    }
                    "call_hangup" => {
                        let _ = write.write_all(state("ended", Some("you hung up")).as_bytes()).await;
                    }
                    _ => {}
                }
                // A status of the person's seen by Charles, as his phone's receipt says (G41).
                if what == "status_post" {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    let viewed = json!({ "event": "story_viewed", "ids": [format!("my-{}", v["n"])], "who": ["999@lid", "15550002@s.whatsapp.net"], "at": crate::now_ms() });
                    let _ = write.write_all(out(viewed).as_bytes()).await;
                }
                // A channel open: WhatsApp tells its posts' reaction counts as they change.
                if what == "channel_posts" {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    let changed = json!({ "event": "changed", "chat": v["chat"], "id": "102", "extra": { "counts": [{ "emoji": "❤️", "count": 7 }] } });
                    let _ = write.write_all(out(changed).as_bytes()).await;
                }
                // What a receipt says of a message the person sent.
                if what == "read" {
                    let ids = s.sent_ids.lock().unwrap().clone();
                    let _ = write.write_all(out(json!({ "event": "receipt", "chat": "15550002@s.whatsapp.net", "ids": ids, "state": "read" })).as_bytes()).await;
                }
            }
            None => {}
        }
    }
}

#[derive(Clone)]
pub enum Way {
    /// The helper program, where it is (`None`: not with this Demido).
    Helper(Option<PathBuf>),
    #[cfg(any(test, debug_assertions))]
    StandIn(std::sync::Arc<StandIn>),
}

impl Way {
    pub async fn run(self, folder: PathBuf, phone: Option<String>, tx: mpsc::Sender<Heard>, orders: mpsc::Receiver<Order>) -> Result<()> {
        match self {
            Way::Helper(None) => Err(Error::Invalid(format!("WhatsApp's helper program ({NAME}) is not with this Demido. It is built apart from the core: see helpers/whatsapp."))),
            Way::Helper(Some(program)) => {
                std::fs::create_dir_all(&folder)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
                }
                let log = std::fs::File::create(folder.join("helper.log"))?;
                let mut command = tokio::process::Command::new(program);
                command.arg("--store").arg(folder.join("whatsapp.db"));
                if let Some(phone) = &phone {
                    command.arg("--phone").arg(phone);
                }
                let mut child = command
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(log)
                    .kill_on_drop(true)
                    .spawn()
                    .map_err(|e| Error::Other(format!("WhatsApp's helper did not start ({e}).")))?;
                let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return Err(Error::Other("WhatsApp's helper has no input or output.".into())) };
                let ended = talk(tokio::io::BufReader::new(stdout), stdin, tx, orders).await;
                let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
                ended
            }
            #[cfg(any(test, debug_assertions))]
            Way::StandIn(s) => {
                let (core_side, helper_side) = tokio::io::duplex(64 * 1024);
                tokio::spawn(stand_in(s, phone, helper_side));
                let (read, write) = tokio::io::split(core_side);
                talk(tokio::io::BufReader::new(read), write, tx, orders).await
            }
        }
    }
}
