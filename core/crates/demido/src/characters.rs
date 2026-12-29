//! `demido characters` (DECISIONS E8): the person's characters on the command line, through the running server, or
//! on the files when none runs; and in and out as files (character cards, E9).

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use demido_core::api::Core;
use demido_core::characters::{Character, NewCharacter, card};
use demido_core::paths::Paths;
use serde_json::{Value, json};

use crate::Server;

#[derive(Subcommand)]
pub(crate) enum CharactersCommand {
    /// The characters, by name.
    List {
        #[arg(long)]
        json: bool,
    },
    /// One character, with its instructions.
    Show {
        /// Its name, or its id.
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// Make a character.
    Add {
        name: String,
        #[command(flatten)]
        what: What,
    },
    /// Change a character: only what is given changes.
    Change {
        /// Its name, or its id.
        name: String,
        /// A new name.
        #[arg(long = "rename", value_name = "NAME")]
        rename: Option<String>,
        #[command(flatten)]
        what: What,
        /// Take its picture away.
        #[arg(long, conflicts_with = "picture")]
        no_picture: bool,
    },
    /// Delete a character. Its sessions stay, set to none.
    Delete { name: String },
    /// Write a character to a file: a character card (a PNG of its picture with the card in it, or the card's JSON).
    Export {
        name: String,
        /// Where: a file, or a folder for it. Default: here, named after the character.
        #[arg(long)]
        to: Option<PathBuf>,
    },
    /// Bring a character in from a file: a character card, Demido's or another app's, as a PNG or as JSON.
    Import { file: PathBuf },
}

#[derive(clap::Args, Default)]
pub(crate) struct What {
    /// What it is, in a few words.
    #[arg(long)]
    about: Option<String>,
    /// The model its sessions start with. An empty text: the one a new session would have.
    #[arg(long)]
    model: Option<String>,
    /// off, on, or one of the model's levels. An empty text: as the model does.
    #[arg(long)]
    thinking: Option<String>,
    /// How freely it picks its words, 0 to 2. A negative number: the model's own settings.
    #[arg(long)]
    temperature: Option<f64>,
    /// Its instructions, as text.
    #[arg(long, conflicts_with = "instructions_file")]
    instructions: Option<String>,
    /// Its instructions, read from a file.
    #[arg(long, value_name = "FILE")]
    instructions_file: Option<PathBuf>,
    /// One of voice mode's voices, by its id (2181, 1410, 1dd0 or 0a67; the Voice page plays each). An empty text: the
    /// one you chose for voice mode.
    #[arg(long)]
    voice: Option<String>,
    /// What it greets you with in a new session. An empty text: nothing.
    #[arg(long)]
    greeting: Option<String>,
    /// Something a session with it can begin with, a button there. Given again for each; they take the place of those it
    /// had. One empty text: none.
    #[arg(long = "starter", value_name = "TEXT")]
    starters: Vec<String>,
    /// The kinds of tools it may use, with commas between: files, commands, notes, web, browser, mail, chats, given, sums,
    /// sessions, schedules, apps, look, added. "none": no tools. "all": every one your settings allow, which it never
    /// goes beyond.
    #[arg(long, value_name = "KINDS")]
    tools: Option<String>,
    /// A picture: a PNG, JPEG, WebP or GIF file.
    #[arg(long, value_name = "FILE")]
    picture: Option<PathBuf>,
}

impl What {
    /// What a character becomes: `base`, with what was given in its place.
    fn onto(&self, base: NewCharacter) -> Result<NewCharacter> {
        let blank = |s: &Option<String>, was: Option<String>| match s {
            Some(v) if v.trim().is_empty() => None,
            Some(v) => Some(v.trim().to_string()),
            None => was,
        };
        let instructions = match (&self.instructions, &self.instructions_file) {
            (Some(text), _) => text.clone(),
            (None, Some(file)) => std::fs::read_to_string(file).with_context(|| format!("{} could not be read", file.display()))?,
            (None, None) => base.instructions.clone(),
        };
        Ok(NewCharacter {
            name: base.name,
            about: self.about.clone().unwrap_or(base.about),
            model: blank(&self.model, base.model),
            thinking: blank(&self.thinking, base.thinking),
            temperature: match self.temperature {
                Some(t) if t < 0.0 => None,
                Some(t) => Some(t),
                None => base.temperature,
            },
            instructions,
            voice: blank(&self.voice, base.voice),
            greeting: self.greeting.clone().unwrap_or(base.greeting),
            starters: if self.starters.is_empty() { base.starters } else { self.starters.clone() },
            tools: match self.tools.as_deref().map(str::trim) {
                Some("all") => None,
                Some("none") => Some(Vec::new()),
                Some(kinds) => Some(kinds.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect()),
                None => base.tools,
            },
        })
    }
}

fn as_new(c: &Character) -> NewCharacter {
    NewCharacter {
        name: c.name.clone(),
        about: c.about.clone(),
        model: c.model.clone(),
        thinking: c.thinking.clone(),
        temperature: c.temperature,
        instructions: c.instructions.clone(),
        voice: c.voice.clone(),
        greeting: c.greeting.clone(),
        starters: c.starters.clone(),
        tools: c.tools.clone(),
    }
}

/// Where characters are: the running server, or the files.
enum Place {
    Server(Server),
    Files(Box<Core>),
}

/// A character found by the server: by its id, its name, or the first letters of its id.
pub(crate) fn find(server: &Server, name: &str) -> Result<Value> {
    let all = server.get("/api/v1/characters")?;
    let list = all.as_array().cloned().unwrap_or_default();
    if let Some(found) = list.iter().find(|c| c["id"] == name || c["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name.trim()))) {
        return Ok(found.clone());
    }
    let starting: Vec<&Value> = list.iter().filter(|c| name.len() >= 4 && c["id"].as_str().is_some_and(|id| id.starts_with(name))).collect();
    match starting.as_slice() {
        [one] => Ok((*one).clone()),
        [] => bail!("There is no character \"{name}\": `demido characters` lists them."),
        _ => bail!("More than one character's id begins with \"{name}\": give more of it."),
    }
}

impl Place {
    fn open(paths: &Paths) -> Result<Self> {
        Ok(match Server::find(paths) {
            Some(server) => Self::Server(server),
            None => Self::Files(Box::new(Core::open(paths)?)),
        })
    }

    fn list(&self) -> Result<Vec<Character>> {
        match self {
            Self::Server(s) => Ok(serde_json::from_value(s.get("/api/v1/characters")?)?),
            Self::Files(c) => Ok(c.characters.list()?),
        }
    }

    fn find(&self, name: &str) -> Result<Character> {
        match self {
            Self::Server(s) => Ok(serde_json::from_value(find(s, name)?)?),
            Self::Files(c) => Ok(c.characters.find(name)?),
        }
    }

    fn create(&self, new: &NewCharacter) -> Result<Character> {
        match self {
            Self::Server(s) => Ok(serde_json::from_value(s.send("POST", "/api/v1/characters", Some(&serde_json::to_value(new_json(new))?))?)?),
            Self::Files(c) => Ok(c.characters.create(new)?),
        }
    }

    fn change(&self, id: &str, new: &NewCharacter) -> Result<Character> {
        match self {
            Self::Server(s) => Ok(serde_json::from_value(s.send("PUT", &format!("/api/v1/characters/{id}"), Some(&new_json(new)))?)?),
            Self::Files(c) => Ok(c.characters.change(id, new)?),
        }
    }

    fn delete(&self, id: &str) -> Result<()> {
        match self {
            Self::Server(s) => {
                s.send("DELETE", &format!("/api/v1/characters/{id}"), None)?;
            }
            Self::Files(c) => {
                c.characters.delete(id)?;
            }
        }
        Ok(())
    }

    fn set_picture(&self, id: &str, file: &std::path::Path) -> Result<()> {
        let bytes = std::fs::read(file).with_context(|| format!("{} could not be read", file.display()))?;
        let kind = demido_core::characters::picture_kind(&bytes).context("A character's picture is a PNG, JPEG, WebP or GIF.")?;
        match self {
            Self::Server(s) => {
                s.exchange("PUT", &format!("/api/v1/characters/{id}/picture"), Some((&bytes, kind)))?;
            }
            Self::Files(c) => {
                c.characters.set_picture(id, &bytes)?;
            }
        }
        Ok(())
    }

    fn remove_picture(&self, id: &str) -> Result<()> {
        match self {
            Self::Server(s) => {
                s.send("DELETE", &format!("/api/v1/characters/{id}/picture"), None)?;
            }
            Self::Files(c) => {
                c.characters.remove_picture(id)?;
            }
        }
        Ok(())
    }

    /// Its file: the bytes, and its name.
    fn export(&self, character: &Character) -> Result<(Vec<u8>, String)> {
        match self {
            Self::Server(s) => {
                let (bytes, kind, _) = s.exchange("GET", &format!("/api/v1/characters/{}/file", character.id), None)?;
                Ok((bytes, card::file_name(character, kind.starts_with("image/png"))))
            }
            Self::Files(c) => {
                let picture = c.characters.picture(&character.id)?;
                let (bytes, kind) = card::export(character, picture.as_ref())?;
                Ok((bytes, card::file_name(character, kind == "image/png")))
            }
        }
    }

    async fn import(&self, bytes: &[u8]) -> Result<(Character, Vec<String>)> {
        match self {
            Self::Server(s) => {
                let (answer, _, _) = s.exchange("POST", "/api/v1/characters/import", Some((bytes, "application/octet-stream")))?;
                let said: Value = serde_json::from_slice(&answer)?;
                let notes = said["notes"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(str::to_string)).collect();
                Ok((serde_json::from_value(said["character"].clone())?, notes))
            }
            Self::Files(c) => {
                let card::Brought { mut new, picture, mut notes } = card::import(bytes)?;
                let name = c.characters.free_name(&new.name)?;
                if name != new.name {
                    notes.push(format!("A character is called \"{}\" already: this one is \"{name}\".", new.name));
                    new.name = name;
                }
                if let Some(model) = new.model.clone() {
                    let here = match demido_core::providers::split(&model) {
                        Some(_) => c.providers.chosen_one(&model)?.is_some(),
                        None => c.engine.list().await.is_ok_and(|l| l.models.iter().any(|m| m.id == model)),
                    };
                    if !here {
                        notes.push(format!("Its model, {model}, is not here: its sessions start with the one a new session would have."));
                        new.model = None;
                        new.thinking = None;
                    }
                }
                let mut made = c.characters.create(&new)?;
                if let Some(picture) = picture {
                    made = c.characters.set_picture(&made.id, &picture)?;
                }
                Ok((made, notes))
            }
        }
    }
}

fn new_json(new: &NewCharacter) -> Value {
    json!({
        "name": new.name, "about": new.about, "model": new.model, "thinking": new.thinking, "temperature": new.temperature,
        "instructions": new.instructions, "voice": new.voice, "greeting": new.greeting, "starters": new.starters, "tools": new.tools,
    })
}

fn line(c: &Character) -> String {
    let mut facts = vec![c.model.clone().unwrap_or_else(|| "the default model".into())];
    if let Some(t) = c.temperature {
        facts.push(format!("temperature {t}"));
    }
    if let Some(t) = c.thinking.as_deref() {
        facts.push(format!("thinking {t}"));
    }
    if let Some(v) = c.voice.as_deref() {
        facts.push(format!("voice {v}"));
    }
    if c.picture.is_some() {
        facts.push("a picture".into());
    }
    if let Some(tools) = &c.tools {
        facts.push(if tools.is_empty() { "no tools".into() } else { format!("tools: {}", tools.join(", ")) });
    }
    format!("{:<24} {}{}", c.name, if c.about.is_empty() { String::new() } else { format!("{} · ", c.about) }, facts.join(", "))
}

/// `demido characters …`.
pub(crate) async fn run(paths: &Paths, command: CharactersCommand) -> Result<()> {
    let place = Place::open(paths)?;
    match command {
        CharactersCommand::List { json } => {
            let all = place.list()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&all)?);
            } else if all.is_empty() {
                println!("No character yet. Make one: demido characters add <name> --instructions \"…\"");
            } else {
                for c in &all {
                    println!("{}", line(c));
                }
            }
        }
        CharactersCommand::Show { name, json } => {
            let c = place.find(&name)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&c)?);
            } else {
                println!("{}\n", line(&c));
                println!("{}", if c.instructions.is_empty() { "(no instructions of its own)" } else { &c.instructions });
                if !c.greeting.is_empty() {
                    println!("\nIt greets you with: {}", c.greeting);
                }
                for starter in &c.starters {
                    println!("You can begin with: {starter}");
                }
            }
        }
        CharactersCommand::Add { name, what } => {
            let new = what.onto(NewCharacter { name, ..NewCharacter::default() })?;
            let made = place.create(&new)?;
            if let Some(picture) = &what.picture {
                place.set_picture(&made.id, picture)?;
            }
            println!("Made {}. Ask it: demido ask --character \"{}\" …", made.name, made.name);
        }
        CharactersCommand::Change { name, rename, what, no_picture } => {
            let c = place.find(&name)?;
            let mut new = what.onto(as_new(&c))?;
            if let Some(rename) = rename {
                new.name = rename;
            }
            let changed = place.change(&c.id, &new)?;
            if let Some(picture) = &what.picture {
                place.set_picture(&c.id, picture)?;
            }
            if no_picture {
                place.remove_picture(&c.id)?;
            }
            println!("Changed {}. Its sessions take it from their next answer on.", changed.name);
        }
        CharactersCommand::Delete { name } => {
            let c = place.find(&name)?;
            place.delete(&c.id)?;
            println!("Deleted {}. Its sessions stay, set to none.", c.name);
        }
        CharactersCommand::Export { name, to } => {
            let c = place.find(&name)?;
            let (bytes, file_name) = place.export(&c)?;
            let path = match to {
                Some(p) if p.is_dir() => p.join(&file_name),
                Some(p) => p,
                None => PathBuf::from(&file_name),
            };
            if path.exists() {
                bail!("{} is there already: give another place with --to.", path.display());
            }
            std::fs::write(&path, bytes)?;
            println!("Wrote {} to {}: a character card, which other chat apps read too.", c.name, path.display());
        }
        CharactersCommand::Import { file } => {
            let bytes = std::fs::read(&file).with_context(|| format!("{} could not be read", file.display()))?;
            let (made, notes) = place.import(&bytes).await?;
            println!("Brought in {}.", made.name);
            for note in notes {
                println!("  {note}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is not named stays as it was, and is sent with the rest: the server puts the whole of a character in its place.
    #[test]
    fn a_change_from_the_command_line_loses_nothing_of_a_character() {
        let had = || NewCharacter { name: "Mira".into(), greeting: "Shall we begin?".into(), starters: vec!["Test my verbs".into()], tools: Some(vec!["web".into()]), ..NewCharacter::default() };
        let sent = new_json(&What { about: Some("A tutor".into()), ..What::default() }.onto(had()).unwrap());
        assert_eq!((&sent["about"], &sent["greeting"], &sent["starters"], &sent["tools"]), (&json!("A tutor"), &json!("Shall we begin?"), &json!(["Test my verbs"]), &json!(["web"])));
        // Every part of a character is sent: one that is forgotten here would be emptied.
        assert_eq!(serde_json::from_value::<NewCharacter>(sent).unwrap().greeting, "Shall we begin?");
        let given = What { greeting: Some(String::new()), starters: vec!["Hello".into(), "Bye".into()], tools: Some("files, notes".into()), ..What::default() }.onto(had()).unwrap();
        assert_eq!((given.greeting.as_str(), given.starters.len(), given.tools), ("", 2, Some(vec!["files".to_string(), "notes".to_string()])));
        let kinds = |said: &str| What { tools: Some(said.into()), ..What::default() }.onto(had()).unwrap().tools;
        assert_eq!((kinds("all"), kinds("none")), (None, Some(Vec::new())));
    }
}
