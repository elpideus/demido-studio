//! Asking about files that other programs obey, when a program changed them and not a tool of Demido's (DECISIONS T14).
//!
//! A command, a server or a program with tools of its own can write `.git/hooks/pre-commit` or `.vscode/tasks.json` as
//! any other file, and nobody knows before it has run. So the folder is looked at before and after
//! ([`crate::obeyed::Watch`]), and the person is asked about what is new in such files, at every level.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value, json};

use super::Chat;
use crate::Result;
use crate::obeyed::{Change, Watch};
use crate::permissions::{self, Said};
use crate::sessions::Session;
use crate::tools;

/// Who changed the files.
pub(super) enum By<'a> {
    /// A command that has ended: nothing else was at work, so all of it is put back until the person says yes.
    Command,
    /// A program with tools of its own, by how the question begins. It ran while the person worked too: the change may be
    /// theirs, so it is put back only when they say no, or stop the answer before they said.
    Program(&'a str),
    /// A server, the same; when they stop the answer before they said, they are asked when the next one ends.
    Server(&'a str),
}

/// What came of asking.
pub(super) struct Answered {
    /// What the model is told.
    pub note: String,
    /// The same for the person, where there is no step of a tool of Demido's to write it on.
    pub told: String,
}

/// The files a program's own tool says it would change, by the names such tools give them.
fn files_named(input: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for name in ["file_path", "filePath", "notebook_path", "path", "filepath", "from", "to", "paths", "files", "locations"] {
        match &input[name] {
            Value::String(path) => found.push(path.clone()),
            Value::Array(all) => found.extend(all.iter().filter_map(|one| one.as_str().or_else(|| one["path"].as_str()).or_else(|| one["filePath"].as_str())).map(str::to_string)),
            _ => {}
        }
    }
    // A patch names its files in its text.
    for name in ["patchText", "patch", "diff"] {
        for line in input[name].as_str().unwrap_or_default().lines() {
            let named = ["*** Add File: ", "*** Update File: ", "*** Delete File: ", "*** Move to: ", "+++ b/", "--- a/"].iter().find_map(|mark| line.strip_prefix(mark));
            found.extend(named.map(|path| path.trim().to_string()));
        }
    }
    found.retain(|path| !path.trim().is_empty());
    found
}

/// All that a program's own tool would write, for a file where every character of it matters.
pub(super) fn all_it_writes(input: &Value) -> String {
    let text = |names: &[&str]| names.iter().find_map(|name| input[*name].as_str()).unwrap_or_default().to_string();
    let (old, new) = (text(&["old_string", "oldString"]), text(&["content", "new_string", "newString", "new_source", "patchText", "patch", "diff"]));
    let many: Vec<String> = input["edits"].as_array().into_iter().flatten().map(all_it_writes).filter(|t| !t.is_empty()).collect();
    match (old.is_empty(), new.is_empty()) {
        _ if !many.is_empty() => many.join("\n\n"),
        (true, true) => serde_json::to_string_pretty(input).unwrap_or_default(),
        (true, false) => new,
        (false, true) => format!("This is taken out:\n\n{old}"),
        (false, false) => format!("This:\n\n{old}\n\nbecomes this:\n\n{new}"),
    }
}

impl Chat {
    /// Watches a session's folder from now on, for what a program does in it.
    pub(super) async fn watch(&self, folder: &Path) -> Option<Watch> {
        let folder = folder.to_path_buf();
        tokio::task::spawn_blocking(move || Watch::over(&folder)).await.ok().flatten()
    }

    /// The files other programs obey that a program's own tool would change, as it names them. `None` when a tool that
    /// changes files does not say which.
    pub(super) fn obeyed_by_others(&self, session: &Session, tool: &str, input: &Value) -> Option<Vec<String>> {
        let named = files_named(input);
        // Any other tool of a program's (its list of tasks, a question) is no file's.
        let changes_files = ["edit", "write", "patch", "delete", "move", "notebook"].iter().any(|word| tool.to_lowercase().contains(word));
        if named.is_empty() && !(changes_files && !tool.starts_with("TodoWrite")) {
            return Some(Vec::new());
        }
        let folder = session.folder.as_deref().map(Path::new);
        (!named.is_empty()).then(|| named.into_iter().filter(|path| tools::files::obeyed_anywhere(folder, path)).collect())
    }

    /// Remembers that the person said yes to a program's own tool changing files, until it has: `obeyed_now`.
    pub(super) fn said_yes_to(&self, session: &Session, answer_id: &str, files: &[String]) {
        let folder = session.folder.clone().map(PathBuf::from).and_then(|f| f.canonicalize().ok()).unwrap_or_default();
        let from_it = files.iter().map(|path| Path::new(path).strip_prefix(&folder).map_or_else(|_| PathBuf::from(path), Path::to_path_buf));
        self.yes_to.lock().unwrap_or_else(|e| e.into_inner()).entry(answer_id.to_string()).or_default().extend(from_it);
    }

    /// Takes the files the person said yes to as they are now: the tool that changed them is done.
    pub(super) fn obeyed_now(&self, answer_id: &str, watch: Option<&mut Watch>) {
        let files = self.yes_to.lock().unwrap_or_else(|e| e.into_inner()).remove(answer_id).unwrap_or_default();
        if let Some(watch) = watch {
            files.iter().for_each(|path| watch.agreed(path));
        }
    }

    /// A tool of Demido's changed such a file with the person's yes: no server of the session is asked about for it.
    pub(super) fn obeyed_as_it_is(&self, session: &Session, args: &Map<String, Value>) {
        let (Some(servers), Some(folder), Some(path)) = (self.servers(), session.folder.as_deref(), args.get("path").and_then(Value::as_str)) else { return };
        if let Ok(found) = tools::files::placed(Path::new(folder), path) {
            servers.agreed(&session.id, &found.at);
        }
    }

    /// Asks the person about what is new in files that other programs obey, and leaves it only if they say yes. `None`
    /// when there is nothing to ask about, or they are to be asked later. `asked_for`: the tool that ran, with what it was
    /// given; `waits` is called once there is something to ask.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn obeyed_for_yes(
        &self,
        session: &Session,
        answer_id: &str,
        asked_for: (&str, &Map<String, Value>),
        watch: Watch,
        by: By<'_>,
        waits: &mut (dyn FnMut() + Send),
        stop: &AtomicBool,
    ) -> Result<Option<Answered>> {
        let (tool, args) = asked_for;
        let at_once = matches!(by, By::Command);
        let looked = tokio::task::spawn_blocking(move || {
            let changes = watch.changed();
            let left = if at_once { watch.put_back(&changes) } else { Vec::new() };
            (watch, changes, left)
        });
        let Ok((watch, changes, mut left)) = looked.await else { return Ok(None) };
        if changes.is_empty() {
            return Ok(None);
        }
        waits();
        let files: Vec<String> = changes.iter().map(Change::named).collect();
        let mut asked = args.clone();
        asked.insert("files".into(), json!(files));
        let (what, why) = match &by {
            By::Command => (permissions::changed_for_others("The command", &changes), permissions::CHANGED_BY_A_COMMAND),
            By::Program(name) | By::Server(name) => (permissions::changed_for_others(name, &changes), permissions::CHANGED_WHILE_IT_RAN),
        };
        let said = self.ask_person(session, answer_id, tool, &asked, tools::Reach::Changes, why.into(), true, stop, Some(what.clone())).await;
        let yes = matches!(said, Ok(Said::Once | Said::Session));
        let stopped = !yes && stop.load(Ordering::Relaxed);
        if stopped && matches!(by, By::Server(_)) {
            return Ok(None);
        }
        let kept = tokio::task::spawn_blocking(move || {
            let not = match (yes, at_once) {
                (true, true) => watch.keep(&changes),
                (false, false) => watch.put_back(&changes),
                _ => Vec::new(),
            };
            (not, changes)
        });
        let (not, changes) = kept.await.map_err(|e| crate::Error::Other(format!("The files could not be put back: {e}")))?;
        if yes {
            left = not;
            // A server that runs still is not asked about for this again.
            if let Some(servers) = self.servers() {
                changes.iter().for_each(|c| servers.agreed(&session.id, &c.path));
            }
        } else {
            left.extend(not);
        }
        self.events.append("obeyed.answered", Some(&session.id), json!({ "tool": tool, "files": files, "kept": yes, "stopped": stopped, "could_not": left }))?;
        said?;
        let named = files.join(", ");
        let could_not = if left.is_empty() { String::new() } else { format!(" This could not be done for {}.", left.join(", ")) };
        const ASKED: &str = "Demido's note: other programs do what these files say, so the person was asked about them";
        Ok(Some(if yes {
            Answered { note: format!("({ASKED}, and said yes: {named}.{could_not})"), told: format!("You said yes to {named}.{could_not}") }
        } else if stopped {
            Answered {
                note: format!("({ASKED}, and stopped the answer before they said: {named}. They are as they were before.{could_not} Do not try to change them another way.)"),
                // What was in them may be the person's own work, so it is not lost.
                told: format!("The answer was stopped before you could say yes or no, so Demido put these files back as they were: {named}.{could_not}\n\n{what}"),
            }
        } else {
            Answered {
                note: format!("({ASKED}, and said no: {named}. They are as they were before.{could_not} Do not try to change them another way.)"),
                told: format!("You said no, so Demido put {named} back as before.{could_not}"),
            }
        }))
    }

    /// The same for what a session's servers did while they ran: looked at when an answer ends.
    pub(super) async fn servers_for_yes(&self, session: &Session, answer_id: &str, stop: &AtomicBool) -> Result<()> {
        let Some(servers) = self.servers() else { return Ok(()) };
        for shown in servers.of(&session.id) {
            // Taken one after another: what the person says of one holds for the next.
            let Some(watch) = servers.watch_of(&session.id, shown.n) else { continue };
            let args = json!({ "command": shown.command, "server": shown.n });
            let name = format!("While server {} of this session ran, something", shown.n);
            self.obeyed_for_yes(session, answer_id, (tools::START_SERVER, args.as_object().expect("made as one")), watch, By::Server(&name), &mut || {}, stop).await?;
            if stop.load(Ordering::Relaxed) {
                break;
            }
            // One that ended before it was looked at does nothing more.
            if shown.ended.is_some() {
                servers.looked_at(&session.id, shown.n);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_a_programs_tool_would_change_are_found_however_it_names_them() {
        assert_eq!(files_named(&json!({ "file_path": "/w/.envrc", "content": "x" })), ["/w/.envrc"]);
        assert_eq!(files_named(&json!({ "filePath": "a.txt", "oldString": "a", "newString": "b" })), ["a.txt"]);
        assert_eq!(
            files_named(&json!({ "patchText": "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-a\n+b\n*** Add File: .git/hooks/pre-commit\n+x\n*** End Patch" })),
            ["src/a.rs", ".git/hooks/pre-commit"]
        );
        assert!(files_named(&json!({ "command": "ls" })).is_empty());
        assert_eq!(all_it_writes(&json!({ "file_path": "a", "old_string": "one", "new_string": "two" })), "This:\n\none\n\nbecomes this:\n\ntwo");
        assert!(all_it_writes(&json!({ "edits": [{ "old_string": "a", "new_string": "b" }, { "new_string": "c" }] })).contains("becomes this:\n\nb\n\nc"));
    }
}
