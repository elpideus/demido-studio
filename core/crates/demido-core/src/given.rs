//! The models on this computer, given to other programs (DECISIONS C22): an editor, a script, an app of the person's.
//!
//! They ask as they would ask OpenAI or Anthropic, at `/v1/…` of Demido's own address (`api/given.rs`), and the runtime
//! answers. Here is what decides who may, and what is written down of it.
//!
//! - **Off until the person turns it on** (`models.give`), and for this computer alone until they say otherwise
//!   (`models.giveBeyond`): from another device it goes over Demido's HTTPS, as everything does (F14 to F18).
//! - **A key for each program**, made by the person, shown once, kept as its SHA-256 and taken back at any time. Demido's
//!   own key is not one: a program that may ask a model may do nothing else here.
//! - **Only models on this computer.** The person's accounts at providers are never given.
//! - **A log of who asked for what and when**, without a word of what was asked or answered.

use std::sync::{Arc, OnceLock};

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::db::Db;
use crate::events::EventLog;
use crate::settings::Settings;
use crate::{Error, Result, now_ms};

/// How a key begins, so that one is recognised where it was left lying (as `sk-` is).
const BEGINS: &str = "dmk_";
const LONGEST_NAME: usize = 60;
const MOST_KEYS: usize = 100;
/// The log keeps this many lines, and none older than this.
const MOST_LINES: i64 = 5_000;
const KEPT_FOR: i64 = 30 * 24 * 3600 * 1000;
/// A key's last use is written down this often at most.
const USED_EVERY: i64 = 60_000;
/// Refused again and again by one that asks without a key it has: a line a minute.
const REFUSED_EVERY: i64 = 60_000;

/// A key of another program. The key itself is not kept.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct GivenKey {
    pub id: String,
    pub name: String,
    /// Its first characters, to know it by.
    pub start: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    /// How often it asked in the last thirty days, as far as the log goes.
    pub asked: u64,
}

/// A key just made: `secret` is shown this once.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct NewGivenKey {
    pub key: GivenKey,
    pub secret: String,
}

/// One thing a program asked for. Never its words.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct GivenLine {
    pub id: i64,
    pub at: i64,
    /// The key it came with, by its name then. Empty: none, or one that is not known.
    pub key_id: Option<String>,
    pub key_name: String,
    /// What the program calls itself.
    pub program: String,
    /// Empty: this computer. Else the address it asked from.
    pub source: String,
    pub model: String,
    /// `chat`, `text`, `embeddings`, `responses`, `messages`, `count`, or `models` for one that was refused the list.
    pub what: String,
    /// `going`, `done`, `stopped` (the program left before the end), `failed` or `refused`.
    pub state: String,
    pub why: Option<String>,
    /// Tokens read and written, as the runtime counted them.
    pub read: Option<u64>,
    pub written: Option<u64>,
    pub took_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct GivenLog {
    /// The newest first.
    pub lines: Vec<GivenLine>,
    /// There are older ones: ask again with `before` as the last one's id.
    pub more: bool,
}

/// How giving models to other programs stands.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct GivenState {
    pub on: bool,
    pub beyond: bool,
    pub loads: bool,
    pub origins: String,
    /// Where a program on this computer asks (`http://127.0.0.1:7341/v1`).
    pub address: Option<String>,
    /// Where one on another device does, when Demido is reached beyond this computer.
    pub remote_address: Option<String>,
    pub keys: Vec<GivenKey>,
    /// How many are being answered now.
    pub going: u64,
}

/// Who asks: how it reached Demido, and what it says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asker {
    /// Not from this computer.
    pub beyond: bool,
    pub source: String,
    pub program: String,
    /// The web page it asks from, when a browser says so.
    pub origin: Option<String>,
}

/// Why one is not answered, for a program: the status, a short code, and words.
#[derive(Clone, Debug, PartialEq)]
pub struct No {
    pub status: u16,
    pub code: &'static str,
    pub words: String,
}

fn no(status: u16, code: &'static str, words: impl Into<String>) -> No {
    No { status, code, words: words.into() }
}

/// Why one was refused, for the person who reads the log: short, and without what the program is told to do about it.
fn briefly(refused: &No, asker: &Asker) -> String {
    match refused.code {
        "turned_off" => "this is turned off".into(),
        "only_this_computer" => "it is not on this computer".into(),
        "page_not_allowed" => format!("the web page {} may not", asker.origin.as_deref().unwrap_or_default()),
        "no_key" => "it gave no key".into(),
        "wrong_key" => "its key is not known, or was taken back".into(),
        "model_not_found" => "there is no such model here".into(),
        "not_loaded" => "the model is not loaded".into(),
        // The address is of what was asked, which is not written down.
        "not_fetched" => "it wanted a picture or a file fetched from an address".into(),
        _ => refused.words.clone(),
    }
}

fn hash_of(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn new_secret() -> String {
    use base64::Engine as _;
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the system gives random bytes");
    format!("{BEGINS}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

fn line_from(r: &Row) -> rusqlite::Result<GivenLine> {
    let count = |n: Option<i64>| n.map(|n| n.max(0) as u64);
    Ok(GivenLine {
        id: r.get(0)?,
        at: r.get(1)?,
        key_id: r.get(2)?,
        key_name: r.get(3)?,
        program: r.get(4)?,
        source: r.get(5)?,
        model: r.get(6)?,
        what: r.get(7)?,
        state: r.get(8)?,
        why: r.get(9)?,
        read: count(r.get(10)?),
        written: count(r.get(11)?),
        took_ms: count(r.get(12)?),
    })
}

/// What a program calls itself, from its `User-Agent`: on one line, short, and nothing that could pass for markup.
pub fn program_in(agent: &str) -> String {
    let clean: String = agent.chars().filter(|c| !c.is_control()).collect();
    clean.split_whitespace().next().unwrap_or_default().chars().take(60).collect()
}

/// The addresses of web pages the person allows, as they wrote them.
fn origins_in(written: &str) -> impl Iterator<Item = &str> {
    written.split([' ', ',', '\n', '\t']).map(|o| o.trim().trim_end_matches('/')).filter(|o| !o.is_empty())
}

/// A picture, a sound or a file a request names by an address: the runtime would fetch it, from this computer's own
/// network too. `Some`: that address.
pub fn fetched_from_elsewhere(body: &Value) -> Option<String> {
    const NAMES: [&str; 6] = ["image_url", "video_url", "audio_url", "input_audio", "file_url", "source"];
    fn address(v: &Value) -> Option<&str> {
        v.as_str().or_else(|| v.get("url").and_then(Value::as_str)).or_else(|| v.get("data").and_then(Value::as_str).filter(|d| d.contains("://")))
    }
    match body {
        Value::Object(all) => {
            let is_part = all.get("type").and_then(Value::as_str).is_some_and(|t| ["image", "video", "audio", "file", "document"].iter().any(|k| t.contains(k)));
            let named = NAMES.iter().filter(|_| is_part).filter_map(|n| all.get(*n)).filter_map(address).find(|a| a.contains("://"));
            named.map(|a| a.chars().take(200).collect()).or_else(|| all.values().find_map(fetched_from_elsewhere))
        }
        Value::Array(all) => all.iter().find_map(fetched_from_elsewhere),
        _ => None,
    }
}

/// How much was read and written, from the beginning and the end of what the runtime answered: its own count, which
/// comes last (or, in Anthropic's form, partly first).
pub fn counts_in(head: &[u8], tail: &[u8]) -> (Option<u64>, Option<u64>) {
    let last = |names: &[&str]| names.iter().find_map(|name| [tail, head].iter().find_map(|text| last_number(text, name)));
    let read = last(&["prompt_tokens", "input_tokens"]).or_else(|| last(&["prompt_n"]).map(|n| n + last(&["cache_n"]).unwrap_or(0)));
    (read, last(&["completion_tokens", "output_tokens", "predicted_n"]))
}

/// The last number of that name in JSON text. A name inside a text of the answer has a backslash before its quote.
fn last_number(text: &[u8], name: &str) -> Option<u64> {
    let key = format!("\"{name}\":");
    let key = key.as_bytes();
    let at = (0..text.len().checked_sub(key.len())? + 1).rev().find(|&i| text[i..].starts_with(key) && (i == 0 || text[i - 1] != b'\\'))?;
    let digits: String = text[at + key.len()..].iter().skip_while(|b| **b == b' ').take_while(|b| b.is_ascii_digit()).map(|b| *b as char).collect();
    digits.parse().ok()
}

pub struct Given {
    db: Arc<Db>,
    settings: Arc<Settings>,
    events: Arc<EventLog>,
    /// Where Demido listens: on this computer, and beyond it.
    addresses: OnceLock<(String, Option<String>)>,
}

/// A line of the log that is being written: closed once, when what was asked for is over.
pub struct OpenLine {
    given: Arc<Given>,
    id: i64,
    since: std::time::Instant,
    closed: bool,
}

impl OpenLine {
    pub fn close(&mut self, state: &str, why: Option<&str>, (read, written): (Option<u64>, Option<u64>)) {
        if !std::mem::replace(&mut self.closed, true) {
            self.given.close(self.id, state, why, read, written, self.since.elapsed().as_millis() as u64);
        }
    }
}

impl Drop for OpenLine {
    /// The program left.
    fn drop(&mut self) {
        self.close("stopped", None, (None, None));
    }
}

impl Given {
    pub fn new(db: Arc<Db>, settings: Arc<Settings>, events: Arc<EventLog>) -> Self {
        Self { db, settings, events, addresses: OnceLock::new() }
    }

    /// Where Demido listens, said once by the server. What an earlier one was in the middle of was stopped.
    pub fn listens_at(&self, local: String, remote: Option<String>) {
        let _ = self.addresses.set((local, remote));
        if let Err(e) = self.db.with(|c| c.execute("UPDATE given_log SET state = 'stopped' WHERE state = 'going'", [])) {
            tracing::warn!("The log of other programs could not be tidied: {e}");
        }
    }

    fn is(&self, setting: &str) -> bool {
        self.settings.value::<bool>(setting).unwrap_or(false)
    }

    pub fn loads(&self) -> bool {
        self.is("models.giveLoads")
    }

    pub fn state(&self) -> Result<GivenState> {
        let (local, remote) = self.addresses.get().cloned().map_or((None, None), |(l, r)| (Some(l), r));
        Ok(GivenState {
            on: self.is("models.give"),
            beyond: self.is("models.giveBeyond"),
            loads: self.loads(),
            origins: self.settings.value::<String>("models.giveOrigins").unwrap_or_default(),
            address: local.map(|a| format!("{a}/v1")),
            remote_address: remote.map(|a| format!("{a}/v1")),
            keys: self.keys()?,
            going: self.db.with(|c| c.query_row("SELECT COUNT(*) FROM given_log WHERE state = 'going'", [], |r| r.get::<_, i64>(0)))? as u64,
        })
    }

    // ----- keys --------------------------------------------------------------------------------------------

    pub fn keys(&self) -> Result<Vec<GivenKey>> {
        self.db.with(|c| {
            c.prepare(
                "SELECT k.id, k.name, k.start, k.created_at, k.last_used_at, (SELECT COUNT(*) FROM given_log l WHERE l.key_id = k.id AND l.state <> 'refused') FROM given_keys k ORDER BY k.created_at",
            )?
            .query_map([], |r| Ok(GivenKey { id: r.get(0)?, name: r.get(1)?, start: r.get(2)?, created_at: r.get(3)?, last_used_at: r.get(4)?, asked: r.get::<_, i64>(5)?.max(0) as u64 }))?
            .collect()
        })
    }

    fn key(&self, id: &str) -> Result<GivenKey> {
        self.keys()?.into_iter().find(|k| k.id == id).ok_or_else(|| Error::NotFound("There is no such key.".into()))
    }

    fn named(&self, name: &str, but: Option<&str>) -> Result<String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        match name.chars().count() {
            0 => return Err(Error::Invalid("Name the program the key is for, to know it by in the log.".into())),
            n if n > LONGEST_NAME => return Err(Error::Invalid(format!("A key's name has {LONGEST_NAME} characters at most."))),
            _ => {}
        }
        if self.keys()?.iter().any(|k| Some(k.id.as_str()) != but && k.name.to_lowercase() == name.to_lowercase()) {
            return Err(Error::Invalid(format!("There is a key called \"{name}\" already.")));
        }
        Ok(name)
    }

    /// Makes a key for a program. Its `secret` is given this once.
    pub fn add_key(&self, name: &str) -> Result<NewGivenKey> {
        let name = self.named(name, None)?;
        if self.keys()?.len() >= MOST_KEYS {
            return Err(Error::Invalid(format!("There are {MOST_KEYS} keys, the most there can be. Take one back first.")));
        }
        let secret = new_secret();
        let key = GivenKey { id: uuid::Uuid::now_v7().to_string(), name, start: secret.chars().take(BEGINS.len() + 4).collect(), created_at: now_ms(), last_used_at: None, asked: 0 };
        self.db
            .with(|c| c.execute("INSERT INTO given_keys (id, name, hash, start, created_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![key.id, key.name, hash_of(&secret), key.start, key.created_at]))?;
        self.events.append("given.key.added", None, json!({ "name": key.name }))?;
        Ok(NewGivenKey { key, secret })
    }

    pub fn rename_key(&self, id: &str, name: &str) -> Result<GivenKey> {
        let name = self.named(name, Some(id))?;
        self.key(id)?;
        self.db.with(|c| c.execute("UPDATE given_keys SET name = ?2 WHERE id = ?1", params![id, name]))?;
        self.tell();
        self.key(id)
    }

    /// Takes a key back: whoever has it is refused from now on.
    pub fn remove_key(&self, id: &str) -> Result<GivenKey> {
        let key = self.key(id)?;
        self.db.with(|c| c.execute("DELETE FROM given_keys WHERE id = ?1", [id]))?;
        self.events.append("given.key.removed", None, json!({ "name": key.name }))?;
        Ok(key)
    }

    /// Whose key this is.
    fn whose(&self, secret: &str) -> Option<(String, String)> {
        let hash = hash_of(secret.trim());
        let found = self
            .db
            .with(|c| {
                c.query_row("SELECT id, name, last_used_at FROM given_keys WHERE hash = ?1", [&hash], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?))).optional()
            })
            .ok()??;
        let (id, name, used) = found;
        if used.is_none_or(|at| now_ms() - at >= USED_EVERY) {
            let _ = self.db.with(|c| c.execute("UPDATE given_keys SET last_used_at = ?2 WHERE id = ?1", params![id, now_ms()]));
        }
        Some((id, name))
    }

    // ----- who may ------------------------------------------------------------------------------------------

    /// Whether a web page may ask: what its browser is answered with. `None`: it is no page's request.
    pub fn page_may(&self, asker: &Asker) -> Option<bool> {
        let origin = asker.origin.as_deref()?.trim_end_matches('/');
        let written = self.settings.value::<String>("models.giveOrigins").unwrap_or_default();
        Some(self.is("models.give") && origins_in(&written).any(|o| o == "*" || o.eq_ignore_ascii_case(origin)))
    }

    /// Lets a program in, by its key, or says why not. A refusal is written down.
    pub fn let_in(&self, asker: &Asker, secret: Option<&str>, what: &str) -> std::result::Result<(String, String), No> {
        let refused = if !self.is("models.give") {
            no(403, "turned_off", "Demido does not give its models to other programs. Turn that on in Demido, under Models, For other programs.")
        } else if asker.beyond && !self.is("models.giveBeyond") {
            no(403, "only_this_computer", "Demido gives its models to programs on its own computer only. That is changed in Demido, under Models, For other programs.")
        } else if self.page_may(asker) == Some(false) {
            no(403, "page_not_allowed", format!("The web page {} may not use Demido's models. Allow it in Demido, under Models, For other programs.", asker.origin.as_deref().unwrap_or_default()))
        } else {
            match secret {
                None => no(401, "no_key", "This needs a key made in Demido, under Models, For other programs: Authorization: Bearer dmk_…"),
                Some(secret) => match self.whose(secret) {
                    Some(who) => return Ok(who),
                    None => no(401, "wrong_key", "Demido does not know this key. It may have been taken back: make one in Demido, under Models, For other programs."),
                },
            }
        };
        self.write_refusal(asker, None, "", what, &refused);
        Err(refused)
    }

    // ----- the log -----------------------------------------------------------------------------------------

    fn tell(&self) {
        self.events.tell("given.changed", None, json!({}));
    }

    fn add_line(&self, asker: &Asker, who: Option<&(String, String)>, model: &str, what: &str, state: &str, why: Option<&str>) -> Result<i64> {
        let short = |text: &str| text.chars().filter(|c| !c.is_control()).take(200).collect::<String>();
        let id = self.db.with(|c| {
            c.execute(
                "INSERT INTO given_log (at, key_id, key_name, program, source, model, what, state, why) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![now_ms(), who.map(|w| &w.0), who.map_or("", |w| &w.1), asker.program, asker.source, short(model), what, state, why],
            )?;
            let id = c.last_insert_rowid();
            if id % 50 == 0 {
                c.execute("DELETE FROM given_log WHERE id <= ?1 OR at < ?2", params![id - MOST_LINES, now_ms() - KEPT_FOR])?;
            }
            Ok(id)
        })?;
        self.tell();
        Ok(id)
    }

    /// Writes down that one was refused: once a minute for the same one.
    pub fn write_refusal(&self, asker: &Asker, who: Option<&(String, String)>, model: &str, what: &str, refused: &No) {
        let why = briefly(refused, asker);
        let again = self.db.with(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM (SELECT * FROM given_log ORDER BY id DESC LIMIT 20) WHERE state = 'refused' AND at > ?1 AND source = ?2 AND program = ?3 AND why IS ?4",
                params![now_ms() - REFUSED_EVERY, asker.source, asker.program, &why],
                |r| r.get::<_, i64>(0),
            )
        });
        if again.is_ok_and(|n| n == 0) {
            let _ = self.add_line(asker, who, model, what, "refused", Some(&why));
        }
    }

    /// Begins a line for what is asked now.
    pub fn open(self: &Arc<Self>, asker: &Asker, who: &(String, String), model: &str, what: &str) -> Result<OpenLine> {
        Ok(OpenLine { id: self.add_line(asker, Some(who), model, what, "going", None)?, given: self.clone(), since: std::time::Instant::now(), closed: false })
    }

    fn close(&self, id: i64, state: &str, why: Option<&str>, read: Option<u64>, written: Option<u64>, took_ms: u64) {
        let count = |n: Option<u64>| n.map(|n| n as i64);
        if let Err(e) = self
            .db
            .with(|c| c.execute("UPDATE given_log SET state = ?2, why = ?3, read = ?4, written = ?5, took_ms = ?6 WHERE id = ?1", params![id, state, why, count(read), count(written), took_ms as i64]))
        {
            tracing::warn!("What another program asked for could not be written down: {e}");
        }
        self.tell();
    }

    /// The log, the newest first. `find`: only lines whose key, program, model or address has this in it.
    pub fn log(&self, before: Option<i64>, limit: usize, key: Option<&str>, find: &str) -> Result<GivenLog> {
        let limit = limit.clamp(1, 500);
        let find = format!("%{}%", find.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut lines: Vec<GivenLine> = self.db.with(|c| {
            c.prepare(
                "SELECT id, at, key_id, key_name, program, source, model, what, state, why, read, written, took_ms FROM given_log
                 WHERE id < ?1 AND (?2 IS NULL OR key_id = ?2)
                   AND (key_name LIKE ?3 ESCAPE '\\' OR program LIKE ?3 ESCAPE '\\' OR model LIKE ?3 ESCAPE '\\' OR source LIKE ?3 ESCAPE '\\')
                 ORDER BY id DESC LIMIT ?4",
            )?
            .query_map(params![before.unwrap_or(i64::MAX), key, find, limit as i64 + 1], line_from)?
            .collect()
        })?;
        let more = lines.len() > limit;
        lines.truncate(limit);
        Ok(GivenLog { lines, more })
    }

    /// Deletes the log. What is being answered now stays in it.
    pub fn clear_log(&self) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM given_log WHERE state <> 'going'", []))?;
        self.tell();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given() -> Arc<Given> {
        let db = Arc::new(Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
        Arc::new(Given::new(db, settings, events))
    }

    fn here() -> Asker {
        Asker { program: "OpenAI/Python".into(), ..Asker::default() }
    }

    #[test]
    fn a_key_is_shown_once_kept_as_its_fingerprint_and_taken_back() {
        let g = given();
        let made = g.add_key("  My   editor ").unwrap();
        assert_eq!(made.key.name, "My editor");
        assert!(made.secret.starts_with("dmk_") && made.secret.len() == 47 && made.secret.starts_with(&made.key.start));
        let kept: String = g.db.with(|c| c.query_row("SELECT id || name || hash || start FROM given_keys", [], |r| r.get(0))).unwrap();
        assert!(!kept.contains(&made.secret));
        assert!(g.add_key("my EDITOR").unwrap_err().to_string().contains("already"));
        g.settings.set("models.give", json!(true)).unwrap();
        assert_eq!(g.let_in(&here(), Some(&made.secret), "chat").unwrap().1, "My editor");
        assert!(g.keys().unwrap()[0].last_used_at.is_some());
        g.remove_key(&made.key.id).unwrap();
        assert_eq!(g.let_in(&here(), Some(&made.secret), "chat").unwrap_err().code, "wrong_key");
    }

    #[test]
    fn nobody_is_let_in_until_the_person_says_so_and_from_elsewhere_only_when_they_said_that_too() {
        let g = given();
        let key = g.add_key("editor").unwrap().secret;
        let why = |a: &Asker| g.let_in(a, Some(&key), "chat").err().map(|n| n.code);
        assert_eq!(why(&here()), Some("turned_off"));
        g.settings.set("models.give", json!(true)).unwrap();
        assert_eq!(why(&here()), None);
        assert_eq!(g.let_in(&here(), None, "chat").unwrap_err().code, "no_key");
        let far = Asker { beyond: true, source: "192.168.1.9".into(), ..here() };
        assert_eq!(why(&far), Some("only_this_computer"));
        g.settings.set("models.giveBeyond", json!(true)).unwrap();
        assert_eq!(why(&far), None);
        let page = Asker { origin: Some("http://localhost:3000".into()), ..here() };
        assert_eq!((why(&page), g.page_may(&page), g.page_may(&here())), (Some("page_not_allowed"), Some(false), None));
        g.settings.set("models.giveOrigins", json!("https://a.example, http://localhost:3000/")).unwrap();
        assert_eq!((why(&page), g.page_may(&page)), (None, Some(true)));
    }

    #[test]
    fn the_log_says_who_asked_for_what_and_when() {
        let g = given();
        g.settings.set("models.give", json!(true)).unwrap();
        let made = g.add_key("editor").unwrap();
        let who = g.let_in(&here(), Some(&made.secret), "chat").unwrap();
        let mut line = g.open(&here(), &who, "Qwen3-4B", "chat").unwrap();
        assert_eq!((g.log(None, 10, None, "").unwrap().lines[0].state.as_str(), g.state().unwrap().going), ("going", 1));
        line.close("done", None, (Some(12), Some(30)));
        drop(line);
        // One that left before the end, and one refused over and over: written once.
        drop(g.open(&here(), &who, "Qwen3-4B", "embeddings").unwrap());
        for _ in 0..5 {
            let _ = g.let_in(&here(), Some("dmk_wrong"), "chat");
        }
        let log = g.log(None, 10, None, "").unwrap();
        let seen: Vec<_> = log.lines.iter().map(|l| (l.state.as_str(), l.what.as_str(), l.key_name.as_str(), l.read, l.written)).collect();
        assert_eq!(seen, [("refused", "chat", "", None, None), ("stopped", "embeddings", "editor", None, None), ("done", "chat", "editor", Some(12), Some(30))]);
        assert!(g.log(None, 2, None, "").unwrap().more);
        assert_eq!(g.log(Some(log.lines[1].id), 10, None, "").unwrap().lines.len(), 1);
        assert_eq!(g.log(None, 10, Some(&made.key.id), "qwen").unwrap().lines.len(), 2);
        assert_eq!(g.log(None, 10, None, "100%").unwrap().lines.len(), 0);
        assert_eq!(g.keys().unwrap()[0].asked, 2);
        g.clear_log().unwrap();
        assert!(g.log(None, 10, None, "").unwrap().lines.is_empty());
    }

    #[test]
    fn a_picture_by_its_address_is_found_wherever_it_is_named() {
        let chat = |url: &str| json!({ "messages": [{ "role": "user", "content": [{ "type": "text", "text": "see http://a.example" }, { "type": "image_url", "image_url": { "url": url } }] }] });
        assert_eq!(fetched_from_elsewhere(&chat("http://192.168.1.1/x.png")).as_deref(), Some("http://192.168.1.1/x.png"));
        assert_eq!(fetched_from_elsewhere(&chat("file:///etc/passwd")).as_deref(), Some("file:///etc/passwd"));
        assert_eq!(fetched_from_elsewhere(&chat("data:image/png;base64,AAAA")), None);
        assert!(fetched_from_elsewhere(&json!({ "input": [{ "content": [{ "type": "input_image", "image_url": "https://a.example/x.png" }] }] })).is_some());
        assert!(fetched_from_elsewhere(&json!({ "messages": [{ "content": [{ "type": "image", "source": { "type": "url", "url": "https://a.example/x.png" } }] }] })).is_some());
        // A tool that takes an address, and one it was given, are words.
        assert_eq!(
            fetched_from_elsewhere(
                &json!({ "tools": [{ "type": "function", "function": { "parameters": { "properties": { "url": { "type": "string" } } } } }], "messages": [{ "tool_calls": [{ "type": "function", "function": { "arguments": "{\"url\":\"http://a\"}" } }] }] })
            ),
            None
        );
    }

    #[test]
    fn what_was_read_and_written_is_taken_from_the_runtimes_own_count() {
        let end = br#"data: {"choices":[{"delta":{"content":"\"prompt_tokens\":9"}}],"usage":{"completion_tokens":7,"prompt_tokens":21,"total_tokens":28}}"#;
        assert_eq!(counts_in(b"", end), (Some(21), Some(7)));
        assert_eq!(counts_in(b"", br#"{"timings":{"cache_n":10,"prompt_n":5,"predicted_n":3}}"#), (Some(15), Some(3)));
        let (head, tail) = (br#"{"message":{"usage":{"input_tokens":40,"output_tokens":0}}}"#, br#"{"usage":{"output_tokens":6}}"#);
        assert_eq!(counts_in(head, tail), (Some(40), Some(6)));
        assert_eq!(counts_in(b"", br#"{"text":"\"prompt_tokens\":9"}"#), (None, None));
        assert_eq!(program_in("OpenAI/Python 1.99\r\nx"), "OpenAI/Python");
    }
}
