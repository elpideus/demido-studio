//! demido-whatsapp: WhatsApp as a linked device, for Demido's core (DECISIONS G20, G24; research note 37).
//!
//! Started by the core for one account, with `--store <file>` (WhatsApp's keys, in the account's own folder) and,
//! to link by a code typed on the phone instead of a QR code, `--phone <number>`. It speaks lines of JSON: what
//! WhatsApp says goes out on its standard output, the core's orders come in on its standard input (the core's
//! `linked/whatsapp.rs` says what each line is). Its log goes to standard error, which the core keeps in a file.
//!
//! What WhatsApp sends is passed on as it comes: chats and their names, messages with what they carry (pictures,
//! videos, round videos, voice messages, files, stickers, places, contacts, polls) and hold (a link's preview,
//! mentions), replies, reactions, votes, edits, deletions and pins, delivery and read receipts, typing, presence,
//! pictures changed, messages starred or deleted for the person, chats pinned, archived, muted, cleared or deleted.
//! It is told whole and in WhatsApp's order (`events.rs`).
//!
//! What the core asks is done (`orders.rs`), and is said to be done when WhatsApp says so (`acks.rs`): sending (words, files, voice messages, stickers, polls, replies),
//! forwarding, fetching a file as it comes, a picture, a group's members, reacting, voting and counting votes,
//! marking as read or unread, typing, presence, older messages, editing, deleting (for everyone or the person),
//! pinning and starring messages, pinning, archiving, muting, clearing and deleting chats, blocking, and finding
//! whether a number is on WhatsApp.

mod acks;
mod calls;
mod describe;
mod events;
mod orders;

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::AsyncBufReadExt;
use tokio::sync::{mpsc, oneshot};
use whatsapp_rust::pair_code::PairCodeOptions;
use whatsapp_rust::prelude::*;

use describe::{describe, shown};
use events::{Came, under_both};

/// One line out to the core. A lock keeps each line whole.
pub fn say(v: Value) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn kind_of(chat: &str) -> &'static str {
    if chat.ends_with("@g.us") {
        "group"
    } else if chat.ends_with("@newsletter") {
        "channel"
    } else {
        "direct"
    }
}

/// How many names came, and how many could be told by both of their ids: for the log, which keeps no name.
pub(crate) static NAMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub(crate) static BOTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Every id someone goes by: WhatsApp names a person by their number (`…@s.whatsapp.net`) or by a private id
/// (`…@lid`), and a chat may be under either. The map between them is the library's.
pub(crate) async fn all_ids(client: &Client, ids: &[String]) -> Vec<String> {
    let mut all: Vec<String> = ids.iter().filter(|i| !i.is_empty()).cloned().collect();
    for id in ids {
        if let Ok(jid) = id.parse::<Jid>()
            && let Ok(Some(e)) = client.get_lid_pn_entry(&jid).await
        {
            all.push(format!("{}@lid", e.lid));
            all.push(format!("{}@s.whatsapp.net", e.phone_number));
        }
    }
    all.sort();
    all.dedup();
    all
}

pub(crate) async fn say_name(client: &Client, ids: &[String], name: &str, weak: bool) {
    let all = all_ids(client, ids).await;
    NAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if all.iter().any(|i| i.ends_with("@lid")) && all.iter().any(|i| i.ends_with("@s.whatsapp.net")) {
        BOTH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    say(json!({ "event": "name", "ids": all, "name": name, "weak": weak }));
}

/// A message's state as WhatsApp keeps it for the person's own (history's `status`).
fn state_of(status: Option<i32>) -> Option<&'static str> {
    match status? {
        2 => Some("sent"),
        3 => Some("delivered"),
        4 => Some("read"),
        5 => Some("played"),
        _ => None,
    }
}

/// Messages from history are old: they are kept, not counted as new. Each chat's unread count is WhatsApp's own.
pub(crate) async fn history(client: &Client, sync: &wa::HistorySync) {
    for p in &sync.pushnames {
        if let (Some(id), Some(pushname)) = (&p.id, &p.pushname)
            && !pushname.is_empty()
        {
            say_name(client, std::slice::from_ref(id), pushname, true).await;
        }
    }
    for c in &sync.conversations {
        let id = c.id.clone();
        let name = c.name.clone().or_else(|| c.display_name.clone()).unwrap_or_default();
        say(
            json!({ "event": "chat", "id": id, "name": name, "kind": kind_of(&id), "unread": c.unread_count.unwrap_or(0), "pinned": c.pinned.unwrap_or(0) > 0, "archived": c.archived.unwrap_or(false), "muted_until": c.mute_end_time.unwrap_or(0) }),
        );
        let mut messages: Vec<&wa::WebMessageInfo> = c.messages.iter().filter_map(|m| m.message.as_option()).collect();
        messages.sort_by_key(|m| m.message_timestamp.unwrap_or(0));
        for m in messages {
            let Some(body) = m.message.as_option() else { continue };
            let mut d = describe(body);
            if !shown(&d) {
                continue;
            }
            let key = &m.key;
            let mine = key.from_me.unwrap_or(false);
            let from = key.participant.clone().or_else(|| m.participant.clone()).unwrap_or_else(|| id.clone());
            let reactions: Vec<Value> = m
                .reactions
                .iter()
                .filter(|r| r.text.as_deref().is_some_and(|t| !t.is_empty()))
                .map(|r| {
                    let k = r.key.as_option();
                    let by_me = k.and_then(|k| k.from_me).unwrap_or(false);
                    json!({ "from_id": k.and_then(|k| k.participant.clone()).unwrap_or_else(|| if by_me { String::new() } else { id.clone() }), "mine": by_me, "emoji": r.text })
                })
                .collect();
            let fields = json!({
                "event": "message", "chat": id, "chat_name": if kind_of(&id) == "group" { name.clone() } else { String::new() }, "kind": kind_of(&id),
                "id": key.id.clone().unwrap_or_default(), "from_id": from, "from_name": m.push_name.clone().unwrap_or_default(),
                "mine": mine, "at": m.message_timestamp.unwrap_or(0) as i64 * 1000, "old": true, "reactions": reactions,
                "state": if mine { state_of(m.status.map(|s| s as i32)) } else { None },
            });
            for (k, v) in fields.as_object().into_iter().flatten() {
                d[k] = v.clone();
            }
            say(d);
        }
    }
}

/// A message as it comes: a reaction, an edit or a deletion of another, or one to show. What is said of another is said
/// under both of the chat's ids.
pub(crate) async fn heard(client: &Client, ctx: &MessageContext) {
    let s = &ctx.info.source;
    let chat = s.chat.to_string();
    let base = ctx.message.get_base_message();
    if let Some(r) = base.reaction_message.as_option() {
        let target = r.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        let line = json!({ "event": "reaction", "id": target, "from_id": s.sender.to_string(), "from_name": ctx.info.push_name, "mine": s.is_from_me, "emoji": r.text.clone().unwrap_or_default() });
        under_both(client, &s.chat, "chat", line).await;
        return;
    }
    // A message pinned in the chat, or no longer.
    if let Some(p) = base.pin_in_chat_message.as_option() {
        let target = p.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        let pinned = p.r#type.map(|t| t as i32) == Some(1);
        under_both(client, &s.chat, "chat", json!({ "event": "pinned", "ids": [target], "pinned": pinned })).await;
        return;
    }
    // A vote in a poll, encrypted for the poll's own key: the core keeps it with the poll, to be counted.
    if let Some(p) = base.poll_update_message.as_option() {
        let poll = p.poll_creation_message_key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        if let Some(v) = p.vote.as_option() {
            let line = json!({
                "event": "poll_vote", "poll": poll, "voter": s.sender.to_string(), "mine": s.is_from_me,
                "payload": describe::b64(v.enc_payload.as_deref().unwrap_or_default()), "iv": describe::b64(v.enc_iv.as_deref().unwrap_or_default()),
                "at": ctx.info.timestamp.as_millis(),
            });
            under_both(client, &s.chat, "chat", line).await;
        }
        return;
    }
    if let Some(p) = base.protocol_message.as_option() {
        let target = p.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        match p.r#type.map(|t| t as i32) {
            Some(0) => under_both(client, &s.chat, "chat", json!({ "event": "deleted", "id": target, "from_id": s.sender.to_string() })).await,
            Some(14) => {
                if let Some(edited) = p.edited_message.as_option() {
                    let d = describe(edited);
                    under_both(client, &s.chat, "chat", json!({ "event": "edit", "id": target, "text": d["text"] })).await;
                }
            }
            _ => {}
        }
        return;
    }
    let mut d = describe(&ctx.message);
    if !shown(&d) {
        return;
    }
    // A channel's post is known by its server id, as its history and its reactions know it (G38).
    let channel = chat.ends_with("@newsletter");
    let id = if channel && ctx.info.server_id > 0 { ctx.info.server_id.to_string() } else { ctx.info.id.to_string() };
    let fields = json!({
        "event": "message", "chat": chat, "chat_name": if s.is_group || s.is_from_me || channel { String::new() } else { ctx.info.push_name.to_string() },
        "kind": kind_of(&chat), "id": id, "from_id": s.sender.to_string(),
        "from_name": ctx.info.push_name.to_string(), "mine": s.is_from_me, "at": ctx.info.timestamp.as_millis(),
        "state": if s.is_from_me { Some("sent") } else { None },
    });
    for (k, v) in fields.as_object().into_iter().flatten() {
        d[k] = v.clone();
    }
    say(d);
}

/// The library's log on standard error, which the core keeps in the account's `helper.log`: warnings, and what
/// the app state sync does. It writes ids and counts, not what people say.
struct Log;
impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn || (m.target().contains("AppState") && m.level() <= log::Level::Info)
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("{} [{}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

/// Every group the person is in, with its name and members, and the community it is part of (DECISIONS G38): one
/// question, at each connection. A community itself is said as one, not as a chat.
pub(crate) async fn groups(client: &Client) {
    // Each group's summary, then all of their members in one more question.
    let Ok(all) = client.groups().list_participating().await else { return };
    let names: std::collections::HashMap<String, String> = all.iter().map(|g| (g.id.to_string(), g.subject.clone().unwrap_or_default())).collect();
    let ids: Vec<Jid> = all.iter().map(|g| g.id.clone()).collect();
    let Ok(found) = client.groups().fetch_metadata_batch(&ids).await else { return };
    for g in found.into_iter().filter_map(|r| match r {
        whatsapp_rust::GroupLookupResult::Found(g) => Some(g),
        _ => None,
    }) {
        let id = g.id.clone();
        let members: Vec<Value> = g.participants.iter().map(|p| json!({ "id": p.jid.to_string(), "phone": p.phone_number.as_ref().map(|j| j.to_string()), "lid": p.lid.as_ref().map(|j| j.to_string()), "admin": format!("{:?}", p.participant_type) != "Member" })).collect();
        let community = g.parent_group_jid.as_ref().map(|p| p.to_string());
        let community_name = community.as_ref().and_then(|c| names.get(c)).cloned();
        let extra = json!({ "community": community, "announcements": g.is_default_sub_group, "general": g.is_general_chat });
        let kind = if g.is_parent_group { "community" } else { "group" };
        say(json!({ "event": "chat", "id": id.to_string(), "name": g.subject, "kind": kind, "about": g.description, "members": members, "place": community_name, "extra": extra }));
    }
}

/// The channels the person follows (G38): each as a chat, with how many follow it, whether WhatsApp verified it,
/// and the person's role in it.
pub(crate) async fn channels(client: &Client) {
    let Ok(all) = client.newsletter().list_subscribed().await else { return };
    for c in all {
        let role = c.role.map(|r| format!("{r:?}").to_lowercase());
        let extra = json!({ "followers": c.subscriber_count, "verified": format!("{:?}", c.verification) == "Verified", "role": role, "picture_url": c.picture_url });
        say(json!({ "event": "chat", "id": c.jid.to_string(), "name": c.name, "kind": "channel", "about": c.description, "extra": extra }));
    }
}

#[tokio::main]
async fn main() {
    let _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
    let args: Vec<String> = std::env::args().collect();
    // Which build this is: the release's version, stamped as the core's is, so the two that travel together say so.
    if args.iter().any(|a| a == "--version") {
        println!("demido-whatsapp {}", option_env!("DEMIDO_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")));
        return;
    }
    let Some(store) = arg(&args, "--store") else {
        eprintln!("demido-whatsapp: give --store <file>");
        std::process::exit(2);
    };
    let phone = arg(&args, "--phone");
    let backend = match whatsapp_rust::store::SqliteStore::open(&store).await {
        Ok(b) => b,
        Err(e) => {
            say(json!({ "event": "problem", "text": format!("the store could not be opened ({e})") }));
            std::process::exit(1);
        }
    };
    let (queue, came) = mpsc::unbounded_channel();
    let mut builder =
        Bot::builder().with_backend(backend).with_device_props(whatsapp_rust::wacore::store::DevicePropsOverride::new().with_os("Demido Studio")).with_event_handler(events::Ear(queue.clone()));
    if let Some(phone) = phone {
        builder = builder.with_pair_code(PairCodeOptions { phone_number: phone, ..Default::default() });
    }
    let bot = match builder.build().await {
        Ok(b) => b,
        Err(e) => {
            say(json!({ "event": "problem", "text": format!("WhatsApp's client could not be made ({e})") }));
            std::process::exit(1);
        }
    };
    let mut handle = bot.spawn();
    let client: Arc<Client> = handle.client();
    tokio::spawn(events::tell_all(client.clone(), events::Read::of(&store), came));
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let over = loop {
        let line = tokio::select! {
            line = lines.next_line() => line,
            // WhatsApp's client gave up its connection, and does not make it again.
            _ = &mut handle => break true,
        };
        let Ok(Some(line)) = line else { break false };
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v["do"] == "sign_out" {
            // What came of it is in the helper's log: WhatsApp told, and this computer's copy of the account removed.
            log::info!("unlinked: {:?}", client.logout().await);
            say(json!({ "event": "gone", "why": "Unlinked from Demido." }));
            break false;
        }
        // A frame of the person's voice in a call: in its order, at once, unanswered.
        if v["do"] == "call_audio" {
            calls::audio(&v);
            continue;
        }
        if v["do"] == "call_video" {
            calls::video(&v);
            continue;
        }
        tokio::spawn(orders::handle(client.clone(), v));
    };
    if over {
        // Why, if WhatsApp said it, is told before this: then the core lets go of the helper, and starts none until the
        // person says so. Else the helper stops, and the core starts it again after a pause.
        let (told, why_told) = oneshot::channel();
        let _ = queue.send(Came::Over(told));
        if why_told.await.unwrap_or(false) {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && !v["n"].is_null()
                {
                    say(json!({ "event": "answer", "n": v["n"], "error": "WhatsApp is not connected now" }));
                }
            }
        }
    }
    if let Err(e) = handle.shutdown().await.into_result() {
        log::warn!("the helper stopped untidily: {e}");
    }
    // Now, also while the core holds the standard input open: the read that waits on it would keep the program going.
    std::process::exit(0);
}
