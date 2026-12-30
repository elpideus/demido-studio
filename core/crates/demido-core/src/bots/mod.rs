//! Bots for Telegram and Discord: the person talks to Demido from the chat app (DECISIONS G4, G12 to G16;
//! research note 32).
//!
//! A bot is the services' own allowed way for a program, and it is its own account: nothing of the person's
//! account is touched. The person makes the bot (@BotFather on Telegram, the Developer Portal on Discord) and
//! gives Demido its token, which is kept in the vault (`bot.<id>`). Then:
//!
//! - **Only the owner gives it orders.** Demido shows a code; the person sends it to the bot (`/start <code>` on
//!   Telegram, the code in a direct message on Discord), and that account alone is answered from then on. Anyone
//!   else is told the bot answers only its owner, and nothing they write reaches a model (G6).
//! - **What the owner writes goes into a session of its own**, as typed words would, with a short note of where
//!   it came from and what is missing there (G5); the answer goes back as plain text, cut into the service's
//!   lengths, at a human pace (one message a second in a chat).
//! - **A use of a tool that needs a yes is asked there too**: the bot sends what would happen and why, and the
//!   owner's next "yes" or "no" answers it.
//! - **Every message the bot got and sent is kept** (`bot_messages`), for the chat screens.
//!
//! Each service is a thin client of Demido's own over its documented calls (`telegram`, `discord`), so that a
//! test can stand a service in on this computer.

pub mod discord;
pub mod telegram;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::chat::Chat;
use crate::connection::{Link, Standing, keep_connected};
use crate::db::Db;
use crate::events::EventLog;
use crate::linked::orders::service_name;
use crate::vault::Vault;
use crate::{Error, Result, now_ms};

/// A bot, as the window sees it. Never its token.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Bot {
    pub id: String,
    /// `telegram` or `discord`.
    pub service: String,
    /// Its name at the service (`@heron_watch_bot`).
    pub name: String,
    /// The code the owner sends it to pair, until they have.
    pub code: Option<String>,
    /// The owner's account at the service, once paired, and their name there.
    pub owner: Option<String>,
    pub owner_name: Option<String>,
    /// The session the owner's messages go into.
    pub session_id: Option<String>,
    pub token: Option<crate::vault::KeyFacts>,
    /// Whether Demido keeps it connected now: connected, or trying to be.
    pub running: bool,
    /// Why it is not connected, when it is not.
    pub problem: Option<String>,
    /// How its connection stands. None for a bot that was not started.
    pub connection: Option<Standing>,
    pub created_at: i64,
}

/// One message the bot got or sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = BotSaid)]
pub struct Said {
    pub bot: String,
    pub chat: String,
    /// `in` or `out`.
    pub way: String,
    /// Who wrote it, at the service.
    pub from: String,
    pub text: String,
    /// What came: `answered` (the owner's, given to a model), `ignored` (someone else's) or `paired`. What went:
    /// `sent`, `failed` (it did not go) or `unknown` (the connection broke, and it may have arrived).
    pub state: String,
    pub at: i64,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct NewBot {
    /// `telegram` or `discord`.
    pub service: String,
    /// The token the service gave for the bot. Kept in the vault, never given back.
    pub token: String,
}

/// A message that came to a bot, as either client gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    /// Its number at the service, growing with each (Discord's id; 0 where updates are numbered instead).
    pub number: i64,
    pub chat: String,
    pub from: String,
    pub from_name: String,
    pub text: String,
    /// Whether it brings something else than words: a picture, a voice message, a file.
    pub carries: bool,
    /// A direct, one-to-one conversation with the bot.
    pub private: bool,
}

/// What a connection that must not wait for the answers passes on (Discord's).
#[derive(Debug)]
pub enum Came {
    Message(Incoming),
    /// The bot signed in anew: what was written to it in between is not told, and is asked for.
    Behind,
}

/// How far back the owner's messages are looked for that came while the bot was away: as long as Telegram keeps them.
const AWAY: i64 = 24 * 60 * 60 * 1000;
/// How often someone who is not the owner is told so: what they write must not keep the bot from its owner.
const TOLD: i64 = 60 * 60 * 1000;

/// Telegram may number its updates anew once none came for a week (its Bot API's own words of `update_id`).
const NUMBERED_ANEW: i64 = 5 * 24 * 60 * 60 * 1000;

/// The longest message each service takes.
fn longest(service: &str) -> usize {
    if service == "discord" { 2_000 } else { 4_096 }
}

/// What a model is told with each message that comes through a bot (G5).
pub fn where_from(service: &str) -> String {
    let name = service_name(service);
    format!(
        "(Demido's note: this came through {name}, from the bot's owner, who alone may give it orders. The answer goes back there as plain text, at most {} characters a message; there is no task list, no card to ask them on and no files there: a use that needs their yes is asked there in words, and anything else that needs the window, say so.)\n\n",
        longest(service)
    )
}

/// Text cut into pieces a service takes, at a line or a space where it can.
pub fn pieces(text: &str, most: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while rest.chars().count() > most {
        let cut = rest.char_indices().nth(most).map_or(rest.len(), |(i, _)| i);
        let head = &rest[..cut];
        let at = head.rfind('\n').or_else(|| head.rfind(' ')).filter(|i| *i > most / 2).unwrap_or(cut);
        out.push(rest[..at].trim_end().to_string());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

fn vault_name(id: &str) -> String {
    format!("bot.{id}")
}

/// What runs each bot, and what it last said about itself.
#[derive(Default)]
struct Running {
    tasks: HashMap<String, tokio::task::JoinHandle<()>>,
    links: HashMap<String, Arc<Link>>,
}

/// The task that answers what came, ended with the bot's own.
struct Answering(tokio::task::JoinHandle<()>);

impl Drop for Answering {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct Bots {
    db: Arc<Db>,
    vault: Arc<Vault>,
    events: Arc<EventLog>,
    chat: Arc<Chat>,
    running: Mutex<Running>,
    /// Where each service is: a test points them at stand-ins.
    pub(crate) telegram_at: String,
    pub(crate) discord_at: String,
    pub(crate) discord_gateway: Option<String>,
    /// The pause after each message sent: one a second, as Telegram asks. A test makes it short.
    pub(crate) pace: Duration,
    turns: Mutex<Turns>,
}

/// How far each bot's session is with its owner's chat, by the session.
#[derive(Default)]
struct Turns {
    /// The question that was sent there and is not answered: who takes it out answers in the chat.
    asked: HashMap<String, String>,
    /// The sessions whose question was answered in Demido's window, until what followed was sent.
    elsewhere: std::collections::HashSet<String>,
    /// The last answer sent there, by its message: sent once.
    sent: HashMap<String, String>,
}

/// Where a bot's words go.
#[derive(Clone)]
struct To {
    bot: String,
    service: String,
    name: String,
    chat: String,
}

impl Bots {
    pub fn new(db: Arc<Db>, vault: Arc<Vault>, events: Arc<EventLog>, chat: Arc<Chat>) -> Self {
        #[allow(unused_mut)]
        let mut me = Self {
            db,
            vault,
            events,
            chat,
            running: Mutex::default(),
            telegram_at: telegram::API.into(),
            discord_at: discord::API.into(),
            discord_gateway: None,
            pace: Duration::from_millis(1_000),
            turns: Mutex::default(),
        };
        // Discord as a stand-in, for a development build: the same one the linked accounts have (`Linked::new`).
        #[cfg(debug_assertions)]
        if let Ok(at) = std::env::var("DEMIDO_DEV_DISCORD") {
            me.discord_at = format!("{at}/api");
            me.discord_gateway = Some(format!("{}/gateway", at.replacen("http", "ws", 1)));
        }
        me
    }

    fn turns(&self) -> std::sync::MutexGuard<'_, Turns> {
        self.turns.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A bot as the database has it.
    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Bot> {
        Ok(Bot {
            id: r.get(0)?,
            service: r.get(1)?,
            name: r.get(2)?,
            code: r.get(3)?,
            owner: r.get(4)?,
            owner_name: r.get(5)?,
            session_id: r.get(6)?,
            created_at: r.get(7)?,
            token: None,
            running: false,
            problem: None,
            connection: None,
        })
    }

    /// The bots, with how each one's connection stands: looked up after the database is let go of, as who holds `running`
    /// may be waiting for the database.
    pub fn all(&self) -> Result<Vec<Bot>> {
        let mut bots: Vec<Bot> =
            self.db.with(|c| c.prepare("SELECT id, service, name, code, owner, owner_name, session_id, created_at FROM bots ORDER BY created_at, rowid")?.query_map([], Self::row)?.collect())?;
        for bot in &mut bots {
            bot.token = self.vault.facts(&vault_name(&bot.id));
            let running = self.lock();
            bot.running = running.tasks.get(&bot.id).is_some_and(|t| !t.is_finished());
            bot.connection = running.links.get(&bot.id).map(|l| l.standing());
            bot.problem = bot.connection.as_ref().and_then(|c| c.why.clone());
        }
        Ok(bots)
    }

    pub fn get(&self, id: &str) -> Result<Bot> {
        self.all()?.into_iter().find(|b| b.id == id).ok_or_else(|| Error::NotFound(format!("There is no bot \"{id}\" in Demido.")))
    }

    async fn token(&self, id: &str) -> Result<String> {
        self.vault.read(&vault_name(id)).await?.ok_or_else(|| Error::Invalid("This bot's token is gone. Add the bot again.".into()))
    }

    /// Adds a bot, once its service has said the token is a bot's, and starts it.
    pub async fn add(self: &Arc<Self>, new: NewBot) -> Result<Bot> {
        let token = new.token.trim().to_string();
        if token.is_empty() {
            return Err(Error::Invalid("Give the bot's token.".into()));
        }
        let name = match new.service.as_str() {
            "telegram" => telegram::Client::new(&self.telegram_at, &token).me().await?,
            "discord" => discord::Client::new(&self.discord_at, &token).me().await?,
            other => return Err(Error::Invalid(format!("There are bots for telegram and discord, not \"{other}\"."))),
        };
        let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        // A code nobody can guess, short enough to type: six digits and letters.
        let code = uuid::Uuid::new_v4().simple().to_string()[..6].to_uppercase();
        self.vault.keep(&vault_name(&id), &token).await?;
        self.db.with(|c| c.execute("INSERT INTO bots (id, service, name, code, created_at) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![id, new.service, name, code, now_ms()]))?;
        self.events.append("bot.added", Some(&id), json!({ "service": new.service, "name": name }))?;
        self.start(&id);
        self.get(&id)
    }

    /// Stops a bot and forgets it: its token, and what it kept of its chats. Its session stays.
    pub async fn remove(&self, id: &str) -> Result<Bot> {
        let bot = self.get(id)?;
        {
            let mut running = self.lock();
            running.links.remove(id);
            if let Some(task) = running.tasks.remove(id) {
                task.abort();
            }
        }
        if let Err(e) = self.vault.forget(&vault_name(id)).await {
            tracing::warn!("the token of a bot that was removed is still in the vault: {e}");
        }
        self.db.with(|c| c.execute("DELETE FROM bots WHERE id = ?1", [id]))?;
        self.events.append("bot.removed", Some(id), json!({ "service": bot.service }))?;
        Ok(bot)
    }

    /// What a bot got and sent, the newest last.
    pub fn said(&self, id: &str) -> Result<Vec<Said>> {
        self.db.with(|c| {
            c.prepare("SELECT bot, chat, way, from_who, text, state, at FROM bot_messages WHERE bot = ?1 ORDER BY at, rowid")?
                .query_map([id], |r| Ok(Said { bot: r.get(0)?, chat: r.get(1)?, way: r.get(2)?, from: r.get(3)?, text: r.get(4)?, state: r.get(5)?, at: r.get(6)? }))?
                .collect()
        })
    }

    fn note(&self, bot: &str, chat: &str, way: &str, from: &str, text: &str, state: &str) {
        let _ = self.db.with(|c| {
            c.execute("INSERT INTO bot_messages (bot, chat, way, from_who, text, state, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", rusqlite::params![bot, chat, way, from, text, state, now_ms()])
        });
        self.events.tell("bot.message", Some(bot), json!({ "way": way, "state": state }));
    }

    /// Starts every bot: when the server starts.
    pub fn start_all(self: &Arc<Self>) {
        for bot in self.all().unwrap_or_default() {
            self.start(&bot.id);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Running> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts a bot's connection to its service, on a task of its own, which keeps it connected (`connection`).
    pub fn start(self: &Arc<Self>, id: &str) {
        let me = self.clone();
        let id = id.to_string();
        let service = self.get(&id).map_or("The service", |b| service_name(&b.service));
        let link = Arc::new(Link::said_as(self.events.clone(), "bot", service, &id));
        let task = tokio::spawn({
            let (id, link) = (id.clone(), link.clone());
            async move {
                // Kept from one connection to the next: where Discord's Gateway goes on, and what came and is not
                // answered yet, which waits its turn whatever becomes of the connection.
                let session = discord::Kept::default();
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Came>();
                let answering = Answering(tokio::spawn(me.clone().answer_in_turn(id.clone(), rx)));
                keep_connected(&link, &me.vault, || me.run(&id, &link, session.clone(), tx.clone())).await;
                drop(answering);
            }
        });
        let mut running = self.lock();
        running.links.insert(id.clone(), link);
        if let Some(old) = running.tasks.insert(id, task) {
            old.abort();
        }
    }

    /// Connects a bot again now, when the person says so: one that waits for its next try, or one its service refused.
    pub fn connect(self: &Arc<Self>, id: &str) -> Result<Bot> {
        self.get(id)?;
        let link = {
            let running = self.lock();
            running.links.get(id).filter(|_| running.tasks.get(id).is_some_and(|t| !t.is_finished())).cloned()
        };
        match link {
            Some(link) => link.try_now(),
            None => self.start(id),
        }
        self.get(id)
    }

    /// Ends every bot: when the server stops.
    pub fn end(&self) {
        for (_, task) in self.lock().tasks.drain() {
            task.abort();
        }
    }

    /// One connection of a bot to its service, until it ends: why is its error.
    async fn run(self: &Arc<Self>, id: &str, link: &Link, session: discord::Kept, came: tokio::sync::mpsc::UnboundedSender<Came>) -> Result<()> {
        let bot = self.get(id)?;
        let token = self.token(id).await?;
        match bot.service.as_str() {
            "telegram" => {
                let client = telegram::Client::new(&self.telegram_at, &token);
                client.me().await?;
                link.connected();
                loop {
                    // From the first one not taken yet, whichever connection took the last: Telegram gives a message
                    // again until a later one is asked for, and it must not be answered twice.
                    let incoming = client.updates(self.taken(id)? + 1).await?;
                    link.connected();
                    for (update, message) in incoming {
                        self.take(id, update)?;
                        if let Some(message) = message {
                            self.heard(id, &message).await;
                        }
                    }
                }
            }
            "discord" => {
                let gateway = match &self.discord_gateway {
                    Some(at) => at.clone(),
                    None => discord::Client::new(&self.discord_at, &token).gateway().await?,
                };
                discord::listen(gateway, token, session, || link.connected(), came).await
            }
            other => Err(Error::Invalid(format!("unknown service {other}"))),
        }
    }

    /// The last of Telegram's updates a bot took. None after some quiet days: Telegram then numbers its updates
    /// anew, perhaps from lower down, and has long forgotten the ones taken.
    fn taken(&self, id: &str) -> Result<i64> {
        let (taken, at): (i64, i64) = self.db.with(|c| c.query_row("SELECT taken, taken_at FROM bots WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))))?;
        Ok(if now_ms() - at > NUMBERED_ANEW { 0 } else { taken })
    }

    /// Takes an update, before it is answered: if Demido stops halfway, the owner's words are not given to a model a
    /// second time.
    fn take(&self, id: &str, update: i64) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE bots SET taken = ?2, taken_at = ?3 WHERE id = ?1", rusqlite::params![id, update, now_ms()]))?;
        Ok(())
    }

    /// Answers what came by a connection that must not wait for the answers (Discord's), one at a time.
    async fn answer_in_turn(self: Arc<Self>, id: String, mut came: tokio::sync::mpsc::UnboundedReceiver<Came>) {
        while let Some(came) = came.recv().await {
            let messages = match came {
                Came::Message(message) => vec![message],
                Came::Behind => self.missed(&id).await,
            };
            for message in &messages {
                self.heard_once(&id, message).await;
            }
        }
    }

    /// A message with a number of its own: the owner's is taken before it is answered, and answered once, whether it was
    /// told or found again after the bot was away.
    async fn heard_once(self: &Arc<Self>, id: &str, m: &Incoming) {
        let owners = |me: &Self| me.get(id).is_ok_and(|b| b.owner.as_deref() == Some(m.from.as_str()));
        let before = owners(self);
        if !before {
            self.heard(id, m).await;
            // The code that paired it is taken too: what follows is looked for from there.
            if !owners(self) {
                return;
            }
        }
        let new = self.db.with(|c| c.execute("UPDATE bots SET taken = ?2, taken_at = ?3 WHERE id = ?1 AND taken < ?2", rusqlite::params![id, m.number, now_ms()]));
        match new {
            Ok(n) if n > 0 && before => self.heard(id, m).await,
            Ok(_) => {}
            Err(e) => tracing::warn!("a message to a bot could not be taken, and is looked for again when it connects anew: {e}"),
        }
    }

    /// What the owner wrote to a Discord bot since the last message it took, the oldest first.
    async fn missed(&self, id: &str) -> Vec<Incoming> {
        let from = self.db.with(|c| {
            c.query_row(
                "SELECT taken, owner, (SELECT chat FROM bot_messages WHERE bot = bots.id AND way = 'in' AND state IN ('answered', 'paired') ORDER BY at DESC, rowid DESC LIMIT 1) FROM bots WHERE id = ?1",
                [id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)),
            )
        });
        // Nothing taken yet: there is nothing to go on from.
        let Ok((taken @ 1.., Some(owner), Some(chat))) = from else { return Vec::new() };
        let after = taken.max(discord::number_at(now_ms() - AWAY));
        let mut pause = Duration::from_secs(5);
        for _ in 0..5 {
            let found = match self.token(id).await {
                Ok(token) => discord::Client::new(&self.discord_at, &token).since(&chat, after).await,
                Err(e) => Err(e),
            };
            match found {
                Ok(all) => return all.into_iter().filter(|m| m.from == owner).collect(),
                Err(Error::TooFast { wait, .. }) => tokio::time::sleep(wait).await,
                Err(e) => {
                    tracing::warn!("what was written to a bot while it was away could not be asked for: {e}");
                    tokio::time::sleep(pause).await;
                    pause *= 2;
                }
            }
        }
        Vec::new()
    }

    /// Whether this was the last thing said in a chat, lately.
    fn told(&self, id: &str, chat: &str, text: &str) -> bool {
        let last = self.db.with(|c| {
            c.query_row(
                "SELECT text = ?3 AND at > ?4 FROM bot_messages WHERE bot = ?1 AND chat = ?2 AND way = 'out' ORDER BY at DESC, rowid DESC LIMIT 1",
                rusqlite::params![id, chat, text, now_ms() - TOLD],
                |r| r.get(0),
            )
        });
        last.unwrap_or(false)
    }

    /// Sends one message of a bot's, and keeps what became of it. What certainly did not arrive (no network, too fast)
    /// is tried again for a while; what may have arrived is not, unless its service can tell that it is the same.
    async fn send(&self, id: &str, service: &str, name: &str, chat: &str, text: &str) {
        let nonce = uuid::Uuid::new_v4().simple().to_string()[..24].to_string();
        let mut pause = self.pace.max(Duration::from_millis(1));
        let mut left = 10u32;
        let state = loop {
            let token = match self.token(id).await {
                Ok(token) => token,
                Err(_) => break "failed",
            };
            let went = match service {
                "discord" => discord::Client::new(&self.discord_at, &token).send(chat, text, &nonce).await,
                _ => telegram::Client::new(&self.telegram_at, &token).send(chat, text).await,
            };
            match went {
                Ok(()) => break "sent",
                Err(Error::Unsure(_)) => break "unknown",
                Err(Error::TooFast { wait, .. }) if left > 0 => {
                    left -= 1;
                    tokio::time::sleep(wait).await;
                }
                Err(Error::Net(_)) if left > 0 => {
                    left -= 1;
                    tokio::time::sleep(pause).await;
                    pause = (pause * 2).min(Duration::from_secs(60));
                }
                Err(e) => {
                    tracing::warn!("a message of the bot {id} was not sent: {e}");
                    break "failed";
                }
            }
        };
        self.note(id, chat, "out", name, text, state);
    }

    /// One message that came to a bot: pairing, someone else's, a yes or a no, or the owner's words for a model.
    async fn heard(self: &Arc<Self>, id: &str, m: &Incoming) {
        let Ok(bot) = self.get(id) else { return };
        let words = m.text.trim();
        let to = To { bot: id.to_string(), service: bot.service.clone(), name: bot.name.clone(), chat: m.chat.clone() };
        let say = |text: String| self.tell(&to, text);
        // Pairing: the code Demido showed, from a direct conversation, while nobody owns the bot.
        if bot.owner.is_none() {
            let given = words.trim_start_matches("/start").trim().to_uppercase();
            if m.private && bot.code.as_deref().is_some_and(|code| given == code) {
                let session = match self.chat.start(Some(&format!("{} bot", service_name(&bot.service))), None).await {
                    Ok(s) => s,
                    Err(e) => {
                        say(format!("Demido could not start a session: {e}")).await;
                        return;
                    }
                };
                let _ = self.db.with(|c| c.execute("UPDATE bots SET owner = ?2, owner_name = ?3, code = NULL, session_id = ?4 WHERE id = ?1", rusqlite::params![id, m.from, m.from_name, session.id]));
                self.note(id, &m.chat, "in", &m.from_name, "(the pairing code)", "paired");
                let _ = self.events.append("bot.paired", Some(id), json!({ "owner_name": m.from_name }));
                say("Paired. This bot answers you, and only you, from Demido now.".into()).await;
            } else {
                self.note(id, &m.chat, "in", &m.from_name, words, "ignored");
                let not_paired = "This bot is not paired yet. Send it the code Demido shows for it.";
                if m.private && !self.told(id, &m.chat, not_paired) {
                    say(not_paired.into()).await;
                }
            }
            return;
        }
        // Someone else: what they write never reaches a model (G6).
        if bot.owner.as_deref() != Some(m.from.as_str()) {
            self.note(id, &m.chat, "in", &m.from_name, words, "ignored");
            let not_yours = "This bot answers only its owner.";
            if m.private && !self.told(id, &m.chat, not_yours) {
                say(not_yours.into()).await;
            }
            return;
        }
        // In a group, the others would read the answers, and what the owner writes there is for them (G16).
        if !m.private {
            self.note(id, &m.chat, "in", &m.from_name, words, "ignored");
            return;
        }
        if words.is_empty() {
            self.note(id, &m.chat, "in", &m.from_name, "(not words)", "ignored");
            say("This bot reads only words, so what you sent did not reach Demido.".into()).await;
            return;
        }
        let Some(session) = bot.session_id.clone() else { return };
        // A use of a tool waiting for a yes: the owner's yes or no answers it.
        if let Some(request) = self.chat.waiting_for(&session) {
            let said = match words.to_lowercase().trim_end_matches(['.', '!']) {
                "yes" | "y" | "ok" | "go" => Some(crate::permissions::Said::Once),
                "no" | "n" | "stop" => Some(crate::permissions::Said::No),
                _ => None,
            };
            self.note(id, &m.chat, "in", &m.from_name, words, "answered");
            match said {
                Some(said) => {
                    self.turns().asked.remove(&session);
                    let _ = self.chat.answer_request(&session, &request.id, said);
                }
                None => {
                    say(format!("Demido is waiting for your yes or no first: {}\n\nReply yes or no.", request.in_words())).await;
                    return;
                }
            }
            self.follow(&to, &session).await;
            return;
        }
        // A yes or a no that comes after the window's: it is of that question, and not something new for the model.
        if matches!(words.to_lowercase().trim_end_matches(['.', '!']), "yes" | "y" | "ok" | "go" | "no" | "n" | "stop") && self.turns().elsewhere.contains(&session) {
            self.note(id, &m.chat, "in", &m.from_name, words, "answered");
            say("That was answered in Demido already.".into()).await;
            return;
        }
        self.note(id, &m.chat, "in", &m.from_name, words, "answered");
        let beside = if m.carries { "\n\n(Demido's note: a picture or a file came with this, and did not come through. Say so if it matters.)" } else { "" };
        if let Err(e) = self.chat.say(&session, &format!("{}{words}{beside}", where_from(&bot.service))) {
            say(format!("Demido could not take that: {e}")).await;
            return;
        }
        self.follow(&to, &session).await;
    }

    /// Says something in a bot's chat, in as many messages as it takes.
    async fn tell(&self, to: &To, text: String) {
        for piece in pieces(&text, longest(&to.service)) {
            self.send(&to.bot, &to.service, &to.name, &to.chat, &piece).await;
            // A human pace: one message a second in a chat (Telegram's own advice).
            tokio::time::sleep(self.pace).await;
        }
    }

    /// Waits for the session's answer, however long it takes, and sends it; or, when a use of a tool waits for a yes, asks
    /// for it there.
    async fn follow(self: &Arc<Self>, to: &To, session: &str) {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if let Some(request) = self.chat.waiting_for(session) {
                self.turns().asked.insert(session.to_string(), request.id.clone());
                self.tell(to, format!("Demido asks first: {}\n\nReply yes or no.", request.in_words())).await;
                tokio::spawn(self.clone().until_answered(to.clone(), session.to_string(), request.id));
                return;
            }
            if self.chat.answering(session) {
                continue;
            }
            let Ok(messages) = self.chat.sessions().messages(session) else { return };
            if let Some(last) = messages.iter().rev().find(|m| m.role == "assistant")
                && self.turns().sent.insert(session.to_string(), last.id.clone()).as_ref() != Some(&last.id)
            {
                self.tell(to, said_of(&last.state, &last.content, last.problem.as_deref())).await;
            }
            return;
        }
    }

    /// After a question was sent: answered in Demido's window, and not in the chat, what follows is still sent there.
    fn until_answered(self: Arc<Self>, to: To, session: String, request: String) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async move {
            while self.chat.waiting_for(&session).is_some_and(|r| r.id == request) {
                tokio::time::sleep(Duration::from_millis(250)).await;
                // The bot was removed, or Demido stops.
                if self.lock().tasks.get(&to.bot).is_none_or(|t| t.is_finished()) {
                    return;
                }
            }
            {
                let mut turns = self.turns();
                // Answered in the chat: who heard it there goes on.
                if turns.asked.get(&session) != Some(&request) {
                    return;
                }
                turns.asked.remove(&session);
                turns.elsewhere.insert(session.clone());
            }
            self.follow(&to, &session).await;
            self.turns().elsewhere.remove(&session);
        })
    }
}

/// What a bot says of an answer: its words, and where it did not come to its end, why. The owner reads it far from Demido's
/// window, where that is said otherwise.
fn said_of(state: &str, words: &str, problem: Option<&str>) -> String {
    let words = words.trim_end();
    let why = match (state, problem) {
        ("failed", Some(why)) => format!("Demido could not {}: {}", if words.is_empty() { "answer" } else { "finish this answer" }, why.trim()),
        ("failed", None) => format!("Demido could not {}.", if words.is_empty() { "answer" } else { "finish this answer" }),
        ("stopped", _) => "This answer was stopped in Demido.".to_string(),
        _ if words.is_empty() => "Demido had nothing to say to that.".to_string(),
        _ => return words.to_string(),
    };
    if words.is_empty() { why } else { format!("{words}\n\n{why}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_answer_is_cut_where_a_line_or_a_word_ends() {
        let text = format!("{}\n{}", "word ".repeat(30).trim(), "next ".repeat(30).trim());
        let cut = pieces(&text, 100);
        assert!(cut.iter().all(|p| p.chars().count() <= 100), "{cut:?}");
        assert_eq!(cut.join(" ").split_whitespace().count(), 60, "nothing lost: {cut:?}");
        assert!(cut.iter().all(|p| !p.starts_with(' ') && !p.ends_with(' ')));
        assert_eq!(pieces("short", 100), ["short"]);
        assert!(pieces("   ", 100).is_empty());
        assert!(where_from("telegram").contains("Telegram") && where_from("telegram").contains("4096 characters"));
    }

    #[test]
    fn an_answer_that_did_not_come_to_its_end_says_why() {
        assert_eq!(said_of("done", "Fish and frogs.\n", None), "Fish and frogs.");
        assert_eq!(said_of("failed", "", Some("The model could not be started.")), "Demido could not answer: The model could not be started.");
        assert_eq!(said_of("failed", "Fish and", Some("The connection broke.")), "Fish and\n\nDemido could not finish this answer: The connection broke.");
        assert_eq!(said_of("stopped", "Fish", None), "Fish\n\nThis answer was stopped in Demido.");
        assert_eq!(said_of("done", " ", None), "Demido had nothing to say to that.");
    }
}
