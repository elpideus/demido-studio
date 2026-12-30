//! What WhatsApp says, told to the core whole and in its order.
//!
//! The library offers to call a function for each event, but a function of its own kind: a few run at once, so two
//! events may change places (a message and its edit), and once 256 wait the newest are thrown away, as when an account
//! was away for a week. So its events are taken in where it says them (`Ear`), which never waits, into a queue as long as
//! it has to be, and told from there one after another. What asks WhatsApp something and waits for it (a group's name,
//! what is read once at each connection) has a queue of its own, so that nothing said waits for an answer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use whatsapp_rust::prelude::*;
use whatsapp_rust::sync_task::MajorSyncTask;
use whatsapp_rust::wacore::appstate::patch_decode::WAPatchName;
use whatsapp_rust::wacore::types::events::{EventHandler, EventInterest};
use whatsapp_rust::wacore::types::presence::{ChatActivity, PresenceStatus, ReceiptType};

use crate::acks::ACKS;
use crate::{all_ids, calls, channels, describe, groups, heard, history, lasting, rules, say, say_name};

/// What waits to be told.
pub enum Came {
    Said(Arc<Event>),
    /// The library gave up its connection for good, after what is before this in the queue. Answers whether the core
    /// was told why.
    Over(oneshot::Sender<bool>),
}

/// What is asked of WhatsApp because of what it said.
#[derive(PartialEq)]
enum Slow {
    /// Connected: the groups, the channels, and what an account linked by an older Demido has not read yet.
    Connected,
    /// A group changed: what it is now.
    Group(Jid),
}

/// Where the library says its events. It is called on the connection's own path, so it only puts them in the queue.
pub struct Ear(pub mpsc::UnboundedSender<Came>);

impl EventHandler for Ear {
    fn handle_event(&self, event: Arc<Event>) {
        match &*event {
            // WhatsApp's word on what was sent is waited for by the order that sent it, which is not in this queue.
            Event::ServerAck(a) => {
                if a.class.as_deref().is_none_or(|c| c == "message")
                    && let Some(chat) = ACKS.heard(&a.id, a.error.clone())
                    && !chat.ends_with("@newsletter")
                {
                    let line = json!({ "event": "receipt", "chat": chat, "ids": [a.id], "state": "sent" });
                    tokio::spawn(async move {
                        // After the answer that said nobody knew, if that is only just on its way.
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        say(line);
                    });
                }
            }
            Event::Disconnected(_) => {
                ACKS.broke();
                let _ = self.0.send(Came::Said(event));
            }
            _ => {
                let _ = self.0.send(Came::Said(event));
            }
        }
    }

    fn interest(&self) -> EventInterest {
        EventInterest::of(KINDS)
    }
}

/// The files that say what an account has read already, beside its store.
pub struct Read(String);

impl Read {
    pub fn of(store: &str) -> Self {
        Self(store.into())
    }

    fn path(&self, what: &str) -> String {
        format!("{}.{what}-read", self.0)
    }

    fn has(&self, what: &str) -> bool {
        std::path::Path::new(&self.path(what)).exists()
    }

    fn done(&self, what: &str) {
        let _ = std::fs::write(self.path(what), b"");
    }
}

/// Tells the core what WhatsApp says, one after another, until nothing more can come.
pub async fn tell_all(client: Arc<Client>, read: Read, mut came: mpsc::UnboundedReceiver<Came>) {
    let read = Arc::new(read);
    let (slow, slowly) = mpsc::unbounded_channel();
    tokio::spawn(ask_all(client.clone(), read.clone(), slowly));
    while let Some(came) = came.recv().await {
        match came {
            Came::Said(event) => tell(&client, &event, &slow, &read).await,
            Came::Over(told) => drop(told.send(ENDED.load(Relaxed))),
        }
    }
}

async fn ask_all(client: Arc<Client>, read: Arc<Read>, mut slowly: mpsc::UnboundedReceiver<Slow>) {
    while let Some(first) = slowly.recv().await {
        // The same thing said several times (a group whose name and picture changed) is asked once.
        let mut all = vec![first];
        while let Ok(next) = slowly.try_recv() {
            if !all.contains(&next) {
                all.push(next);
            }
        }
        for one in all {
            match one {
                Slow::Connected => {
                    groups(&client).await;
                    channels(&client).await;
                    read_once(&client, &read).await;
                }
                Slow::Group(id) => group(&client, &id).await,
            }
        }
    }
}

/// The core was told why the connection is over for good.
static ENDED: AtomicBool = AtomicBool::new(false);

/// The connection is over until the person does something: `gone`, the link itself is over; `refused`, WhatsApp does not
/// let the account in now.
fn ended(event: &str, why: String) {
    ENDED.store(true, Relaxed);
    say(json!({ "event": event, "why": why }));
}

/// Something said of a chat, or of someone, under both of the ids WhatsApp may name them by: the core keeps a chat under
/// one of them (DECISIONS G34).
pub async fn under_both(client: &Client, of: &Jid, key: &str, line: Value) {
    for id in all_ids(client, &[of.to_non_ad().to_string()]).await {
        let mut line = line.clone();
        line[key] = json!(id);
        say(line);
    }
}

/// How long, in words: "3 hours".
fn how_long(d: Duration) -> String {
    let (n, unit) = match d.as_secs() {
        s if s < 3600 => (s.div_ceil(60).max(1), "minute"),
        s if s < 2 * 86_400 => (s.div_ceil(3600), "hour"),
        s => (s.div_ceil(86_400), "day"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// Up to when the clearing, the deletion or the reading of a chat goes, in milliseconds: its last message then, which
/// WhatsApp counts in seconds; else when it was done. What came later is not touched, also when an old one is said again.
fn upto(last: Option<i64>, done: Option<i64>) -> Option<i64> {
    last.filter(|t| *t > 0).map(|t| t * 1000 + 999).or(done)
}

/// What is listened to and what is done with each, in one table: nothing can be handled here that was never asked for.
macro_rules! told {
    (($client:ident, $event:ident, $slow:ident, $read:ident) $($kind:ident($e:pat) => $do:expr,)+) => {
        pub const KINDS: &[EventKind] = &[EventKind::ServerAck, $(EventKind::$kind),+];

        async fn tell($client: &Arc<Client>, $event: &Event, $slow: &mpsc::UnboundedSender<Slow>, $read: &Read) {
            match $event {
                $(Event::$kind($e) => $do,)+
                _ => {}
            }
        }
    };
}

told! {
    (client, event, slow, read)

    // ── The link ──
    PairingQrCode(q) => say(json!({ "event": "qr", "code": q.code })),
    PairingCode(c) => say(json!({ "event": "pair_code", "code": c.code })),
    PairingCodeError(e) => {
        log::warn!("no pairing code: {}", e.error);
        say(json!({ "event": "pair_code", "problem": "WhatsApp gave no code for this number. Check the number, or scan the QR code instead." }))
    },
    // Nobody scanned any of them; with a code to type still good, WhatsApp goes on waiting.
    PairingQrCodesExhausted(e) => if e.disconnected {
        ended("refused", "The code was not scanned in time. Connect again for a new one.".into())
    },
    PairSuccess(p) => {
        // A new link: its first sync brings the address book; nothing to ask again.
        read.done("names");
        read.done("chats");
        read.done("favourites");
        say(json!({ "event": "linked", "id": p.id.to_string(), "name": client.push_name(), "phone": format!("+{}", p.id.user) }))
    },
    Connected(_) => {
        ENDED.store(false, Relaxed);
        if let Some(pn) = client.pn() {
            say(json!({ "event": "linked", "id": pn.to_string(), "name": client.push_name(), "phone": format!("+{}", pn.user) }));
        }
        say(json!({ "event": "connected" }));
        crate::orders::away(client).await;
        let _ = slow.send(Slow::Connected);
    },
    // The library connects again by itself, after pauses that grow.
    Disconnected(d) => {
        log::warn!("disconnected: {}", d.reason);
        say(json!({ "event": "disconnected", "why": "The connection to WhatsApp broke." }))
    },
    LoggedOut(l) => {
        log::warn!("logged out: {:?}", l.reason);
        ended("gone", "WhatsApp unlinked Demido (on the phone, under Linked devices, or for a reason of its own). Link it again.".into())
    },
    TemporaryBan(b) => {
        log::warn!("banned for a while: {}", b.code);
        ended("refused", format!("WhatsApp has blocked this account for {}. Open WhatsApp on the phone to see why, and connect again here after that.", how_long(b.expire)))
    },
    StreamReplaced(_) => ended("refused", "Another program connected with this same link (another copy of Demido, perhaps), so this one was let go of. Close the other one, and connect again here.".into()),
    ClientOutdated(_) => ended("refused", "WhatsApp does not take this version of Demido any more. Update Demido, and connect again.".into()),
    // The library goes on by itself after the ones that pass; after the others it stops, and the core starts anew.
    ConnectFailure(f) => {
        log::warn!("not let in: {:?} {}", f.reason, f.message.as_deref().unwrap_or_default());
        if !f.reason.should_reconnect() {
            say(json!({ "event": "problem", "text": "WhatsApp did not let Demido in" }))
        }
    },

    // ── Messages ──
    Messages(_) => for m in event.messages() {
        heard(client, &MessageContext::from_inbound(m, client.clone())).await;
    },
    HistorySync(h) => if let Some(sync) = h.get() {
        history(client, sync).await;
    },
    // Delivered, read, played: about the person's own messages. Read on another of the person's devices: the chat is
    // read there, up to these. And someone saw one of the person's statuses: who, and when (DECISIONS G41).
    Receipt(r) => {
        let ids: Vec<String> = r.message_ids.iter().map(|i| i.to_string()).collect();
        if r.source.chat.to_string() == "status@broadcast" {
            if matches!(r.r#type, ReceiptType::Read | ReceiptType::Played) && !r.source.is_from_me {
                let who = all_ids(client, &[r.source.sender.to_non_ad().to_string()]).await;
                say(json!({ "event": "story_viewed", "ids": ids, "who": who, "at": r.timestamp.as_millis() }));
            }
            return;
        }
        // Who it is that has it, or read it: what a group's message says of each of them.
        let (who, at) = (r.source.sender.to_non_ad().to_string(), r.timestamp.as_millis());
        let line = match &r.r#type {
            ReceiptType::Delivered => json!({ "event": "receipt", "ids": ids, "state": "delivered", "who": who, "at": at }),
            ReceiptType::Read => json!({ "event": "receipt", "ids": ids, "state": "read", "who": who, "at": at }),
            ReceiptType::Played => json!({ "event": "receipt", "ids": ids, "state": "played", "who": who, "at": at }),
            ReceiptType::ReadSelf | ReceiptType::PlayedSelf => json!({ "event": "read_elsewhere", "ids": ids }),
            _ => return,
        };
        under_both(client, &r.source.chat, "chat", line).await;
    },
    StarUpdate(u) => under_both(client, &u.chat_jid, "chat", json!({ "event": "starred", "id": u.message_id, "starred": u.action.starred.unwrap_or(false) })).await,
    DeleteMessageForMeUpdate(u) => under_both(client, &u.chat_jid, "chat", json!({ "event": "deleted_for_me", "id": u.message_id })).await,

    // ── Chats and people ──
    // A contact as the person saved it on their phone: the strongest name there is.
    ContactUpdate(c) => {
        let a = &c.action;
        let name = a.full_name.clone().filter(|n| !n.is_empty()).or_else(|| a.first_name.clone().filter(|n| !n.is_empty())).or_else(|| a.username.clone().filter(|n| !n.is_empty()));
        if let Some(n) = name {
            let ids: Vec<String> = [Some(c.jid.to_string()), a.lid_jid.clone(), a.pn_jid.clone()].into_iter().flatten().collect();
            say_name(client, &ids, &n, false).await;
        }
    },
    ChatPresence(p) => {
        let state = match p.state {
            ChatActivity::RecordingAudio => "recording",
            ChatActivity::Typing => "typing",
            _ => "paused",
        };
        say(json!({ "event": "typing", "chat": p.source.chat.to_string(), "from_id": p.source.sender.to_string(), "state": state }));
    },
    // Online, or last seen: for those the person has a chat open with (`presence` subscribes).
    Presence(p) => under_both(client, &p.from, "who", json!({ "event": "presence", "online": p.status == PresenceStatus::Available, "last_seen": p.last_seen.map(|t| t.as_millis()) })).await,
    PictureUpdate(p) => under_both(client, &p.jid, "id", json!({ "event": "picture", "removed": p.removed })).await,
    PinUpdate(p) => under_both(client, &p.jid, "id", json!({ "event": "chat_state", "pinned": p.action.pinned.unwrap_or(false) })).await,
    ArchiveUpdate(a) => under_both(client, &a.jid, "id", json!({ "event": "chat_state", "archived": a.action.archived.unwrap_or(false) })).await,
    MuteUpdate(m) => {
        // In milliseconds, as WhatsApp's actions say it. (Its end of all time is said as -1.)
        let until = if m.action.muted.unwrap_or(false) { m.action.mute_end_timestamp.filter(|t| *t > 0 && *t < 7_258_118_400_000).unwrap_or(-1) } else { 0 };
        under_both(client, &m.jid, "id", json!({ "event": "chat_state", "muted_until": until })).await;
    },
    // Read on the phone (or another device): read here too, up to there; marked unread there: marked here too.
    MarkChatAsReadUpdate(m) => if m.action.read.unwrap_or(false) {
        let upto = upto(m.action.message_range.as_option().and_then(|r| r.last_message_timestamp), m.action_timestamp.map(|t| t.as_millis()));
        under_both(client, &m.jid, "chat", json!({ "event": "read_elsewhere", "upto": upto })).await;
    } else {
        under_both(client, &m.jid, "id", json!({ "event": "chat_state", "marked": true })).await;
    },
    DeleteChatUpdate(u) => {
        let upto = upto(u.action.message_range.as_option().and_then(|r| r.last_message_timestamp), u.action_timestamp.map(|t| t.as_millis()));
        under_both(client, &u.jid, "chat", json!({ "event": "cleared", "delete": true, "upto": upto })).await;
    },
    ClearChatUpdate(u) => {
        let upto = upto(u.action.message_range.as_option().and_then(|r| r.last_message_timestamp), u.action_timestamp.map(|t| t.as_millis()));
        under_both(client, &u.jid, "chat", json!({ "event": "cleared", "delete": false, "keep_starred": !u.delete_starred, "upto": upto })).await;
    },
    GroupUpdate(g) => drop(slow.send(Slow::Group(g.group_jid.clone()))),
    // The favourite chats, all of them and in their order, each time one changes on any of the person's devices.
    FavoritesUpdate(u) => {
        let mut chats = Vec::new();
        for f in &u.action.favorites {
            if let Some(id) = &f.id {
                chats.push(all_ids(client, std::slice::from_ref(id)).await);
            }
        }
        say(json!({ "event": "favourites", "chats": chats }));
    },
    // A sticker made a favourite, or no longer, on any of the person's devices.
    FavoriteStickerUpdate(u) => say(describe::faved(u)),
    // A channel open in the window: its posts' reaction counts as they change (G38).
    NewsletterLiveUpdate(u) => for m in &u.messages {
        let counts: Vec<Value> = m.reactions.iter().map(|r| json!({ "emoji": r.code, "count": r.count })).collect();
        say(json!({ "event": "changed", "chat": u.newsletter_jid.to_string(), "id": m.server_id.to_string(), "extra": { "counts": counts } }));
    },

    // ── Calls (G42): someone rings, a call is answered or ends; missed; taken on another device ──
    IncomingCall(c) => calls::heard(client, c).await,
    MissedCall(m) => calls::missed(client, &m.call_id, &m.from).await,
    CallEndedElsewhere(e) => calls::elsewhere(&e.call_id),
}

/// A group as it is now: its name, its description, and the community it is part of.
async fn group(client: &Client, id: &Jid) {
    let Ok(meta) = client.groups().fetch_metadata(id).await else { return };
    let kind = if meta.is_parent_group { "community" } else { "group" };
    let mut chat = json!({ "event": "chat", "id": id.to_string(), "name": meta.subject, "kind": kind, "about": meta.description, "lasting": lasting(&meta) });
    chat["extra"] = json!({ "community": meta.parent_group_jid.as_ref().map(|p| p.to_string()), "announcements": meta.is_default_sub_group, "general": meta.is_general_chat });
    rules(&meta, &mut chat["extra"]);
    if let Some(parent) = &meta.parent_group_jid
        && let Ok(p) = client.groups().fetch_metadata(parent).await
    {
        chat["place"] = json!(p.subject);
    }
    say(chat);
}

/// Some of an account's state, whole, once more: the library keeps the version it has and skips a snapshot no newer, so
/// it is set back to none, as at linking. Whether it was: not when the connection broke meanwhile.
async fn read_again(client: &Arc<Client>, all: &[WAPatchName]) -> bool {
    let backend = client.persistence_manager().backend();
    for name in all {
        let _ = backend.set_version(name.as_str(), Default::default()).await;
        let _ = backend.clear_mutation_macs(name.as_str()).await;
        client.process_sync_task(MajorSyncTask::AppStateSync { name: *name, full_sync: true }).await;
    }
    client.is_session_ready()
}

/// What comes in full at linking, for an account that was linked before Demido kept it: asked for once more, once.
async fn read_once(client: &Arc<Client>, read: &Read) {
    // The names of the person's address book.
    if !read.has("names") {
        if !read_again(client, &[WAPatchName::CriticalUnblockLow]).await {
            return;
        }
        read.done("names");
        eprintln!("demido-whatsapp: the address book was read again: {} names so far, {} with both ids", crate::NAMES.load(Relaxed), crate::BOTH.load(Relaxed));
    }
    // Pinned, archived and muted chats.
    if !read.has("chats") {
        if !read_again(client, &[WAPatchName::RegularLow, WAPatchName::RegularHigh, WAPatchName::Regular]).await {
            return;
        }
        read.done("chats");
        read.done("stickers");
        read.done("favourites");
        eprintln!("demido-whatsapp: pinned, archived and muted chats were read again");
    }
    // Favourite chats.
    if !read.has("favourites") {
        if !read_again(client, &[WAPatchName::RegularHigh]).await {
            return;
        }
        read.done("favourites");
        eprintln!("demido-whatsapp: favourite chats were read again");
    }
    // Favourite stickers.
    if !read.has("stickers") {
        if !read_again(client, &[WAPatchName::RegularLow]).await {
            return;
        }
        read.done("stickers");
        eprintln!("demido-whatsapp: favourite stickers were read again");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whatsapp_rust::wacore::types::events::{CoreEventBus, PairingQrCode};

    fn code(n: usize) -> Event {
        Event::PairingQrCode(PairingQrCode::builder().code(n.to_string()).timeout(Duration::from_secs(20)).build())
    }

    #[tokio::test]
    async fn a_burst_of_events_is_taken_in_whole_and_in_order() {
        let (ear, mut came) = mpsc::unbounded_channel();
        let bus = CoreEventBus::new();
        let _listening = bus.subscribe_handler(Arc::new(Ear(ear)));
        // Many times what the library's own delivery holds, with nobody taking them meanwhile.
        for n in 0..5_000 {
            bus.dispatch(code(n));
        }
        for n in 0..5_000 {
            let Ok(Came::Said(event)) = came.try_recv() else { panic!("the event {n} was lost") };
            assert!(matches!(&*event, Event::PairingQrCode(q) if q.code == n.to_string()), "event {n}");
        }
    }

    #[test]
    fn what_rings_and_what_changes_live_is_asked_for() {
        let wanted = Ear(mpsc::unbounded_channel().0).interest();
        for kind in [
            EventKind::IncomingCall,
            EventKind::MissedCall,
            EventKind::CallEndedElsewhere,
            EventKind::NewsletterLiveUpdate,
            EventKind::FavoriteStickerUpdate,
            EventKind::FavoritesUpdate,
            EventKind::Messages,
            EventKind::ServerAck,
        ] {
            assert!(wanted.wants(kind), "{kind:?}");
        }
    }

    #[test]
    fn a_chat_is_cleared_up_to_its_last_message_then() {
        assert_eq!(upto(Some(1_700_000_000), Some(5)), Some(1_700_000_000_999), "its whole second");
        assert_eq!(upto(Some(0), Some(5)), Some(5));
        assert_eq!(upto(None, None), None);
    }

    #[test]
    fn how_long_is_said_in_words() {
        assert_eq!(how_long(Duration::from_secs(20)), "1 minute");
        assert_eq!(how_long(Duration::from_secs(3 * 3600)), "3 hours");
        assert_eq!(how_long(Duration::from_secs(3 * 86_400 - 5)), "3 days");
    }
}
