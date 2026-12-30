//! What a search of the mail asks for, read from what was typed (DECISIONS Y9, Y24): words anywhere in a message, a
//! phrase in quotes, and what mail programs know besides: `from:`, `to:`, `subject:`, `before:`, `after:`, `is:unread`,
//! `is:starred`, `has:file`, each also with a `-` before it. The same is asked of a server and of the mail kept here.

use super::{Summary, quoted};
use crate::sessions::find::fold;
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Anywhere,
    From,
    To,
    Subject,
    Before,
    After,
    Unread,
    Read,
    Starred,
    File,
}

#[derive(Clone, Debug, PartialEq)]
struct Part {
    what: What,
    not: bool,
    word: String,
    day: Option<jiff::civil::Date>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Asked(Vec<Part>);

const FIELDS: [(&str, What); 9] = [
    ("from:", What::From),
    ("to:", What::To),
    ("subject:", What::Subject),
    ("before:", What::Before),
    ("until:", What::Before),
    ("after:", What::After),
    ("since:", What::After),
    ("is:", What::Anywhere),
    ("has:", What::Anywhere),
];

impl Asked {
    pub(super) fn read(typed: &str) -> Result<Self> {
        if typed.contains(['\r', '\n', '\0']) {
            return Err(Error::Invalid("A search is one line.".into()));
        }
        let mut out = Vec::new();
        let mut rest = typed.trim();
        while !rest.is_empty() {
            let (not, body) = match rest.strip_prefix('-') {
                Some(after) if !after.is_empty() && !after.starts_with(char::is_whitespace) => (true, after),
                _ => (false, rest),
            };
            // A name and a colon with nothing behind it is a word like any other.
            let field = FIELDS.iter().find(|(f, _)| body.get(..f.len()).is_some_and(|b| b.eq_ignore_ascii_case(f)) && body[f.len()..].chars().next().is_some_and(|c| !c.is_whitespace()));
            let after_field = &body[field.map_or(0, |(f, _)| f.len())..];
            let (word, after) = match after_field.strip_prefix('"') {
                Some(inner) => inner.split_once('"').unwrap_or((inner, "")),
                None => after_field.split_at(after_field.find(char::is_whitespace).unwrap_or(after_field.len())),
            };
            rest = after.trim_start();
            let word = word.trim();
            if word.is_empty() {
                continue;
            }
            let (mut what, mut day, mut text) = (field.map_or(What::Anywhere, |(_, w)| *w), None, word.to_string());
            match field {
                Some(("is:" | "has:", _)) => {
                    what = match word.to_lowercase().as_str() {
                        "unread" | "new" => What::Unread,
                        "read" => What::Read,
                        "starred" | "flagged" => What::Starred,
                        "file" | "files" | "attachment" | "attachments" => What::File,
                        _ => {
                            text = format!("{}{word}", field.map_or("", |(f, _)| f));
                            What::Anywhere
                        }
                    };
                }
                Some(_) if matches!(what, What::Before | What::After) => match word.replace(['/', '.'], "-").parse::<jiff::civil::Date>() {
                    Ok(d) => day = Some(d),
                    Err(_) => return Err(Error::Invalid(format!("\"{word}\" is not a day: write it as 2026-12-31."))),
                },
                _ => {}
            }
            out.push(Part { what, not, word: text, day });
        }
        Ok(Self(out))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// As an IMAP server is asked (RFC 3501, 6.4.4). Words that are not all ASCII are sent in UTF-8, which is said first.
    pub(super) fn for_imap(&self) -> Result<String> {
        let mut out = Vec::new();
        for p in &self.0 {
            let key = match p.what {
                What::Anywhere => format!("TEXT {}", quoted(&p.word)?),
                What::From => format!("FROM {}", quoted(&p.word)?),
                What::To => {
                    let w = quoted(&p.word)?;
                    format!("OR TO {w} CC {w}")
                }
                What::Subject => format!("SUBJECT {}", quoted(&p.word)?),
                What::Before => format!("BEFORE {}", day(p)),
                What::After => format!("SINCE {}", day(p)),
                What::Unread => "UNSEEN".into(),
                What::Read => "SEEN".into(),
                What::Starred => "FLAGGED".into(),
                // IMAP has no question for files: a mail with files is one of these, nearly always.
                What::File => "HEADER Content-Type \"multipart/mixed\"".into(),
            };
            out.push(if p.not { format!("NOT ({key})") } else { key });
        }
        let charset = if self.0.iter().all(|p| p.word.is_ascii()) { "" } else { "CHARSET UTF-8 " };
        Ok(format!("{charset}{}", out.join(" ")))
    }

    /// Whether a message kept here is one of those asked for. `text`: what is known of its text.
    pub(super) fn fits(&self, m: &Summary, text: &str) -> bool {
        let (from, to, subject, text) = (fold(&m.from), fold(&format!("{} {}", m.to, m.cc)), fold(&m.subject), fold(text));
        self.0.iter().all(|p| {
            let word = fold(&p.word);
            let at = m.date.and_then(|d| jiff::Timestamp::from_millisecond(d).ok()).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date());
            let is = match p.what {
                What::Anywhere => [&from, &to, &subject, &text].iter().any(|t| t.contains(&word)),
                What::From => from.contains(&word),
                What::To => to.contains(&word),
                What::Subject => subject.contains(&word),
                What::Before => at.zip(p.day).is_some_and(|(at, day)| at < day),
                What::After => at.zip(p.day).is_some_and(|(at, day)| at >= day),
                What::Unread => !m.seen,
                What::Read => m.seen,
                What::Starred => m.flagged,
                What::File => m.has_files,
            };
            is != p.not
        })
    }
}

/// A day as IMAP writes one: `1-Dec-2026`.
fn day(p: &Part) -> String {
    p.day.map(|d| d.strftime("%-d-%b-%Y").to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_is_asked_as_servers_read_one() {
        let asked = |typed: &str| Asked::read(typed).unwrap().for_imap().unwrap();
        assert_eq!(asked("heron count"), "TEXT \"heron\" TEXT \"count\"");
        assert_eq!(asked("\"heron count\" -news"), "TEXT \"heron count\" NOT (TEXT \"news\")");
        assert_eq!(asked("from:ada to:\"Bob B\" subject:engine"), "FROM \"ada\" OR TO \"Bob B\" CC \"Bob B\" SUBJECT \"engine\"");
        assert_eq!(asked("after:2026-12-01 before:2026/12/31 is:unread"), "SINCE 1-Dec-2026 BEFORE 31-Dec-2026 UNSEEN");
        assert_eq!(asked("資料"), "CHARSET UTF-8 TEXT \"資料\"");
        assert_eq!(asked("a\"b is:blue subject:"), "TEXT \"a\\\"b\" TEXT \"is:blue\" TEXT \"subject:\"");
        assert!(Asked::read("two\nlines").is_err() && Asked::read("before:soon").is_err());
        assert!(Asked::read("  ").unwrap().is_empty());
    }

    #[test]
    fn the_same_is_asked_of_the_mail_kept_here() {
        let m =
            Summary { from: "Ada <ada@example.org>".into(), to: "me@example.org".into(), subject: "Café on Saturday".into(), date: Some(1_795_505_400_000), has_files: true, ..Summary::default() };
        for (typed, fits) in [
            ("cafe", true),
            ("from:ada cafe", true),
            ("from:me", false),
            ("-saturday", false),
            ("is:unread has:file", true),
            ("is:starred", false),
            ("after:2026-11-24 before:2026-11-26", true),
            ("heron", true),
            ("herons", false),
        ] {
            assert_eq!(Asked::read(typed).unwrap().fits(&m, "A heron."), fits, "{typed}");
        }
    }
}
