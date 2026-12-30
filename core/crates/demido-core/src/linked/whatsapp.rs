//! WhatsApp as the person (DECISIONS G20; research note 37): a linked device, through `demido-whatsapp`, a helper
//! program beside the core built on `whatsapp-rust` (MIT). Its library cannot be built into the core: only one
//! SQLite may be linked into a program, and its store's is not the core's.
//!
//! The helper keeps WhatsApp's keys in the account's own folder (`linked/<id>/whatsapp.db`, readable by the
//! person's user only), and speaks to the core in lines of JSON, one a message:
//!
//! - the core says `{"do":"send","n":1,"within":60000,"sid":"3EB0…","chat":"<jid>","text":"…"}` (`within`: how many
//!   milliseconds are left to begin it, after which it is not to be done; `sid`: the id the message is sent with, the same
//!   at every try, so that the phones it reaches show one message), `{"do":"connect"}` (now, not after a pause) and
//!   `{"do":"sign_out"}`;
//! - the helper says `{"event":"qr","code":"…"}` (to scan, a new one now and then), `{"event":"pair_code",
//!   "code":"ABCD-EFGH"}` (to type on the phone), `{"event":"linked","id","name","phone"}`, `{"event":"chat",
//!   "id","name","kind"}`, `{"event":"message","chat","chat_name","kind","id","from_id","from_name","mine","text",
//!   "at"}`, `{"event":"answer","n":1,"line":{…}}` or `{"event":"answer","n":1,"error":"…"}` (with `"unknown":true`
//!   when it may have been done all the same), `{"event":"connected"}` and `{"event":"disconnected","why":"…"}` (it
//!   connects again by itself), `{"event":"gone","why":"…"}` when the phone unlinked it, and `{"event":"refused",
//!   "why":"…"}` when WhatsApp does not let the account in though the link holds (banned for a while, Demido too old).
//!
//!
//! And, for what a chat has beside its messages (DECISIONS G65, G66, G68; every time in milliseconds):
//!
//! - a `message` says how long it stays (`lasts`, in seconds; `expires`, when it goes; `stays`: someone kept it), and in
//!   `extra` whom it names (`mentions`, `everyone`, `for_me`); a `chat` or `chat_state` says `lasting` and `muted_until`
//!   (-1: always; 0: not); `{"event":"stays"}`, `{"event":"favourites","chats":[[ids of one]]}` and
//!   `{"event":"receipt","chat","ids","state","who","at"}`, one for each member of a group;
//! - the core says `mentions` and `lasting` with what it sends or changes, `{"do":"chat_set","muted_until","lasting"}`,
//!   `favourites`, `keep`, `pin` with `lasts`, `group_requests` (with `who` and `let_in` to answer them), `group_about`
//!   and `group_join` (by the link's code), and the group's rules in `group_set`.
//!
//! WhatsApp gives no chat's history on demand: what came since linking (and what the phone sent at linking) is
//! what there is.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::orders::Reply;
use super::{Heard, Line, NewChat, Order, ReadTo, Step};
use crate::{Error, Result};

pub(crate) const NAME: &str = if cfg!(windows) { "demido-whatsapp.exe" } else { "demido-whatsapp" };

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
        extra: beside(v),
        pinned: v["pinned"] == true,
        edited: v["edited"] == true,
        deleted: v["deleted"] == true,
        starred: v["starred"] == true,
        // Where the chat's messages disappear: at a time, or so long after it came; not one that someone kept in the chat.
        expires: v["expires"].as_i64().or_else(|| v["lasts"].as_i64().filter(|l| *l > 0).map(|l| v["at"].as_i64().unwrap_or_else(crate::now_ms) + l * 1000)).filter(|_| v["stays"] != true),
        ..Line::default()
    }
}

/// What a message holds beside its words, and whether someone kept it in a chat whose messages disappear.
fn beside(v: &Value) -> Option<Value> {
    let mut extra = v["extra"].is_object().then(|| v["extra"].clone());
    if v["stays"] == true {
        extra.get_or_insert_with(|| json!({}))["stays"] = json!(true);
    }
    extra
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
        "pair_code" => Some(Heard::Step(Step { kind: "pair_code".into(), hint: None, show: v["code"].as_str().map(str::to_string), problem: v["problem"].as_str().map(str::to_string) })),
        "linked" => Some(Heard::Linked { me: text(v, "id"), name: v["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("WhatsApp").to_string(), handle: text(v, "phone") }),
        "chat" => Some(Heard::Chats(vec![NewChat {
            id: text(v, "id"),
            name: text(v, "name"),
            kind: text(v, "kind"),
            unread: v["unread"].as_i64(),
            pinned: v["pinned"].as_bool(),
            archived: v["archived"].as_bool(),
            muted_until: v["muted_until"].as_i64(),
            lasting: v["lasting"].as_i64(),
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
            muted_until: v["muted_until"].as_i64(),
            lasting: v["lasting"].as_i64(),
            ..NewChat::default()
        }])),
        "reaction" => {
            Some(Heard::Reaction { chat: text(v, "chat"), id: text(v, "id"), from_id: text(v, "from_id"), from_name: text(v, "from_name"), mine: v["mine"] == true, emoji: text(v, "emoji") })
        }
        "edit" => Some(Heard::Edit { chat: text(v, "chat"), id: text(v, "id"), text: text(v, "text"), extra: Some(v["extra"].clone()).filter(Value::is_object) }),
        // Kept in a chat whose messages disappear, or no longer.
        "stays" => Some(Heard::Stays { chat: text(v, "chat"), id: text(v, "id"), stays: v["stays"] == true }),
        "favourites" => Some(Heard::Favourites(v["chats"].as_array()?.iter().map(|ids| ids.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()).collect())),
        "deleted" => Some(Heard::Deleted { chat: text(v, "chat"), id: text(v, "id") }),
        // A channel's post: its reaction counts as they are now (G38).
        "changed" => Some(Heard::Changed { chat: text(v, "chat"), id: text(v, "id"), media: None, extra: Some(v["extra"].clone()).filter(Value::is_object) }),
        "receipt" => Some(Heard::Receipt {
            chat: text(v, "chat"),
            ids: v["ids"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            state: text(v, "state"),
            who: v["who"].as_str().map(str::to_string),
            at: v["at"].as_i64(),
        }),
        "typing" => Some(Heard::Typing { chat: text(v, "chat"), from_id: text(v, "from_id"), state: text(v, "state") }),
        "picture" => Some(Heard::Picture { id: text(v, "id") }),
        "read_elsewhere" => {
            let upto = match (v["ids"].as_array(), v["upto"].as_i64()) {
                (Some(ids), _) => ReadTo::These(ids.iter().filter_map(Value::as_str).map(str::to_string).collect()),
                (None, Some(at)) => ReadTo::Time(at),
                (None, None) => ReadTo::All,
            };
            Some(Heard::ReadElsewhere { chat: text(v, "chat"), upto })
        }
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
        "cleared" => Some(Heard::Cleared { chat: text(v, "chat"), delete: v["delete"] == true, upto: v["upto"].as_i64(), keep_starred: v["keep_starred"] == true }),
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
        "connected" => Some(Heard::Connected),
        "disconnected" => Some(Heard::Broke(v["why"].as_str().unwrap_or("The connection to WhatsApp broke.").to_string())),
        "refused" => Some(Heard::Refused(v["why"].as_str().unwrap_or("WhatsApp does not let this account in now.").to_string())),
        "gone" => Some(Heard::Gone(v["why"].as_str().unwrap_or("WhatsApp unlinked this device.").to_string())),
        _ => None,
    }
}

/// What an order's answer says: what was asked for, that it was not done, or that nobody knows.
fn answered(v: Value) -> Result<Value> {
    let Some(why) = v["error"].as_str() else { return Ok(v) };
    if v["unknown"] == true {
        tracing::info!("WhatsApp did not say whether an order was done: {why}");
        return Err(Error::Unsure("WhatsApp did not say whether this was done. Look in the chat before you do it again.".into()));
    }
    Err(Error::Net(crate::refused::whatsapp(why)))
}

/// Speaks with the helper until it ends. The orders it had not answered then are let go of: one that was begun is not
/// known to be done or not (`Came::Unknown`).
async fn talk<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(read: R, mut write: W, tx: mpsc::Sender<Heard>, mut orders: mpsc::Receiver<Order>) -> Result<()> {
    let mut lines = read.lines();
    let mut waiting: HashMap<u64, Reply<Value>> = HashMap::new();
    let mut n = 0u64;
    // What went wrong in the helper last: why it stopped, if it does.
    let mut problem: Option<String> = None;
    let stopped = |problem: &Option<String>| Error::Net(problem.as_ref().map_or("WhatsApp's helper stopped.".into(), |p| format!("WhatsApp's helper stopped: {p}.")));
    loop {
        tokio::select! {
            got = lines.next_line() => {
                let Some(line) = got.map_err(|e| {
                    tracing::warn!("WhatsApp's helper could not be read: {e}");
                    Error::Net("WhatsApp's helper stopped answering.".into())
                })? else {
                    return Err(stopped(&problem));
                };
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    tracing::warn!("WhatsApp's helper said something that could not be read ({} characters)", line.len());
                    continue;
                };
                if v["event"] == "answer" {
                    if let Some(done) = v["n"].as_u64().and_then(|n| waiting.remove(&n)) {
                        done.send(answered(v));
                    }
                    continue;
                }
                if v["event"] == "problem" {
                    let what = v["text"].as_str().unwrap_or_default();
                    tracing::warn!("WhatsApp's helper: {what}");
                    // What its library said is in the log; the person is told what it was about.
                    problem = Some(what.split(" (").next().unwrap_or_default().trim_end_matches('.').to_string());
                    continue;
                }
                if let Some(heard) = heard_of(&v) && tx.send(heard).await.is_err() {
                    return Ok(());
                }
            }
            order = orders.recv() => match order {
                Some(Order::Ask { mut what, until, done }) => {
                    // Begun here: from now on only the helper can say what became of it, or that its time was up.
                    if !done.begin() {
                        continue;
                    }
                    n += 1;
                    what["n"] = json!(n);
                    what["within"] = json!(until.saturating_duration_since(Instant::now()).as_millis() as u64);
                    let said = what.to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        // A line that did not reach the helper whole is not read: it was not done.
                        done.send(Err(Error::Net("WhatsApp's helper stopped, so this was not done. Demido is starting it again: try again in a moment.".into())));
                        return Err(stopped(&problem));
                    }
                    waiting.insert(n, done);
                }
                Some(Order::Tell { what }) => {
                    let said = what.to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        return Err(stopped(&problem));
                    }
                }
                // A file is fetched whole into its place by the helper, which writes it as it comes (`stream.rs`).
                Some(Order::Fetch { chunks, .. }) => { let _ = chunks.try_send(Err(Error::Invalid("WhatsApp's files are fetched whole.".into()))); }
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
    /// When the window's trial began: what the chats hold is dated back from it. 0, for the tests: the times are as written.
    pub since: i64,
    /// Charles calls a few seconds after linking (the window's trial of calls, G42).
    pub ring: bool,
    /// The next account is of another number: one that is linked already is not linked twice.
    pub another: std::sync::atomic::AtomicBool,
    /// How many times the helper was started.
    pub tried: std::sync::atomic::AtomicUsize,
    /// What becomes of the next messages sent, one after another; those after them go at once.
    pub fates: std::sync::Mutex<std::collections::VecDeque<super::telegram::Fate>>,
    /// Lines the helper is to say, once `news` says there are some.
    pub says: std::sync::Mutex<Vec<Value>>,
    pub news: tokio::sync::Notify,
}

#[cfg(any(test, debug_assertions))]
async fn stand_in(s: std::sync::Arc<StandIn>, phone: Option<String>, side: tokio::io::DuplexStream) {
    // In the window's trial what is sent is sent now; a test has a time it can count on.
    let rich = s.rich;
    let at = move |set: i64| if rich { crate::now_ms() } else { set };
    let (read, mut write) = tokio::io::split(side);
    let out = |v: Value| v.to_string() + "\n";
    let first = match &phone {
        Some(_) => json!({ "event": "pair_code", "code": "HERO-N123" }),
        None => json!({ "event": "qr", "code": "2@stand-in,qr" }),
    };
    let rich = s.rich;
    let number = if s.another.load(std::sync::atomic::Ordering::SeqCst) { "15550002" } else { "15550001" };
    // Linked already, it has nothing to show the person.
    let again = s.tried.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0;
    for v in [
        if again { json!({ "event": "connected" }) } else { first },
        json!({ "event": "linked", "id": format!("{number}@s.whatsapp.net"), "name": "Ada", "phone": format!("+{number}") }),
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
    .map(|(_, mut v)| {
        if let Some(at) = v["at"].as_i64() {
            v["at"] = json!(super::stand_in::dated(s.since, at));
        }
        v
    })
    .chain(Some(s.since).filter(|t| *t > 0).into_iter().flat_map(super::stand_in::crew))
    {
        let _ = write.write_all(out(v).as_bytes()).await;
    }
    let _ = write.write_all(out(json!({ "event": "connected" })).as_bytes()).await;
    // A call, ringing on its own a few seconds after linking (the window's trial), or when a test asks.
    let ring =
        |call: &str, video: bool| out(json!({ "event": "call_incoming", "call": call, "from": ["999@lid", "15550002@s.whatsapp.net"], "name": "Charles", "video": video, "at": crate::now_ms() }));
    // A picture of Charles's camera (G46): not real H.264, only bytes to carry.
    let picture = |call: &str| {
        out(json!({ "event": "call_video", "call": call, "au": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [0u8, 0, 0, 1, 0x65, 9]), "key": true, "orientation": 1 }))
    };
    let (rang_tx, mut rang) = tokio::sync::mpsc::channel::<String>(4);
    let (late_tx, mut late) = tokio::sync::mpsc::unbounded_channel::<Value>();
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
            Some(answer) = late.recv() => {
                let _ = write.write_all(out(answer).as_bytes()).await;
                continue;
            }
            _ = s.news.notified() => {
                let says = std::mem::take(&mut *s.says.lock().unwrap());
                for v in says {
                    let _ = write.write_all(out(v).as_bytes()).await;
                }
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
                use super::telegram::Fate;
                let fate = s.fates.lock().unwrap().pop_front();
                if let Some(Fate::No(why)) = fate {
                    let _ = write.write_all(out(json!({ "event": "answer", "n": v["n"], "error": why })).as_bytes()).await;
                    continue;
                }
                let id = text(&v, "sid");
                // The phones it reaches show one message, however often it is sent with the same id.
                if !s.sent_ids.lock().unwrap().contains(&id) {
                    s.sent.lock().unwrap().push((text(&v, "chat"), text(&v, "text")));
                    s.sent_ids.lock().unwrap().push(id.clone());
                    if v["quote"].is_object() {
                        s.quoted.lock().unwrap().push(v["quote"].clone());
                    }
                    if v["file"].is_object() {
                        s.files.lock().unwrap().push(v["file"].clone());
                    }
                    if v["contact"].is_object() {
                        s.files.lock().unwrap().push(v["contact"].clone());
                    }
                    if v["copy"].is_object() {
                        s.copied.lock().unwrap().push(v["copy"].clone());
                    }
                }
                // The crew's chat has dates of today, and what is sent there is its newest.
                let named = v["mentions"].as_array().filter(|m| !m.is_empty()).map(|m| json!({ "mentions": m }));
                // A file is described as the helper describes one it sent: without where it lay here.
                let mut carried = if v["file"].is_object() { v["file"].clone() } else { v["contact"].clone() };
                if let Some(file) = carried.as_object_mut() {
                    file.remove("path");
                }
                let sent_at = if v["chat"] == super::stand_in::CREW { crate::now_ms() } else { at(3_000) };
                let answer = json!({ "event": "answer", "n": v["n"], "line": { "chat": v["chat"], "id": id, "from_id": "15550001@s.whatsapp.net", "from_name": "Ada", "mine": true, "text": v["text"], "at": sent_at, "media": carried, "state": if v["chat"] == super::stand_in::CREW { json!("sent") } else { Value::Null }, "extra": named } });
                match fate {
                    // It went, and the helper stops before it can say so.
                    Some(Fate::Breaks) => return,
                    Some(Fate::Late(by)) => {
                        let late = late_tx.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(by).await;
                            let _ = late.send(answer);
                        });
                    }
                    _ => {
                        let _ = write.write_all(out(answer).as_bytes()).await;
                    }
                }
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
                        answer["story"] = json!({ "who": "", "who_name": "Ada", "id": v["sid"], "at": crate::now_ms(), "expires": crate::now_ms() + 86_400_000, "text": v["text"], "seen": true, "mine": true, "raw": "cmF3" })
                    }
                    // The hash WhatsApp names a sticker by: the favourite's, or the sticker's in Charles's chat.
                    "sticker_fave" => answer["hash"] = json!(if text(&v, "raw") == "ZmF2cmF3" { "ZmF2b3VyaXRl" } else { "c3RpY2tlcg==" }),
                    "group_new" => answer["chat"] = json!("120363000000000001@g.us"),
                    "group_set" => answer["problems"] = json!([]),
                    "group_link" => answer["link"] = json!("https://chat.whatsapp.com/HERONWATCH"),
                    "group_requests" if v["who"].is_array() => {}
                    "group_requests" => answer["requests"] = super::stand_in::requests(if s.since > 0 { s.since } else { 6_000_000 }),
                    "group_about" => {
                        answer["id"] = json!("120363000000000400@g.us");
                        answer["name"] = json!("Night herons");
                        answer["about"] = json!("Walks after dark.");
                        answer["members"] = json!(34);
                        answer["asks"] = json!(text(&v, "link") == "ASKSFIRST");
                    }
                    "group_join" => {
                        answer["chat"] = json!("120363000000000400@g.us");
                        answer["waits"] = json!(text(&v, "link") == "ASKSFIRST");
                    }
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
                        answer["lines"] = json!([{ "chat": v["to"], "id": v["sid"], "from_id": "15550001@s.whatsapp.net", "mine": true, "text": "forwarded", "at": at(3_500), "forwarded": true }])
                    }
                    "picture" => answer["url"] = Value::Null,
                    "info" if text(&v, "id") == super::stand_in::CREW => {
                        let crew = super::stand_in::crew(1).swap_remove(0);
                        for k in ["name", "about", "members", "extra", "lasting"] {
                            answer[k] = crew[k].clone();
                        }
                    }
                    "info" if text(&v, "id") == "120363000000000400@g.us" => {
                        answer["name"] = json!("Night herons");
                        answer["about"] = json!("Walks after dark.");
                        answer["members"] = json!([{ "id": "15550002@s.whatsapp.net", "admin": true }, { "id": "15550001@s.whatsapp.net", "admin": false }]);
                    }
                    "info" => {
                        answer["name"] = json!("Heron Watch");
                        // The group that was just made says nothing of itself, and WhatsApp gives none then.
                        if text(&v, "id") != "120363000000000001@g.us" {
                            answer["about"] = json!("Birds on Saturdays.");
                        }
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
                    let viewed = json!({ "event": "story_viewed", "ids": [v["sid"]], "who": ["999@lid", "15550002@s.whatsapp.net"], "at": crate::now_ms() });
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
                let mut child = command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(log).kill_on_drop(true).spawn().map_err(|e| {
                    tracing::warn!("WhatsApp's helper did not start: {e}");
                    Error::Other(match e.kind() {
                        std::io::ErrorKind::PermissionDenied => "This computer does not let Demido start its helper for WhatsApp.".into(),
                        std::io::ErrorKind::NotFound => "Demido's helper for WhatsApp is missing. Install Demido again.".into(),
                        _ => "Demido's helper for WhatsApp did not start.".into(),
                    })
                })?;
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
