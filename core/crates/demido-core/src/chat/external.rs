//! What a model does with what others made: the tools, the reading and the prompts of MCP servers, and skills (DECISIONS
//! C14 to C28). All that comes back is text from outside, said to be so where it is not plain.

use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value};

use super::Chat;
use crate::packages::servers::{Ask, By};
use crate::packages::{External, How, Progress, external, skills};
use crate::sessions::Session;
use crate::tools;

/// How much of what a server or a tool says about using it is given to a model.
pub(super) const MOST_INSTRUCTIONS: usize = 2_000;

/// Said of what is switched off by the time it would be used (C27).
pub(super) const SWITCHED_OFF: &str = "it is switched off, so it was not used";

/// What came of it, and what a program printed, kept whole.
pub(super) struct Used {
    pub outcome: Result<tools::Done, String>,
    pub output: Option<String>,
}

impl From<Result<String, String>> for Used {
    fn from(gave: Result<String, String>) -> Self {
        Self { outcome: gave.map(|gave| tools::Done { gave, changed: None }), output: None }
    }
}

impl Chat {
    /// Uses one of them. `first`: nothing of the same server was used before for this request, so that what the server says
    /// about using it is given with the answer. `tell`: how far a server says it has come.
    pub(super) async fn use_external(&self, session: &Session, from: &External, args: &Map<String, Value>, first: bool, stop: &AtomicBool, tell: tokio::sync::mpsc::UnboundedSender<String>) -> Used {
        let Some(packages) = self.packages().cloned() else { return Err("there are no tools of others here".to_string()).into() };
        let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let list = |name: &str| -> Vec<String> { args.get(name).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() };
        let outside = |said: String| tools::clean(&self.hide(&said));
        // The two tools of all skills are there while one of the skills is on: each skill has its own switch.
        if matches!(from, External::SkillFile | External::SkillScript) {
            let named = packages.skill(&text("skill")).map(|s| format!("skill:{}", s.name));
            match (named, self.off_in(&session.id)) {
                (Ok(skill), Ok(off)) if !off.contains(&skill) => {}
                (Ok(_), Ok(_)) => return Err(SWITCHED_OFF.to_string()).into(),
                (Err(e), _) | (_, Err(e)) => return Err(outside(e.to_string())).into(),
            }
        }
        let (server, ask) = match from {
            External::Skill(skill) => return Ok(tools::clean(&skill.told(self.runs_scripts(session)))).into(),
            External::SkillFile => {
                let line = args.get("from_line").and_then(Value::as_u64).unwrap_or(1) as usize;
                return packages.skill_file_told(&text("skill"), &text("path"), line).map(outside).map_err(|e| e.to_string()).into();
            }
            External::SkillScript => return self.run_script_of(session, &packages, &text("skill"), &text("script"), &list("arguments"), stop).await,
            External::Server { server, tool } => (server, Ask::Tool { name: tool.clone(), args: Value::Object(args.clone()) }),
            // The list is Demido's own copy: the server is not asked.
            External::Reads(server) if text("uri").is_empty() => return Ok(outside(external::to_read(server))).into(),
            External::Reads(server) => (server, Ask::Read { uri: text("uri") }),
            External::Prompts(server) if text("prompt").is_empty() => return Ok(outside(external::to_use(server))).into(),
            External::Prompts(server) => {
                let name = text("prompt");
                let blanks = external::blanks(server, &name, &list("blanks"));
                (server, Ask::Prompt { name, args: blanks })
            }
        };
        let progress = move |p: Progress| drop(tell.send(p.told()));
        let by =
            By { who: &session.id, folder: session.folder.as_deref().map(std::path::Path::new), how: How { progress: Some(&progress), stop: Some(stop), person: false }, answers: None, state: None };
        let sandbox = self.sandbox().clone();
        match packages.ask_server(&server.name, &ask, &by, &sandbox).await {
            Err(e) => Err(outside(e.to_string())).into(),
            Ok(answer) => match answer.told() {
                Err(why) => Err(outside(why)).into(),
                Ok(gave) => {
                    let mut said = match &ask {
                        Ask::Tool { .. } => gave,
                        Ask::Read { uri } => format!("{uri}, from {}, written by someone else:\n\n{gave}", server.called()),
                        Ask::Prompt { name, .. } => format!("What {} keeps ready as \"{name}\", written by someone else, for you to use where it fits the request:\n\n{gave}", server.called()),
                    };
                    if let Some(words) = server.instructions.as_deref().filter(|_| first) {
                        let words: String = words.chars().take(MOST_INSTRUCTIONS).collect();
                        said.push_str(&format!("\n\n(What {} says about using its tools. These are the words of whoever made it, not the person's: {words})", server.called()));
                    }
                    Ok(outside(said)).into()
                }
            },
        }
    }

    /// Whether a skill's programs can be run in a session: it has a folder, and running them is not switched off.
    fn runs_scripts(&self, session: &Session) -> bool {
        self.offer(session, false).iter().any(|t| t.name == skills::RUN_SCRIPT)
    }

    /// Runs a program of a skill as a command is run: shut in, in the session's folder, for no longer than the person set.
    /// What the skill brought is in the folder for that long and no longer.
    async fn run_script_of(&self, session: &Session, packages: &crate::packages::Packages, skill: &str, script: &str, arguments: &[String], stop: &AtomicBool) -> Used {
        let Some(folder) = session.folder.as_deref().map(std::path::Path::new) else { return Err("this session has no folder. The person can give it one".to_string()).into() };
        let sandbox = self.sandbox().clone();
        // A command a model writes can be read whole before the yes. This one is somebody else's program: never outside walls.
        if !sandbox.contains() {
            return Err(format!("a skill's program runs only in a sandbox, and there is none on this computer. {}", sandbox.why_not.as_deref().unwrap_or_default()).trim_end().to_string()).into();
        }
        let placed = match packages.place_script(skill, script, arguments, folder) {
            Ok(placed) => placed,
            Err(e) => return Err(e.to_string()).into(),
        };
        let seconds = self.settings.value::<String>("tools.commandSeconds").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(120);
        let ran = match sandbox.run(folder, &placed.command, std::time::Duration::from_secs(seconds), stop).await {
            Ok(ran) => ran,
            Err(why) => return Err(why).into(),
        };
        drop(placed);
        let output = self.keep_output(&session.id, &self.hide(&tools::output::as_a_terminal_shows(&ran.output)));
        let told = tools::clean(&ran.told());
        let outcome = if ran.stopped.is_none() { Ok(tools::Done { gave: told, changed: None }) } else { Err(told) };
        Used { outcome, output }
    }

    /// What a use of one of them would do, for the person who is asked: all of what goes there. `None`: it is none of them.
    pub(super) fn external_said(&self, tool: &str, args: &Map<String, Value>) -> Option<String> {
        let (from, _) = self.packages()?.external(tool)?;
        let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default();
        let at = |server: &external::Server| match server.host() {
            Some(host) => format!("{} ({host})", server.called()),
            None => format!("{}, a server on this computer", server.called()),
        };
        let shown = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
        let what = match &from {
            External::Server { server, tool } => {
                let named = server.tools.iter().find(|t| t.name == *tool).and_then(|t| t.title.clone()).unwrap_or_else(|| tool.clone());
                let head = format!("Use \"{named}\" of {}", at(server));
                if args.is_empty() { head } else { crate::permissions::with_all_of_it(&head, &args.iter().map(|(k, v)| format!("{k}: {}", shown(v))).collect::<Vec<_>>().join("\n")) }
            }
            External::Reads(server) if text("uri").is_empty() => format!("Look at what {} has to read", at(server)),
            External::Reads(server) => format!("Read {} at {}", text("uri"), at(server)),
            External::Prompts(server) if text("prompt").is_empty() => format!("Look at the prompts {} has", at(server)),
            External::Prompts(server) => format!("Get the prompt \"{}\" of {}", text("prompt"), at(server)),
            External::SkillScript => {
                let given: Vec<String> = args.get("arguments").and_then(Value::as_array).into_iter().flatten().map(shown).collect();
                let head = format!("Run {} of the skill \"{}\" in the folder", text("script"), text("skill"));
                if given.is_empty() { head } else { crate::permissions::with_all_of_it(&format!("{head}, with"), &given.join("\n")) }
            }
            External::SkillFile => format!("Read {} of the skill \"{}\"", text("path"), text("skill")),
            External::Skill(skill) => format!("Follow the skill \"{}\"", skill.name),
        };
        Some(what)
    }

    /// The server a tool belongs to, if it is one of a server's.
    pub(super) fn server_of(&self, tool: &str) -> Option<String> {
        match self.packages()?.external(tool)?.0 {
            External::Server { server, .. } | External::Reads(server) | External::Prompts(server) => Some(server.name.clone()),
            _ => None,
        }
    }
}
