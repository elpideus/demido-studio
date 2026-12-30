//! Sessions and what was said in them.
//!
//! A session is a conversation with one model. It lives in the core's own storage, so the window, the
//! command line and any program see the same conversation, and closing a window loses nothing.
//!
//! This file only keeps and returns. Running a turn (asking the model, streaming its answer) is in `chat`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::db::Db;
use crate::tools::Step;
use crate::{Error, Result, now_ms};

pub mod artifacts;
pub mod find;
pub mod groups;
pub use artifacts::{Artifact, Version, VersionFacts};

#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Session {
    pub id: String,
    pub title: String,
    /// The model this session talks to, by its name.
    pub model: String,
    /// Whether the model thinks before it answers: `off`, `on`, or one of the model's own levels.
    pub thinking: String,
    /// The one folder the session's tools may read and change files in. `null`: it has none, and is not
    /// offered those tools.
    pub folder: Option<String>,
    /// How much it may do without asking: `cautious`, `balanced`, `smart` or `autonomous`.
    pub permission: String,
    /// The account at its model's provider it goes through. `null`: the provider's default.
    #[serde(default)]
    pub account: Option<String>,
    pub created_at: i64,
    /// When something was last said in it.
    pub updated_at: i64,
    /// How many messages it holds.
    pub messages: u32,
    /// How many artifacts models gave in it.
    pub artifacts: u32,
    /// The schedule whose session it is, if it is one's (DECISIONS J1): its runs are said and answered here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_id: Option<String>,
    /// The character it is set to, if any (DECISIONS E): its instructions are told to the model.
    #[serde(default)]
    pub character_id: Option<String>,
    /// The model the person fixed for this session's agents (DECISIONS O20): over every other choice but theirs for
    /// one task. `null`: none.
    #[serde(default)]
    pub agent_model: Option<String>,
    /// Its tags (DECISIONS S13): a word or two each, in lower case.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The person's group it is in (DECISIONS S1). `null`: none.
    #[serde(default)]
    pub group_id: Option<String>,
    /// Who gave it its title: `first` (the first line said in it), `model`, `person`, or `given` (Demido, when it
    /// made the session for something). `null`: it is older than Demido keeping this.
    #[serde(default)]
    pub title_by: Option<String>,
    /// The person pinned it: a list of sessions shows it first (DECISIONS S15).
    #[serde(default)]
    pub pinned: bool,
    /// The last thing said in it, for a list of sessions. `null`: nothing was said yet.
    #[serde(default)]
    pub last: Option<LastSaid>,
}

/// The last message of a session, in one short line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct LastSaid {
    /// Whose it is: `user`, `assistant`, or `session` (sent from another session).
    pub role: String,
    /// How it stands: `done`, `answering`, `stopped`, `failed`.
    pub state: String,
    /// Its first words without Markdown's marks; for an answer that failed before a word of it came, why it did.
    pub text: String,
}

/// A change a tool made to a file in a session's folder. What the file held before is kept with it, so the
/// change can be undone.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = ChangeMade)]
pub struct Change {
    pub id: String,
    pub session_id: String,
    /// The answer that made the change.
    pub message_id: String,
    /// The file, as a path inside the session's folder.
    pub path: String,
    /// True when the change created the file. Undoing it removes the file.
    pub created: bool,
    /// True when this is everything a program did in the folder: the folder was saved before it ran, and
    /// undoing puts the whole folder back. `path` is then `.`.
    pub whole_folder: bool,
    /// When it was undone. `null`: it stands.
    pub undone_at: Option<i64>,
    pub created_at: i64,
    /// What it changed, in a few characters: `+3 −1`, or `2 files, +10 −4`. `null` for a change made
    /// before this was kept. The diff itself is fetched on its own.
    #[serde(default)]
    pub diff_stat: Option<String>,
}

/// What the runtime reported about one answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Timings {
    /// Tokens of the prompt that did not have to be read again, because the start of the prompt had not changed.
    pub reused: u64,
    /// Tokens of the prompt that were read.
    pub read: u64,
    /// Tokens written.
    pub written: u64,
    /// Tokens written per second.
    pub per_second: f64,
    /// Milliseconds from asking to the last token.
    pub took_ms: u64,
    /// What the answer cost at a provider, in dollars, with everything asked of the model for it. `null`
    /// for a model on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Whether that is the provider's own figure (`true`), or Demido's count from tokens and prices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_exact: Option<bool>,
}

/// Something the person sent while the model was working (DECISIONS L25). It waits, oldest first, and is said when
/// the answer ends; with `now`, as soon as the answer has stopped.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Queued {
    pub id: String,
    pub session_id: String,
    pub content: String,
    /// The model lists the steps first ("Plan first").
    pub plan: bool,
    /// The pictures it carries, kept already, by their ids.
    pub pictures: Vec<String>,
    /// The person asked for it at once: the answer is being stopped for it.
    pub now: bool,
    /// It waits for the person: the answer before it was stopped or failed, so it goes only when they say.
    pub held: bool,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Message {
    pub id: String,
    pub session_id: String,
    /// Its place in the session, from 1.
    pub seq: u32,
    /// `user` or `assistant`.
    pub role: String,
    pub content: String,
    /// The model's thinking, kept apart from its answer. `null` when it did not think.
    pub thought: Option<String>,
    /// `done`, `answering`, `stopped` (by the person) or `failed`.
    pub state: String,
    /// Why it failed, in words.
    pub problem: Option<String>,
    /// The model that wrote it. `null` for what the person wrote.
    pub model: Option<String>,
    pub timings: Option<Timings>,
    /// The tools this answer used before it was written, in order. Empty for most messages.
    pub steps: Vec<Step>,
    /// The pictures the person's message carries (DECISIONS L27), in order. Empty for most messages.
    #[serde(default)]
    pub pictures: Vec<Picture>,
    pub created_at: i64,
    /// The person pinned it (L32): the model is given it word for word, however short the conversation is made.
    #[serde(default)]
    pub pinned: bool,
}

/// A picture a person gave with a message: its file is kept in Demido's folder, by session, under its id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = MessagePicture)]
pub struct Picture {
    pub id: String,
    /// `image/png`, `image/jpeg`, `image/webp` or `image/gif`.
    pub mime: String,
    pub size: u64,
    /// What a model that sees wrote of it, for a model that cannot see (L37): made once, and given to every later turn
    /// word for word. `null` until a model that cannot see was given it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub described: Option<Described>,
}

/// A picture described by a model that sees (L37).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Described {
    /// The model that described it.
    pub by: String,
    pub text: String,
    pub at: i64,
}

/// Something the person showed a session's model with a question (I26): a file, a page, a chart, a mail, a chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = MessageShown)]
pub struct Shown {
    pub n: u32,
    /// `file`, `page`, `chart`, `mail` or `chat`.
    pub kind: String,
    pub title: String,
    /// Where it is. Of a mail and a chat, which are read from there each time, as their parts name it.
    pub address: Option<String>,
    /// How long its text is.
    pub characters: i64,
    pub at: i64,
}

/// One task of a piece of work that was split into steps. Demido keeps the list and walks it; the model
/// is only ever asked to do the task in hand.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Task {
    pub id: String,
    pub session_id: String,
    /// The answer this task is part of.
    pub message_id: String,
    /// The task this is a sub-task of. `null` for a task of the first level.
    pub parent_id: Option<String>,
    /// Its place among its siblings, from 1.
    pub position: u32,
    pub title: String,
    /// `pending`, `running`, `done`, `failed` or `stopped`. A task with sub-tasks is `running` while any of them is.
    pub state: String,
    /// What doing it gave, in short. `null` until it is done.
    pub result: Option<String>,
    /// The tools it used.
    pub steps: Vec<Step>,
    /// What kind of work it is, as the plan's model said (DECISIONS O16): `copying` or `thinking`. `null`: not asked.
    pub kind: Option<String>,
    /// The model that did it, when it was not the session's (an agent, O17).
    pub model: Option<String>,
    /// Who chose that model: `person`, `pictures` (a rule: the work comes with a picture), `model` (the session's
    /// model, from the roster), `rule` (Demido's rule for copying work), or `session` (no one: the session's own).
    pub chosen_by: Option<String>,
    /// It was done on a fresh context: with the request, the plan and the results it needs, not the conversation.
    pub fresh: bool,
    /// What Demido did about it, in words: another model given it for lack of room, a swap.
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// An account of the older part of a session, which the model is given in place of those messages.
/// The messages themselves stay, for the person to read.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SessionSummary)]
pub struct Summary {
    pub id: String,
    pub session_id: String,
    /// The messages up to and including this place in the session are covered by the account.
    pub upto_seq: u32,
    /// The account, as the model wrote it.
    pub content: String,
    /// `asked`: the person asked for it. `auto`: the conversation was getting too long for the model.
    pub why: String,
    /// About how many tokens the conversation was before.
    pub tokens_before: u64,
    pub created_at: i64,
}

pub struct Sessions {
    db: Arc<Db>,
}

/// The session a program (Claude Code, OpenCode) keeps for one of Demido's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgramSession {
    /// The program's own name for it.
    pub external_id: String,
    /// The last message of Demido's session the program was given.
    pub seen_seq: i64,
    /// What the program said its session had cost so far, in dollars.
    pub cost_so_far: f64,
    /// The account whose profile it is kept in: it can go on only with that account. Empty for OpenCode.
    pub account: String,
}

fn session_from(r: &rusqlite::Row) -> rusqlite::Result<Session> {
    Ok(Session {
        id: r.get(0)?,
        title: r.get(1)?,
        model: r.get(2)?,
        created_at: r.get(3)?,
        updated_at: r.get(4)?,
        messages: r.get(5)?,
        thinking: r.get(6)?,
        folder: r.get(7)?,
        permission: r.get(8)?,
        account: r.get(9)?,
        artifacts: r.get(10)?,
        schedule_id: r.get(11)?,
        character_id: r.get(12)?,
        agent_model: r.get(13)?,
        tags: serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default(),
        group_id: r.get(15)?,
        title_by: r.get(16)?,
        pinned: r.get(18)?,
        last: r.get::<_, Option<String>>(17)?.and_then(|l| serde_json::from_str::<(String, String, String)>(&l).ok()).map(|(role, state, text)| LastSaid { role, state, text: in_a_line(&text) }),
    })
}

/// A message as a list shows it: its first words on one line, as they would be spoken. One that is only code is that code.
fn in_a_line(text: &str) -> String {
    let spoken = crate::voice::as_spoken(text);
    crate::schedules::one_line(if spoken.trim().is_empty() { text.trim_matches(|c: char| c == '`' || c.is_whitespace()) } else { &spoken }, 160)
}

/// Takes a session back to before message `from_seq`: that message and every one after it go, with their
/// tasks; so do the accounts of a shortening that covered any of them, and what a program (Claude Code,
/// OpenCode) kept of the conversation, so that its next turn starts again from what is left. Changes made to
/// files stay as they are, and stay undoable from the command line. How many messages went.
fn take_back(c: &rusqlite::Connection, session_id: &str, from_seq: i64) -> rusqlite::Result<usize> {
    let gone = c.execute("DELETE FROM messages WHERE session_id = ?1 AND seq >= ?2", rusqlite::params![session_id, from_seq])?;
    c.execute("DELETE FROM summaries WHERE session_id = ?1 AND upto_seq >= ?2", rusqlite::params![session_id, from_seq])?;
    c.execute("DELETE FROM program_sessions WHERE session_id = ?1", [session_id])?;
    Ok(gone)
}

fn message_from(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    let timings: Option<String> = r.get(9)?;
    Ok(Message {
        id: r.get(0)?,
        session_id: r.get(1)?,
        seq: r.get(2)?,
        role: r.get(3)?,
        content: r.get(4)?,
        thought: r.get(5)?,
        state: r.get(6)?,
        problem: r.get(7)?,
        model: r.get(8)?,
        timings: timings.and_then(|t| serde_json::from_str(&t).ok()),
        created_at: r.get(10)?,
        steps: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
        pictures: r.get::<_, Option<String>>(12)?.and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default(),
        pinned: r.get::<_, i64>(13)? != 0,
    })
}

fn change_from(r: &rusqlite::Row) -> rusqlite::Result<Change> {
    Ok(Change {
        id: r.get(0)?,
        session_id: r.get(1)?,
        message_id: r.get(2)?,
        path: r.get(3)?,
        created: !r.get::<_, bool>(4)?,
        undone_at: r.get(5)?,
        created_at: r.get(6)?,
        whole_folder: r.get::<_, Option<String>>(7)?.is_some(),
        diff_stat: r.get(8)?,
    })
}

fn task_from(r: &rusqlite::Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        session_id: r.get(1)?,
        message_id: r.get(2)?,
        parent_id: r.get(3)?,
        position: r.get(4)?,
        title: r.get(5)?,
        state: r.get(6)?,
        result: r.get(7)?,
        steps: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        kind: r.get(11)?,
        model: r.get(12)?,
        chosen_by: r.get(13)?,
        fresh: r.get(14)?,
        note: r.get(15)?,
    })
}

const SESSION: &str = "SELECT s.id, s.title, s.model, s.created_at, s.updated_at, (SELECT count(*) FROM messages m WHERE m.session_id = s.id), s.thinking, s.folder, s.permission, s.account, (SELECT count(*) FROM artifacts a WHERE a.session_id = s.id), (SELECT id FROM schedules h WHERE h.session_id = s.id AND h.deleted_at IS NULL), s.character_id, s.agent_model, (SELECT json_group_array(t.tag ORDER BY t.n) FROM session_tags t WHERE t.session_id = s.id), s.group_id, s.title_by, (SELECT json_array(m.role, m.state, CASE WHEN trim(m.content) = '' THEN coalesce(m.problem, '') ELSE substr(m.content, 1, 600) END) FROM messages m WHERE m.session_id = s.id ORDER BY m.seq DESC LIMIT 1), s.pinned FROM sessions s";
const MESSAGE: &str = "SELECT id, session_id, seq, role, content, thought, state, problem, model, timings, created_at, steps, pictures, pinned FROM messages";
const TASK: &str = "SELECT id, session_id, message_id, parent_id, position, title, state, result, steps, created_at, updated_at, kind, model, chosen_by, fresh, note FROM tasks";

/// A title from the first thing said: its first line, cut at a word.
pub fn title_from(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("New session");
    if line.chars().count() <= 60 {
        return line.to_string();
    }
    let cut: String = line.chars().take(60).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head).trim_end_matches([',', '.', ';', ':']))
}

impl Sessions {
    /// The database the sessions are kept in: for what joins them with other tables (agents' spending, O24).
    pub(crate) fn db(&self) -> &Db {
        &self.db
    }

    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    fn missing(id: &str) -> Error {
        Error::NotFound(format!("There is no session \"{id}\". `demido sessions` lists the ones there are."))
    }

    pub fn create(&self, title: Option<&str>, model: &str) -> Result<Session> {
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        let title = title.map(str::trim).filter(|t| !t.is_empty());
        let by = if title.is_some() { "given" } else { "first" };
        self.db.with(|c| {
            c.execute(
                "INSERT INTO sessions (id, title, model, created_at, updated_at, title_by) VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
                rusqlite::params![id, title.unwrap_or("New session"), model, now, by],
            )
        })?;
        self.get(&id)
    }

    /// Every session, the one spoken in most recently first.
    pub fn list(&self) -> Result<Vec<Session>> {
        self.db.with(|c| c.prepare(&format!("{SESSION} ORDER BY s.updated_at DESC, s.id DESC"))?.query_map([], session_from)?.collect())
    }

    /// The sessions that work in this folder.
    pub fn in_folder(&self, folder: &str) -> Result<Vec<Session>> {
        self.db.with(|c| c.prepare(&format!("{SESSION} WHERE s.folder = ?1 ORDER BY s.updated_at DESC, s.id DESC"))?.query_map([folder], session_from)?.collect())
    }

    /// The models of the sessions last spoken in, the newest first.
    pub fn last_models(&self) -> Result<Vec<String>> {
        self.db.with(|c| {
            c.prepare_cached("SELECT model FROM sessions WHERE EXISTS (SELECT 1 FROM messages m WHERE m.session_id = sessions.id) ORDER BY updated_at DESC, id DESC LIMIT 50")?
                .query_map([], |r| r.get(0))?
                .collect()
        })
    }

    pub fn get(&self, id: &str) -> Result<Session> {
        self.db.with(|c| c.prepare(&format!("{SESSION} WHERE s.id = ?1"))?.query_map([id], session_from)?.next().transpose())?.ok_or_else(|| Self::missing(id))
    }

    /// Changes what is given: the title (the person's), the model, whether the model thinks first.
    pub fn change(&self, id: &str, title: Option<&str>, model: Option<&str>, thinking: Option<&str>) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| {
            if let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) {
                c.execute("UPDATE sessions SET title = ?2, title_by = 'person' WHERE id = ?1", rusqlite::params![id, title])?;
            }
            if let Some(model) = model {
                c.execute("UPDATE sessions SET model = ?2 WHERE id = ?1", rusqlite::params![id, model])?;
            }
            if let Some(thinking) = thinking {
                c.execute("UPDATE sessions SET thinking = ?2 WHERE id = ?1", rusqlite::params![id, thinking])?;
            }
            Ok(())
        })?;
        self.get(id)
    }

    /// Gives a session its title, and says who gave it (`Session::title_by`).
    pub fn set_title(&self, id: &str, title: &str, by: &str) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE sessions SET title = ?2, title_by = ?3 WHERE id = ?1", rusqlite::params![id, title, by]))?;
        self.get(id)
    }

    /// Whether a model was asked for a session's title and tags, and who gave the tags it has.
    pub(crate) fn named(&self, id: &str) -> Result<(bool, Option<String>)> {
        self.db.with(|c| c.query_row("SELECT named_at IS NOT NULL, tags_by FROM sessions WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))))
    }

    pub(crate) fn mark_named(&self, id: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE sessions SET named_at = ?2 WHERE id = ?1", rusqlite::params![id, now_ms()]))?;
        Ok(())
    }

    /// Whether a session is a bot's or a schedule's: named by Demido for what it is, not by what is said in it.
    pub(crate) fn runs_by_itself(&self, id: &str) -> Result<bool> {
        self.db.with(|c| c.query_row("SELECT EXISTS (SELECT 1 FROM schedules WHERE session_id = ?1) OR EXISTS (SELECT 1 FROM bots WHERE session_id = ?1)", [id], |r| r.get(0)))
    }

    /// Gives a session its folder, or takes it away.
    pub fn set_folder(&self, id: &str, folder: Option<&str>) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE sessions SET folder = ?2 WHERE id = ?1", rusqlite::params![id, folder]))?;
        self.get(id)
    }

    /// Sets the character a session is, or (`None`) none.
    pub fn set_character(&self, id: &str, character: Option<&str>) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE sessions SET character_id = ?2 WHERE id = ?1", rusqlite::params![id, character]))?;
        self.get(id)
    }

    /// Sets the account a session goes through, or (`None`) its provider's default.
    pub fn set_account(&self, id: &str, account: Option<&str>) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE sessions SET account = ?2 WHERE id = ?1", rusqlite::params![id, account]))?;
        self.get(id)
    }

    /// Sets how much a session may do without asking.
    pub fn set_permission(&self, id: &str, level: &str) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE sessions SET permission = ?2 WHERE id = ?1", rusqlite::params![id, level]))?;
        self.get(id)
    }

    /// Writes down a change a tool made to a file, with what the file held before.
    pub fn add_change(&self, session_id: &str, message_id: &str, path: &str, before: Option<&[u8]>, diff: Option<(&str, &str)>) -> Result<Change> {
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        let (text, stat) = (diff.map(|d| d.0), diff.map(|d| d.1));
        self.db.with(|c| {
            c.execute(
                "INSERT INTO changes (id, session_id, message_id, path, existed, before, created_at, diff, diff_stat) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![id, session_id, message_id, path, before.is_some(), before, now, text, stat],
            )
        })?;
        Ok(Change {
            id,
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            path: path.to_string(),
            created: before.is_none(),
            undone_at: None,
            created_at: now,
            whole_folder: false,
            diff_stat: stat.map(str::to_string),
        })
    }

    /// Writes down that a program ran in the folder, and where the folder was saved before it did.
    pub fn add_folder_change(&self, session_id: &str, message_id: &str, id: &str, checkpoint: &str) -> Result<Change> {
        let now = now_ms();
        self.db.with(|c| {
            c.execute(
                "INSERT INTO changes (id, session_id, message_id, path, existed, created_at, checkpoint) VALUES (?1, ?2, ?3, '.', 1, ?4, ?5)",
                rusqlite::params![id, session_id, message_id, now, checkpoint],
            )
        })?;
        Ok(Change {
            id: id.to_string(),
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            path: ".".into(),
            created: false,
            undone_at: None,
            created_at: now,
            whole_folder: true,
            diff_stat: None,
        })
    }

    /// Keeps what a change changed: its diff, and its size in a few words. For a program, known only once
    /// it has ended.
    pub fn set_diff(&self, change_id: &str, diff: &str, stat: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE changes SET diff = ?2, diff_stat = ?3 WHERE id = ?1", rusqlite::params![change_id, diff, stat]))?;
        Ok(())
    }

    /// What a change of a session changed, as a diff. `None` for a change made before diffs were kept.
    pub fn diff_of(&self, session_id: &str, change_id: &str) -> Result<Option<String>> {
        self.db
            .with(|c| c.prepare("SELECT diff FROM changes WHERE id = ?1 AND session_id = ?2")?.query_map([change_id, session_id], |r| r.get::<_, Option<String>>(0))?.next().transpose())?
            .ok_or_else(|| Error::NotFound(format!("There is no change \"{change_id}\" in this session.")))
    }

    /// Where the folder was saved before a program ran, for a change that is a whole folder.
    pub fn checkpoint_of(&self, change_id: &str) -> Result<Option<String>> {
        Ok(self.db.with(|c| c.prepare("SELECT checkpoint FROM changes WHERE id = ?1")?.query_map([change_id], |r| r.get::<_, Option<String>>(0))?.next().transpose())?.flatten())
    }

    /// The saved folders of a session beyond the newest `keep`, oldest first: their place on disk, to be
    /// removed. The changes they belong to can then no longer be undone, and say so.
    pub fn old_checkpoints(&self, session_id: &str, keep: usize) -> Result<Vec<String>> {
        let all: Vec<(String, String)> = self.db.with(|c| {
            c.prepare("SELECT id, checkpoint FROM changes WHERE session_id = ?1 AND checkpoint IS NOT NULL AND undone_at IS NULL ORDER BY created_at DESC, id DESC")?
                .query_map([session_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })?;
        let old: Vec<(String, String)> = all.into_iter().skip(keep).collect();
        self.db.with(|c| {
            for (id, _) in &old {
                // Marked as undone long ago, which is what it now amounts to: there is nothing to put back from.
                c.execute("UPDATE changes SET checkpoint = NULL, undone_at = 0 WHERE id = ?1", [id])?;
            }
            Ok(())
        })?;
        Ok(old.into_iter().map(|(_, place)| place).rev().collect())
    }

    /// The changes made in a session, oldest first.
    pub fn changes(&self, session_id: &str) -> Result<Vec<Change>> {
        self.db.with(|c| {
            c.prepare("SELECT id, session_id, message_id, path, existed, undone_at, created_at, checkpoint, diff_stat FROM changes WHERE session_id = ?1 ORDER BY created_at, id")?
                .query_map([session_id], change_from)?
                .collect()
        })
    }

    /// One change, with what the file held before it.
    pub fn change_with_before(&self, id: &str) -> Result<(Change, Option<Vec<u8>>)> {
        self.db
            .with(|c| {
                c.prepare("SELECT id, session_id, message_id, path, existed, undone_at, created_at, checkpoint, diff_stat, before FROM changes WHERE id = ?1")?
                    .query_map([id], |r| Ok((change_from(r)?, r.get::<_, Option<Vec<u8>>>(9)?)))?
                    .next()
                    .transpose()
            })?
            .ok_or_else(|| Error::NotFound(format!("There is no change \"{id}\".")))
    }

    /// Says that a change was undone.
    pub fn mark_undone(&self, id: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE changes SET undone_at = ?2 WHERE id = ?1", rusqlite::params![id, now_ms()]))?;
        Ok(())
    }

    /// Deletes a session and everything said in it.
    pub fn delete(&self, id: &str) -> Result<Session> {
        let gone = self.get(id)?;
        self.db.with(|c| c.execute("DELETE FROM sessions WHERE id = ?1", [id]))?;
        Ok(gone)
    }

    /// What was said, in order.
    pub fn messages(&self, session_id: &str) -> Result<Vec<Message>> {
        self.db.with(|c| c.prepare(&format!("{MESSAGE} WHERE session_id = ?1 ORDER BY seq"))?.query_map([session_id], message_from)?.collect())
    }

    pub fn message(&self, id: &str) -> Result<Message> {
        self.db.with(|c| c.prepare(&format!("{MESSAGE} WHERE id = ?1"))?.query_map([id], message_from)?.next().transpose())?.ok_or_else(|| Error::NotFound(format!("There is no message \"{id}\".")))
    }

    /// Writes down what the person said and the answer that is to come, in one go: either both are there, or neither.
    /// With `from_seq`, in place of what was said from that message on, which goes in the same moment (see `take_back`):
    /// nothing is taken away before what comes in its place is safe. What was said, the answer, and how many
    /// messages went.
    pub fn begin(&self, session_id: &str, from_seq: Option<i64>, said: &str, pictures: &[Picture], model: &str) -> Result<(Message, Message, usize)> {
        let (said_id, answer_id, now) = (uuid::Uuid::now_v7().to_string(), uuid::Uuid::now_v7().to_string(), now_ms());
        let pictures = (!pictures.is_empty()).then(|| serde_json::to_string(pictures)).transpose()?;
        let gone = self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            let gone = match from_seq {
                Some(from) => take_back(&tx, session_id, from)?,
                None => 0,
            };
            let mut add = tx.prepare(
                "INSERT INTO messages (id, session_id, seq, role, content, state, model, pictures, created_at)
                 VALUES (?1, ?2, (SELECT coalesce(max(seq), 0) + 1 FROM messages WHERE session_id = ?2), ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            add.execute(rusqlite::params![said_id, session_id, "user", said, "done", None::<&str>, pictures, now])?;
            add.execute(rusqlite::params![answer_id, session_id, "assistant", "", "answering", model, None::<&str>, now])?;
            drop(add);
            tx.execute("UPDATE sessions SET updated_at = ?2 WHERE id = ?1", rusqlite::params![session_id, now])?;
            tx.commit()?;
            Ok(gone)
        })?;
        Ok((self.message(&said_id)?, self.message(&answer_id)?, gone))
    }

    /// Adds a message at the end of a session.
    pub fn add(&self, session_id: &str, role: &str, content: &str, state: &str, model: Option<&str>) -> Result<Message> {
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        self.db.with(|c| {
            c.execute(
                "INSERT INTO messages (id, session_id, seq, role, content, state, model, created_at)
                 VALUES (?1, ?2, (SELECT coalesce(max(seq), 0) + 1 FROM messages WHERE session_id = ?2), ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![id, session_id, role, content, state, model, now],
            )?;
            c.execute("UPDATE sessions SET updated_at = ?2 WHERE id = ?1", rusqlite::params![session_id, now])
        })?;
        self.message(&id)
    }

    /// Keeps something the person sent while the model was working, after what waits already.
    pub fn queue(&self, session_id: &str, content: &str, plan: bool, pictures: &[String]) -> Result<Queued> {
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        let pictures_json = serde_json::to_string(pictures)?;
        self.db.with(|c| {
            c.execute("INSERT INTO queued (id, session_id, content, plan, pictures, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", rusqlite::params![id, session_id, content, plan, pictures_json, now])
        })?;
        Ok(Queued { id, session_id: session_id.into(), content: content.into(), plan, pictures: pictures.to_vec(), now: false, held: false, created_at: now })
    }

    /// What waits in a session, in the order it will be said: one asked for at once first, then oldest first.
    pub fn queued(&self, session_id: &str) -> Result<Vec<Queued>> {
        self.db.with(|c| {
            c.prepare("SELECT id, session_id, content, plan, pictures, now, held, created_at FROM queued WHERE session_id = ?1 ORDER BY now DESC, created_at, id")?
                .query_map([session_id], |r| {
                    let pictures: String = r.get(4)?;
                    Ok(Queued {
                        id: r.get(0)?,
                        session_id: r.get(1)?,
                        content: r.get(2)?,
                        plan: r.get(3)?,
                        pictures: serde_json::from_str(&pictures).unwrap_or_default(),
                        now: r.get(5)?,
                        held: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })?
                .collect()
        })
    }

    /// Holds what waits in a session for the person, but what they asked for at once.
    pub fn hold_queued(&self, session_id: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE queued SET held = 1 WHERE session_id = ?1 AND now = 0", [session_id]))?;
        Ok(())
    }

    /// Marks one that waits to be said as soon as the answer has stopped.
    pub fn queued_now(&self, session_id: &str, id: &str) -> Result<()> {
        let marked = self.db.with(|c| c.execute("UPDATE queued SET now = 1 WHERE id = ?1 AND session_id = ?2", [id, session_id]))?;
        if marked == 0 {
            return Err(Error::NotFound("Nothing like that waits to be sent.".into()));
        }
        Ok(())
    }

    /// Takes one that waits out of the queue, and gives it back.
    pub fn unqueue(&self, session_id: &str, id: &str) -> Result<Queued> {
        let taken = self.queued(session_id)?.into_iter().find(|q| q.id == id).ok_or_else(|| Error::NotFound("Nothing like that waits to be sent.".into()))?;
        // Taken by someone else meanwhile: it is theirs.
        if self.db.with(|c| c.execute("DELETE FROM queued WHERE id = ?1", [id]))? == 0 {
            return Err(Error::NotFound("Nothing like that waits to be sent.".into()));
        }
        Ok(taken)
    }

    /// Puts one taken out back where it was: it could not be said after all.
    pub fn requeue(&self, q: &Queued) -> Result<()> {
        let pictures = serde_json::to_string(&q.pictures)?;
        self.db.with(|c| {
            c.execute(
                "INSERT OR IGNORE INTO queued (id, session_id, content, plan, pictures, now, held, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![q.id, q.session_id, q.content, q.plan, pictures, q.now, q.held, q.created_at],
            )
        })?;
        Ok(())
    }

    /// Writes down how an answer ended: what it says, what the model thought, and how it went.
    pub fn finish(&self, id: &str, content: &str, thought: Option<&str>, state: &str, problem: Option<&str>, timings: Option<&Timings>) -> Result<Message> {
        let timings: Option<Value> = timings.map(serde_json::to_value).transpose()?;
        self.db.with(|c| {
            c.execute(
                "UPDATE messages SET content = ?2, thought = ?3, state = ?4, problem = ?5, timings = ?6 WHERE id = ?1",
                rusqlite::params![id, content, thought.filter(|t| !t.trim().is_empty()), state, problem, timings.map(|t| t.to_string())],
            )
        })?;
        self.message(id)
    }

    /// Writes down what was written of an answer so far, while it is still being written: what is left of it if Demido
    /// ends before it does. Nothing when it has ended meanwhile. One that is written again keeps the words it had until
    /// there are others.
    pub fn keep_so_far(&self, id: &str, content: &str, thought: &str) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "UPDATE messages SET content = CASE WHEN ?2 = '' THEN content ELSE ?2 END, thought = coalesce(?3, thought) WHERE id = ?1 AND state = 'answering'",
                rusqlite::params![id, content, Some(thought).filter(|t| !t.trim().is_empty())],
            )
        })?;
        Ok(())
    }

    /// An answer spoken aloud and cut short by the person (DECISIONS V3): what they did not hear is taken out,
    /// so the model knows what they heard, and the place is marked.
    pub fn cut_spoken(&self, id: &str, heard: &str) -> Result<Message> {
        let content = format!("{}\n\n[Stopped here: the person spoke over the rest, which they did not hear.]", heard.trim_end());
        self.db.with(|c| c.execute("UPDATE messages SET content = ?2, state = 'stopped' WHERE id = ?1", rusqlite::params![id, content]))?;
        self.message(id)
    }

    /// The session a program keeps for this one.
    pub fn program_session(&self, session_id: &str, provider: &str) -> Result<Option<ProgramSession>> {
        self.db.with(|c| {
            c.query_row("SELECT external_id, seen_seq, cost_so_far, account FROM program_sessions WHERE session_id = ?1 AND provider = ?2", [session_id, provider], |r| {
                Ok(ProgramSession { external_id: r.get(0)?, seen_seq: r.get(1)?, cost_so_far: r.get(2)?, account: r.get(3)? })
            })
            .map(Some)
            .or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(None) } else { Err(e) })
        })
    }

    /// Writes down the program's session for this one.
    pub fn set_program_session(&self, session_id: &str, provider: &str, kept: &ProgramSession) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "INSERT INTO program_sessions (session_id, provider, external_id, seen_seq, cost_so_far, account) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (session_id, provider) DO UPDATE SET external_id = ?3, seen_seq = ?4, cost_so_far = ?5, account = ?6",
                rusqlite::params![session_id, provider, kept.external_id, kept.seen_seq, kept.cost_so_far, kept.account],
            )
        })?;
        Ok(())
    }

    /// Writes down the pictures a message carries.
    pub fn set_pictures(&self, message_id: &str, pictures: &[Picture]) -> Result<()> {
        let pictures = serde_json::to_string(pictures)?;
        self.db.with(|c| c.execute("UPDATE messages SET pictures = ?2 WHERE id = ?1", rusqlite::params![message_id, pictures]))?;
        Ok(())
    }

    /// Writes down the tools an answer has used so far.
    pub fn set_steps(&self, message_id: &str, steps: &[Step]) -> Result<()> {
        let steps = serde_json::to_string(steps)?;
        self.db.with(|c| c.execute("UPDATE messages SET steps = ?2 WHERE id = ?1", rusqlite::params![message_id, steps]))?;
        Ok(())
    }

    /// Every task of a session, in the order they were made. Tasks of one answer, and sub-tasks of one task,
    /// follow their `position`.
    pub fn tasks(&self, session_id: &str) -> Result<Vec<Task>> {
        self.db.with(|c| c.prepare(&format!("{TASK} WHERE session_id = ?1 ORDER BY created_at, parent_id IS NOT NULL, position"))?.query_map([session_id], task_from)?.collect())
    }

    /// The tasks of one answer: those of the first level in order, each followed by its sub-tasks.
    pub fn tasks_of(&self, message_id: &str) -> Result<Vec<Task>> {
        let all: Vec<Task> = self.db.with(|c| c.prepare(&format!("{TASK} WHERE message_id = ?1 ORDER BY position"))?.query_map([message_id], task_from)?.collect())?;
        let mut out = Vec::with_capacity(all.len());
        for top in all.iter().filter(|t| t.parent_id.is_none()) {
            out.push(top.clone());
            out.extend(all.iter().filter(|t| t.parent_id.as_deref() == Some(top.id.as_str())).cloned());
        }
        Ok(out)
    }

    /// Splits work into tasks: under an answer, or under one of its tasks.
    pub fn add_tasks(&self, session_id: &str, message_id: &str, parent_id: Option<&str>, titles: &[String]) -> Result<Vec<Task>> {
        let now = now_ms();
        self.db.with(|c| {
            for (i, title) in titles.iter().enumerate() {
                c.execute(
                    "INSERT INTO tasks (id, session_id, message_id, parent_id, position, title, state, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7, ?7)",
                    rusqlite::params![uuid::Uuid::now_v7().to_string(), session_id, message_id, parent_id, i as u32 + 1, title.trim(), now],
                )?;
            }
            Ok(())
        })?;
        Ok(self.tasks_of(message_id)?.into_iter().filter(|t| t.parent_id.as_deref() == parent_id).collect())
    }

    /// Writes down how a task stands: its state, and what is given of its result and the tools it used.
    pub fn set_task(&self, id: &str, state: &str, result: Option<&str>, steps: Option<&[Step]>) -> Result<()> {
        let steps = steps.map(serde_json::to_string).transpose()?;
        self.db.with(|c| {
            c.execute("UPDATE tasks SET state = ?2, result = coalesce(?3, result), steps = coalesce(?4, steps), updated_at = ?5 WHERE id = ?1", rusqlite::params![id, state, result, steps, now_ms()])
        })?;
        Ok(())
    }

    /// Writes down what kind of work a task is (O16).
    pub fn set_task_kind(&self, id: &str, kind: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE tasks SET kind = ?2 WHERE id = ?1", rusqlite::params![id, kind]))?;
        Ok(())
    }

    /// Writes down who does a task, and how (O17 to O20): the model when it is not the session's, who chose it, on a
    /// fresh context or not, and what Demido did about it.
    pub fn set_task_agent(&self, id: &str, model: Option<&str>, chosen_by: &str, fresh: bool, note: Option<&str>) -> Result<()> {
        self.db
            .with(|c| c.execute("UPDATE tasks SET model = ?2, chosen_by = ?3, fresh = ?4, note = ?5, updated_at = ?6 WHERE id = ?1", rusqlite::params![id, model, chosen_by, fresh, note, now_ms()]))?;
        Ok(())
    }

    /// Fixes the model for a session's agents, or (`None`) lets them be chosen again (O20).
    pub fn set_agent_model(&self, id: &str, model: Option<&str>) -> Result<Session> {
        self.db.with(|c| c.execute("UPDATE sessions SET agent_model = ?2 WHERE id = ?1", rusqlite::params![id, model]))?;
        self.get(id)
    }

    /// One task, by its id.
    pub fn task(&self, id: &str) -> Result<Task> {
        let found = self.db.with(|c| c.query_row(&format!("{TASK} WHERE id = ?1"), [id], task_from));
        match found {
            Err(Error::Db(rusqlite::Error::QueryReturnedNoRows)) => Err(Error::NotFound("There is no such task.".into())),
            other => other,
        }
    }

    /// An answer is written again (L33). Its words, its thought and how long it took stay until others come in their
    /// place: nothing is lost when none do. Its steps and tasks stay too.
    pub fn reopen(&self, id: &str) -> Result<Message> {
        self.db.with(|c| c.execute("UPDATE messages SET state = 'answering', problem = NULL WHERE id = ?1", [id]))?;
        self.message(id)
    }

    /// The parts a task was split into go, when it is done again as one (L33).
    pub fn drop_parts(&self, task_id: &str) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM tasks WHERE parent_id = ?1", [task_id]))?;
        Ok(())
    }

    /// Pins a message of a session, or lets it go (L32).
    pub fn set_pinned(&self, session_id: &str, message_id: &str, pinned: bool) -> Result<Message> {
        let changed = self.db.with(|c| c.execute("UPDATE messages SET pinned = ?3 WHERE id = ?2 AND session_id = ?1", rusqlite::params![session_id, message_id, pinned]))?;
        if changed == 0 {
            return Err(Error::NotFound("There is no such message in this session.".into()));
        }
        self.message(message_id)
    }

    /// Keeps something the person showed a session's model with a question (I26), and gives back its number there.
    pub fn show(&self, session_id: &str, kind: &str, title: &str, address: Option<&str>, text: &str) -> Result<u32> {
        self.db.with(|c| {
            let n: u32 = c.query_row("SELECT coalesce(max(n), 0) + 1 FROM shown WHERE session_id = ?1", [session_id], |r| r.get(0))?;
            c.execute("INSERT INTO shown (session_id, n, kind, title, address, text, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", rusqlite::params![session_id, n, kind, title, address, text, now_ms()])?;
            Ok(n)
        })
    }

    /// What the person showed a session's model, without the text: what the window lists, and whether the model is
    /// offered `read_shown`.
    pub fn shown(&self, session_id: &str) -> Result<Vec<Shown>> {
        self.db.with(|c| {
            let mut q = c.prepare("SELECT n, kind, title, address, length(text), at FROM shown WHERE session_id = ?1 ORDER BY n")?;
            let rows = q.query_map([session_id], |r| Ok(Shown { n: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, address: r.get(3)?, characters: r.get(4)?, at: r.get(5)? }))?;
            rows.collect()
        })
    }

    /// One thing shown, with its text.
    pub fn shown_text(&self, session_id: &str, n: u32) -> Result<(Shown, String)> {
        let found = self.db.with(|c| {
            c.query_row("SELECT n, kind, title, address, length(text), at, text FROM shown WHERE session_id = ?1 AND n = ?2", rusqlite::params![session_id, n], |r| {
                Ok((Shown { n: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, address: r.get(3)?, characters: r.get(4)?, at: r.get(5)? }, r.get::<_, String>(6)?))
            })
        });
        match found {
            Err(Error::Db(rusqlite::Error::QueryReturnedNoRows)) => Err(Error::NotFound(format!("nothing numbered {n} was shown in this session"))),
            other => other,
        }
    }

    /// What the person switched off in this session, on top of what is off everywhere (DECISIONS C27).
    pub fn tools_off(&self, session_id: &str) -> Result<std::collections::BTreeSet<String>> {
        self.db.with(|c| c.prepare("SELECT what FROM session_tools_off WHERE session_id = ?1")?.query_map([session_id], |r| r.get(0))?.collect())
    }

    /// Switches something off in a session, or on again.
    pub fn set_tool_off(&self, session_id: &str, what: &str, off: bool) -> Result<()> {
        self.get(session_id)?;
        let sql = if off { "INSERT OR IGNORE INTO session_tools_off (session_id, what) VALUES (?1, ?2)" } else { "DELETE FROM session_tools_off WHERE session_id = ?1 AND what = ?2" };
        self.db.with(|c| c.execute(sql, [session_id, what]))?;
        Ok(())
    }

    /// The tasks of an answer that were being done are not being done any more: its work ended (`stopped`) or broke (`failed`).
    pub fn end_tasks(&self, message_id: &str, state: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE tasks SET state = ?2, updated_at = ?3 WHERE message_id = ?1 AND state = 'running'", rusqlite::params![message_id, state, now_ms()]))?;
        Ok(())
    }

    /// Every time this session was made shorter, oldest first. The last one is the one in force.
    pub fn summaries(&self, session_id: &str) -> Result<Vec<Summary>> {
        self.db.with(|c| {
            c.prepare("SELECT id, session_id, upto_seq, content, why, tokens_before, created_at FROM summaries WHERE session_id = ?1 ORDER BY upto_seq, created_at")?
                .query_map([session_id], |r| {
                    Ok(Summary {
                        id: r.get(0)?,
                        session_id: r.get(1)?,
                        upto_seq: r.get(2)?,
                        content: r.get(3)?,
                        why: r.get(4)?,
                        tokens_before: r.get::<_, i64>(5)?.max(0) as u64,
                        created_at: r.get(6)?,
                    })
                })?
                .collect()
        })
    }

    /// Writes down an account that stands for the messages up to `upto_seq`.
    pub fn summarise(&self, session_id: &str, upto_seq: u32, content: &str, why: &str, tokens_before: u64) -> Result<Summary> {
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        self.db.with(|c| {
            c.execute(
                "INSERT INTO summaries (id, session_id, upto_seq, content, why, tokens_before, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![id, session_id, upto_seq, content, why, tokens_before as i64, now],
            )
        })?;
        Ok(Summary { id, session_id: session_id.to_string(), upto_seq, content: content.to_string(), why: why.to_string(), tokens_before, created_at: now })
    }

    /// Moves a session and everything said in it so far back to a moment in the past. For tests about time passing.
    #[cfg(test)]
    pub(crate) fn backdate(&self, id: &str, to_ms: i64) -> Result<()> {
        self.db.with(|c| {
            c.execute("UPDATE sessions SET created_at = ?2 WHERE id = ?1", rusqlite::params![id, to_ms])?;
            c.execute("UPDATE messages SET created_at = ?2 WHERE session_id = ?1", rusqlite::params![id, to_ms])
        })?;
        Ok(())
    }

    /// An answer that was being written when Demido stopped was never finished. Say so, once, when Demido starts.
    pub fn close_unfinished(&self) -> Result<usize> {
        self.db.with(|c| {
            c.execute("UPDATE tasks SET state = 'stopped' WHERE state = 'running'", [])?;
            c.execute("UPDATE messages SET state = 'stopped', problem = 'Demido was stopped while this was being written.' WHERE state = 'answering'", [])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Sessions {
        Sessions::new(Arc::new(Db::memory().unwrap()))
    }

    #[test]
    fn a_list_says_the_last_thing_said_in_each() {
        let s = fresh();
        let a = s.create(None, "small").unwrap();
        assert_eq!(a.last, None);
        let last = || s.list().unwrap()[0].last.clone().map(|l| (l.role, l.state, l.text)).unwrap();
        let of = |role: &str, state: &str, text: &str| (role.to_string(), state.to_string(), text.to_string());
        s.add(&a.id, "user", "Name\nthree   colours.", "done", None).unwrap();
        assert_eq!(last(), of("user", "done", "Name three colours."));
        let answer = s.add(&a.id, "assistant", "", "answering", Some("small")).unwrap();
        assert_eq!(last(), of("assistant", "answering", ""));
        s.finish(&answer.id, "## Three\n\n- **Red**, as in [paint](https://paint.example/red)\n", None, "done", None, None).unwrap();
        let (_, state, text) = last();
        assert_eq!(state, "done");
        assert!(text.contains("Red") && text.contains("paint") && !text.contains(['*', '#', '[', '\n']) && !text.contains("https"), "{text}");
        let failed = s.add(&a.id, "assistant", "", "answering", Some("small")).unwrap();
        s.finish(&failed.id, "", None, "failed", Some("The disk is full."), None).unwrap();
        assert_eq!(last(), of("assistant", "failed", "The disk is full."));
        let code = s.add(&a.id, "assistant", "```\nls -l\n```", "done", Some("small")).unwrap();
        assert_eq!((last().2.contains("ls -l"), code.seq), (true, 4));
        s.add(&a.id, "user", &"word ".repeat(400), "done", None).unwrap();
        assert!(last().2.chars().count() <= 161);
    }

    #[test]
    fn a_session_keeps_what_was_said_in_order() {
        let s = fresh();
        let a = s.create(None, "small").unwrap();
        assert_eq!((a.title.as_str(), a.model.as_str(), a.messages), ("New session", "small", 0));
        let q = s.add(&a.id, "user", "Name three colours.", "done", None).unwrap();
        let r = s.add(&a.id, "assistant", "", "answering", Some("small")).unwrap();
        assert_eq!((q.seq, r.seq, r.state.as_str()), (1, 2, "answering"));
        let t = Timings { reused: 27, read: 25, written: 11, per_second: 235.5, took_ms: 62, ..Timings::default() };
        let done = s.finish(&r.id, "Red, blue, yellow.", Some("  "), "done", None, Some(&t)).unwrap();
        assert_eq!((done.content.as_str(), done.thought, done.state.as_str(), done.timings), ("Red, blue, yellow.", None, "done", Some(t)));
        let said = s.messages(&a.id).unwrap();
        assert_eq!(said.iter().map(|m| (m.role.as_str(), m.seq)).collect::<Vec<_>>(), [("user", 1), ("assistant", 2)]);
        assert_eq!(s.get(&a.id).unwrap().messages, 2);
    }

    #[test]
    fn sessions_are_listed_by_who_spoke_last_and_deleted_whole() {
        let s = fresh();
        let a = s.create(Some("First"), "small").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        let b = s.create(Some("  Second  "), "small").unwrap();
        assert_eq!(s.list().unwrap().iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["Second", "First"]);
        std::thread::sleep(std::time::Duration::from_millis(3));
        s.add(&a.id, "user", "hello", "done", None).unwrap();
        assert_eq!(s.list().unwrap()[0].id, a.id, "speaking in a session brings it to the top");

        assert_eq!(s.change(&b.id, Some("Renamed"), Some("big"), None).unwrap().model, "big");
        assert_eq!(b.thinking, "off", "a session starts with thinking off");
        assert_eq!(s.change(&b.id, None, None, Some("on")).unwrap().thinking, "on");
        s.delete(&a.id).unwrap();
        assert!(s.messages(&a.id).unwrap().is_empty(), "its messages go with it");
        assert!(matches!(s.get(&a.id), Err(Error::NotFound(_))));
        assert!(matches!(s.delete("nope"), Err(Error::NotFound(_))));
    }

    #[test]
    fn an_answer_cut_off_by_a_stop_of_demido_is_marked() {
        let s = fresh();
        let a = s.create(None, "small").unwrap();
        let r = s.add(&a.id, "assistant", "Half an ans", "answering", Some("small")).unwrap();
        assert_eq!(s.close_unfinished().unwrap(), 1);
        let after = s.message(&r.id).unwrap();
        assert_eq!((after.state.as_str(), after.content.as_str()), ("stopped", "Half an ans"));
        assert!(after.problem.unwrap().contains("Demido was stopped"));
    }

    #[test]
    fn an_account_stands_for_the_older_messages_and_goes_with_the_session() {
        let s = fresh();
        let a = s.create(None, "small").unwrap();
        for i in 0..6 {
            s.add(&a.id, if i % 2 == 0 { "user" } else { "assistant" }, &format!("message {i}"), "done", None).unwrap();
        }
        assert!(s.summaries(&a.id).unwrap().is_empty());
        s.summarise(&a.id, 2, "They greeted each other.", "asked", 900).unwrap();
        let later = s.summarise(&a.id, 4, "They greeted each other and agreed on a plan.", "auto", 1400).unwrap();
        let all = s.summaries(&a.id).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all.last(), Some(&later), "the last one is the one in force");
        // The messages themselves are all still there.
        assert_eq!(s.messages(&a.id).unwrap().len(), 6);
        s.delete(&a.id).unwrap();
        assert!(s.summaries(&a.id).unwrap().is_empty());
    }

    #[test]
    fn a_session_has_a_folder_a_level_and_the_changes_made_in_it() {
        let s = fresh();
        let a = s.create(None, "small").unwrap();
        assert_eq!((a.folder.as_deref(), a.permission.as_str()), (None, "balanced"), "no folder, and balanced, until the person says otherwise");
        assert_eq!(s.set_folder(&a.id, Some("/tmp/work")).unwrap().folder.as_deref(), Some("/tmp/work"));
        assert_eq!(s.set_permission(&a.id, "cautious").unwrap().permission, "cautious");
        assert_eq!(s.set_folder(&a.id, None).unwrap().folder, None);

        let made = s.add_change(&a.id, "m1", "new.md", None, Some(("--- /dev/null\n+++ b/new.md\n", "+1 −0"))).unwrap();
        let replaced = s.add_change(&a.id, "m1", "old.md", Some(b"as it was"), None).unwrap();
        assert_eq!((made.diff_stat.as_deref(), replaced.diff_stat.as_deref()), (Some("+1 −0"), None));
        assert_eq!(s.diff_of(&a.id, &made.id).unwrap().as_deref(), Some("--- /dev/null\n+++ b/new.md\n"));
        assert!(s.diff_of("another session", &made.id).is_err(), "a change is only shown in its own session");
        assert_eq!((made.created, replaced.created), (true, false));
        assert_eq!(s.changes(&a.id).unwrap(), vec![made.clone(), replaced.clone()]);
        assert_eq!(s.change_with_before(&replaced.id).unwrap().1.as_deref(), Some(b"as it was".as_slice()));
        assert_eq!(s.change_with_before(&made.id).unwrap().1, None);
        s.mark_undone(&made.id).unwrap();
        assert!(s.changes(&a.id).unwrap()[0].undone_at.is_some());
        s.delete(&a.id).unwrap();
        assert!(s.changes(&a.id).unwrap().is_empty(), "what was kept for undoing goes with the session");
    }

    #[test]
    fn work_is_split_into_tasks_and_sub_tasks_that_go_with_their_answer() {
        let s = fresh();
        let a = s.create(None, "small").unwrap();
        s.add(&a.id, "user", "Do three things.", "done", None).unwrap();
        let answer = s.add(&a.id, "assistant", "", "answering", Some("small")).unwrap();
        assert!(answer.steps.is_empty());
        let step = Step {
            tool: "calculate".into(),
            args: serde_json::json!({ "expression": "1+1" }),
            result: "2".into(),
            state: "done".into(),
            took_ms: 1,
            change: None,
            output: None,
            artifact: None,
            model_chose: None,
            picture: None,
            page: None,
            undo: None,
            outside: false,
            undone_at: None,
        };
        s.set_steps(&answer.id, std::slice::from_ref(&step)).unwrap();
        assert_eq!(s.message(&answer.id).unwrap().steps, vec![step.clone()]);

        let tasks = s.add_tasks(&a.id, &answer.id, None, &["Read the file".into(), " Add the hours ".into(), "Tell the total".into()]).unwrap();
        assert_eq!(
            tasks.iter().map(|t| (t.position, t.title.as_str(), t.state.as_str())).collect::<Vec<_>>(),
            [(1, "Read the file", "pending"), (2, "Add the hours", "pending"), (3, "Tell the total", "pending")]
        );
        let subs = s.add_tasks(&a.id, &answer.id, Some(&tasks[1].id), &["Find the numbers".into(), "Add them".into()]).unwrap();
        assert_eq!(subs.len(), 2);
        s.set_task(&tasks[0].id, "done", Some("It lists 3 h, 2 h and 4.5 h."), Some(std::slice::from_ref(&step))).unwrap();
        s.set_task(&tasks[1].id, "running", None, None).unwrap();
        // In order: each task of the first level, followed by its sub-tasks.
        let all = s.tasks_of(&answer.id).unwrap();
        assert_eq!(all.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Read the file", "Add the hours", "Find the numbers", "Add them", "Tell the total"]);
        assert_eq!((all[0].state.as_str(), all[0].result.as_deref(), all[0].steps.len()), ("done", Some("It lists 3 h, 2 h and 4.5 h."), 1));
        assert_eq!(s.tasks(&a.id).unwrap().len(), 5);
        // A task that was running when Demido stopped is marked.
        s.close_unfinished().unwrap();
        assert_eq!(s.tasks_of(&answer.id).unwrap()[1].state, "stopped");
        s.delete(&a.id).unwrap();
        assert!(s.tasks(&a.id).unwrap().is_empty(), "tasks go with their session");
    }

    #[test]
    fn a_title_is_the_first_line_cut_at_a_word() {
        assert_eq!(title_from("Fix the login bug"), "Fix the login bug");
        assert_eq!(title_from("\n\n  Plan my week  \nwith details"), "Plan my week");
        let long = title_from("Explain in great detail how a transformer model works, including attention and embeddings");
        assert!(long.chars().count() <= 61 && long.ends_with('…') && !long.contains("  "), "{long}");
        assert_eq!(title_from("   "), "New session");
    }
}
