//! A vault's index (DECISIONS I9, research note 46): every note read once and kept in memory, every other file known
//! by its path, so that a link can be followed, the notes that link to one found, the graph drawn and the vault
//! searched without reading the files again. A file that changes is read again by itself (`refresh`).
//!
//! Which note a link means, when it does not say its whole path, is Demido's rule (Obsidian's is not written down):
//! the path as written from the vault's root; then from the linking note's folder; then by name, whatever its
//! capitals, the one in the linking note's folder first, then the one with the shortest path.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;
use utoipa::ToSchema;

use super::markdown::{self, Form, Heading, Link};
use crate::folder::named;
use crate::sessions::find::{Query, fold};

/// Folders that are never read: Obsidian's own settings and trash, a repository's history, and any other folder or
/// file whose name starts with a dot (as Obsidian hides them), Demido's half-written files among them.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}
/// A note larger than this is known by its path and not read.
const LARGEST_NOTE: u64 = 4 * 1024 * 1024;
/// The most files a vault's index knows.
const MOST_FILES: usize = 200_000;

/// A note, read.
#[derive(Clone, Debug)]
pub struct Note {
    pub path: String,
    /// Its name without `.md`.
    pub title: String,
    pub read: markdown::Read,
    pub size: u64,
    pub modified: Option<i64>,
    /// Its text, for searching and for the lines around a link.
    pub text: String,
}

/// A note as the list shows it.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = NoteSummary)]
pub struct Summary {
    pub path: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub tags: Vec<String>,
    /// Links from it, and links to it.
    pub links_out: usize,
    pub links_in: usize,
    pub words: usize,
    pub size: u64,
    pub modified: Option<i64>,
}

/// A link of a note, with where it leads.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Followed {
    #[serde(flatten)]
    pub link: Link,
    /// The file it leads to, from the vault's root; none when there is no such file yet.
    pub to: Option<String>,
    /// Where following it would make the note that is not there yet.
    pub would_be: Option<String>,
}

/// A note, whole, as the vault window shows it beside its text.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = NoteShown)]
pub struct Shown {
    #[serde(flatten)]
    pub summary: Summary,
    #[schema(value_type = Object)]
    pub properties: Map<String, Value>,
    pub properties_problem: Option<String>,
    pub headings: Vec<Heading>,
    pub blocks: Vec<String>,
    pub links: Vec<Followed>,
    /// The notes that link to it, each link with its line.
    pub backlinks: Vec<Mention>,
    /// The notes that name it (its title or an alias) without linking to it.
    pub unlinked: Vec<Mention>,
}

/// A line of a note that mentions another.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Mention {
    pub from: String,
    pub title: String,
    pub line: usize,
    /// The line, as it reads.
    pub text: String,
    /// Where the mention is in the note's text, in bytes.
    pub start: usize,
    pub end: usize,
}

/// The vault as a graph: its notes, the files they link to, and the notes linked to that are not there yet.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub links: Vec<Edge>,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Node {
    /// The file's path; for a note not there yet, `?` and its name as linked.
    pub id: String,
    pub title: String,
    /// `note`, `file` (an attachment), or `missing` (linked to, not there yet).
    pub kind: String,
    pub tags: Vec<String>,
    /// How many links it has, both ways.
    pub degree: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Edge {
    pub source: String,
    pub target: String,
    /// How many links between the two, from the source.
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct TagCount {
    /// As first written, without `#`.
    pub tag: String,
    /// The notes that have it.
    pub notes: usize,
}

/// A note that matches a search, with the lines that do.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = NoteFound)]
pub struct Found {
    pub path: String,
    pub title: String,
    pub lines: Vec<FoundLine>,
    /// When it last changed, in milliseconds since 1970.
    pub modified: Option<i64>,
    /// How many of its lines have one of the words.
    pub in_all: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct FoundLine {
    pub line: usize,
    pub text: String,
}

/// Obsidian's own settings that matter when Demido writes in its vault (`.obsidian/app.json`, research note 46).
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Settings {
    /// `root`, `current` (beside the note being written) or `folder` (`new_notes_folder`).
    pub new_notes: String,
    pub new_notes_folder: String,
    /// Where new attachments go: `/` for the root, `./` beside the note, `./name` a folder beside it, or a folder.
    pub attachments: String,
    /// `shortest`, `relative` or `absolute`.
    pub link_format: String,
    pub markdown_links: bool,
    /// Links are updated when a file is renamed (Obsidian's default).
    pub update_links: bool,
}

impl Settings {
    /// Read from the vault's `.obsidian/app.json`, when Obsidian has opened it; Obsidian's defaults otherwise.
    pub fn of(root: &Path) -> Settings {
        let app: Value = std::fs::read_to_string(root.join(".obsidian").join("app.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let text = |k: &str, or: &str| app.get(k).and_then(Value::as_str).unwrap_or(or).to_string();
        Settings {
            new_notes: text("newFileLocation", "root"),
            new_notes_folder: text("newFileFolderPath", ""),
            attachments: text("attachmentFolderPath", "/"),
            link_format: text("newLinkFormat", "shortest"),
            markdown_links: app.get("useMarkdownLinks").and_then(Value::as_bool).unwrap_or(false),
            update_links: app.get("alwaysUpdateLinks").and_then(Value::as_bool).unwrap_or(true),
        }
    }
}

/// A change to a note's text: what replaces the bytes from `start` to `end`, so that its link number `link` leads to
/// `to`.
#[derive(Clone, Debug, PartialEq)]
struct Edit {
    link: usize,
    start: usize,
    end: usize,
    with: String,
    to: String,
}

/// A vault, known.
#[derive(Debug)]
pub struct Index {
    pub root: PathBuf,
    pub notes: BTreeMap<String, Note>,
    /// Every file, notes among them, by its path from the root.
    pub files: BTreeSet<String>,
    /// Each file by its name in small letters, and each note by its name without `.md` too.
    names: HashMap<String, Vec<String>>,
    pub settings: Settings,
}

fn is_note(path: &str) -> bool {
    path.to_lowercase().ends_with(".md")
}

/// A file a note links to that is not a note, by its ending: what Obsidian opens itself.
fn is_attachment(path: &str) -> bool {
    const ENDINGS: [&str; 22] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif", "pdf", "mp3", "wav", "m4a", "ogg", "flac", "3gp", "webm", "mp4", "mov", "mkv", "ogv", "canvas", "base"];
    file_name(path).rsplit_once('.').is_some_and(|(stem, e)| !stem.is_empty() && ENDINGS.contains(&e.to_lowercase().as_str()))
}

/// A name as links are looked for by: in small letters, and an accent in one with its letter. A Mac writes them apart in the
/// names of files.
fn small(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(f, _)| f)
}

/// A path from the root with `.` and `..` worked out; none when it would leave the root.
fn normal(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// A path's parts as an address writes them: spaces and the few characters Markdown would read otherwise, encoded.
fn encoded(path: &str) -> String {
    path.chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '(' => "%28".to_string(),
            ')' => "%29".to_string(),
            '<' => "%3C".to_string(),
            '>' => "%3E".to_string(),
            '#' => "%23".to_string(),
            '%' => "%25".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// When a file last changed, in milliseconds since 1970.
fn modified_of(meta: &std::fs::Metadata) -> Option<i64> {
    meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64)
}

/// The line of a text around a byte, as it reads, at most about 300 characters around it.
fn line_around(text: &str, at: usize) -> String {
    let start = text[..at.min(text.len())].rfind('\n').map_or(0, |n| n + 1);
    let end = text[at.min(text.len())..].find('\n').map_or(text.len(), |n| at + n);
    let line = text[start..end].trim();
    if line.chars().count() <= 300 { line.to_string() } else { format!("{}…", line.chars().take(300).collect::<String>()) }
}

/// A line as a search shows it: whole, or, when it is long, the piece of it the words are in.
fn around(line: &str, words: &[String]) -> String {
    if line.chars().count() <= 200 {
        return line.to_string();
    }
    let (before, hit, after) = Query::of_words(words).cut(line);
    format!("{before}{hit}{after}")
}

impl Index {
    /// Reads a vault: every file under its root but the skipped ones, each note read.
    pub fn build(root: &Path) -> Index {
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut index = Index { settings: Settings::of(&root), root, notes: BTreeMap::new(), files: BTreeSet::new(), names: HashMap::new() };
        index.catch_up();
        index
    }

    /// Looks through the whole vault, and reads again what is not as it is known: changes are told by the watcher a
    /// moment late, and not at all for some folders (one on the network).
    pub fn catch_up(&mut self) {
        self.settings = Settings::of(&self.root);
        let mut gone = self.files.clone();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let name = named::text_of(&entry.file_name());
                if skipped(&name) {
                    continue;
                }
                let path = entry.path();
                // A link is followed only to what is inside the vault, and a folder only once.
                let Ok(real) = path.canonicalize() else { continue };
                if !real.starts_with(&self.root) {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&real) else { continue };
                if meta.is_dir() {
                    if entry.file_type().is_ok_and(|t| !t.is_symlink()) {
                        stack.push(path);
                    }
                    continue;
                }
                let rel = self.relative(&path);
                if gone.remove(&rel) && self.notes.get(&rel).is_none_or(|n| n.size == meta.len() && n.modified == modified_of(&meta)) {
                    continue;
                }
                self.remove(&rel);
                if self.files.len() < MOST_FILES {
                    self.add(&rel, &meta);
                }
            }
        }
        for rel in gone {
            self.remove(&rel);
        }
    }

    /// A path under the root, from it, with `/`.
    pub fn relative(&self, path: &Path) -> String {
        let within = path.strip_prefix(&self.root).unwrap_or(path);
        within
            .components()
            .filter_map(|c| match c {
                Component::Normal(n) => Some(named::text_of(n)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    fn add(&mut self, rel: &str, meta: &std::fs::Metadata) {
        self.files.insert(rel.to_string());
        let name = small(file_name(rel));
        self.names.entry(name.clone()).or_default().push(rel.to_string());
        if is_note(rel) {
            let stem = name.trim_end_matches(".md").to_string();
            self.names.entry(stem).or_default().push(rel.to_string());
            // Without the mark some programs put at the start, as the window has it: places in it are counted from there.
            let text = if meta.len() <= LARGEST_NOTE { std::fs::read(self.root.join(named::path_of(rel))).map(|b| crate::folder::letters::text_of(&b)).unwrap_or_default() } else { String::new() };
            let read = markdown::read(&text);
            let title = file_name(rel);
            let title = title[..title.len() - 3].to_string();
            self.notes.insert(rel.to_string(), Note { path: rel.to_string(), title, read, size: meta.len(), modified: modified_of(meta), text });
        }
    }

    fn remove(&mut self, rel: &str) {
        if !self.files.remove(rel) {
            return;
        }
        self.notes.remove(rel);
        let name = small(file_name(rel));
        let keys = if is_note(rel) { vec![name.clone(), name.trim_end_matches(".md").to_string()] } else { vec![name] };
        for key in keys {
            if let Some(list) = self.names.get_mut(&key) {
                list.retain(|p| p != rel);
                if list.is_empty() {
                    self.names.remove(&key);
                }
            }
        }
    }

    /// Reads a path again as it is now on disk: a file added, changed or gone, or a folder (all under it).
    pub fn refresh(&mut self, rel: &str) {
        let rel = rel.trim_matches('/');
        if rel.split('/').any(skipped) {
            return;
        }
        let full = self.root.join(named::path_of(rel));
        // A folder gone, or come: what was under it is forgotten, and what is there now read.
        let under: Vec<String> = self.files.iter().filter(|p| p.starts_with(&format!("{rel}/"))).cloned().collect();
        for p in under {
            self.remove(&p);
        }
        self.remove(rel);
        match std::fs::metadata(&full) {
            Ok(meta) if meta.is_dir() => {
                let inner = Index::build(&full);
                for path in inner.files {
                    if let Ok(meta) = std::fs::metadata(full.join(named::path_of(&path))) {
                        self.add(&format!("{rel}/{path}"), &meta);
                    }
                }
            }
            Ok(meta) => {
                if full.canonicalize().is_ok_and(|real| real.starts_with(&self.root)) {
                    self.add(rel, &meta);
                }
            }
            Err(_) => {}
        }
        if rel == ".obsidian/app.json" || rel.starts_with(".obsidian") {
            self.settings = Settings::of(&self.root);
        }
    }

    /// Obsidian's settings read again (they are in a skipped folder).
    pub fn settings_changed(&mut self) {
        self.settings = Settings::of(&self.root);
    }

    /// The file a link means, from the note `from`; none when there is no such file.
    pub fn resolve(&self, target: &str, from: &str) -> Option<String> {
        let t = target.trim().trim_start_matches('/');
        if t.is_empty() {
            return self.files.contains(from).then(|| from.to_string());
        }
        let exact = |p: &str| -> Option<String> {
            if self.files.contains(p) {
                return Some(p.to_string());
            }
            let md = format!("{p}.md");
            if self.files.contains(&md) {
                return Some(md);
            }
            None
        };
        if let Some(found) = exact(t) {
            return Some(found);
        }
        if let Some(beside) = normal(&format!("{}/{t}", folder_of(from)))
            && let Some(found) = exact(&beside)
        {
            return Some(found);
        }
        // By name, whatever its capitals: in the linking note's folder first, then the shortest path.
        let lower = small(t);
        let name = file_name(&lower);
        let mut candidates: Vec<&String> = self.names.get(name).into_iter().flatten().collect();
        if lower.contains('/') {
            candidates.retain(|p| {
                let p = small(p);
                p.ends_with(&lower) || p.ends_with(&format!("{lower}.md"))
            });
        }
        candidates.sort_by(|a, b| {
            let here = |p: &str| folder_of(p) == folder_of(from);
            here(b).cmp(&here(a)).then(a.matches('/').count().cmp(&b.matches('/').count())).then(a.len().cmp(&b.len())).then(a.cmp(b))
        });
        candidates.first().map(|p| p.to_string())
    }

    /// Where a note for a link that leads nowhere would be made: the link's own folder when it names one, else where
    /// Obsidian's settings put new notes.
    pub fn would_be(&self, target: &str, from: &str) -> String {
        let t = target.trim().trim_start_matches('/');
        let with_md = if is_note(t) || is_attachment(t) { t.to_string() } else { format!("{t}.md") };
        if t.contains('/') {
            return normal(&with_md).unwrap_or(with_md);
        }
        match self.settings.new_notes.as_str() {
            "current" if !folder_of(from).is_empty() => format!("{}/{with_md}", folder_of(from)),
            "folder" if !self.settings.new_notes_folder.trim_matches('/').is_empty() => format!("{}/{with_md}", self.settings.new_notes_folder.trim_matches('/')),
            _ => with_md,
        }
    }

    /// The link to `to` written from `from` as Obsidian's settings would write it: the shortest name that still leads
    /// there, the path relative to `from`, or the path from the root.
    pub fn link_name(&self, to: &str, from: &str, keep_md: bool) -> String {
        let bare = |p: &str| if is_note(p) && !keep_md { p[..p.len() - 3].to_string() } else { p.to_string() };
        match self.settings.link_format.as_str() {
            "absolute" => bare(to),
            "relative" => {
                let from_dir: Vec<&str> = folder_of(from).split('/').filter(|s| !s.is_empty()).collect();
                let to_parts: Vec<&str> = to.split('/').collect();
                let common = from_dir.iter().zip(&to_parts).take_while(|(a, b)| a == b).count();
                let mut parts: Vec<String> = std::iter::repeat_n("..".to_string(), from_dir.len() - common).collect();
                parts.extend(to_parts[common..].iter().map(|s| s.to_string()));
                bare(&parts.join("/"))
            }
            _ => {
                let name = bare(file_name(to));
                if self.resolve(&name, from).as_deref() == Some(to) { name } else { bare(to) }
            }
        }
    }

    /// A note's links, each with where it leads.
    pub fn followed(&self, note: &Note) -> Vec<Followed> {
        note.read
            .links
            .iter()
            .map(|l| {
                let to = self.resolve(&l.target, &note.path);
                let would_be = to.is_none().then(|| self.would_be(&l.target, &note.path));
                Followed { link: l.clone(), to, would_be }
            })
            .collect()
    }

    fn summary(&self, note: &Note, links_in: usize) -> Summary {
        Summary {
            path: note.path.clone(),
            title: note.title.clone(),
            aliases: note.read.aliases.clone(),
            tags: note.read.tags.clone(),
            links_out: note.read.links.len(),
            links_in,
            words: note.read.words,
            size: note.size,
            modified: note.modified,
        }
    }

    /// How many links lead to each file.
    fn incoming(&self) -> HashMap<String, usize> {
        let mut counts = HashMap::new();
        for note in self.notes.values() {
            for l in &note.read.links {
                if let Some(to) = self.resolve(&l.target, &note.path)
                    && to != note.path
                {
                    *counts.entry(to).or_insert(0) += 1;
                }
            }
        }
        counts
    }

    /// Every note, by path.
    pub fn summaries(&self) -> Vec<Summary> {
        let incoming = self.incoming();
        self.notes.values().map(|n| self.summary(n, incoming.get(&n.path).copied().unwrap_or(0))).collect()
    }

    /// The links that lead to a file, from every note but itself.
    pub fn backlinks(&self, path: &str) -> Vec<Mention> {
        let mut out = Vec::new();
        for note in self.notes.values().filter(|n| n.path != path) {
            for l in &note.read.links {
                if self.resolve(&l.target, &note.path).as_deref() == Some(path) {
                    out.push(Mention { from: note.path.clone(), title: note.title.clone(), line: l.line, text: line_around(&note.text, l.start), start: l.start, end: l.end });
                }
            }
        }
        out
    }

    /// Where other notes name a note (its title, or an alias) without linking to it: whole words, whatever their
    /// capitals, outside links. At most `most`.
    pub fn unlinked(&self, path: &str, most: usize) -> Vec<Mention> {
        let Some(note) = self.notes.get(path) else { return Vec::new() };
        let names: Vec<String> = std::iter::once(note.title.clone()).chain(note.read.aliases.iter().cloned()).filter(|n| n.chars().count() >= 3).map(|n| small(&n)).collect();
        let mut out = Vec::new();
        for other in self.notes.values().filter(|n| n.path != path) {
            let lower = other.text.to_lowercase();
            // Small letters can change a text's length; only where they do not is a place in one a place in the other.
            if lower.len() != other.text.len() {
                continue;
            }
            for name in &names {
                let mut from = 0;
                while let Some(found) = lower[from..].find(name.as_str()) {
                    let (start, end) = (from + found, from + found + name.len());
                    from = end;
                    let word = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
                    if !word(lower[..start].chars().next_back()) || !word(lower[end..].chars().next()) {
                        continue;
                    }
                    if other.read.links.iter().any(|l| l.start <= start && end <= l.end) {
                        continue;
                    }
                    // Not in its properties at the top.
                    if other.text.starts_with("---") && other.text[3..].find("\n---").is_some_and(|close| start < close + 3) {
                        continue;
                    }
                    let line = other.text[..start].matches('\n').count() + 1;
                    out.push(Mention { from: other.path.clone(), title: other.title.clone(), line, text: line_around(&other.text, start), start, end });
                    if out.len() >= most {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// A note, whole.
    pub fn shown(&self, path: &str) -> Option<Shown> {
        let note = self.notes.get(path)?;
        let backlinks = self.backlinks(path);
        Some(Shown {
            summary: self.summary(note, backlinks.len()),
            properties: note.read.properties.clone(),
            properties_problem: note.read.properties_problem.clone(),
            headings: note.read.headings.clone(),
            blocks: note.read.blocks.clone(),
            links: self.followed(note),
            backlinks,
            unlinked: self.unlinked(path, 50),
        })
    }

    /// The vault as a graph.
    pub fn graph(&self) -> Graph {
        let mut nodes: BTreeMap<String, Node> =
            self.notes.values().map(|n| (n.path.clone(), Node { id: n.path.clone(), title: n.title.clone(), kind: "note".into(), tags: n.read.tags.clone(), degree: 0 })).collect();
        let mut edges: BTreeMap<(String, String), usize> = BTreeMap::new();
        for note in self.notes.values() {
            for l in &note.read.links {
                if l.target.is_empty() {
                    continue;
                }
                let to = match self.resolve(&l.target, &note.path) {
                    Some(to) if to == note.path => continue,
                    Some(to) => {
                        if !nodes.contains_key(&to) {
                            nodes.insert(to.clone(), Node { id: to.clone(), title: file_name(&to).to_string(), kind: "file".into(), tags: Vec::new(), degree: 0 });
                        }
                        to
                    }
                    None => {
                        let id = format!("?{}", l.target.to_lowercase());
                        nodes.entry(id.clone()).or_insert_with(|| Node { id: id.clone(), title: file_name(&l.target).to_string(), kind: "missing".into(), tags: Vec::new(), degree: 0 });
                        id
                    }
                };
                *edges.entry((note.path.clone(), to)).or_insert(0) += 1;
            }
        }
        for (source, target) in edges.keys() {
            if let Some(n) = nodes.get_mut(source) {
                n.degree += 1;
            }
            if let Some(n) = nodes.get_mut(target) {
                n.degree += 1;
            }
        }
        Graph { nodes: nodes.into_values().collect(), links: edges.into_iter().map(|((source, target), count)| Edge { source, target, count }).collect() }
    }

    /// Every tag, with how many notes have it; the same whatever its capitals, written as first seen.
    pub fn tags(&self) -> Vec<TagCount> {
        let mut seen: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for note in self.notes.values() {
            for tag in &note.read.tags {
                seen.entry(tag.to_lowercase()).or_insert_with(|| (tag.clone(), 0)).1 += 1;
            }
        }
        seen.into_values().map(|(tag, notes)| TagCount { tag, notes }).collect()
    }

    /// The notes that match a search: words that must all be there (in the title, an alias or the text), `"a phrase"`,
    /// `-word` for one that must not, `tag:a` (with the tags nested under it), `path:a`, `file:a`. The best first: a
    /// match in the title, then in an alias, then the most matching lines.
    pub fn search(&self, query: &str, most: usize) -> Vec<Found> {
        let mut words: Vec<String> = Vec::new();
        let mut not: Vec<String> = Vec::new();
        let (mut tags, mut paths, mut files) = (Vec::new(), Vec::new(), Vec::new());
        let mut rest = query.trim();
        while !rest.is_empty() {
            let (token, after) = if let Some(inner) = rest.strip_prefix('"') {
                match inner.find('"') {
                    Some(end) => (inner[..end].to_string(), &inner[end + 1..]),
                    None => (inner.to_string(), ""),
                }
            } else if let Some(inner) = rest.strip_prefix("-\"") {
                let end = inner.find('"').unwrap_or(inner.len());
                not.push(fold(&inner[..end]));
                rest = inner.get(end + 1..).unwrap_or("").trim_start();
                continue;
            } else {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                (rest[..end].to_string(), &rest[end..])
            };
            rest = after.trim_start();
            let lower = fold(&token);
            if let Some(t) = lower.strip_prefix("tag:") {
                tags.push(t.trim_start_matches('#').to_string());
            } else if let Some(p) = lower.strip_prefix("path:") {
                paths.push(p.to_string());
            } else if let Some(f) = lower.strip_prefix("file:") {
                files.push(f.to_string());
            } else if let Some(n) = lower.strip_prefix('-').filter(|n| !n.is_empty()) {
                not.push(n.to_string());
            } else if !lower.is_empty() {
                words.push(lower);
            }
        }
        if words.is_empty() && tags.is_empty() && paths.is_empty() && files.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(usize, Found)> = Vec::new();
        for note in self.notes.values() {
            let title = fold(&note.title);
            let aliases: Vec<String> = note.read.aliases.iter().map(|a| fold(a)).collect();
            let text = fold(&note.text);
            let has = |w: &str| title.contains(w) || aliases.iter().any(|a| a.contains(w)) || text.contains(w);
            if !words.iter().all(|w| has(w)) || not.iter().any(|w| has(w)) {
                continue;
            }
            if !tags.iter().all(|t| {
                note.read.tags.iter().any(|nt| {
                    let nt = fold(nt);
                    nt == *t || nt.starts_with(&format!("{t}/"))
                })
            }) {
                continue;
            }
            if !paths.iter().all(|p| fold(&note.path).contains(p)) || !files.iter().all(|f| title.contains(f)) {
                continue;
            }
            let mut lines = Vec::new();
            for (i, line) in note.text.lines().enumerate() {
                let l = fold(line);
                let has = words.iter().filter(|w| l.contains(w.as_str())).count();
                if has > 0 {
                    lines.push((has, i, line));
                }
            }
            let in_all = lines.len();
            let score = if words.iter().any(|w| title.contains(w)) {
                10_000
            } else if words.iter().any(|w| aliases.iter().any(|a| a.contains(w))) {
                5_000
            } else {
                0
            } + in_all;
            // The lines with the most of the words, as they come in the note.
            lines.sort_by_key(|(has, i, _)| (std::cmp::Reverse(*has), *i));
            lines.truncate(3);
            lines.sort_by_key(|(_, i, _)| *i);
            let lines = lines.into_iter().map(|(_, i, line)| FoundLine { line: i + 1, text: around(line.trim(), &words) }).collect();
            found.push((score, Found { path: note.path.clone(), title: note.title.clone(), lines, modified: note.modified, in_all }));
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
        found.into_iter().take(most).map(|(_, f)| f).collect()
    }

    /// Every note by its path, with its title, its other names and when it last changed.
    pub(crate) fn notes(&self) -> impl Iterator<Item = (&str, &str, &[String], Option<i64>)> {
        self.notes.values().map(|n| (n.path.as_str(), n.title.as_str(), n.read.aliases.as_slice(), n.modified))
    }

    /// Each file that moves when a file or a folder is renamed, by its old path and its new one.
    pub fn moves_of(&self, from: &str, to: &str) -> Vec<(String, String)> {
        let (from, to) = (from.trim_matches('/'), to.trim_matches('/'));
        if self.files.contains(from) {
            return vec![(from.to_string(), to.to_string())];
        }
        self.files.iter().filter_map(|f| f.strip_prefix(&format!("{from}/")).map(|rest| (f.clone(), format!("{to}/{rest}")))).collect()
    }

    /// What the links of each note must lead to once files are moved (`moved`: each file's old path and new one), by the
    /// note's path after the move: only the links a move can touch. Asked before the move.
    pub fn plan_moves(&self, moved: &[(String, String)]) -> BTreeMap<String, Wants> {
        let map: HashMap<&str, &str> = moved.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let mut plan: BTreeMap<String, Wants> = BTreeMap::new();
        for note in self.notes.values() {
            let moves = map.get(note.path.as_str());
            for l in note.read.links.iter().filter(|l| !l.target.is_empty()) {
                let Some(was) = self.resolve(&l.target, &note.path) else { continue };
                let goes = map.get(was.as_str());
                // A link to a moved file, or any link in a moved note.
                if goes.is_some() || moves.is_some() {
                    let want = goes.map_or(was.clone(), |p| p.to_string());
                    plan.entry(moves.map_or(note.path.clone(), |p| p.to_string())).or_default().insert(l.target.clone(), want);
                }
            }
        }
        plan
    }

    /// A note's text with its links made to lead where they should. Asked after the move, of the text as it is on disk
    /// now and not as it was indexed: another program may have written the note since, and a link is where it is in this
    /// text only. A link is written only if the note then reads as it did but for where that link leads.
    pub fn relinked(&self, text: &str, note: &str, wants: &Wants) -> Relinked {
        let before = markdown::read(text);
        let edits: Vec<Edit> = before
            .links
            .iter()
            .enumerate()
            .filter_map(|(n, link)| {
                let want = wants.get(&link.target)?;
                (self.resolve(&link.target, note).as_ref() != Some(want)).then(|| self.edit(text, note, n, link, want))
            })
            .collect();
        let mut out = Relinked { text: text.to_string(), links: edits.len(), refused: 0 };
        if edits.is_empty() {
            return out;
        }
        let all: Vec<&Edit> = edits.iter().collect();
        if let Some(whole) = self.tried(text, note, &before, &all) {
            out.text = whole;
            return out;
        }
        // One of them does not come out right (a new name with a `#` or a quote in it): the others are still made.
        let mut good: Vec<&Edit> = Vec::new();
        for edit in &edits {
            good.push(edit);
            match self.tried(text, note, &before, &good) {
                Some(better) => out.text = better,
                None => {
                    good.pop();
                    out.refused += 1;
                }
            }
        }
        out.links -= out.refused;
        out
    }

    fn edit(&self, text: &str, note: &str, n: usize, link: &Link, want: &str) -> Edit {
        let name = self.link_name(want, note, link.target.to_lowercase().ends_with(".md"));
        let name = if link.form == Form::Markdown { encoded(&name) } else { name };
        let (start, end, with) = match link.target_at {
            Some((start, end)) => (start, end, name),
            // Its address is given elsewhere in the note, maybe for other links too: this one gets its own.
            None => {
                let anchor = match (&link.heading, &link.block) {
                    (_, Some(b)) => format!("#^{b}"),
                    (Some(h), None) => format!("#{}", encoded(h)),
                    _ => String::new(),
                };
                let whole = &text[link.start..link.end];
                let shown = whole.rsplit_once("][").map_or(whole.trim_end_matches(']'), |(shown, _)| shown);
                (link.start, link.end, format!("{shown}]({name}{anchor})"))
            }
        };
        Edit { link: n, start, end, with, to: want.to_string() }
    }

    /// The text with these edits made, if it then reads as it did but for where those links lead.
    fn tried(&self, text: &str, note: &str, before: &markdown::Read, edits: &[&Edit]) -> Option<String> {
        let mut sorted = edits.to_vec();
        sorted.sort_by_key(|e| e.start);
        if sorted.windows(2).any(|w| w[1].start < w[0].end) {
            return None;
        }
        let mut out = String::with_capacity(text.len() + 64);
        let mut at = 0;
        for e in sorted {
            out.push_str(text.get(at..e.start)?);
            out.push_str(&e.with);
            at = e.end;
        }
        out.push_str(text.get(at..)?);
        let after = markdown::read(&out);
        let as_it_was = after.links.len() == before.links.len()
            && after.properties_problem.is_some() == before.properties_problem.is_some()
            && after.links.iter().zip(&before.links).enumerate().all(|(n, (new, old))| {
                (&new.heading, &new.block, &new.shown, new.embed, new.form) == (&old.heading, &old.block, &old.shown, old.embed, old.form)
                    && match edits.iter().find(|e| e.link == n) {
                        Some(e) => self.resolve(&new.target, note).as_ref() == Some(&e.to),
                        None => new.target == old.target,
                    }
            });
        as_it_was.then_some(out)
    }
}

/// What each link of a note must lead to, by its target as written in the note.
pub type Wants = BTreeMap<String, String>;

/// A note's text with its links made to lead where they should.
#[derive(Clone, Debug, PartialEq)]
pub struct Relinked {
    pub text: String,
    /// How many links were written anew.
    pub links: usize,
    /// How many could not be: the new name cannot be written in a link of that kind.
    pub refused: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(files: &[(&str, &str)]) -> crate::testing::TempDir {
        let dir = crate::testing::TempDir::new("demido-vault-index");
        for (path, text) in files {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        dir
    }

    #[test]
    fn links_are_followed_as_obsidian_does_and_the_graph_and_the_tags_come_from_them() {
        let dir = vault(&[
            ("Home.md", "---\ntags: [start]\n---\nSee [[Inertia]], [[physics/Forces#Net]], [[notes/Idea]], [[Missing one]] and ![[pic.png]]. #start"),
            ("physics/Inertia.md", "Objects keep moving. Back to [[Home]]. #physics/mechanics"),
            ("physics/Forces.md", "# Net\nForces add up. See [[Inertia]] and [the home](../Home.md)."),
            ("notes/Idea.md", "An idea about inertia and forces."),
            ("other/Idea.md", "Another idea."),
            ("pic.png", "not really a picture"),
            (".obsidian/app.json", "{\"newFileLocation\": \"folder\", \"newFileFolderPath\": \"Inbox\"}"),
            (".trash/Old.md", "[[Home]]"),
        ]);
        let index = Index::build(&dir);
        assert_eq!(index.notes.len(), 5, "the trash and Obsidian's settings are not read");
        assert_eq!(index.resolve("Inertia", "Home.md").as_deref(), Some("physics/Inertia.md"), "by name");
        assert_eq!(index.resolve("Idea", "notes/Idea.md").as_deref(), Some("notes/Idea.md"));
        assert_eq!(index.resolve("idea", "other/x.md").as_deref(), Some("other/Idea.md"), "the one beside the linking note first, whatever the capitals");
        assert_eq!(index.resolve("../Home.md", "physics/Forces.md").as_deref(), Some("Home.md"), "from the note's folder");
        assert_eq!(index.resolve("Missing one", "Home.md"), None);
        assert_eq!(index.would_be("Missing one", "Home.md"), "Inbox/Missing one.md", "where Obsidian's settings put new notes");
        assert_eq!(index.would_be("drafts/New", "Home.md"), "drafts/New.md", "a link's own folder");

        let home = index.shown("Home.md").unwrap();
        assert_eq!(home.backlinks.iter().map(|m| m.from.as_str()).collect::<Vec<_>>(), ["physics/Forces.md", "physics/Inertia.md"]);
        assert_eq!(home.links.iter().filter(|l| l.to.is_none()).count(), 1);
        let inertia = index.shown("physics/Inertia.md").unwrap();
        assert_eq!(inertia.unlinked.iter().map(|m| m.from.as_str()).collect::<Vec<_>>(), ["notes/Idea.md"], "named, not linked");

        let graph = index.graph();
        let kinds: Vec<(&str, &str)> = graph.nodes.iter().map(|n| (n.id.as_str(), n.kind.as_str())).collect();
        assert!(kinds.contains(&("?missing one", "missing")) && kinds.contains(&("pic.png", "file")), "{kinds:?}");
        assert!(graph.links.iter().any(|e| e.source == "Home.md" && e.target == "physics/Inertia.md"));
        let tags: Vec<(String, usize)> = index.tags().into_iter().map(|t| (t.tag, t.notes)).collect();
        assert_eq!(tags, [("physics/mechanics".to_string(), 1), ("start".to_string(), 1)]);
    }

    /// Notepad writes a mark at the start of a file, and older programs western text in letters of their own.
    #[test]
    fn a_note_with_a_mark_or_in_other_letters_is_read_as_any() {
        let dir = vault(&[("Marked.md", "\u{feff}---\ntags: [due]\n---\nAll about inertia."), ("Inertia.md", "x")]);
        std::fs::write(dir.join("Old.md"), b"Un caff\xe8 con [[Marked]]").unwrap();
        let index = Index::build(&dir);
        assert_eq!(index.notes["Marked.md"].read.tags, ["due"]);
        // Counted as the window counts them, which is not shown the mark.
        let named = &index.shown("Inertia.md").unwrap().unlinked[0];
        assert_eq!((named.from.as_str(), named.start), ("Marked.md", "---\ntags: [due]\n---\nAll about ".len()));
        assert_eq!(index.search("caffè", 10)[0].path, "Old.md");
        assert_eq!(index.shown("Marked.md").unwrap().backlinks[0].from, "Old.md");
    }

    /// A Mac writes "è" in a name as an "e" and its accent; everybody types it as one letter.
    #[test]
    fn a_link_finds_a_note_whose_name_came_from_a_mac() {
        let dir = vault(&[("Posti/Caffe\u{300}.md", "x"), ("Home.md", "[[Caff\u{e8}]] and [[posti/caff\u{e8}]]")]);
        let index = Index::build(&dir);
        assert_eq!(index.resolve("Caff\u{e8}", "Home.md").as_deref(), Some("Posti/Caffe\u{300}.md"));
        assert_eq!(index.resolve("posti/caff\u{e8}", "Home.md").as_deref(), Some("Posti/Caffe\u{300}.md"));
        assert_eq!(index.shown("Posti/Caffe\u{300}.md").unwrap().backlinks.len(), 2);
    }

    #[test]
    fn a_search_reads_words_phrases_and_tags_and_the_best_comes_first() {
        let dir = vault(&[
            ("Inertia.md", "Objects keep moving.\nInertia is resistance. #physics/mechanics"),
            ("Notes.md", "I read about inertia today.\nNothing else."),
            ("Cooking.md", "Bread rises. #food"),
        ]);
        let index = Index::build(&dir);
        let found: Vec<String> = index.search("inertia", 10).into_iter().map(|f| f.path).collect();
        assert_eq!(found, ["Inertia.md", "Notes.md"], "a match in the title first");
        assert_eq!(index.search("inertia -today", 10).len(), 1);
        assert_eq!(index.search("tag:physics", 10)[0].path, "Inertia.md", "a tag finds the ones nested under it");
        assert_eq!(index.search("\"bread rises\"", 10)[0].lines[0].text, "Bread rises. #food");
        assert!(index.search("", 10).is_empty());
    }

    #[test]
    fn a_move_keeps_every_link_leading_where_it_did() {
        let dir = vault(&[("Home.md", "[[Inertia]] and [[Inertia#Why|why]] and [x](Inertia.md) and ![[Inertia]]"), ("physics/Inertia.md", "[[Home]]"), ("physics/Other.md", "[[Inertia]]")]);
        let before = Index::build(&dir);
        let moved = vec![("physics/Inertia.md".to_string(), "Laws/First law.md".to_string())];
        let plan = before.plan_moves(&moved);
        std::fs::create_dir_all(dir.join("Laws")).unwrap();
        std::fs::rename(dir.join("physics/Inertia.md"), dir.join("Laws/First law.md")).unwrap();
        let after = Index::build(&dir);
        let relinked = |note: &str| after.relinked(&std::fs::read_to_string(dir.join(note)).unwrap(), note, &plan[note]);
        assert_eq!(relinked("Home.md"), Relinked { text: "[[First law]] and [[First law#Why|why]] and [x](First%20law.md) and ![[First law]]".into(), links: 4, refused: 0 });
        assert_eq!(relinked("physics/Other.md").text, "[[First law]]");
        assert_eq!(relinked("Laws/First law.md").links, 0, "its own link to Home still leads there");
    }

    #[test]
    fn a_moved_note_s_links_are_found_in_the_text_as_it_is_now() {
        let dir = vault(&[("Home.md", "First [[Inertia]], then [[Other]]."), ("Inertia.md", "x"), ("Other.md", "y")]);
        let index = Index::build(&dir);
        let plan = index.plan_moves(&[("Inertia.md".to_string(), "Law.md".to_string())]);
        std::fs::rename(dir.join("Inertia.md"), dir.join("Law.md")).unwrap();
        let after = Index::build(&dir);
        // Another program wrote the note since it was indexed: longer, shorter, or with the link gone.
        for (now, want) in [
            ("A new first line, with é.\n\nFirst [[Inertia]], then [[Other]] and [[Inertia|it]].", "A new first line, with é.\n\nFirst [[Law]], then [[Other]] and [[Law|it]]."),
            ("[[Inertia]]", "[[Law]]"),
            ("Only words now, as many as before.", "Only words now, as many as before."),
        ] {
            assert_eq!(after.relinked(now, "Home.md", &plan["Home.md"]).text, want);
        }
    }

    #[test]
    fn only_where_a_link_leads_is_written_anew() {
        let note = "---\nsource: \"[[Old]]\"\n---\n| a | b |\n|---|---|\n| [[Old\\|shown]] | [**bold** `x`](Old.md \"A title\") |\n\n[one](<Old.md#Part one>) [two][ref] [![pic](p.png)](Old.md)\n\n[ref]: Old.md\n";
        let dir = vault(&[("Home.md", note), ("Old.md", "x"), ("p.png", "p")]);
        let index = Index::build(&dir);
        let of = |new: &str| {
            let plan = index.plan_moves(&[("Old.md".to_string(), new.to_string())]);
            std::fs::rename(dir.join("Old.md"), dir.join(new)).unwrap();
            let done = Index::build(&dir).relinked(note, "Home.md", &plan["Home.md"]);
            std::fs::rename(dir.join(new), dir.join("Old.md")).unwrap();
            done
        };
        let done = of("New name.md");
        assert_eq!(
            done.text,
            "---\nsource: \"[[New name]]\"\n---\n| a | b |\n|---|---|\n| [[New name\\|shown]] | [**bold** `x`](New%20name.md \"A title\") |\n\n[one](<New%20name.md#Part one>) [two](New%20name.md) [![pic](p.png)](New%20name.md)\n\n[ref]: Old.md\n"
        );
        assert_eq!((done.links, done.refused), (6, 0));
        // A name a wikilink cannot hold: those are left as they were, and the others still made.
        let done = of("C# notes.md");
        assert!(done.text.contains("source: \"[[Old]]\"") && done.text.contains("[[Old\\|shown]]") && done.text.contains("(C%23%20notes.md \"A title\")"), "{}", done.text);
        assert_eq!((done.links, done.refused), (4, 2));
    }

    #[test]
    fn what_changed_unseen_is_read_again() {
        let dir = vault(&[("Home.md", "[[A]]"), ("A.md", "a"), ("B.md", "b"), ("pic.png", "p")]);
        let mut index = Index::build(&dir);
        std::fs::write(dir.join("Home.md"), "Now it is [[B]].").unwrap();
        std::fs::remove_file(dir.join("A.md")).unwrap();
        std::fs::create_dir_all(dir.join("new")).unwrap();
        std::fs::write(dir.join("new/C.md"), "[[B]]").unwrap();
        index.catch_up();
        assert_eq!(index.files.iter().map(String::as_str).collect::<Vec<_>>(), ["B.md", "Home.md", "new/C.md", "pic.png"]);
        assert_eq!(index.shown("B.md").unwrap().backlinks.iter().map(|m| m.from.as_str()).collect::<Vec<_>>(), ["Home.md", "new/C.md"]);
        assert_eq!(index.resolve("A", "Home.md"), None);
    }
}
