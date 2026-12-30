//! The person's notes as a model's memory (DECISIONS I11, research note 44): the vault the setting `notes.vault` names
//! (Demido's own by default), searched, read and written by four tools. Reading a note is as reading a file of the
//! session's folder; writing one is a change that can be undone, kept as the session's file changes are, by the
//! note's path marked with its vault (`vault:<id>/<path>`).

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::Chat;
use crate::places::Place;
use crate::tools::{self, Done, Step, files::Changed};
use crate::vaults::Vaults;

/// The longest note a model is given whole; past it, its start, and a word that it goes on.
const MOST_READ: usize = 24_000;
/// The largest note a model writes.
const MOST_WRITTEN: usize = 256 * 1024;
/// How a change to a note names it: its vault and its path.
pub(crate) const MARK: &str = "vault:";

impl Chat {
    /// The same, with the places and vaults, so that a model can use the person's notes (DECISIONS I11) and a change
    /// to one can be undone.
    pub fn with_vaults(mut self, vaults: Arc<Vaults>) -> Self {
        self.vaults = Some(vaults);
        self
    }

    /// The vault models use, when the person has one for them.
    pub(crate) fn notes_vault(&self) -> Option<(Arc<Vaults>, Place)> {
        let vaults = self.vaults.as_ref()?;
        let id = self.settings.value::<String>("notes.vault").ok()?;
        let id = id.trim();
        if id.is_empty() {
            return None;
        }
        let place = vaults.places().get(id).ok().filter(|p| p.kind == "vault" && !p.missing)?;
        Some((vaults.clone(), place))
    }

    /// Where a changed file is: a note of a vault (`vault:<id>/<path>`), or a file of the session's folder.
    pub(crate) fn file_of_change(&self, folder: Option<&std::path::Path>, path: &str) -> Option<PathBuf> {
        match path.strip_prefix(MARK) {
            Some(rest) => {
                let (id, rel) = rest.split_once('/')?;
                let place = self.vaults.as_ref()?.places().get(id).ok()?;
                tools::files::inside(std::path::Path::new(&place.path), rel).ok()
            }
            None => folder.and_then(|f| tools::files::inside(f, path).ok()),
        }
    }

    /// Puts a note back as it was before a change to it (`vault:<id>/<path>`).
    pub(crate) fn put_note_back(&self, path: &str, before: Option<Vec<u8>>) -> std::result::Result<(), String> {
        let rest = path.strip_prefix(MARK).ok_or("not a note")?;
        let (id, rel) = rest.split_once('/').ok_or("not a note")?;
        let vaults = self.vaults.as_ref().ok_or("Demido has no vaults here")?;
        let place = vaults.places().get(id).map_err(|e| e.to_string())?;
        tools::files::put_back(std::path::Path::new(&place.path), &Changed { path: rel.to_string(), before })?;
        vaults.refresh(&place.id, &[rel.to_string()]);
        self.events.tell("place.changed", Some(&place.id), serde_json::json!({ "paths": [rel] }));
        Ok(())
    }

    /// Whether the note a model would write is one that other programs obey (T14): a vault may be one that another
    /// assistant works in, and `CLAUDE.md` tells it what to do.
    pub(crate) fn obeyed_note(&self, note: &str) -> bool {
        let Some((vaults, place)) = self.notes_vault() else { return false };
        let named = note.trim().trim_start_matches("[[").trim_end_matches("]]").trim();
        let Ok(index) = vaults.index(&place) else { return true };
        let index = index.read().unwrap_or_else(|e| e.into_inner());
        let path = index.resolve(named, "").filter(|p| p.to_lowercase().ends_with(".md")).unwrap_or_else(|| index.would_be(named, ""));
        tools::files::obeyed(std::path::Path::new(&place.path), &path)
    }

    /// Uses one of the note tools.
    pub(crate) fn note_tool(&self, tool: &str, args: &Map<String, Value>, steps: &[Step]) -> std::result::Result<Done, String> {
        let (vaults, place) = self.notes_vault().ok_or("the person has no vault for models (Settings, Tools, Notes for models)")?;
        let root = PathBuf::from(&place.path);
        let index = vaults.index(&place).map_err(|e| e.to_string())?;
        let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        // A note by what the model called it: its name, its path, with or without `.md`, or `[[its name]]`.
        let named = text("note").trim_start_matches("[[").trim_end_matches("]]").trim().to_string();
        let found = |i: &crate::vaults::Index| (!named.is_empty()).then(|| i.resolve(&named, "")).flatten().filter(|p| p.to_lowercase().ends_with(".md"));
        match tool {
            tools::SEARCH_NOTES => {
                let words = text("words");
                if words.is_empty() {
                    return Err("say what to search the notes for".into());
                }
                let found = index.read().unwrap_or_else(|e| e.into_inner()).search(&words, 8);
                if found.is_empty() {
                    return Ok(Done { gave: format!("No note in \"{}\" holds that.", place.name), changed: None });
                }
                let mut out = format!("Notes in \"{}\" that hold it, the best first:\n", place.name);
                for f in found {
                    out.push_str(&format!("\n- {} ({})", f.title, f.path));
                    for l in f.lines {
                        out.push_str(&format!("\n  line {}: {}", l.line, l.text));
                    }
                }
                Ok(Done { gave: tools::clean(&out), changed: None })
            }
            tools::READ_NOTE => {
                let path =
                    found(&index.read().unwrap_or_else(|e| e.into_inner())).ok_or_else(|| format!("there is no note \"{named}\" in \"{}\". search_notes finds notes by their words", place.name))?;
                let note = tools::files::placed(&root, &path)?;
                let body = note.folder.read(&note.at).map_err(|e| format!("\"{path}\" cannot be read: {e}"))?;
                let body = crate::folder::letters::text_of(&body);
                let cut = body.char_indices().nth(MOST_READ).map(|(at, _)| at);
                let shown = cut.map_or(body.as_str(), |at| &body[..at]);
                let more = if cut.is_some() { "\n\n(The note goes on; this is its start.)" } else { "" };
                Ok(Done { gave: tools::clean(&format!("The note \"{path}\":\n\n{shown}{more}")), changed: None })
            }
            tools::WRITE_NOTE | tools::ADD_TO_NOTE => {
                if named.is_empty() || named.contains(['#', '|', '^', '[', ']']) {
                    return Err("give the note a name without # | ^ [ or ]".into());
                }
                let body = args.get("text").and_then(Value::as_str).unwrap_or_default();
                if body.len() > MOST_WRITTEN {
                    return Err("that is more than a note written here can hold (256 KB)".into());
                }
                let (path, there) = {
                    let i = index.read().unwrap_or_else(|e| e.into_inner());
                    match found(&i) {
                        Some(p) => (p, true),
                        None => (i.would_be(&named, ""), false),
                    }
                };
                if path.split('/').any(|part| part.starts_with('.')) {
                    return Err("that is in a hidden folder of the vault, where notes are not written".into());
                }
                // One that is there and cannot be read is not an empty one: it is not written over.
                let before = if there {
                    let note = tools::files::placed(&root, &path)?;
                    Some(note.folder.read(&note.at).map_err(|e| format!("\"{path}\" cannot be read, so it is left as it is: {e}"))?)
                } else {
                    None
                };
                // A note that has text is replaced whole only once it was read in this request: as write_file.
                if tool == tools::WRITE_NOTE
                    && before.as_ref().is_some_and(|b| !b.is_empty())
                    && !steps.iter().any(|s| s.tool == tools::READ_NOTE && s.state == "done" && s.result.starts_with(&format!("The note \"{path}\"")))
                {
                    return Err(format!(
                        "the note \"{path}\" already has text, and write_note would replace all of it. To add to its end, use add_to_note. To replace it, read it first with read_note"
                    ));
                }
                // Of a long one it was shown the start: the rest would be gone.
                if tool == tools::WRITE_NOTE && before.as_deref().is_some_and(|b| crate::folder::letters::text_of(b).chars().count() > MOST_READ) {
                    return Err(format!("the note \"{path}\" is longer than what read_note shows of it, so it is not replaced whole: the rest would be lost. add_to_note adds to its end"));
                }
                let written = if tool == tools::ADD_TO_NOTE {
                    let old = before.as_deref().map(crate::folder::letters::text_of).unwrap_or_default();
                    let sep = if old.is_empty() || old.ends_with("\n\n") || old.ends_with("\n\r\n") {
                        ""
                    } else if old.ends_with('\n') {
                        "\n"
                    } else {
                        "\n\n"
                    };
                    format!("{old}{sep}{}\n", body.trim_end())
                } else {
                    format!("{}\n", body.trim_end())
                };
                // Over what was read a moment ago, and as that is written: its letters, its line ends.
                match &before {
                    Some(b) => crate::folder::save(&root, &path, written.as_bytes(), &crate::folder::version_of(b)).map(|_| ()),
                    None => crate::folder::put(&root, &path, written.as_bytes(), false).map(|_| ()),
                }
                .map_err(|e| e.to_string())?;
                vaults.refresh(&place.id, std::slice::from_ref(&path));
                self.events.tell("place.changed", Some(&place.id), serde_json::json!({ "paths": [path] }));
                let did = if tool == tools::ADD_TO_NOTE {
                    "Added to"
                } else if there {
                    "Replaced"
                } else {
                    "Made"
                };
                Ok(Done {
                    gave: format!("{did} the note \"{path}\" in \"{}\". The person sees it in their vault, and can undo it.", place.name),
                    changed: Some(Changed { path: format!("{MARK}{}/{path}", place.id), before }),
                })
            }
            other => Err(format!("{other} is not one of the note tools")),
        }
    }
}
