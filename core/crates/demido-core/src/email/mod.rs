//! Email: reading by IMAP and sending by SMTP, in the person's name (DECISIONS Y, research note 26).
//!
//! - **An account is the person's own**: an address, its servers, and its password (for Gmail an app password,
//!   Y1), kept in the vault as `email.<account>` like a key (U), never shown again and never seen by a model.
//! - **Reading only reads.** A mailbox is opened with `EXAMINE`, read-only, and a message fetched with
//!   `BODY.PEEK`, so nothing is marked as read, moved or deleted. What was fetched is kept in Demido's database
//!   (the caching rule, P): asking again fetches only what is not kept, and a message's text once.
//! - **The list is the server's** (Y3). Each time it is asked, the server says which its newest messages are, and those
//!   are the list, however others came to be kept (a search, an older list): never a hole in it that is not known.
//! - **What other people write is text from outside** (T10, T11, N4): cleaned, fenced and followed by the
//!   person's request when a model is given it. A mail's pictures are never loaded (X5c): it is given as text.
//! - **Sending cannot be undone**, so it asks the person at Cautious and Balanced, and the model at Smart (T6), as
//!   every reach out of Demido does; never "yes for the session". A schedule sends without asking (J2), and says
//!   what it sent, to whom.
//!
//! Only TLS: IMAP on its own port (993) or on 143 with STARTTLS, POP3 on 995 or on 110 with STLS, SMTP on 465, or 587
//! with STARTTLS. Certificates are checked against the system's own. A test's stand-in on this computer may be spoken
//! to in the clear (`stand_in`).

mod asked;
mod change;
mod charset;
mod folders;
mod keeper;
mod kept;
mod layout;
mod line;
mod list;
mod names;
mod out;
mod people;
mod pop;
mod read;
mod rules;
mod servers;
mod sieve;
mod write;

#[cfg(any(test, debug_assertions))]
pub mod stand_in;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

pub use change::Moved;
pub use layout::{Layout, frame};
pub use line::Stream;
pub use out::OutMail;
pub use people::Person;
pub use rules::Rule;
pub use servers::Servers;
pub use sieve::{Away, AwayNow};
pub use write::{each, not_an_address};

use crate::db::Db;
use crate::events::EventLog;
use crate::vault::Vault;
use crate::{Error, Result, now_ms};

/// How many of the newest messages in a mailbox are listed, and how many older ones are added when they are asked for.
pub const MOST_LISTED: usize = 50;
/// As far back as a list once went, up to this many, it is asked for whole again: read, deleted and moved elsewhere show
/// in all of it.
const LISTED_AGAIN: usize = 1000;
/// How many headers are asked for in one command.
const AT_ONCE: usize = 100;
/// How much of a message's text is kept and given.
const MOST_TEXT: usize = 200_000;

/// The mail not read yet in one account's inbox: how much there is, and the newest of what is listed.
pub struct Unseen {
    pub account: String,
    pub count: i64,
    /// `None`: what is not read is further back than the list goes.
    pub newest: Option<Newest>,
}

pub struct Newest {
    pub from: String,
    pub subject: String,
    pub at: i64,
    /// Where it is, to open that very message.
    pub folder: String,
    pub uid: u32,
}

/// The mailbox that is meant, and how it was numbered when the asker saw it, where they say: numbers of another numbering
/// name other messages (Y27).
#[derive(Clone, Copy, Debug)]
pub struct In<'a> {
    pub folder: &'a str,
    pub validity: Option<i64>,
}

impl<'a> In<'a> {
    /// Where a message is, as it was listed.
    pub fn of(m: &'a Summary) -> Self {
        Self { folder: &m.folder, validity: Some(m.validity) }
    }
}

impl<'a> From<&'a str> for In<'a> {
    fn from(folder: &'a str) -> Self {
        Self { folder, validity: None }
    }
}

impl<'a> From<&'a String> for In<'a> {
    fn from(folder: &'a String) -> Self {
        Self { folder, validity: None }
    }
}

impl<'a> From<(&'a str, Option<i64>)> for In<'a> {
    fn from((folder, validity): (&'a str, Option<i64>)) -> Self {
        Self { folder, validity }
    }
}

/// An email account, as the person and the window see it. Never its password.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailAccount)]
pub struct Account {
    pub id: String,
    pub address: String,
    /// The person's own name for it.
    pub label: String,
    /// `gmail` or `other`.
    pub preset: String,
    /// How its mail is read: `imap`, or `pop3` (Y16), for which `imap_host` and `imap_port` are the POP3 server's.
    #[serde(default = "imap")]
    pub incoming: String,
    /// Its server has Gmail's labels (`X-GM-EXT-1`): Gmail, by its preset or not.
    #[serde(default)]
    pub has_labels: bool,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub username: String,
    /// Where its password is kept, and its last four characters.
    pub password: Option<crate::vault::KeyFacts>,
    pub created_at: i64,
    /// The person's name, as those they write to see it. Empty: the address alone.
    #[serde(default)]
    pub name: String,
    /// What is put under a mail that is written from it.
    #[serde(default)]
    pub signature: String,
    /// The other addresses whose mail comes here, and which it may be sent from (Y36).
    #[serde(default)]
    pub also: Vec<String>,
    /// Whether models use it: `first` (when no account is named), `named` (only when it is named), or `never`.
    #[serde(default)]
    pub models: String,
    /// When it was last looked at and answered, and why it did not when it was last asked.
    #[serde(default)]
    pub checked_at: Option<i64>,
    #[serde(default)]
    pub problem: Option<String>,
}

impl Account {
    /// Every address that is the person's on it, their own first.
    pub fn own(&self) -> Vec<String> {
        std::iter::once(self.address.to_lowercase()).chain(self.also.iter().cloned()).collect()
    }

    /// Which of its other addresses a message was written to, so that the answer comes from there and does not give the
    /// main one away. `None`: the account's own.
    pub fn written_to(&self, m: &Opened) -> Option<String> {
        let to = [addresses(&m.summary.to), addresses(&m.summary.cc)].concat().into_iter().map(|a| a.to_lowercase()).collect::<Vec<_>>();
        if to.contains(&self.address.to_lowercase()) { None } else { self.also.iter().find(|a| to.contains(a)).cloned() }
    }
}

/// What the person changes about an account. Only what is given is changed.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = EmailAccountChange)]
#[serde(default)]
pub struct AccountChange {
    pub label: Option<String>,
    pub name: Option<String>,
    pub signature: Option<String>,
    /// The other addresses whose mail comes here.
    pub also: Option<Vec<String>>,
    /// `first`, `named` or `never`. Only one account is the first: another that was is `named` then.
    pub models: Option<String>,
    /// A new password, after it was changed at the mail service.
    pub password: Option<String>,
}

/// An account as the person gives it. For Gmail, the address and the app password are enough.
#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = NewEmailAccount)]
pub struct NewAccount {
    pub address: String,
    #[serde(default)]
    pub label: Option<String>,
    /// `gmail` or `other`.
    #[serde(default = "gmail")]
    pub preset: String,
    /// `imap` (the default) or `pop3`: the server mail is read from, named by `imap_host` and `imap_port`.
    #[serde(default)]
    pub incoming: Option<String>,
    #[serde(default)]
    pub imap_host: Option<String>,
    #[serde(default)]
    pub imap_port: Option<u16>,
    #[serde(default)]
    pub smtp_host: Option<String>,
    #[serde(default)]
    pub smtp_port: Option<u16>,
    /// The name to sign in with, when it is not the address.
    #[serde(default)]
    pub username: Option<String>,
    /// The person's name, as those they write to see it.
    #[serde(default)]
    pub name: Option<String>,
    /// The password, or for Gmail the app password. Kept in the vault, never given back.
    pub password: String,
}

fn gmail() -> String {
    "gmail".into()
}

fn imap() -> String {
    "imap".into()
}

/// One message in a list: who, what about, when. Its text only once it was opened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailSummary)]
pub struct Summary {
    pub account: String,
    pub folder: String,
    pub uid: u32,
    pub from: String,
    pub to: String,
    /// Who else it went to, openly (`Cc`).
    #[serde(default)]
    pub cc: String,
    pub subject: String,
    /// Milliseconds since 1970: when it was sent (`Date`), or when it arrived for a message that does not say.
    pub date: Option<i64>,
    pub seen: bool,
    pub size: u32,
    /// Starred (`\\Flagged`).
    #[serde(default)]
    pub flagged: bool,
    /// How its mailbox is numbered: its number means it only together with this.
    #[serde(default)]
    pub validity: i64,
    #[serde(default)]
    pub answered: bool,
    #[serde(default)]
    pub forwarded: bool,
    /// Files came with it.
    #[serde(default)]
    pub has_files: bool,
    /// The first words of its text. `null`: not known yet.
    #[serde(default)]
    pub preview: Option<String>,
    /// Put off until then: out of the list meanwhile.
    #[serde(default)]
    pub snoozed_until: Option<i64>,
    /// When it came back from that: it stands in the list at that time.
    #[serde(default)]
    pub back_at: Option<i64>,
    /// The first message of its conversation, by its `Message-ID`: those with the same belong together.
    #[serde(default)]
    pub thread: Option<String>,
}

/// What a search gave, and how far it looked.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailSearched)]
pub struct Searched {
    pub mail: Vec<Summary>,
    /// It looked at the mail back to this time, and no further. `null`: at all of it.
    pub back_to: Option<i64>,
    /// These are all there are.
    pub whole: bool,
}

/// A message opened: its summary, its text, the names of its files.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Opened {
    #[serde(flatten)]
    pub summary: Summary,
    pub text: String,
    pub files: Vec<String>,
    /// Its `Message-ID`, for a reply to stay in its thread (Y12).
    #[serde(default)]
    pub message_id: Option<String>,
    /// The messages it answers, from its `References`, oldest first.
    #[serde(default)]
    pub references: Vec<String>,
    /// Its Gmail labels, as Gmail names them (`\\Inbox`, `\\Important`, the person's own), for a Gmail account.
    #[serde(default)]
    pub labels: Vec<String>,
    /// Where its sender asks for answers to go (`Reply-To`), when it says: a mailing list, or a sender that reads
    /// nothing at its own address (Y17). Empty: to its sender.
    #[serde(default)]
    pub reply_to: String,
    /// It has a layout of its own (HTML), which is shown apart (`Mail::layout`).
    #[serde(default)]
    pub layout: bool,
    /// How to get off the list it came by, when it says (RFC 2369, 8058).
    #[serde(default)]
    pub unsubscribe: Option<Unsubscribe>,
}

/// How to get off a mailing list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailUnsubscribe)]
pub struct Unsubscribe {
    /// The page for it.
    pub page: Option<String>,
    /// The address to write to for it, as a `mailto:` link.
    pub mail: Option<String>,
    /// The page does it at once when it is asked as the list says, without being opened.
    pub at_once: bool,
}

/// A message to send, as the person or the model wrote it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailOutgoing)]
#[serde(default)]
pub struct Outgoing {
    /// The address it is sent from, where the account has more than one. `null`: the account's own.
    pub from: Option<String>,
    pub to: String,
    /// Who else it goes to, openly, and who besides without the others seeing (Y16). Separated by commas.
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// The message it answers, by its `Message-ID`: a reply stays in its thread (Y12).
    pub in_reply_to: Option<String>,
    /// The thread so far, by `Message-ID`, oldest first.
    pub references: Vec<String>,
    /// Files sent with it (Y13).
    pub files: Vec<OutFile>,
    /// The draft it was written as: forgotten once it is sent, on the server too.
    pub draft: Option<String>,
    /// The message it answers or passes on, to be marked so once this went.
    pub answers: Option<Answers>,
    /// A key of its own, made where it was written: the same key again is the same mail, sent once.
    pub key: Option<String>,
    /// When it is to go, in milliseconds since 1970. `null`: now.
    pub at: Option<i64>,
}

/// The message that a mail answers or passes on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailAnswers)]
pub struct Answers {
    pub account: String,
    pub folder: String,
    pub uid: u32,
    #[serde(default)]
    pub validity: Option<i64>,
    /// `reply` or `forward`.
    pub how: String,
}

impl Answers {
    /// `how`: `reply` or `forward`.
    pub fn to(m: &Opened, how: &str) -> Self {
        let s = &m.summary;
        Self { account: s.account.clone(), folder: s.folder.clone(), uid: s.uid, validity: Some(s.validity), how: how.into() }
    }
}

/// A file to send with a message: its name, its type, and its bytes in base64.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailFile)]
pub struct OutFile {
    pub name: String,
    #[serde(default)]
    pub content_type: Option<String>,
    pub base64: String,
}

/// A mailbox of an account, with what it is for where the server says (RFC 6154), and its counts.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailFolder)]
pub struct Folder {
    /// As people read it; with those it is in, set off by `delim`.
    pub name: String,
    /// `inbox`, `sent`, `drafts`, `trash`, `junk`, `archive`, `all` or `flagged`; `null` for the person's own.
    pub role: Option<String>,
    /// How many messages in it are not read, and how many there are, as the server counts them. `null`: it does not say.
    pub unseen: Option<i64>,
    pub total: Option<i64>,
    /// What sets a folder off from the one it is in.
    pub delim: Option<String>,
}

/// A message being written, kept by Demido until it is sent or thrown away (Y14).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Draft {
    #[serde(default)]
    pub id: String,
    /// The address it is to be sent from, where that is not the account's own.
    #[serde(default)]
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub cc: String,
    #[serde(default)]
    pub bcc: String,
    pub subject: String,
    pub text: String,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub references: Vec<String>,
    #[serde(default)]
    pub updated_at: i64,
    /// Kept in the server's Drafts folder too, where the person's other mail programs see it (Y16).
    #[serde(default)]
    pub on_server: bool,
    /// The message it answers or passes on.
    #[serde(default)]
    pub answers: Option<Answers>,
    /// The files with it, whole, when it is kept. `null`: those that are kept already stay. They are not in a list of
    /// drafts: `kept_files` says what there is.
    #[serde(default, skip_serializing)]
    pub files: Option<Vec<OutFile>>,
    #[serde(default)]
    pub kept_files: Vec<KeptFile>,
}

/// A file kept with a draft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailKeptFile)]
pub struct KeptFile {
    pub name: String,
    pub content_type: String,
    pub size: i64,
}

/// What became of messages deleted: moved to the trash (and can be had back from there), or gone for good.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailDeleted)]
pub struct Deleted {
    /// The trash they are in now; `null`: they were in the trash already, and are gone.
    pub moved_to: Option<String>,
    /// Enough to put them back.
    pub moved: Option<Moved>,
}

/// The most that may be sent with one message, in bytes: what Gmail takes.
pub const MOST_FILES: usize = 25 * 1024 * 1024;

/// A text as an IMAP string: quoted, its quotes and backslashes escaped. No line breaks: they end a command.
fn quoted(text: &str) -> Result<String> {
    if text.contains(['\r', '\n']) {
        return Err(Error::Invalid("A search is one line.".into()));
    }
    Ok(format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// A `Message-ID` as headers write it: in angle brackets.
fn bracketed(id: &str) -> String {
    let id = id.trim().trim_start_matches('<').trim_end_matches('>');
    format!("<{id}>")
}

/// How a server is spoken to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wire {
    Tls,
    /// SMTP on 587, IMAP on 143, POP3 on 110: in the clear until STARTTLS (POP3's STLS), which is required, and nothing
    /// else is said before it.
    StartTls,
    /// Only a stand-in on this computer, in a test or a development build's trial.
    #[cfg(any(test, debug_assertions))]
    Plain,
}

/// Held while a list is asked for.
type Turn = Arc<tokio::sync::Mutex<()>>;

pub struct Mail {
    db: Arc<Db>,
    vault: Arc<Vault>,
    events: Arc<EventLog>,
    /// The lists being asked for, by account and mailbox: one at a time each, so that an older answer never lands over a
    /// newer one.
    asking: std::sync::Mutex<std::collections::HashMap<(String, String), Turn>>,
    /// What was put into an inbox from here, by account, numbering and number, until its list is looked at: the person wants
    /// it there, and it is no new mail.
    put_there: std::sync::Mutex<std::collections::HashSet<(String, i64, u32)>>,
    /// Signed-in connections nobody uses just now, by account.
    lines: std::sync::Mutex<std::collections::HashMap<String, Vec<(Instant, line::Line)>>>,
    /// How long a server may say nothing.
    patience: Duration,
    settings: Option<Arc<crate::settings::Settings>>,
    /// Something is due earlier than it was: what waits for the time looks again (`keeper`).
    stirred: tokio::sync::Notify,
    /// A test's or a trial's stand-ins may be spoken to in the clear.
    #[cfg(any(test, debug_assertions))]
    plain: bool,
    /// Where a stand-in's filters are.
    #[cfg(any(test, debug_assertions))]
    pub(crate) sieve_port: std::sync::atomic::AtomicU16,
}

fn vault_name(account: &str) -> String {
    format!("email.{account}")
}

/// A list of UIDs as IMAP writes a set of them: `3,7,12`. Refused when empty.
fn uid_set(uids: &[u32]) -> Result<String> {
    if uids.is_empty() {
        return Err(Error::Invalid("No message was chosen.".into()));
    }
    Ok(uids.iter().map(u32::to_string).collect::<Vec<_>>().join(","))
}

/// An account Gmail keeps: labels, and a copy of what is sent kept by Gmail itself.
fn is_gmail(account: &Account) -> bool {
    account.has_labels || account.preset == "gmail" || account.imap_host.eq_ignore_ascii_case("imap.gmail.com") || account.smtp_host.eq_ignore_ascii_case("smtp.gmail.com")
}

/// A name as it stands beside an address in a line. It is its sender's own words, and may hold what parts people there: then
/// it is in quotes, and what could end those is left out, so that it names nobody else and hides no address.
fn called(name: &str) -> String {
    let name: String = name.chars().filter(|c| !matches!(c, '"' | '\\')).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.contains([',', ';', '<', '>']) { format!("\"{name}\"") } else { name }
}

/// Who a message is from or to, in a line: "Ada Lovelace <ada@example.org>".
fn people(addresses: Option<mail_parser::AddressList<'_>>) -> String {
    let Some(addresses) = addresses else { return String::new() };
    addresses
        .mailboxes()
        .map(|a| match (a.name().map(called).filter(|n| !n.is_empty()), a.address()) {
            (Some(name), Some(address)) => format!("{name} <{address}>"),
            (None, Some(address)) => address.to_string(),
            (Some(name), None) => name,
            (None, None) => String::new(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// When a message was sent, in milliseconds since 1970: its `Date`. One that gives none, or one days after it arrived,
/// which cannot be, is dated by its arrival: `arrived`, as an IMAP server keeps it, else as the last server it came through
/// wrote it (`Received`).
fn sent_at(m: &mail_parser::Message<'_>, arrived: Option<i64>) -> Option<i64> {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let ms = |d: mail_parser::DateTime| d.is_valid().then(|| d.to_timestamp() * 1000);
    let arrived = arrived.or_else(|| m.all_received().next().and_then(|r| r.date()).and_then(ms));
    match (m.date().and_then(ms), arrived) {
        (Some(sent), Some(arrived)) if sent > arrived + DAY => Some(arrived),
        (Some(sent), _) => Some(sent),
        (None, arrived) => arrived,
    }
}

/// What a header says of a message's thread and of where answers go: its `Message-ID`, its `References` (Y12), its
/// `Reply-To` (Y17), and how to get off its list, as JSON.
#[derive(Clone, Debug, Default)]
pub(crate) struct Heard {
    pub id: Option<String>,
    pub refs: Vec<String>,
    pub reply_to: String,
    pub unsubscribe: Option<String>,
}

/// How to get off the list a message came by (`List-Unsubscribe`, and `List-Unsubscribe-Post` for at once).
fn unsubscribe_in(m: &mail_parser::Message<'_>) -> Option<Unsubscribe> {
    let raw =
        |name: &str| m.root_part().headers().iter().find(|h| h.raw_name().trim().eq_ignore_ascii_case(name)).map(|h| String::from_utf8_lossy(h.raw_value()).split_whitespace().collect::<String>());
    let mut out = Unsubscribe::default();
    for one in raw("List-Unsubscribe")?.split(',') {
        let Some(address) = one.trim().strip_prefix('<').and_then(|o| o.strip_suffix('>')) else { continue };
        let low = address.to_ascii_lowercase();
        if low.starts_with("https://") || low.starts_with("http://") {
            out.page.get_or_insert(address.to_string());
        } else if low.starts_with("mailto:") {
            out.mail.get_or_insert(address.to_string());
        }
    }
    // Only over TLS (RFC 8058); a test's own server is on this computer.
    let safe = |p: &str| p.to_ascii_lowercase().starts_with("https://") || (cfg!(test) && p.starts_with("http://127.0.0.1:"));
    out.at_once = out.page.as_deref().is_some_and(safe) && raw("List-Unsubscribe-Post").is_some_and(|p| p.eq_ignore_ascii_case("List-Unsubscribe=One-Click"));
    (out.page.is_some() || out.mail.is_some()).then_some(out)
}

/// What a fetched header says, as a summary, with what it says of its thread. `arrived`: when the server took it, if it
/// says.
#[allow(clippy::too_many_arguments)]
fn summary_of(account: &str, folder: &str, validity: i64, uid: u32, flags: list::Flags, size: u32, arrived: Option<i64>, header: &[u8]) -> (Summary, Heard) {
    let header = charset::header(header, None, None);
    let parsed = mail_parser::MessageParser::default().parse_headers(&header);
    let mut s = Summary {
        account: account.into(),
        folder: folder.into(),
        uid,
        validity,
        size,
        date: arrived,
        seen: flags.seen,
        flagged: flags.flagged,
        answered: flags.answered,
        forwarded: flags.forwarded,
        ..Summary::default()
    };
    let mut heard = Heard::default();
    if let Some(m) = &parsed {
        (s.from, s.to, s.cc, s.date) = (people(m.from()), people(m.to()), people(m.cc()), sent_at(m, arrived));
        s.subject = m.subject().unwrap_or_default().to_string();
        heard.id = m.message_id().map(str::to_string);
        heard.refs = m.references().map(|r| r.iter().map(str::to_string).collect()).unwrap_or_default();
        // One that names no thread, only what it answers, is in the thread of that.
        if heard.refs.is_empty() {
            heard.refs = m.in_reply_to().map(|r| r.iter().map(str::to_string).collect()).unwrap_or_default();
        }
        heard.reply_to = people(m.reply_to());
        heard.unsubscribe = unsubscribe_in(m).and_then(|u| serde_json::to_string(&u).ok());
        s.thread = heard.refs.first().or(heard.id.as_ref()).cloned();
    }
    if s.subject.trim().is_empty() {
        s.subject = "(no subject)".into();
    }
    (s, heard)
}

/// What went wrong with an account, for the log: without its servers' names, which may be the person's own (F45).
fn for_the_log(account: &Account, e: &Error) -> String {
    [&account.imap_host, &account.smtp_host].into_iter().filter(|host| !host.is_empty()).fold(e.to_string(), |said, host| said.replace(host.as_str(), "its server"))
}

impl Mail {
    pub fn new(db: Arc<Db>, vault: Arc<Vault>, events: Arc<EventLog>) -> Self {
        Self {
            db,
            vault,
            events,
            asking: std::sync::Mutex::default(),
            put_there: std::sync::Mutex::default(),
            lines: std::sync::Mutex::default(),
            patience: line::TAKES_AT_MOST,
            settings: None,
            stirred: tokio::sync::Notify::new(),
            #[cfg(any(test, debug_assertions))]
            plain: std::env::var("DEMIDO_DEV_MAIL_PLAIN").is_ok_and(|v| v == "1"),
            #[cfg(any(test, debug_assertions))]
            sieve_port: std::env::var("DEMIDO_DEV_MAIL_SIEVE").ok().and_then(|p| p.parse().ok()).unwrap_or(0).into(),
        }
    }

    /// The same, speaking to stand-ins on this computer in the clear. For tests.
    #[cfg(test)]
    pub(crate) fn in_the_clear(mut self) -> Self {
        self.plain = true;
        self
    }

    /// The same, giving a server up sooner than one is outside a test.
    #[cfg(test)]
    pub(crate) fn waiting_at_most(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    pub fn with_settings(mut self, settings: Arc<crate::settings::Settings>) -> Self {
        self.settings = Some(settings);
        self
    }

    fn setting<T: serde::de::DeserializeOwned>(&self, id: &str, without: T) -> T {
        self.settings.as_ref().and_then(|s| s.value(id).ok()).unwrap_or(without)
    }

    /// How a server is spoken to: `kind` is `smtp`, `imap` or `pop3`.
    fn wire(&self, host: &str, port: u16, kind: &str) -> Result<Wire> {
        #[cfg(any(test, debug_assertions))]
        if self.plain && (host == "127.0.0.1" || host == "localhost") {
            return Ok(Wire::Plain);
        }
        let _ = host;
        Ok(match (kind, port) {
            ("smtp", 587) | ("imap", 143) | ("pop3", 110) => Wire::StartTls,
            ("smtp", 465) | ("imap", 993) | ("pop3", 995) => Wire::Tls,
            _ => {
                return Err(Error::Invalid(format!(
                    "Demido speaks to mail servers only over TLS: IMAP on 993 or 143, POP3 on 995 or 110, SMTP on 465 or 587 (on 143, 110 and 587 with STARTTLS). Port {port} is not one of them for {}.",
                    kind.to_uppercase()
                )));
            }
        })
    }

    fn row(&self, r: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
        let id: String = r.get(0)?;
        Ok(Account {
            password: self.vault.facts(&vault_name(&id)),
            id,
            address: r.get(1)?,
            label: r.get(2)?,
            preset: r.get(3)?,
            incoming: r.get(10)?,
            has_labels: r.get::<_, i64>(11)? == 1,
            imap_host: r.get(4)?,
            imap_port: r.get::<_, i64>(5)? as u16,
            smtp_host: r.get(6)?,
            smtp_port: r.get::<_, i64>(7)? as u16,
            username: r.get(8)?,
            created_at: r.get(9)?,
            name: r.get(12)?,
            signature: r.get(13)?,
            models: match r.get::<_, i64>(14)? {
                0 => "never",
                2 => "first",
                _ => "named",
            }
            .into(),
            checked_at: r.get(15)?,
            problem: r.get(16)?,
            also: r.get::<_, String>(17)?.split(',').filter(|a| !a.is_empty()).map(str::to_string).collect(),
        })
    }

    /// The accounts, the oldest first.
    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.db.with(|c| {
            c.prepare("SELECT id, address, label, preset, imap_host, imap_port, smtp_host, smtp_port, username, created_at, incoming, has_labels, name, signature, models, checked_at, problem, also FROM email_accounts ORDER BY created_at, rowid")?
                .query_map([], |r| self.row(r))?
                .collect()
        })
    }

    /// The accounts models may use (Y21): the one the person put first is the first, else the oldest. Those kept from
    /// models are not among them.
    pub fn accounts_for_models(&self) -> Result<Vec<Account>> {
        let mut out: Vec<Account> = self.accounts()?.into_iter().filter(|a| a.models != "never").collect();
        out.sort_by_key(|a| a.models != "first");
        Ok(out)
    }

    /// Changes what the person calls an account, how its mail is signed, whether models use it, or its password, which is
    /// tried before it is kept.
    pub async fn change_account(&self, id: &str, change: &AccountChange) -> Result<Account> {
        let mut account = self.account(id)?;
        let line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(200).collect::<String>();
        if let Some(label) = &change.label {
            account.label = Some(line(label)).filter(|l| !l.is_empty()).unwrap_or_else(|| account.address.clone());
        }
        if let Some(name) = &change.name {
            account.name = line(name);
        }
        if let Some(signature) = &change.signature {
            account.signature = signature.trim_end().chars().take(10_000).collect();
        }
        if let Some(also) = &change.also {
            let mut all: Vec<String> = Vec::new();
            for one in also.iter().map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()) {
                if one.contains(',') || one.parse::<lettre::Address>().is_err() {
                    return Err(Error::Invalid(format!("\"{one}\" is not an email address.")));
                }
                if one != account.address.to_lowercase() && !all.contains(&one) {
                    all.push(one);
                }
            }
            if all.len() > 50 {
                return Err(Error::Invalid("An account can have 50 other addresses at most.".into()));
            }
            account.also = all;
        }
        let models = match change.models.as_deref() {
            None => None,
            Some("never") => Some(0),
            Some("named") => Some(1),
            Some("first") => Some(2),
            Some(other) => return Err(Error::Invalid(format!("Models use an account first, when it is named, or never; not \"{other}\"."))),
        };
        if let Some(password) = change.password.as_deref() {
            let password = if account.preset == "gmail" { password.split_whitespace().collect::<String>() } else { password.to_string() };
            if password.is_empty() {
                return Err(Error::Invalid("Give the password (for Gmail, an app password).".into()));
            }
            self.try_password(&account, &password).await?;
            self.keep_password(id, password).await?;
            self.drop_lines(Some(id)).await;
            self.db.with(|c| c.execute("UPDATE email_accounts SET problem = NULL WHERE id = ?1", [id]))?;
        }
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            if models == Some(2) {
                tx.execute("UPDATE email_accounts SET models = 1 WHERE models = 2", [])?;
            }
            tx.execute(
                "UPDATE email_accounts SET label = ?2, name = ?3, signature = ?4, models = coalesce(?5, models), also = ?6 WHERE id = ?1",
                rusqlite::params![id, account.label, account.name, account.signature, models, account.also.join(",")],
            )?;
            tx.commit()
        })?;
        self.events.append("email.account.changed", Some(id), json!({ "label": account.label, "models": change.models, "password": change.password.is_some() }))?;
        self.account(id)
    }

    /// Signs in and out again: whether a password is right. Whether the server has Gmail's labels.
    async fn try_password(&self, account: &Account, password: &str) -> Result<bool> {
        if account.incoming == "pop3" {
            let _ = self.pop(account, password).await?.quit().await;
            return Ok(false);
        }
        let line = self.sign_in(account, password).await?;
        let labels = line.can("X-GM-EXT-1");
        line.bye().await;
        Ok(labels)
    }

    async fn keep_password(&self, id: &str, password: String) -> Result<()> {
        let (vault, name) = (self.vault.clone(), vault_name(id));
        tokio::task::spawn_blocking(move || vault.put(&name, &password)).await.map_err(|e| Error::Other(e.to_string()))?.map(|_| ())
    }

    pub fn account(&self, id: &str) -> Result<Account> {
        self.accounts()?.into_iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound(format!("There is no email account \"{id}\" in Demido.")))
    }

    /// Read beside the server's own work: the system's keyring may wait for the person to answer it.
    async fn password(&self, account: &Account) -> Result<String> {
        self.vault
            .read(&vault_name(&account.id))
            .await?
            .ok_or_else(|| Error::Invalid(format!("The password for {} is no longer there. Give it again in the settings of that account, in Email.", account.address)))
    }

    /// Adds an account, once it has signed in to its IMAP server with the password given.
    pub async fn add(&self, new: NewAccount) -> Result<Account> {
        let address = new.address.trim().to_string();
        if !address.contains('@') || address.len() > 254 {
            return Err(Error::Invalid("That is not an email address.".into()));
        }
        let gmail = new.preset == "gmail";
        let incoming = match new.incoming.as_deref().map(str::trim) {
            None | Some("" | "imap") => "imap",
            Some("pop3") if !gmail => "pop3",
            Some("pop3") => return Err(Error::Invalid("Gmail's preset reads by IMAP: for POP3, add it as another account.".into())),
            Some(other) => return Err(Error::Invalid(format!("Mail is read by IMAP or POP3, not \"{other}\"."))),
        };
        let (imap_host, imap_port, smtp_host, smtp_port) = if gmail {
            ("imap.gmail.com".to_string(), 993, "smtp.gmail.com".to_string(), 465)
        } else {
            let host = |h: Option<String>, what: &str| h.map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).ok_or_else(|| Error::Invalid(format!("Say the {what} server's name.")));
            let reads = if incoming == "pop3" { "POP3" } else { "IMAP" };
            (host(new.imap_host, reads)?, new.imap_port.unwrap_or(if incoming == "pop3" { 995 } else { 993 }), host(new.smtp_host, "SMTP")?, new.smtp_port.unwrap_or(465))
        };
        // Gmail's app password is shown with spaces; it is the letters that count.
        let password = if gmail { new.password.split_whitespace().collect::<String>() } else { new.password.clone() };
        if password.is_empty() {
            return Err(Error::Invalid("Give the password (for Gmail, an app password).".into()));
        }
        let username = new.username.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).unwrap_or_else(|| address.clone());
        self.wire(&imap_host, imap_port, incoming)?;
        self.wire(&smtp_host, smtp_port, "smtp")?;
        let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        let label = new.label.map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).unwrap_or_else(|| address.clone());
        let mut account = Account {
            id: id.clone(),
            address,
            label,
            preset: if gmail { "gmail".into() } else { "other".into() },
            incoming: incoming.into(),
            has_labels: false,
            imap_host,
            imap_port,
            smtp_host,
            smtp_port,
            username,
            password: None,
            created_at: now_ms(),
            name: new.name.map(|n| n.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default(),
            signature: String::new(),
            also: Vec::new(),
            models: "named".into(),
            checked_at: None,
            problem: None,
        };
        // Signed in first: an account that cannot sign in is not kept.
        let gmail_hint = |e: Error| match e {
            Error::Invalid(why) if gmail => Error::Invalid(format!(
                "{why} For Gmail, the password is an app password, made in your Google account with 2-Step Verification on; it does not work for work or school accounts, accounts with security keys only, or Advanced Protection."
            )),
            other => other,
        };
        account.has_labels = self.try_password(&account, &password).await.map_err(gmail_hint)?;
        self.keep_password(&id, password).await?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_accounts (id, address, label, preset, imap_host, imap_port, smtp_host, smtp_port, username, created_at, incoming, has_labels, name) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                rusqlite::params![
                    account.id,
                    account.address,
                    account.label,
                    account.preset,
                    account.imap_host,
                    account.imap_port as i64,
                    account.smtp_host,
                    account.smtp_port as i64,
                    account.username,
                    account.created_at,
                    account.incoming,
                    account.has_labels as i64,
                    account.name
                ],
            )
        })?;
        self.events.append("email.account.added", Some(&account.id), json!({ "address": account.address, "preset": account.preset }))?;
        self.account(&id)
    }

    /// Deletes an account, its password and what was kept of its mail. The mailbox itself is not touched.
    pub async fn remove(&self, id: &str) -> Result<Account> {
        let account = self.account(id)?;
        if let Err(e) = self.vault.forget(&vault_name(id)).await {
            tracing::warn!("the password of an email account that was removed is still in the vault: {e}");
        }
        self.drop_lines(Some(id)).await;
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            // The files of what was written from it: they are kept by the mail's own name, beside no account.
            for table in ["email_drafts", "email_outbox"] {
                tx.execute(&format!("DELETE FROM email_files WHERE owner IN (SELECT id FROM {table} WHERE account = ?1)"), [id])?;
            }
            tx.execute("DELETE FROM email_accounts WHERE id = ?1", [id])?;
            tx.commit()
        })?;
        self.events.append("email.account.removed", Some(id), json!({ "address": account.address }))?;
        Ok(account)
    }
}

/// What a list shows of a message kept, in the order `summary_row` reads it.
const COLUMNS: &str =
    "account, folder, uid, from_who, to_who, subject, date, seen, size, flagged, cc_who, uid_validity, answered, forwarded, coalesce(has_files, 0), preview, snoozed_until, back_at, thread";
const COLUMN_COUNT: usize = 19;

/// A message kept, as the list shows it.
fn summary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        account: r.get(0)?,
        folder: r.get(1)?,
        uid: r.get::<_, i64>(2)? as u32,
        from: r.get(3)?,
        to: r.get(4)?,
        subject: r.get(5)?,
        date: r.get(6)?,
        seen: r.get(7)?,
        size: r.get::<_, i64>(8)? as u32,
        flagged: r.get(9)?,
        cc: r.get(10)?,
        validity: r.get(11)?,
        answered: r.get(12)?,
        forwarded: r.get(13)?,
        has_files: r.get(14)?,
        preview: r.get(15)?,
        snoozed_until: r.get(16)?,
        back_at: r.get(17)?,
        thread: r.get(18)?,
    })
}

/// A mailbox as a model is given it: numbered, the newest first. The inbox, or another by its name (Y17).
pub fn listed(account: &Account, folder: &str, list: &[Summary]) -> String {
    let which = if folder.eq_ignore_ascii_case("INBOX") { "the inbox".to_string() } else { format!("the folder \"{folder}\"") };
    if list.is_empty() {
        return format!("{} of {} is empty.", capitalised(&which), account.address);
    }
    let mut out = format!("The newest messages in {which} of {}, the newest first (read_mail with a number):\n", account.address);
    for (n, s) in list.iter().enumerate() {
        let when = s.date.and_then(|d| jiff::Timestamp::from_millisecond(d).ok()).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %b %H:%M").to_string()).unwrap_or_default();
        out.push_str(&format!("{}. {} — {} ({when}){}\n", n + 1, s.from, s.subject, if s.seen { "" } else { ", unread" }));
    }
    out.trim_end().to_string()
}

/// What a search of the mail found, as a model is given it: numbered as `listed` numbers, the newest first (Y16).
pub fn found(account: &Account, words: &str, list: &[Summary]) -> String {
    if list.is_empty() {
        return format!("Nothing in the mail of {} holds \"{words}\".", account.address);
    }
    let mut out = format!("The messages in the mail of {} that hold \"{words}\", the newest first (read_mail with a number):\n", account.address);
    for (n, s) in list.iter().enumerate() {
        let when = s.date.and_then(|d| jiff::Timestamp::from_millisecond(d).ok()).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %b %Y").to_string()).unwrap_or_default();
        out.push_str(&format!("{}. {} — {} ({when}, {}){}\n", n + 1, s.from, s.subject, s.folder, if s.seen { "" } else { ", unread" }));
    }
    out.trim_end().to_string()
}

/// A message as a model is given it: who, what about, and its text. Said to be someone else's words.
pub fn told(m: &Opened) -> String {
    let mut out = format!("A message to the person, written by someone else:\nFrom: {}\nTo: {}\n", m.summary.from, m.summary.to);
    if !m.summary.cc.is_empty() {
        out.push_str(&format!("Cc: {}\n", m.summary.cc));
    }
    out.push_str(&format!("Subject: {}\n", m.summary.subject));
    if !m.files.is_empty() {
        out.push_str(&format!("Files with it (not opened): {}\n", m.files.join(", ")));
    }
    out.push('\n');
    out.push_str(if m.text.trim().is_empty() { "(The message has no text.)" } else { &m.text });
    out
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The type a file of this name is sent as, by its ending: what mail programs show it as.
pub fn type_by_name(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("txt" | "md" | "log") => "text/plain",
        Some("csv") => "text/csv",
        Some("html" | "htm") => "text/html",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("zip") => "application/zip",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("mp4") => "video/mp4",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        Some("odt") => "application/vnd.oasis.opendocument.text",
        Some("ods") => "application/vnd.oasis.opendocument.spreadsheet",
        _ => "application/octet-stream",
    }
}

/// The addresses in a list of people as Demido keeps it ("Ada <ada@x.org>, bob@y.org"), without their names. A name
/// with a comma in it ("Lovelace, Ada <ada@x.org>") is not taken for an address, and one in quotes for nothing at all.
pub fn addresses(people: &str) -> Vec<String> {
    each(people)
        .iter()
        .filter_map(|p| {
            let address = match (p.rfind('<'), p.rfind('>')) {
                (Some(open), Some(close)) if open < close => &p[open + 1..close],
                _ => p,
            };
            let address = address.trim();
            (address.contains('@') && !address.contains(char::is_whitespace)).then(|| address.to_string())
        })
        .collect()
}

/// Whom an answer to a message goes to, as mail programs do (Y17): where it asks answers to go (`Reply-To`), else its
/// sender; to everyone, the others it went to besides, in Cc. Never the person's own address, nor anyone twice.
pub fn answer_to(m: &Opened, mine: &[String], everyone: bool) -> (Vec<String>, Vec<String>) {
    let mut seen: Vec<String> = mine.to_vec();
    let mut unique = |people: Vec<String>| -> Vec<String> {
        people
            .into_iter()
            .filter(|a| {
                let low = a.to_lowercase();
                if seen.contains(&low) {
                    false
                } else {
                    seen.push(low);
                    true
                }
            })
            .collect()
    };
    let first = if m.reply_to.trim().is_empty() { &m.summary.from } else { &m.reply_to };
    let mut to = unique(addresses(first));
    // A message the person sent themself: an answer goes to those it went to.
    if to.is_empty() {
        to = unique(addresses(&m.summary.to));
    }
    let cc = if everyone { unique([addresses(&m.summary.from), addresses(&m.summary.to), addresses(&m.summary.cc)].concat()) } else { Vec::new() };
    (to, cc)
}

/// A subject as an answer has it: "Re: " before it, once.
pub fn re(subject: &str) -> String {
    let s = subject.trim();
    if s.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("re:")) { s.to_string() } else { format!("Re: {s}") }
}

/// A subject to show: an answer to a message that had none is not a bare "Re:".
pub fn titled(subject: &str) -> String {
    let s = subject.trim();
    match s.strip_suffix(':') {
        _ if s.is_empty() => "(no subject)".into(),
        Some(mark) if mark.len() <= 4 && mark.chars().all(char::is_alphabetic) => format!("{s} (no subject)"),
        _ => s.into(),
    }
}

/// The message answered, quoted under the answer, as mail programs quote it.
pub fn quoted_under(m: &Opened) -> String {
    let when = m.summary.date.and_then(|d| jiff::Timestamp::from_millisecond(d).ok()).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %b %Y at %H:%M").to_string());
    let lines: Vec<String> = m.text.lines().map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") }).collect();
    format!("On {}, {} wrote:\n{}", when.as_deref().unwrap_or("an earlier day"), m.summary.from, lines.join("\n"))
}

/// The thread an answer to a message joins (Y12): `In-Reply-To` it, and `References` with the thread so far.
pub fn thread(m: &Opened) -> (Option<String>, Vec<String>) {
    let mut refs: Vec<String> = m.references.iter().filter(|r| Some(*r) != m.message_id.as_ref()).cloned().collect();
    if let Some(id) = &m.message_id {
        refs.push(id.clone());
    }
    (m.message_id.clone(), refs)
}

#[cfg(test)]
mod tests;
