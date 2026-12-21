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

pub mod discord;
pub mod telegram;
pub mod whatsapp;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use utoipa::ToSchema;

use crate::db::Db;
use crate::events::EventLog;
use crate::vault::Vault;
use crate::{Error, Result, now_ms};

/// A linked account, as the window sees it. Never its secret.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Account {
    pub id: String,
    /// `whatsapp`, `telegram` or `discord`.
    pub service: String,
    /// The name the service shows for it.
    pub name: String,
    /// Its username or phone number there.
    pub handle: String,
    /// `linking` (a step is waiting for the person) or `linked`.
    pub state: String,
    /// What linking waits for, while it does.
    pub step: Option<Step>,
    /// Whether its connection to the service is running now.
    pub running: bool,
    /// Why it is not, when it stopped.
    pub problem: Option<String>,
    pub secret: Option<crate::vault::KeyFacts>,
    /// Whether opening a chat in Demido tells the people who wrote that it was read (read receipts), as the
    /// service's own app does. Default on; the person turns it off for the account.
    pub send_read: bool,
    pub created_at: i64,
}

/// What linking an account waits for: a code the service sent the person, their password, or the phone to scan
/// or type a code Demido shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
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
    /// Unread, as the service counts them and as new ones come; opening the chat sets it to none.
    pub unread: i64,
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
    /// What the service says of the chat beside its name: `{ bot, contact, own (the person's own, Telegram's Saved
    /// Messages), blocked, verified }`.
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
    /// bot it came through), mentions: [ids] }`.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub extra: Option<serde_json::Value>,
    #[serde(default)]
    pub starred: bool,
    #[serde(default)]
    pub pinned: bool,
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

/// What stands for a name the service did not give: nothing, "A conversation", "someone", or the id's number.
pub fn is_placeholder(name: &str, id: &str) -> bool {
    let name = name.trim();
    name.is_empty() || name == "A conversation" || name == "someone" || name == id.split('@').next().unwrap_or(id)
}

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

/// What a service's connection tells the store.
#[derive(Debug)]
pub enum Heard {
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
    },
    Deleted {
        chat: String,
        id: String,
    },
    /// How far the person's own messages got.
    Receipt {
        chat: String,
        ids: Vec<String>,
        state: String,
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
    },
    /// At most this many of a chat's messages are unread, as the service counts them now (read in part on the phone;
    /// a count looked at again), and whether the person marked it unread. A count only goes down this way: a chat
    /// read in Demido alone (read receipts off) stays read. Only a chat Demido keeps is changed. `asked`: when a
    /// count looked at again was asked for; a chat whose newest message came within a minute of it is left for the
    /// next look (that message may not be in the count).
    UnreadAtMost {
        chat: String,
        unread: i64,
        marked: Option<bool>,
        asked: Option<i64>,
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
    /// A message deleted for the person only, here or on another of their devices.
    Gone4Me {
        chat: String,
        id: String,
    },
    /// A chat's messages cleared, or the chat deleted, by the person.
    Cleared {
        chat: String,
        delete: bool,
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

/// What the window asks of a running connection.
#[derive(Debug)]
pub enum Order {
    Send {
        chat: String,
        text: String,
        done: oneshot::Sender<Result<Line>>,
    },
    History {
        chat: String,
        done: oneshot::Sender<Result<Vec<Line>>>,
    },
    /// The person removes the account: sign out at the service where it can be done.
    SignOut {
        done: oneshot::Sender<()>,
    },
    /// Anything else the service's connection does, said in JSON (WhatsApp's helper: `linked/whatsapp.rs`).
    Ask {
        what: serde_json::Value,
        done: oneshot::Sender<Result<serde_json::Value>>,
    },
    /// Something for the connection that waits for no answer (a frame of the person's voice in a call).
    Tell {
        what: serde_json::Value,
    },
    /// A message's file from a byte on, as it comes (`{ chat, id, from }`): Telegram's, chunk by chunk, until the
    /// one who asked stops wanting it.
    Fetch {
        what: serde_json::Value,
        chunks: mpsc::Sender<Result<Vec<u8>>>,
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
    problems: HashMap<String, String>,
    steps: HashMap<String, Step>,
    orders: HashMap<String, mpsc::Sender<Order>>,
    /// Telegram sign-ins under way: the connection, waiting for a code or a password.
    telegram: HashMap<String, telegram::Pending>,
}

pub struct Linked {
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
}

const COLUMNS: &str = "id, service, name, handle, me, state, created_at, send_read";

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
                secret_ring: other.is_none(),
                me: other,
                calls_at,
                ..telegram::StandIn::default()
            }));
            me.whatsapp = whatsapp::Way::StandIn(Arc::new(whatsapp::StandIn { rich: true, ring: true, ..whatsapp::StandIn::default() }));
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

    fn row(&self, r: &rusqlite::Row<'_>) -> rusqlite::Result<(Account, String)> {
        let id: String = r.get(0)?;
        let running = self.lock();
        let me: String = r.get(4)?;
        Ok((
            Account {
                secret: self.vault.facts(&vault_name(&id)),
                running: running.tasks.get(&id).is_some_and(|t| !t.is_finished()),
                problem: running.problems.get(&id).cloned(),
                step: running.steps.get(&id).cloned(),
                service: r.get(1)?,
                name: r.get(2)?,
                handle: r.get(3)?,
                state: r.get(5)?,
                created_at: r.get(6)?,
                send_read: r.get::<_, i64>(7)? != 0,
                id,
            },
            me,
        ))
    }

    fn rows(&self) -> Result<Vec<(Account, String)>> {
        self.db.with(|c| c.prepare(&format!("SELECT {COLUMNS} FROM linked_accounts ORDER BY created_at, rowid"))?.query_map([], |r| self.row(r))?.collect())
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

    fn secret(&self, id: &str) -> Result<String> {
        self.vault.get(&vault_name(id))?.ok_or_else(|| Error::Invalid("This account's sign-in is gone. Link it again.".into()))
    }

    pub(crate) fn keep_secret(&self, id: &str, secret: &str) -> Result<()> {
        let vault = self.vault.clone();
        vault.put(&vault_name(id), secret).map(|_| ())
    }

    /// The folder a helper keeps an account's files in.
    pub(crate) fn folder(&self, id: &str) -> PathBuf {
        self.home.join("linked").join(id)
    }

    fn insert(&self, id: &str, service: &str, name: &str, handle: &str, me: &str, state: &str) -> Result<()> {
        self.db.with(|c| c.execute(&format!("INSERT INTO linked_accounts ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)"), rusqlite::params![id, service, name, handle, me, state, now_ms()]))?;
        Ok(())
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
        match new.service.as_str() {
            "discord" => {
                let token = new.token.as_deref().map(str::trim).unwrap_or_default().trim_matches('"').to_string();
                if token.is_empty() {
                    return Err(Error::Invalid("Give the account's token.".into()));
                }
                let (me, name, handle) = discord::Client::new(&self.discord_at, &token).me().await?;
                if self.rows()?.iter().any(|(a, m)| a.service == "discord" && *m == me) {
                    return Err(Error::Invalid(format!("{name} is linked already.")));
                }
                self.keep_secret(&id, &token)?;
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
        match went {
            telegram::Went::Done { me, name, handle, secret } => {
                self.keep_secret(id, &secret)?;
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
            if orders.send(Order::SignOut { done }).await.is_ok() {
                let _ = tokio::time::timeout(Duration::from_secs(10), wait).await;
            }
        }
        {
            let mut running = self.lock();
            if let Some(task) = running.tasks.remove(id) {
                task.abort();
            }
            running.orders.remove(id);
            running.steps.remove(id);
            running.problems.remove(id);
            running.telegram.remove(id);
        }
        let _ = self.vault.remove(&vault_name(id));
        let _ = std::fs::remove_dir_all(self.folder(id));
        self.db.with(|c| c.execute("DELETE FROM linked_accounts WHERE id = ?1", [id]))?;
        self.events.append("linked.removed", Some(id), json!({ "service": account.service }))?;
        Ok(account)
    }

    /// An account's chats: pinned first, then the newest.
    pub fn chats(&self, id: &str) -> Result<Vec<Chat>> {
        self.get(id)?;
        self.db.with(|c| {
            c.prepare(
                "SELECT account, id, name, kind, place, last_at, last_text, unread, pinned, archived, muted_until, about, members, marked, extra FROM linked_chats WHERE account = ?1
                 ORDER BY pinned DESC, last_at IS NULL, last_at DESC, place, name COLLATE NOCASE",
            )?
            .query_map([id], |r| {
                let members: Option<String> = r.get(12)?;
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
                    muted_until: r.get(10)?,
                    about: r.get(11)?,
                    members: members.and_then(|m| serde_json::from_str(&m).ok()),
                    marked: r.get::<_, i64>(13)? != 0,
                    extra: r.get::<_, Option<String>>(14)?.and_then(|m| serde_json::from_str(&m).ok()),
                })
            })?
            .collect()
        })
    }

    /// A chat's messages, the oldest first: the newest 200, or the 200 before a time.
    pub(crate) fn kept(&self, id: &str, chat: &str, before: Option<i64>) -> Result<Vec<Line>> {
        self.db.with(|c| {
            c.prepare(&format!("SELECT {LINE_COLUMNS} FROM (SELECT * FROM linked_messages WHERE account = ?1 AND chat = ?2 AND at < ?3 ORDER BY at DESC LIMIT 200) ORDER BY at"))?
                .query_map(rusqlite::params![id, chat, before.unwrap_or(i64::MAX)], line_row)?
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
        let (account, me) = self.with_me(id)?;
        // A secret chat has no history at Telegram: what came is all there is (G45).
        if fresh && !chat.starts_with("secret:") {
            let got = match account.service.as_str() {
                "discord" => discord::Client::new(&self.discord_at, &self.secret(id)?).history(chat, &me).await?,
                // A WhatsApp channel's posts are WhatsApp's to give, not the phone's (G38).
                "whatsapp" if chat.ends_with("@newsletter") => {
                    let answer = self.ask(id, json!({ "do": "channel_posts", "chat": chat }), Duration::from_secs(60)).await?;
                    answer["lines"].as_array().map(|l| l.iter().map(whatsapp::line_from).collect()).unwrap_or_default()
                }
                _ => self.order(id, |done| Order::History { chat: chat.into(), done }).await?,
            };
            for line in &got {
                self.keep_line(id, line)?;
            }
            // A channel's newest post names it in the list, as WhatsApp's own apps show it (not counted unread).
            if chat.ends_with("@newsletter")
                && let Some(newest) = got.iter().max_by_key(|l| l.at)
            {
                self.touch(id, chat, newest, false)?;
            }
        }
        self.kept(id, chat, None)
    }

    /// Sends a message as the person, as they wrote it in the window.
    pub async fn send(&self, id: &str, chat: &str, text: &str) -> Result<Line> {
        if chat.starts_with("secret:") {
            return self.secret_send(id, chat, more::Outgoing { text: text.into(), ..more::Outgoing::default() }).await;
        }
        let (account, me) = self.with_me(id)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::Invalid("Write something to send.".into()));
        }
        if text.chars().count() > longest(&account.service) {
            return Err(Error::Invalid(format!("A message there is {} characters at most.", longest(&account.service))));
        }
        let line = match account.service.as_str() {
            "discord" => discord::Client::new(&self.discord_at, &self.secret(id)?).send(chat, text, &me).await?,
            _ => self.order(id, |done| Order::Send { chat: chat.into(), text: text.into(), done }).await?,
        };
        self.keep_line(id, &line)?;
        self.touch(id, chat, &line, false)?;
        self.events.append("linked.sent", Some(id), json!({ "chat": chat, "characters": text.chars().count() }))?;
        Ok(line)
    }

    async fn order<T>(&self, id: &str, make: impl FnOnce(oneshot::Sender<Result<T>>) -> Order) -> Result<T> {
        self.order_within(id, Duration::from_secs(60), make).await
    }

    pub(crate) async fn order_within<T>(&self, id: &str, within: Duration, make: impl FnOnce(oneshot::Sender<Result<T>>) -> Order) -> Result<T> {
        let orders = self.lock().orders.get(id).cloned().ok_or_else(|| Error::Invalid("The account is not connected now.".into()))?;
        let (done, wait) = oneshot::channel();
        orders.send(make(done)).await.map_err(|_| Error::Invalid("The account is not connected now.".into()))?;
        tokio::time::timeout(within, wait).await.map_err(|_| Error::Net("The service did not answer in time.".into()))?.map_err(|_| Error::Net("The connection ended before it answered.".into()))?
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
                    "INSERT INTO linked_chats (account, id, name, kind, place, unread, pinned, archived, muted_until, about, members, marked, extra)
                     VALUES (?1, ?2, ?3, ?4, ?5, COALESCE(?6, 0), COALESCE(?9, 0), COALESCE(?10, 0), COALESCE(?11, 0), ?12, ?13, COALESCE(?15, 0), ?16)
                     ON CONFLICT (account, id) DO UPDATE SET
                        name = CASE WHEN ?7 THEN linked_chats.name WHEN ?8 AND NOT {old} THEN linked_chats.name ELSE excluded.name END,
                        kind = CASE WHEN ?14 THEN excluded.kind ELSE linked_chats.kind END,
                        place = COALESCE(excluded.place, linked_chats.place), unread = COALESCE(?6, linked_chats.unread),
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
                    !chat.kind.is_empty(),
                    chat.marked,
                    extra
                ],
            )
        })?;
        Ok(())
    }

    /// Who someone is, wherever they are named: their direct chat, and their messages in groups.
    fn keep_name(&self, id: &str, ids: &[String], name: &str, weak: bool) -> Result<()> {
        let (chats, lines) = (placeholder_sql("name", "id"), placeholder_sql("from_name", "from_id"));
        self.db.with(|c| {
            for who in ids {
                c.execute(&format!("UPDATE linked_chats SET name = ?3 WHERE account = ?1 AND id = ?2 AND kind = 'direct' AND (NOT ?4 OR {chats})"), rusqlite::params![id, who, name, weak])?;
                c.execute(&format!("UPDATE linked_messages SET from_name = ?3 WHERE account = ?1 AND from_id = ?2 AND mine = 0 AND (NOT ?4 OR {lines})"), rusqlite::params![id, who, name, weak])?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Sets every chat of an account as read in Demido: its own counts only, nothing at the service.
    pub fn all_read(&self, id: &str) -> Result<()> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE linked_chats SET unread = 0 WHERE account = ?1", [id]))?;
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
                "INSERT OR IGNORE INTO linked_messages (account, chat, id, from_id, from_name, mine, text, at, media, raw, quote, reactions, edited, deleted, forwarded, state, extra, pinned)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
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
                    line.pinned as i64
                ],
            )
        })? > 0;
        if !new {
            // What the service says now of what a message carries and holds is newer than what was kept (a
            // thumbnail, a poll's votes, a preview); what it does not say stays.
            self.db.with(|c| {
                c.execute(
                    "UPDATE linked_messages SET media = CASE WHEN deleted = 1 THEN media ELSE COALESCE(?4, media) END, raw = COALESCE(raw, ?5),
                        quote = COALESCE(quote, ?6), reactions = CASE WHEN reactions = '[]' THEN ?7 ELSE reactions END, state = COALESCE(?8, state),
                        extra = COALESCE(?9, extra)
                     WHERE account = ?1 AND chat = ?2 AND id = ?3",
                    rusqlite::params![id, line.chat, line.id, media, line.raw, quote, reactions, line.state, extra],
                )
            })?;
        }
        Ok(new)
    }

    /// A chat's newest message, and one more unread when it is someone else's.
    fn touch(&self, id: &str, chat: &str, line: &Line, count: bool) -> Result<()> {
        let short: String = preview(line).chars().take(160).collect();
        self.db.with(|c| {
            c.execute(
                "UPDATE linked_chats SET last_at = MAX(COALESCE(last_at, 0), ?3), last_text = CASE WHEN ?3 >= COALESCE(last_at, 0) THEN ?4 ELSE last_text END, unread = unread + ?5 WHERE account = ?1 AND id = ?2",
                rusqlite::params![id, chat, line.at, short, (count && !line.mine) as i64],
            )
        })?;
        Ok(())
    }

    /// What a connection heard.
    pub(crate) fn heard(&self, id: &str, heard: Heard) -> Result<()> {
        match heard {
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
            }
            Heard::Name { ids, name, weak } => {
                self.keep_name(id, &ids, &name, weak)?;
                self.events.tell("linked.chats", Some(id), json!({}));
            }
            Heard::Step(step) => self.set_step(id, Some(step)),
            Heard::Linked { me, name, handle } => {
                self.db.with(|c| c.execute("UPDATE linked_accounts SET name = ?2, handle = ?3, me = ?4, state = 'linked' WHERE id = ?1", rusqlite::params![id, name, handle, me]))?;
                self.set_step(id, None);
                self.events.append("linked.linked", Some(id), json!({}))?;
            }
            Heard::Keep(secret) => self.keep_secret(id, &secret)?,
            Heard::Reaction { chat, id: msg, from_id, from_name, mine, emoji } => {
                self.db.with(|c| {
                    let old: Option<String> = c.query_row("SELECT reactions FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, &msg], |r| r.get(0)).ok();
                    let Some(old) = old else { return Ok(0) };
                    let mut all: Vec<serde_json::Value> = serde_json::from_str(&old).unwrap_or_default();
                    all.retain(|r| !(r["from_id"] == from_id.as_str() || (mine && r["mine"] == true)));
                    if !emoji.is_empty() {
                        all.push(json!({ "from_id": from_id, "from_name": from_name, "mine": mine, "emoji": emoji }));
                    }
                    c.execute("UPDATE linked_messages SET reactions = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, serde_json::Value::from(all).to_string()])
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Edit { chat, id: msg, text } => {
                self.db.with(|c| c.execute("UPDATE linked_messages SET text = ?4, edited = 1 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, text]))?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Deleted { chat, id: msg } => {
                self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET text = '', media = NULL, raw = NULL, quote = NULL, deleted = 1 WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Receipt { chat, ids, state } => {
                // A receipt only moves a message on: read is past delivered, played past read.
                let rank = |s: &str| match s {
                    "sent" => 1,
                    "delivered" => 2,
                    "read" => 3,
                    "played" => 4,
                    _ => 0,
                };
                self.db.with(|c| {
                    for msg in &ids {
                        let old: Option<String> = c.query_row("SELECT state FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, msg], |r| r.get(0)).ok().flatten();
                        if rank(&state) > old.as_deref().map_or(0, rank) {
                            c.execute("UPDATE linked_messages SET state = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, state])?;
                        }
                    }
                    Ok(())
                })?;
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
                        "UPDATE linked_messages SET state = 'read' WHERE account = ?1 AND chat = ?2 AND mine = 1 AND CAST(id AS INTEGER) <= ?3 AND COALESCE(state, '') != 'read'",
                        rusqlite::params![id, chat, upto],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "receipt": "read" }));
            }
            Heard::Reactions { chat, id: msg, reactions } => {
                self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET reactions = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg, serde_json::Value::from(reactions).to_string()],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::DeletedAnywhere { ids } => {
                for msg in ids {
                    let chats: Vec<String> =
                        self.db.with(|c| c.prepare("SELECT chat FROM linked_messages WHERE account = ?1 AND id = ?2 AND chat NOT LIKE '-100%'")?.query_map([id, &msg], |r| r.get(0))?.collect())?;
                    for chat in chats {
                        self.heard(id, Heard::Deleted { chat, id: msg.clone() })?;
                    }
                }
            }
            Heard::Changed { chat, id: msg, media, extra } => {
                self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_messages SET media = CASE WHEN ?4 IS NULL THEN media WHEN media IS NULL THEN ?4 ELSE json_patch(media, ?4) END,
                            extra = CASE WHEN ?5 IS NULL THEN extra WHEN extra IS NULL THEN ?5 ELSE json_patch(extra, ?5) END WHERE account = ?1 AND chat = ?2 AND id = ?3",
                        rusqlite::params![id, chat, msg, media.map(|m| m.to_string()), extra.map(|e| e.to_string())],
                    )
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Pinned { chat, ids, pinned } => {
                self.db.with(|c| {
                    for msg in &ids {
                        c.execute("UPDATE linked_messages SET pinned = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, pinned as i64])?;
                    }
                    Ok(())
                })?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": ids.first() }));
            }
            Heard::Starred { chat, id: msg, starred } => {
                self.db.with(|c| c.execute("UPDATE linked_messages SET starred = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, starred as i64]))?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Faved(f) => self.keep_faved(id, &f)?,
            Heard::Gone4Me { chat, id: msg } => {
                self.db.with(|c| c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, &chat, &msg]))?;
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": msg }));
            }
            Heard::Cleared { chat, delete } => {
                self.db.with(|c| {
                    c.execute("DELETE FROM linked_messages WHERE account = ?1 AND chat = ?2", [id, &chat])?;
                    if delete {
                        c.execute("DELETE FROM linked_chats WHERE account = ?1 AND id = ?2", [id, &chat])?;
                    } else {
                        c.execute("UPDATE linked_chats SET last_text = '', unread = 0 WHERE account = ?1 AND id = ?2", [id, &chat])?;
                    }
                    Ok(())
                })?;
                self.events.tell("linked.chats", Some(id), json!({}));
                self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": "all" }));
            }
            Heard::PollVote { chat, poll, vote } => {
                // The newest vote of each voter is kept; counting them is the helper's (it has the keys).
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
                self.db.with(|c| c.execute("DELETE FROM linked_stories WHERE account = ?1 AND who = ?2 AND id = ?3", [id, &who, &story]))?;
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
            Heard::ReadElsewhere { chat } => {
                let changed = self.db.with(|c| c.execute("UPDATE linked_chats SET unread = 0, marked = 0 WHERE account = ?1 AND id = ?2 AND (unread != 0 OR marked != 0)", [id, &chat]))?;
                if changed > 0 {
                    self.events.tell("linked.chats", Some(id), json!({}));
                }
            }
            Heard::UnreadAtMost { chat, unread, marked, asked } => {
                let changed = self.db.with(|c| {
                    c.execute(
                        "UPDATE linked_chats SET unread = MIN(unread, ?3), marked = COALESCE(?4, marked) WHERE account = ?1 AND id = ?2 AND (unread > ?3 OR marked != COALESCE(?4, marked))
                         AND (?5 IS NULL OR COALESCE(last_at, 0) < ?5 - 60000)",
                        rusqlite::params![id, chat, unread.max(0), marked, asked],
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
                self.lock().problems.insert(id.into(), why.clone());
                self.events.append("linked.gone", Some(id), json!({ "why": why }))?;
            }
        }
        Ok(())
    }

    /// Starts every linked account's connection: when the server starts.
    pub fn start_all(self: &Arc<Self>) {
        for account in self.all().unwrap_or_default() {
            if account.state == "linked" {
                self.start(&account.id);
            }
        }
    }

    pub fn start(self: &Arc<Self>, id: &str) {
        self.start_with(id, None);
    }

    /// Starts an account's connection on a task of its own; one that breaks is made again, waiting longer each
    /// time, and one the service refuses is not.
    fn start_with(self: &Arc<Self>, id: &str, phone: Option<String>) {
        let me = self.clone();
        let id = id.to_string();
        let (orders, mut inbox) = mpsc::channel::<Order>(16);
        let task = tokio::spawn({
            let id = id.clone();
            async move {
                let mut wait = Duration::from_secs(5);
                loop {
                    let ended = me.run(&id, &mut inbox, phone.clone()).await;
                    // A sign-in in the locked vault: it waits for the vault to be unlocked, then goes on (U43).
                    if let Err(Error::Locked(why)) = &ended {
                        me.lock().problems.insert(id.clone(), why.clone());
                        let _ = me.events.append("linked.waiting", Some(&id), json!({ "for": "the vault" }));
                        me.vault.until_unlocked().await;
                        me.lock().problems.remove(&id);
                        wait = Duration::from_secs(5);
                        continue;
                    }
                    let (problem, again) = match ended {
                        Err(Error::Invalid(why)) => (why, false),
                        Err(e) => (e.to_string(), true),
                        Ok(()) => ("it stopped".to_string(), false),
                    };
                    me.lock().problems.insert(id.clone(), problem.clone());
                    let _ = me.events.append("linked.stopped", Some(&id), json!({ "problem": problem, "again": again }));
                    if !again || me.get(&id).is_err() {
                        return;
                    }
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(Duration::from_secs(300));
                }
            }
        });
        let mut running = self.lock();
        running.problems.remove(&id);
        running.orders.insert(id.clone(), orders);
        if let Some(old) = running.tasks.insert(id, task) {
            old.abort();
        }
    }

    /// Ends every connection: when the server stops.
    pub fn end(&self) {
        let mut running = self.lock();
        running.orders.clear();
        for (_, task) in running.tasks.drain() {
            task.abort();
        }
    }

    async fn run(self: &Arc<Self>, id: &str, inbox: &mut mpsc::Receiver<Order>, phone: Option<String>) -> Result<()> {
        let (account, me) = self.with_me(id)?;
        let (tx, mut rx) = mpsc::channel::<Heard>(256);
        let (to, from_window) = mpsc::channel::<Order>(16);
        // Each service's connection takes the window's orders as the others do (Discord's by REST: G36).
        let task = match account.service.as_str() {
            "discord" => tokio::spawn(discord::run(self.discord_gateway.clone(), self.discord_at.clone(), self.secret(id)?, me, tx, from_window)),
            "telegram" => tokio::spawn(self.telegram.clone().run(self.secret(id)?, me, tx, from_window)),
            "whatsapp" => tokio::spawn(self.whatsapp.clone().run(self.folder(id), phone, tx, from_window)),
            other => return Err(Error::Invalid(format!("unknown service {other}"))),
        };
        if let Some(why) = Self::pass_orders(self, id, inbox, to, &mut rx).await {
            task.abort();
            return Err(Error::Invalid(why));
        }
        task.await.map_err(|e| Error::Other(e.to_string()))?
    }

    /// Keeps what a connection hears, and passes the window's orders on to it, until it ends (`None`: look at how
    /// it ended) or the service ended the link (why).
    async fn pass_orders(me: &Arc<Self>, id: &str, inbox: &mut mpsc::Receiver<Order>, to: mpsc::Sender<Order>, rx: &mut mpsc::Receiver<Heard>) -> Option<String> {
        let this = me.as_ref();
        // Orders wait here, not in the connection's own queue: what the service says is always taken in, so the
        // connection never waits to tell something while Demido waits to give it an order (DECISIONS G32).
        let mut waiting: std::collections::VecDeque<Order> = std::collections::VecDeque::new();
        loop {
            tokio::select! {
                heard = rx.recv() => match heard {
                    Some(Heard::Gone(why)) => { let _ = this.heard(id, Heard::Gone(why.clone())); return Some(why); }
                    // A vote is counted beside the loop: counting asks the helper, whose orders pass through here.
                    Some(Heard::PollVote { chat, poll, vote }) => {
                        let _ = this.heard(id, Heard::PollVote { chat: chat.clone(), poll: poll.clone(), vote });
                        let (me, id) = (me.clone(), id.to_string());
                        tokio::spawn(async move { let _ = me.tally(&id, &chat, &poll).await; });
                    }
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
                    Some(h) => { let _ = this.heard(id, h); }
                    None => return None,
                },
                order = inbox.recv(), if waiting.len() < 4096 => match order {
                    Some(order) => waiting.push_back(order),
                    None => return Some("The account was removed.".into()),
                },
                permit = to.reserve(), if !waiting.is_empty() => match permit {
                    Ok(permit) => { if let Some(order) = waiting.pop_front() { permit.send(order); } }
                    Err(_) => return None,
                },
            }
        }
    }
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
const LINE_COLUMNS: &str = "chat, id, from_id, from_name, mine, text, at, media, file, quote, reactions, edited, deleted, forwarded, state, raw, extra, starred, pinned";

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
    })
}

pub mod act;
pub mod calls;
pub mod gifs;
pub mod members;
pub mod models;
pub mod more;
pub mod ogg;
pub mod secret;
pub mod secrets;
pub mod social;
pub mod stream;
pub mod tg;
pub mod tgcalls;
pub mod threads;

#[cfg(test)]
mod tests;
