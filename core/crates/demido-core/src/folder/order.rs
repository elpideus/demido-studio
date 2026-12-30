//! The order of a folder: folders first, then as the person asked, and by name where that is the same. Names stand as a
//! person counts and reads them: "Day 2" before "Day 10", "Éclairs" among the e's, large letters with small ones.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::{Entry, kinds};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = FolderSortedBy)]
pub enum By {
    #[default]
    Name,
    Changed,
    Size,
    Kind,
}

/// What a folder is sorted by, and whether the last comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Order {
    pub by: By,
    pub down: bool,
}

/// Letters that are one with a mark in them, and are not taken apart by Unicode.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'ø' => "o",
        'ł' => "l",
        'đ' | 'ð' => "d",
        'æ' => "ae",
        'œ' => "oe",
        'ß' => "ss",
        'þ' => "th",
        'ı' => "i",
        _ => return None,
    })
}

/// A name as it is compared: a mark for signs, for numbers and for letters, in that order, before each; a number by how
/// long it is and then by itself.
fn key(name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() * 2 + 2);
    let mut number = String::new();
    let end = |number: &mut String, out: &mut Vec<u8>| {
        if number.is_empty() {
            return;
        }
        let digits = number.trim_start_matches('0');
        out.push(2);
        out.extend_from_slice(&(digits.len() as u32).to_be_bytes());
        out.extend_from_slice(digits.as_bytes());
        number.clear();
    };
    let mut put = |c: char, out: &mut Vec<u8>| {
        if c.is_ascii_digit() {
            number.push(c);
            return;
        }
        end(&mut number, out);
        out.push(if c.is_alphanumeric() { 3 } else { 1 });
        out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    };
    for c in name.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
        match plain(c) {
            Some(letters) => letters.chars().for_each(|c| put(c, &mut out)),
            None => put(c, &mut out),
        }
    }
    // What ends in a number has it written down too.
    end(&mut number, &mut out);
    out
}

/// Sorts what is in a folder.
pub fn sort(entries: &mut Vec<Entry>, order: Order) {
    let mut all: Vec<(Vec<u8>, Vec<u8>, Entry)> = std::mem::take(entries)
        .into_iter()
        .map(|e| (key(&e.name), if order.by == By::Kind { key(&kinds::words(&e.name, e.kind == "folder", e.shown_as.as_deref())) } else { Vec::new() }, e))
        .collect();
    let compare = |(a_name, a_kind, a): &(Vec<u8>, Vec<u8>, Entry), (b_name, b_kind, b): &(Vec<u8>, Vec<u8>, Entry)| {
        let folders = (a.kind != "folder").cmp(&(b.kind != "folder"));
        let first = match order.by {
            By::Name => Ordering::Equal,
            By::Changed => a.modified.cmp(&b.modified),
            By::Size => a.size.cmp(&b.size),
            By::Kind => a_kind.cmp(b_kind),
        };
        // Two names that read the same still have an order of their own, so that no two readings of a folder differ.
        let then = first.then_with(|| a_name.cmp(b_name)).then_with(|| a.name.cmp(&b.name));
        folders.then(if order.down { then.reverse() } else { then })
    };
    all.sort_unstable_by(compare);
    entries.extend(all.into_iter().map(|(_, _, e)| e));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, folder: bool, size: u64) -> Entry {
        Entry { name: name.into(), path: name.into(), kind: if folder { "folder" } else { "file" }.into(), shown_as: None, size, modified: Some(size as i64), link: false }
    }
    fn names(all: &[&str], order: Order) -> Vec<String> {
        let mut entries: Vec<Entry> = all.iter().map(|n| entry(n.trim_end_matches('/'), n.ends_with('/'), n.len() as u64)).collect();
        sort(&mut entries, order);
        entries.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn folders_come_first_and_names_as_a_person_counts() {
        let all = ["Day 10.md", "day 2.md", "Zinnias/", "Éclairs.md", "apples/", "_draft", "7 wonders", "Day 02.md", "Øre.md", "zoo"];
        let up = names(&all, Order::default());
        assert_eq!(up, ["apples", "Zinnias", "_draft", "7 wonders", "Day 02.md", "day 2.md", "Day 10.md", "Éclairs.md", "Øre.md", "zoo"]);
        let down = names(&all, Order { by: By::Name, down: true });
        assert_eq!(down, ["Zinnias", "apples", "zoo", "Øre.md", "Éclairs.md", "Day 10.md", "day 2.md", "Day 02.md", "7 wonders", "_draft"]);
    }

    #[test]
    fn what_is_the_same_goes_by_name_and_kinds_go_by_their_words() {
        assert_eq!(names(&["bb.txt", "aa.txt", "c.txt"], Order { by: By::Size, down: false }), ["c.txt", "aa.txt", "bb.txt"]);
        // Archive, Folder first, PDF, Table.
        assert_eq!(names(&["a.csv", "b.pdf", "c.zip", "d/"], Order { by: By::Kind, down: false }), ["d", "c.zip", "b.pdf", "a.csv"]);
        assert_eq!(names(&["1", "11", "2", "1a"], Order::default()), ["1", "1a", "2", "11"]);
    }
}
