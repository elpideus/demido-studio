//! Looking for files in a folder and all below it: by their names, and by what is written in them. What is found is given
//! as it is found; the person can stop it, and it ends by itself after a while, and says so.
//!
//! Read are texts in any of the usual encodings, the text of office documents and books (which are archives of XML), and
//! PDFs. Folders that only programs fill (`node_modules`, `target`) are looked through last, and only for names.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;
use utoipa::ToSchema;

use super::{Entry, entry_in, kinds, named, resolved};
use crate::Result;
use crate::sessions::find::{Query, fold};

/// The most that is given.
const MOST_FOUND: usize = 1_000;
/// The most files that are looked at.
const MOST_FILES: usize = 500_000;
/// Larger texts are not read.
const LARGEST_TEXT: u64 = 8_000_000;
/// Nor larger documents and PDFs.
const LARGEST_DOCUMENT: u64 = 50_000_000;
/// The most text that is taken out of a document.
const MOST_OF_A_DOCUMENT: u64 = 20_000_000;
/// So many lines of a file are shown.
const LINES: usize = 3;
/// How often it is told how far it is.
const TOLD_EVERY: Duration = Duration::from_millis(300);

/// How long one search goes on, and one the person asked to go on longer.
pub const FOR: Duration = Duration::from_secs(60);
pub const LONGER: Duration = Duration::from_secs(900);

/// A line a search found.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FileLine)]
pub struct Line {
    /// Its number, from 1; none in a document that has no lines.
    pub line: Option<u32>,
    pub before: String,
    pub hit: String,
    pub after: String,
}

/// What a search says as it goes.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = FileSearchSays)]
pub enum Says {
    Found {
        entry: Entry,
        /// Its name has every word.
        by_name: bool,
        /// Where what was looked for is written in it: the first few.
        lines: Vec<Line>,
        /// How many lines have a word of it.
        matches: u32,
    },
    /// How far it is.
    Looked { files: usize, folder: String },
    /// It ended. `why`: `all` when everything was looked at, `many` when as much was found as is shown, `time`, `files`
    /// (more files than are looked at).
    Over { files: usize, why: &'static str },
}

pub struct Asked<'a> {
    pub query: &'a str,
    /// What is written in files too, not only their names.
    pub inside: bool,
    pub hidden: bool,
    pub most: Duration,
    /// The text of a PDF: read by a program of its own.
    pub pdf: &'a dyn Fn(Vec<u8>) -> Option<String>,
}

/// Words, `"a phrase"` and `-word`: a file has all of them, and none of the last.
fn query_of(typed: &str) -> Query {
    let q = Query::from(typed);
    // `tag:` and the like are of sessions: here they are words as any other.
    if q.of_sessions() { Query::of_words(&typed.split_whitespace().map(fold).collect::<Vec<_>>()) } else { q }
}

/// Looks. `say` is given everything as it comes, and ends the search with false: the person stopped it, or went away.
pub fn search(root: &Path, path: &str, asked: &Asked, shows: impl Fn(&Path) -> bool, mut say: impl FnMut(Says) -> bool) -> Result<()> {
    let start = resolved(root, path)?;
    let base = start.folder.path().to_path_buf();
    let query = query_of(asked.query);
    let began = Instant::now();
    let (mut files, mut found, mut told) = (0, 0, Instant::now());
    if query.words.is_empty() {
        say(Says::Over { files, why: "all" });
        return Ok(());
    }
    // Folders in the order they are met: what lies near comes first. Those that programs fill come after all others.
    let mut waiting = VecDeque::from([(start.at.clone(), if start.at.as_os_str().is_empty() { String::new() } else { start.shown() })]);
    let mut later: VecDeque<_> = VecDeque::new();
    loop {
        let ((at, shown), only_names) = match waiting.pop_front() {
            Some(next) => (next, false),
            None => match later.pop_front() {
                Some(next) => (next, true),
                None => break,
            },
        };
        let Ok(dir) = start.folder.dir(&at) else { continue };
        let Ok(mut entries) = dir.entries() else { continue };
        entries.sort_by_key(|e| e.file_name());
        for one in entries {
            if began.elapsed() > asked.most {
                say(Says::Over { files, why: "time" });
                return Ok(());
            }
            if told.elapsed() > TOLD_EVERY {
                told = Instant::now();
                if !say(Says::Looked { files, folder: shown.clone() }) {
                    return Ok(());
                }
            }
            let name = one.file_name();
            if (!asked.hidden && name.as_encoded_bytes().starts_with(b".")) || crate::beneath::is_half_written(&name) || !shows(&dir.path().join(&name)) {
                continue;
            }
            let Ok(kind) = one.file_type() else { continue };
            let text = named::text_of(&name);
            let path = super::site::joined(&shown, &text);
            // A link is found by its name, and not followed: what it leads to is found where it is.
            if kind.is_dir() {
                let next = (at.join(&name), path.clone());
                if only_names || crate::tools::files::NOT_SEARCHED.iter().any(|n| name == *n) { later.push_back(next) } else { waiting.push_back(next) }
            } else {
                files += 1;
            }
            let folded = fold(&text);
            let by_name = query.in_text(&folded);
            let mut lines = (Vec::new(), 0);
            if asked.inside && !only_names && kind.is_file() && !query.not.iter().any(|w| folded.contains(w.as_str())) {
                lines = dir.open(&name).ok().and_then(|file| written_in(file, &text, asked)).map(|(text, has_lines)| lines_of(&query, &folded, &text, has_lines)).unwrap_or_default();
            }
            if by_name || !lines.0.is_empty() {
                let mut look = 1;
                if let Ok(entry) = entry_in(&base, &dir, &name, path, &mut look) {
                    if !say(Says::Found { entry, by_name, lines: lines.0, matches: lines.1 }) {
                        return Ok(());
                    }
                    found += 1;
                    if found >= MOST_FOUND {
                        say(Says::Over { files, why: "many" });
                        return Ok(());
                    }
                }
            }
            if files >= MOST_FILES {
                say(Says::Over { files, why: "files" });
                return Ok(());
            }
        }
    }
    say(Says::Over { files, why: "all" });
    Ok(())
}

/// The lines of a text that have what is looked for, when the text (with the file's name) has all of it.
fn lines_of(query: &Query, name: &str, text: &str, has_lines: bool) -> (Vec<Line>, u32) {
    let folded = fold(text);
    if !query.words.iter().all(|w| folded.contains(w.as_str()) || name.contains(w.as_str())) || query.not.iter().any(|w| folded.contains(w.as_str())) {
        return Default::default();
    }
    let (mut best, mut matches): (Vec<(usize, usize, &str)>, u32) = (Vec::new(), 0);
    let mut own = String::new();
    for (n, line) in text.lines().enumerate() {
        crate::sessions::find::fold_into(&mut own, line);
        let has = query.words.iter().filter(|w| own.contains(w.as_str())).count();
        if has > 0 {
            matches += 1;
            // The lines with the most of it, and of those the first.
            let at = best.partition_point(|(h, _, _)| *h >= has);
            if at < LINES {
                best.insert(at, (has, n, line));
                best.truncate(LINES);
            }
        }
    }
    best.sort_by_key(|(_, n, _)| *n);
    let lines = best.into_iter().map(|(_, n, line)| {
        let (before, hit, after) = query.cut(line);
        Line { line: has_lines.then_some(n as u32 + 1), before, hit, after }
    });
    (lines.collect(), matches)
}

/// What is written in a file, and whether its lines are its own; none for one that is no text, or too large.
fn written_in(mut file: File, name: &str, asked: &Asked) -> Option<(String, bool)> {
    let size = file.metadata().ok()?.len();
    let ending = kinds::ending(name);
    let document = matches!(ending.as_str(), "docx" | "docm" | "pptx" | "pptm" | "xlsx" | "xlsm" | "odt" | "ods" | "odp" | "epub");
    if document || ending == "pdf" {
        if size == 0 || size > LARGEST_DOCUMENT {
            return None;
        }
        if document {
            return document_text(file).map(|t| (t, false));
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.read_to_end(&mut bytes).ok()?;
        return (asked.pdf)(bytes).map(|t| (t, false));
    }
    if size == 0 || size > LARGEST_TEXT || super::kind_by_name(Path::new(name)).is_some_and(|k| !k.is_text() && k != super::Kind::Svg) {
        return None;
    }
    // Its beginning says whether it is text at all: a film named without an ending is not read whole.
    let mut bytes = vec![0; 8_192.min(size as usize)];
    let read = file.read(&mut bytes).ok()?;
    bytes.truncate(read);
    let marked = encoding_rs::Encoding::for_bom(&bytes);
    if marked.is_none() && bytes.contains(&0) {
        return None;
    }
    file.take(LARGEST_TEXT).read_to_end(&mut bytes).ok()?;
    Some((decoded(&bytes), true))
}

/// Bytes as text: as their mark says, as UTF-8 when they are, and else as Windows wrote western text.
fn decoded(bytes: &[u8]) -> String {
    let encoding = match encoding_rs::Encoding::for_bom(bytes) {
        Some((marked, _)) => marked,
        None if std::str::from_utf8(bytes).is_ok() => encoding_rs::UTF_8,
        None => encoding_rs::WINDOWS_1252,
    };
    encoding.decode(bytes).0.into_owned()
}

/// The text of an office document or a book: an archive with its text in XML.
fn document_text(file: File) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    let mut parts: Vec<String> = archive.file_names().filter_map(|n| n.ok()).map(|n| n.to_string()).filter(|n| is_text_part(n)).collect();
    parts.sort_by_key(|n| (n.len(), n.clone()));
    let (mut out, mut left) = (String::new(), MOST_OF_A_DOCUMENT);
    for part in parts {
        let Ok(inner) = archive.by_name(&part) else { continue };
        let mut xml = Vec::new();
        // What it unpacks to is bounded, whatever it says of itself.
        left -= inner.take(left).read_to_end(&mut xml).ok()? as u64;
        out.push_str(&words_of(&String::from_utf8_lossy(&xml)));
        out.push('\n');
        if left == 0 {
            break;
        }
    }
    Some(out)
}

fn is_text_part(name: &str) -> bool {
    let in_folder = |folder: &str, start: &str| name.strip_prefix(folder).is_some_and(|n| n.starts_with(start) && n.ends_with(".xml") && !n.contains('/'));
    matches!(name, "word/document.xml" | "word/footnotes.xml" | "word/comments.xml" | "xl/sharedStrings.xml" | "content.xml")
        || in_folder("ppt/slides/", "slide")
        || in_folder("ppt/notesSlides/", "notesSlide")
        || in_folder("word/", "header")
        || in_folder("word/", "footer")
        || [".xhtml", ".html", ".htm"].iter().any(|e| name.ends_with(e))
}

/// XML without its tags: a paragraph is a line, a word cut in pieces by its styles is one word again.
fn words_of(xml: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(xml.len() / 4), xml);
    while let Some(at) = rest.find('<') {
        push_plain(&mut out, &rest[..at]);
        rest = &rest[at + 1..];
        let end = rest.find('>').unwrap_or(rest.len());
        let tag = &rest[..end];
        let name = tag.trim_start_matches('/').split([' ', '/', '\n', '\t']).next().unwrap_or("");
        let name = name.rsplit(':').next().unwrap_or(name);
        if matches!(name, "script" | "style") && !tag.starts_with('/') && !tag.ends_with('/') {
            let close = format!("</{name}");
            rest = rest.find(close.as_str()).map_or("", |at| &rest[at..]);
            continue;
        }
        if (tag.starts_with('/') || tag.ends_with('/'))
            && matches!(name, "p" | "h" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "div" | "br" | "tr" | "si" | "title" | "table-row" | "line-break")
        {
            out.push('\n');
        } else if matches!(name, "tab" | "tc" | "td" | "table-cell" | "s") {
            out.push(' ');
        }
        rest = rest.get(end + 1..).unwrap_or("");
    }
    push_plain(&mut out, rest);
    out
}

fn push_plain(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|end| *end < 12) else { break };
        let named = match &rest[1..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())).and_then(char::from_u32),
        };
        match named {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    /// A path, whether its name has it, and the lines that do.
    type Hit = (String, bool, Vec<Line>);

    fn found(root: &Path, query: &str, inside: bool) -> (Vec<Hit>, &'static str) {
        let (mut all, mut over) = (Vec::new(), "");
        let asked = Asked { query, inside, hidden: false, most: FOR, pdf: &|bytes| String::from_utf8(bytes).ok() };
        search(
            root,
            "",
            &asked,
            |_| true,
            |says| {
                match says {
                    Says::Found { entry, by_name, lines, .. } => all.push((entry.path, by_name, lines)),
                    Says::Over { why, .. } => over = why,
                    Says::Looked { .. } => {}
                }
                true
            },
        )
        .unwrap();
        (all, over)
    }
    fn paths(root: &Path, query: &str, inside: bool) -> Vec<String> {
        found(root, query, inside).0.into_iter().map(|f| f.0).collect()
    }

    #[test]
    fn names_and_what_is_written_are_found_whatever_their_letters() {
        let dir = TempDir::new("demido-find");
        for (path, bytes) in [
            ("Città/plan.txt", b"one\nThe caf\xC3\xA9 opens in M\xC3\xA4rz\nthree".as_slice()),
            ("old.txt", b"Das Caf\xE9 von fr\xFCher"),
            ("wide.txt", b"\xFF\xFEc\0a\0f\0e\0"),
            ("film", b"\0\0cafe\0"),
            (".secret/cafe.txt", b"x"),
            ("node_modules/cafe.js", b"cafe"),
            ("node_modules/x.js", b"cafe"),
            ("paper.pdf", b"a cafe in a paper"),
        ] {
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }
        assert_eq!(paths(&dir, "citta", false), ["Città"]);
        assert_eq!(paths(&dir, "cafe", false), ["node_modules/cafe.js"]);
        assert_eq!(paths(&dir, "cafe", true), ["old.txt", "paper.pdf", "wide.txt", "Città/plan.txt", "node_modules/cafe.js"]);
        let (all, over) = found(&dir, "märz CAFE", true);
        assert_eq!((all.len(), over), (1, "all"));
        let line = &all[0].2[0];
        assert_eq!((line.line, line.hit.as_str(), line.before.as_str()), (Some(2), "café", "The "));
        // A word of its name and one that is written in it.
        assert_eq!(paths(&dir, "plan opens", true), ["Città/plan.txt"]);
        assert_eq!(paths(&dir, "cafe -opens -paper", true), ["old.txt", "wide.txt", "node_modules/cafe.js"]);
        assert_eq!(paths(&dir, "\"cafe opens\"", true), ["Città/plan.txt"]);
        assert!(paths(&dir, "   ", true).is_empty());
    }

    #[test]
    fn it_ends_when_it_is_stopped_and_when_its_time_is_over() {
        let dir = TempDir::new("demido-find-stop");
        for n in 0..50 {
            std::fs::write(dir.join(format!("note {n}.txt")), "x").unwrap();
        }
        let mut seen = 0;
        let asked = Asked { query: "note", inside: false, hidden: false, most: FOR, pdf: &|_| None };
        search(
            &dir,
            "",
            &asked,
            |_| true,
            |_| {
                seen += 1;
                seen < 5
            },
        )
        .unwrap();
        assert_eq!(seen, 5);
        let mut last = None;
        search(
            &dir,
            "",
            &Asked { most: Duration::ZERO, ..asked },
            |_| true,
            |says| {
                last = Some(says);
                true
            },
        )
        .unwrap();
        assert!(matches!(last, Some(Says::Over { why: "time", .. })));
    }

    #[test]
    fn an_office_document_is_read_as_its_words() {
        let dir = TempDir::new("demido-find-office");
        let mut zip = zip::ZipWriter::new(File::create(dir.join("letter.docx")).unwrap());
        let plain = zip::write::SimpleFileOptions::default();
        for (name, text) in [("word/document.xml", "<w:p><w:r><w:t>Dear Sir &amp; Ma</w:t></w:r><w:r><w:t>dam,</w:t></w:r></w:p><w:p>second&#33;</w:p>"), ("word/styles.xml", "<x>Madam</x>")] {
            zip.start_file(name, plain).unwrap();
            std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let (all, _) = found(&dir, "\"sir & madam\"", true);
        assert_eq!((all.len(), all[0].2[0].line, all[0].2.len()), (1, None, 1));
        assert_eq!(words_of("<p>a<br/>b</p><style>x</style><td>c</td>"), "a\nb\n c ");
    }
}
