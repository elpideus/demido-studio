//! Finding a session (brief 4.21, DECISIONS S12): by its name, its tags and its group, and, only when asked, by
//! what was said in it, which reads every message and is slower.
//!
//! A search is words that must all be there, `"a phrase"`, `-word` for one that must not, `tag:a`, `group:a`,
//! `model:a` and `folder:a`: the language a vault is searched in (DECISIONS I9). Capitals and accents do not
//! matter. In what was said, the words must all be in one message: somewhere in a long conversation, every common
//! word is.
//!
//! No index is kept: what was said is read when it is searched, so nothing has to be kept in step with it, and
//! nothing said is kept twice.
//!
//! [`Query`] is that language for every other search of what Demido keeps: the chats, the mail, the search across all
//! of it (`search_all`).

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};
use utoipa::ToSchema;

use super::{Session, Sessions};
use crate::Result;

/// A session is shown by at most this many of its messages that match.
const BITS_AT_MOST: usize = 3;
/// About how much of a message is shown before and after what matched, in characters.
const BEFORE: usize = 40;
const AFTER: usize = 90;

/// A session that a search found.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SessionFound)]
pub struct Found {
    /// The session's id.
    pub session: String,
    /// It matches by its name, its tags or its group.
    pub by_name: bool,
    /// Where it matches in what was said, oldest first: the first few. Empty unless that was searched.
    pub said: Vec<Bit>,
    /// How many of its messages match.
    pub messages: u32,
}

/// A piece of a message that matches, cut where the match is.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Bit {
    pub message: String,
    pub seq: u32,
    /// `user`, `assistant` or `session`.
    pub role: String,
    pub before: String,
    /// What matched, as it is written there.
    pub hit: String,
    pub after: String,
}

/// A text without its capitals and its accents, as searches compare them.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold_into(&mut out, text);
    out
}

/// The same, written over what is in `out`: a search through many texts makes no new one for each.
pub(crate) fn fold_into(out: &mut String, text: &str) {
    out.clear();
    let mut rest = text;
    while !rest.is_empty() {
        // Most of a text is plain letters, also where it has accents: those are taken as they are, all at once.
        let plain = rest.as_bytes().iter().position(|b| !b.is_ascii()).unwrap_or(rest.len());
        let from = out.len();
        out.push_str(&rest[..plain]);
        out[from..].make_ascii_lowercase();
        rest = &rest[plain..];
        let others = rest.find(|c: char| c.is_ascii()).unwrap_or(rest.len());
        for c in rest[..others].chars() {
            decompose_canonical(c, |c| {
                if !is_combining_mark(c) {
                    out.extend(c.to_lowercase());
                }
            });
        }
        rest = &rest[others..];
    }
}

/// The same, with the place in `text` each byte of the folded text came from.
fn folded_with_places(text: &str) -> (String, Vec<usize>) {
    let (mut folded, mut places) = (String::with_capacity(text.len()), Vec::with_capacity(text.len() + 1));
    for (at, c) in text.char_indices() {
        for f in std::iter::once(c).nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
            folded.push(f);
            places.resize(folded.len(), at);
        }
    }
    places.push(text.len());
    (folded, places)
}

/// What a search asks for, read from what was typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Query {
    pub(crate) words: Vec<String>,
    pub(crate) not: Vec<String>,
    tags: Vec<String>,
    groups: Vec<String>,
    models: Vec<String>,
    folders: Vec<String>,
}

impl Query {
    /// Words alone, as they are once folded.
    pub(crate) fn of_words(words: &[String]) -> Self {
        Self { words: words.to_vec(), ..Self::default() }
    }

    pub(crate) fn from(typed: &str) -> Self {
        let mut q = Query::default();
        let mut rest = typed.trim();
        while !rest.is_empty() {
            // `-`, then `name:`, then one word or a phrase in quotes: `-"a phrase"`, `group:"two words"`.
            let (not, body) = match rest.strip_prefix('-') {
                Some(after) if !after.is_empty() && !after.starts_with(char::is_whitespace) => (true, after),
                _ => (false, rest),
            };
            let (field, body) = ["tag:", "group:", "model:", "folder:"]
                .into_iter()
                .find(|f| body.get(..f.len()).is_some_and(|b| b.eq_ignore_ascii_case(f)) && body[f.len()..].chars().next().is_some_and(|c| !c.is_whitespace()))
                .map_or(("", body), |f| (f, &body[f.len()..]));
            let (word, after) = match body.strip_prefix('"') {
                Some(inner) => inner.split_once('"').unwrap_or((inner, "")),
                None => body.split_at(body.find(char::is_whitespace).unwrap_or(body.len())),
            };
            rest = after.trim_start();
            let word = fold(word.trim());
            if word.is_empty() {
                continue;
            }
            match (field, not) {
                ("tag:", _) => q.tags.push(word.trim_start_matches('#').to_string()),
                ("group:", _) => q.groups.push(word),
                ("model:", _) => q.models.push(word),
                ("folder:", _) => q.folders.push(word),
                (_, true) => q.not.push(word),
                _ => q.words.push(word),
            }
        }
        q
    }

    fn is_empty(&self) -> bool {
        self == &Query::default()
    }

    /// Whether it asks for what only a session has: a tag, a group, a model, a folder.
    pub(crate) fn of_sessions(&self) -> bool {
        !(self.tags.is_empty() && self.groups.is_empty() && self.models.is_empty() && self.folders.is_empty())
    }

    /// Whether a session may be found at all: what is not about its words.
    fn allows(&self, s: &Session, group: &str) -> bool {
        let tags: Vec<String> = s.tags.iter().map(|t| fold(t)).collect();
        self.tags.iter().all(|t| tags.iter().any(|st| st == t))
            && self.groups.iter().all(|g| group.contains(g.as_str()))
            && self.models.iter().all(|m| fold(&s.model).contains(m.as_str()))
            && self.folders.iter().all(|f| s.folder.as_deref().is_some_and(|sf| fold(sf).contains(f.as_str())))
    }

    /// Its words as bits, for what is found in several places: all of them, and those a folded text has.
    pub(crate) fn bits(&self) -> u64 {
        u64::MAX.checked_shr(64 - self.words.len().min(64) as u32).unwrap_or(0)
    }

    pub(crate) fn bits_in(&self, folded: &str) -> u64 {
        self.words.iter().take(64).enumerate().fold(0, |bits, (i, w)| if folded.contains(w.as_str()) { bits | 1 << i } else { bits })
    }

    /// Whether a folded text has all the words and none of those it must not have.
    pub(crate) fn in_text(&self, folded: &str) -> bool {
        self.words.iter().all(|w| folded.contains(w.as_str())) && !self.not.iter().any(|w| folded.contains(w.as_str()))
    }

    /// The piece of a text around the first word that is in it.
    pub(crate) fn cut(&self, text: &str) -> (String, String, String) {
        let (folded, places) = folded_with_places(text);
        let Some((at, word)) = self.words.iter().filter_map(|w| folded.find(w.as_str()).map(|at| (at, w))).min_by_key(|(at, _)| *at) else {
            return (String::new(), String::new(), flat(text.chars().take(BEFORE + AFTER).collect::<String>().as_str()));
        };
        let start = places[at];
        // To the end of the last character matched, with what was folded away after it (an accent of its own).
        let last = places[at + word.len() - 1];
        let end = text[last..].char_indices().skip(1).find(|(_, c)| !is_combining_mark(*c)).map_or(text.len(), |(i, _)| last + i);
        let from = text[..start].char_indices().rev().take(BEFORE).last().map_or(start, |(i, _)| i);
        // From the beginning of a word, when one begins soon.
        let from = if from == 0 { 0 } else { text[from..start].find(char::is_whitespace).map_or(from, |i| from + i) };
        let to = text[end..].char_indices().nth(AFTER).map_or(text.len(), |(i, _)| end + i);
        let before = flat_keeping(&text[from..start]);
        let after = flat_keeping(&text[end..to]);
        (
            if from > 0 { format!("…{}", before.trim_start()) } else { before.trim_start().to_string() },
            flat(&text[start..end]),
            if to < text.len() { format!("{}…", after.trim_end()) } else { after.trim_end().to_string() },
        )
    }
}

/// On one line.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// On one line, with a space kept at either end where there was one: it is put beside what matched.
fn flat_keeping(text: &str) -> String {
    let (lead, trail) = (text.starts_with(char::is_whitespace), text.ends_with(char::is_whitespace));
    let line = flat(text);
    if line.is_empty() {
        return if lead || trail { " ".into() } else { line };
    }
    format!("{}{line}{}", if lead { " " } else { "" }, if trail { " " } else { "" })
}

impl Sessions {
    /// The sessions a search finds: those found by their name first, each lot newest first. `inside`: what was said
    /// is read too, message by message, over a connection of its own, so that nobody waits for it.
    pub fn find(&self, typed: &str, inside: bool) -> Result<Vec<Found>> {
        self.find_among(self.list()?.iter(), typed, inside, &|| false)
    }

    /// The same among some of them, ended where it is once `stopped`: with what was found until then.
    pub(crate) fn find_among<'a>(&self, all: impl Iterator<Item = &'a Session>, typed: &str, inside: bool, stopped: &dyn Fn() -> bool) -> Result<Vec<Found>> {
        let q = Query::from(typed);
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let groups: std::collections::HashMap<String, String> = self.groups()?.into_iter().map(|g| (g.id, fold(&g.name))).collect();
        let mut found = Vec::new();
        for s in all {
            let group = s.group_id.as_ref().and_then(|g| groups.get(g)).map(String::as_str).unwrap_or("");
            if q.allows(s, group) {
                let by_name = q.in_text(&format!("{}\n{}\n{group}", fold(&s.title), fold(&s.tags.join("\n"))));
                found.push(Found { session: s.id.clone(), by_name, said: Vec::new(), messages: 0 });
            }
        }
        if inside && !q.words.is_empty() {
            self.db.reading(|c| {
                let mut text = String::new();
                for f in &mut found {
                    if stopped() {
                        break;
                    }
                    (f.said, f.messages) = said_with(c, &f.session, &q, &mut text)?;
                }
                Ok(())
            })?;
        }
        found.retain(|f| f.by_name || f.messages > 0);
        found.sort_by_key(|f| !f.by_name);
        Ok(found)
    }
}

/// The messages of a session that match, the first few as they are shown, and how many there are. `text`: to write in.
fn said_with(c: &rusqlite::Connection, session_id: &str, q: &Query, text: &mut String) -> rusqlite::Result<(Vec<Bit>, u32)> {
    let mut read = c.prepare_cached("SELECT content, id, seq, role FROM messages WHERE session_id = ?1 ORDER BY seq")?;
    let mut rows = read.query([session_id])?;
    let (mut bits, mut count) = (Vec::new(), 0);
    while let Some(r) = rows.next()? {
        let content = r.get_ref(0)?.as_str()?;
        fold_into(text, content);
        if !q.in_text(text) {
            continue;
        }
        count += 1;
        if bits.len() < BITS_AT_MOST {
            let (before, hit, after) = q.cut(content);
            bits.push(Bit { message: r.get(1)?, seq: r.get(2)?, role: r.get(3)?, before, hit, after });
        }
    }
    Ok((bits, count))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::db::Db;

    #[test]
    fn a_text_is_folded_the_same_by_pieces_as_whole() {
        for (text, folded) in [
            ("Perché PIOVE a Città Alta?", "perche piove a citta alta?"),
            ("e\u{301}te\u{301} E\u{301}", "ete e"),
            ("İstanbul’DA Çay", "istanbul’da cay"),
            ("Žlutý KŮŇ 日本 🍣 한국 Straße", "zluty kun 日本 🍣 \u{1112}\u{1161}\u{11ab}\u{1100}\u{116e}\u{11a8} straße"),
            ("\u{301}", ""),
            ("", ""),
        ] {
            let whole: String = text.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect();
            assert_eq!((fold(text), whole), (folded.to_string(), folded.to_string()), "{text}");
        }
    }

    #[test]
    fn a_search_is_read_as_it_is_typed() {
        let q = Query::from("Perché  \"due parole\" -bozza tag:#Cucina group:\"Casa mia\" model:qwen -\"not this\" tag: -");
        assert_eq!(q.words, ["perche", "due parole", "tag:", "-"]);
        assert_eq!(q.not, ["bozza", "not this"]);
        assert_eq!((q.tags, q.groups, q.models), (vec!["cucina".to_string()], vec!["casa mia".to_string()], vec!["qwen".to_string()]));
        assert!(Query::from("   ").is_empty() && Query::from("\"\"").is_empty());
    }

    #[test]
    fn what_matched_is_cut_out_as_it_is_written() {
        let q = Query::from("perche");
        // Written with its accent in one character, and as a letter and an accent of its own.
        assert_eq!(q.cut("Sai PERCHÉ piove?"), ("Sai ".into(), "PERCHÉ".into(), " piove?".into()));
        assert_eq!(q.cut("Sai perche\u{301} piove?"), ("Sai ".into(), "perche\u{301}".into(), " piove?".into()));
        let long = format!("{} needle\n\n{}", "word ".repeat(40), "tail ".repeat(60));
        let (before, hit, after) = Query::from("needle").cut(&long);
        assert!(before.starts_with("…word") && before.ends_with("word "), "{before:?}");
        assert_eq!(hit, "needle");
        assert!(after.starts_with(" tail") && after.ends_with('…') && after.chars().count() < 100, "{after:?}");
        // A letter that folds to two, and one that is not a letter.
        assert_eq!(Query::from("istanbul").cut("İstanbul 🌉").1, "İstanbul");
    }

    #[test]
    fn sessions_are_found_by_name_tag_and_group_and_by_what_was_said_only_when_asked() {
        let s = Sessions::new(Arc::new(Db::memory().unwrap()));
        let soup = s.create(Some("Zuppa di città"), "small").unwrap();
        let code = s.create(Some("KeyError in Python"), "big").unwrap();
        s.set_tags(&soup.id, &["cooking".into()], "person").unwrap();
        let home = s.new_group("Home").unwrap();
        s.set_group(&soup.id, Some(&home.id)).unwrap();
        s.add(&code.id, "user", "My soup of errors", "done", None).unwrap();
        s.add(&code.id, "assistant", "Read the json first. Then the soup.", "done", Some("big")).unwrap();
        let ids = |typed: &str, inside: bool| s.find(typed, inside).unwrap().into_iter().map(|f| f.session).collect::<Vec<_>>();
        assert_eq!(ids("citta zuppa", false), std::slice::from_ref(&soup.id), "without its accent, in any order");
        assert_eq!(ids("cooking", false), std::slice::from_ref(&soup.id));
        assert_eq!(ids("tag:cooking", false), std::slice::from_ref(&soup.id));
        assert!(ids("tag:cook", false).is_empty(), "a tag is named whole");
        assert_eq!(ids("home", false), std::slice::from_ref(&soup.id));
        assert_eq!(ids("group:home -python", false), std::slice::from_ref(&soup.id));
        assert_eq!(ids("model:big", false), std::slice::from_ref(&code.id));
        assert!(ids("soup", false).is_empty(), "what was said is not looked at unless asked");
        let found = s.find("soup", true).unwrap();
        assert_eq!((found.len(), found[0].messages, found[0].by_name), (1, 2, false));
        assert_eq!((found[0].said[0].role.as_str(), found[0].said[0].hit.as_str()), ("user", "soup"));
        assert!(ids("errors json", true).is_empty(), "each is there, but in no one message");
        assert_eq!(ids("soup json", true), std::slice::from_ref(&code.id));
        assert!(s.find("  ", true).unwrap().is_empty());
        // Deleting a group keeps its sessions.
        s.delete_group(&home.id).unwrap();
        assert_eq!(s.get(&soup.id).unwrap().group_id, None);
    }
}
