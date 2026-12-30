//! The canvases of a vault (`.canvas`, JSON Canvas 1.0: Obsidian's own open format), as far as the core has to know
//! them: a card names its file by its path in the vault, and a text card may link to notes. When those move, the canvas is
//! written again where it names them, and nowhere else: its other letters stay as the program that wrote it put them.

use std::collections::HashMap;
use std::ops::Range;

use super::index::{Index, Wants};
use super::markdown;

/// Larger canvases are left as they are.
pub const LARGEST: u64 = 8_000_000;

/// The values of a JSON text that are strings under one of these keys: where each is, its quotes with it, its key, and
/// what it says.
fn strings<'a>(json: &str, keys: &[&'a str]) -> Vec<(Range<usize>, &'a str, String)> {
    let bytes = json.as_bytes();
    let mut out = Vec::new();
    let (mut at, mut key): (usize, Option<&'a str>) = (0, None);
    while at < bytes.len() {
        if bytes[at] != b'"' {
            // A key counts for what comes right after its colon.
            if !bytes[at].is_ascii_whitespace() && bytes[at] != b':' {
                key = None;
            }
            at += 1;
            continue;
        }
        let start = at;
        at += 1;
        while at < bytes.len() && bytes[at] != b'"' {
            at += if bytes[at] == b'\\' { 2 } else { 1 };
        }
        at = (at + 1).min(bytes.len());
        let Some(said) = json.get(start..at).and_then(|s| serde_json::from_str::<String>(s).ok()) else { return Vec::new() };
        let after = json[at..].trim_start();
        if after.starts_with(':') {
            key = keys.iter().find(|k| **k == said).copied();
        } else if let Some(k) = key.take() {
            out.push((start..at, k, said));
        }
    }
    out
}

/// What the links in a canvas's text cards must lead to once files are moved. Asked before the move.
pub fn plan(index: &Index, text: &str, path: &str, moved: &HashMap<&str, &str>) -> Wants {
    let mut wants = Wants::default();
    let goes_itself = moved.contains_key(path);
    for (_, _, said) in strings(text, &["text"]) {
        for link in markdown::read(&said).links.iter().filter(|l| !l.target.is_empty()) {
            let Some(was) = index.resolve(&link.target, path) else { continue };
            match moved.get(was.as_str()) {
                Some(goes) => wants.insert(link.target.clone(), goes.to_string()),
                None if goes_itself => wants.insert(link.target.clone(), was),
                None => None,
            };
        }
    }
    wants
}

/// Whether a canvas names a file that moves.
pub fn names(text: &str, moved: &HashMap<&str, &str>) -> bool {
    strings(text, &["file"]).iter().any(|(_, _, said)| moved.contains_key(said.as_str()))
}

/// The canvas with its cards leading to the new places: its text, how many were made to, and how many could not be.
/// Asked after the move, of the text as it is on disk now.
pub fn relinked(index: &Index, text: &str, path: &str, moved: &HashMap<&str, &str>, wants: &Wants) -> (String, usize, usize) {
    let (mut out, mut last, mut links, mut refused) = (String::with_capacity(text.len() + 64), 0, 0, 0);
    for (at, key, said) in strings(text, &["file", "text"]) {
        let new = if key == "file" {
            moved.get(said.as_str()).map(|new| {
                links += 1;
                new.to_string()
            })
        } else {
            let done = index.relinked(&said, path, wants);
            links += done.links;
            refused += done.refused;
            (done.links > 0).then_some(done.text)
        };
        let Some(new) = new.and_then(|new| serde_json::to_string(&new).ok()) else { continue };
        out.push_str(&text[last..at.start]);
        out.push_str(&new);
        last = at.end;
    }
    out.push_str(&text[last..]);
    (out, links, refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_strings_asked_for_are_found_and_written() {
        let json = r#"{"nodes":[{"id":"file","type":"file","file":"Ideas\/A \"b\".md","x":1},
	{"type":"text","text":"about \"file\": \"Ideas/A.md\"\nand more"},{"type":"link","url":"file"}],"edges":[]}"#;
        let found = strings(json, &["file"]);
        assert_eq!(found.iter().map(|(_, _, s)| s.as_str()).collect::<Vec<_>>(), ["Ideas/A \"b\".md"]);
        let moved = HashMap::from([("Ideas/A \"b\".md", "New/é.md")]);
        assert!(names(json, &moved) && !names(json, &HashMap::from([("Ideas/A.md", "x")])));
        assert!(strings("{\"file\": \"broken", &["file"]).is_empty());
    }
}
