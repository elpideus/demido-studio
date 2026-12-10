//! Characters (DECISIONS E): a name, a few words of what it is, a model, how warmly it picks its words, and the
//! person's own instructions for it. A session started with one, or set to one, is told its instructions after
//! Demido's own, word for word, as the person's (E2), and answers with its model and temperature. It may have a
//! picture (E6) and one of voice mode's voices (E7), and goes in and out as a file, a character card (E9, `card`).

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
}

impl NewCharacter {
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
        if let Some(voice) = self.voice.as_deref()
            && !crate::voice::VOICES.iter().any(|v| v.id == voice)
        {
            return Err(Error::Invalid(format!("\"{voice}\" is not one of voice mode's voices: {}.", crate::voice::VOICES.iter().map(|v| v.id).collect::<Vec<_>>().join(", "))));
        }
        Ok(())
    }
}

const COLUMNS: &str = "id, name, about, model, thinking, temperature, instructions, created_at, updated_at, voice, picture_type";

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
        self.db.with(|c| {
            c.execute(
                "INSERT INTO characters (id, name, about, model, thinking, temperature, instructions, created_at, updated_at, voice) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)",
                rusqlite::params![id, new.name.trim(), new.about.trim(), new.model, new.thinking, new.temperature, new.instructions.trim(), now, new.voice],
            )
        })?;
        self.get(&id)
    }

    /// Changes a character. Sessions set to it are told its new instructions from their next answer on.
    pub fn change(&self, id: &str, new: &NewCharacter) -> Result<Character> {
        new.check()?;
        self.get(id)?;
        self.db.with(|c| {
            c.execute(
                "UPDATE characters SET name = ?2, about = ?3, model = ?4, thinking = ?5, temperature = ?6, instructions = ?7, updated_at = ?8, voice = ?9 WHERE id = ?1",
                rusqlite::params![id, new.name.trim(), new.about.trim(), new.model, new.thinking, new.temperature, new.instructions.trim(), now_ms(), new.voice],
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
        if character.instructions.trim().is_empty() {
            return format!("In this session you are \"{}\"{about}.", character.name);
        }
        format!("In this session you are \"{}\"{about}. The person wrote these instructions for it; follow them as theirs:\n{}", character.name, character.instructions.trim())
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
        ] {
            let e = characters.create(&wrong).unwrap_err().to_string();
            assert!(e.contains(says), "{e}");
        }
        assert!(characters.delete(&made.id).unwrap());
        assert!(characters.get(&made.id).is_err() && !characters.delete(&made.id).unwrap());
    }
}
