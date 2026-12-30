//! The person's own WhatsApp, Telegram and Discord accounts (DECISIONS G17 to G25; research note 37).
//!
//! Bots (`bots`) are the services' allowed way and their own accounts. Here is the other way, which the owner
//! decided on behind a warning (G2): the person links their own account, and Demido reads their chats and sends
//! as them when they say so in the window. Each service is spoken to by the core alone:
//!
//! - **Discord**, with the account's token, on Discord's REST API and Gateway (`discord`). Discord forbids it.
//! - **Telegram**, by MTProto through `grammers`, with the person's own api_id, their phone number, the code
//!   Telegram sends them and their password if they have one (`telegram`).
//! - **WhatsApp**, as a linked device, through a helper program beside the core (`whatsapp`), because its library
//!   cannot be built into the core (note 37: one SQLite per program).
//!
//! Every account, its chats and what was said in them are kept in the database; each account's secret (a token,
//! a session) is kept in the vault (`linked.<id>`), never given back. What other people write is data (G6).
//! Nothing here marks a message as read at the service: a chat's unread count is Demido's own.
//!
//! These messages reach real people. Each account is kept connected by itself (`connection`); what the window asks of
//! it is done in its time or not at all (`orders`); a message is sent once, however often it is tried (`sends`); and
//! what was missed while Demido was away is found again (`history`).

pub mod discord;
pub mod telegram;
pub mod whatsapp;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use rusqlite::OptionalExtension as _;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use utoipa::ToSchema;

pub use orders::Order;

use crate::connection::{Link, Standing, State, keep_connected};
use crate::db::Db;
use crate::events::EventLog;
use crate::vault::Vault;
use crate::{Error, Result, now_ms};

/// A linked account, as the window sees it. Never its secret.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = LinkedAccount)]
pub struct Account {
    pub id: String,
    /// `whatsapp`, `telegram` or `discord`.
    pub service: String,
    /// The name the service shows for it.
    pub name: String,
    /// Its username or phone number there.
    pub handle: String,
    /// Its own id there, by which messages name it. Empty until it is known.
    #[serde(default)]
    pub me: String,
    /// `linking` (a step is waiting for the person) or `linked`.
    pub state: String,
    /// What linking waits for, while it does.
    pub step: Option<Step>,
    /// Whether its connection to the service is kept now: made, or made again when it breaks.
    pub running: bool,
    /// Why it is not connected, when it is not.
    pub problem: Option<String>,
    /// How its connection stands: connected, broken and tried again at a time, refused… `None` when Demido keeps none
    /// (it is being linked, or the service ended the link).
    #[serde(default)]
    pub connection: Option<Standing>,
    pub secret: Option<crate::vault::KeyFacts>,
    /// Whether opening a chat in Demido tells the people who wrote that it was read (read receipts), as the
    /// service's own app does. Default on; the person turns it off for the account.
    pub send_read: bool,
    pub created_at: i64,
}

/// What linking an account waits for: a code the service sent the person, their password, or the phone to scan
/// or type a code Demido shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = LinkedStep)]
pub struct Step {
    /// `code` (Telegram's, sent to the person's app), `password` (the account's own), `qr` (to scan with the
    /// phone) or `pair_code` (to type on the phone).
    pub kind: String,
    /// The password's hint, where the account has one.
    pub hint: Option<String>,
    /// The QR code as an SVG picture, or the code to type on the phone.
    pub show: Option<String>,
    /// What went wrong with the last answer, if anything.
    pub problem: Option<String>,
}

/// One chat of an account: a direct conversation, a group, or a server's channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Chat {
    pub account: String,
    pub id: String,
    pub name: String,
    /// `direct`, `group` or `channel`.
    pub kind: String,
    /// The server a channel is in (Discord).
    pub place: Option<String>,
    pub last_at: Option<i64>,
    pub last_text: String,
    /// Who wrote the last message, by the name Demido knows; none for the person's own, and where the service says what
    /// happened (someone joined).
    #[serde(default)]
    pub last_from: Option<String>,
    /// The last message is the person's own, and how far it got (`sent`, `delivered`, `read`, `played`).
    #[serde(default)]
    pub last_mine: bool,
    #[serde(default)]
    pub last_state: Option<String>,
    /// Unread, as the service counts them and as new ones come; opening the chat sets it to none.
    pub unread: i64,
    /// How many of the unread name the person, or answer them.
    #[serde(default)]
    pub mentions: i64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    /// Muted until then (milliseconds since 1970); -1 for always; 0 not muted.
    #[serde(default)]
    pub muted_until: i64,
    /// A group's description.
    #[serde(default)]
    pub about: Option<String>,
    /// A group's members: `[{ id, name, admin }]`.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub members: Option<serde_json::Value>,
    /// Marked unread by the person, as the services' apps let one do.
    #[serde(default)]
    pub marked: bool,
    /// The message up to which it was read, where the service says so (Discord): what came after it is new.
    #[serde(default)]
    pub read_to: Option<String>,
    /// Its place among WhatsApp's favourites, the first at 0; none: it is not one.
    #[serde(default)]
    pub favourite: Option<i64>,
    /// How long new messages stay before they disappear for everyone, in seconds; 0: for good.
    #[serde(default)]
    pub lasting: i64,
    /// What the service says of the chat beside its name: `{ bot, contact (in the person's address book), own (the
    /// person's own, Telegram's Saved Messages), blocked, verified }`; of a channel of a Discord server `{ server (its id), group (the group of
    /// channels it is in), order, hidden (the person may not see it), closed (nor write in it), muted_with (what it is
    /// muted with), parent (a thread's channel, or a post's forum), joined, over (put away), tags (a forum's) }`.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub extra: Option<serde_json::Value>,
}

/// One message of a chat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Line {
    pub chat: String,
    pub id: String,
    pub from_id: String,
    pub from_name: String,
    /// Written by the person, here or anywhere else they use the account.
    pub mine: bool,
    /// Its words, or its caption.
    pub text: String,
    pub at: i64,
    /// What it carries: `{ kind: image | gif | video | voice | audio | document | sticker | location | contact,
    /// mime, size, seconds, width, height, name, pages, thumb (a small JPEG, base64), waveform, lat, lng }`.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub media: Option<serde_json::Value>,
    /// Whether its file is kept here already (it is fetched the first time it is asked for).
    #[serde(default)]
    pub file: bool,
    /// The message it answers: `{ id, from_id, text }`.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub quote: Option<serde_json::Value>,
    /// Its reactions: `[{ from_id, from_name, mine, emoji }]`.
    #[serde(default)]
    #[schema(value_type = Vec<Object>)]
    pub reactions: Vec<serde_json::Value>,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub forwarded: bool,
    /// How far the person's own got: `sent`, `delivered`, `read`, `played`.
    #[serde(default)]
    pub state: Option<String>,
    /// What it holds beside its words and its file (DECISIONS G30): `{ entities: [{ kind, offset, length, url,
    /// id }] (its formatting, in UTF-16 units), buttons: [[{ text, kind, url, data }]] (a bot's), keyboard (a bot's
    /// reply keyboard), link: { url, site, title, description, thumb, photo } (its link's preview), album (the id
    /// of the album it is in), service (it says what happened: someone joined, a name changed), views, via (the
    /// bot it came through), mentions: [ids], for_me (it names the person, or answers them) }`.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub extra: Option<serde_json::Value>,
    #[serde(default)]
    pub starred: bool,
    #[serde(default)]
    pub pinned: bool,
    /// Messages that came after this one, and before the next here, are missing: Demido was not connected then, and
    /// could not ask the service for them yet. Asking for those older than the next one brings them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gap: bool,
    /// When it disappears for everyone (milliseconds since 1970), in a chat whose messages do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
    /// The service's own message, encoded: kept, never given to the window.
    #[serde(skip)]
    pub raw: Option<String>,
}

/// A story (Telegram's) or a status (WhatsApp's): what someone shows their contacts for a day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Story {
    /// Who shows it, by their id; and their name as the service gave it.
    pub who: String,
    pub who_name: String,
    pub id: String,
    pub at: i64,
    /// When it is gone (milliseconds since 1970).
    pub expires: i64,
    /// Its words: a caption, or the whole of a WhatsApp text status.
    pub text: String,
    /// What it carries, as a message's media: a photo or a video.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub media: Option<serde_json::Value>,
    /// A text status's colour and font (`{ background: 0xAARRGGBB, font }`), a caption's formatting.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub extra: Option<serde_json::Value>,
    /// The person saw it (and, where they send read receipts, the one who showed it knows).
    pub seen: bool,
    pub mine: bool,
    /// Its file is kept here already.
    #[serde(default)]
    pub file: bool,
    #[serde(skip)]
    pub raw: Option<String>,
}

/// A chat as a service names it, before it is kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewChat {
    pub id: String,
    /// Its name; empty, or a placeholder, when the service gave none (`is_placeholder`).
    pub name: String,
    pub kind: String,
    pub place: Option<String>,
    /// How many are unread, as the service counts it, where it says.
    pub unread: Option<i64>,
    /// When its newest message was written, where that count comes with it: with nothing newer than what is kept, the
    /// count can only go down. One read in Demido alone (without read receipts) is not unread again (DECISIONS G34).
    pub newest: Option<i64>,
    /// How many of the unread name the person, where the service counts them.
    pub mentions: Option<i64>,
    /// Something in it is unread, and the service does not say how much (a Discord server's channel).
    pub some: bool,
    /// The message up to which it was read, where the service says so.
    pub read_to: Option<String>,
    /// How long its new messages stay, in seconds, where the service says; 0: for good.
    pub lasting: Option<i64>,
    /// A name that stands in for a better one (a sender's own name for a direct chat): it replaces only a
    /// placeholder, never a chat's own name.
    pub weak: bool,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    pub muted_until: Option<i64>,
    pub about: Option<String>,
    pub members: Option<serde_json::Value>,
    pub marked: Option<bool>,
    /// Replaces what was kept, when the service says it.
    pub extra: Option<serde_json::Value>,
}

/// A Discord server as its list shows it (DECISIONS G64): its name, its place among the person's servers, and what else
/// Discord says of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = LinkedServer)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub position: i64,
    /// `{ icon (its picture's name), folder: { id, name, color }, groups: [{ id, name, muted_until }] (its channel groups,
    /// in their order), roles: { id: { name, color, named (anyone may name it) } }, mine: [role ids], emoji: [{ id, name,
    /// moving, usable }], anywhere (its emoji may be used in other chats: Nitro), muted_until, owner }`.
    #[schema(value_type = Object)]
    pub said: serde_json::Value,
}

/// What stands for a name the service did not give: nothing, "A conversation", "someone", or the id's number.
pub fn is_placeholder(name: &str, id: &str) -> bool {
    let name = name.trim();
    name.is_empty() || name == "A conversation" || name == "someone" || name == id.split('@').next().unwrap_or(id)
}

/// A WhatsApp chat is with somebody in the person's address book: a status goes to those, and to nobody else.
const CONTACT: &str = "UPDATE linked_chats SET extra = json_set(COALESCE(extra, '{}'), '$.contact', json('true'))
    WHERE account = ?1 AND id = ?2 AND kind = 'direct' AND json_extract(extra, '$.contact') IS NOT 1";

/// A chat is read, in Demido: up to its newest message, where it is known how far it was read. A `WHERE` follows.
const READ: &str = "UPDATE linked_chats SET unread = 0, mentions = 0, read_to = COALESCE((SELECT m.id FROM linked_messages m
    WHERE m.account = linked_chats.account AND m.chat = linked_chats.id AND (length(m.id), m.id) > (length(linked_chats.read_to), linked_chats.read_to) AND m.id NOT GLOB '*[^0-9]*'
    ORDER BY length(m.id) DESC, m.id DESC LIMIT 1), read_to)";

/// The same, in SQL, for a column of names beside a column of ids.
const PLACEHOLDER: &str = "(TRIM({n}) IN ('', 'A conversation', 'someone') OR {n} = CASE WHEN INSTR({i}, '@') > 0 THEN SUBSTR({i}, 1, INSTR({i}, '@') - 1) ELSE {i} END)";

fn placeholder_sql(name: &str, id: &str) -> String {
    PLACEHOLDER.replace("{n}", name).replace("{i}", id)
}

/// An account to link.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewLink {
    /// `whatsapp`, `telegram` or `discord`.
    pub service: String,
    /// The person ticked that they read what the service's rules say and what it risks (G2).
    #[serde(default)]
    pub understood: bool,
    /// Discord: the account's token.
    #[serde(default)]
    pub token: Option<String>,
    /// Telegram: the person's own api_id and api_hash (my.telegram.org).
    #[serde(default)]
    pub api_id: Option<i32>,
    #[serde(default)]
    pub api_hash: Option<String>,
    /// Telegram: the phone number to sign in with. WhatsApp: given, a code to type on the phone instead of a QR code.
    #[serde(default)]
    pub phone: Option<String>,
}

/// The person's answer to a step.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct Answer {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

/// A favourite sticker of WhatsApp's: `hash`, the base64 SHA-256 of its file, as WhatsApp names it; `raw`, a sticker
/// message that fetches it and sends it again.
#[derive(Debug, Clone, Default)]
pub struct Faved {
    pub hash: String,
    pub on: bool,
    pub raw: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub lottie: bool,
    pub at: i64,
}

/// Who gave a reaction, or took one back.
#[derive(Clone, Debug)]
pub struct Reactor {
    pub id: String,
    pub name: String,
    pub mine: bool,
}

/// Up to where a chat was read on another of the person's devices, as the service says it.
#[derive(Clone, Debug, PartialEq)]
pub enum ReadTo {
    All,
    /// This message and those before it (Discord, whose ids go up).
    Message(String),
    /// These messages, and those before them (WhatsApp).
    These(Vec<String>),
    /// What came up to a moment (WhatsApp, of a chat marked read).
    Time(i64),
}

/// What a service's connection tells the store.
#[derive(Clone, Debug)]
pub enum Heard {
    /// The service answers: the account is connected.
    Connected,
    /// The connection broke, and what made it (WhatsApp's helper) is making it again.
    Broke(String),
    /// Each chat's newest message as the service has it, when an account connects: what is missing here is known by it.
    Newest(Vec<history::Newest>),
    /// How far the service's news was taken in (Telegram's numbering), to go on from there when Demido is back.
    Position(serde_json::Value),
    /// A message of the person's arrived, known by the id it was sent with (`sends`).
    Settled {
        sid: String,
        chat: String,
        id: String,
    },
    /// Chats it knows: added, or renamed.
    Chats(Vec<NewChat>),
    /// A message, in a chat that may be new. `count`: a new one, counted as unread when it is someone else's;
    /// not one the service sent from before (a history).
    Said {
        chat: NewChat,
        line: Box<Line>,
        count: bool,
    },
    /// Who someone is, by any of their ids: from the person's address book, or (`weak`) the name they gave
    /// themselves, which replaces only a placeholder.
    Name {
        ids: Vec<String>,
        name: String,
        weak: bool,
    },
    /// Linking waits for the person (a QR code, a code).
    Step(Step),
    /// Linking is done: who the account is.
    Linked {
        me: String,
        name: String,
        handle: String,
    },
    /// The service ended the link (signed out on the phone, or the account is gone).
    Gone(String),
    /// The service does not let the account in now, though the link holds (banned for a while, Demido too old for it, the
    /// same link used by another program): nothing is tried again until the person says so.
    Refused(String),
    /// A new secret to keep in place of the old one (Telegram's session, after it changed).
    Keep(String),
    /// Someone reacted to a message (an empty emoji takes their reaction away).
    Reaction {
        chat: String,
        id: String,
        from_id: String,
        from_name: String,
        mine: bool,
        emoji: String,
    },
    /// A message was edited, or deleted for everyone.
    Edit {
        chat: String,
        id: String,
        text: String,
        /// What of its `extra` went with the old words, and what the new ones have (a formatting, whom they name).
        extra: Option<serde_json::Value>,
    },
    Deleted {
        chat: String,
        id: String,
    },
    /// How far the person's own messages got; in a group, with one of its members (`who`), and when.
    Receipt {
        chat: String,
        ids: Vec<String>,
        state: String,
        who: Option<String>,
        at: Option<i64>,
    },
    /// Someone is typing or recording, or stopped (`paused`). Not kept: told to the window.
    Typing {
        chat: String,
        from_id: String,
        state: String,
    },
    /// Someone's picture changed.
    Picture {
        id: String,
    },
    /// The chat was read on another of the person's devices.
    ReadElsewhere {
        chat: String,
        upto: ReadTo,
    },
    /// At most this many of a chat's messages are unread, as the service counts them now (read in part on the phone;
    /// a count looked at again), and whether the person marked it unread. A count only goes down this way: a chat
    /// read in Demido alone (read receipts off) stays read. Only a chat Demido keeps is changed. `asked`: when a
    /// count looked at again was asked for; a chat whose newest message came within a minute of it is left for the
    /// next look (that message may not be in the count).
    UnreadAtMost {
        chat: String,
        unread: i64,
        /// How many of them name the person, where the service says.
        mentions: Option<i64>,
        marked: Option<bool>,
        asked: Option<i64>,
    },
    /// The person marked what comes after a message unread again (Discord), here or on another device: the count is that of
    /// those messages, more than it was.
    UnreadAfter {
        chat: String,
        id: String,
    },
    /// The person marked a chat unread on the phone, or took the mark away. The count is left as it is.
    MarkedIs {
        chat: String,
        marked: bool,
    },
    /// The person's own messages in a chat were read, up to this one (Telegram's numbering).
    ReadUpTo {
        chat: String,
        upto: i64,
    },
    /// A message's reactions, all of them, as they are now.
    Reactions {
        chat: String,
        id: String,
        reactions: Vec<serde_json::Value>,
    },
    /// One reaction more or fewer, where a person may give several and the service counts them (Discord). With nobody
    /// named, all of an emoji went; with no emoji either, all of them.
    Reacted {
        chat: String,
        id: String,
        who: Option<Reactor>,
        emoji: Option<String>,
        on: bool,
    },
    /// Messages deleted, by their ids, in whichever chat holds them (Telegram does not say which, but in channels).
    DeletedAnywhere {
        ids: Vec<String>,
    },
    /// What a message carries or holds changed (a poll's votes, a bot's buttons, a link's preview).
    Changed {
        chat: String,
        id: String,
        media: Option<serde_json::Value>,
        extra: Option<serde_json::Value>,
    },
    /// Messages pinned in a chat, or no longer.
    Pinned {
        chat: String,
        ids: Vec<String>,
        pinned: bool,
    },
    /// The person starred a message, here or on another device, or no longer.
    Starred {
        chat: String,
        id: String,
        starred: bool,
    },
    /// A sticker made one of the person's favourites, or no longer, on any of their devices (WhatsApp).
    Faved(Faved),
    /// WhatsApp's favourite chats, all of them in their order; each by every id it goes by.
    Favourites(Vec<Vec<String>>),
    /// A message in a chat whose messages disappear is kept there for good, or no longer (WhatsApp's "Keep").
    Stays {
        chat: String,
        id: String,
        stays: bool,
    },
    /// Discord's servers: `whole` when these are all there are.
    Places {
        places: Vec<Place>,
        whole: bool,
    },
    /// A server the person is no longer in: its channels go with it.
    PlaceGone(String),
    /// Someone voted in a poll whose votes the service counts, or took it back (Discord).
    Voted {
        chat: String,
        id: String,
        option: String,
        mine: bool,
        on: bool,
    },
    /// Who is the person's friend, asks to be one, or is blocked is not as it was (Discord).
    Friends,
    /// Every channel a Discord server has: another one of it that is kept is no more.
    Channels {
        server: String,
        all: Vec<String>,
    },
    /// A chat that is no more at the service (a channel of a server that was deleted): it leaves the list, with what was
    /// kept of it.
    ChatGone(String),
    /// A message deleted for the person only, here or on another of their devices.
    Gone4Me {
        chat: String,
        id: String,
    },
    /// A chat's messages cleared, or the chat deleted, by the person: those up to a moment, where the service says which
    /// (what came after it stays, and the chat with it). `keep_starred`: WhatsApp clears a chat but for its starred ones.
    Cleared {
        chat: String,
        delete: bool,
        upto: Option<i64>,
        keep_starred: bool,
    },
    /// A vote in a WhatsApp poll, encrypted: kept with the poll, then counted (`more.rs`, `tally`).
    PollVote {
        chat: String,
        poll: String,
        vote: serde_json::Value,
    },
    /// A story or a status, new or as it is now.
    Story(Box<Story>),
    /// The person saw someone's stories, up to this one (Telegram's numbering) or these.
    StorySeen {
        who: String,
        ids: Vec<String>,
    },
    /// What the helper said of a call (G42).
    Call {
        call: String,
        said: calls::Said,
    },
    /// The other side's voice in a call, 16 kHz mono 16-bit PCM: carried, never kept.
    CallVoice {
        call: String,
        pcm: Vec<u8>,
    },
    /// A picture of the other side's camera in a video call (G46): `[keyframe][orientation]` then one H.264 access
    /// unit. Carried, never kept.
    CallPicture {
        call: String,
        picture: Vec<u8>,
    },
    /// A secret chat's news from Telegram, as `tg.rs` says it (G45): its state, an encrypted message, typing, read.
    Secret(serde_json::Value),
    /// A Telegram call as Telegram says it now (G49, `tg::phone_call_json`).
    TgCall(serde_json::Value),
    /// The other side's signaling in a Telegram call (G49): encrypted end to end, carried to the window that runs
    /// the call, never kept.
    CallSignal {
        call: String,
        data: Vec<u8>,
    },
    /// Someone saw one of the person's own stories (WhatsApp's receipts; DECISIONS G41): every id they go by, and
    /// when.
    StoryViewed {
        ids: Vec<String>,
        who: Vec<String>,
        at: i64,
    },
    /// A story taken away by the one who showed it.
    StoryGone {
        who: String,
        id: String,
    },
    /// Someone is online now, or was last at this time (milliseconds), or does not say. Not kept: told.
    Presence {
        who: String,
        online: bool,
        last_seen: Option<i64>,
    },
}

fn vault_name(id: &str) -> String {
    format!("linked.{id}")
}

/// The longest message each service takes, in characters.
pub fn longest(service: &str) -> usize {
    match service {
        "discord" => 2_000,
        "telegram" => 4_096,
        _ => 65_536,
    }
}

#[derive(Default)]
struct Running {
    tasks: HashMap<String, tokio::task::JoinHandle<()>>,
    /// How each account's connection stands.
    links: HashMap<String, Arc<Link>>,
    steps: HashMap<String, Step>,
    orders: HashMap<String, mpsc::Sender<Order>>,
    /// Telegram sign-ins under way: the connection, waiting for a code or a password.
    telegram: HashMap<String, telegram::Pending>,
}

/// The orders of an account, held from one connection to the next: those not begun wait for the new one, as long as they
/// are waited for.
struct Inbox {
    orders: mpsc::Receiver<Order>,
    waiting: VecDeque<Order>,
}

/// A connection's task, ended with the one that waits for it.
struct Ending(tokio::task::JoinHandle<Result<()>>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// An account, one of its chats, and a message of it (or a topic).
type Which = (String, String, String);
/// One at a time, in the order they came.
type Turn = Arc<tokio::sync::Mutex<()>>;

pub struct Linked {
    /// Itself, for what goes on after the one who asked for it is gone.
    me: OnceLock<Weak<Self>>,
    db: Arc<Db>,
    vault: Arc<Vault>,
    events: Arc<EventLog>,
    /// Where a helper keeps what it must (WhatsApp's keys, `linked/<id>/`).
    home: PathBuf,
    running: Mutex<Running>,
    /// Who is online, or when they last were, as the services last said: `(account, who)`.
    presence: Mutex<HashMap<(String, String), serde_json::Value>>,
    /// Files fetched as they are watched (`linked/stream.rs`).
    pub(crate) fetching: Mutex<HashMap<String, Arc<stream::Growing>>>,
    /// Thumbnails being fetched behind, patiently (`act.rs`).
    pub(crate) thumbing: Mutex<std::collections::HashSet<String>>,
    /// Where each service is: a test points them at stand-ins.
    pub(crate) discord_at: String,
    pub(crate) discord_gateway: String,
    pub(crate) telegram: telegram::Way,
    pub(crate) whatsapp: whatsapp::Way,
    /// The calls ringing or going, by account and call (`calls.rs`).
    calls: Mutex<HashMap<(String, String), calls::Going>>,
    /// What models wrote in the person's name lately, to keep a person's pace (`models.rs`).
    model_sent: Mutex<Vec<models::Sent>>,
    /// How long a person's pace takes, as a share of its real length (a test makes it short).
    pub(crate) pace_scale: f64,
    /// Telegram's secret chats (`secrets.rs`): one at a time, each account's news in its order, its group checked once.
    secret_lock: tokio::sync::Mutex<()>,
    secret_queues: Mutex<HashMap<String, mpsc::UnboundedSender<serde_json::Value>>>,
    secret_groups: Mutex<HashMap<String, secret::Group>>,
    /// One for all Discord accounts: what it asks is asked over connections held open.
    discord_http: OnceLock<reqwest::Client>,
    /// The newest sign-in of an account that waits to be kept (`Heard::Keep`): the keyring may not take it now.
    keeping: Mutex<HashMap<String, String>>,
    /// What changed lately, heard live; what was said of messages that had not come yet; the gaps being filled
    /// (`history.rs`).
    live: Mutex<HashMap<Which, i64>>,
    early: Mutex<VecDeque<(Which, i64, Heard)>>,
    filling: Mutex<HashSet<Which>>,
    /// Whose turn it is to send words in a chat, by account and chat (`sends.rs`).
    turns: Mutex<HashMap<(String, String), Turn>>,
    /// The accounts whose scheduled messages are being sent now (`social.rs`).
    scheduling: Mutex<HashSet<String>>,
    /// A Telegram sign-in that is done, and that the keyring would not take yet: Telegram gives it once.
    signed_in: Mutex<HashMap<String, telegram::Went>>,
}

const COLUMNS: &str = "id, service, name, handle, me, state, created_at, send_read";

/// Said when an account is linked that is there.
fn twice(there: &Account) -> String {
    format!("{} is in Demido already, so this account was not linked a second time.", there.name)
}

impl Linked {
    pub fn new(db: Arc<Db>, vault: Arc<Vault>, events: Arc<EventLog>, home: PathBuf) -> Self {
        let found = whatsapp::helper_beside(std::env::current_exe().ok());
        // Said once in the log, so an install without it is plain (it travels beside the core: DECISIONS G47).
        match &found {
            Some(path) => tracing::info!("WhatsApp's helper: {}", path.display()),
            None => tracing::info!("WhatsApp's helper is not beside this program: WhatsApp cannot be linked"),
        }
        let helper = whatsapp::Way::Helper(found);
        #[allow(unused_mut)]
        let mut me = Self {
            me: OnceLock::new(),
            db,
            vault,
            events,
            home,
            running: Mutex::default(),
            presence: Mutex::default(),
            calls: Mutex::default(),
            model_sent: Mutex::default(),
            pace_scale: 1.0,
            secret_lock: tokio::sync::Mutex::const_new(()),
            secret_queues: Mutex::default(),
            secret_groups: Mutex::default(),
            discord_http: OnceLock::new(),
            keeping: Mutex::default(),
            live: Mutex::default(),
            early: Mutex::default(),
            filling: Mutex::default(),
            turns: Mutex::default(),
            scheduling: Mutex::default(),
            signed_in: Mutex::default(),
            fetching: Mutex::default(),
            thumbing: Mutex::default(),
            discord_at: crate::bots::discord::API.into(),
            discord_gateway: discord::GATEWAY.into(),
            telegram: telegram::Way::Real,
            whatsapp: helper,
        };
        // A development build's trial of the window, with no real account: Telegram and WhatsApp stood in for.
        #[cfg(debug_assertions)]
        if std::env::var("DEMIDO_DEV_LINKED").as_deref() == Ok("stand-in") {
            tracing::warn!("Development build: Telegram and WhatsApp are stand-ins (code 12345, password heron).");
            // Another phone than Ada's ("100:Charles"), and Telegram's side of calls carried between two stand-ins
            // (`core/dev/telegram-calls-stand-in.mjs`, G49).
            let other = std::env::var("DEMIDO_DEV_TELEGRAM_ME").ok().and_then(|m| m.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())));
            let calls_at = std::env::var("DEMIDO_DEV_TELEGRAM_CALLS").ok();
            me.telegram = telegram::Way::StandIn(Arc::new(telegram::StandIn {
                code: "12345".into(),
                password: Some("heron".into()),
                rich: true,
                since: now_ms(),
                history: std::sync::Mutex::new(HashMap::from([(stand_in::SURVEY.to_string(), stand_in::survey(now_ms()))])),
                secret_ring: other.is_none(),
                me: other,
                calls_at,
                ..telegram::StandIn::default()
            }));
            me.whatsapp = whatsapp::Way::StandIn(Arc::new(whatsapp::StandIn { rich: true, since: now_ms(), ring: true, ..whatsapp::StandIn::default() }));
        }
        // And Discord, at a stand-in's address (`core/dev/discord-stand-in.mjs`).
        #[cfg(debug_assertions)]
        if let Ok(at) = std::env::var("DEMIDO_DEV_DISCORD") {
            tracing::warn!("Development build: Discord is the stand-in at {at}.");
            me.discord_at = format!("{at}/api");
            me.discord_gateway = format!("{}/gateway", at.replacen("http", "ws", 1));
        }
        me
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Running> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the service answers an account now.
    pub(super) fn connected(&self, id: &str) -> bool {
        self.lock().links.get(id).is_some_and(|l| l.standing().state == State::Connected)
    }

    /// For a test without a service: the account is connected, or is not, and why.
    #[cfg(test)]
    pub(crate) fn stands(&self, id: &str, why_not: Option<&str>) {
        let link = Arc::new(Link::new("Telegram", |_, _| {}));
        match why_not {
            None => link.connected(),
            Some(why) => link.broke(why),
        }
        self.lock().links.insert(id.into(), link);
    }

    /// An account as the database has it.
    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Account, String)> {
        let account = Account {
            id: r.get(0)?,
            service: r.get(1)?,
            name: r.get(2)?,
            handle: r.get(3)?,
            me: r.get(4)?,
            state: r.get(5)?,
            created_at: r.get(6)?,
            send_read: r.get::<_, i64>(7)? != 0,
            secret: None,
            running: false,
            connection: None,
            problem: None,
            step: None,
        };
        Ok((account, r.get(4)?))
    }

    /// The accounts, with how each one's connection stands. That is looked up after the database is let go of: who holds
    /// `running` may be waiting for the database.
    fn rows(&self) -> Result<Vec<(Account, String)>> {
        let mut rows: Vec<(Account, String)> = self.db.with(|c| c.prepare(&format!("SELECT {COLUMNS} FROM linked_accounts ORDER BY created_at, rowid"))?.query_map([], Self::row)?.collect())?;
        for (account, _) in &mut rows {
            account.secret = self.vault.facts(&vault_name(&account.id));
            let running = self.lock();
            account.running = running.tasks.get(&account.id).is_some_and(|t| !t.is_finished());
            account.connection = running.links.get(&account.id).map(|l| l.standing());
            account.problem = account.connection.as_ref().filter(|c| c.state != State::Connected).and_then(|c| c.why.clone());
            account.step = running.steps.get(&account.id).cloned();
        }
        Ok(rows)
    }

    pub fn all(&self) -> Result<Vec<Account>> {
        Ok(self.rows()?.into_iter().map(|(a, _)| a).collect())
    }

    pub fn get(&self, id: &str) -> Result<Account> {
        Ok(self.with_me(id)?.0)
    }

    /// An account and its own id at the service (to tell the person's messages from others').
    fn with_me(&self, id: &str) -> Result<(Account, String)> {
        self.rows()?.into_iter().find(|(a, _)| a.id == id).ok_or_else(|| Error::NotFound(format!("There is no linked account \"{id}\".")))
    }

    /// Itself, to go on with something after the one who asked for it is gone. `None` only before an account started.
    fn shared(&self) -> Option<Arc<Self>> {
        self.me.get().and_then(Weak::upgrade)
    }

    async fn secret(&self, id: &str) -> Result<String> {
        self.vault.read(&vault_name(id)).await?.ok_or_else(|| Error::Invalid("This account's sign-in is gone. Link it again.".into()))
    }

    /// Discord's REST API, as an account.
    async fn discord_client(&self, id: &str) -> Result<discord::Client> {
        let roles = self.places(id)?.iter().flat_map(|p| p.said["mine"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).map(str::to_string).collect::<Vec<_>>()).collect();
        Ok(discord::Client::with(self.discord_http.get_or_init(discord::http).clone(), &self.discord_at, &self.secret(id).await?).of_roles(roles))
    }

    /// Takes the sign-in of an account that was removed out of the vault, if one was kept in the meantime.
    async fn sign_in_gone(&self, id: &str) {
        if let Err(e) = self.vault.forget(&vault_name(id)).await {
            tracing::warn!("the key of an account that was removed is still in the vault: {e}");
        }
    }

    /// Keeps an account's new sign-in, beside everything else: the keyring may ask the person first, or be locked, and
    /// then it is tried again until it is kept. Only the newest is.
    fn keep_later(&self, id: &str, secret: String) {
        let Some(me) = self.shared() else { return };
        let id = id.to_string();
        if me.keeping.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), secret).is_some() {
            // Being kept already: the one that keeps it takes this one next.
            return;
        }
        tokio::spawn(async move {
            loop {
                let Some(secret) = me.keeping.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned() else { return };
                let went = if me.get(&id).is_ok() { me.vault.keep(&vault_name(&id), &secret).await.map(|_| ()) } else { Ok(()) };
                match went {
                    Ok(()) => {
                        // Removed from Demido while the keyring took it.
                        if matches!(me.get(&id), Err(Error::NotFound(_))) {
                            me.keeping.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                            return me.sign_in_gone(&id).await;
                        }
                        let mut keeping = me.keeping.lock().unwrap_or_else(|e| e.into_inner());
                        if keeping.get(&id) == Some(&secret) {
                            keeping.remove(&id);
                            return;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("the changed sign-in of an account could not be kept yet: {e}");
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(60)) => {}
                            _ = me.vault.until_unlocked(), if matches!(e, Error::Locked(_)) => {}
                        }
                    }
                }
            }
        });
    }

    /// The folder a helper keeps an account's files in.
    pub(crate) fn folder(&self, id: &str) -> PathBuf {
        self.home.join("linked").join(id)
    }

    fn insert(&self, id: &str, service: &str, name: &str, handle: &str, me: &str, state: &str) -> Result<()> {
        self.db.with(|c| c.execute(&format!("INSERT INTO linked_accounts ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)"), rusqlite::params![id, service, name, handle, me, state, now_ms()]))?;
        Ok(())
    }

    /// The account that is linked already and is the same person's at the same service: linked twice, everything would come,
    /// count and be shown twice, and the service would see two devices.
    fn linked_already(&self, id: &str, service: &str, me: &str, handle: &str) -> Result<Option<Account>> {
        // WhatsApp's own id says which device it is, and that differs.
        let same = |a: &Account, m: &str| if service == "whatsapp" { !handle.is_empty() && a.handle == handle } else { !me.is_empty() && m == me };
        Ok(self.rows()?.into_iter().find(|(a, m)| a.id != id && a.service == service && a.state == "linked" && same(a, m)).map(|(a, _)| a))
    }

    pub(crate) fn set_step(&self, id: &str, step: Option<Step>) {
        {
            let mut running = self.lock();
            match step {
                Some(s) => running.steps.insert(id.into(), s),
                None => running.steps.remove(id),
            };
        }
        self.events.tell("linked.changed", Some(id), json!({}));
    }

    /// Links an account, once the person ticked that they understood what it means (G2).
    pub async fn link(self: &Arc<Self>, new: NewLink) -> Result<Account> {
        if !new.understood {
            return Err(Error::Invalid("First read what linking means for this account, and tick that you understood.".into()));
        }
        let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        let _ = self.me.set(Arc::downgrade(self));
        match new.service.as_str() {
            "discord" => {
                let token = new.token.as_deref().map(str::trim).unwrap_or_default().trim_matches('"').to_string();
                if token.is_empty() {
                    return Err(Error::Invalid("Give the account's token.".into()));
                }
                let (me, name, handle) = discord::Client::new(&self.discord_at, &token).me().await?;
                if self.rows()?.iter().any(|(a, m)| a.service == "discord" && *m == me) {
                    return Err(Error::Invalid(format!("{name} is in Demido already.")));
                }
                self.vault.keep(&vault_name(&id), &token).await?;
                self.insert(&id, "discord", &name, &handle, &me, "linked")?;
                self.events.append("linked.added", Some(&id), json!({ "service": "discord" }))?;
                self.start(&id);
            }
            "telegram" => {
                let (api_id, api_hash, phone) = match (new.api_id, new.api_hash.as_deref().map(str::trim), new.phone.as_deref().map(str::trim)) {
                    (Some(i), Some(h), Some(p)) if i > 0 && !h.is_empty() && !p.is_empty() => (i, h.to_string(), p.to_string()),
                    _ => return Err(Error::Invalid("Give the api_id and api_hash made at my.telegram.org, and the phone number of the account.".into())),
                };
                let pending = self.telegram.begin(api_id, &api_hash, &phone).await?;
                self.insert(&id, "telegram", &phone, &phone, "", "linking")?;
                self.lock().telegram.insert(id.clone(), pending);
                self.set_step(&id, Some(Step { kind: "code".into(), hint: None, show: None, problem: None }));
                self.events.append("linked.added", Some(&id), json!({ "service": "telegram" }))?;
            }
            "whatsapp" => {
                let phone = new.phone.as_deref().map(|p| p.chars().filter(char::is_ascii_digit).collect::<String>()).filter(|p| !p.is_empty());
                self.insert(&id, "whatsapp", "WhatsApp", "", "", "linking")?;
                self.events.append("linked.added", Some(&id), json!({ "service": "whatsapp", "by_code": phone.is_some() }))?;
                self.set_step(&id, Some(Step { kind: if phone.is_some() { "pair_code" } else { "qr" }.into(), hint: None, show: None, problem: None }));
                self.start_with(&id, phone);
            }
            other => return Err(Error::Invalid(format!("Accounts can be linked on whatsapp, telegram and discord, not \"{other}\"."))),
        }
        self.get(&id)
    }

    /// The person's answer to a step of linking: Telegram's code, then the password if the account has one.
    pub async fn answer(self: &Arc<Self>, id: &str, answer: Answer) -> Result<Account> {
        let account = self.get(id)?;
        if account.service != "telegram" || account.state != "linking" {
            return Err(Error::Invalid("This account is not waiting for a code or a password.".into()));
        }
        let done = self.signed_in.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(done) = done {
            return self.signed_in(id, done).await;
        }
        let pending =
            self.lock().telegram.remove(id).ok_or_else(|| Error::Invalid("This sign-in is not under way any more (Demido was restarted, or it took too long). Remove it and link it again.".into()))?;
        let step = self.lock().steps.get(id).cloned();
        let went = match (step.as_ref().map(|s| s.kind.as_str()), answer.code.as_deref().map(str::trim), answer.password.as_deref()) {
            (Some("code"), Some(code), _) if !code.is_empty() => self.telegram.code(pending, code).await,
            (Some("password"), _, Some(password)) if !password.is_empty() => self.telegram.password(pending, password).await,
            (_, _, _) => {
                self.lock().telegram.insert(id.into(), pending);
                return Err(Error::Invalid("Give the code Telegram sent, or the account's password where it asks for it.".into()));
            }
        };
        self.signed_in(id, went).await
    }

    /// Where a step of a Telegram sign-in led. What is signed in is kept; where the keyring does not take it now, it waits
    /// here for the person to try again (the code is used, and would not work twice).
    async fn signed_in(self: &Arc<Self>, id: &str, went: telegram::Went) -> Result<Account> {
        match went {
            telegram::Went::Done { me, name, handle, secret } => {
                if let Err(e) = self.vault.keep(&vault_name(id), &secret).await {
                    self.signed_in.lock().unwrap_or_else(|e| e.into_inner()).insert(id.into(), telegram::Went::Done { me, name, handle, secret });
                    return Err(e);
                }
                if let Some(there) = self.linked_already(id, "telegram", &me, &handle)? {
                    // Telegram counts this sign-in as one more device: it is connected once more, to be signed out there.
                    self.start(id);
                    self.unlink(id).await?;
                    return Err(Error::Invalid(twice(&there)));
                }
                self.db.with(|c| c.execute("UPDATE linked_accounts SET name = ?2, handle = ?3, me = ?4, state = 'linked' WHERE id = ?1", rusqlite::params![id, name, handle, me]))?;
                self.set_step(id, None);
                self.events.append("linked.linked", Some(id), json!({ "service": "telegram" }))?;
                self.start(id);
            }
            telegram::Went::Again { pending, step } => {
                self.lock().telegram.insert(id.into(), pending);
                self.set_step(id, Some(step));
            }
        }
        self.get(id)
    }

    /// Removes an account from Demido: signed out at the service where Demido can do it (Telegram, WhatsApp),
    /// then its sign-in, its chats and what was kept of them are deleted. A Discord token cannot be signed out by
    /// another program: changing the password does it.
    pub async fn unlink(&self, id: &str) -> Result<Account> {
        let account = self.get(id)?;
        let orders = self.lock().orders.get(id).cloned();
        if let Some(orders) = orders {
            let (done, wait) = oneshot::channel();
            let signed_out = async { if orders.send(Order::SignOut { done }).await.is_ok() { wait.await.is_ok() } else { false } };
            if !tokio::time::timeout(Duration::from_secs(10), signed_out).await.unwrap_or(false) {
                tracing::info!("an account was removed from Demido without a sign-out at its service: it was not connected");
            }
        }
        {
            let mut running = self.lock();
            if let Some(task) = running.tasks.remove(id) {
                task.abort();
            }
            running.orders.remove(id);
            running.steps.remove(id);
            running.links.remove(id);
            running.telegram.remove(id);
        }
        self.calls_over(id);
        self.signed_in.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.keeping.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        // Its sign-in, and the keys of its secret chats. The keyring may take its time, on a thread of its own.
        let mut names = vec![vault_name(id)];
        names.extend(self.secret_key_names(id)?);
        let (vault, folder) = (self.vault.clone(), self.folder(id));
        tokio::task::spawn_blocking(move || {
            for name in names.iter().filter(|n| vault.facts(n).is_some()) {
                if let Err(e) = vault.remove(name) {
                    tracing::warn!("the key of an account that was removed is still in the vault: {e}");
                }
            }
            if folder.is_dir()
                && let Err(e) = std::fs::remove_dir_all(&folder)
            {
                tracing::warn!("the files of an account that was removed are still there: {e}");
            }
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
        // What its secret chats kept is in tables of their own, with words in them.
        self.secret_queues.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.db.with(|c| {
            for table in ["linked_secret", "linked_secret_out", "linked_secret_waiting"] {
                c.execute(&format!("DELETE FROM {table} WHERE account = ?1"), [id])?;
            }
            c.execute("DELETE FROM linked_accounts WHERE id = ?1", [id])
        })?;
        self.sign_in_gone(id).await;
        self.events.append("linked.removed", Some(id), json!({ "service": account.service }))?;
        Ok(account)
    }

    /// An account's chats: pinned first, then the newest. Each with its last message, which is looked up by its time first:
    /// only messages of the same moment are put in order, not all of the chat's.
    pub fn chats(&self, id: &str) -> Result<Vec<Chat>> {
        self.get(id)?;
        let now = crate::now_ms();
        self.db.with(|c| {
            c.prepare(&format!(
                "SELECT c.account, c.id, c.name, c.kind, c.place, c.last_at, c.last_text, c.unread, c.pinned, c.archived, c.muted_until, c.about, c.members, c.marked, c.extra,
                        c.mentions, c.favourite, c.lasting, COALESCE(m.mine, 0), CASE WHEN m.mine = 1 AND m.deleted = 0 THEN m.state END,
                        CASE WHEN m.mine = 0 AND json_extract(m.extra, '$.service') IS NULL THEN m.from_name END, m.from_id, c.read_to
                     FROM linked_chats c LEFT JOIN linked_messages m ON m.rowid =
                        (SELECT rowid FROM linked_messages WHERE account = c.account AND chat = c.id
                            AND at = (SELECT MAX(at) FROM linked_messages WHERE account = c.account AND chat = c.id)
                            ORDER BY {} DESC, {} DESC, rowid DESC LIMIT 1) AND m.at >= COALESCE(c.last_at, 0)
                     WHERE c.account = ?1 ORDER BY c.pinned DESC, c.last_at IS NULL, c.last_at DESC, c.place, c.name COLLATE NOCASE",
                history::LONG,
                history::NAMED
            ))?
            .query_map([id], |r| {
                let members: Option<String> = r.get(12)?;
                let (from, from_id): (Option<String>, Option<String>) = (r.get(20)?, r.get(21)?);
                let muted: i64 = r.get(10)?;
                Ok(Chat {
                    account: r.get(0)?,
                    id: r.get(1)?,
                    name: r.get(2)?,
                    kind: r.get(3)?,
                    place: r.get(4)?,
                    last_at: r.get(5)?,
                    last_text: r.get(6)?,
                    unread: r.get(7)?,
                    pinned: r.get::<_, i64>(8)? != 0,
                    archived: r.get::<_, i64>(9)? != 0,
                    // A time that is over mutes nothing.
                    muted_until: if muted > 0 && muted <= now { 0 } else { muted },
                    about: r.get(11)?,
                    members: members.and_then(|m| serde_json::from_str(&m).ok()),
                    marked: r.get::<_, i64>(13)? != 0,
                    extra: r.get::<_, Option<String>>(14)?.and_then(|m| serde_json::from_str(&m).ok()),
                    mentions: r.get(15)?,
                    read_to: r.get(22)?,
                    favourite: r.get(16)?,
                    lasting: r.get(17)?,
                    last_mine: r.get::<_, i64>(18)? != 0,
                    last_state: r.get(19)?,
                    last_from: from.filter(|n| !is_placeholder(n, from_id.as_deref().unwrap_or_default())),
                })
            })?
            .collect()
        })
    }

    /// One message, as kept.
    pub(crate) fn one(&self, id: &str, chat: &str, msg: &str) -> Result<Line> {
        self.db
            .with(|c| {
                c.query_row(&format!("SELECT {LINE_COLUMNS} FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3"), [id, chat, msg], line_row)
                    .map(Some)
                    .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
            })?
            .ok_or_else(|| Error::NotFound("Demido keeps no such message.".into()))
    }

    /// A chat's messages, the oldest first: what was kept, or with `fresh` the newest from the service too.
    pub async fn lines(&self, id: &str, chat: &str, fresh: bool) -> Result<Vec<Line>> {
        self.read_lines(id, chat, None, fresh).await
    }

    /// Sends a message as the person, as they wrote it in the window.
    pub async fn send(&self, id: &str, chat: &str, text: &str) -> Result<Line> {
        self.send_full(id, chat, more::Outgoing { text: text.into(), ..more::Outgoing::default() }).await
    }

    /// Keeps a chat. A placeholder never replaces a name; a weak name replaces only a placeholder; what the
    /// service did not say (a kind, a pinning, members) stays as it was.
    fn keep_chat(&self, id: &str, chat: &NewChat) -> Result<()> {
        let placeholder = is_placeholder(&chat.name, &chat.id);
        let name = if chat.name.trim().is_empty() { chat.id.split('@').next().unwrap_or(&chat.id).to_string() } else { chat.name.clone() };
        let kind = if !chat.kind.is_empty() {
            chat.kind.clone()
        } else if chat.id.ends_with("@g.us") {
            "group".into()
        } else {
            "direct".into()
        };
        let old = placeholder_sql("linked_chats.name", "linked_chats.id");
        let members = chat.members.as_ref().map(|m| m.to_string());
        let extra = chat.extra.as_ref().map(|m| m.to_string());
        self.db.with(|c| {
            c.execute(
                &format!(
                    "INSERT INTO linked_chats (account, id, name, kind, place, unread, pinned, archived, muted_until, about, members, marked, extra, mentions, lasting, read_to)
                     VALUES (?1, ?2, ?3, ?4, ?5, COALESCE(?6, ?19), COALESCE(?9, 0), COALESCE(?10, 0), COALESCE(?11, 0), ?12, ?13, COALESCE(?15, 0), ?16, COALESCE(?18, 0), COALESCE(?20, 0), ?21)
                     ON CONFLICT (account, id) DO UPDATE SET
                        name = CASE WHEN ?7 THEN linked_chats.name WHEN ?8 AND NOT {old} THEN linked_chats.name ELSE excluded.name END,
                        kind = CASE WHEN ?14 THEN excluded.kind ELSE linked_chats.kind END,
                        place = COALESCE(excluded.place, linked_chats.place),
                        unread = CASE WHEN linked_chats.last_at >= ?17 THEN MIN(linked_chats.unread, COALESCE(?6, linked_chats.unread)) ELSE COALESCE(?6, MAX(linked_chats.unread, ?19)) END,
                        mentions = CASE WHEN linked_chats.last_at >= ?17 THEN MIN(linked_chats.mentions, COALESCE(?18, linked_chats.mentions)) ELSE COALESCE(?18, linked_chats.mentions) END,
                        lasting = COALESCE(?20, linked_chats.lasting),
                        read_to = CASE WHEN linked_chats.read_to IS NULL OR (length(?21), ?21) > (length(linked_chats.read_to), linked_chats.read_to) THEN COALESCE(?21, linked_chats.read_to) ELSE linked_chats.read_to END,
                        pinned = COALESCE(?9, linked_chats.pinned), archived = COALESCE(?10, linked_chats.archived),
                        muted_until = COALESCE(?11, linked_chats.muted_until), about = COALESCE(?12, linked_chats.about),
                        members = COALESCE(?13, linked_chats.members), marked = COALESCE(?15, linked_chats.marked),
                        extra = COALESCE(?16, linked_chats.extra)"
                ),
                rusqlite::params![
                    id,
                    chat.id,
                    name,
                    kind,
                    chat.place,
                    chat.unread,
                    placeholder,
                    chat.weak,
                    chat.pinned,
                    chat.archived,
                    chat.muted_until,
                    chat.about,
                    members,
                    // A message says less of its chat than the service's list of chats does.
                    !chat.kind.is_empty() && !chat.weak,
                    chat.marked,
                    extra,
                    chat.newest,
                    chat.mentions,
                    chat.some as i64,
                    chat.lasting,
                    chat.read_to
                ],
            )?;
            // The list of chats a phone gives has only names the person saved: what somebody calls themselves comes as a weak one.
            if kind == "direct" && !chat.weak && !placeholder && chat.id.ends_with("@s.whatsapp.net") {
                c.execute(CONTACT, [id, &chat.id])?;
            }
            Ok(())
        })
    }

    /// Who someone is, wherever they are named: their direct chat, and their messages in groups.
    fn keep_name(&self, id: &str, ids: &[String], name: &str, weak: bool) -> Result<()> {
        let (chats, lines) = (placeholder_sql("name", "id"), placeholder_sql("from_name", "from_id"));
        // A name that is right already writes nothing: at a connection an address book's names all come again.
        self.db.with(|c| {
            let all = c.unchecked_transaction()?;
            for who in ids {
                all.execute(
                    &format!("UPDATE linked_chats SET name = ?3 WHERE account = ?1 AND id = ?2 AND kind = 'direct' AND name <> ?3 AND (NOT ?4 OR {chats})"),
                    rusqlite::params![id, who, name, weak],
                )?;
                all.execute(
                    &format!("UPDATE linked_messages SET from_name = ?3 WHERE account = ?1 AND from_id = ?2 AND mine = 0 AND from_name <> ?3 AND (NOT ?4 OR {lines})"),
                    rusqlite::params![id, who, name, weak],
                )?;
                if !weak {
                    all.execute(CONTACT, [id, who])?;
                }
            }
            all.commit()
        })
    }

    /// Sets every chat of an account as read in Demido: its own counts only, nothing at the service.
    pub fn all_read(&self, id: &str) -> Result<()> {
        self.get(id)?;
        self.db.with(|c| c.execute(&format!("{READ} WHERE account = ?1"), [id]))?;
        self.events.tell("linked.chats", Some(id), json!({}));
        Ok(())
    }

    /// Whether someone is online, or when they last were, as the service last said.
    pub fn presence(&self, id: &str, who: &str) -> Option<serde_json::Value> {
        self.presence.lock().unwrap_or_else(|e| e.into_inner()).get(&(id.to_string(), who.to_string())).cloned()
    }

    /// Keeps a message; one kept already gets what was missing (a history's copy of one seen live, the
    /// service's answer to one sent), and is not counted again.
    fn keep_line(&self, id: &str, line: &Line) -> Result<bool> {
        let (media, quote) = (line.media.as_ref().map(|m| m.to_string()), line.quote.as_ref().map(|q| q.to_string()));
        let extra = line.extra.as_ref().filter(|e| e.as_object().is_some_and(|o| !o.is_empty())).map(|e| e.to_string());
        let reactions = serde_json::to_string(&line.reactions).unwrap_or_else(|_| "[]".into());
        let new = self.db.with(|c| {
            c.execute(
                "INSERT OR IGNORE INTO linked_messages (account, chat, id, from_id, from_name, mine, text, at, media, raw, quote, reactions, edited, deleted, forwarded, state, extra, pinned, expires)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                rusqlite::params![
                    id,
                    line.chat,
                    line.id,
                    line.from_id,
                    line.from_name,
                    line.mine as i64,
                    line.text,
                    line.at,
                    media,
                    line.raw,
                    quote,
                    reactions,
                    line.edited as i64,
                    line.deleted as i64,
                    line.forwarded as i64,
                    line.state,
                    extra,
                    line.pinned as i64,
                    line.expires
                ],
            )
        })? > 0;
        if new {
            self.not_too_early(id, &line.chat, &line.id)?;
        } else if line.deleted {
            // An older message's copy, given after it was deleted for everyone.
            if self.one(id, &line.chat, &line.id).is_ok_and(|kept| !kept.deleted) {
                self.heard(id, Heard::Deleted { chat: line.chat.clone(), id: line.id.clone() })?;
            }
        } else {
            // What the service says now of what a message carries and holds is newer than what was kept (a
            // thumbnail, a poll's votes, a preview); what it does not say stays. How far it got never goes back, and
            // nothing comes back to a message that was deleted. It is the same message only from whoever wrote it: on
            // WhatsApp a message's id is chosen by its writer, who may take somebody else's. (Somebody goes by two ids there,
            // a number's and another: of those nothing can be told.)
            self.db.with(|c| {
                c.execute(
                    &format!(
                        "UPDATE linked_messages SET media = COALESCE(?4, media), raw = COALESCE(raw, ?5),
                            quote = COALESCE(quote, ?6), reactions = CASE WHEN reactions = '[]' THEN ?7 ELSE reactions END,
                            state = CASE WHEN {} > {} THEN ?8 ELSE state END, extra = COALESCE(?9, extra), expires = COALESCE(?10, expires)
                         WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 0 AND mine = ?11
                           AND (mine = 1 OR from_id = ?12 OR ?12 NOT LIKE '%@%' OR from_id NOT LIKE '%' || substr(?12, instr(?12, '@')))",
                        rank_sql("?8"),
                        rank_sql("state")
                    ),
                    rusqlite::params![id, line.chat, line.id, media, line.raw, quote, reactions, line.state, extra, line.expires, line.mine as i64, line.from_id],
                )
            })?;
        }
        Ok(new)
    }

    /// A chat's newest message, and one more unread when it is someone else's; one more that names the person, too.
    fn touch(&self, id: &str, chat: &str, line: &Line, count: bool) -> Result<()> {
        let short = short(line);
        let count = count && !line.mine;
        self.db.with(|c| {
            c.execute(
                "UPDATE linked_chats SET last_at = MAX(COALESCE(last_at, 0), ?3), last_text = CASE WHEN ?3 >= COALESCE(last_at, 0) THEN ?4 ELSE last_text END, unread = unread + ?5,
                    mentions = mentions + ?6 WHERE account = ?1 AND id = ?2",
                rusqlite::params![id, chat, line.at, short, count as i64, (count && for_me(line)) as i64],
            )
        })?;
        Ok(())
    }

    /// A chat's newest message changed, or went (it was from `gone`): the list says what is newest now.
    fn relist(&self, id: &str, chat: &str, gone: Option<i64>) -> Result<()> {
        let (at, text) = self.end_of(id, chat, None, true)?.map_or((gone.unwrap_or(0), String::new()), |l| (l.at, short(&l)));
        self.db.with(|c| {
            c.execute(
                "UPDATE linked_chats SET last_text = ?3, last_at = CASE WHEN ?5 IS NULL THEN last_at ELSE ?4 END WHERE account = ?1 AND id = ?2 AND COALESCE(last_at, 0) <= MAX(?4, COALESCE(?5, 0))",
                rusqlite::params![id, chat, text, at, gone],
            )
        })?;
        Ok(())
    }

    fn keep_position(&self, id: &str, position: &serde_json::Value) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE linked_accounts SET position = ?2 WHERE id = ?1", [id, &position.to_string()]))?;
        Ok(())
    }

    /// What a connection heard, kept; what cannot be is said in the log, and the connection goes on.
    fn hear(&self, id: &str, heard: Heard) {
        if let Err(e) = self.heard(id, heard) {
            tracing::warn!("something an account heard could not be kept: {e}");
        }
    }

    /// What a connection heard.
    pub(crate) fn heard(&self, id: &str, heard: Heard) -> Result<()> {
        match heard {
            Heard::Connected => {
                let Some(link) = self.lock().links.get(id).cloned() else { return Ok(()) };
                let was = link.standing().state;
                link.connected();
                // One the service had ended, and takes in again.
                self.db.with(|c| c.execute("UPDATE linked_accounts SET state = 'linked' WHERE id = ?1 AND state = 'gone'", [id]))?;
                if was != State::Connected {
                    self.events.tell("linked.changed", Some(id), json!({}));
                }
            }
            Heard::Broke(why) => {
                // Let go of first: `broke` tells the window, and that waits for the database.
                let link = self.lock().links.get(id).cloned();
                if let Some(link) = link {
                    link.broke(&why);
                }
                self.events.tell("linked.changed", Some(id), json!({}));
            }
            Heard::Newest(all) => {
                let behind = self.newest_heard(id, all)?;
                self.catch_up(id, behind);
            }
            // After the secret chats' news before it, which may wait for their keys: Telegram gives again only what comes
            // after the position kept.
            Heard::Position(position) => {
                let queued = self.secret_queues.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|q| q.send(json!({ "position": position })).is_ok());
                if !queued {
                    self.keep_position(id, &position)?;
                }
            }
            Heard::Settled { sid, chat, id: msg } => self.settled(id, &sid, &chat, &msg)?,
            Heard::Chats(chats) => {
                for chat in &chats {
                    self.keep_chat(id, chat)?;
                }
                self.events.tell("linked.chats", Some(id), json!({ "count": chats.len() }));
            }
            Heard::Said { chat, line, count } => {
                self.keep_chat(id, &chat)?;
                if self.keep_line(id, &line)? {
                    self.touch(id, &line.chat, &line, count)?;
                    self.events.tell("linked.message", Some(id), json!({ "chat": line.chat, "mine": line.mine }));
                }
                self.settled_by_line(id, &line)?;
            }
            Heard::Name { ids, name, weak } => {
                self.keep_name(id, &ids, &name, weak)?;
                self.events.tell("linked.chats", Some(id), json!({}));
            }
            Heard::Step(step) => self.set_step(id, Some(step)),
            Heard::Linked { me, name, handle } => {
                let account = self.get(id)?;
                if account.state == "linking"
                    && let Some(there) = self.linked_already(id, &account.service, &me, &handle)?
                    && let Some(this) = self.shared()
                {
                    self.set_step(id, None);
                    self.events.append("linked.twice", Some(id), json!({ "service": account.service, "name": there.name, "said": twice(&there) }))?;
                    let id = id.to_string();
                    tokio::spawn(async move {
                        // The phone has it among its devices now. It can be signed out there once it is connected.
                        for _ in 0..60 {
                            if this.connected(&id) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                        if let Err(e) = this.unlink(&id).await {
                            tracing::warn!("an account that was linked a second time could not be taken out again: {e}");
                        }
                    });
                    return Ok(());
                }
                self.db.with(|c| c.execute("UPDATE linked_accounts SET name = ?2, handle = ?3, me = ?4, state = 'linked' WHERE id = ?1", rusqlite::params![id, name, handle, me]))?;
                self.set_step(id, None);
                self.events.append("linked.linked", Some(id), json!({}))?;
            }
            Heard::Keep(secret) => self.keep_later(id, secret),
            Heard::Reaction { chat, id: msg, from_id, from_name, mine, emoji } => {
                self.changed_live(id, &chat, &msg);
                let changed = self.db.with(|c| {
                    let old: Option<String> = c.query_row("SELECT reactions FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, &msg], |r| r.get(0)).ok();
                    let Some(old) = old else { return Ok(0) };
                    let mut all: Vec<serde_json::Value> = serde_json::from_str(&old).unwrap_or_default();
                    all.retain(|r| !(r["from_id"] == from_id.as_str() || (mine && r["mine"] == true)));
                    if !emoji.is_empty() {
                        all.push(json!({ "from_id": from_id, "from_name": from_name, "mine": mine, "emoji": emoji }));
                    }
                    c.execute("UPDATE linked_messages SET reactions = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, serde_json::Value::from(all).to_string()])
                })?;
                if changed == 0 {
                    self.too_early(id, &chat.clone(), &msg.clone(), Heard::Reaction { chat, id: msg, from_id, from_name, mine, emoji });
                    return Ok(());
                }
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Edit { chat, id: msg, text, extra } => {
                self.changed_live(id, &chat, &msg);
                let changed = self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET text = CASE WHEN deleted = 1 THEN text ELSE ?4 END, edited = 1,
                            extra = CASE WHEN deleted = 1 OR ?5 IS NULL THEN extra ELSE NULLIF(json_patch(COALESCE(extra, '{}'), ?5), '{}') END
                         WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg, text, extra.as_ref().map(serde_json::Value::to_string)],
                    )
                })?;
                if changed == 0 {
                    self.too_early(id, &chat.clone(), &msg.clone(), Heard::Edit { chat, id: msg, text, extra });
                    return Ok(());
                }
                self.relist(id, &chat, None)?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Deleted { chat, id: msg } => {
                self.changed_live(id, &chat, &msg);
                let gone = self.files_of(id, &chat, Some(std::slice::from_ref(&msg)))?;
                // Of what it held beside its words (a link's preview, its formatting) only its topic stays: its place.
                let changed = self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET text = '', media = NULL, raw = NULL, quote = NULL, file = NULL, deleted = 1,
                            extra = CASE WHEN json_extract(extra, '$.topic') IS NULL THEN NULL ELSE json_object('topic', json_extract(extra, '$.topic')) END
                         WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg],
                    )
                })?;
                self.files_gone(id, &gone)?;
                if changed == 0 {
                    self.too_early(id, &chat.clone(), &msg.clone(), Heard::Deleted { chat, id: msg });
                    return Ok(());
                }
                self.relist(id, &chat, None)?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Receipt { chat, ids, state, who, at } => {
                // A message whose sending never got its answer, and that arrived all the same.
                self.settled_by_receipt(id, &ids)?;
                // One of a group's: how far the message is for all of them.
                let far = match &who {
                    Some(who) => self.receipts_of(id, &chat, &ids, &state, who, at.unwrap_or_else(crate::now_ms))?,
                    None => HashMap::new(),
                };
                // A receipt only moves a message on: read is past delivered, played past read.
                let early = self.db.with(|c| {
                    let mut early = Vec::new();
                    for msg in &ids {
                        let now = far.get(msg).map_or(Some(&state), Option::as_ref);
                        c.execute(
                            &format!("UPDATE linked_messages SET state = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3 AND {} > {}", rank_sql("?4"), rank_sql("state")),
                            rusqlite::params![id, chat, msg, now],
                        )?;
                        if c.query_row("SELECT COUNT(*) FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, msg], |r| r.get::<_, i64>(0))? == 0 {
                            early.push(msg.clone());
                        }
                    }
                    Ok(early)
                })?;
                for msg in early {
                    self.too_early(id, &chat, &msg, Heard::Receipt { chat: chat.clone(), ids: vec![msg.clone()], state: state.clone(), who: who.clone(), at });
                }
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "receipt": state }));
            }
            Heard::Typing { chat, from_id, state } => self.events.tell("linked.typing", Some(id), json!({ "chat": chat, "from_id": from_id, "state": state })),
            Heard::Picture { id: who } => {
                self.db.with(|c| c.execute("DELETE FROM linked_pictures WHERE account = ?1 AND who = ?2", [id, &who]))?;
                self.events.tell("linked.picture", Some(id), json!({ "who": who }));
            }
            Heard::ReadUpTo { chat, upto } => {
                self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET state = 'read' WHERE account = ?1 AND chat = ?2 AND mine = 1 AND CAST(id AS INTEGER) <= ?3 AND COALESCE(state, '') NOT IN ('read', 'played')",
                        rusqlite::params![id, chat, upto],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "receipt": "read" }));
            }
            Heard::Reactions { chat, id: msg, reactions } => {
                self.changed_live(id, &chat, &msg);
                self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET reactions = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg, serde_json::Value::from(reactions).to_string()],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Reacted { chat, id: msg, who, emoji, on } => {
                let changed = self.db.with(|c| {
                    let old: Option<String> =
                        c.query_row("SELECT reactions FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 0", [id, &chat, &msg], |r| r.get(0)).optional()?;
                    // One that is not kept comes with its reactions when its chat is read.
                    let Some(old) = old else { return Ok(0) };
                    let mut all: Vec<serde_json::Value> = serde_json::from_str(&old).unwrap_or_default();
                    let of = |r: &serde_json::Value| emoji.as_deref().is_none_or(|e| r["emoji"].as_str().is_some_and(|r| same_emoji(r, e)));
                    match &who {
                        None => all.retain(|r| !of(r)),
                        Some(who) => {
                            let theirs = |r: &serde_json::Value| of(r) && (r["from_id"] == who.id.as_str() || (who.mine && r["mine"] == true));
                            // One whose giver the service did not name, where it only counted them.
                            let counted = |r: &serde_json::Value| of(r) && r["mine"] != true && r["from_id"] == "";
                            match all.iter().position(theirs) {
                                Some(at) if !on => drop(all.remove(at)),
                                None if on => all.push(json!({ "from_id": who.id, "from_name": who.name, "mine": who.mine, "emoji": emoji })),
                                None if !who.mine => {
                                    if let Some(at) = all.iter().position(counted) {
                                        match all[at]["count"].as_u64() {
                                            Some(n) if n > 1 => all[at]["count"] = (n - 1).into(),
                                            _ => drop(all.remove(at)),
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    c.execute("UPDATE linked_messages SET reactions = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, serde_json::Value::from(all).to_string()])
                })?;
                if changed > 0 {
                    self.changed_live(id, &chat, &msg);
                    self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
                }
            }
            Heard::DeletedAnywhere { ids } => {
                for msg in ids {
                    // A channel's and a secret chat's ids are their own: another message may have the same one there.
                    let chats: Vec<String> = self.db.with(|c| c.prepare("SELECT chat FROM linked_messages WHERE account = ?1 AND id = ?2")?.query_map([id, &msg], |r| r.get(0))?.collect())?;
                    let chats: Vec<String> = chats.into_iter().filter(|c| !history::is_channel(c) && !c.starts_with("secret:")).collect();
                    if chats.is_empty() {
                        self.too_early(id, "", &msg, Heard::Deleted { chat: String::new(), id: msg.clone() });
                    }
                    for chat in chats {
                        self.heard(id, Heard::Deleted { chat, id: msg.clone() })?;
                    }
                }
            }
            Heard::Changed { chat, id: msg, media, extra } => {
                self.changed_live(id, &chat, &msg);
                self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET media = CASE WHEN ?4 IS NULL OR deleted = 1 THEN media WHEN media IS NULL THEN ?4 ELSE json_patch(media, ?4) END,
                            extra = CASE WHEN ?5 IS NULL OR deleted = 1 THEN extra WHEN extra IS NULL THEN ?5 ELSE json_patch(extra, ?5) END WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg, media.map(|m| m.to_string()), extra.map(|e| e.to_string())],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Pinned { chat, ids, pinned } => {
                for msg in &ids {
                    self.changed_live(id, &chat, msg);
                    let changed =
                        self.db.with(|c| c.execute("UPDATE linked_messages SET pinned = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, pinned as i64]))?;
                    if changed == 0 {
                        self.too_early(id, &chat, msg, Heard::Pinned { chat: chat.clone(), ids: vec![msg.clone()], pinned });
                    }
                }
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": if let [one] = &ids[..] { one } else { "all" } }));
            }
            Heard::Starred { chat, id: msg, starred } => {
                let changed = self.db.with(|c| c.execute("UPDATE linked_messages SET starred = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, starred as i64]))?;
                if changed == 0 {
                    self.too_early(id, &chat.clone(), &msg.clone(), Heard::Starred { chat, id: msg, starred });
                    return Ok(());
                }
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Faved(f) => self.keep_faved(id, &f)?,
            Heard::Favourites(all) => {
                self.db.with(|c| {
                    let whole = c.unchecked_transaction()?;
                    whole.execute("UPDATE linked_chats SET favourite = NULL WHERE account = ?1 AND favourite IS NOT NULL", [id])?;
                    for (place, ids) in all.iter().enumerate() {
                        for chat in ids {
                            whole.execute("UPDATE linked_chats SET favourite = ?3 WHERE account = ?1 AND id = ?2", rusqlite::params![id, chat, place as i64])?;
                        }
                    }
                    whole.commit()
                })?;
                self.events.tell("linked.chats", Some(id), json!({}));
            }
            Heard::Stays { chat, id: msg, stays } => {
                let changed = self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET extra = json_set(COALESCE(extra, '{}'), '$.stays', json(CASE WHEN ?4 THEN 'true' ELSE 'false' END)),
                            expires = CASE WHEN ?4 THEN NULL ELSE COALESCE(expires, at + 1000 * (SELECT NULLIF(lasting, 0) FROM linked_chats WHERE account = ?1 AND id = ?2)) END
                         WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 0",
                        rusqlite::params![id, chat, msg, stays],
                    )
                })?;
                if changed == 0 {
                    self.too_early(id, &chat.clone(), &msg.clone(), Heard::Stays { chat, id: msg, stays });
                    return Ok(());
                }
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Places { places, whole } => {
                self.db.with(|c| {
                    let all = c.unchecked_transaction()?;
                    if whole {
                        all.execute("DELETE FROM linked_places WHERE account = ?1", [id])?;
                    }
                    for p in &places {
                        all.execute(
                            "INSERT INTO linked_places (account, id, name, position, said) VALUES (?1, ?2, ?3, ?4, ?5)
                             ON CONFLICT (account, id) DO UPDATE SET name = excluded.name, position = excluded.position, said = excluded.said",
                            rusqlite::params![id, p.id, p.name, p.position, p.said.to_string()],
                        )?;
                    }
                    all.commit()
                })?;
                // Those the person left while Demido was away.
                if whole {
                    let here: std::collections::HashSet<&str> = places.iter().map(|p| p.id.as_str()).collect();
                    let kept: Vec<String> = self.db.with(|c| {
                        c.prepare("SELECT DISTINCT json_extract(extra, '$.server') FROM linked_chats WHERE account = ?1 AND json_extract(extra, '$.server') IS NOT NULL")?
                            .query_map([id], |r| r.get(0))?
                            .collect()
                    })?;
                    for server in kept.into_iter().filter(|s| !here.contains(s.as_str())) {
                        self.heard(id, Heard::Channels { server, all: Vec::new() })?;
                    }
                }
                self.events.tell("linked.places", Some(id), json!({}));
            }
            Heard::Friends => {
                self.events.tell("linked.friends", Some(id), json!({}));
            }
            Heard::PlaceGone(place) => {
                self.db.with(|c| c.execute("DELETE FROM linked_places WHERE account = ?1 AND id = ?2", [id, &place]))?;
                self.events.tell("linked.places", Some(id), json!({}));
                self.heard(id, Heard::Channels { server: place, all: Vec::new() })?;
            }
            Heard::Channels { server, all } => {
                // One kept before Demido knew its server is known by the server's name.
                let gone: Vec<String> = self.db.with(|c| {
                    c.prepare(
                        "SELECT id FROM linked_chats WHERE account = ?1 AND (
                            (json_extract(extra, '$.server') = ?2 AND COALESCE(json_extract(extra, '$.parent'), id) NOT IN (SELECT value FROM json_each(?3)))
                            OR (json_extract(extra, '$.server') IS NULL AND (name LIKE '#%' OR kind = 'voice') AND id NOT IN (SELECT value FROM json_each(?3))
                                AND place = (SELECT name FROM linked_places WHERE account = ?1 AND id = ?2)))",
                    )?
                    .query_map(rusqlite::params![id, server, json!(all).to_string()], |r| r.get(0))?
                    .collect()
                })?;
                if !gone.is_empty() {
                    for chat in gone {
                        self.chat_gone(id, &chat)?;
                    }
                    self.events.tell("linked.chats", Some(id), json!({}));
                }
            }
            Heard::Voted { chat, id: msg, option, mine, on } => {
                let Some(mut media) = self.one(id, &chat, &msg).ok().and_then(|l| l.media).filter(|m| m["kind"] == "poll") else { return Ok(()) };
                let mut moved = false;
                for a in media["answers"].as_array_mut().into_iter().flatten().filter(|a| a["option"] == option.as_str()) {
                    // The person's own was counted when they gave it here.
                    if mine && a["chosen"] == on {
                        continue;
                    }
                    a["voters"] = json!((a["voters"].as_i64().unwrap_or(0) + if on { 1 } else { -1 }).max(0));
                    if mine {
                        a["chosen"] = json!(on);
                    }
                    moved = true;
                }
                if moved {
                    let answers = media["answers"].as_array().cloned().unwrap_or_default();
                    media["voted"] = json!(answers.iter().any(|a| a["chosen"] == true));
                    media["total"] = json!(answers.iter().map(|a| a["voters"].as_i64().unwrap_or(0)).sum::<i64>());
                    self.heard(id, Heard::Changed { chat, id: msg, media: Some(media), extra: None })?;
                }
            }
            Heard::ChatGone(chat) => {
                self.chat_gone(id, &chat)?;
                self.events.tell("linked.chats", Some(id), json!({}));
            }
            Heard::Gone4Me { chat, id: msg } => {
                let Ok(gone) = self.one(id, &chat, &msg) else {
                    self.too_early(id, &chat.clone(), &msg.clone(), Heard::Gone4Me { chat, id: msg });
                    return Ok(());
                };
                let files = self.files_of(id, &chat, Some(std::slice::from_ref(&msg)))?;
                self.db.with(|c| c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, &msg]))?;
                self.files_gone(id, &files)?;
                self.relist(id, &chat, Some(gone.at))?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Cleared { chat, delete, upto, keep_starred } => {
                let upto = upto.unwrap_or(i64::MAX);
                let gone: Vec<files::Gone> = self.db.with(|c| {
                    let gone = c
                        .prepare("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2 AND at <= ?3 AND (?4 = 0 OR starred = 0) RETURNING chat, id, file")?
                        .query_map(rusqlite::params![id, chat, upto, keep_starred], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                        .collect::<rusqlite::Result<_>>()?;
                    c.execute("DELETE FROM linked_gaps WHERE account = ?1 AND chat = ?2 AND before_at <= ?3", rusqlite::params![id, chat, upto])?;
                    // Its words, in what was sent there and is not known to have arrived, go too.
                    c.execute("UPDATE linked_sends SET draft = NULL WHERE account = ?1 AND chat = ?2 AND at <= ?3", rusqlite::params![id, chat, upto])?;
                    Ok(gone)
                })?;
                self.files_gone(id, &gone)?;
                match self.end_of(id, &chat, None, true)? {
                    // What is left: what came since, or what is starred.
                    Some(left) => self.db.with(|c| {
                        c.execute(
                            "UPDATE linked_chats SET last_text = ?3, mentions = 0, unread = MIN(unread, (SELECT COUNT(*) FROM linked_messages WHERE account = ?1 AND chat = ?2 AND mine = 0 AND deleted = 0 AND at > ?4))
                             WHERE account = ?1 AND id = ?2",
                            rusqlite::params![id, chat, short(&left), upto],
                        )
                    })?,
                    // A chat whose newest message came after (and is not kept) stays in the list as it is.
                    None if delete => self.db.with(|c| c.execute("DELETE FROM linked_chats WHERE account = ?1 AND id = ?2 AND COALESCE(last_at, 0) <= ?3", rusqlite::params![id, chat, upto]))?,
                    None => self.db.with(|c| {
                        c.execute("UPDATE linked_chats SET last_text = '', unread = 0, mentions = 0 WHERE account = ?1 AND id = ?2 AND COALESCE(last_at, 0) <= ?3", rusqlite::params![id, chat, upto])
                    })?,
                };
                self.events.tell("linked.chats", Some(id), json!({}));
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": "all" }));
            }
            Heard::PollVote { chat, poll, vote } => {
                // The newest vote of each voter is kept; counting them is the helper's (it has the keys).
                if self.one(id, &chat, &poll).is_err() {
                    self.too_early(id, &chat.clone(), &poll.clone(), Heard::PollVote { chat, poll, vote });
                    return Ok(());
                }
                self.db.with(|c| {
                    let media: Option<String> = c.query_row("SELECT media FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, &poll], |r| r.get(0)).ok().flatten();
                    let Some(mut media) = media.and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok()) else { return Ok(0) };
                    let voter = vote["voter"].as_str().unwrap_or_default().to_string();
                    let older = media["votes"][&voter]["at"].as_i64().unwrap_or(0);
                    if vote["at"].as_i64().unwrap_or(0) >= older {
                        if !media["votes"].is_object() {
                            media["votes"] = json!({});
                        }
                        media["votes"][&voter] = vote;
                    }
                    c.execute("UPDATE linked_messages SET media = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, poll, media.to_string()])
                })?;
                // Counted beside what hears this: counting asks the helper, whose orders pass through the same loop.
                if let Some(me) = self.shared() {
                    let id = id.to_string();
                    tokio::spawn(async move {
                        if let Err(e) = me.tally(&id, &chat, &poll).await {
                            tracing::warn!("a poll's votes could not be counted: {e}");
                        }
                    });
                }
            }
            Heard::Story(story) => {
                self.keep_story(id, &story)?;
                self.events.tell("linked.story", Some(id), json!({ "who": story.who }));
            }
            Heard::StorySeen { who, ids } => {
                self.db.with(|c| {
                    for story in &ids {
                        c.execute("UPDATE linked_stories SET seen = 1 WHERE account = ?1 AND who = ?2 AND id = ?3", [id, &who, story])?;
                    }
                    Ok(())
                })?;
                self.events.tell("linked.story", Some(id), json!({ "who": who }));
            }
            Heard::StoryViewed { ids, who, at } => {
                // One viewer once, by any of their ids; the first time they saw it.
                let Some(first) = who.iter().find(|w| w.ends_with("@s.whatsapp.net")).or(who.first()).cloned() else { return Ok(()) };
                self.db.with(|c| {
                    for story in &ids {
                        let Ok(extra) = c.query_row("SELECT extra FROM linked_stories WHERE account = ?1 AND mine = 1 AND id = ?2", [id, story], |r| r.get::<_, Option<String>>(0)) else { continue };
                        let mut extra: serde_json::Value = extra.and_then(|e| serde_json::from_str(&e).ok()).filter(serde_json::Value::is_object).unwrap_or_else(|| json!({}));
                        let seen = extra["viewers"].as_array().is_some_and(|v| v.iter().any(|x| x["ids"].as_array().is_some_and(|i| i.iter().any(|i| who.iter().any(|w| i == w)))));
                        if seen {
                            continue;
                        }
                        if !extra["viewers"].is_array() {
                            extra["viewers"] = json!([]);
                        }
                        if let Some(v) = extra["viewers"].as_array_mut() {
                            v.push(json!({ "who": first, "ids": who, "at": at }));
                        }
                        c.execute("UPDATE linked_stories SET extra = ?3 WHERE account = ?1 AND id = ?2 AND mine = 1", rusqlite::params![id, story, extra.to_string()])?;
                    }
                    Ok(())
                })?;
                self.events.tell("linked.story", Some(id), json!({ "viewed": ids }));
            }
            Heard::StoryGone { who, id: story } => {
                let file: Option<String> = self
                    .db
                    .with(|c| c.query_row("DELETE FROM linked_stories WHERE account = ?1 AND who = ?2 AND id = ?3 RETURNING file", [id, &who, &story], |r| r.get::<_, Option<String>>(0)).optional())?
                    .flatten();
                if let Some(file) = file {
                    self.story_file_gone(id, &file);
                }
                self.events.tell("linked.story", Some(id), json!({ "who": who }));
            }
            Heard::Call { call, said } => self.call_said(id, &call, said)?,
            // Taken by the account's worker (`pass_orders`), never here.
            Heard::Secret(_) => {}
            Heard::CallVoice { call, pcm } => self.call_heard_voice(id, &call, pcm),
            Heard::CallPicture { call, picture } => self.call_heard_picture(id, &call, picture),
            Heard::TgCall(said) => {
                self.tg_call_heard(id, said)?;
            }
            Heard::CallSignal { call, data } => self.call_heard_signal(id, &call, data),
            Heard::Presence { who, online, last_seen } => {
                let said = json!({ "who": who, "online": online, "last_seen": last_seen });
                self.presence.lock().unwrap_or_else(|e| e.into_inner()).insert((id.to_string(), who), said.clone());
                self.events.tell("linked.presence", Some(id), said);
            }
            Heard::ReadElsewhere { chat, upto } => {
                let changed = self.db.with(|c| {
                    if let ReadTo::Message(msg) = &upto {
                        c.execute("UPDATE linked_chats SET read_to = ?3 WHERE account = ?1 AND id = ?2 AND (length(?3), ?3) > (length(read_to), read_to)", [id, &chat, msg])?;
                    }
                    // Those that came since were not read; and how many of them name the person.
                    let since = "SELECT COUNT(*), COUNT(json_extract(extra, '$.for_me')) FROM linked_messages WHERE account = ?1 AND chat = ?2 AND mine = 0 AND deleted = 0 AND";
                    let both = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, r.get(1)?));
                    let (after, named): (i64, i64) = match upto {
                        ReadTo::Message(msg) => c.query_row(&format!("{since} (length(id), id) > (length(?3), ?3)"), [id, &chat, &msg], both)?,
                        ReadTo::Time(at) => c.query_row(&format!("{since} at > ?3"), rusqlite::params![id, chat, at], both)?,
                        ReadTo::These(msgs) => c.query_row(
                            // None of them kept: all there is was there before them.
                            &format!("{since} at > (SELECT MAX(at) FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id IN (SELECT value FROM json_each(?3)))"),
                            rusqlite::params![id, chat, json!(msgs).to_string()],
                            both,
                        )?,
                        ReadTo::All => (0, 0),
                    };
                    c.execute(
                        "UPDATE linked_chats SET unread = MIN(unread, ?3), mentions = MIN(mentions, ?4), marked = 0 WHERE account = ?1 AND id = ?2 AND (unread > ?3 OR mentions > ?4 OR marked != 0)",
                        rusqlite::params![id, chat, after, named],
                    )
                })?;
                if changed > 0 {
                    self.events.tell("linked.chats", Some(id), json!({}));
                }
            }
            Heard::UnreadAfter { chat, id: msg } => {
                let changed = self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_chats SET (unread, mentions) = (SELECT COUNT(*), COUNT(json_extract(extra, '$.for_me')) FROM linked_messages
                            WHERE account = ?1 AND chat = ?2 AND mine = 0 AND deleted = 0 AND (length(id), id) > (length(?3), ?3)),
                            read_to = CASE WHEN read_to IS NULL THEN NULL ELSE ?3 END
                         WHERE account = ?1 AND id = ?2",
                        [id, &chat, &msg],
                    )
                })?;
                if changed > 0 {
                    self.events.tell("linked.chats", Some(id), json!({}));
                }
            }
            Heard::UnreadAtMost { chat, unread, mentions, marked, asked } => {
                let changed = self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_chats SET unread = MIN(unread, ?3), mentions = MIN(mentions, ?3, COALESCE(?6, mentions)), marked = COALESCE(?4, marked) WHERE account = ?1 AND id = ?2
                         AND (unread > ?3 OR mentions > COALESCE(?6, mentions) OR marked != COALESCE(?4, marked)) AND (?5 IS NULL OR COALESCE(last_at, 0) < ?5 - 60000)",
                        rusqlite::params![id, chat, unread.max(0), marked, asked, mentions],
                    )
                })?;
                if changed > 0 {
                    self.events.tell("linked.chats", Some(id), json!({}));
                }
            }
            Heard::MarkedIs { chat, marked } => {
                let changed = self.db.with(|c| c.execute("UPDATE linked_chats SET marked = ?3 WHERE account = ?1 AND id = ?2 AND marked != ?3", rusqlite::params![id, chat, marked]))?;
                if changed > 0 {
                    self.events.tell("linked.chats", Some(id), json!({}));
                }
            }
            Heard::Gone(why) => {
                self.db.with(|c| c.execute("UPDATE linked_accounts SET state = 'gone' WHERE id = ?1", [id]))?;
                self.events.append("linked.gone", Some(id), json!({ "why": why }))?;
            }
            // Its connection ends with it (`pass_orders`), which says why.
            Heard::Refused(_) => {}
        }
        Ok(())
    }

    /// A chat that is no more leaves the list, with its messages and their files.
    fn chat_gone(&self, id: &str, chat: &str) -> Result<()> {
        let files = self.files_of(id, chat, None)?;
        self.db.with(|c| {
            let all = c.unchecked_transaction()?;
            all.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2", [id, chat])?;
            all.execute("DELETE FROM linked_gaps WHERE account = ?1 AND chat = ?2", [id, chat])?;
            all.execute("DELETE FROM linked_chats WHERE account = ?1 AND id = ?2", [id, chat])?;
            all.commit()
        })?;
        self.files_gone(id, &files)
    }

    /// Discord's servers in the person's order.
    pub fn places(&self, id: &str) -> Result<Vec<Place>> {
        self.get(id)?;
        self.db.with(|c| {
            c.prepare("SELECT id, name, position, said FROM linked_places WHERE account = ?1 ORDER BY position, name COLLATE NOCASE")?
                .query_map([id], |r| Ok(Place { id: r.get(0)?, name: r.get(1)?, position: r.get(2)?, said: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default() }))?
                .collect()
        })
    }

    /// Messages whose time is up, in chats whose messages disappear: gone here too, with their files. How many.
    pub(crate) fn expire(&self) -> Result<usize> {
        let over: Vec<(String, String, String)> = self.db.with(|c| {
            c.prepare("SELECT account, chat, id FROM linked_messages WHERE expires IS NOT NULL AND expires <= ?1")?.query_map([crate::now_ms()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
        })?;
        for (id, chat, msg) in &over {
            self.heard(id, Heard::Gone4Me { chat: chat.clone(), id: msg.clone() })?;
        }
        Ok(over.len())
    }

    /// Starts every linked account's connection: when the server starts.
    pub fn start_all(self: &Arc<Self>) {
        let _ = self.me.set(Arc::downgrade(self));
        self.sends_left_halfway();
        self.schedules_left_halfway();
        self.left_files();
        for account in self.all().unwrap_or_default() {
            if account.state == "linked" {
                self.start(&account.id);
            }
        }
        let me = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(20));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                let Some(me) = me.upgrade() else { return };
                if let Err(e) = me.expire() {
                    tracing::warn!("messages whose time is up could not be taken away: {e}");
                }
            }
        });
    }

    pub fn start(self: &Arc<Self>, id: &str) {
        self.start_with(id, None);
    }

    /// Starts an account's connection on a task of its own, and keeps it (`connection`): one that breaks is made again, and
    /// one the service refuses is not.
    fn start_with(self: &Arc<Self>, id: &str, phone: Option<String>) {
        let _ = self.me.set(Arc::downgrade(self));
        let service = self.get(id).map_or("The service", |a| orders::service_name(&a.service));
        let link = Arc::new(Link::said_as(self.events.clone(), "linked", service, id));
        let (orders, inbox) = mpsc::channel::<Order>(64);
        // Held until the account is among those that run: a connection that is made at once is told to `links`, and would
        // find nobody there, and the account would stand at "Connecting" for good.
        let mut running = self.lock();
        let task = tokio::spawn({
            let (me, id, link) = (self.clone(), id.to_string(), link.clone());
            async move {
                let inbox = tokio::sync::Mutex::new(Inbox { orders: inbox, waiting: VecDeque::new() });
                let session = discord::Before::default();
                keep_connected(&link, &me.vault, || me.run(&id, &inbox, phone.clone(), session.clone())).await;
                me.events.tell("linked.changed", Some(&id), json!({}));
            }
        });
        running.links.insert(id.into(), link);
        running.orders.insert(id.into(), orders);
        if let Some(old) = running.tasks.insert(id.into(), task) {
            old.abort();
        }
    }

    /// Connects an account now, as the person asked: one that waits to try again does it at once, and one that was
    /// refused, or stopped, is tried anew.
    pub fn connect(self: &Arc<Self>, id: &str) -> Result<Account> {
        let account = self.get(id)?;
        let going = {
            let running = self.lock();
            running.tasks.get(id).filter(|t| !t.is_finished()).and_then(|_| running.links.get(id).cloned())
        };
        match going {
            Some(link) => {
                link.try_now();
                // WhatsApp's helper makes its connection again itself, after pauses of its own.
                if account.service == "whatsapp" && link.standing().state != State::Connected {
                    let _ = self.tell_connection(id, json!({ "do": "connect" }));
                }
            }
            None if account.state == "linking" && account.service == "telegram" => {
                return Err(Error::Invalid("This account is not linked yet. Give the code Telegram sent, or remove it here and link it again.".into()));
            }
            // The keys of a link WhatsApp ended open nothing any more.
            None if account.state == "gone" && account.service == "whatsapp" => {
                return Err(Error::Invalid("WhatsApp ended this link. Remove the account here, and link it again.".into()));
            }
            None => self.start(id),
        }
        self.get(id)
    }

    /// Ends every connection: when the server stops.
    pub fn end(&self) {
        let mut running = self.lock();
        running.orders.clear();
        for (_, task) in running.tasks.drain() {
            task.abort();
        }
    }

    async fn run(self: &Arc<Self>, id: &str, inbox: &tokio::sync::Mutex<Inbox>, phone: Option<String>, session: discord::Before) -> Result<()> {
        let (account, me) = self.with_me(id)?;
        let mut inbox = inbox.lock().await;
        // A call's frames that waited for this connection are of a call that ended.
        inbox.waiting.retain(|o| !matches!(o, Order::Tell { .. }));
        let (tx, mut rx) = mpsc::channel::<Heard>(256);
        let (to, from_window) = mpsc::channel::<Order>(16);
        // Each service's connection takes the window's orders as the others do (Discord's, but its member lists, by REST: G36).
        let mut task = Ending(match account.service.as_str() {
            "discord" => tokio::spawn(discord::run(self.discord_gateway.clone(), self.discord_client(id).await?, session, me, tx, from_window)),
            "telegram" => {
                let position: Option<String> = self.db.with(|c| c.query_row("SELECT position FROM linked_accounts WHERE id = ?1", [id], |r| r.get(0)))?;
                let position = position.and_then(|p| serde_json::from_str(&p).ok());
                tokio::spawn(self.telegram.clone().run(self.secret(id).await?, position, me, tx, from_window))
            }
            "whatsapp" => tokio::spawn(self.whatsapp.clone().run(self.folder(id), phone, tx, from_window)),
            other => return Err(Error::Invalid(format!("unknown service {other}"))),
        });
        let ended = Self::pass_orders(self, id, &mut inbox, to, &mut rx).await;
        // WhatsApp's calls go through its helper, which is gone. Telegram's go on in the window.
        if account.service == "whatsapp" {
            self.calls_over(id);
        }
        if let Some(why) = ended {
            return Err(why);
        }
        (&mut task.0).await.map_err(|e| Error::Other(e.to_string()))?
    }

    /// Keeps what a connection hears, and passes the window's orders on to it, until it ends (`None`: look at how
    /// it ended) or something ended it (why).
    async fn pass_orders(me: &Arc<Self>, id: &str, inbox: &mut Inbox, to: mpsc::Sender<Order>, rx: &mut mpsc::Receiver<Heard>) -> Option<Error> {
        let this = me.as_ref();
        // Orders wait here, not in the connection's own queue: what the service says is always taken in, so the
        // connection never waits to tell something while Demido waits to give it an order (DECISIONS G32).
        let Inbox { orders, waiting } = inbox;
        // Whether the connection still takes orders. One that ended may have said more, which is taken in first.
        let mut taking = true;
        // Whether the service took this connection in. Until then what is asked of it waits here, for the next one if this
        // one never is: an order it had been given already would end with it.
        let mut taken_in = false;
        loop {
            // One given up while it waited is not done any more.
            waiting.retain(|o| !o.given_up());
            // To sign out, or to connect at once, is for a connection that is not taken in too.
            let next = waiting.iter().position(|o| taken_in || matches!(o, Order::SignOut { .. } | Order::Tell { .. }));
            tokio::select! {
                heard = rx.recv() => match heard {
                    Some(Heard::Gone(why)) => { this.hear(id, Heard::Gone(why.clone())); return Some(Error::Invalid(why)); }
                    Some(Heard::Refused(why)) => return Some(Error::Invalid(why)),
                    // A secret chat's news: taken in its order by the account's worker (G45).
                    Some(Heard::Secret(news)) => me.secret_queued(id, news),
                    // A Telegram call that rings here is said to have reached a device, or refused as busy (G49).
                    Some(Heard::TgCall(said)) => {
                        let answer = this.tg_call_heard(id, said).unwrap_or_default();
                        if let Some(what) = answer {
                            let (me, id) = (me.clone(), id.to_string());
                            tokio::spawn(async move { let _ = me.ask(&id, what, std::time::Duration::from_secs(20)).await; });
                        }
                    }
                    Some(h) => {
                        taken_in |= matches!(h, Heard::Connected);
                        this.hear(id, h);
                    }
                    None => return None,
                },
                order = orders.recv(), if waiting.len() < 4096 => match order {
                    Some(order) => waiting.push_back(order),
                    None => return Some(Error::NotFound("The account was removed.".into())),
                },
                permit = to.reserve(), if taking && next.is_some() => match permit {
                    Ok(permit) => { if let Some(order) = next.and_then(|n| waiting.remove(n)) { permit.send(order); } }
                    Err(_) => taking = false,
                },
            }
        }
    }
}

/// How far a message got, as a number (a piece of SQL): read is past delivered, played past read.
fn rank_sql(state: &str) -> String {
    format!("(CASE {state} WHEN 'sent' THEN 1 WHEN 'delivered' THEN 2 WHEN 'read' THEN 3 WHEN 'played' THEN 4 ELSE 0 END)")
}

/// A message in the chat list, as long as fits there.
fn short(line: &Line) -> String {
    preview(line).chars().take(160).collect()
}

/// A message in a line of the chat list: its words, or what it carries.
pub fn preview(line: &Line) -> String {
    if line.deleted {
        return "This message was deleted".into();
    }
    let Some(media) = &line.media else { return line.text.clone() };
    let seconds = media["seconds"].as_u64().map(|s| format!(" ({}:{:02})", s / 60, s % 60)).unwrap_or_default();
    let what = match media["kind"].as_str().unwrap_or_default() {
        "image" => "📷 Photo".to_string(),
        "gif" => "GIF".to_string(),
        "video" => format!("🎥 Video{seconds}"),
        "voice" => format!("🎤 Voice message{seconds}"),
        "audio" => format!("🎵 Audio{seconds}"),
        "document" => format!("📄 {}", media["name"].as_str().unwrap_or("Document")),
        "sticker" => format!("{} Sticker", media["emoji"].as_str().unwrap_or("")).trim().to_string(),
        "poll" => format!("📊 {}", media["question"].as_str().unwrap_or("Poll")),
        "location" => "📍 Location".to_string(),
        "contact" => format!("👤 {}", media["name"].as_str().unwrap_or("Contact")),
        _ => String::new(),
    };
    if line.text.is_empty() || matches!(media["kind"].as_str(), Some("location" | "contact" | "poll")) { what } else { format!("{what}: {}", line.text) }
}

/// What is read of a kept message, in this order (`line_row`).
const LINE_COLUMNS: &str = "chat, id, from_id, from_name, mine, text, at, media, file, quote, reactions, edited, deleted, forwarded, state, raw, extra, starred, pinned, expires";

fn line_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Line> {
    let json = |i: usize| -> rusqlite::Result<Option<serde_json::Value>> { Ok(r.get::<_, Option<String>>(i)?.and_then(|t| serde_json::from_str(&t).ok())) };
    Ok(Line {
        chat: r.get(0)?,
        id: r.get(1)?,
        from_id: r.get(2)?,
        from_name: r.get(3)?,
        mine: r.get::<_, i64>(4)? != 0,
        text: r.get(5)?,
        at: r.get(6)?,
        media: json(7)?,
        file: r.get::<_, Option<String>>(8)?.is_some(),
        quote: json(9)?,
        reactions: json(10)?.and_then(|v| v.as_array().cloned()).unwrap_or_default(),
        edited: r.get::<_, i64>(11)? != 0,
        deleted: r.get::<_, i64>(12)? != 0,
        forwarded: r.get::<_, i64>(13)? != 0,
        state: r.get(14)?,
        raw: r.get(15)?,
        extra: json(16)?,
        starred: r.get::<_, i64>(17)? != 0,
        pinned: r.get::<_, i64>(18)? != 0,
        gap: false,
        expires: r.get(19)?,
    })
}

/// Whether two reactions are the same emoji. A Discord server's own was kept by its name alone before (`:heron:`), and is
/// kept as Discord writes it now (`<:heron:55>`).
fn same_emoji(a: &str, b: &str) -> bool {
    let name = |e: &str| e.trim_start_matches("<a").trim_start_matches('<').split(':').nth(1).map(str::to_string);
    a == b || (a.starts_with(':') || b.starts_with(':')) && a.len() > 2 && name(a).is_some_and(|n| Some(n) == name(b))
}

/// Whether a message names the person, or answers them, as its service's side marked it.
fn for_me(line: &Line) -> bool {
    line.extra.as_ref().is_some_and(|e| e["for_me"] == true)
}

pub mod act;
pub mod calls;
mod files;
pub mod friends;
pub mod gifs;
pub mod history;
pub mod look;
pub mod members;
pub mod models;
pub mod more;
pub mod ogg;
pub mod orders;
mod photo;
pub mod secret;
pub mod secrets;
mod sends;
pub(crate) mod servers;
pub mod social;
#[cfg(any(test, debug_assertions))]
pub mod stand_in;
pub mod stream;
pub mod tg;
pub mod tgcalls;
pub mod threads;

#[cfg(test)]
mod tests;
