//! Demido's own tools in a program's session (DECISIONS U40): Claude Code and OpenCode run their own loop with their
//! own tools, and are given Demido's as MCP tools of the per-turn server that already asks the person for them (U17).
//! What a program cannot do by itself, because it is Demido's: an app in its dock, its wallpaper, the person's notes.
//! Each runs as in Demido's own sessions, under Demido's rules for the session's level: an app that asks for more is
//! asked for every time; at Cautious everything is asked for; a note changed can be undone.

use serde_json::{Map, Value, json};

use super::Chat;
use super::program::Live;
use crate::permissions::{self, Answers, Level, SAID_NO, Said, Use};
use crate::tools::{self, Kind, Reach, Tool};

/// Demido's tools a program's session is given, when this Demido has what they need.
pub(crate) const FOR_PROGRAMS: [&str; 14] = [
    tools::MAKE_APP,
    tools::READ_APP,
    tools::CHANGE_APP,
    tools::SET_WALLPAPER,
    tools::SEARCH_NOTES,
    tools::READ_NOTE,
    tools::WRITE_NOTE,
    tools::ADD_TO_NOTE,
    tools::FIND_IN_WINDOW,
    tools::READ_WINDOW_FILE,
    tools::CHANGE_WINDOW,
    tools::SEE_DESKTOP,
    tools::ARRANGE_WINDOWS,
    tools::CHANGE_DESKTOP,
];

/// What a program is told of them, after Demido's way of answering.
pub(crate) const TOLD: &str = " Demido's own tools are yours too, as the MCP server \"demido\": make_app, read_app and change_app for an app in Demido's dock (an app is made with make_app, never as a file in the folder), set_wallpaper for Demido's wallpaper, search_notes, read_note, write_note and add_to_note for the person's notes, and find_in_window, read_window_file and change_window to change Demido's own window while it runs (its code is not a folder you have: it is changed only through these). Use them when the person asks for something in Demido.";

/// The same, of the desktop's tools: only in an answer to someone at a window of Demido (I42).
pub(crate) const TOLD_DESK: &str = " The person is at Demido's window now: see_desktop, arrange_windows and change_desktop open, move and close the windows of Demido they have there, when they ask.";

/// One tool's arguments as a JSON schema, for a program.
fn schema(tool: &Tool) -> Value {
    let mut properties = Map::new();
    for a in tool.args {
        let mut p = match a.kind {
            Kind::Text => json!({ "type": "string" }),
            Kind::Whole => json!({ "type": "integer" }),
            Kind::List => json!({ "type": "array", "items": { "type": "string" } }),
            Kind::Given(_) => json!({}),
        };
        let about = match (tool.name, a.name) {
            (_, "page") => Some(super::apps::PAGE_IS.to_string()),
            (_, "icon") => Some(format!("One of: {}.", crate::apps::ICONS.join(", "))),
            (_, "asks") => Some("What it asks Demido for, only what it needs: storage, models, sessions, notify, network.".into()),
            (_, "sites") => Some("With network: the sites it reaches, by name, as api.example.org.".into()),
            (_, "app") => Some("The app's name.".into()),
            (tools::CHANGE_WINDOW, "path") | (tools::READ_WINDOW_FILE, "path") => Some("A file of the window, as find_in_window names it: src/....".into()),
            (tools::CHANGE_WINDOW, "said") => Some("The person's words that asked for this change, as they wrote them.".into()),
            (tools::CHANGE_WINDOW, "find") => Some("The exact text to find in the file as it is now (once), without line numbers.".into()),
            (tools::CHANGE_WINDOW, "replace") => Some("What to put in its place.".into()),
            (tools::CHANGE_WINDOW, "text") => Some("The whole new file, instead of find and replace.".into()),
            (tools::CHANGE_WINDOW, "summary") => Some("What you changed, in a sentence, for the person.".into()),
            (tools::ARRANGE_WINDOWS, "windows") => Some("Each a name, a colon and a place.".into()),
            (tools::FIND_IN_WINDOW, "in") => Some("A folder or file to look in, as src/features/files.".into()),
            _ => None,
        };
        if let Some(about) = about {
            p["description"] = json!(about);
        }
        properties.insert(a.name.into(), p);
    }
    let needed: Vec<&str> = tool.args.iter().filter(|a| !a.optional).map(|a| a.name).collect();
    json!({ "type": "object", "properties": properties, "required": needed })
}

impl Chat {
    /// Whether this Demido has what a tool for programs needs, in the turn's session.
    fn has_for_programs(&self, name: &str, live: Option<&Live>) -> bool {
        // As in Demido's own sessions: none that the session's character was not given (E11).
        if live.and_then(|l| self.character_of(&l.session)).and_then(|c| c.tools).is_some_and(|kinds| !crate::characters::may_use(&kinds, name)) {
            return false;
        }
        // And none that the person switched off, everywhere or in this session (C27).
        let on = match live {
            Some(l) => self.switched_on(&l.session.id)(name),
            None => self.packages().is_none_or(|p| p.off().is_ok_and(|off| !p.is_off(name, &off))),
        };
        if !on {
            return false;
        }
        match name {
            tools::FIND_IN_WINDOW | tools::READ_WINDOW_FILE | tools::CHANGE_WINDOW => live.is_some_and(|l| l.session.schedule_id.is_none()) && self.adapt().is_some_and(|a| a.source().is_some()),
            tools::MAKE_APP | tools::READ_APP | tools::CHANGE_APP => self.apps.is_some(),
            tools::SET_WALLPAPER => self.wallpapers.is_some(),
            tools::SEE_DESKTOP | tools::ARRANGE_WINDOWS | tools::CHANGE_DESKTOP => live.is_some_and(|l| self.at_a_window(&l.session)),
            _ => self.notes_vault().is_some(),
        }
    }

    /// Demido's tools as a program sees them in the turn a token names (any turn: `None`): MCP tools, each with its
    /// schema.
    pub fn program_tools(&self, token: Option<&str>) -> Vec<Value> {
        let live = token.and_then(|t| self.live_turn(t));
        FOR_PROGRAMS
            .iter()
            .filter(|n| self.has_for_programs(n, live.as_ref()))
            .filter_map(|n| tools::named(n))
            .map(|t| json!({ "name": t.name, "description": t.does, "inputSchema": schema(t) }))
            .collect()
    }

    /// Whether one of Demido's tools a program uses may go ahead, as in Demido's own sessions (`permissions::decide`):
    /// says whether the person was asked, on the step the program shows for it. Where the model would decide, at Smart,
    /// the person does: Demido cannot ask a model that is in the middle of its program's own loop.
    async fn program_may(&self, live: &Live, name: &str, args: &Map<String, Value>) -> std::result::Result<bool, String> {
        let steps = live.steps.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let so_far = self.so_far(&live.session, &steps).map_err(|e| e.to_string())?;
        let level = Level::from(&live.session.permission).unwrap_or(Level::Cautious);
        let obeyed = self.obeyed(&live.session, name, args);
        let decided = permissions::decide(&Use { obeyed, ..Use::plain(level, name, args, &so_far) });
        if decided.answers == Answers::Nobody || decided.once_done || (!decided.once_only && self.granted(&live.session.id, name)) {
            return Ok(false);
        }
        let why = if decided.answers == Answers::TheModel { permissions::asked_instead(&decided.why) } else { decided.why };
        let at = live.step_of(name);
        live.mark(self, at, "waiting", None);
        let reach = tools::named(name).map_or(Reach::Changes, |t| t.reach);
        let what = obeyed.then(|| permissions::what_whole(name, args, |_| false));
        let said = self.ask_person(&live.session, &live.answer, name, args, reach, why, decided.once_only, &live.stop, what).await.unwrap_or(Said::No);
        let yes = said != Said::No;
        live.mark(self, at, if yes { "running" } else { "refused" }, (!yes).then_some(SAID_NO));
        if yes { Ok(true) } else { Err(SAID_NO.into()) }
    }

    /// One of Demido's tools, used by a program in the turn the token names. Its words for the program, and whether it
    /// failed.
    pub async fn program_tool(&self, token: &str, name: &str, args: Value) -> (String, bool) {
        let Some(live) = self.live_turn(token) else { return ("Demido has no turn for this request any more: it ended or was stopped.".into(), true) };
        if !FOR_PROGRAMS.contains(&name) || !self.has_for_programs(name, Some(&live)) {
            return (format!("Demido has no tool \"{name}\" here."), true);
        }
        let mut args = args.as_object().cloned().unwrap_or_default();
        let session = live.session.clone();
        let text = |args: &Map<String, Value>, k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let done: std::result::Result<String, String> = match name {
            tools::MAKE_APP | tools::CHANGE_APP => {
                async {
                    let (app, needs, new, id) = self.app_from(name, &args)?;
                    // Looked at by Demido's code; a model looks at it from the Apps window when the person asks.
                    let looked = crate::apps::review::by_code(&app);
                    args.insert("app_name".into(), app["name"].clone());
                    args.insert("icon".into(), app["icon"].clone());
                    args.insert("needs".into(), json!(needs));
                    args.insert("new_needs".into(), json!(new));
                    args.insert("needs_said".into(), json!(new.iter().map(|n| crate::apps::said(n)).collect::<Vec<_>>()));
                    args.insert("audit".into(), serde_json::to_value(&looked).map_err(|e| e.to_string())?);
                    let asked = self.program_may(&live, name, &args).await?;
                    let store = self.apps().ok_or("there are no apps here")?;
                    let more: &[String] = if asked { &new } else { &[] };
                    let kept = match &id {
                        None => store.add(&app, more, &format!("made in the session \"{}\"", session.title)),
                        Some(id) => store.change(id, &app, more),
                    }
                    .map_err(|e| e.to_string())?;
                    let _ = self.events.append(
                        if id.is_none() { "app.added" } else { "app.changed" },
                        Some(&kept.id),
                        json!({ "app": kept.id, "name": kept.name, "version": kept.version, "session": session.id }),
                    );
                    let granted = if kept.granted.is_empty() { "nothing of Demido's".to_string() } else { kept.granted.iter().map(|g| crate::apps::said(g)).collect::<Vec<_>>().join("; ") };
                    Ok(format!(
                        "{} \"{}\" (version {}): it is in Demido's dock, and in its Apps window. It may use: {granted}. {} The person can go back to an earlier version there.",
                        if id.is_none() { "Made the app" } else { "Changed the app" },
                        kept.name,
                        kept.version,
                        looked.told()
                    ))
                }
                .await
            }
            tools::READ_APP => self.app_read(&text(&args, "app")),
            tools::FIND_IN_WINDOW | tools::READ_WINDOW_FILE => self.window_read(name, &args, &session.id),
            tools::CHANGE_WINDOW => {
                async {
                    // Only for what the person asked in this session (I22). Kept as a draft: the person is asked about
                    // all of it when the program has ended (`window_for_yes`).
                    let so_far = self.so_far(&session, &[]).map_err(|e| e.to_string())?;
                    let p = self.window_change(&args, &so_far.lately, &session.id)?;
                    self.program_may(&live, name, &args).await?;
                    self.window_changed(&p, &args, &session.model, &session.id)
                }
                .await
            }
            tools::SET_WALLPAPER => {
                async {
                    self.program_may(&live, name, &args).await?;
                    // A picture's address is read only when the person gave it.
                    let given: Vec<String> = self.so_far(&session, &[]).map_err(|e| e.to_string())?.by_the_person.into_iter().collect();
                    let (value, said) = self.wallpaper_for(&session, &text(&args, "wallpaper"), &given).await?;
                    let before = self.settings.value::<String>(crate::wallpaper::SETTING).unwrap_or_else(|_| "theme".into());
                    self.settings.set(crate::wallpaper::SETTING, json!(value)).map_err(|e| e.to_string())?;
                    let _ = self.events.append("wallpaper.changed_by_model", Some(&session.id), json!({ "from": before, "to": value, "said": said }));
                    Ok(format!("The wallpaper is now {said}. The person can undo it with one press, or choose another in Settings, under Appearance."))
                }
                .await
            }
            tools::SEE_DESKTOP | tools::ARRANGE_WINDOWS | tools::CHANGE_DESKTOP => {
                async {
                    self.program_may(&live, name, &args).await?;
                    let used = self.use_desk(&session, name, &args).await;
                    if let Some(undo) = used.undo {
                        live.set_undo(self, live.step_of(name), undo);
                    }
                    used.outcome
                }
                .await
            }
            _ => {
                async {
                    self.program_may(&live, name, &args).await?;
                    let done = self.note_tool(name, &args, &[])?;
                    // A note changed is kept as a change of this turn, to be undone as a file's.
                    if let Some(made) = done.changed {
                        let after = self.file_of_change(session.folder.as_deref().map(std::path::Path::new), &made.path).and_then(|p| std::fs::read(p).ok());
                        let shown = tools::diff::of_file(&made.path, made.before.as_deref(), after.as_deref());
                        if let Ok(change) = self.sessions.add_change(&session.id, &live.answer, &made.path, made.before.as_deref(), Some((shown.text.as_str(), &shown.stat()))) {
                            live.set_change(self, live.step_of(name), &change.id);
                        }
                    }
                    Ok(done.gave)
                }
                .await
            }
        };
        match done {
            Ok(text) => (self.hide(&text), false),
            Err(why) => (self.hide(&why), true),
        }
    }
}
