//! What the server says as it runs, kept in a file (DECISIONS F45): an app started from a menu has no output that anyone
//! could read, and "it does not start" can only be helped with what it said.
//!
//! - `logs/demido.log`, and the one before it as `demido.log.1`: a few megabytes at most, readable by this user only.
//! - What looks like a key is taken out before it is written, and so is what an address carries after its `?`: the log is
//!   what people send along when they ask for help.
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
/// What is written in place of a key.
const HIDDEN: &str = "[hidden]";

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
}

impl Log {
    pub fn open(home: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(folder(home))?;
        let at = file(home);
        let size = std::fs::metadata(&at).map_or(0, |m| m.len());
        let mut log = Self { open: Some(append(&at)?), at, size, most: MOST };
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
        let text = without_secrets(&String::from_utf8_lossy(said));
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
    if word.len() < 20 || uuid::Uuid::try_parse(word).is_ok_and(|_| word.contains('-')) {
        return false;
    }
    // One long piece of letters and digits, or one that turns between small letters, large ones and digits all the time,
    // as chance has it and no name does.
    let mixed = |piece: &str| piece.len() >= 16 && piece.bytes().any(|b| b.is_ascii_digit()) && piece.bytes().any(|b| b.is_ascii_alphabetic());
    let kind = |b: u8| if b.is_ascii_digit() { 0 } else { 1 + u8::from(b.is_ascii_uppercase()) };
    let turns = word.split(['-', '_']).map(|piece| piece.as_bytes().windows(2).filter(|w| kind(w[0]) != kind(w[1])).count()).sum::<usize>();
    word.split(['-', '_']).any(mixed) || (word.bytes().filter(u8::is_ascii_digit).count() >= 2 && turns * 3 >= word.len())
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
