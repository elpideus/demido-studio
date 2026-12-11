//! Demido's own window, found, read and changed by a model when the person asks (DECISIONS I21 to I23). The change is
//! worked out and checked before anything is asked (`window_change`), and kept once it may go ahead (`window_changed`):
//! the window shows it at once, with Undo.

use serde_json::{Map, Value};

use super::Chat;
use crate::adapt::{Edit, Prepared, they_said};
use crate::tools;

/// What a model is told when the words it gives are not the person's (I22).
const NOT_THEIR_WORDS: &str = "Demido's window is changed only when the person asks for it: give their words that asked for this change in said, as they wrote them. If they did not ask for a change to the window, do not make one.";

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
    /// A change to a file of the window, worked out from what a model gave and checked: only for what the person
    /// wrote (`person_wrote`), and only when it compiles.
    pub(super) fn window_change(&self, args: &Map<String, Value>, person_wrote: &str, session: Option<&str>) -> std::result::Result<Prepared, String> {
        let adapt = self.adapt().ok_or("Demido's window cannot be changed here")?;
        let said = text(args, "said").trim();
        if !they_said(said, &[person_wrote.to_string()]) {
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
        adapt.prepare(text(args, "path"), edit, said, session)
    }

    /// Keeps a change worked out by `window_change`: what the model is told.
    pub(super) fn window_changed(&self, p: &Prepared, args: &Map<String, Value>, model: &str, session: Option<&str>) -> std::result::Result<(String, u32), String> {
        let adapt = self.adapt().ok_or("Demido's window cannot be changed here")?;
        let said = text(args, "said").trim();
        let c = adapt.commit(p, said, text(args, "summary"), model, session)?;
        let what = if c.files.len() > 1 { format!("{} files", c.files.len()) } else { p.path.clone() };
        let gave = format!(
            "Changed {} (change {}, for \"{}\"{}). The window shows it, with every edit you make to it in this turn, once you are done; the person can undo it with one press. {}",
            p.path,
            c.n,
            tools::clean(&c.said),
            if c.files.len() > 1 { format!(", which now changes {what}") } else { String::new() },
            tools::clean(&read_as(&p.review))
        );
        Ok((gave, c.n))
    }

    /// `find_in_window` and `read_window_file`.
    pub(super) fn window_read(&self, tool: &str, args: &Map<String, Value>) -> std::result::Result<String, String> {
        let adapt = self.adapt().ok_or("Demido's window cannot be read here")?;
        if tool == tools::FIND_IN_WINDOW {
            adapt.find(text(args, "words"), text(args, "in"))
        } else {
            let from = args.get("from_line").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).unwrap_or(1) as usize;
            adapt.read(text(args, "path"), from)
        }
    }
}
