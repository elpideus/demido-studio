//! Models on servers of the person's own: LM Studio, Ollama, llama.cpp's server, vLLM, or another that takes OpenAI's
//! way of asking. On this computer, on another at home, or anywhere else.
//!
//! Such a model is named `own/<server>/<model>` in a session. It is chosen like a provider's and asked by the same chat,
//! and it costs nothing: no price, no limit, no count.
//!
//! - **Only the person adds a server.** Nothing a model writes or reads can add one, or have Demido open an address this
//!   way: what a model may open is `web::guard`'s to say.
//! - **Where it runs is decided by the address that is really used**, not by what it is called (`looking::Net`). A server
//!   that counts as on this computer or at home is asked through a client that connects nowhere else: a name that leads
//!   to the internet one day is not followed there, and the person is told.
//! - **What a server does not say is said to be unknown.** The person can say it: how much a model holds, whether it
//!   takes pictures, whether it thinks.
//! - **A key is for its own server.** It is kept in the vault, taken out of whatever the server says, and sent in the
//!   clear over the internet only when the person said yes to that.

mod asking;
mod looking;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use super::{Def, Plainer, RemoteModel, key_name};
use crate::db::Db;
use crate::events::EventLog;
use crate::vault::{KeyFacts, Vault};
use crate::{Error, Result, now_ms};
use looking::{Net, Seen};

/// What the name of a model on such a server begins with, and the provider it is said to be at.
pub const OWN: &str = "own";

/// Not among `ALL`: it has no accounts, no prices and no place where one gets a key.
pub(super) static DEF: Def = Def { id: OWN, name: "Your own server", program: false, base: "", keys_at: "", note: "" };

/// The server a model is on, and the model's name there, which may hold a `/` itself. `None` for any other model.
pub fn parts(model: &str) -> Option<(&str, &str)> {
    let (server, name) = model.strip_prefix("own/")?.split_once('/')?;
    (!server.is_empty() && !name.is_empty()).then_some((server, name))
}

/// Where a model runs, as far as what is sent to it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum RunsAt {
    /// On this computer.
    Here,
    /// On another computer of the person's own network.
    Home,
    /// Anywhere else: what is sent to it leaves their home.
    #[default]
    Elsewhere,
}

impl RunsAt {
    /// On this computer or at home.
    pub fn is_near(self) -> bool {
        self != RunsAt::Elsewhere
    }

    fn as_str(self) -> &'static str {
        match self {
            RunsAt::Here => "here",
            RunsAt::Home => "home",
            RunsAt::Elsewhere => "elsewhere",
        }
    }
}

/// Which program a server is, as it shows itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OwnKind {
    Ollama,
    LmStudio,
    LlamaCpp,
    Vllm,
    /// Another that takes OpenAI's way of asking.
    #[default]
    Other,
}

impl OwnKind {
    pub fn name(self) -> &'static str {
        match self {
            OwnKind::Ollama => "Ollama",
            OwnKind::LmStudio => "LM Studio",
            OwnKind::LlamaCpp => "llama.cpp",
            OwnKind::Vllm => "vLLM",
            OwnKind::Other => "Model server",
        }
    }

    /// How a word of an enum is kept in the database: as the API writes it.
    fn as_str(self) -> &'static str {
        match self {
            OwnKind::Ollama => "ollama",
            OwnKind::LmStudio => "lm-studio",
            OwnKind::LlamaCpp => "llama-cpp",
            OwnKind::Vllm => "vllm",
            OwnKind::Other => "other",
        }
    }
}

/// What became of the last look at a server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OwnState {
    /// Not looked at since Demido started.
    #[default]
    Unknown,
    Ready,
    /// Nothing answers at its address.
    Silent,
    /// It wants a key, or another one.
    Refused,
    /// Something answers at its address, and it is no model server.
    Strange,
    /// It was on this computer or at home, and its name leads to the internet now: nothing is sent to it.
    Moved,
}

/// A server of the person's own.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct OwnServer {
    /// Demido's name for it, which does not change: its models are named `own/<id>/<model>`.
    pub id: String,
    /// The person's name for it.
    pub name: String,
    /// Where it is asked, `/v1` included.
    pub address: String,
    pub kind: OwnKind,
    /// The program's name, for a person.
    pub kind_name: String,
    pub place: RunsAt,
    /// Its key, when it has one. Never its value.
    pub key: Option<KeyFacts>,
    /// What is sent to it goes over the internet in the clear (`http`).
    pub unencrypted: bool,
    pub state: OwnState,
    /// Why it is not ready, for a person.
    pub problem: Option<String>,
    pub models: Vec<OwnModel>,
    /// When it last answered, in milliseconds since 1970.
    pub looked_at: Option<i64>,
    pub created_at: i64,
}

/// A model on a server of the person's own.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct OwnModel {
    /// Its name at the server.
    pub name: String,
    /// What is known of it, with what the person said. `unknown` says what nobody did.
    pub facts: RemoteModel,
    /// What the person said of it, which goes before what the server says.
    pub said: OwnSaid,
    /// The most it could be given room for, in tokens. What the server gives it is `facts.context_length`.
    pub most_context: Option<u64>,
}

/// What the person says of a model where its server says nothing, or something else.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct OwnSaid {
    /// How many tokens the server gives a conversation.
    pub context_length: Option<u64>,
    /// Whether it takes pictures.
    pub images: Option<bool>,
    /// Whether it thinks before it answers.
    pub thinks: Option<bool>,
}

/// A server to add.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewOwnServer {
    /// None: the name of its program.
    #[serde(default)]
    pub name: Option<String>,
    /// As the person has it: with or without `http://`, `/v1` or a `/` at its end.
    pub address: String,
    #[serde(default)]
    pub key: Option<String>,
    /// The person said yes to a key sent over the internet in the clear.
    #[serde(default)]
    pub unencrypted_ok: bool,
}

/// What to change of a server. What is not named stays.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[serde(default)]
pub struct OwnServerChange {
    pub name: Option<String>,
    pub address: Option<String>,
    /// Another key. Empty: it needs none any more.
    pub key: Option<String>,
    /// The person said yes to a key sent over the internet in the clear.
    pub unencrypted_ok: bool,
}

/// What to change of one model of a server.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct OwnModelChange {
    /// Its name at the server.
    pub model: String,
    /// Whether sessions may use it.
    #[serde(default)]
    pub chosen: Option<bool>,
    /// What the person says of it, in place of all they said before.
    #[serde(default)]
    pub said: Option<OwnSaid>,
}

/// Where an address leads, before anything is asked there.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct OwnAddress {
    /// The address as Demido reads it.
    pub address: String,
    pub place: RunsAt,
    /// What is sent there goes over the internet in the clear (`http`).
    pub unencrypted: bool,
}

/// A server as it is written down.
#[derive(Clone, Debug)]
struct Row {
    id: String,
    name: String,
    address: String,
    kind: OwnKind,
    place: RunsAt,
    /// The person said yes to its key going over the internet in the clear.
    unencrypted_ok: bool,
    looked_at: Option<i64>,
    created_at: i64,
}

impl Row {
    fn unencrypted(&self) -> bool {
        in_the_clear(&self.address, self.place)
    }

    /// Whether nothing was found out or changed since it was read: another address or key is looked at as it is saved.
    fn is_still(&self, was: &Row) -> bool {
        self.address == was.address && self.looked_at == was.looked_at
    }
}

/// A model as it is written down.
struct Kept {
    seen: Seen,
    said: OwnSaid,
    chosen: bool,
    /// It was in the server's last list. One that is not is kept, with what the person said: a server may list only what
    /// is loaded.
    there: bool,
}

/// The last look at a server.
#[derive(Clone, Default)]
struct Look {
    state: OwnState,
    problem: Option<String>,
    at: Option<Instant>,
}

/// With this many models or fewer, a server's models are all offered in sessions by themselves. Of more, the person picks.
const CHOSEN_BY_THEMSELVES: usize = 40;
/// A list older than this is asked for again, behind, when somebody looks at it.
const LIST_IS_NEW_FOR: Duration = Duration::from_secs(60);
/// The longest name a server may have.
const NAME_AT_MOST: usize = 40;
/// How much a model is taken to hold where nobody says: what Ollama gives a model on a small card, and LM Studio by
/// default. Too little costs a shorter memory; too much, and the server cuts off the beginning without a word.
pub(crate) const HOLDS_AT_LEAST: u64 = 4096;

fn in_the_clear(address: &str, place: RunsAt) -> bool {
    !place.is_near() && address.starts_with("http://")
}

/// The person's own servers.
pub struct Own {
    db: Arc<Db>,
    vault: Arc<Vault>,
    events: Arc<EventLog>,
    net: Net,
    /// Held while an address and its key are written, or read, or what was found there is: a new key never goes to the
    /// old address, and what the old address said late is not taken for the new one's.
    settled: tokio::sync::RwLock<()>,
    looks: Mutex<HashMap<String, Look>>,
    /// The servers being looked at behind.
    looking: Mutex<HashSet<String>>,
    /// Models whose server did not take a part of a question: asked without it from then on.
    plain: Mutex<HashMap<String, Plainer>>,
    waits: asking::Waits,
}

impl Own {
    pub(super) fn new(db: Arc<Db>, vault: Arc<Vault>, events: Arc<EventLog>) -> Self {
        Self {
            db,
            vault,
            events,
            net: Net::new(),
            settled: tokio::sync::RwLock::default(),
            looks: Mutex::default(),
            looking: Mutex::default(),
            plain: Mutex::default(),
            waits: asking::Waits::default(),
        }
    }

    // ───────── what is kept ─────────

    fn rows(&self) -> Result<Vec<Row>> {
        self.db.with(|c| {
            c.prepare("SELECT id, name, address, kind, place, unencrypted_ok, looked_at, created_at FROM own_servers ORDER BY created_at, rowid")?
                .query_map([], |r| {
                    let word = |at: usize| r.get::<_, String>(at).map(serde_json::Value::String);
                    Ok(Row {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        address: r.get(2)?,
                        kind: serde_json::from_value(word(3)?).unwrap_or_default(),
                        place: serde_json::from_value(word(4)?).unwrap_or_default(),
                        unencrypted_ok: r.get(5)?,
                        looked_at: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })?
                .collect()
        })
    }

    fn row(&self, id: &str) -> Result<Row> {
        self.rows()?.into_iter().find(|r| r.id == id).ok_or_else(|| Error::NotFound(format!("You have no server \"{id}\" in Demido.")))
    }

    /// The models of a server, by name; also those it does not list now.
    fn kept(&self, server: &str) -> Result<Vec<Kept>> {
        let rows: Vec<(String, String, bool, bool)> = self.db.with(|c| {
            c.prepare("SELECT seen, said, chosen, there FROM own_models WHERE server = ?1 ORDER BY name")?.query_map([server], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
        })?;
        Ok(rows
            .into_iter()
            .filter_map(|(seen, said, chosen, there)| Some(Kept { seen: serde_json::from_str(&seen).ok()?, said: serde_json::from_str(&said).unwrap_or_default(), chosen, there }))
            .collect())
    }

    fn look_of(&self, id: &str) -> Look {
        self.looks.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned().unwrap_or_default()
    }

    fn view_of(&self, row: &Row) -> Result<OwnServer> {
        let look = self.look_of(&row.id);
        Ok(OwnServer {
            id: row.id.clone(),
            name: row.name.clone(),
            address: row.address.clone(),
            kind: row.kind,
            kind_name: row.kind.name().into(),
            place: row.place,
            key: self.vault.facts(&key_name(OWN, &row.id)),
            unencrypted: row.unencrypted(),
            state: look.state,
            problem: look.problem,
            models: self.kept(&row.id)?.iter().filter(|m| m.there).map(|m| OwnModel { name: m.seen.name.clone(), facts: facts_of(row, m), said: m.said.clone(), most_context: m.seen.most }).collect(),
            looked_at: row.looked_at,
            created_at: row.created_at,
        })
    }

    /// The servers as they were last seen, the oldest first.
    pub fn list(&self) -> Result<Vec<OwnServer>> {
        self.rows()?.iter().map(|row| self.view_of(row)).collect()
    }

    /// Looks again, behind, at every server not looked at for a minute. What changed is told as news.
    pub fn look_behind(self: &Arc<Self>) {
        for row in self.rows().unwrap_or_default() {
            if self.look_of(&row.id).at.is_none_or(|at| at.elapsed() >= LIST_IS_NEW_FOR) {
                self.look_later(&row.id);
            }
        }
    }

    /// Looks at one server behind, unless that is being done.
    fn look_later(self: &Arc<Self>, id: &str) {
        if !self.looking.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string()) {
            return;
        }
        let (me, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            // One removed meanwhile is no trouble.
            if let Err(e) = me.look(&id).await {
                tracing::debug!("The server {id} could not be looked at: {e}");
            }
            me.looking.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        });
    }

    /// The models sessions may use: those offered, on every server.
    pub fn chosen(&self) -> Result<Vec<RemoteModel>> {
        let mut all = Vec::new();
        for row in self.rows()? {
            all.extend(self.kept(&row.id)?.iter().filter(|m| m.there && m.chosen).map(|m| facts_of(&row, m)));
        }
        Ok(all)
    }

    /// One model that sessions may use, by the name a session uses.
    pub fn chosen_one(&self, model: &str) -> Result<Option<RemoteModel>> {
        let Some((server, name)) = parts(model) else { return Ok(None) };
        let Some(row) = self.rows()?.into_iter().find(|r| r.id == server) else { return Ok(None) };
        Ok(self.kept(server)?.iter().find(|m| m.seen.name == name && m.there && m.chosen).map(|m| facts_of(&row, m)))
    }

    /// Whether a model runs on such a server, on this computer or at home: what is sent to it stays there.
    pub fn is_near(&self, model: &str) -> bool {
        self.chosen_one(model).ok().flatten().is_some_and(|m| m.place.is_near())
    }

    /// Whether a model of such a server may be asked, as far as that can be said at once.
    pub(super) fn ready(&self, model: &str) -> Result<RemoteModel> {
        let (server, name) = parts(model).ok_or_else(|| Error::NotFound(format!("\"{model}\" is not a model on a server of yours.")))?;
        let Some(row) = self.rows()?.into_iter().find(|r| r.id == server) else {
            return Err(Error::Invalid("The server this model is on is not in Demido any more. Choose another model, or add the server again on the Providers screen.".into()));
        };
        if let Some(facts) = self.chosen_one(model)? {
            return Ok(facts);
        }
        Err(Error::Invalid(if self.kept(server)?.iter().any(|m| m.seen.name == name && m.there) {
            format!("{name} on \"{}\" is turned off in Demido. Turn it on on the Providers screen, or choose another model.", row.name)
        } else {
            let how = if row.kind == OwnKind::LmStudio { " LM Studio lists only what is loaded when \"Just-in-Time model loading\" is off." } else { "" };
            format!("\"{}\" had no model called {name} when Demido last looked. Look again on the Providers screen, or choose another model.{how}", row.name)
        }))
    }

    /// Whether a server is asked with a key.
    pub fn has_a_key(&self, id: &str) -> bool {
        self.vault.facts(&key_name(OWN, id)).is_some()
    }

    /// A server's key, read where that may take a moment.
    async fn key(&self, id: &str) -> Result<Option<String>> {
        if !self.has_a_key(id) {
            return Ok(None);
        }
        self.vault.read(&key_name(OWN, id)).await
    }

    /// A server with the key that belongs to it.
    async fn with_key(&self, id: &str) -> Result<(Row, Option<String>)> {
        let _settled = self.settled.read().await;
        Ok((self.row(id)?, self.key(id).await?))
    }

    // ───────── what the person does ─────────

    /// Where an address leads. Nothing is asked there: only its name is looked up.
    pub async fn where_is(&self, address: &str) -> Result<OwnAddress> {
        let (url, place) = self.net.read(address).await?;
        let address = looking::written(&url);
        Ok(OwnAddress { unencrypted: in_the_clear(&address, place), address, place })
    }

    /// Adds a server: it must answer, and with a list of models. Its models are offered in sessions from then on.
    pub async fn add(self: &Arc<Self>, new: NewOwnServer) -> Result<OwnServer> {
        let key = new.key.as_deref().map(str::trim).filter(|k| !k.is_empty());
        let (url, place) = self.net.read(&new.address).await?;
        may_send(&looking::written(&url), place, key, new.unencrypted_ok)?;
        let found = self.net.find(place, &looking::bases(&url), key, &[]).await.map_err(|miss| miss.told(&looking::written(&url), place, OwnKind::Other, key.is_some()))?;
        let rows = self.rows()?;
        if let Some(there) = rows.iter().find(|r| r.address == found.address) {
            return Err(Error::Invalid(format!("\"{}\" is at {} already.", there.name, there.address)));
        }
        let name = match new.name.as_deref().filter(|n| !n.trim().is_empty()) {
            Some(name) => name_for(&rows, name, None)?,
            None => {
                let host = url.host_str().unwrap_or_default();
                let plain = match (found.kind, place) {
                    (OwnKind::Other, _) => host.to_string(),
                    (kind, RunsAt::Here) => kind.name().to_string(),
                    (kind, _) => format!("{} on {host}", kind.name()),
                };
                let plain: String = plain.chars().take(NAME_AT_MOST - 4).collect();
                (1..).map(|n| if n == 1 { plain.clone() } else { format!("{plain} {n}") }).find(|n| name_for(&rows, n, None).is_ok()).expect("there is always a number not taken")
            }
        };
        let row = Row { id: self.id_for(&name)?, name, address: found.address.clone(), kind: found.kind, place, unencrypted_ok: new.unencrypted_ok, looked_at: Some(now_ms()), created_at: now_ms() };
        if let Some(key) = key {
            self.keep_key(&row.id, key).await?;
        }
        let written = self.db.with(|c| {
            c.execute(
                "INSERT INTO own_servers (id, name, address, kind, place, unencrypted_ok, looked_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![row.id, row.name, row.address, row.kind.as_str(), row.place.as_str(), row.unencrypted_ok, row.looked_at, row.created_at],
            )
        });
        if let Err(e) = written {
            let _ = self.forget_key(&row.id).await;
            return Err(e);
        }
        self.keep_seen(&row.id, &found.models)?;
        self.note(&row.id, OwnState::Ready, None);
        self.events.append("provider.own.added", Some(&row.id), json!({ "name": row.name, "address": row.address, "kind": row.kind, "place": row.place, "models": found.models.len() }))?;
        self.view_of(&row)
    }

    /// Changes a server's name, address or key. With another address or key it must answer again.
    pub async fn change(self: &Arc<Self>, id: &str, change: OwnServerChange) -> Result<OwnServer> {
        let mut row = self.row(id)?;
        if let Some(name) = &change.name {
            row.name = name_for(&self.rows()?, name, Some(id))?;
        }
        let new_key = change.key.as_deref().map(str::trim);
        let mut found = None;
        if change.address.is_some() || new_key.is_some() {
            let key = match new_key {
                Some("") => None,
                Some(key) => Some(key.to_string()),
                None => self.key(id).await?,
            };
            let (url, place) = self.net.read(change.address.as_deref().unwrap_or(&row.address)).await?;
            row.unencrypted_ok |= change.unencrypted_ok;
            may_send(&looking::written(&url), place, key.as_deref(), row.unencrypted_ok)?;
            let had: Vec<Seen> = self.kept(id)?.into_iter().map(|m| m.seen).collect();
            let now = self.net.find(place, &looking::bases(&url), key.as_deref(), &had).await.map_err(|miss| miss.told(&looking::written(&url), place, row.kind, key.is_some()))?;
            if let Some(there) = self.rows()?.iter().find(|r| r.id != id && r.address == now.address) {
                return Err(Error::Invalid(format!("\"{}\" is at {} already.", there.name, there.address)));
            }
            (row.address, row.kind, row.place, row.looked_at) = (now.address.clone(), now.kind, place, Some(now_ms()));
            found = Some(now);
        }
        let _settled = if found.is_some() { Some(self.settled.write().await) } else { None };
        match new_key {
            Some("") => self.forget_key(id).await?,
            Some(key) => self.keep_key(id, key).await?,
            None => {}
        }
        self.db.with(|c| {
            c.execute(
                "UPDATE own_servers SET name = ?2, address = ?3, kind = ?4, place = ?5, unencrypted_ok = ?6, looked_at = ?7 WHERE id = ?1",
                rusqlite::params![row.id, row.name, row.address, row.kind.as_str(), row.place.as_str(), row.unencrypted_ok, row.looked_at],
            )
        })?;
        if let Some(found) = found {
            self.keep_seen(id, &found.models)?;
            self.note(id, OwnState::Ready, None);
        }
        self.events.append(
            "provider.own.changed",
            Some(id),
            json!({ "name": row.name, "address": row.address, "kind": row.kind, "place": row.place, "key": new_key.map(|k| if k.is_empty() { "removed" } else { "changed" }) }),
        )?;
        self.view_of(&row)
    }

    /// Lets a server go, with its key and what was known of its models. Nothing at the server changes. Sessions that used
    /// it keep what was said, and need another model.
    pub async fn remove(self: &Arc<Self>, id: &str) -> Result<OwnServer> {
        let row = self.row(id)?;
        let gone = self.view_of(&row)?;
        self.forget_key(id).await?;
        self.db.with(|c| {
            c.execute("DELETE FROM own_models WHERE server = ?1", [id])?;
            c.execute("DELETE FROM own_servers WHERE id = ?1", [id])
        })?;
        self.looks.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        let of_it = format!("{OWN}/{id}/");
        self.plain.lock().unwrap_or_else(|e| e.into_inner()).retain(|model, _| !model.starts_with(&of_it));
        self.events.append("provider.own.removed", Some(id), json!({ "name": row.name, "address": row.address }))?;
        Ok(gone)
    }

    /// Offers one of a server's models in sessions or not, and takes down what the person says of it.
    pub fn change_model(&self, id: &str, change: OwnModelChange) -> Result<OwnServer> {
        let row = self.row(id)?;
        let Some(mut kept) = self.kept(id)?.into_iter().find(|m| m.seen.name == change.model && m.there) else {
            return Err(Error::NotFound(format!("\"{}\" had no model called {} when Demido last looked.", row.name, change.model)));
        };
        if let Some(said) = change.said {
            if let Some(context) = said.context_length {
                if context < 1024 {
                    return Err(Error::Invalid("A model with room for fewer than 1,024 tokens cannot hold a conversation with Demido.".into()));
                }
                if let Some(most) = kept.seen.most.filter(|most| context > *most) {
                    return Err(Error::Invalid(format!("{} says this model holds at most {most} tokens.", row.name)));
                }
            }
            kept.said = said;
        }
        kept.chosen = change.chosen.unwrap_or(kept.chosen);
        self.db.with(|c| {
            c.execute(
                "UPDATE own_models SET chosen = ?3, said = ?4 WHERE server = ?1 AND name = ?2",
                rusqlite::params![id, change.model, kept.chosen, serde_json::to_string(&kept.said).unwrap_or_default()],
            )
        })?;
        // What it was asked without may have been for what was thought of it before.
        self.plain.lock().unwrap_or_else(|e| e.into_inner()).remove(&format!("{OWN}/{id}/{}", change.model));
        self.events.append("provider.own.model", Some(id), json!({ "model": change.model, "chosen": kept.chosen, "said": kept.said }))?;
        self.view_of(&row)
    }

    /// Asks a server for its models again, and keeps what it says. What went wrong is in what this gives, not an error.
    pub async fn look(self: &Arc<Self>, id: &str) -> Result<OwnServer> {
        let row = self.row(id)?;
        let before = self.view_of(&row)?;
        let looked = self.look_at(&row).await;
        let _settled = self.settled.write().await;
        // Removed while it was looked at; or changed, and looked at as it is now: this is of what it was before.
        let now = self.row(id)?;
        if !now.is_still(&row) {
            return self.view_of(&now);
        }
        let (state, problem) = match looked.and_then(|(found, place)| self.keep_found(id, &found, place).map_err(unknown)) {
            Ok(()) => (OwnState::Ready, None),
            Err(miss) => miss,
        };
        self.note(id, state, problem);
        let row = self.row(id)?;
        let after = self.view_of(&row)?;
        if (OwnServer { looked_at: before.looked_at, ..after.clone() }) != before {
            self.events.tell("provider.own.looked", Some(id), json!({ "state": after.state, "models": after.models.len() }));
        }
        Ok(after)
    }

    /// What a server says of itself, and where it is now.
    async fn look_at(&self, row: &Row) -> std::result::Result<(looking::Found, RunsAt), (OwnState, Option<String>)> {
        let (_, place) = self.net.read(&row.address).await.map_err(unknown)?;
        // From home out into the world: the person is asked first, by saving its address again.
        if row.place.is_near() && !place.is_near() {
            return Err((OwnState::Moved, Some(looking::moved(&row.address))));
        }
        let (now, key) = self.with_key(&row.id).await.map_err(|e| (OwnState::Refused, Some(e.to_string())))?;
        // Changed meanwhile: its key is not for this address, and nothing said here is kept.
        if now.address != row.address {
            return Err((OwnState::Moved, None));
        }
        // Its place may have changed since its key was given.
        may_send(&row.address, place, key.as_deref(), row.unencrypted_ok).map_err(|e| (OwnState::Moved, Some(e.to_string())))?;
        let had: Vec<Seen> = self.kept(&row.id).map_err(unknown)?.into_iter().map(|m| m.seen).collect();
        let found = self.net.find(place, std::slice::from_ref(&row.address), key.as_deref(), &had).await.map_err(|miss| {
            let state = miss.state();
            (state, Some(miss.told(&row.address, place, row.kind, key.is_some()).to_string()))
        })?;
        Ok((found, place))
    }

    fn keep_found(&self, id: &str, found: &looking::Found, place: RunsAt) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE own_servers SET kind = ?2, place = ?3, looked_at = ?4 WHERE id = ?1", rusqlite::params![id, found.kind.as_str(), place.as_str(), now_ms()]))?;
        self.keep_seen(id, &found.models)
    }

    /// Writes down what a server's models are now. A new one is offered in sessions by itself, unless there are too many
    /// to do that; one the person turned off stays off.
    fn keep_seen(&self, server: &str, models: &[Seen]) -> Result<()> {
        let offered = models.len() <= CHOSEN_BY_THEMSELVES;
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("UPDATE own_models SET there = 0 WHERE server = ?1", [server])?;
            for seen in models {
                tx.execute(
                    "INSERT INTO own_models (server, name, seen, said, chosen, there) SELECT ?1, ?2, ?3, '{}', ?4, 1 WHERE EXISTS (SELECT 1 FROM own_servers WHERE id = ?1)
                     ON CONFLICT (server, name) DO UPDATE SET seen = ?3, there = 1",
                    rusqlite::params![server, seen.name, serde_json::to_string(seen).unwrap_or_default(), offered],
                )?;
            }
            tx.commit()
        })
    }

    /// Writes down one thing that was learned of a model as it was asked.
    fn learn(&self, model: &str, learned: impl FnOnce(&mut Seen)) {
        let Some((server, name)) = parts(model) else { return };
        let Some(mut kept) = self.kept(server).ok().and_then(|all| all.into_iter().find(|m| m.seen.name == name)) else { return };
        let before = kept.seen.clone();
        learned(&mut kept.seen);
        if kept.seen == before {
            return;
        }
        let seen = serde_json::to_string(&kept.seen).unwrap_or_default();
        if let Err(e) = self.db.with(|c| c.execute("UPDATE own_models SET seen = ?3 WHERE server = ?1 AND name = ?2", [server, name, &seen])) {
            tracing::warn!("What was learned of {model} could not be written down: {e}");
        }
        self.events.tell("provider.own.looked", Some(server), json!({ "state": self.look_of(server).state }));
    }

    fn note(&self, id: &str, state: OwnState, problem: Option<String>) {
        self.looks.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), Look { state, problem, at: Some(Instant::now()) });
    }

    /// Writes down how a server stood when it was asked, and tells it. Of one that has another address by now, that says
    /// nothing.
    fn note_asked(&self, row: &Row, state: OwnState, problem: Option<String>) {
        if self.row(&row.id).is_ok_and(|now| now.address == row.address) {
            self.note(&row.id, state, problem);
            self.events.tell("provider.own.looked", Some(&row.id), json!({ "state": state }));
        }
    }

    async fn keep_key(&self, id: &str, key: &str) -> Result<()> {
        self.vault.keep(&key_name(OWN, id), key).await.map(|_| ())
    }

    async fn forget_key(&self, id: &str) -> Result<()> {
        self.vault.forget(&key_name(OWN, id)).await
    }

    /// A name for a server that can stand in a model's name and on the command line: `lm-studio`, `lm-studio-2`. Never one
    /// that something still names from a server that was removed (a session, a character, a setting): what was meant for
    /// that one would go to another.
    fn id_for(&self, name: &str) -> Result<String> {
        let plain: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let plain = plain.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
        let plain = if plain.is_empty() { "server".to_string() } else { plain };
        let named: Vec<String> = self.db.with(|c| {
            c.prepare(
                "SELECT model FROM sessions WHERE model LIKE 'own/%' UNION SELECT agent_model FROM sessions WHERE agent_model LIKE 'own/%'
                 UNION SELECT model FROM characters WHERE model LIKE 'own/%' UNION SELECT value FROM settings WHERE value LIKE '%own/%'",
            )?
            .query_map([], |r| r.get(0))?
            .collect()
        })?;
        let taken: HashSet<String> = self.rows()?.into_iter().map(|r| r.id).collect();
        let free = |id: &String| !taken.contains(id) && !named.iter().any(|n| n.contains(&format!("{OWN}/{id}/")));
        Ok((1..).map(|n| if n == 1 { plain.clone() } else { format!("{plain}-{n}") }).find(free).expect("there is always a number not taken"))
    }
}

/// A look that could not be made.
fn unknown(e: Error) -> (OwnState, Option<String>) {
    (OwnState::Silent, Some(e.to_string()))
}

/// Whether a key may go to an address, and is one Demido can keep.
fn may_send(address: &str, place: RunsAt, key: Option<&str>, unencrypted_ok: bool) -> Result<()> {
    let Some(key) = key else { return Ok(()) };
    if key.chars().count() < 8 {
        return Err(Error::Invalid(
            "This key is shorter than 8 characters, which is too short for Demido to keep safe: it could not be told from an ordinary word and taken out of a text. Give the server a longer one. If the server asks for no key, leave it empty."
                .into(),
        ));
    }
    if in_the_clear(address, place) && !unencrypted_ok {
        return Err(Error::Invalid(format!(
            "{address} is on the internet and is not encrypted: anyone on the way could read the key, and everything you say. Use its https address. If there is none, you can still say that the key may be sent this way."
        )));
    }
    Ok(())
}

/// The person's name for a server, checked: one line, not too long, and not another server's (`not`: the one renamed).
fn name_for(rows: &[Row], given: &str, not: Option<&str>) -> Result<String> {
    let name = given.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Error::Invalid("A server needs a name.".into()));
    }
    if name.chars().count() > NAME_AT_MOST {
        return Err(Error::Invalid(format!("A server's name is at most {NAME_AT_MOST} characters.")));
    }
    if rows.iter().any(|r| Some(r.id.as_str()) != not && r.name.to_lowercase() == name.to_lowercase()) {
        return Err(Error::Invalid(format!("You have a server called \"{name}\" already: give this one another name.")));
    }
    Ok(name)
}

/// What is known of a model: what the person said, and else what its server says.
fn facts_of(row: &Row, m: &Kept) -> RemoteModel {
    let (seen, said) = (&m.seen, &m.said);
    let context = said.context_length.or(seen.context);
    let images = said.images.or(seen.images);
    let thinking = match said.thinks {
        Some(false) => Some(Vec::new()),
        Some(true) => Some(seen.thinking.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| vec!["on".into()])),
        None => seen.thinking.clone(),
    };
    let unknown = [("context", context.is_none()), ("images", images.is_none()), ("thinking", thinking.is_none())];
    RemoteModel {
        id: format!("{OWN}/{}/{}", row.id, seen.name),
        provider: OWN.into(),
        name: seen.title.clone(),
        context_length: context,
        price_from: OWN.into(),
        free: true,
        always_thinks: seen.always_thinks && said.thinks != Some(false),
        thinking: thinking.unwrap_or_default(),
        takes: if images == Some(true) { vec!["images".into()] } else { Vec::new() },
        chosen: m.chosen,
        note: seen.sent_on_to.as_ref().map(|host| format!("\"{}\" sends what this model is asked on to {host}: it does not stay with you.", row.name)),
        place: if seen.sent_on_to.is_some() { RunsAt::Elsewhere } else { row.place },
        server: Some(row.name.clone()),
        unknown: unknown.iter().filter(|(_, not_known)| *not_known).map(|(what, _)| what.to_string()).collect(),
        ..RemoteModel::default()
    }
}
