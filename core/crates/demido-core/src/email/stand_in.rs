//! A mail server stand-in on this computer: the part of IMAP, of SMTP, of POP3 and of ManageSieve that Demido speaks, in
//! the clear, to try email with no real mailbox (DECISIONS Y). Used by the tests, and by a development build's trial
//! (`demido mail-stand-in`, debug builds only). It answers as RFC 3501 and RFC 5321 say, and writes down every
//! command it was sent, so that a test can see that nothing marked, moved or deleted a message.

use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// One message in one of the stand-in's mailboxes.
#[derive(Clone, Debug, Default)]
pub struct Held {
    pub uid: u32,
    pub seen: bool,
    pub raw: Vec<u8>,
    pub flagged: bool,
    pub answered: bool,
    pub forwarded: bool,
    /// Marked to go at the next EXPUNGE.
    pub deleted: bool,
    /// Its Gmail labels, when the stand-in plays Gmail (`Mailbox::gmail`).
    pub labels: Vec<String>,
}

/// A mailbox besides the inbox, with what it is for (RFC 6154): `\Sent`, `\Trash`, `\Drafts`, `\Archive`. Its name is in
/// ordinary letters; the server says it in modified UTF-7, as RFC 3501 has it, or as it is where it is `utf8_only`.
#[derive(Clone, Debug)]
pub struct Folder {
    pub name: String,
    pub role: Option<&'static str>,
    pub held: Vec<Held>,
}

/// What a stand-in does wrong, to see what Demido makes of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trouble {
    #[default]
    None,
    /// SMTP: it takes the message, and the connection breaks before its answer.
    BreaksAfterData,
    /// SMTP: it says for now that it cannot (451).
    Busy,
    /// SMTP: it does not take mail for the people whose address has this in it: `nobody`.
    KnowsNobody,
}

/// What the stand-in holds, and what it was sent.
#[derive(Debug, Default)]
pub struct Mailbox {
    pub user: String,
    pub password: String,
    pub inbox: Vec<Held>,
    /// The mailboxes besides the inbox: Sent, Drafts, Trash and Archive to start with.
    pub folders: Vec<Folder>,
    /// The UID the next message put in a mailbox gets.
    pub next_uid: u32,
    pub uid_validity: u32,
    /// Every IMAP command, as it came (the password in LOGIN taken out).
    pub commands: Vec<String>,
    /// Every message sent through its SMTP side, with the sign-in it came with and its envelope.
    pub sent: Vec<Sent>,
    /// It plays Gmail: `X-GM-EXT-1`, and each message's labels.
    pub gmail: bool,
    /// When a message arrived, by its UID, for those it is to say that of (`INTERNALDATE`): `24-Nov-2026 07:30:00 +0000`.
    pub arrived: std::collections::HashMap<u32, String>,
    /// Every POP3 command, as it came (the password in PASS taken out).
    pub pop_commands: Vec<String>,
    /// What it does not say it can do, of what it can: `MOVE`, `UIDPLUS`, `IDLE`, `LIST-STATUS`.
    pub lacks: Vec<String>,
    /// It takes nothing but UTF-8 (RFC 9755), once that is turned on.
    pub utf8_only: bool,
    /// It stops answering at a command that has this in it, and keeps the connection.
    pub stops_at: Option<String>,
    pub trouble: Trouble,
    /// Its filters (ManageSieve): each script by its name, and which is in use.
    pub scripts: std::collections::BTreeMap<String, String>,
    pub script_in_use: String,
}

/// What it says it can do, besides the first words.
const CAN: [&str; 7] = ["MOVE", "UIDPLUS", "SPECIAL-USE", "CREATE-SPECIAL-USE", "LIST-EXTENDED", "LIST-STATUS", "IDLE"];

#[derive(Clone, Debug)]
pub struct Sent {
    pub signed_in_as: String,
    pub from: String,
    pub to: Vec<String>,
    pub data: String,
}

pub type Shared = Arc<Mutex<Mailbox>>;

/// A message as a mail program would write it.
pub fn message(from: &str, to: &str, subject: &str, date: &str, body: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nDate: {date}\r\nMessage-ID: <{}@stand-in.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n",
        uuid::Uuid::new_v4().simple(),
        body.replace('\n', "\r\n")
    )
    .into_bytes()
}

/// The words of a command line: quoted strings as one word each.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut escaped) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '\\' if quoted && !escaped => escaped = true,
            '"' if !escaped => quoted = !quoted,
            ' ' if !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => {
                word.push(c);
                escaped = false;
            }
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

impl Mailbox {
    fn can(&self) -> String {
        let mut out: Vec<&str> = CAN.into_iter().filter(|c| !self.lacks.iter().any(|l| l == c)).collect();
        if self.gmail {
            out.push("X-GM-EXT-1");
        }
        if self.utf8_only {
            out.extend(["ENABLE", "UTF8=ONLY"]);
        }
        out.join(" ")
    }

    /// A mailbox's name as the server says it, and what one it was told is.
    fn said(&self, name: &str) -> String {
        if self.utf8_only { name.to_string() } else { super::names::write(name) }
    }

    fn told(&self, name: &str) -> String {
        if self.utf8_only { name.to_string() } else { super::names::read(name) }
    }

    fn status(&self, name: &str) -> Option<String> {
        let held = self.held_in(name)?;
        let next = held.iter().map(|h| h.uid + 1).max().unwrap_or(1).max(self.next_uid);
        Some(format!("* STATUS \"{}\" (MESSAGES {} UNSEEN {} UIDNEXT {next} UIDVALIDITY {})\r\n", self.said(name), held.len(), held.iter().filter(|h| !h.seen).count(), self.uid_validity))
    }

    /// Puts a message into a mailbox, as mail that comes does. Its UID.
    pub fn comes(&mut self, name: &str, raw: Vec<u8>) -> u32 {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.place(name).expect("a mailbox it has").push(Held { uid, raw, ..Held::default() });
        uid
    }

    /// A mailbox by its name; INBOX in any case.
    pub fn place(&mut self, name: &str) -> Option<&mut Vec<Held>> {
        if name.eq_ignore_ascii_case("INBOX") {
            return Some(&mut self.inbox);
        }
        self.folders.iter_mut().find(|f| f.name == name).map(|f| &mut f.held)
    }

    /// The same, to look at.
    pub fn held_in(&self, name: &str) -> Option<&Vec<Held>> {
        if name.eq_ignore_ascii_case("INBOX") {
            return Some(&self.inbox);
        }
        self.folders.iter().find(|f| f.name == name).map(|f| &f.held)
    }
}

fn header_of(raw: &[u8]) -> &[u8] {
    raw.windows(4).position(|w| w == b"\r\n\r\n").map_or(raw, |at| &raw[..at + 4])
}

/// The ranges of numbers a set names, `3:5`, `7`, `2:*`, within 1 to `last`.
fn ranges(set: &str, last: u32) -> impl Iterator<Item = RangeInclusive<u32>> {
    set.split(',').map(move |part| {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        let at = |s: &str| if s == "*" { last } else { s.parse().unwrap_or(0) };
        let (a, b) = (at(a), at(b));
        a.min(b).max(1)..=a.max(b).min(last)
    })
}

/// Whether a set names this number. Asked of each, and never written out: `2:*` is four thousand million of them.
fn names(set: &str, n: u32) -> bool {
    ranges(set, u32::MAX).any(|r| r.contains(&n))
}

/// The day a message has in its `Date`, as a search is told one: `2026-12-29`.
fn day_of(raw: &[u8]) -> Option<jiff::civil::Date> {
    let date = mail_parser::MessageParser::default().parse(raw)?.date()?.to_timestamp();
    Some(jiff::Timestamp::from_second(date).ok()?.to_zoned_datetime(jiff::tz::TimeZone::UTC).date())
}

/// Whether a message answers a search: each `TEXT`, `SUBJECT`, `FROM` or `BODY` word found in it, any case.
fn answers(held: &Held, criteria: &[String]) -> bool {
    let mut rest = criteria.iter();
    while rest.len() > 0 {
        if !answers_one(held, &mut rest) {
            return false;
        }
    }
    true
}

/// The next of a search's questions, which may hold others: `NOT …`, `OR … …`, `(…)`.
fn answers_one(held: &Held, rest: &mut std::slice::Iter<'_, String>) -> bool {
    let all = String::from_utf8_lossy(&held.raw).to_lowercase();
    let head = String::from_utf8_lossy(header_of(&held.raw)).to_lowercase();
    {
        let Some(key) = rest.next() else { return true };
        // Questions in brackets, one within: `(FROM "ada")`.
        let inner = key.strip_prefix('(').map(str::to_string);
        let key = inner.unwrap_or_else(|| key.clone()).trim_end_matches(')').to_ascii_uppercase();
        let on = |f: fn(jiff::civil::Date, jiff::civil::Date) -> bool, day: Option<&String>| {
            day.and_then(|d| jiff::civil::Date::strptime("%d-%b-%Y", d.trim_end_matches(')')).ok()).zip(day_of(&held.raw)).is_some_and(|(asked, at)| f(at, asked))
        };
        match key.as_str() {
            "NOT" => !answers_one(held, rest),
            "OR" => {
                let (a, b) = (answers_one(held, rest), answers_one(held, rest));
                a || b
            }
            "BEFORE" => on(|at, asked| at < asked, rest.next()),
            "SINCE" => on(|at, asked| at >= asked, rest.next()),
            "SEEN" => held.seen,
            "TO" | "CC" => rest.next().is_some_and(|w| head.lines().any(|l| l.starts_with(&format!("{}:", key.to_lowercase())) && l.contains(&w.trim_end_matches(')').to_lowercase()))),
            "X-GM-RAW" => rest.next().is_some_and(|w| w.split_whitespace().all(|w| all.contains(&w.to_lowercase()))),
            "ALL" => true,
            "TEXT" | "BODY" => rest.next().is_some_and(|w| all.contains(&w.trim_end_matches(')').to_lowercase())),
            "SUBJECT" => rest.next().is_some_and(|w| head.lines().any(|l| l.starts_with("subject:") && l.contains(&w.trim_end_matches(')').to_lowercase()))),
            "FROM" => rest.next().is_some_and(|w| head.lines().any(|l| l.starts_with("from:") && l.contains(&w.trim_end_matches(')').to_lowercase()))),
            "HEADER" => {
                let (field, value) = (rest.next().map(|f| f.to_lowercase()).unwrap_or_default(), rest.next().map(|v| v.to_lowercase()).unwrap_or_default());
                head.lines().any(|l| l.starts_with(&format!("{field}:")) && l.contains(&value))
            }
            "UID" => rest.next().is_some_and(|set| names(set, held.uid)),
            "UNSEEN" => !held.seen,
            "FLAGGED" => held.flagged,
            "CHARSET" => {
                rest.next();
                true
            }
            _ => true,
        }
    }
}

fn flags_of(held: &Held) -> String {
    let mut f = Vec::new();
    if held.seen {
        f.push("\\Seen");
    }
    if held.flagged {
        f.push("\\Flagged");
    }
    if held.answered {
        f.push("\\Answered");
    }
    if held.forwarded {
        f.push("$Forwarded");
    }
    if held.deleted {
        f.push("\\Deleted");
    }
    format!("FLAGS ({})", f.join(" "))
}

/// A word in quotes, or NIL.
fn said_as(word: Option<&str>) -> String {
    word.map_or("NIL".into(), |w| format!("\"{}\"", w.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// What a message is made of (`BODYSTRUCTURE`, RFC 3501 7.4.2), and the parts of it by their numbers.
fn made_of(raw: &[u8]) -> (String, Vec<(String, Vec<u8>)>) {
    use mail_parser::{ContentType, MessageParser, MessagePart, PartKind};
    let Some(m) = MessageParser::default().parse(raw) else { return ("(\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 0 0)".into(), Vec::new()) };
    fn part(p: MessagePart<'_>, at: &str, out: &mut Vec<(String, Vec<u8>)>) -> String {
        let kind = p.content_type();
        let params = |c: Option<ContentType<'_>>| {
            let all: Vec<String> = c.iter().flat_map(|c| c.attributes()).map(|(name, value)| format!("{} {}", said_as(Some(name)), said_as(Some(value)))).collect();
            if all.is_empty() { "NIL".into() } else { format!("({})", all.join(" ")) }
        };
        if matches!(p.kind(), PartKind::Multipart) {
            let parts: Vec<String> = p.children().enumerate().map(|(i, inner)| part(inner, &if at.is_empty() { (i + 1).to_string() } else { format!("{at}.{}", i + 1) }, out)).collect();
            return format!("({} {} {} NIL NIL)", parts.join(""), said_as(Some(kind.and_then(|k| k.subtype()).unwrap_or("mixed"))), params(kind));
        }
        let body = p.raw_body();
        out.push((if at.is_empty() { "1".into() } else { at.to_string() }, body.to_vec()));
        let ty = kind.map_or("text", |k| k.ctype());
        let lines = if ty.eq_ignore_ascii_case("text") { format!(" {}", body.iter().filter(|b| **b == b'\n').count()) } else { String::new() };
        let disposition = p.content_disposition().map_or("NIL".into(), |d| format!("({} {})", said_as(Some(d.ctype())), params(Some(d))));
        format!(
            "({} {} {} {} NIL {} {}{lines} NIL {disposition} NIL NIL)",
            said_as(Some(ty)),
            said_as(Some(kind.and_then(|k| k.subtype()).unwrap_or("plain"))),
            params(kind),
            said_as(p.content_id().map(|i| format!("<{i}>")).as_deref()),
            said_as(Some(p.content_transfer_encoding().unwrap_or("7bit"))),
            body.len(),
        )
    }
    let mut out = Vec::new();
    let made = part(m.root_part(), "", &mut out);
    (made, out)
}

/// What a `BODY[1.2]<0.500>` asks for: the part, where in it, and how much.
fn piece(what: &str) -> Option<(String, usize, usize)> {
    let (name, rest) = what.split_once("BODY.PEEK[")?.1.split_once(']')?;
    if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (from, most) =
        rest.strip_prefix('<').and_then(|r| r.split_once('>')).and_then(|(r, _)| r.split_once('.')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((0, usize::MAX));
    Some((name.to_string(), from, most))
}

/// Says nothing more, and keeps the connection until the other end lets it go.
async fn stops(mut reader: impl tokio::io::AsyncRead + Unpin) {
    let mut thrown = [0u8; 512];
    while reader.read(&mut thrown).await.is_ok_and(|n| n > 0) {}
}

fn stops_at(box_: &Shared, line: &str) -> bool {
    box_.lock().unwrap().stops_at.as_deref().is_some_and(|at| line.to_ascii_uppercase().contains(at))
}

async fn imap(stream: TcpStream, box_: Shared) {
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let _ = write.write_all(b"* OK Demido's stand-in is ready\r\n").await;
    // The mailbox this connection has open, and whether it may change it (SELECT) or only look (EXAMINE).
    let (mut open, mut may_change) = (String::from("INBOX"), false);
    let mut told = 0;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let line = line.trim_end_matches(['\r', '\n']).to_string();
        let w = words(&line);
        let (Some(tag), Some(command)) = (w.first(), w.get(1)) else { continue };
        let command = command.to_ascii_uppercase();
        box_.lock().unwrap().commands.push(if command == "LOGIN" { format!("{tag} LOGIN {}", w.get(2).cloned().unwrap_or_default()) } else { line.clone() });
        if stops_at(&box_, &line) {
            return stops(reader).await;
        }
        let mut out: Vec<u8> = Vec::new();
        // UID FETCH, UID SEARCH and the rest: the command is the word after UID.
        let (by_uid, verb, args): (bool, String, Vec<String>) =
            if command == "UID" { (true, w.get(2).map(|v| v.to_ascii_uppercase()).unwrap_or_default(), w[3.min(w.len())..].to_vec()) } else { (false, command.clone(), w[2.min(w.len())..].to_vec()) };
        match verb.as_str() {
            "CAPABILITY" => {
                let can = box_.lock().unwrap().can();
                out.extend_from_slice(format!("* CAPABILITY IMAP4rev1 STARTTLS {can}\r\n{tag} OK CAPABILITY completed\r\n").as_bytes())
            }
            // The stand-in speaks no TLS: it says yes, as a server would, and then cannot go on.
            "STARTTLS" => {
                let _ = write.write_all(format!("{tag} OK Begin TLS negotiation now\r\n").as_bytes()).await;
                return;
            }
            "ENABLE" => out.extend_from_slice(format!("* ENABLED {}\r\n{tag} OK ENABLE completed\r\n", args.join(" ")).as_bytes()),
            "STATUS" => {
                let b = box_.lock().unwrap();
                match b.status(&b.told(args.first().map(String::as_str).unwrap_or_default())) {
                    Some(said) => out.extend_from_slice(format!("{said}{tag} OK STATUS completed\r\n").as_bytes()),
                    None => out.extend_from_slice(format!("{tag} NO [NONEXISTENT] no such mailbox\r\n").as_bytes()),
                }
            }
            // It says that something is new as soon as the open mailbox holds another number of messages than it said last
            // on this connection, also when that changed before it was listened to, as real servers do.
            "IDLE" => {
                let count = || box_.lock().unwrap().held_in(&open).map_or(0, Vec::len);
                let _ = write.write_all(b"+ idling\r\n").await;
                let mut end = String::new();
                loop {
                    tokio::select! {
                        came = reader.read_line(&mut end) => {
                            if !came.is_ok_and(|n| n > 0) {
                                return;
                            }
                            break;
                        }
                        _ = tokio::time::sleep(std::time::Duration::from_millis(25)) => {
                            if count() != told {
                                told = count();
                                let _ = write.write_all(format!("* {told} EXISTS\r\n").as_bytes()).await;
                            }
                        }
                    }
                }
                out.extend_from_slice(format!("{tag} OK IDLE terminated\r\n").as_bytes());
            }
            "CREATE" | "DELETE" | "RENAME" => {
                let mut b = box_.lock().unwrap();
                let (name, to) = (b.told(args.first().map(String::as_str).unwrap_or_default()), args.get(1).map(|n| b.told(n)));
                let there = b.held_in(&name).is_some();
                let ok = match verb.as_str() {
                    "CREATE" if !there && !b.lacks.iter().any(|l| l == "CREATE") => {
                        let role = ["\\Archive", "\\Junk", "\\Trash", "\\Sent", "\\Drafts"].into_iter().find(|r| line.contains(*r));
                        b.folders.push(Folder { name, role, held: Vec::new() });
                        true
                    }
                    "DELETE" if there => {
                        b.folders.retain(|f| f.name != name);
                        true
                    }
                    "RENAME" if there && to.as_ref().is_some_and(|t| b.held_in(t).is_none()) => {
                        let to = to.unwrap_or_default();
                        for f in &mut b.folders {
                            if f.name == name {
                                f.name = to.clone();
                            } else if let Some(rest) = f.name.strip_prefix(&format!("{name}/")) {
                                f.name = format!("{to}/{rest}");
                            }
                        }
                        true
                    }
                    _ => false,
                };
                out.extend_from_slice(if ok { format!("{tag} OK {verb} completed\r\n") } else { format!("{tag} NO {verb}: there is one already, or none\r\n") }.as_bytes());
            }
            "SUBSCRIBE" | "UNSUBSCRIBE" => out.extend_from_slice(format!("{tag} OK {verb} completed\r\n").as_bytes()),
            "APPEND" => {
                let name = box_.lock().unwrap().told(args.first().map(String::as_str).unwrap_or_default());
                let size: usize = line.rsplit('{').next().and_then(|n| n.trim_end_matches('}').parse().ok()).unwrap_or(0);
                if box_.lock().unwrap().held_in(&name).is_none() {
                    out.extend_from_slice(format!("{tag} NO [TRYCREATE] no mailbox {name}\r\n").as_bytes());
                } else {
                    let _ = write.write_all(b"+ Ready for literal data\r\n").await;
                    let mut raw = vec![0u8; size];
                    if reader.read_exact(&mut raw).await.is_err() {
                        return;
                    }
                    let mut end = String::new();
                    let _ = reader.read_line(&mut end).await;
                    let upper = line.to_ascii_uppercase();
                    let mut b = box_.lock().unwrap();
                    let uid = b.next_uid;
                    b.next_uid += 1;
                    let validity = b.uid_validity;
                    // The time another program says it came, for a message that does not say itself when it was written.
                    if let Some(when) = line.rsplit('"').nth(1).filter(|w| w.contains(':') && w.contains('-')) {
                        b.arrived.insert(uid, when.trim().to_string());
                    }
                    b.place(&name).expect("looked at").push(Held { uid, seen: upper.contains("\\SEEN"), raw, ..Held::default() });
                    out.extend_from_slice(format!("{tag} OK [APPENDUID {validity} {uid}] APPEND completed\r\n").as_bytes());
                }
            }
            "LOGIN" => {
                let b = box_.lock().unwrap();
                let ok = w.get(2) == Some(&b.user) && w.get(3) == Some(&b.password);
                out.extend_from_slice(if ok { format!("{tag} OK LOGIN completed\r\n") } else { format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n") }.as_bytes());
            }
            "EXAMINE" | "SELECT" => {
                let b = box_.lock().unwrap();
                let name = b.told(args.first().map(String::as_str).unwrap_or_default());
                match b.held_in(&name) {
                    None => out.extend_from_slice(format!("{tag} NO [NONEXISTENT] no mailbox {name}\r\n").as_bytes()),
                    Some(held) => {
                        (open, may_change, told) = (name, verb == "SELECT", held.len());
                        out.extend_from_slice(
                            format!(
                                "* FLAGS (\\Seen \\Answered \\Flagged \\Deleted)\r\n* {} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY {}] UIDs valid\r\n{tag} OK [{}] {verb} completed\r\n",
                                held.len(),
                                b.uid_validity,
                                if may_change { "READ-WRITE" } else { "READ-ONLY" }
                            )
                            .as_bytes(),
                        );
                    }
                }
            }
            "FETCH" => {
                let (set, what) = (args.first().cloned().unwrap_or_default(), args[1.min(args.len())..].join(" "));
                let b = box_.lock().unwrap();
                let held = b.held_in(&open).cloned().unwrap_or_default();
                let last = held.len() as u32;
                let chosen: Vec<(u32, &Held)> = if by_uid {
                    held.iter().enumerate().filter(|(_, h)| names(&set, h.uid)).map(|(i, h)| (i as u32 + 1, h)).collect()
                } else {
                    ranges(&set, last).flatten().map(|n| (n, &held[n as usize - 1])).collect()
                };
                let upper = what.to_ascii_uppercase();
                for (n, h) in chosen {
                    let mut parts = format!("* {n} FETCH (UID {}", h.uid).into_bytes();
                    if upper.contains("FLAGS") {
                        parts.extend_from_slice(format!(" {}", flags_of(h)).as_bytes());
                    }
                    if let Some(when) = b.arrived.get(&h.uid).filter(|_| upper.contains("INTERNALDATE")) {
                        parts.extend_from_slice(format!(" INTERNALDATE \"{when}\"").as_bytes());
                    }
                    if upper.contains("RFC822.SIZE") {
                        parts.extend_from_slice(format!(" RFC822.SIZE {}", h.raw.len()).as_bytes());
                    }
                    if upper.contains("X-GM-LABELS") {
                        let labels: Vec<String> = h.labels.iter().map(|l| if l.starts_with('\\') { l.clone() } else { format!("\"{l}\"") }).collect();
                        parts.extend_from_slice(format!(" X-GM-LABELS ({})", labels.join(" ")).as_bytes());
                    }
                    if upper.contains("BODYSTRUCTURE") {
                        parts.extend_from_slice(format!(" BODYSTRUCTURE {}", made_of(&h.raw).0).as_bytes());
                    }
                    if let Some((name, from, most)) = piece(&upper) {
                        let all = made_of(&h.raw).1.into_iter().find(|(at, _)| *at == name).map(|(_, b)| b).unwrap_or_default();
                        let some = &all[from.min(all.len())..from.saturating_add(most).min(all.len())];
                        parts.extend_from_slice(format!(" BODY[{name}]<{from}> {{{}}}\r\n", some.len()).as_bytes());
                        parts.extend_from_slice(some);
                    } else if upper.contains("BODY.PEEK[HEADER]") || upper.contains("BODY[HEADER]") {
                        let head = header_of(&h.raw);
                        parts.extend_from_slice(format!(" BODY[HEADER] {{{}}}\r\n", head.len()).as_bytes());
                        parts.extend_from_slice(head);
                    } else if upper.contains("BODY.PEEK[]") || upper.contains("BODY[]") {
                        parts.extend_from_slice(format!(" BODY[] {{{}}}\r\n", h.raw.len()).as_bytes());
                        parts.extend_from_slice(&h.raw);
                    }
                    parts.extend_from_slice(b")\r\n");
                    out.extend_from_slice(&parts);
                }
                out.extend_from_slice(format!("{tag} OK FETCH completed\r\n").as_bytes());
            }
            "SEARCH" => {
                let b = box_.lock().unwrap();
                let held = b.held_in(&open).cloned().unwrap_or_default();
                let found: Vec<String> = held.iter().enumerate().filter(|(_, h)| !h.deleted && answers(h, &args)).map(|(i, h)| if by_uid { h.uid.to_string() } else { (i + 1).to_string() }).collect();
                out.extend_from_slice(format!("* SEARCH {}\r\n{tag} OK SEARCH completed\r\n", found.join(" ")).trim_start().as_bytes());
                if found.is_empty() {
                    out = format!("* SEARCH\r\n{tag} OK SEARCH completed\r\n").into_bytes();
                }
            }
            "STORE" if !may_change => out.extend_from_slice(format!("{tag} NO [READ-ONLY] the mailbox was opened with EXAMINE\r\n").as_bytes()),
            "STORE" => {
                let (set, how) = (args.first().cloned().unwrap_or_default(), args.get(1).map(|h| h.to_ascii_uppercase()).unwrap_or_default());
                let named = args[2.min(args.len())..].join(" ").to_ascii_uppercase();
                let on = !how.starts_with('-');
                let mut b = box_.lock().unwrap();
                let held = b.place(&open).expect("it was opened");
                for (i, h) in held.iter_mut().enumerate() {
                    if !names(&set, if by_uid { h.uid } else { i as u32 + 1 }) {
                        continue;
                    }
                    if named.contains("\\SEEN") {
                        h.seen = on;
                    }
                    if named.contains("\\FLAGGED") {
                        h.flagged = on;
                    }
                    if named.contains("\\ANSWERED") {
                        h.answered = on;
                    }
                    if named.contains("$FORWARDED") {
                        h.forwarded = on;
                    }
                    if named.contains("\\DELETED") {
                        h.deleted = on;
                    }
                    if how.contains("X-GM-LABELS") {
                        for label in args[2.min(args.len())..].iter().map(|l| l.trim_matches(['(', ')']).to_string()).filter(|l| !l.is_empty()) {
                            if on && !h.labels.contains(&label) {
                                h.labels.push(label);
                            } else if !on {
                                h.labels.retain(|x| x != &label);
                            }
                        }
                    }
                    if !how.contains(".SILENT") {
                        out.extend_from_slice(format!("* {} FETCH (UID {} {})\r\n", i + 1, h.uid, flags_of(h)).as_bytes());
                    }
                }
                out.extend_from_slice(format!("{tag} OK STORE completed\r\n").as_bytes());
            }
            "COPY" | "MOVE" if verb == "MOVE" && !may_change => out.extend_from_slice(format!("{tag} NO [READ-ONLY] the mailbox was opened with EXAMINE\r\n").as_bytes()),
            "COPY" | "MOVE" => {
                let mut b = box_.lock().unwrap();
                let (set, to) = (args.first().cloned().unwrap_or_default(), b.told(args.get(1).map(String::as_str).unwrap_or_default()));
                if b.held_in(&to).is_none() {
                    out.extend_from_slice(format!("{tag} NO [TRYCREATE] no mailbox {to}\r\n").as_bytes());
                } else {
                    let from = b.place(&open).expect("it was opened");
                    let chosen: Vec<(usize, Held)> = from.iter().enumerate().filter(|(i, h)| names(&set, if by_uid { h.uid } else { *i as u32 + 1 })).map(|(i, h)| (i, h.clone())).collect();
                    if verb == "MOVE" {
                        for (i, _) in chosen.iter().rev() {
                            from.remove(*i);
                            out.extend_from_slice(format!("* {} EXPUNGE\r\n", i + 1).as_bytes());
                        }
                    }
                    let (mut were, mut are) = (Vec::new(), Vec::new());
                    for (_, mut h) in chosen {
                        were.push(h.uid.to_string());
                        h.uid = b.next_uid;
                        are.push(h.uid.to_string());
                        h.deleted = false;
                        b.next_uid += 1;
                        b.place(&to).expect("looked at").push(h);
                    }
                    // MOVE says where they went before it says that they are gone (RFC 6851); COPY, at its end.
                    let went = if were.is_empty() || b.lacks.iter().any(|l| l == "UIDPLUS") { String::new() } else { format!("[COPYUID {} {} {}] ", b.uid_validity, were.join(","), are.join(",")) };
                    if verb == "MOVE" && !went.is_empty() {
                        out.splice(0..0, format!("* OK {went}moved\r\n").into_bytes());
                        out.extend_from_slice(format!("{tag} OK MOVE completed\r\n").as_bytes());
                    } else {
                        out.extend_from_slice(format!("{tag} OK {went}{verb} completed\r\n").as_bytes());
                    }
                }
            }
            "EXPUNGE" if !may_change => out.extend_from_slice(format!("{tag} NO [READ-ONLY] the mailbox was opened with EXAMINE\r\n").as_bytes()),
            "EXPUNGE" => {
                let only = by_uid.then(|| args.first().cloned().unwrap_or_default());
                let mut b = box_.lock().unwrap();
                let held = b.place(&open).expect("it was opened");
                let mut i = 0;
                while i < held.len() {
                    if held[i].deleted && only.as_ref().is_none_or(|set| names(set, held[i].uid)) {
                        held.remove(i);
                        out.extend_from_slice(format!("* {} EXPUNGE\r\n", i + 1).as_bytes());
                    } else {
                        i += 1;
                    }
                }
                out.extend_from_slice(format!("{tag} OK EXPUNGE completed\r\n").as_bytes());
            }
            "LIST" => {
                let b = box_.lock().unwrap();
                let counts = line.contains("STATUS (");
                out.extend_from_slice(b"* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n");
                for f in &b.folders {
                    out.extend_from_slice(format!("* LIST (\\HasNoChildren{}) \"/\" \"{}\"\r\n", f.role.map(|r| format!(" {r}")).unwrap_or_default(), b.said(&f.name)).as_bytes());
                }
                for name in std::iter::once("INBOX").chain(b.folders.iter().map(|f| f.name.as_str())).filter(|_| counts) {
                    out.extend_from_slice(b.status(name).unwrap_or_default().as_bytes());
                }
                out.extend_from_slice(format!("{tag} OK LIST completed\r\n").as_bytes());
            }
            "NOOP" | "CLOSE" => out.extend_from_slice(format!("{tag} OK {verb} completed\r\n").as_bytes()),
            "LOGOUT" => {
                let _ = write.write_all(format!("* BYE Demido's stand-in says goodbye\r\n{tag} OK LOGOUT completed\r\n").as_bytes()).await;
                return;
            }
            // The rest: this stand-in does none of them, and says so.
            _ => out.extend_from_slice(format!("{tag} BAD the stand-in does not do {command}\r\n").as_bytes()),
        }
        if write.write_all(&out).await.is_err() {
            return;
        }
    }
}

async fn smtp(stream: TcpStream, box_: Shared) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let _ = write.write_all(b"220 stand-in.example ESMTP Demido's stand-in\r\n").await;
    let (mut signed_in_as, mut from, mut to) = (String::new(), String::new(), Vec::new());
    let mut waiting_for_login = 0;
    // An address of the envelope, without what is said behind it (`BODY=8BITMIME`).
    let address = |rest: &str| rest.trim().trim_start_matches('<').split('>').next().unwrap_or_default().to_string();
    while let Ok(Some(line)) = lines.next_line().await {
        let upper = line.to_ascii_uppercase();
        if stops_at(&box_, &line) {
            return stops(lines.into_inner()).await;
        }
        let trouble = box_.lock().unwrap().trouble;
        let reply: String = if waiting_for_login == 1 {
            signed_in_as = String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(line.trim()).unwrap_or_default()).into_owned();
            waiting_for_login = 2;
            "334 UGFzc3dvcmQ6\r\n".into()
        } else if waiting_for_login == 2 {
            let password = String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(line.trim()).unwrap_or_default()).into_owned();
            waiting_for_login = 0;
            let b = box_.lock().unwrap();
            if signed_in_as == b.user && password == b.password { "235 2.7.0 Accepted\r\n".into() } else { "535 5.7.8 Bad credentials\r\n".into() }
        } else if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            "250-stand-in.example\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME\r\n".into()
        } else if let Some(rest) = upper.strip_prefix("AUTH PLAIN") {
            let given = line[line.len() - rest.len()..].trim();
            let plain = base64::engine::general_purpose::STANDARD.decode(given).unwrap_or_default();
            let parts: Vec<String> = plain.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p).into_owned()).collect();
            let b = box_.lock().unwrap();
            signed_in_as = parts.get(1).cloned().unwrap_or_default();
            if parts.get(1) == Some(&b.user) && parts.get(2) == Some(&b.password) { "235 2.7.0 Accepted\r\n".into() } else { "535 5.7.8 Bad credentials\r\n".into() }
        } else if upper.starts_with("AUTH LOGIN") {
            waiting_for_login = 1;
            "334 VXNlcm5hbWU6\r\n".into()
        } else if upper.starts_with("MAIL FROM:") {
            from = address(&line[10..]);
            if trouble == Trouble::Busy { "451 4.3.0 Try again later\r\n".into() } else { "250 2.1.0 OK\r\n".into() }
        } else if upper.starts_with("RCPT TO:") {
            let one = address(&line[8..]);
            if trouble == Trouble::KnowsNobody && one.contains("nobody") {
                "550 5.1.1 No such person here\r\n".into()
            } else {
                to.push(one);
                "250 2.1.5 OK\r\n".into()
            }
        } else if upper == "DATA" {
            let _ = write.write_all(b"354 Go ahead\r\n").await;
            let mut data = String::new();
            while let Ok(Some(l)) = lines.next_line().await {
                if l == "." {
                    break;
                }
                data.push_str(&l);
                data.push('\n');
            }
            box_.lock().unwrap().sent.push(Sent { signed_in_as: signed_in_as.clone(), from: from.clone(), to: std::mem::take(&mut to), data });
            if trouble == Trouble::BreaksAfterData {
                return;
            }
            "250 2.0.0 Queued\r\n".into()
        } else if upper == "QUIT" {
            let _ = write.write_all(b"221 2.0.0 Bye\r\n").await;
            return;
        } else if upper == "RSET" || upper == "NOOP" {
            "250 OK\r\n".into()
        } else {
            "502 5.5.1 Not done by the stand-in\r\n".into()
        };
        if write.write_all(reply.as_bytes()).await.is_err() {
            return;
        }
    }
}

/// Its filters (ManageSieve, RFC 5804): AUTHENTICATE, LISTSCRIPTS, GETSCRIPT, PUTSCRIPT, SETACTIVE, LOGOUT.
async fn sieve(stream: TcpStream, box_: Shared) {
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let _ = write.write_all(b"\"IMPLEMENTATION\" \"Demido's stand-in\"\r\n\"SIEVE\" \"fileinto vacation include date relational\"\r\n\"SASL\" \"PLAIN\"\r\nOK\r\n").await;
    let mut signed_in = false;
    loop {
        let mut line = String::new();
        if !reader.read_line(&mut line).await.is_ok_and(|n| n > 0) {
            return;
        }
        let w = words(line.trim_end());
        let (verb, name) = (w.first().map(|v| v.to_ascii_uppercase()).unwrap_or_default(), w.get(1).cloned().unwrap_or_default());
        let out: String = match verb.as_str() {
            "AUTHENTICATE" => {
                let given = base64::engine::general_purpose::STANDARD.decode(w.get(2).cloned().unwrap_or_default()).unwrap_or_default();
                let b = box_.lock().unwrap();
                signed_in = given == format!("\0{}\0{}", b.user, b.password).into_bytes();
                if signed_in { "OK\r\n".into() } else { "NO \"Bad credentials\"\r\n".into() }
            }
            "LOGOUT" => {
                let _ = write.write_all(b"OK\r\n").await;
                return;
            }
            _ if !signed_in => "NO \"Sign in first\"\r\n".into(),
            "LISTSCRIPTS" => {
                let b = box_.lock().unwrap();
                b.scripts.keys().map(|n| format!("\"{n}\"{}\r\n", if *n == b.script_in_use { " ACTIVE" } else { "" })).collect::<String>() + "OK\r\n"
            }
            "GETSCRIPT" => match box_.lock().unwrap().scripts.get(&name) {
                Some(text) => format!("{{{}}}\r\n{text}\r\nOK\r\n", text.len()),
                None => "NO (NONEXISTENT) \"There is no such script\"\r\n".into(),
            },
            "PUTSCRIPT" => {
                let size: usize = line.trim_end().rsplit('{').next().and_then(|n| n.trim_end_matches(['}', '+']).parse().ok()).unwrap_or(0);
                let mut text = vec![0u8; size];
                if reader.read_exact(&mut text).await.is_err() {
                    return;
                }
                let mut end = String::new();
                let _ = reader.read_line(&mut end).await;
                box_.lock().unwrap().scripts.insert(name, String::from_utf8_lossy(&text).into_owned());
                "OK\r\n".into()
            }
            "SETACTIVE" => {
                box_.lock().unwrap().script_in_use = name;
                "OK\r\n".into()
            }
            _ => "NO \"The stand-in does not do that\"\r\n".into(),
        };
        if write.write_all(out.as_bytes()).await.is_err() {
            return;
        }
    }
}

/// Starts the filters' port over a stand-in's mailbox.
pub async fn start_sieve(box_: Shared) -> std::io::Result<u16> {
    let at = TcpListener::bind("127.0.0.1:0").await?;
    let port = at.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((s, _)) = at.accept().await {
            tokio::spawn(sieve(s, box_.clone()));
        }
    });
    Ok(port)
}

/// A POP3 side over the same inbox (RFC 1939): USER and PASS, STAT, UIDL, LIST, TOP, RETR, DELE (done at QUIT), and STLS,
/// to which it says yes and then cannot go on, speaking no TLS.
async fn pop3(stream: TcpStream, box_: Shared) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let _ = write.write_all(b"+OK Demido's POP3 stand-in is ready\r\n").await;
    let (mut user, mut signed_in, mut gone): (String, bool, Vec<u32>) = (String::new(), false, Vec::new());
    let multi = |body: &[u8]| -> Vec<u8> {
        let mut out = Vec::new();
        for line in body.split_inclusive(|b| *b == b'\n') {
            if line.starts_with(b".") {
                out.push(b'.');
            }
            out.extend_from_slice(line);
        }
        if !out.ends_with(b"\r\n") {
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b".\r\n");
        out
    };
    while let Ok(Some(line)) = lines.next_line().await {
        let mut w = line.split_whitespace();
        let verb = w.next().unwrap_or_default().to_ascii_uppercase();
        let arg = w.next().unwrap_or_default().to_string();
        box_.lock().unwrap().pop_commands.push(if verb == "PASS" { "PASS".into() } else { line.clone() });
        if stops_at(&box_, &line) {
            return stops(lines.into_inner()).await;
        }
        let held: Vec<Held> = box_.lock().unwrap().inbox.clone();
        let nth = |n: &str| n.parse::<usize>().ok().filter(|n| *n >= 1 && *n <= held.len()).map(|n| (n as u32, held[n - 1].clone()));
        let out: Vec<u8> = match verb.as_str() {
            "STLS" => {
                let _ = write.write_all(b"+OK Begin TLS negotiation\r\n").await;
                return;
            }
            "USER" => {
                user = arg;
                b"+OK\r\n".to_vec()
            }
            "PASS" => {
                let b = box_.lock().unwrap();
                signed_in = user == b.user && arg == b.password;
                if signed_in { b"+OK signed in\r\n".to_vec() } else { b"-ERR [AUTH] invalid credentials\r\n".to_vec() }
            }
            "QUIT" if box_.lock().unwrap().lacks.iter().any(|l| l == "QUIT") => {
                let _ = write.write_all(b"-ERR some deleted messages not removed\r\n").await;
                return;
            }
            "QUIT" => {
                box_.lock().unwrap().inbox.retain(|h| !gone.contains(&h.uid));
                let _ = write.write_all(b"+OK bye\r\n").await;
                return;
            }
            _ if !signed_in => b"-ERR sign in first\r\n".to_vec(),
            "STAT" => format!("+OK {} {}\r\n", held.len(), held.iter().map(|h| h.raw.len()).sum::<usize>()).into_bytes(),
            "UIDL" => {
                let mut out = b"+OK\r\n".to_vec();
                for (i, h) in held.iter().enumerate().filter(|(_, h)| !gone.contains(&h.uid)) {
                    out.extend_from_slice(format!("{} uidl-{}\r\n", i + 1, h.uid).as_bytes());
                }
                out.extend_from_slice(b".\r\n");
                out
            }
            "LIST" => {
                let mut out = b"+OK\r\n".to_vec();
                for (i, h) in held.iter().enumerate().filter(|(_, h)| !gone.contains(&h.uid)) {
                    out.extend_from_slice(format!("{} {}\r\n", i + 1, h.raw.len()).as_bytes());
                }
                out.extend_from_slice(b".\r\n");
                out
            }
            "TOP" | "RETR" => match nth(&arg) {
                None => b"-ERR no such message\r\n".to_vec(),
                Some((_, h)) => {
                    let body = if verb == "TOP" {
                        let head = header_of(&h.raw);
                        let most: usize = w.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                        let mut some = head.to_vec();
                        for line in h.raw[head.len()..].split_inclusive(|b| *b == b'\n').take(most) {
                            some.extend_from_slice(line);
                        }
                        some
                    } else {
                        h.raw.clone()
                    };
                    let mut out = b"+OK\r\n".to_vec();
                    out.extend(multi(&body));
                    out
                }
            },
            "DELE" => match nth(&arg) {
                None => b"-ERR no such message\r\n".to_vec(),
                Some((_, h)) => {
                    gone.push(h.uid);
                    b"+OK marked\r\n".to_vec()
                }
            },
            _ => b"-ERR not done by the stand-in\r\n".to_vec(),
        };
        if write.write_all(&out).await.is_err() {
            return;
        }
    }
}

/// Starts a POP3 port on 127.0.0.1 over a stand-in's mailbox (`start`'s), for an account read by POP3.
pub async fn start_pop(box_: Shared) -> std::io::Result<u16> {
    let at = TcpListener::bind("127.0.0.1:0").await?;
    let port = at.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((s, _)) = at.accept().await {
            tokio::spawn(pop3(s, box_.clone()));
        }
    });
    Ok(port)
}

/// Starts the stand-in: an IMAP port and an SMTP port on 127.0.0.1, sharing one mailbox.
pub async fn start(user: &str, password: &str, inbox: Vec<Held>) -> std::io::Result<(u16, u16, Shared)> {
    let folder = |name: &str, role: &'static str| Folder { name: name.into(), role: Some(role), held: Vec::new() };
    let folders = vec![folder("Sent", "\\Sent"), folder("Drafts", "\\Drafts"), folder("Trash", "\\Trash"), folder("Archive", "\\Archive")];
    let next_uid = inbox.iter().map(|h| h.uid).max().unwrap_or(0) + 1000;
    let box_: Shared = Arc::new(Mutex::new(Mailbox { user: user.into(), password: password.into(), inbox, folders, next_uid, uid_validity: 7, ..Mailbox::default() }));
    let imap_at = TcpListener::bind("127.0.0.1:0").await?;
    let smtp_at = TcpListener::bind("127.0.0.1:0").await?;
    let (imap_port, smtp_port) = (imap_at.local_addr()?.port(), smtp_at.local_addr()?.port());
    let (a, b) = (box_.clone(), box_.clone());
    tokio::spawn(async move {
        while let Ok((s, _)) = imap_at.accept().await {
            tokio::spawn(imap(s, a.clone()));
        }
    });
    tokio::spawn(async move {
        while let Ok((s, _)) = smtp_at.accept().await {
            tokio::spawn(smtp(s, b.clone()));
        }
    });
    Ok((imap_port, smtp_port, box_))
}
