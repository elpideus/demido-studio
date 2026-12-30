//! What the person switched off without removing it (DECISIONS C27): one tool, one server or one skill, everywhere or in
//! one session. A model is not told of what is off, and cannot use it by its name.
//!
//! One is written `tool:<the name a model asks for it by>`, `server:<name>` or `skill:<name>`. What is off everywhere is in
//! `tools-off.json`; what is off in one session is with the session (`sessions`).

use std::collections::BTreeSet;

use serde_json::json;

use super::{External, Packages};
use crate::{Error, Result, files};

/// Tools that carry an answer rather than do something: a request would not end without them.
fn may_be_switched(tool: &str) -> bool {
    !matches!(tool, crate::tools::NONE | crate::tools::PLAN)
}

impl Packages {
    fn off_file(&self) -> std::path::PathBuf {
        self.home.join("tools-off.json")
    }

    /// What is off everywhere. `Err`: that cannot be read, so nobody can say what is on.
    pub fn off(&self) -> Result<BTreeSet<String>> {
        if let Some(off) = self.off.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
            return Ok(off.clone());
        }
        // Looked at again: a good copy may be in its place by now.
        self.reload_off()
    }

    pub(super) fn reload_off(&self) -> Result<BTreeSet<String>> {
        let off = files::read_json::<BTreeSet<String>>(&self.off_file()).map(Option::unwrap_or_default);
        *self.off.write().unwrap_or_else(|e| e.into_inner()) = off.as_ref().ok().cloned();
        off
    }

    /// Whether that is something there is to switch: a tool, a server or a skill that Demido has.
    pub fn is_there(&self, what: &str) -> Result<()> {
        let there = match what.split_once(':') {
            Some(("tool", name)) => {
                may_be_switched(name) && (crate::tools::named(name).is_some() || self.tool(name).is_some() || self.servers()?.iter().any(|s| s.tools.iter().any(|t| t.offered_as == name)))
            }
            Some(("server", name)) => self.servers()?.iter().any(|s| s.name == name),
            Some(("skill", name)) => self.skills()?.iter().any(|s| s.name == name),
            _ => false,
        };
        if there { Ok(()) } else { Err(Error::NotFound(format!("There is nothing called \"{what}\" to switch on or off."))) }
    }

    /// Switches something off everywhere, or on again.
    pub fn switch(&self, what: &str, off: bool) -> Result<BTreeSet<String>> {
        self.switch_all(&[what.to_string()], off)
    }

    /// The same for several that belong together: all of them, or none when one is not there.
    pub fn switch_all(&self, what: &[String], off: bool) -> Result<BTreeSet<String>> {
        if off {
            what.iter().try_for_each(|w| self.is_there(w))?;
        }
        self.change_off(|all| {
            let before = all.len();
            for w in what {
                if off {
                    all.insert(w.clone())
                } else {
                    all.remove(w)
                };
            }
            before != all.len()
        })?;
        let _ = self.events.append("tool.switched", None, json!({ "what": what, "off": off }));
        self.off()
    }

    /// Forgets what was said of things that are gone.
    pub(super) fn forget_switches(&self, gone: impl Fn(&str) -> bool) -> Result<()> {
        self.change_off(|all| {
            let before = all.len();
            all.retain(|w| !gone(w));
            before != all.len()
        })
    }

    fn change_off(&self, change: impl FnOnce(&mut BTreeSet<String>) -> bool) -> Result<()> {
        let _one = self.one_at_a_time();
        let mut all: BTreeSet<String> = files::read_json(&self.off_file())?.unwrap_or_default();
        if change(&mut all) {
            files::write(&self.off_file(), serde_json::to_vec_pretty(&all)?)?;
        }
        *self.off.write().unwrap_or_else(|e| e.into_inner()) = Some(all);
        Ok(())
    }

    /// Whether a tool is off, by its own switch or by that of what it belongs to.
    pub fn is_off(&self, tool: &str, off: &BTreeSet<String>) -> bool {
        if off.is_empty() {
            return false;
        }
        if off.contains(&format!("tool:{tool}")) {
            return true;
        }
        match self.external(tool) {
            Some((External::Server { server, .. } | External::Reads(server) | External::Prompts(server), _)) => off.contains(&format!("server:{}", server.name)),
            Some((External::Skill(skill), _)) => off.contains(&format!("skill:{}", skill.name)),
            // The two that open a skill's files are there for as long as a skill with files is on.
            Some((External::SkillFile | External::SkillScript, _)) => self.skills().unwrap_or_default().iter().filter(|s| s.has(tool)).all(|s| off.contains(&format!("skill:{}", s.name))),
            None => false,
        }
    }
}
