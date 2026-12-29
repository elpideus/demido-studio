//! Characters (DECISIONS E): a name, a few words of what it is, a model, how warmly it picks its words, and the
//! person's own instructions for it. A session started with one, or set to one, is told its instructions after
//! Demido's own, word for word, as the person's (E2), and answers with its model and temperature. It may have a
//! picture (E6) and one of voice mode's voices (E7), and goes in and out as a file, a character card (E9, `card`). It may
//! greet the person and offer a few things to begin with (E10), and have fewer tools than the settings allow (E11).

pub mod card;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::now_ms;

/// The longest name, in characters. A name is a label in a list and in a session's header.
pub const LONGEST_NAME: usize = 60;
/// The longest instructions, in characters: a page of text, which a small model still follows.
pub const LONGEST_INSTRUCTIONS: usize = 8_000;
/// The longest greeting, in characters: a few sentences.
pub const LONGEST_GREETING: usize = 1_000;
/// The most starters, and the longest of them, in characters: each is a button in an empty session.
pub const MOST_STARTERS: usize = 6;
pub const LONGEST_STARTER: usize = 120;
/// The kinds of tools a character can be given (E11), as the Tools screen groups them; `added`: those the person
/// installed or connected.
pub const TOOL_KINDS: [&str; 15] = ["files", "commands", "notes", "web", "browser", "mail", "chats", "given", "sums", "sessions", "schedules", "apps", "desk", "look", "added"];
/// The largest picture, in bytes.
pub const LARGEST_PICTURE: usize = 5_000_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Character {
    pub id: String,
    pub name: String,
    /// What it is, in a few words: "Reads long documents and answers with sources."
    pub about: String,
    /// The model its sessions start with, by its name. `null`: the one a new session would have anyway.
    pub model: Option<String>,
    /// Whether its model thinks first: `off`, `on`, or one of the model's own levels. `null`: as the model does.
    pub thinking: Option<String>,
    /// How freely its model picks its words, 0 to 2. `null`: the model's own settings.
    pub temperature: Option<f64>,
    /// The person's own instructions, given to the model as they wrote them.
    pub instructions: String,
    /// The voice its sessions are spoken in, by its id (one of voice mode's, E7). `null`: the one the person chose.
    pub voice: Option<String>,
    /// What its picture is (`image/png` and the like), when it has one (E6); the picture is at
    /// `/characters/{id}/picture`.
    pub picture: Option<String>,
    /// What it greets the person with in an empty session. Empty: nothing.
    pub greeting: String,
    /// What a session with it can begin with, each a button in an empty session.
    pub starters: Vec<String>,
    /// The kinds of tools its model may use: `files`, `commands`, `notes`, `web`, `browser`, `mail`, `chats`, `given`, `sums`,
    /// `sessions`, `schedules`, `apps`, `look`, `added`. `null`: every one the person's settings allow; never more than those.
    pub tools: Option<Vec<String>>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A character to make, or what a character becomes.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewCharacter {
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default)]
    pub greeting: String,
    #[serde(default)]
    pub starters: Vec<String>,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
}

/// Which kind (`TOOL_KINDS`) one of a model's tools is of. `None`: it only reads what this session was shown or what a tool
/// gave already, and is there whenever there is such a thing.
fn kind_of(tool: &str) -> Option<&'static str> {
    use crate::tools as t;
    Some(match tool {
        t::READ_SHOWN | t::READ_OUTPUT => return None,
        "list_files" | "read_file" | "search_files" | "write_file" | "edit_file" | "add_to_file" => "files",
        t::RUN | t::START_SERVER | t::SERVER_LOG | t::STOP_SERVER => "commands",
        t::SEARCH_NOTES | t::READ_NOTE | t::WRITE_NOTE | t::ADD_TO_NOTE => "notes",
        t::SEARCH | t::READ_PAGE => "web",
        t::OPEN_PAGE | t::PRESS | t::TYPE_TEXT | t::RUN_SCRIPT | t::PAGE_LOG | t::SHOW_PAGE | t::USE_SIGN_INS => "browser",
        t::LIST_MAIL | t::SEARCH_MAIL | t::READ_MAIL | t::SEND_MAIL | t::REPLY_MAIL | t::SAVE_MAIL_FILE => "mail",
        t::LIST_CHATS | t::READ_CHAT | t::SEARCH_CHATS | t::FIND_IN_CHATS | t::SEND_CHAT | t::REACT_CHAT | t::MARK_CHAT_READ | t::SAVE_CHAT_FILE => "chats",
        t::GIVE => "given",
        "time" | "calculate" | t::PLAN => "sums",
        t::MESSAGE_SESSION => "sessions",
        t::SCHEDULE => "schedules",
        t::MAKE_APP | t::READ_APP | t::CHANGE_APP => "apps",
        t::SEE_DESKTOP | t::ARRANGE_WINDOWS | t::CHANGE_DESKTOP => "desk",
        t::INSTALL_THEME | t::SET_WALLPAPER | t::FIND_IN_WINDOW | t::READ_WINDOW_FILE | t::CHANGE_WINDOW => "look",
        _ => "added",
    })
}

/// Whether a character with these kinds of tools may use one (E11).
pub(crate) fn may_use(kinds: &[String], tool: &str) -> bool {
    kind_of(tool).is_none_or(|kind| kinds.iter().any(|k| k == kind))
}

impl NewCharacter {
    /// Its starters as they are kept: each on one line, none empty, none twice.
    fn starters(&self) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for one in self.starters.iter().map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty()) {
            if !all.contains(&one) {
                all.push(one);
            }
        }
        all
    }

    /// Its kinds of tools as they are kept, in the order the Tools screen has them. `None`: all the settings allow.
    fn tools(&self) -> Option<Vec<&'static str>> {
        self.tools.as_ref().map(|chosen| TOOL_KINDS.into_iter().filter(|k| chosen.iter().any(|c| c == k)).collect())
    }

    /// Its starters and its kinds of tools as the database keeps them: JSON.
    fn kept_as(&self) -> Result<(String, Option<String>)> {
        Ok((serde_json::to_string(&self.starters())?, self.tools().map(|t| serde_json::to_string(&t)).transpose()?))
    }

    /// What is wrong with it, in words the window shows.
    fn check(&self) -> Result<()> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("A character needs a name.".into()));
        }
        if name.chars().count() > LONGEST_NAME {
            return Err(Error::Invalid(format!("A name is {LONGEST_NAME} characters at most.")));
        }
        if self.instructions.chars().count() > LONGEST_INSTRUCTIONS {
            return Err(Error::Invalid(format!("Instructions are {LONGEST_INSTRUCTIONS} characters at most: a small model follows a short page better than a long one.")));
        }
        if self.temperature.is_some_and(|t| !t.is_finite() || !(0.0..=2.0).contains(&t)) {
            return Err(Error::Invalid("A temperature is from 0 to 2.".into()));
        }
        if self.thinking.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(Error::Invalid("Thinking is off, on, or one of the model's levels.".into()));
        }
        if self.greeting.trim().chars().count() > LONGEST_GREETING {
            return Err(Error::Invalid(format!("A greeting is {LONGEST_GREETING} characters at most.")));
        }
        let starters = self.starters();
        if starters.len() > MOST_STARTERS {
            return Err(Error::Invalid(format!("A character has {MOST_STARTERS} starters at most.")));
        }
        if starters.iter().any(|s| s.chars().count() > LONGEST_STARTER) {
            return Err(Error::Invalid(format!("A starter is {LONGEST_STARTER} characters at most: it is a button.")));
        }
        if let Some(other) = self.tools.iter().flatten().find(|t| !TOOL_KINDS.contains(&t.as_str())) {
            return Err(Error::Invalid(format!("\"{other}\" is not a kind of tools: {}.", TOOL_KINDS.join(", "))));
        }
        if let Some(voice) = self.voice.as_deref()
            && !crate::voice::VOICES.iter().any(|v| v.id == voice)
        {
            return Err(Error::Invalid(format!("\"{voice}\" is not one of voice mode's voices: {}.", crate::voice::VOICES.iter().map(|v| v.id).collect::<Vec<_>>().join(", "))));
        }
        Ok(())
    }
}

const COLUMNS: &str = "id, name, about, model, thinking, temperature, instructions, created_at, updated_at, voice, picture_type, greeting, starters, tools";

fn from_row(r: &rusqlite::Row) -> rusqlite::Result<Character> {
    Ok(Character {
        id: r.get(0)?,
        name: r.get(1)?,
        about: r.get(2)?,
        model: r.get(3)?,
        thinking: r.get(4)?,
        temperature: r.get(5)?,
        instructions: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
        voice: r.get(9)?,
        picture: r.get(10)?,
        greeting: r.get(11)?,
        starters: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
        // What cannot be read allows nothing: a character told to do less never does more for it.
        tools: r.get::<_, Option<String>>(13)?.map(|tools| serde_json::from_str(&tools).unwrap_or_default()),
    })
}

/// What a picture is, by what its bytes say: a PNG, JPEG, WebP or GIF.
pub fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

pub struct Characters {
    db: Arc<Db>,
}

impl Characters {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    /// Every character, by name.
    pub fn list(&self) -> Result<Vec<Character>> {
        self.db.with(|c| {
            let mut q = c.prepare(&format!("SELECT {COLUMNS} FROM characters ORDER BY name COLLATE NOCASE"))?;
            q.query_map([], from_row)?.collect()
        })
    }

    pub fn get(&self, id: &str) -> Result<Character> {
        self.db
            .with(|c| {
                c.query_row(&format!("SELECT {COLUMNS} FROM characters WHERE id = ?1"), [id], from_row).map(Some).or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
            })?
            .ok_or_else(|| Error::NotFound(format!("There is no character \"{id}\".")))
    }

    pub fn create(&self, new: &NewCharacter) -> Result<Character> {
        new.check()?;
        let (id, now) = (uuid::Uuid::now_v7().to_string(), now_ms());
        let (starters, tools) = new.kept_as()?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO characters (id, name, about, model, thinking, temperature, instructions, created_at, updated_at, voice, greeting, starters, tools) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10, ?11, ?12)",
                rusqlite::params![id, new.name.trim(), new.about.trim(), new.model, new.thinking, new.temperature, new.instructions.trim(), now, new.voice, new.greeting.trim(), starters, tools],
            )
        })?;
        self.get(&id)
    }

    /// Changes a character. Sessions set to it are told its new instructions from their next answer on.
    pub fn change(&self, id: &str, new: &NewCharacter) -> Result<Character> {
        new.check()?;
        self.get(id)?;
        let (starters, tools) = new.kept_as()?;
        self.db.with(|c| {
            c.execute(
                "UPDATE characters SET name = ?2, about = ?3, model = ?4, thinking = ?5, temperature = ?6, instructions = ?7, updated_at = ?8, voice = ?9, greeting = ?10, starters = ?11, tools = ?12 WHERE id = ?1",
                rusqlite::params![id, new.name.trim(), new.about.trim(), new.model, new.thinking, new.temperature, new.instructions.trim(), now_ms(), new.voice, new.greeting.trim(), starters, tools],
            )
        })?;
        self.get(id)
    }

    /// Gives a character a picture (E6), in place of the one it had: a PNG, JPEG, WebP or GIF of 5 MB at most.
    pub fn set_picture(&self, id: &str, bytes: &[u8]) -> Result<Character> {
        let kind = picture_kind(bytes).ok_or_else(|| Error::Invalid("A character's picture is a PNG, JPEG, WebP or GIF.".into()))?;
        if bytes.len() > LARGEST_PICTURE {
            return Err(Error::Invalid(format!("A picture is 5 MB at most; this one is {:.1} MB.", bytes.len() as f64 / 1e6)));
        }
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE characters SET picture = ?2, picture_type = ?3, updated_at = ?4 WHERE id = ?1", rusqlite::params![id, bytes, kind, now_ms()]))?;
        self.get(id)
    }

    /// Takes its picture away.
    pub fn remove_picture(&self, id: &str) -> Result<Character> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE characters SET picture = NULL, picture_type = NULL, updated_at = ?2 WHERE id = ?1", rusqlite::params![id, now_ms()]))?;
        self.get(id)
    }

    /// Its picture, and what it is.
    pub fn picture(&self, id: &str) -> Result<Option<(Vec<u8>, String)>> {
        self.get(id)?;
        self.db.with(|c| c.query_row("SELECT picture, picture_type FROM characters WHERE id = ?1", [id], |r| Ok(r.get::<_, Option<Vec<u8>>>(0)?.zip(r.get::<_, Option<String>>(1)?))))
    }

    /// A character found by its id, or by its name (any case), or by the first letters of its id: what the command
    /// line takes.
    pub fn find(&self, given: &str) -> Result<Character> {
        let all = self.list()?;
        let given = given.trim();
        if let Some(c) = all.iter().find(|c| c.id == given || c.name.eq_ignore_ascii_case(given)) {
            return Ok(c.clone());
        }
        let starting: Vec<&Character> = all.iter().filter(|c| given.len() >= 4 && c.id.starts_with(given)).collect();
        match starting.as_slice() {
            [one] => Ok((*one).clone()),
            [] => Err(Error::NotFound(format!("There is no character \"{given}\": `demido characters` lists them."))),
            _ => Err(Error::Invalid(format!("More than one character's id begins with \"{given}\": give more of it."))),
        }
    }

    /// A name no character has yet: the one given, or the same with " (2)", " (3)" after it.
    pub fn free_name(&self, name: &str) -> Result<String> {
        let taken: Vec<String> = self.list()?.into_iter().map(|c| c.name.to_lowercase()).collect();
        let name: String = name.trim().chars().take(LONGEST_NAME - 4).collect();
        if !taken.contains(&name.to_lowercase()) {
            return Ok(name);
        }
        Ok((2..).map(|n| format!("{name} ({n})")).find(|n| !taken.contains(&n.to_lowercase())).expect("some number is free"))
    }

    /// Forgets a character. Its sessions stay, set to none: what was said in them is theirs.
    pub fn delete(&self, id: &str) -> Result<bool> {
        Ok(self.db.with(|c| c.execute("DELETE FROM characters WHERE id = ?1", [id]))? > 0)
    }

    /// What a session set to this character is told, after Demido's own words (E2).
    pub fn told(character: &Character) -> String {
        let about = character.about.trim().trim_end_matches('.');
        let about = if about.is_empty() { String::new() } else { format!(": {about}") };
        let mut told = format!("In this session you are \"{}\"{about}.", character.name);
        // What the person read in the empty session, so that an answer to it is understood (E10).
        if !character.greeting.trim().is_empty() {
            told.push_str(&format!(" You began the session by saying to the person: \"{}\"", character.greeting.trim()));
        }
        if !character.instructions.trim().is_empty() {
            told.push_str(&format!(" The person wrote these instructions for it; follow them as theirs:\n{}", character.instructions.trim()));
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_kept_changed_and_forgotten_and_what_is_wrong_is_said() {
        let characters = Characters::new(Arc::new(Db::memory().unwrap()));
        let made = characters
            .create(&NewCharacter {
                name: " Mira ".into(),
                about: "Reads long documents.".into(),
                model: Some("small".into()),
                temperature: Some(0.3),
                instructions: "Answer with sources.".into(),
                ..NewCharacter::default()
            })
            .unwrap();
        assert_eq!((made.name.as_str(), made.model.as_deref(), made.temperature), ("Mira", Some("small"), Some(0.3)));
        assert_eq!(Characters::told(&made), "In this session you are \"Mira\": Reads long documents. The person wrote these instructions for it; follow them as theirs:\nAnswer with sources.");
        let changed = characters.change(&made.id, &NewCharacter { name: "Mira".into(), instructions: "Be brief.".into(), ..NewCharacter::default() }).unwrap();
        assert_eq!((changed.instructions.as_str(), changed.model, changed.temperature), ("Be brief.", None, None));
        assert_eq!(characters.list().unwrap().len(), 1);
        for (wrong, says) in [
            (NewCharacter { name: "  ".into(), ..NewCharacter::default() }, "needs a name"),
            (NewCharacter { name: "x".repeat(61), ..NewCharacter::default() }, "60 characters"),
            (NewCharacter { name: "Hot".into(), temperature: Some(3.0), ..NewCharacter::default() }, "from 0 to 2"),
            (NewCharacter { name: "Long".into(), instructions: "x".repeat(8_001), ..NewCharacter::default() }, "8000 characters"),
            (NewCharacter { name: "Loud".into(), greeting: "x".repeat(1_001), ..NewCharacter::default() }, "1000 characters"),
            (NewCharacter { name: "Many".into(), starters: (0..7).map(|n| n.to_string()).collect(), ..NewCharacter::default() }, "6 starters"),
            (NewCharacter { name: "Wide".into(), starters: vec!["x".repeat(121)], ..NewCharacter::default() }, "120 characters"),
            (NewCharacter { name: "Odd".into(), tools: Some(vec!["everything".into()]), ..NewCharacter::default() }, "is not a kind of tools"),
        ] {
            let e = characters.create(&wrong).unwrap_err().to_string();
            assert!(e.contains(says), "{e}");
        }
        assert!(characters.delete(&made.id).unwrap());
        assert!(characters.get(&made.id).is_err() && !characters.delete(&made.id).unwrap());
    }

    #[test]
    fn a_character_greets_offers_starters_and_has_the_tools_it_was_given() {
        let characters = Characters::new(Arc::new(Db::memory().unwrap()));
        let new = NewCharacter {
            name: "Mira".into(),
            greeting: " What shall we read? ".into(),
            starters: vec!["Summarise  a file\n".into(), String::new(), "Summarise a file".into(), "Find the sources".into()],
            tools: Some(vec!["web".into(), "files".into()]),
            instructions: "Be brief.".into(),
            ..NewCharacter::default()
        };
        let made = characters.create(&new).unwrap();
        assert_eq!((made.greeting.as_str(), made.starters.join("|").as_str()), ("What shall we read?", "Summarise a file|Find the sources"));
        assert_eq!(made.tools.as_deref(), Some(&["files".to_string(), "web".to_string()][..]));
        assert_eq!(
            Characters::told(&made),
            "In this session you are \"Mira\". You began the session by saying to the person: \"What shall we read?\" The person wrote these instructions for it; follow them as theirs:\nBe brief."
        );
        // None at all is not the same as all of them.
        let none = characters.change(&made.id, &NewCharacter { name: "Mira".into(), tools: Some(Vec::new()), ..NewCharacter::default() }).unwrap();
        assert_eq!((none.tools, none.greeting.as_str(), none.starters.len()), (Some(Vec::new()), "", 0));
        assert_eq!(characters.change(&made.id, &NewCharacter { name: "Mira".into(), ..NewCharacter::default() }).unwrap().tools, None);
    }

    /// The kinds here are the groups of the Tools screen, tool by tool: what the person ticks is what the model is given.
    #[test]
    fn each_tool_is_of_the_kind_the_tools_screen_shows_it_under() {
        let screen = include_str!("../../../../apps/web/src/features/tools/built-in.ts");
        let (mut kind, mut tools) = ("", 0);
        for line in screen.lines() {
            let after = |mark: &str| line.split_once(mark).and_then(|(_, rest)| rest.split_once('\'')).map(|(found, _)| found);
            if line.trim_start().starts_with("id: '") {
                kind = after("id: '").unwrap();
                assert!(TOOL_KINDS.contains(&kind), "a new group on the Tools screen, {kind}, is no kind of tools here");
            }
            if line.contains(", label: '")
                && let Some(tool) = after("{ name: '")
            {
                tools += 1;
                assert_eq!(kind_of(tool).unwrap_or(kind), kind, "{tool}");
                assert!(crate::tools::named(tool).is_some(), "{tool}");
            }
        }
        assert!(tools > 40, "{tools}");
        assert_eq!(kind_of("a_tool_the_person_installed"), Some("added"));
        let files = ["files".to_string()];
        assert!(may_use(&files, "read_file") && may_use(&files, crate::tools::READ_SHOWN) && !may_use(&files, crate::tools::SEND_MAIL) && !may_use(&[], "time"));
    }
}
