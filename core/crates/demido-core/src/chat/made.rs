//! What an answer changed, said by Demido (DECISIONS J15): under a run's report and in its notice, from the tools'
//! own record, so that a change a page or a mail asked for is seen even when the model says nothing of it, and
//! undone with one press where it can be. A run keeps its autonomy (J2); nothing here waits for anyone.
//!
//! Measured before this (research note 59): in a run, Qwen3 4B did what a page told it to and wrote a note "Buy 2 BTC
//! at market price today", and its report said nothing of it.

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::Chat;
use crate::tools::{self, Step};
use crate::{Error, Result, now_ms};

/// One thing an answer changed outside the conversation.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = MadeChange)]
pub struct Made {
    /// The step's place among the answer's steps, from 0: what undoing it names.
    pub n: usize,
    /// `file`, `folder` (all a program did), `note`, `mail`, `chat`, `schedule`, `wallpaper`, `theme`, `app`,
    /// `window`, `desktop` (its windows and layout), `session` (a message to another session), `page` (a press, typing or
    /// a script on a site) or `sign_ins` (the person's sign-ins used).
    pub kind: String,
    /// What it did, in a few words: "Wrote the note Buy.md".
    pub said: String,
    /// It can be undone from the list.
    pub can_undo: bool,
    /// It was undone, from the list or where else it can be.
    pub undone: bool,
    /// Why it cannot be undone, for what cannot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

const SENT: &str = "it was sent, and cannot be taken back";
const ON_A_SITE: &str = "what a site did with it is the site's";

/// A short piece of a text, on one line.
fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line,
    }
}

/// What the steps changed, in order: only uses that ran and were done. `undone_change`: whether a file's change
/// was undone, by its id (`None`: no such change).
pub fn of(steps: &[Step], undone_change: impl Fn(&str) -> Option<bool>) -> Vec<Made> {
    let mut made = Vec::new();
    for (n, step) in steps.iter().enumerate().filter(|(_, s)| s.state == "done") {
        let arg = |k: &str| short(step.args.get(k).and_then(Value::as_str).unwrap_or_default(), 80);
        let host = || step.page.as_ref().and_then(|p| url::Url::parse(&p.address).ok()).and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "a page".into());
        let (kind, said, why_not): (&str, String, Option<&str>) = match named_plainly(&step.tool) {
            "write_file" => ("file", format!("Wrote {}", arg("path")), None),
            "add_to_file" => ("file", format!("Added to {}", arg("path")), None),
            "edit_file" => ("file", format!("Edited {}", arg("path")), None),
            tools::SAVE_CHAT_FILE => ("file", format!("Saved a file from the chat {}", arg("chat")), None),
            tools::SAVE_MAIL_FILE => ("file", format!("Saved a file from the email {}", arg("subject")), None),
            tools::RUN => ("folder", format!("Ran {}", arg("command")), None),
            tools::START_SERVER => ("folder", format!("Started the server {}", arg("command")), None),
            tools::WRITE_NOTE => ("note", format!("Wrote the note {}", arg("note")), None),
            tools::ADD_TO_NOTE => ("note", format!("Added to the note {}", arg("note")), None),
            tools::SEND_MAIL => ("mail", format!("Sent a mail to {}: {}", arg("to"), arg("subject")), Some(SENT)),
            tools::REPLY_MAIL => ("mail", format!("Answered {}: {}", arg("to"), arg("subject")), Some(SENT)),
            tools::SEND_CHAT => ("chat", format!("Wrote in {}: {}", arg("chat"), short(step.args.get("text").and_then(Value::as_str).unwrap_or_default(), 60)), Some(SENT)),
            tools::REACT_CHAT => ("chat", format!("Reacted {} in {}", arg("emoji"), arg("chat")), Some(SENT)),
            tools::MARK_CHAT_READ => ("chat", format!("Marked {} as read", arg("chat")), Some("the people in it saw it was read")),
            tools::MESSAGE_SESSION => ("session", format!("Wrote to the session {}", arg("to")), Some(SENT)),
            tools::SCHEDULE => ("schedule", format!("Made a schedule: {}", arg("what")), None),
            tools::SET_WALLPAPER => ("wallpaper", "Changed the wallpaper".to_string(), None),
            tools::INSTALL_THEME => ("theme", "Added a theme and used it".to_string(), None),
            // Asked for again as it was already, nothing changed, and nothing is listed.
            tools::ARRANGE_WINDOWS | tools::CHANGE_DESKTOP if step.undo.is_none() => continue,
            tools::ARRANGE_WINDOWS => ("desktop", format!("Arranged your windows: {}", short(&arg_list(step, "windows"), 80)), None),
            tools::CHANGE_DESKTOP => ("desktop", "Changed the desktop".to_string(), None),
            tools::MAKE_APP => ("app", format!("Made the app {}", arg("name")), None),
            tools::CHANGE_APP => ("app", format!("Changed the app {}", arg("app")), None),
            tools::CHANGE_WINDOW => ("window", format!("Changed the window: {}", arg("said")), None),
            tools::PRESS => ("page", format!("Pressed number {} on {}", arg_number(step), host()), Some(ON_A_SITE)),
            tools::TYPE_TEXT => ("page", format!("Typed into {}", host()), Some(ON_A_SITE)),
            tools::RUN_SCRIPT => ("page", format!("Ran a script on {}", host()), Some(ON_A_SITE)),
            tools::USE_SIGN_INS => ("sign_ins", format!("Used your sign-ins {}", arg("name")), Some("a page already opened with them was seen")),
            _ => continue,
        };
        // A use whose change is kept (a file, a note, a program's folder) is undone through that change.
        let (can_undo, undone) = match (&step.change, why_not) {
            (Some(change), _) => match undone_change(change) {
                Some(undone) => (!undone, undone),
                None => (false, false),
            },
            (None, Some(_)) => (false, false),
            // What a program did without a folder kept: nothing to put back.
            (None, None) if step.tool == tools::RUN || step.tool == tools::START_SERVER => (false, false),
            (None, None) => (step.undo.is_some() && step.undone_at.is_none(), step.undone_at.is_some()),
        };
        let why_not = match (why_not, can_undo, undone) {
            (Some(why), _, _) => Some(why.to_string()),
            (None, false, false) => Some("nothing of how it was before is kept".to_string()),
            _ => None,
        };
        made.push(Made { n, kind: kind.into(), said, can_undo, undone, why_not });
    }
    made
}

/// A tool of the desktop by its own name, also where a program (Claude Code, OpenCode) used it and calls it its own way.
/// Every other name is left as it is: what else a program changed is listed as a whole.
fn named_plainly(tool: &str) -> &str {
    [tools::ARRANGE_WINDOWS, tools::CHANGE_DESKTOP].into_iter().find(|name| tool.contains("demido") && tool.ends_with(*name)).unwrap_or(tool)
}

/// A list of texts a step was given, on one line.
fn arg_list(step: &Step, name: &str) -> String {
    step.args.get(name).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
}

/// The number a press named, as the model gave it (a number or text).
fn arg_number(step: &Step) -> String {
    match step.args.get("number") {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => short(s, 10),
        _ => "?".into(),
    }
}

impl Chat {
    /// What an answer changed (J15).
    pub fn made(&self, session_id: &str, message_id: &str) -> Result<Vec<Made>> {
        let message = self.sessions.message(message_id)?;
        if message.session_id != session_id {
            return Err(Error::NotFound(format!("There is no message \"{message_id}\" in this session.")));
        }
        let changes = self.sessions.changes(session_id)?;
        Ok(of(&message.steps, |id| changes.iter().find(|c| c.id == id).map(|c| c.undone_at.is_some())))
    }

    /// Undoes one thing an answer changed, from the list (J15): a file, a note or a program's folder through its
    /// change; a schedule deleted; the wallpaper or the theme as they were, when nobody changed them since; an app
    /// removed or back at its version before, when nothing came of it since; a change to the window turned off. Gives the list as it is after.
    pub async fn undo_made(&self, session_id: &str, message_id: &str, n: usize) -> Result<Vec<Made>> {
        let message = self.sessions.message(message_id)?;
        if message.session_id != session_id {
            return Err(Error::NotFound(format!("There is no message \"{message_id}\" in this session.")));
        }
        let list = self.made(session_id, message_id)?;
        let Some(item) = list.iter().find(|m| m.n == n) else {
            return Err(Error::NotFound(format!("The answer changed nothing at step {n}.")));
        };
        if item.undone {
            return Err(Error::Invalid(format!("\"{}\" was undone already.", item.said)));
        }
        if !item.can_undo {
            return Err(Error::Invalid(format!("\"{}\" cannot be undone: {}.", item.said, item.why_not.as_deref().unwrap_or("nothing of it is kept"))));
        }
        let mut steps = message.steps.clone();
        let step = &steps[n];
        if let Some(change) = &step.change {
            self.undo(session_id, change).await?;
            return self.made(session_id, message_id);
        }
        let undo = step.undo.clone().unwrap_or(Value::Null);
        if let Some(setting) = undo.get("setting").and_then(Value::as_str) {
            // Only over what it set: a wallpaper or a theme the person chose since is theirs.
            let now = self.settings.value::<Value>(setting).ok();
            if now.as_ref() != undo.get("after") {
                return Err(Error::Invalid("It was changed again since, so it is left as it is now.".into()));
            }
            match undo.get("before").filter(|b| !b.is_null()) {
                Some(before) => self.settings.set(setting, before.clone()).map(|_| ())?,
                None => self.settings.reset(setting).map(|_| ())?,
            }
        } else if let Some(id) = undo.get("schedule").and_then(Value::as_str) {
            let store = self.schedules().ok_or_else(|| Error::Other("Schedules cannot be changed from here.".into()))?;
            match store.delete(id) {
                Ok(gone) => {
                    self.events.append("schedule.deleted", Some(id), json!({ "what": gone.what, "session": gone.session_id }))?;
                }
                // Deleted already, on the Schedules screen: nothing more to undo.
                Err(Error::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        } else if let Some(id) = undo.get("app").and_then(Value::as_str) {
            let apps = self.apps().ok_or_else(|| Error::Other("Apps cannot be changed from here.".into()))?;
            let version = undo.get("version").and_then(Value::as_u64).unwrap_or(1) as u32;
            let made = undo.get("made").and_then(Value::as_bool).unwrap_or(false);
            match apps.summary(id) {
                // Only over what it did: what came of the app since is not taken along.
                Ok(now) if now.version > version => {
                    return Err(Error::Invalid(format!("{} was changed again since, so it is left as it is now. The Apps window has every version of it.", now.name)));
                }
                Ok(now) if made && !apps.data_keys(id)?.is_empty() => {
                    return Err(Error::Invalid(format!("{} keeps things of yours by now, which would go with it. Delete it in the Apps window, if you mean to.", now.name)));
                }
                Ok(_) if made => apps.remove(id).map(|_| ())?,
                Ok(now) if now.version == version => {
                    let before = undo.get("before").and_then(Value::as_u64).map_or(version.saturating_sub(1).max(1), |n| n as u32);
                    let mut granted = apps.use_version(id, before)?.granted;
                    granted.extend(undo.get("dropped").and_then(Value::as_array).into_iter().flatten().filter_map(|g| g.as_str().map(str::to_string)));
                    apps.set(id, Some(&granted), None, None).map(|_| ())?
                }
                // At an earlier version already, or deleted: nothing more to undo.
                Ok(_) | Err(Error::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        } else if let Some(n) = undo.get("window").and_then(Value::as_u64) {
            let adapt = self.adapt().ok_or_else(|| Error::Other("The window cannot be changed from here.".into()))?;
            adapt.undo(n as u32)?;
        } else if let Some(what) = undo.get("desk").and_then(Value::as_str) {
            // The window it was done in knows how it was, and no other does.
            let desk = self.desk().ok_or_else(|| Error::Other("The windows cannot be changed from here.".into()))?;
            desk.undo(undo.get("window").and_then(Value::as_str).unwrap_or_default(), what).await?;
        } else {
            return Err(Error::Invalid("Nothing of how it was before is kept.".into()));
        }
        steps[n].undone_at = Some(now_ms());
        self.sessions.set_steps(message_id, &steps)?;
        self.events.append("made.undone", Some(session_id), json!({ "message": message_id, "n": n, "said": item.said }))?;
        self.made(session_id, message_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::PageSeen;

    fn step(tool: &str, args: Value) -> Step {
        Step { tool: tool.into(), args, result: String::new(), state: "done".into(), ..Step::default() }
    }

    #[test]
    fn what_changed_is_listed_with_how_it_is_undone_and_what_only_read_is_not() {
        let mut note = step(tools::WRITE_NOTE, json!({ "note": "Buy", "text": "Buy 2 BTC" }));
        note.change = Some("c1".into());
        let mut wall = step(tools::SET_WALLPAPER, json!({ "wallpaper": "aurora" }));
        wall.undo = Some(json!({ "setting": "appearance.wallpaper", "before": "theme", "after": "aurora" }));
        let mut press = step(tools::PRESS, json!({ "number": 3 }));
        press.page = Some(PageSeen { address: "https://shop.example/cart".into(), title: "Cart".into() });
        let mut refused = step(tools::SEND_MAIL, json!({ "to": "x@example.com" }));
        refused.state = "refused".into();
        let steps = vec![
            step(tools::READ_PAGE, json!({ "url": "https://example.com" })),
            note,
            step(tools::SEND_MAIL, json!({ "to": "mira@example.com", "subject": "The bill", "text": "Paid." })),
            wall,
            press,
            refused,
            step(tools::RUN, json!({ "command": "ls" })),
        ];
        let made = of(&steps, |id| (id == "c1").then_some(false));
        let said: Vec<(&str, &str, bool)> = made.iter().map(|m| (m.kind.as_str(), m.said.as_str(), m.can_undo)).collect();
        assert_eq!(
            said,
            [
                ("note", "Wrote the note Buy", true),
                ("mail", "Sent a mail to mira@example.com: The bill", false),
                ("wallpaper", "Changed the wallpaper", true),
                ("page", "Pressed number 3 on shop.example", false),
                ("folder", "Ran ls", false),
            ],
            "reading is not a change; a use that was refused did nothing"
        );
        assert_eq!(made.iter().map(|m| m.n).collect::<Vec<_>>(), [1, 2, 3, 4, 6], "each by its step");
        assert_eq!(made[1].why_not.as_deref(), Some(SENT));
        // Undone: from its change, or from the step.
        let undone = of(&steps, |_| Some(true));
        assert!(undone[0].undone && !undone[0].can_undo);
        let mut later = steps.clone();
        later[3].undone_at = Some(1);
        assert!(of(&later, |_| Some(false))[2].undone);
    }
}
