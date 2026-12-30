//! What the server says as it runs, kept in a file (DECISIONS F45): an app started from a menu has no output that anyone
//! could read, and "it does not start" can only be helped with what it said.
//!
//! - `logs/demido.log`, and the one before it as `demido.log.1`: a few megabytes at most, readable by this user only.
//! - What looks like a key is taken out before it is written, and so is what an address carries after its `?`: the log is
//!   what people send along when they ask for help.
//! - So is what is the person's own: what stands in quotes (what they wrote, and what things of theirs are called), where
//!   their files are, mail addresses and telephone numbers. What Demido says of itself names their things by number, so
//!   this is for what others say: an error that has a name in it.
//! - `logs/problem.json`: why the server ended by an error, until it runs again.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::now_ms;

const BEFORE: &str = "demido.log.1";
const PROBLEM: &str = "problem.json";
/// A log is put aside for a new one once it is this large, or this large when the server starts.
const MOST: u64 = 5 * 1024 * 1024;
const MOST_AT_START: u64 = 1024 * 1024;
/// What is written in place of a key, or of a person's own words.
const HIDDEN: &str = "[hidden]";
const A_PATH: &str = "[a path]";
/// Where nothing is the person's: the system's folders, the source of Rust in a backtrace, and Demido's own addresses.
const THE_SYSTEMS: &str = "/usr|/etc|/opt|/bin|/sbin|/lib|/lib64|/var|/tmp|/proc|/sys|/dev|/run|/nix|/snap|/app|/Applications|/Library|/System|/private|\
    /rustc|/api|/enter|C:\\Windows|C:\\Program Files|C:\\Program Files (x86)|C:\\ProgramData";
/// Except here: homes, and disks by the names people gave them.
const NOT_THE_SYSTEMS: [&str; 2] = ["/var/home", "/run/media"];

pub fn folder(home: &Path) -> PathBuf {
    home.join("logs")
}

pub fn file(home: &Path) -> PathBuf {
    folder(home).join("demido.log")
}

/// The file being written. Nothing it cannot do stops the server: a full disk has it keep quiet.
pub struct Log {
    at: PathBuf,
    open: Option<File>,
    size: u64,
    most: u64,
    places: Places,
}

impl Log {
    pub fn open(home: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(folder(home))?;
        let at = file(home);
        let size = std::fs::metadata(&at).map_or(0, |m| m.len());
        let mut log = Self { open: Some(append(&at)?), at, size, most: MOST, places: Places::of(home) };
        if size > MOST_AT_START {
            log.begin_anew();
        }
        Ok(log)
    }

    fn begin_anew(&mut self) {
        // Windows moves no file that is open. One that cannot be moved is written on, and tried again after as much.
        self.open = None;
        let _ = crate::files::replace(&self.at, &self.at.with_file_name(BEFORE));
        self.open = append(&self.at).ok();
        self.size = 0;
    }
}

fn append(at: &Path) -> io::Result<File> {
    let mut how = std::fs::OpenOptions::new();
    how.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(at)
}

impl Write for Log {
    /// One call is one event, whole.
    fn write(&mut self, said: &[u8]) -> io::Result<usize> {
        let text = self.places.without_names(&without_secrets(&String::from_utf8_lossy(said)));
        if self.size + text.len() as u64 > self.most {
            self.begin_anew();
        }
        if let Some(open) = &mut self.open {
            let _ = open.write_all(text.as_bytes());
        }
        self.size += text.len() as u64;
        Ok(said.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The last lines of the log, each no longer than a person reads.
pub fn end_of(home: &Path, lines: usize) -> Vec<String> {
    const LOOKED_AT: u64 = 64 * 1024;
    let read = || -> io::Result<Vec<u8>> {
        let mut log = File::open(file(home))?;
        let size = log.metadata()?.len();
        log.seek(SeekFrom::Start(size.saturating_sub(LOOKED_AT)))?;
        let mut end = Vec::new();
        log.take(LOOKED_AT).read_to_end(&mut end)?;
        Ok(end)
    };
    let end = read().unwrap_or_default();
    let end = String::from_utf8_lossy(&end);
    let all: Vec<&str> = end.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..].iter().map(|l| l.chars().take(400).collect()).collect()
}

/// Why the server ended by an error, and when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub problem: String,
    pub at: i64,
}

pub fn problem(home: &Path) -> Option<Problem> {
    crate::files::read_json(&folder(home).join(PROBLEM)).ok().flatten()
}

/// Keeps why the server ended, for whoever starts it and asks.
pub fn keep_problem(home: &Path, why: &str) {
    let kept = Problem { problem: without_secrets(why), at: now_ms() };
    let written = std::fs::create_dir_all(folder(home)).and_then(|()| crate::files::write_private(&folder(home).join(PROBLEM), serde_json::to_vec(&kept).unwrap_or_default()));
    if let Err(e) = written {
        tracing::warn!("Why the server ended could not be written down: {e}");
    }
}

/// The server runs: what ended the one before is past.
pub fn runs(home: &Path) {
    let _ = std::fs::remove_file(folder(home).join(PROBLEM));
}

/// The text without what looks like a key, a token or a password in it. A guess by its look, on the careful side: names of
/// models, ids of sessions and paths stay.
pub fn without_secrets(text: &str) -> String {
    let in_word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if !in_word(first) {
            out.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let (word, after) = rest.split_at(rest.find(|c| !in_word(c)).unwrap_or(rest.len()));
        rest = after;
        // A bot's token, as Telegram makes them: its number, a colon, the secret.
        let digits = word.len() - word.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        if digits >= 6
            && let Some(secret) = after.strip_prefix(':')
            && let end = secret.find(|c| !in_word(c)).unwrap_or(secret.len())
            && end >= 20
        {
            out.push_str(word);
            out.push(':');
            out.push_str(HIDDEN);
            rest = &secret[end..];
        } else if matches!(word, "http" | "https" | "ws" | "wss")
            && let Some(address) = after.strip_prefix("://")
        {
            let end = address.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | ')' | ']' | '}')).unwrap_or(address.len());
            out.push_str(word);
            out.push_str("://");
            out.push_str(&address_without(&address[..end]));
            rest = &address[end..];
        } else if let Some((lead, value)) = given_after(word, after) {
            let end = value.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '&' | ';' | ')' | '}')).unwrap_or(value.len());
            out.push_str(word);
            out.push_str(lead);
            if end > 0 {
                out.push_str(HIDDEN);
            }
            rest = &value[end..];
        } else {
            out.push_str(if looks_secret(word) { HIDDEN } else { word });
        }
    }
    out
}

/// An address without the name and password before its `@`, and without what follows its `?` or `#`.
fn address_without(address: &str) -> String {
    let (kept, cut) = match address.find(['?', '#']) {
        Some(at) => (&address[..at], &address[at..=at]),
        None => (address, ""),
    };
    let (host, path) = kept.split_at(kept.find('/').unwrap_or(kept.len()));
    let host = host.rsplit_once('@').map_or(host.to_string(), |(_, host)| format!("{HIDDEN}@{host}"));
    format!("{host}{}{cut}{}", without_secrets(path), if cut.is_empty() { "" } else { HIDDEN })
}

/// What stands between a word that names a secret and the secret, and what follows it: `Bearer …`, `password=…`,
/// `"token":"…"`. A colon alone does not do: "unexpected token: x" gives nothing away.
fn given_after<'a>(word: &str, after: &'a str) -> Option<(&'a str, &'a str)> {
    if word.eq_ignore_ascii_case("bearer") {
        return after.starts_with(' ').then(|| after.split_at(1));
    }
    let name = word.to_ascii_lowercase();
    if !["password", "passphrase", "secret", "token", "api_key", "apikey", "api-key", "authorization", "cookie"].iter().any(|s| name.ends_with(s)) {
        return None;
    }
    let lead = ["=\"", "=", "\":\"", "\": \"", ": \""].into_iter().find(|lead| after.starts_with(lead))?;
    Some(after.split_at(lead.len()))
}

fn looks_secret(word: &str) -> bool {
    const BEGIN: [&str; 14] = ["sk-", "sk_", "pk_", "rk_", "xoxb-", "xoxp-", "xapp-", "ghp_", "gho_", "ghs_", "github_pat_", "glpat-", "hf_", "AIza"];
    if word.len() >= 16 && BEGIN.iter().any(|b| word.starts_with(b)) {
        return true;
    }
    // An id as Demido makes them is no secret, alone or behind a name (`session-01a2c4a5-…`): the name is looked at.
    let word = match word.len().checked_sub(36).map(|at| word.split_at(at)) {
        Some((name, id)) if id.contains('-') && uuid::Uuid::try_parse(id).is_ok() => name,
        _ => word,
    };
    if word.len() < 20 {
        return false;
    }
    // One long piece of letters and digits, or one that turns between small letters, large ones and digits all the time,
    // as chance has it and no name does.
    let mixed = |piece: &str| piece.len() >= 16 && piece.bytes().any(|b| b.is_ascii_digit()) && piece.bytes().any(|b| b.is_ascii_alphabetic());
    let kind = |b: u8| if b.is_ascii_digit() { 0 } else { 1 + u8::from(b.is_ascii_uppercase()) };
    let turns = word.split(['-', '_']).map(|piece| piece.as_bytes().windows(2).filter(|w| kind(w[0]) != kind(w[1])).count()).sum::<usize>();
    word.split(['-', '_']).any(mixed) || (word.bytes().filter(u8::is_ascii_digit).count() >= 2 && turns * 3 >= word.len())
}

/// The folders that may be named in the log.
struct Places {
    /// The person's home folder, which has their name in it: written as `~`.
    person: Vec<String>,
    /// Demido's data folder, and the one it runs from.
    own: Vec<String>,
}

impl Places {
    fn of(home: &Path) -> Self {
        // As it is called, and as it is really called.
        let both = |folder: PathBuf| [folder.canonicalize().ok(), Some(folder)].into_iter().flatten();
        let person: Vec<PathBuf> = directories::BaseDirs::new().into_iter().flat_map(|d| both(d.home_dir().to_path_buf())).collect();
        let program = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let own = [Some(home.to_path_buf()), program].into_iter().flatten().flat_map(both).filter(|own| !person.iter().any(|p| p.starts_with(own)));
        let said = |folder: &PathBuf| folder.display().to_string();
        Self { own: own.map(|f| said(&f)).collect(), person: person.iter().map(said).collect() }
    }

    /// The text without what is the person's own in it. A guess by its look, as `without_secrets`, and on the same side.
    fn without_names(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let before = out.chars().next_back().unwrap_or(' ');
            let begins = !before.is_alphanumeric() && !matches!(before, '/' | '\\' | ':' | '.' | '_' | '-' | '~' | '@' | ']');
            let cut = match c {
                '"' if before != '\\' => Some(self.quoted(&out, rest)),
                '`' => slip(&out, rest).map(|end| (HIDDEN.to_string(), end)),
                '@' => mail_address(&mut out, rest).map(|end| (HIDDEN.to_string(), end)),
                '+' if begins => telephone(rest).map(|end| (HIDDEN.to_string(), end)),
                _ if begins && is_path(rest) => {
                    let end = end_of_path(rest, before);
                    Some(self.place(&rest[..end]).unwrap_or_else(|| (A_PATH.to_string(), end)))
                }
                _ => None,
            };
            let (said, end) = cut.unwrap_or_else(|| (c.to_string(), c.len_utf8()));
            out.push_str(&said);
            rest = &rest[end..];
        }
        out
    }

    /// What is written of a text in quotes, and where it ends. `before`: what stands before it.
    fn quoted(&self, before: &str, text: &str) -> (String, usize) {
        let line = &text[..text.find('\n').unwrap_or(text.len())];
        let ends = line.char_indices().skip(1).find(|(at, c)| *c == '"' && !line[..*at].ends_with('\\')).map(|(at, _)| at);
        let end = ends.map_or(line.len(), |at| at + 1);
        let inside = &line[1..ends.unwrap_or(line.len())];
        // The name of a field, the system's own words for an error, an address that was looked at already.
        let field = text[end..].starts_with(':') && before.ends_with(['{', ',']);
        if field || before.ends_with("message: ") || inside.starts_with("http://") || inside.starts_with("https://") {
            return (line[..end].to_string(), end);
        }
        let said = match is_path(inside) {
            true => self.place(inside).filter(|(_, used)| *used == inside.len()).map_or(A_PATH.to_string(), |(said, _)| said),
            false => HIDDEN.to_string(),
        };
        (format!("\"{said}\""), end)
    }

    /// A place on the disk as the log may have it, and how much of the text that is: up to a space, since the text may go
    /// on after it. `None`: it is one of the person's.
    fn place(&self, path: &str) -> Option<(String, usize)> {
        let inside = |folder: &str| path.strip_prefix(folder).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')));
        let person = self.person.iter().map(String::as_str).find(|home| inside(home));
        // A line of a program's source, as a backtrace has it.
        let source = path.split_once(".rs:").is_some_and(|(name, line)| !name.contains(' ') && line.starts_with(|c: char| c.is_ascii_digit()));
        let own = self.own.iter().map(String::as_str).find(|own| inside(own));
        let systems = || THE_SYSTEMS.split('|').find(|f| inside(f)).filter(|_| person.is_none() && !NOT_THE_SYSTEMS.iter().any(|f| inside(f)));
        let known = if source { "" } else { own.or_else(systems)? }.len();
        let used = known + path[known..].find(char::is_whitespace).unwrap_or(path.len() - known);
        Some((person.map_or_else(|| path[..used].to_string(), |home| format!("~{}", &path[home.len()..used])), used))
    }
}

fn is_path(text: &str) -> bool {
    let named = |rest: Option<&str>| rest.is_some_and(|r| r.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '?')));
    let drive = text.starts_with(|c: char| c.is_ascii_alphabetic()) && (text[1..].starts_with(":\\") || (text[1..].starts_with(":/") && !text[1..].starts_with("://")));
    drive || text.starts_with("file://") || named(text.strip_prefix('/')) || named(text.strip_prefix("\\\\"))
}

/// Where a path ends that a text goes on after. Its names may have spaces in them: rather a word of the text too many than
/// a name too few.
fn end_of_path(text: &str, before: char) -> usize {
    // A backtrace has nothing after the line.
    if let Some(end) = text.find(".rs:").map(|at| at + 4)
        && !text[..end].contains(char::is_whitespace)
    {
        return end + text[end..].find(|c: char| !c.is_ascii_digit() && c != ':').unwrap_or(text.len() - end);
    }
    let ends: &[&str] = match before {
        '\'' => &["'", "\n"],
        '`' => &["`", "\n"],
        _ => &["\n", ": ", ":\n", ", ", "; ", " (", ")", "\""],
    };
    ends.iter().filter_map(|end| text.find(end)).min().unwrap_or(text.len())
}

/// Takes the name before an `@` off what was written, where this is a mail address, or a person as WhatsApp numbers them.
fn mail_address(out: &mut String, text: &str) -> Option<usize> {
    let name = out.len() - out.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')).len();
    let host = &text[1..];
    let host = host[..host.find(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '-')).unwrap_or(host.len())].trim_end_matches(['.', '-']);
    // `name@1.2.3` is a version of a package.
    if name == 0 || !host.rsplit_once('.').is_some_and(|(_, last)| last.starts_with(char::is_alphabetic)) {
        return None;
    }
    out.truncate(out.len() - name);
    Some(1 + host.len())
}

/// Where a telephone number ends, written with its country.
fn telephone(text: &str) -> Option<usize> {
    let number = &text[1..];
    let number = number[..number.find(|c: char| !c.is_ascii_digit() && !matches!(c, ' ' | '-' | '(' | ')')).unwrap_or(number.len())].trim_end_matches(|c: char| !c.is_ascii_digit());
    (number.starts_with(|c: char| c.is_ascii_digit()) && number.bytes().filter(u8::is_ascii_digit).count() >= 8).then_some(1 + number.len())
}

/// Where the text ends that Rust quotes when a program cuts it in the middle of a letter: whatever was being read.
fn slip(before: &str, text: &str) -> Option<usize> {
    let whole = &text[..text.find("\nBacktrace:").unwrap_or(text.len())];
    let slips = [") of ", "out of bounds of ", "slicing "].iter().any(|s| before.ends_with(s));
    slips.then(|| whole.rfind('`').filter(|at| *at > 0).map_or(whole.len(), |at| at + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn what_looks_like_a_key_is_taken_out_and_what_helps_stays() {
        for (said, kept) in [
            ("asked with sk-ant-api03-AbCdEf012345 twice", "asked with [hidden] twice"),
            ("error for url (https://api.telegram.org/bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw/getUpdates)", "error for url (https://api.telegram.org/bot123456789:[hidden]/getUpdates)"),
            ("GET https://me:pass@example.org/a/b?key=1&x=2 failed", "GET https://[hidden]@example.org/a/b?[hidden] failed"),
            ("\"http://127.0.0.1:7341/enter?code=0123\"", "\"http://127.0.0.1:7341/enter?[hidden]\""),
            ("Authorization: Bearer abc.def", "Authorization: Bearer [hidden]"),
            (r#"{"token":"short","n":1}"#, r#"{"token":"[hidden]","n":1}"#),
            ("smtp_password=heron, port 25", "smtp_password=[hidden], port 25"),
            ("key 3f9a5c0e7d1b4a2f8c6e0d9b7a5f3e1c", "key [hidden]"),
            ("dXNlcjpwYXNzd29yZDEyMzQ1Njc4OTA", "[hidden]"),
        ] {
            assert_eq!(without_secrets(said), kept);
        }
        for plain in [
            "Demido 0.1.0 is listening on http://127.0.0.1:7341",
            "Files: /home/ada/.local/share/demido",
            "DeepSeek-R1-0528-Qwen3-8B-GGUF and Qwen3-4B-Instruct-2507-GGUF-Q4_K_M were loaded",
            "session 0199f3a2-7c41-7d10-9b1e-2f6a4c8d0e13 was closed",
            "unexpected token: `}` in line 4",
            "Der Schlüssel fehlt: „größer“",
            "   3: demido_core::api::serve_from_here::{{closure}}::h1a2b3c4d5e6f7a8b",
            "llama-b12359-bin-ubuntu-cuda-13.5-x64.tar.gz",
        ] {
            assert_eq!(without_secrets(plain), plain);
        }
    }

    /// F45: it is what people send along, so what they wrote, what their things are called, where their files are and whom
    /// they write to is not in it; what Demido says of itself is.
    #[test]
    fn an_id_stays_whatever_its_letters_are() {
        for _ in 0..500 {
            let id = uuid::Uuid::new_v4();
            for said in [format!("session {id} ended"), format!("Files: /tmp/log-names-{id}")] {
                assert_eq!(without_secrets(&said), said);
            }
            assert_eq!(without_secrets(&format!("sk-ant-api03-{id}")), HIDDEN, "a key that ends as an id does is a key");
        }
    }

    #[test]
    fn what_is_the_persons_own_is_not_written_and_what_helps_is() {
        let home = TempDir::new("log-names");
        let person = directories::BaseDirs::new().unwrap().home_dir().display().to_string();
        let mut log = Log::open(&home).unwrap();
        let mut written = |said: &str| {
            std::fs::write(file(&home), "").unwrap();
            log.write_all(said.as_bytes()).unwrap();
            std::fs::read_to_string(file(&home)).unwrap()
        };
        let inside = |rest: &str| format!("{person}/{rest}");
        for said in [
            "A run of \"Write to Heron about the results\" could not be made: Storage failed: disk I/O error".to_string(),
            "The answer was Invalid(\"No chat is called \\\"Heron\\\". list_chats shows them.\")".into(),
            "a name that is cut \"Heron and\nafter it".into(),
            format!("Changes in {} are not followed: too many", inside("Documents/Letters to Heron")),
            format!("could not be opened ({}): gone", inside("Heron.pdf")),
            "Read of /run/media/ada/Heron/tax 2026.pdf: No such file".into(),
            "There is no folder '/mnt/disk/Of Heron' here".into(),
            "Read of C:\\Users\\Heron\\Desktop\\a b.txt: denied".into(),
            "Read of \\\\nas\\Heron\\a.txt: denied".into(),
            "This was not opened: file:///home/heron/Heron.txt".into(),
            "The vault \"Heron\": it is not there".into(),
            "550 no such user: Heron.k@mail.example".into(),
            "byte index 1 is not a char boundary; it is inside 'é' (bytes 0..2) of `é, `dear` Heron\nyours`\nBacktrace:\n   0: main".into(),
        ] {
            let kept = written(&said);
            assert!(!kept.contains("Heron"), "{said}\n{kept}");
            assert!(kept.len() > 10, "and something is said of it: {kept}");
        }
        assert_eq!(written("the call from +49 151 2345 6789 and 4915123456789@s.whatsapp.net ended"), "the call from [hidden] and [hidden] ended");
        assert_eq!(written(&format!("Read of {}: denied (os error 13)", inside("a b/c"))), "Read of [a path]: denied (os error 13)");
        // Where Demido itself is, without the person's name. (The Mac's folder for passing things has a name like a key's.)
        assert_eq!(written(&format!("Files: {}", home.display())), format!("Files: {}", without_secrets(&home.display().to_string()).replacen(&person, "~", 1)));
        for plain in [
            "2026-12-30T01:02:03.456789Z  INFO Demido 0.1.0 is listening on http://127.0.0.1:7341",
            "error sending request for url (https://api.telegram.org/bot123456789:[hidden]/getUpdates)",
            "Web UI: /usr/share/demido/ui",
            "GET /api/v1/settings and \"http://127.0.0.1:7341/enter\" and/or 3/4 at 10:30 +02:00",
            "Os { code: 2, kind: NotFound, message: \"No such file or directory\" }",
            "{\"state\":2,\"n\":1}",
            "   3: demido_core::api::serve::{{closure}}\n             at /rustc/0123456789/library/std/src/rt.rs:206:18",
            "npm @openai/codex@1.2.3 and `demido open --remote`",
            "Der Schlüssel fehlt: „größer“",
        ] {
            assert_eq!(written(plain), plain);
        }
    }

    #[test]
    fn the_log_is_private_and_begun_anew_before_it_is_large() {
        let home = TempDir::new("log");
        let mut log = Log::open(&home).unwrap();
        log.most = 40;
        for n in 0..3 {
            log.write_all(format!("line {n} of the log of today\n").as_bytes()).unwrap();
        }
        assert_eq!(end_of(&home, 9), ["line 2 of the log of today"]);
        assert_eq!(std::fs::read_to_string(folder(&home).join(BEFORE)).unwrap(), "line 1 of the log of today\n", "one before it is kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(file(&home)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Started again it is written on; a large one is put aside.
        drop(log);
        writeln!(Log::open(&home).unwrap(), "after a start").unwrap();
        assert_eq!(end_of(&home, 1), ["after a start"]);
        assert_eq!(end_of(&home, 9).len(), 2);
        std::fs::write(file(&home), "x".repeat(MOST_AT_START as usize + 1)).unwrap();
        drop(Log::open(&home).unwrap());
        assert!(end_of(&home, 9).is_empty());
    }

    #[test]
    fn why_the_server_ended_is_kept_until_it_runs() {
        let home = TempDir::new("log-problem");
        assert_eq!(problem(&home), None);
        keep_problem(&home, "The address is in use. password=heron");
        assert_eq!(problem(&home).unwrap().problem, "The address is in use. password=[hidden]");
        runs(&home);
        assert_eq!(problem(&home), None);
    }
}
