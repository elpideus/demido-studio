//! Skills: what someone wrote down about how to do a thing, for a model to follow (agentskills.io; DECISIONS C16, C17,
//! C28).
//!
//! A skill is a folder with a `SKILL.md`: its name and what it is for at the top, then its text; and beside it what the
//! text speaks of: things to read (`references/`), programs to run (`scripts/`), files to use (`assets/`). It is taken in
//! as the text alone, as an archive, or as a folder's files.
//!
//! - **A model is told its name and what it is for**; its text when it picks it, with the names of its files; a file when
//!   it asks for one. All of it is text from outside.
//! - **A script runs as any command does**: shut in, without the internet, in the session's folder with the folder saved
//!   first, and asked about each time. It is put into the folder for as long as it runs.
//! - **What a skill says it may use (`allowed-tools`) is shown, and gives it nothing.** What may be done without asking is
//!   the person's to say, not a file's.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::external::{LeftOut, leak, plain};
use super::talk::short;
use super::{Packages, audit};
use crate::themes::audit::Found;
use crate::tools::{Arg, Kind, Reach, Tool};
use crate::{Error, Result, files, now_ms};

pub const READ_FILE: &str = "read_skill_file";
pub const RUN_SCRIPT: &str = "run_skill_script";
const THE_FILE: &str = "SKILL.md";
/// What one skill may hold, and what is taken in at once.
const MOST_FILES: usize = 300;
const MOST_BYTES: usize = 20_000_000;
const MOST_TEXT: usize = 100_000;
/// How much of a file a model is given at once.
const MOST_READ: usize = 30_000;
/// How many skills are taken out of one archive: a whole collection.
const MOST_SKILLS: usize = 100;
/// Where a script is for as long as it runs, in the session's folder.
const FOR_A_RUN: &str = ".demido-skill-";

/// A file beside a skill's text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct SkillFile {
    /// From the skill's folder on, with `/`.
    pub path: String,
    pub size: u64,
}

impl SkillFile {
    /// Whether it is a program: in `scripts/`, or of a kind Demido knows how to start.
    pub fn is_script(&self) -> bool {
        starts_with_program(&self.path).is_some() || self.path.starts_with("scripts/") && !self.path.rsplit('/').next().unwrap_or_default().contains('.')
    }
}

/// A skill the person brought in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub text: String,
    /// What stands at the top of its `SKILL.md`, as it was written: to be shown and changed with nothing of it lost.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub top: String,
    pub added_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    /// What it needs, in its maker's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// What it asks to use without a question. Shown, and not given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SkillFile>,
    /// What it came with that is not kept, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
    /// The tool a model asks for it by. Made by Demido.
    #[serde(default, skip_deserializing)]
    pub offered_as: String,
}

impl Skill {
    /// Whether one of the two tools for its files is of use with it.
    pub fn has(&self, tool: &str) -> bool {
        if tool == RUN_SCRIPT { self.files.iter().any(SkillFile::is_script) } else { !self.files.is_empty() }
    }

    /// What a model is given when it picks it.
    pub fn told(&self, scripts_run: bool) -> String {
        let mut said = format!("The skill \"{}\", written by someone else, for you to follow where it fits the request:\n\n", self.name);
        if !self.files.is_empty() {
            let (scripts, others): (Vec<&SkillFile>, Vec<&SkillFile>) = self.files.iter().partition(|f| f.is_script());
            let list = |all: &[&SkillFile]| {
                let more = all.len().saturating_sub(60);
                let shown = all.iter().take(60).map(|f| f.path.as_str()).collect::<Vec<_>>().join(", ");
                if more > 0 { format!("{shown}, and {more} more") } else { shown }
            };
            if !others.is_empty() {
                said.push_str(&format!("(Files of this skill, each read with {READ_FILE} when you need it: {})\n", list(&others)));
            }
            if !scripts.is_empty() {
                let how = if scripts_run { format!("run with {RUN_SCRIPT}") } else { "which cannot be run in this session, only read".to_string() };
                said.push_str(&format!("(Programs of this skill, {how}: {})\n", list(&scripts)));
            }
            said.push('\n');
        }
        said.push_str(&self.text);
        said
    }
}

/// A skill looked at before it is taken in.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct SkillChecked {
    pub skill: Skill,
    /// There is one of this name, which it would take the place of.
    pub replaces: bool,
    /// What Demido's own reading of it found.
    pub found: Vec<Found>,
}

/// What is in what was given.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct SkillsChecked {
    pub skills: Vec<SkillChecked>,
    /// Skills in it that cannot be brought in, by their folder, and why.
    pub left_out: Vec<LeftOut>,
}

/// A skill as the person gives it: its text alone, an archive, or a folder's files.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct SkillGiven {
    /// The text of its `SKILL.md`.
    #[serde(default)]
    pub text: Option<String>,
    /// A `.zip`, `.skill` or `.tar.gz`, in base64. It may hold several skills.
    #[serde(default)]
    pub archive: Option<String>,
    #[serde(default)]
    pub files: Vec<GivenFile>,
    /// Which of the skills in it, by name; all of them when left out.
    #[serde(default)]
    pub only: Option<Vec<String>>,
    /// The skill that `text` is a change of: its files stay, and it goes when it has another name now.
    #[serde(default)]
    pub changes: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = SkillGivenFile)]
pub struct GivenFile {
    /// From the chosen folder on, with `/`.
    pub path: String,
    /// In base64.
    pub data: String,
}

struct Taken {
    skill: Skill,
    folder: String,
    files: Vec<(String, Vec<u8>)>,
}

/// The program a file is started with, by its ending.
fn starts_with_program(path: &str) -> Option<&'static str> {
    let end = path.rsplit('/').next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase())?;
    Some(match end.as_str() {
        "py" => {
            if cfg!(windows) {
                "python"
            } else {
                "python3"
            }
        }
        "sh" | "bash" => "bash",
        "js" | "mjs" | "cjs" | "ts" | "mts" => "node",
        "rb" => "ruby",
        "pl" => "perl",
        "php" => "php",
        "r" => "Rscript",
        "lua" => "lua",
        "ps1" => "pwsh",
        _ => return None,
    })
}

/// Reads a skill's `SKILL.md`: what is between its two `---`, and its text.
pub fn read_skill(text: &str) -> Result<Skill> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let rest = text.trim_start().strip_prefix("---").ok_or_else(|| Error::Invalid("A SKILL.md starts with a line of ---, then its name and description, and --- again. This one does not.".into()))?;
    let (head, body) = rest.split_once("\n---").ok_or_else(|| Error::Invalid("The top of this SKILL.md is not closed with a line of ---.".into()))?;
    let top = read_top(head)?;
    let line = |key: &str, most: usize| -> Option<String> {
        let v = top.get(key)?;
        let said = v.as_str().map(str::to_string).or_else(|| (v.is_number() || v.is_boolean()).then(|| v.to_string()))?;
        Some(short(&said, most)).filter(|s| !s.is_empty())
    };
    let name = line("name", 100).ok_or_else(|| Error::Invalid("The top of this SKILL.md gives the skill no name.".into()))?;
    if plain(&name).len() < 2 {
        return Err(Error::Invalid("A skill's name needs at least two letters or digits.".into()));
    }
    let description =
        line("description", 1_024).ok_or_else(|| Error::Invalid(format!("The skill \"{name}\" does not say what it is for (its description), so no model would know when to use it.")))?;
    let more = |key: &str| {
        top.get("metadata")
            .and_then(|m| m.get(key))
            .or_else(|| top.get(key))
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
            .map(|s| short(&s, 100))
            .filter(|s| !s.is_empty() && s != "null")
    };
    let allowed_tools = match top.get("allowed-tools") {
        Some(Value::String(s)) => split_tools(s),
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).map(|s| short(s, 100)).collect(),
        _ => Vec::new(),
    };
    Ok(Skill {
        name,
        description,
        text: body.trim_start_matches(['-', '\n']).trim().chars().take(MOST_TEXT).collect(),
        top: head.trim_matches('\n').to_string(),
        added_at: now_ms(),
        licence: line("license", 200),
        compatibility: line("compatibility", 500),
        version: more("version"),
        author: more("author"),
        allowed_tools,
        ..Skill::default()
    })
}

/// `Bash(git:*) Read` and `Bash(git add:*), Read`: spaces and commas part them, but not inside brackets.
fn split_tools(s: &str) -> Vec<String> {
    let (mut all, mut now, mut depth) = (Vec::new(), String::new(), 0i32);
    for c in s.chars() {
        depth += i32::from(c == '(') - i32::from(c == ')');
        if depth <= 0 && (c.is_whitespace() || c == ',') {
            all.push(std::mem::take(&mut now));
        } else {
            now.push(c);
        }
    }
    all.push(now);
    all.into_iter().filter(|t| !t.is_empty()).map(|t| short(&t, 100)).take(50).collect()
}

/// The top of a `SKILL.md`. Many are written with a colon inside a value, which YAML does not take: such a line is read as
/// the text it plainly is.
fn read_top(head: &str) -> Result<Value> {
    if let Ok(v) = serde_saphyr::from_str::<Value>(head)
        && v.is_object()
    {
        return Ok(v);
    }
    let mended: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((key, value)) if !key.starts_with([' ', '\t', '#', '-']) && !value.trim_start().starts_with(['"', '\'', '[', '{', '|', '>', '&', '*']) => format!("{key}: {}", json!(value.trim())),
            _ => l.to_string(),
        })
        .collect();
    match serde_saphyr::from_str::<Value>(&mended.join("\n")) {
        Ok(v) if v.is_object() => Ok(v),
        Ok(_) => Err(Error::Invalid("The top of this SKILL.md holds no name and no description.".into())),
        Err(e) => {
            tracing::info!("The top of a SKILL.md could not be read: {e}");
            Err(Error::Invalid("The top of this SKILL.md, between the two lines of ---, is not written so that it can be read. Each line there is a word, a colon and what it is.".into()))
        }
    }
}

/// A skill as Demido offers it: guidance, nothing run.
pub fn skill_tool(s: &Skill) -> &'static Tool {
    let does = format!("Instructions for {}: {}", s.name, s.description.chars().take(300).collect::<String>());
    Box::leak(Box::new(Tool { name: leak(offered_name(&s.name)), does: leak(crate::tools::clean(&does)), args: &[], reach: Reach::Nothing }))
}

pub(super) fn offered_name(skill: &str) -> String {
    format!("skill_{}", plain(skill))
}

/// The tool that reads a skill's files, and the one that runs its scripts.
pub const FILE_TOOL: Tool = Tool {
    name: READ_FILE,
    does: "The text of a file that belongs to one of the skills. You cannot see inside it without this.",
    args: &[
        Arg { name: "skill", kind: Kind::Text, optional: false, later: false },
        Arg { name: "path", kind: Kind::Text, optional: false, later: false },
        Arg { name: "from_line", kind: Kind::Whole, optional: true, later: false },
    ],
    reach: Reach::Nothing,
};
pub const SCRIPT_TOOL: Tool = Tool {
    name: RUN_SCRIPT,
    does: "Runs a program that belongs to one of the skills, in the folder. The arguments are given to it one by one; name the folder's files by their paths.",
    args: &[
        Arg { name: "skill", kind: Kind::Text, optional: false, later: false },
        Arg { name: "script", kind: Kind::Text, optional: false, later: false },
        Arg { name: "arguments", kind: Kind::List, optional: true, later: false },
    ],
    reach: Reach::Runs,
};

/// A path inside a skill's folder, as it is kept: plain names with `/` between. `None`: it is not one.
fn inner(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    (!parts.is_empty() && parts.len() <= 12 && parts.iter().all(|p| files::is_plain_name(p))).then(|| parts.join("/"))
}

/// Folders that are never a skill's own: what a computer or a program leaves beside it.
fn of_no_skill(path: &str) -> bool {
    path.split('/').any(|p| matches!(p, ".git" | "node_modules" | "__MACOSX" | "__pycache__" | ".venv" | ".DS_Store" | "Thumbs.db" | "desktop.ini"))
}

/// A file as it was given: its path, and what is in it.
type Unpacked = (String, Vec<u8>);

fn unpacked(given: &SkillGiven) -> Result<(Vec<Unpacked>, Vec<LeftOut>)> {
    use base64::Engine as _;
    let decode = |s: &str| base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(|_| Error::Invalid("What was given could not be read.".into()));
    let mut all: Vec<Unpacked> = Vec::new();
    let mut left_out = Vec::new();
    let mut size = 0usize;
    let mut take = |path: &str, bytes: Vec<u8>| -> Result<()> {
        size += bytes.len();
        if size > MOST_BYTES * 3 {
            return Err(Error::Invalid(format!("That is more than Demido takes in at once ({} MB).", MOST_BYTES * 3 / 1_000_000)));
        }
        match inner(path) {
            Some(path) if of_no_skill(&path) => {}
            Some(path) => all.push((path, bytes)),
            None => left_out.push(LeftOut { name: short(path, 200), why: "its name leads out of the skill's folder, or cannot be a file's".into() }),
        }
        Ok(())
    };
    let whole = |from: &mut dyn Read| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        from.take(MOST_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| Error::Invalid("The archive is damaged.".into()))?;
        if bytes.len() > MOST_BYTES {
            return Err(Error::Invalid(format!("A file in it is larger than {} MB.", MOST_BYTES / 1_000_000)));
        }
        Ok(bytes)
    };
    let mut links: Vec<String> = Vec::new();
    if let Some(text) = given.text.as_deref().filter(|t| !t.trim().is_empty()) {
        take(THE_FILE, text.as_bytes().to_vec())?;
    } else if let Some(archive) = &given.archive {
        let bytes = decode(archive)?;
        if bytes.starts_with(b"PK") {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|_| Error::Invalid("The archive is damaged.".into()))?;
            if zip.len() > MOST_FILES * MOST_SKILLS {
                return Err(Error::Invalid("There are more files in it than Demido takes in at once.".into()));
            }
            for i in 0..zip.len() {
                let mut file = zip.by_index(i).map_err(|_| Error::Invalid("The archive is damaged, or closed with a password.".into()))?;
                let name = file.name().map_err(|_| Error::Invalid("The archive is damaged.".into()))?.to_string();
                if file.is_symlink() {
                    links.push(name);
                } else if file.is_file() {
                    let bytes = whole(&mut file)?;
                    take(&name, bytes)?;
                }
            }
        } else if bytes.starts_with(&[0x1f, 0x8b]) {
            let came = std::cell::Cell::new(0);
            let mut tar = super::Unpacking::of(&bytes, &came);
            for (n, entry) in tar.entries().map_err(|_| Error::Invalid("The archive is damaged.".into()))?.enumerate() {
                if n > MOST_FILES * MOST_SKILLS {
                    return Err(Error::Invalid("There are more files in it than Demido takes in at once.".into()));
                }
                let mut entry = entry.map_err(|_| super::Unpacking::wrong(&came))?;
                let name = entry.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                if entry.header().entry_type().is_file() {
                    let bytes = whole(&mut entry)?;
                    take(&name, bytes)?;
                } else if entry.header().entry_type().is_symlink() || entry.header().entry_type().is_hard_link() {
                    links.push(name);
                }
            }
        } else {
            return Err(Error::Invalid("That is no archive Demido knows. A skill comes as a .zip, a .skill or a .tar.gz, as a folder, or as its SKILL.md alone.".into()));
        }
    } else {
        for f in &given.files {
            take(&f.path, decode(&f.data)?)?;
        }
    }
    left_out.extend(links.into_iter().map(|name| LeftOut { name: short(&name, 200), why: "it is a link to another file".into() }));
    Ok((all, left_out))
}

/// The skills in what was given: each folder that has a `SKILL.md`, with what is under it.
fn found_in(given: &SkillGiven) -> Result<Vec<std::result::Result<Taken, (String, Error)>>> {
    let (all, left_out) = unpacked(given)?;
    let top_of = |path: &str| {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        name.eq_ignore_ascii_case(THE_FILE).then(|| folder.to_string())
    };
    let mut roots: Vec<String> = all.iter().filter_map(|(p, _)| top_of(p)).collect();
    roots.sort();
    // A SKILL.md inside another skill's folder is one of its files.
    let own: Vec<String> = roots.iter().filter(|r| !roots.iter().any(|o| o != *r && (o.is_empty() || r.starts_with(&format!("{o}/"))))).cloned().collect();
    if own.is_empty() {
        return Err(Error::Invalid("There is no SKILL.md in it. A skill is a folder with a SKILL.md, which says what the skill is for.".into()));
    }
    if own.len() > MOST_SKILLS {
        return Err(Error::Invalid(format!("There are {} skills in it. Demido takes in {MOST_SKILLS} at once.", own.len())));
    }
    let mut names: Vec<String> = Vec::new();
    Ok(own
        .into_iter()
        .map(|root| {
            let prefix = if root.is_empty() { String::new() } else { format!("{root}/") };
            let called = root.rsplit('/').next().unwrap_or_default().to_string();
            let (mut text, mut kept, mut out, mut size) = (None, Vec::new(), Vec::new(), 0usize);
            for (path, bytes) in all.iter().filter_map(|(p, b)| p.strip_prefix(&prefix).map(|p| (p.to_string(), b))) {
                if path.eq_ignore_ascii_case(THE_FILE) {
                    text = Some(String::from_utf8_lossy(bytes).into_owned());
                    continue;
                }
                size += bytes.len();
                if kept.len() >= MOST_FILES || size > MOST_BYTES {
                    size -= bytes.len();
                    out.push(LeftOut { name: path, why: format!("a skill holds at most {MOST_FILES} files and {} MB here", MOST_BYTES / 1_000_000) });
                    continue;
                }
                kept.push((path, bytes.clone()));
            }
            kept.sort_by(|a, b| a.0.cmp(&b.0));
            let folder = if called.is_empty() { THE_FILE.to_string() } else { called.clone() };
            let mut skill = read_skill(&text.unwrap_or_default()).map_err(|e| (folder.clone(), e))?;
            // Kept as one, the second would take the place of the first.
            if let Some(first) = names.iter().find(|n| same(n, &skill.name)) {
                return Err((folder, Error::Invalid(format!("Its name, \"{}\", is too near that of another skill in it, \"{first}\".", skill.name))));
            }
            names.push(skill.name.clone());
            out.extend(left_out.iter().filter(|l| l.name.starts_with(&prefix)).cloned());
            skill.files = kept.iter().map(|(p, b)| SkillFile { path: p.clone(), size: b.len() as u64 }).collect();
            skill.left_out = out;
            skill.offered_as = offered_name(&skill.name);
            Ok(Taken { skill, folder: called, files: kept })
        })
        .collect())
}

/// What Demido's own reading of a skill finds to say.
fn read_through(t: &Taken) -> Vec<Found> {
    let s = &t.skill;
    let mut found = audit::words_in(&format!("{}\n{}", s.description, s.text), "Its text", THE_FILE);
    for (path, bytes) in t.files.iter().filter(|(p, _)| p.ends_with(".md") || p.ends_with(".txt")) {
        found.extend(audit::words_in(&String::from_utf8_lossy(bytes), "A file of it", path).into_iter().filter(|f| f.serious));
    }
    let mut note = |what: String, rule: &str| found.push(Found { what, rule: rule.into(), serious: false });
    let scripts = s.files.iter().filter(|f| f.is_script()).count();
    if scripts > 0 {
        note(
            format!(
                "Comes with {}. One runs only in a session's folder, shut in and without the internet, and you are asked before each run",
                if scripts == 1 { "a program".to_string() } else { format!("{scripts} programs") }
            ),
            "scripts",
        );
    }
    if !s.allowed_tools.is_empty() {
        note(format!("Asks to use {} without a question. Demido does not give a skill that: you are asked as always", short(&s.allowed_tools.join(", "), 200)), "allowed-tools");
    }
    if s.text.chars().count() >= MOST_TEXT {
        note("Is longer than Demido reads: the end of its text is cut off".into(), THE_FILE);
    } else if s.text.len() > 25_000 {
        note("Is long: a small model may not have room for it beside your request".into(), THE_FILE);
    }
    if !t.folder.is_empty() && t.folder != s.name {
        note(format!("Its folder is called {}, and it calls itself {}", short(&t.folder, 80), s.name), "name");
    }
    found
}

/// Whether two skills would be offered by one name.
fn same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

impl Packages {
    fn skills_file(&self) -> PathBuf {
        self.home.join("skills.json")
    }

    /// Where a skill's files are kept.
    fn skill_folder(&self, name: &str) -> PathBuf {
        self.home.join("skills").join(plain(name))
    }

    /// The skills brought in.
    pub fn skills(&self) -> Result<Vec<Skill>> {
        let mut all: Vec<Skill> = files::read_json(&self.skills_file())?.unwrap_or_default();
        for s in &mut all {
            s.offered_as = offered_name(&s.name);
        }
        Ok(all)
    }

    /// A skill by its name, as a person or a model writes it.
    pub fn skill(&self, name: &str) -> Result<Skill> {
        let wanted = name.trim().strip_prefix("skill_").unwrap_or(name.trim());
        self.skills()?.into_iter().find(|s| s.name == name || same(&s.name, wanted)).ok_or_else(|| Error::NotFound(format!("There is no skill called \"{}\".", short(name, 80))))
    }

    /// Looks at what was given, before it is taken in: each skill in it, and what there is to say of it. `Err`: there is
    /// none in it that can be.
    pub fn check_skills(&self, given: &SkillGiven) -> Result<SkillsChecked> {
        let there = self.skills()?;
        let (mut out, mut first) = (SkillsChecked::default(), None);
        for taken in found_in(given)? {
            match taken {
                Ok(t) => out.skills.push(SkillChecked { replaces: there.iter().any(|s| same(&s.name, &t.skill.name)), found: read_through(&t), skill: t.skill }),
                Err((folder, e)) => {
                    out.left_out.push(LeftOut { name: folder, why: e.to_string() });
                    first = first.or(Some(e));
                }
            }
        }
        match first {
            Some(e) if out.skills.is_empty() => Err(e),
            _ => Ok(out),
        }
    }

    /// Takes in the skills in what was given, or those of them that were chosen.
    pub fn add_skills(&self, given: &SkillGiven) -> Result<Vec<Skill>> {
        if let Some(name) = &given.changes {
            return Ok(vec![self.change_skill(name, given.text.as_deref().unwrap_or_default())?]);
        }
        let mut added = Vec::new();
        let chosen = |s: &Skill| given.only.as_ref().is_none_or(|only| only.contains(&s.name));
        let all = found_in(given)?;
        let alone = all.len() == 1;
        for taken in all {
            let t = match taken {
                Ok(t) if chosen(&t.skill) => t,
                Err((_, e)) if alone => return Err(e),
                _ => continue,
            };
            self.keep_skill(&t)?;
            let _ = self.events.append("skill.added", None, json!({ "name": t.skill.name, "files": t.skill.files.len() }));
            added.push(t.skill);
        }
        if added.is_empty() {
            return Err(Error::Invalid("None of the skills in it was chosen.".into()));
        }
        self.reload_external();
        Ok(added)
    }

    /// Brings in a skill from its `SKILL.md` text alone.
    pub fn add_skill(&self, text: &str) -> Result<Skill> {
        let mut all = self.add_skills(&SkillGiven { text: Some(text.into()), ..SkillGiven::default() })?;
        Ok(all.remove(0))
    }

    /// Its files into a folder of their own, whole, before it is listed: one that could not be written is not there.
    /// Another text for a skill that is there. Its files stay with it, also under another name.
    fn change_skill(&self, name: &str, text: &str) -> Result<Skill> {
        let before = self.skills()?.into_iter().find(|s| s.name == name).ok_or_else(|| Error::NotFound(format!("There is no skill called \"{}\".", short(name, 80))))?;
        let now = read_skill(text)?;
        if !same(&now.name, &before.name) && self.skills()?.iter().any(|s| same(&s.name, &now.name)) {
            return Err(Error::Invalid(format!("There is already a skill called \"{}\".", now.name)));
        }
        let folder = self.skill_folder(&before.name);
        let files = before.files.iter().map(|f| Ok((f.path.clone(), std::fs::read(folder.join(&f.path))?))).collect::<std::io::Result<Vec<_>>>()?;
        let skill = Skill { offered_as: offered_name(&now.name), files: before.files.clone(), left_out: before.left_out.clone(), added_at: before.added_at, ..now };
        self.keep_skill(&Taken { skill: skill.clone(), folder: String::new(), files })?;
        if skill.name != before.name {
            // Switched off, it stays off under its new name.
            if self.off()?.contains(&format!("skill:{}", before.name)) {
                self.switch(&format!("skill:{}", skill.name), true)?;
            }
            if self.skills()?.iter().any(|s| s.name == before.name) {
                self.remove_skill(&before.name)?;
            } else {
                self.forget_switches(|what| what == format!("skill:{}", before.name))?;
            }
        }
        self.reload_external();
        let _ = self.events.append("skill.added", None, json!({ "name": skill.name, "files": skill.files.len() }));
        Ok(skill)
    }

    fn keep_skill(&self, t: &Taken) -> Result<()> {
        let _one = self.one_at_a_time();
        let mut all = self.skills()?;
        let at = self.skill_folder(&t.skill.name);
        let above = self.home.join("skills");
        std::fs::create_dir_all(&above)?;
        let fresh = above.join(format!(".new-{}", uuid::Uuid::new_v4().simple()));
        let written = (|| -> std::io::Result<()> {
            put_files(&fresh, t.files.iter().map(|(p, b)| (p.as_str(), b.as_slice())))?;
            if at.exists() {
                std::fs::remove_dir_all(&at)?;
            }
            if t.files.is_empty() { std::fs::remove_dir_all(&fresh) } else { std::fs::rename(&fresh, &at) }
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(e.into());
        }
        all.retain(|s| !same(&s.name, &t.skill.name));
        all.push(t.skill.clone());
        files::write(&self.skills_file(), serde_json::to_vec_pretty(&all)?)?;
        Ok(())
    }

    pub fn remove_skill(&self, name: &str) -> Result<()> {
        let skill = self.skills()?.into_iter().find(|s| s.name == name).ok_or_else(|| Error::NotFound(format!("There is no skill called \"{}\".", short(name, 80))))?;
        {
            let _one = self.one_at_a_time();
            let all: Vec<Skill> = self.skills()?.into_iter().filter(|s| s.name != name).collect();
            files::write(&self.skills_file(), serde_json::to_vec_pretty(&all)?)?;
            let at = self.skill_folder(&skill.name);
            if at.exists()
                && let Err(e) = std::fs::remove_dir_all(&at)
            {
                tracing::warn!("The files of a skill that was removed are still in {}: {e}", at.display());
            }
        }
        self.reload_external();
        self.forget_switches(|what| what == format!("skill:{name}") || what == format!("tool:{}", skill.offered_as))?;
        let _ = self.events.append("skill.removed", None, json!({ "name": name }));
        Ok(())
    }

    /// The bytes of one of a skill's files. Its own text is `SKILL.md`.
    pub fn skill_file(&self, name: &str, path: &str) -> Result<Vec<u8>> {
        let skill = self.skill(name)?;
        let asked = inner(path).unwrap_or_default();
        if asked.eq_ignore_ascii_case(THE_FILE) {
            return Ok(skill.text.into_bytes());
        }
        let Some(file) = skill.files.iter().find(|f| f.path == asked).or_else(|| skill.files.iter().find(|f| f.path.ends_with(&format!("/{asked}")))) else {
            return Err(Error::NotFound(format!("The skill \"{}\" has no file \"{}\".", skill.name, short(path, 120))));
        };
        Ok(std::fs::read(self.skill_folder(&skill.name).join(&file.path))?)
    }

    /// One of a skill's files, for a model: its text, from a line on, as far as there is room.
    pub fn skill_file_told(&self, name: &str, path: &str, from: usize) -> Result<String> {
        let bytes = self.skill_file(name, path)?;
        let Ok(text) = String::from_utf8(bytes) else {
            return Err(Error::Invalid(format!("{path} is not text, so there is nothing to read in it.")));
        };
        let lines = text.lines().count();
        let from = from.max(1);
        let (mut said, mut next) = (String::new(), from);
        for line in text.lines().skip(from - 1) {
            if !said.is_empty() && said.len() + line.len() > MOST_READ {
                break;
            }
            said.push_str(&line.chars().take(MOST_READ).collect::<String>());
            said.push('\n');
            next += 1;
        }
        if next <= lines {
            said.push_str(&format!("(There is more: it has {lines} lines. Read on with from_line {next}.)"));
        }
        Ok(format!("{path} of the skill \"{name}\", written by someone else:\n\n{said}"))
    }

    /// Puts a skill's files into a session's folder for one run of a script, and says how it is started. What was put
    /// there goes when `Placed` does.
    pub fn place_script(&self, name: &str, script: &str, args: &[String], folder: &Path) -> Result<Placed> {
        let skill = self.skill(name)?;
        let asked = inner(script).unwrap_or_default();
        let file = skill.files.iter().find(|f| f.path == asked).or_else(|| skill.files.iter().find(|f| f.is_script() && f.path.ends_with(&format!("/{asked}"))));
        let Some(file) = file.filter(|f| f.is_script()) else {
            let there: Vec<&str> = skill.files.iter().filter(|f| f.is_script()).map(|f| f.path.as_str()).take(20).collect();
            return Err(Error::Invalid(format!(
                "The skill \"{}\" has no program \"{}\". It has: {}.",
                skill.name,
                short(script, 120),
                if there.is_empty() { "none".to_string() } else { there.join(", ") }
            )));
        };
        let from = self.skill_folder(&skill.name);
        // What a run that was cut short left behind goes first. Another session may be running one in the same folder now.
        let old = |e: &std::fs::DirEntry| e.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|ago| ago > std::time::Duration::from_secs(3_600));
        for e in std::fs::read_dir(folder)?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(FOR_A_RUN)).filter(old) {
            let _ = std::fs::remove_dir_all(e.path());
        }
        let id = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let placed = Placed { at: folder.join(format!("{FOR_A_RUN}{id}")), command: command_of(&format!("{FOR_A_RUN}{id}/{}", file.path), args)? };
        for f in &skill.files {
            put_files(&placed.at, [(f.path.as_str(), std::fs::read(from.join(&f.path))?.as_slice())])?;
        }
        Ok(placed)
    }
}

/// A skill's files in a session's folder, for as long as one of its programs runs.
#[derive(Debug)]
pub struct Placed {
    pub(super) at: PathBuf,
    pub command: String,
}

impl Drop for Placed {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.at) {
            tracing::warn!("What a skill's program needed is still in {}: {e}", self.at.display());
        }
    }
}

/// The command that starts a script with its arguments, each given as it is.
fn command_of(script: &str, args: &[String]) -> Result<String> {
    let quoted = |s: &str| -> Result<String> {
        if !cfg!(windows) {
            return Ok(format!("'{}'", s.replace('\'', r"'\''")));
        }
        // `cmd` reads some signs even between quotes, and has no sure way to give them on.
        if s.chars().any(|c| matches!(c, '"' | '%' | '!' | '\n' | '\r')) {
            return Err(Error::Invalid("An argument with \", %, ! or a new line in it cannot be given to a program on Windows.".into()));
        }
        Ok(format!("\"{s}\""))
    };
    let mut all = vec![match starts_with_program(script) {
        Some(program) => format!("{program} {}", quoted(script)?),
        // One with no ending says at its own top what starts it.
        None => format!("sh -c 'chmod +x \"$0\" && exec \"./$0\" \"$@\"' {}", quoted(script)?),
    }];
    for a in args {
        all.push(quoted(a)?);
    }
    Ok(all.join(" "))
}

fn put_files<'a>(folder: &Path, all: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (path, bytes) in all {
        let at = folder.join(path);
        if let Some(above) = at.parent() {
            std::fs::create_dir_all(above)?;
        }
        std::fs::write(&at, bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_is_read_from_its_top() {
        let s = read_skill("---\nname: Release notes\ndescription: \"Write release notes from a changelog.\"\n---\n\n# Release notes\nRead CHANGELOG.md first.").unwrap();
        assert_eq!((s.name.as_str(), s.description.as_str(), s.text.as_str()), ("Release notes", "Write release notes from a changelog.", "# Release notes\nRead CHANGELOG.md first."));
        assert_eq!(skill_tool(&s).name, "skill_release_notes");
        let whole = read_skill(
            "\u{feff}---\r\nname: pdf-processing\r\ndescription: >\r\n  Extract text from PDFs.\r\n  Use when a PDF is named.\r\nlicense: Apache-2.0\r\ncompatibility: Needs python3\r\nmetadata:\r\n  author: example-org\r\n  version: 1.0\r\nallowed-tools: Bash(git add:*) Read, Write\r\n---\r\nSteps.",
        )
        .unwrap();
        assert_eq!(whole.description, "Extract text from PDFs. Use when a PDF is named.");
        assert_eq!(
            (whole.licence.as_deref(), whole.compatibility.as_deref(), whole.author.as_deref(), whole.version.as_deref()),
            (Some("Apache-2.0"), Some("Needs python3"), Some("example-org"), Some("1.0"))
        );
        assert_eq!(whole.allowed_tools, ["Bash(git add:*)", "Read", "Write"]);
        // A colon inside a value, which YAML does not take and many write.
        let colon = read_skill("---\nname: a-b\ndescription: Use this when: the person says so\n---\nx").unwrap();
        assert_eq!(colon.description, "Use this when: the person says so");
        for (text, said) in [
            ("no top here", "starts with"),
            ("---\nname: ab\n", "not closed"),
            ("---\ndescription: x\n---\n", "no name"),
            ("---\nname: ab\n---\nx", "what it is for"),
            ("---\nname: '!'\ndescription: x\n---\nx", "letters"),
        ] {
            let e = read_skill(text).unwrap_err().to_string();
            assert!(e.contains(said), "{text:?}: {e}");
        }
    }

    #[test]
    fn a_script_is_started_with_its_arguments_as_they_are() {
        if cfg!(windows) {
            assert_eq!(command_of("d/a.py", &["b c".into()]).unwrap(), "python \"d/a.py\" \"b c\"");
            assert!(command_of("d/a.py", &["%PATH%".into()]).is_err());
            return;
        }
        assert_eq!(command_of("d/scripts/a.py", &["it's; rm -rf ~".into(), "$(x)".into()]).unwrap(), r"python3 'd/scripts/a.py' 'it'\''s; rm -rf ~' '$(x)'");
        assert!(command_of("d/scripts/run", &[]).unwrap().contains("'d/scripts/run'"));
    }

    #[test]
    fn a_path_stays_in_the_skills_folder() {
        assert_eq!(inner("./references/a.md").as_deref(), Some("references/a.md"));
        assert_eq!(inner("scripts\\a.py").as_deref(), Some("scripts/a.py"));
        for bad in ["../a", "a/../../b", "", "/", "a/\0b"] {
            assert!(inner(bad).is_none(), "{bad:?}");
        }
        assert_eq!(inner("/etc/passwd").as_deref(), Some("etc/passwd"), "from the skill's folder on, whatever it is written as");
    }
}
