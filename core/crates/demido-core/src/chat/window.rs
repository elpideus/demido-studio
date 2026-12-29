//! Demido's own window, found, read and changed by a model when the person asks (DECISIONS I21 to I23). Each edit is
//! worked out and checked (`window_change`), and kept in a draft that nothing uses (`window_changed`). When the work is
//! done the person is asked about all of it, once, in Demido's own loop and in a program's session alike
//! (`window_for_yes`): their yes puts it in the window, with Undo, and nothing else does.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value, json};

use super::Chat;
use crate::Result;
use crate::adapt::{Edit, Prepared, they_said};
use crate::permissions::{self, Level, SAID_NO, Said, Use};
use crate::sessions::Session;
use crate::tools::{self, Step};

/// What a model is told when the words it gives are not the person's (I22).
const NOT_THEIR_WORDS: &str = "Demido's window is changed only when the person asks for it: give in said the whole sentence of theirs that asks for this change, as they wrote it, from their last message or the one before. If they did not ask for a change to the window, do not make one.";

const COULD_NOT_BE_USED: &str = "The person said yes, but the change could not be used";

/// Whether a step changed the window, in Demido's own loop or as a program names the same tool.
fn changed_the_window(step: &Step) -> bool {
    step.tool == tools::CHANGE_WINDOW || (step.tool.contains("demido") && step.tool.ends_with(tools::CHANGE_WINDOW))
}

/// Said of each edit, by which the steps of one change are found again once the person has answered.
fn is_ready(n: u32) -> String {
    format!("is ready (change {n}, for ")
}

/// How many lines a change adds and takes away, as people say it.
fn lines_said(added: usize, removed: usize) -> String {
    let lines = |n: usize| if n == 1 { "1 line".to_string() } else { format!("{n} lines") };
    match (added, removed) {
        (a, 0) => format!("{} added", lines(a)),
        (0, r) => format!("{} taken away", lines(r)),
        (a, r) => format!("{} added, {r} taken away", lines(a)),
    }
}

/// What Demido's code found in a change, for the model that made it.
fn read_as(review: &crate::themes::audit::Audit) -> String {
    if review.demido.is_empty() {
        "Demido's own reading of it found nothing that touches how Demido asks the person, reaches outside Demido, or hides what it does.".into()
    } else {
        format!("Demido's own reading of it found: {}.", review.demido.iter().map(|f| format!("{} ({})", f.what, f.rule)).collect::<Vec<_>>().join("; "))
    }
}

fn text<'a>(args: &'a Map<String, Value>, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or_default()
}

impl Chat {
    /// An edit of a file of the window, worked out from what a model gave and checked: only for what the person
    /// asked in their last messages (`lately`), and only when it compiles.
    pub(super) fn window_change(&self, args: &Map<String, Value>, lately: &[String], session: &str) -> std::result::Result<Prepared, String> {
        let adapt = self.adapt().ok_or("Demido's window cannot be changed here")?;
        let said = text(args, "said").trim();
        if !they_said(said, lately) {
            return Err(NOT_THEIR_WORDS.into());
        }
        let find = text(args, "find");
        let edit = if find.is_empty() {
            let whole = text(args, "text");
            if whole.trim().is_empty() {
                return Err("Give the exact text to find and what to put in its place, or the whole new file.".into());
            }
            Edit::Whole(whole.to_string())
        } else {
            Edit::Find { find: find.to_string(), replace: text(args, "replace").to_string() }
        };
        adapt.prepare(text(args, "path"), edit, session)
    }

    /// Keeps an edit worked out by `window_change` in the session's draft: what the model is told.
    pub(super) fn window_changed(&self, p: &Prepared, args: &Map<String, Value>, model: &str, session: &str) -> std::result::Result<String, String> {
        let adapt = self.adapt().ok_or("Demido's window cannot be changed here")?;
        let c = adapt.commit(p, text(args, "said"), text(args, "summary"), model, session)?;
        Ok(format!(
            "The edit of {} {}\"{}\"{}). Nothing of it shows yet: when you have made every edit it needs, Demido shows the person all of them and asks for their yes, once. So do not say that the window is changed. {}",
            p.path,
            is_ready(c.n),
            tools::clean(&c.said),
            if c.files.len() > 1 { format!(", which is {} files by now", c.files.len()) } else { String::new() },
            tools::clean(&read_as(&p.review))
        ))
    }

    /// Asks the person about everything the session changed in the window for this answer, once, and does as they say:
    /// their yes puts it in the window, and anything else leaves the window as it is. At every level, since the window
    /// runs with all the person can do (I23). What came of it is written on the steps that made the change, so that a
    /// model that answers after this says what is so. Nothing changed: nothing is asked.
    pub(super) async fn window_for_yes(&self, session: &Session, answer_id: &str, stop: &AtomicBool) -> Result<()> {
        let Some(adapt) = self.adapt() else { return Ok(()) };
        let Some(whole) = adapt.to_ask(&session.id) else {
            // Edits that took one another back.
            adapt.set_aside(&session.id, "Its edits came to nothing in the end.")?;
            return Ok(());
        };
        let c = &whole.change;
        let args = json!({
            "path": c.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join(", "),
            "said": c.said,
            "summary": c.summary,
            "lines": lines_said(whole.added, whole.removed),
            "diff": whole.diff,
            "audit": c.review,
        });
        let args = args.as_object().expect("made as one");
        let so_far = self.so_far(session, &[])?;
        let decided = permissions::decide(&Use::plain(Level::from(&session.permission).unwrap_or(Level::Cautious), tools::CHANGE_WINDOW, args, &so_far));
        self.on_window_steps(session, answer_id, c.n, |step| step.state = "waiting".into())?;
        let said = if stop.load(Ordering::Relaxed) {
            Ok(Said::No)
        } else {
            self.ask_person(session, answer_id, tools::CHANGE_WINDOW, args, tools::Reach::Looks, decided.why, decided.once_only, stop, None).await
        };
        let (state, told, undo) = match said {
            Ok(Said::Once | Said::Session) => {
                let now = adapt.agreed(&whole)?;
                match now.why {
                    None => (
                        "done",
                        format!("The person looked at the change to Demido's window and said yes: it is in use now (change {}), and they can undo it with one press.", now.n),
                        Some(json!({ "window": now.n })),
                    ),
                    Some(why) => ("failed", format!("{COULD_NOT_BE_USED}, and Demido's window is as it was. {why}"), None),
                }
            }
            no => {
                let stopped = stop.load(Ordering::Relaxed);
                adapt
                    .set_aside(&session.id, if stopped { "You stopped the answer before you said yes to this change, so it is not used." } else { "You said no to this change, so it is not used." })?;
                no?;
                ("refused", SAID_NO.to_string(), None)
            }
        };
        self.events.append("tool.used", Some(&session.id), json!({ "tool": tools::CHANGE_WINDOW, "args": { "path": args["path"], "change": c.n }, "state": state, "said": told }))?;
        let mut undo = undo;
        self.on_window_steps(session, answer_id, c.n, |step| {
            (step.state, step.result) = (state.into(), told.clone());
            // One Undo for the one change, on the last of its edits.
            step.undo = undo.take();
        })
    }

    /// Writes on the steps of an answer that made change `n`, its tasks' among them. The last edit comes first.
    fn on_window_steps(&self, session: &Session, answer_id: &str, n: u32, mut write: impl FnMut(&mut Step)) -> Result<()> {
        let of_it = is_ready(n);
        let mut on = |steps: &mut [Step]| {
            let its = steps.iter_mut().rev().filter(|s| changed_the_window(s) && matches!(s.state.as_str(), "done" | "waiting") && s.result.contains(&of_it));
            its.map(|step| {
                write(step);
                step.clone()
            })
            .next_back()
        };
        let mut told = None;
        for task in self.sessions.tasks_of(answer_id)?.iter().rev() {
            let mut steps = task.steps.clone();
            if let Some(step) = on(&mut steps) {
                self.sessions.set_task(&task.id, &task.state, None, Some(&steps))?;
                told = told.or((step.state != "waiting").then_some(step.result));
            }
        }
        let mut steps = self.sessions.message(answer_id)?.steps;
        let on_the_answer = on(&mut steps).is_some();
        // The answer is written from what the plan gave, which was written down before the person was asked.
        let plan = steps.iter_mut().rev().find(|s| s.tool == tools::PLAN);
        if let (Some(told), Some(plan)) = (&told, plan) {
            plan.result = format!("{}\n\nThe change to Demido's window: {told}", plan.result);
        }
        if on_the_answer || told.is_some() {
            self.sessions.set_steps(answer_id, &steps)?;
            self.events.tell("message.steps", Some(&session.id), json!({ "message": answer_id, "steps": steps }));
        }
        self.tell_tasks(session, answer_id);
        Ok(())
    }

    /// What a program is told with its next request, when the person said no to what it changed in the window: they
    /// were asked after it had ended, and it cannot know. Empty otherwise.
    pub(super) fn window_note(before: &[crate::sessions::Message]) -> String {
        let last = before.iter().rev().find(|m| m.role == "assistant");
        let Some(step) = last.and_then(|m| m.steps.iter().rev().find(|s| changed_the_window(s))) else { return String::new() };
        let what = match step.state.as_str() {
            "refused" if step.result == SAID_NO => "the person looked at the change you made to Demido's window and said no, so it is not used",
            "failed" if step.result.starts_with(COULD_NOT_BE_USED) => {
                "the person said yes to the change you made to Demido's window, but the window had changed meanwhile and it no longer fits, so it is not used"
            }
            _ => return String::new(),
        };
        format!("(Demido's note: after you ended, {what}.)\n\n")
    }

    /// `find_in_window` and `read_window_file`.
    pub(super) fn window_read(&self, tool: &str, args: &Map<String, Value>, session: &str) -> std::result::Result<String, String> {
        let adapt = self.adapt().ok_or("Demido's window cannot be read here")?;
        if tool == tools::FIND_IN_WINDOW {
            adapt.find(text(args, "words"), text(args, "in"), session)
        } else {
            let from = args.get("from_line").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).unwrap_or(1) as usize;
            adapt.read(text(args, "path"), from, session)
        }
    }
}
