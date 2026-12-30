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

mod charset;
mod kept;
mod pop;

#[cfg(any(test, debug_assertions))]
pub mod stand_in;

use std::sync::Arc;
use std::time::Duration;

use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::rustls;
use utoipa::ToSchema;

use crate::db::Db;
use crate::events::EventLog;
use crate::sessions::find::Query;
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
const TAKES_AT_MOST: Duration = Duration::from_secs(30);

/// The mail not read yet in one account's inbox: the newest one's sender and subject, and how many there are.
pub struct Unseen {
    pub account: String,
    /// Where the newest one is, to open that very message.
    pub folder: String,
    pub uid: u32,
    pub from: String,
    pub subject: String,
    pub at: i64,
    pub count: i64,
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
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
}

/// A message opened: its summary, its text, the names of its files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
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
}

/// A message to send, as the person or the model wrote it.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = EmailOutgoing)]
pub struct Outgoing {
    pub to: String,
    /// Who else it goes to, openly, and who besides without the others seeing (Y16). Separated by commas.
    #[serde(default)]
    pub cc: String,
    #[serde(default)]
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// The message it answers, by its `Message-ID`: a reply stays in its thread (Y12).
    #[serde(default)]
    pub in_reply_to: Option<String>,
    /// The thread so far, by `Message-ID`, oldest first.
    #[serde(default)]
    pub references: Vec<String>,
    /// Files sent with it (Y13).
    #[serde(default)]
    pub files: Vec<OutFile>,
    /// The draft it was written as: forgotten once it is sent, on the server too.
    #[serde(default)]
    pub draft: Option<String>,
}

/// A file to send with a message: its name, its type, and its bytes in base64.
#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = EmailFile)]
pub struct OutFile {
    pub name: String,
    #[serde(default)]
    pub content_type: Option<String>,
    pub base64: String,
}

/// A mailbox of an account, with what it is for where the server says (RFC 6154).
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Folder {
    pub name: String,
    /// `inbox`, `sent`, `drafts`, `trash`, `junk`, `archive`, `all` or `flagged`; `null` for the person's own.
    pub role: Option<String>,
}

/// A message being written, kept by Demido until it is sent or thrown away (Y14).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Draft {
    #[serde(default)]
    pub id: String,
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
}

/// What became of a message deleted: moved to the trash (and can be had back from there), or gone for good.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailDeleted)]
pub struct Deleted {
    /// The trash it is in now; `null`: it was in the trash already, and is gone.
    pub moved_to: Option<String>,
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
    /// A test's or a trial's stand-ins may be spoken to in the clear.
    #[cfg(any(test, debug_assertions))]
    plain: bool,
}

fn vault_name(account: &str) -> String {
    format!("email.{account}")
}

/// What went wrong with an account, for the log: without its servers' names, which may be the person's own (F45).
fn for_the_log(account: &Account, e: &Error) -> String {
    [&account.imap_host, &account.smtp_host].into_iter().filter(|host| !host.is_empty()).fold(e.to_string(), |said, host| said.replace(host.as_str(), "its server"))
}

/// The TLS settings for every mail server: the system's own certificates, Rust's own crypto.
fn tls() -> Result<Arc<rustls::ClientConfig>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|e| Error::Other(format!("TLS could not be set up ({e})")))?
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// A connection to a mail server, within the time a server is given.
async fn connect(host: &str, port: u16) -> Result<tokio::net::TcpStream> {
    tokio::time::timeout(TAKES_AT_MOST, tokio::net::TcpStream::connect((host, port)))
        .await
        .map_err(|_| Error::Net(format!("{host} did not answer in time.")))?
        .map_err(|e| Error::Net(format!("{host}:{port} could not be reached ({e}).")))
}

/// TLS over a connection, the server's certificate checked against the system's own.
async fn upgrade(tcp: tokio::net::TcpStream, host: &str) -> Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| Error::Invalid(format!("\"{host}\" is not a server's name.")))?;
    tokio_rustls::TlsConnector::from(tls()?).connect(name, tcp).await.map_err(|e| Error::Net(format!("{host} could not be reached over TLS ({e}).")))
}

/// The exchange before TLS on a port that starts in the clear (IMAP's STARTTLS on 143, POP3's STLS on 110): the
/// server's greeting, the command, and the server's yes, and nothing else. The password is never said before it.
async fn start_tls(tcp: tokio::net::TcpStream, host: &str, command: &str, yes: &str, refused: &str) -> Result<tokio::net::TcpStream> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let mut reader = tokio::io::BufReader::new(tcp);
    let mut line = String::new();
    let said = |e: std::io::Error| Error::Net(format!("{host} stopped answering ({e})."));
    let read = async |reader: &mut tokio::io::BufReader<tokio::net::TcpStream>, line: &mut String| -> Result<usize> {
        line.clear();
        tokio::time::timeout(TAKES_AT_MOST, reader.read_line(line)).await.map_err(|_| Error::Net(format!("{host} said nothing.")))?.map_err(said)
    };
    if read(&mut reader, &mut line).await? == 0 || !(line.starts_with("* OK") || line.starts_with("+OK")) {
        return Err(Error::Net(format!("{host} did not greet as a mail server does.")));
    }
    reader.get_mut().write_all(format!("{command}\r\n").as_bytes()).await.map_err(said)?;
    loop {
        if read(&mut reader, &mut line).await? == 0 {
            return Err(Error::Net(format!("{host} closed the connection at STARTTLS.")));
        }
        if line.starts_with(yes) {
            return Ok(reader.into_inner());
        }
        if line.starts_with(refused) || line.starts_with("-ERR") {
            return Err(Error::Invalid(format!("{host} does not offer STARTTLS here ({}), and Demido never signs in without TLS.", line.trim())));
        }
    }
}

/// Whether the server says a message was read, and whether it is starred.
fn flags_in(f: &async_imap::types::Fetch) -> (bool, bool) {
    use async_imap::types::Flag;
    (f.flags().any(|fl| matches!(fl, Flag::Seen)), f.flags().any(|fl| matches!(fl, Flag::Flagged)))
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

/// Who a message is from or to, in a line: "Ada Lovelace <ada@example.org>".
fn people(addresses: Option<mail_parser::AddressList<'_>>) -> String {
    let Some(addresses) = addresses else { return String::new() };
    addresses
        .mailboxes()
        .map(|a| match (a.name(), a.address()) {
            (Some(name), Some(address)) => format!("{name} <{address}>"),
            (None, Some(address)) => address.to_string(),
            (Some(name), None) => name.to_string(),
            (None, None) => String::new(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// A message's readable text: its plain part, or its HTML part read as a page is read; its files' names; and where
/// answers go (`Reply-To`), for a message kept before Demido kept that (Y17).
fn text_of(raw: &[u8]) -> (String, Vec<String>, String) {
    let Some(message) = mail_parser::MessageParser::default().parse(raw) else { return ("(The message could not be read.)".into(), Vec::new(), String::new()) };
    let country = charset::country(message.root_part().raw_headers());
    let html = |p: &mail_parser::MessagePart<'_>| matches!(p.kind(), mail_parser::PartKind::Html);
    let said = |p: mail_parser::MessagePart<'_>| -> Option<(String, bool)> {
        let text = p.is_text().then(|| charset::read(p.content_type().and_then(|t| t.attribute("charset")), html(&p), country.as_deref(), &p.decoded()))?;
        Some((text, html(&p)))
    };
    let plain = message.text_body().next().and_then(said).map(|(t, html)| if html { mail_parser::html_to_text(&t) } else { t });
    let text = match plain {
        Some(text) if !text.trim().is_empty() => text,
        _ => match message.html_body().next().and_then(said) {
            Some((t, true)) => crate::web::page::readable(&t, "").text,
            Some((t, false)) => t,
            None => String::new(),
        },
    };
    let mut text = text.replace('\r', "");
    if let Some((at, _)) = text.char_indices().nth(MOST_TEXT) {
        text.truncate(at);
    }
    let files = message.attachments().filter_map(|a| name_of(&message, &a)).collect();
    let header = charset::header(message.root_part().raw_headers(), None, None);
    let reply_to = mail_parser::MessageParser::default().parse_headers(&header).map(|m| people(m.reply_to())).unwrap_or_default();
    (text, files, reply_to)
}

/// The name a message gives one of its files, in whatever charset it is written: when it does not say which, most often
/// the one its text is in.
fn name_of(message: &mail_parser::Message<'_>, file: &mail_parser::MessagePart<'_>) -> Option<String> {
    let text = message.text_body().next().or_else(|| message.html_body().next());
    let label = text.and_then(|p| p.content_type()).and_then(|t| t.attribute("charset").map(str::to_string));
    let country = charset::country(message.root_part().raw_headers());
    match charset::header(file.raw_headers(), label.as_deref(), country.as_deref()) {
        std::borrow::Cow::Borrowed(_) => file.attachment_name().map(str::to_string),
        std::borrow::Cow::Owned(header) => mail_parser::MessageParser::default().parse_headers(&header)?.attachment_name().map(str::to_string),
    }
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
/// `Reply-To` (Y17).
#[derive(Clone, Debug, Default)]
pub(crate) struct Heard {
    pub id: Option<String>,
    pub refs: Vec<String>,
    pub reply_to: String,
}

/// What a fetched header says, as a summary, with what it says of its thread. `arrived`: when the server took it, if it
/// says.
#[allow(clippy::too_many_arguments)]
fn summary_of(account: &str, folder: &str, uid: u32, seen: bool, flagged: bool, size: u32, arrived: Option<i64>, header: &[u8]) -> (Summary, Heard) {
    let header = charset::header(header, None, None);
    let parsed = mail_parser::MessageParser::default().parse_headers(&header);
    let (from, to, cc, subject, date, heard) = match &parsed {
        Some(m) => (
            people(m.from()),
            people(m.to()),
            people(m.cc()),
            m.subject().unwrap_or_default().to_string(),
            sent_at(m, arrived),
            Heard { id: m.message_id().map(str::to_string), refs: m.references().map(|r| r.iter().map(str::to_string).collect()).unwrap_or_default(), reply_to: people(m.reply_to()) },
        ),
        None => (String::new(), String::new(), String::new(), String::new(), arrived, Heard::default()),
    };
    let subject = if subject.trim().is_empty() { "(no subject)".into() } else { subject };
    let summary = Summary { account: account.into(), folder: folder.into(), uid, from, to, cc, subject, date, seen, size, flagged };
    (summary, heard)
}

/// What the server says a mailbox is for (RFC 6154), in Demido's words.
fn role_of(name: &async_imap::types::Name) -> Option<String> {
    use async_imap::imap_proto::NameAttribute as A;
    if name.name().eq_ignore_ascii_case("INBOX") {
        return Some("inbox".into());
    }
    name.attributes()
        .iter()
        .find_map(|a| match a {
            A::Sent => Some("sent"),
            A::Drafts => Some("drafts"),
            A::Trash => Some("trash"),
            A::Junk => Some("junk"),
            A::Archive => Some("archive"),
            A::All => Some("all"),
            A::Flagged => Some("flagged"),
            _ => None,
        })
        .map(str::to_string)
}

impl Mail {
    pub fn new(db: Arc<Db>, vault: Arc<Vault>, events: Arc<EventLog>) -> Self {
        Self {
            db,
            vault,
            events,
            asking: std::sync::Mutex::default(),
            #[cfg(any(test, debug_assertions))]
            plain: std::env::var("DEMIDO_DEV_MAIL_PLAIN").is_ok_and(|v| v == "1"),
        }
    }

    /// The same, speaking to stand-ins on this computer in the clear. For tests.
    #[cfg(test)]
    pub(crate) fn in_the_clear(mut self) -> Self {
        self.plain = true;
        self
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
        })
    }

    /// The mail not read yet in each account's inbox, of its list as it is kept: how many, and the newest of them.
    pub fn unseen(&self) -> Result<Vec<Unseen>> {
        self.db.with(|c| {
            c.prepare(
                "SELECT account, from_who, subject, max(coalesce(date, kept_at)), count(*), folder, uid FROM email_messages
                 WHERE seen = 0 AND place IS NOT NULL AND upper(folder) = 'INBOX' GROUP BY account",
            )?
            .query_map([], |r| Ok(Unseen { account: r.get(0)?, from: r.get(1)?, subject: r.get(2)?, at: r.get(3)?, count: r.get(4)?, folder: r.get(5)?, uid: r.get(6)? }))?
            .collect()
        })
    }

    /// The accounts, the oldest first: the first is the one models use.
    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.db.with(|c| {
            c.prepare("SELECT id, address, label, preset, imap_host, imap_port, smtp_host, smtp_port, username, created_at, incoming, has_labels FROM email_accounts ORDER BY created_at, rowid")?
                .query_map([], |r| self.row(r))?
                .collect()
        })
    }

    pub fn account(&self, id: &str) -> Result<Account> {
        self.accounts()?.into_iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound(format!("There is no email account \"{id}\" in Demido.")))
    }

    /// Read beside the server's own work: the system's keyring may wait for the person to answer it.
    async fn password(&self, account: &Account) -> Result<String> {
        self.vault.read(&vault_name(&account.id)).await?.ok_or_else(|| Error::Invalid(format!("The account {} has no password any more. Add it again on the Email screen.", account.address)))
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
        };
        // Signed in first: an account that cannot sign in is not kept.
        let gmail_hint = |e: Error| match e {
            Error::Invalid(why) if gmail => Error::Invalid(format!(
                "{why} For Gmail, the password is an app password, made in your Google account with 2-Step Verification on; it does not work for work or school accounts, accounts with security keys only, or Advanced Protection."
            )),
            other => other,
        };
        if incoming == "pop3" {
            self.pop(&account, &password).await?.quit().await;
        } else {
            let mut session = self.open(&account, &password).await.map_err(gmail_hint)?;
            account.has_labels = session.capabilities().await.is_ok_and(|c| c.has_str("X-GM-EXT-1"));
            let _ = session.logout().await;
        }
        let vault = self.vault.clone();
        let (name, value) = (vault_name(&id), password);
        tokio::task::spawn_blocking(move || vault.put(&name, &value)).await.map_err(|e| Error::Other(e.to_string()))??;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_accounts (id, address, label, preset, imap_host, imap_port, smtp_host, smtp_port, username, created_at, incoming, has_labels) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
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
                    account.has_labels as i64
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
        self.db.with(|c| c.execute("DELETE FROM email_accounts WHERE id = ?1", [id]))?;
        self.events.append("email.account.removed", Some(id), json!({ "address": account.address }))?;
        Ok(account)
    }

    /// Signs in to an account's IMAP server.
    async fn open(&self, account: &Account, password: &str) -> Result<async_imap::Session<Box<dyn Stream>>> {
        if account.incoming == "pop3" {
            return Err(Error::Invalid(format!("{} is read by POP3, which keeps no folders, flags or labels on the server.", account.address)));
        }
        let wire = self.wire(&account.imap_host, account.imap_port, "imap")?;
        let tcp = connect(&account.imap_host, account.imap_port).await?;
        let stream: Box<dyn Stream> = match wire {
            #[cfg(any(test, debug_assertions))]
            Wire::Plain => Box::new(tcp),
            Wire::Tls => Box::new(upgrade(tcp, &account.imap_host).await?),
            // On 143: the greeting, then STARTTLS, in the clear; nothing else is said before TLS. No new greeting after.
            Wire::StartTls => Box::new(upgrade(start_tls(tcp, &account.imap_host, "a0 STARTTLS", "a0 OK", "a0 ").await?, &account.imap_host).await?),
        };
        let mut client = async_imap::Client::new(stream);
        // The server's greeting comes first, but not again after STARTTLS.
        if wire != Wire::StartTls {
            let _ = tokio::time::timeout(TAKES_AT_MOST, client.read_response()).await.map_err(|_| Error::Net(format!("{} said nothing.", account.imap_host)))?;
        }
        match tokio::time::timeout(TAKES_AT_MOST, client.login(&account.username, password)).await {
            Err(_) => Err(Error::Net(format!("{} did not answer in time.", account.imap_host))),
            Ok(Err((e, _))) => Err(Error::Invalid(format!("{} refused the sign-in ({}).", account.imap_host, e.to_string().chars().take(160).collect::<String>()))),
            Ok(Ok(session)) => Ok(session),
        }
    }

    /// The newest messages of a mailbox as it was last listed, the newest first. Nothing is asked of the server.
    pub fn kept(&self, account: &str, folder: &str) -> Result<Vec<Summary>> {
        self.kept_back(account, folder, MOST_LISTED)
    }

    /// The same, `many` of them. What a search found is not among them until the list reaches it: between it and the
    /// newest are messages Demido has not seen.
    pub fn kept_back(&self, account: &str, folder: &str, many: usize) -> Result<Vec<Summary>> {
        let kept: Vec<Summary> = self.db.with(|c| {
            c.prepare(
                "SELECT account, folder, uid, from_who, to_who, subject, date, seen, size, flagged, cc_who FROM email_messages WHERE account = ?1 AND folder = ?2 AND place IS NOT NULL ORDER BY place DESC LIMIT ?3",
            )?
            .query_map(rusqlite::params![account, folder, many as i64], summary_row)?
            .collect()
        })?;
        // By their dates; one with none at all stands by the one that arrived before it.
        let mut before = i64::MIN;
        let mut dated: Vec<(i64, Summary)> = kept
            .into_iter()
            .rev()
            .map(|s| {
                before = s.date.unwrap_or(before);
                (before, s)
            })
            .collect();
        dated.reverse();
        dated.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        Ok(dated.into_iter().map(|(_, s)| s).collect())
    }

    /// Keeps what a fetch said of a message. `flags`: the server keeps whether it was read and starred (IMAP does, POP3
    /// does not). Its text, its files and its place in the list stay as they are.
    fn keep(&self, s: &Summary, validity: i64, heard: &Heard, flags: bool) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_messages (account, folder, uid_validity, uid, from_who, to_who, subject, date, seen, size, kept_at, flagged, message_id, refs, cc_who, reply_to)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT (account, folder, uid_validity, uid) DO UPDATE SET from_who = excluded.from_who, to_who = excluded.to_who, cc_who = excluded.cc_who, subject = excluded.subject,
                    date = excluded.date, message_id = excluded.message_id, refs = excluded.refs, reply_to = excluded.reply_to, head_again = 0,
                    seen = CASE WHEN ?17 THEN excluded.seen ELSE seen END, flagged = CASE WHEN ?17 THEN excluded.flagged ELSE flagged END",
                rusqlite::params![
                    s.account,
                    s.folder,
                    validity,
                    s.uid as i64,
                    s.from,
                    s.to,
                    s.subject,
                    s.date,
                    s.seen as i64,
                    s.size as i64,
                    now_ms(),
                    s.flagged as i64,
                    heard.id,
                    serde_json::to_string(&heard.refs).unwrap_or_default(),
                    s.cc,
                    heard.reply_to,
                    flags
                ],
            )
        })?;
        Ok(())
    }

    /// Fetches the headers and flags of some messages of the open mailbox, by UID, and keeps them.
    async fn fetch_kept(&self, session: &mut async_imap::Session<Box<dyn Stream>>, account: &str, folder: &str, validity: i64, uids: &[u32]) -> Result<Vec<Summary>> {
        let mut out = Vec::new();
        for some in uids.chunks(AT_ONCE) {
            let fetched: Vec<async_imap::types::Fetch> = session
                .uid_fetch(uid_set(some)?, "(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER])")
                .await
                .map_err(|e| Error::Net(e.to_string()))?
                .try_collect()
                .await
                .map_err(|e| Error::Net(e.to_string()))?;
            for f in fetched {
                // A server may also say, unasked, that a message's flags changed: that has no header with it.
                let Some(uid) = f.uid.filter(|u| some.contains(u) && (f.header().is_some() || f.size.is_some())) else { continue };
                let (seen, flagged) = flags_in(&f);
                let (summary, heard) = summary_of(account, folder, uid, seen, flagged, f.size.unwrap_or(0), f.internal_date().map(|d| d.timestamp_millis()), f.header().unwrap_or_default());
                self.keep(&summary, validity, &heard, true)?;
                out.push(summary);
            }
        }
        out.sort_by_key(|s| std::cmp::Reverse((s.date.unwrap_or(0), s.uid)));
        Ok(out)
    }

    /// Forgets what was kept of a mailbox under another numbering than the server's now (`UIDVALIDITY`): its numbers name
    /// other messages. How many that were.
    fn forget_other_numbering(&self, account: &str, folder: &str, validity: i64) -> Result<usize> {
        self.db.with(|c| c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid_validity != ?3", rusqlite::params![account, folder, validity]))
    }

    /// Refuses to go by numbers that are not kept under the mailbox's numbering now. A server that numbered it again gives
    /// them to other messages, and one of those would be opened, marked, moved or deleted.
    fn numbered_as_listed(&self, account: &str, folder: &str, mailbox: &async_imap::types::Mailbox, uids: &[u32]) -> Result<()> {
        let validity = mailbox.uid_validity.unwrap_or(0) as i64;
        let all_kept = self.db.with(|c| {
            let mut kept = c.prepare("SELECT 1 FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND uid_validity = ?4")?;
            for uid in uids {
                if !kept.exists(rusqlite::params![account, folder, *uid as i64, validity])? {
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
        if all_kept {
            return Ok(());
        }
        Err(Error::Invalid(format!("\"{folder}\" has changed on the mail server since it was listed. List it again first.")))
    }

    /// One list at a time is asked for of each mailbox.
    fn one_list_at_a_time(&self, account: &str, folder: &str) -> Turn {
        self.asking.lock().unwrap_or_else(|e| e.into_inner()).entry((account.into(), folder.into())).or_default().clone()
    }

    /// How many messages a mailbox's list has now, and which of the messages kept of it need not be asked for again.
    fn known(&self, account: &str, folder: &str) -> Result<(usize, std::collections::HashSet<u32>)> {
        self.db.with(|c| {
            let listed: i64 = c.query_row("SELECT count(*) FROM email_messages WHERE account = ?1 AND folder = ?2 AND place IS NOT NULL", [account, folder], |r| r.get(0))?;
            let known = c
                .prepare("SELECT uid FROM email_messages WHERE account = ?1 AND folder = ?2 AND head_again = 0")?
                .query_map([account, folder], |r| Ok(r.get::<_, i64>(0)? as u32))?
                .collect::<rusqlite::Result<_>>()?;
            Ok((listed as usize, known))
        })
    }

    /// Makes these the mailbox's list, the oldest first, with their flags where the server keeps them. `gone` are no longer
    /// there, nor is anything else when these are `all` there is.
    fn list_is(&self, account: &str, folder: &str, now: &[(u32, Option<(bool, bool)>)], gone: &[u32], all: bool) -> Result<()> {
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("UPDATE email_messages SET place = NULL WHERE account = ?1 AND folder = ?2 AND place IS NOT NULL", [account, folder])?;
            for (place, (uid, flags)) in now.iter().enumerate() {
                tx.prepare_cached("UPDATE email_messages SET place = ?4, seen = coalesce(?5, seen), flagged = coalesce(?6, flagged) WHERE account = ?1 AND folder = ?2 AND uid = ?3")?
                    .execute(rusqlite::params![account, folder, *uid as i64, place as i64, flags.map(|f| f.0 as i64), flags.map(|f| f.1 as i64)])?;
            }
            for uid in gone {
                tx.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3", rusqlite::params![account, folder, *uid as i64])?;
            }
            if all {
                tx.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND place IS NULL", [account, folder])?;
            }
            tx.commit()
        })
    }

    /// The mailboxes of an account, the inbox first, then those the server says what they are for, then the
    /// person's own by name.
    pub async fn folders(&self, account_id: &str) -> Result<Vec<Folder>> {
        let account = self.account(account_id)?;
        if account.incoming == "pop3" {
            // POP3 has one mailbox, the inbox.
            return Ok(vec![Folder { name: "INBOX".into(), role: Some("inbox".into()) }]);
        }
        let password = self.password(&account).await?;
        let mut session = self.open(&account, &password).await?;
        let names: Vec<async_imap::types::Name> = session.list(Some(""), Some("*")).await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
        let _ = session.logout().await;
        const ORDER: [&str; 8] = ["inbox", "drafts", "sent", "archive", "all", "flagged", "junk", "trash"];
        let mut out: Vec<Folder> = names
            .iter()
            .filter(|n| !n.attributes().iter().any(|a| matches!(a, async_imap::imap_proto::NameAttribute::NoSelect)))
            .map(|n| Folder { name: n.name().to_string(), role: role_of(n) })
            .collect();
        out.sort_by_key(|f| (f.role.as_deref().and_then(|r| ORDER.iter().position(|o| *o == r)).unwrap_or(ORDER.len()), f.name.to_lowercase()));
        Ok(out)
    }

    /// Searches a mailbox on the server (`UID SEARCH TEXT`): the newest that match, kept like any listed.
    pub async fn search(&self, account_id: &str, folder: &str, text: &str) -> Result<Vec<Summary>> {
        let text = text.trim();
        if text.is_empty() {
            return self.kept(account_id, folder);
        }
        let account = self.account(account_id)?;
        if account.incoming == "pop3" {
            // POP3 has no search on the server.
            let found = self.find_kept(Some(&account.id), &Query::from(text), MOST_LISTED, &|| false)?;
            return Ok(found.mail.into_iter().map(|(summary, _)| summary).collect());
        }
        let password = self.password(&account).await?;
        let mut session = self.open(&account, &password).await?;
        let mailbox = session.examine(folder).await.map_err(|e| Error::Invalid(format!("The mailbox \"{folder}\" could not be opened ({e}).")))?;
        let validity = mailbox.uid_validity.unwrap_or(0) as i64;
        self.forget_other_numbering(&account.id, folder, validity)?;
        // Words that are not all ASCII are sent in UTF-8, which is said first (RFC 3501, 6.4.4).
        let charset = if text.is_ascii() { "" } else { "CHARSET UTF-8 " };
        let mut found: Vec<u32> = session.uid_search(format!("{charset}TEXT {}", quoted(text)?)).await.map_err(|e| Error::Net(e.to_string()))?.into_iter().collect();
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.truncate(MOST_LISTED);
        let out = if found.is_empty() { Vec::new() } else { self.fetch_kept(&mut session, &account.id, folder, validity, &found).await? };
        let _ = session.logout().await;
        Ok(out)
    }

    /// Opens a mailbox to change messages of its list in it.
    async fn changing_listed(&self, account_id: &str, folder: &str, uids: &[u32]) -> Result<(Account, async_imap::Session<Box<dyn Stream>>)> {
        let (account, session, mailbox) = self.changing(account_id, folder).await?;
        self.numbered_as_listed(&account.id, folder, &mailbox, uids)?;
        Ok((account, session))
    }

    /// Opens a mailbox to change it (`SELECT`), for the person's own doing in the window (Y10).
    async fn changing(&self, account_id: &str, folder: &str) -> Result<(Account, async_imap::Session<Box<dyn Stream>>, async_imap::types::Mailbox)> {
        let account = self.account(account_id)?;
        let password = self.password(&account).await?;
        let mut session = self.open(&account, &password).await?;
        let mailbox = session.select(folder).await.map_err(|e| Error::Invalid(format!("The mailbox \"{folder}\" could not be opened ({e}).")))?;
        Ok((account, session, mailbox))
    }

    /// Marks messages read or unread, starred or not (Y10), one or several at once (Y16). Only when the person says so,
    /// in the window. POP3 keeps no flags on the server: they are kept in Demido.
    pub async fn set_flags(&self, account_id: &str, folder: &str, uids: &[u32], seen: Option<bool>, flagged: Option<bool>) -> Result<()> {
        let set = uid_set(uids)?;
        let account = self.account(account_id)?;
        let mut session = if account.incoming == "pop3" { None } else { Some(self.changing_listed(account_id, folder, uids).await?.1) };
        for (on, flag, column) in [(seen, "\\Seen", "seen"), (flagged, "\\Flagged", "flagged")] {
            let Some(on) = on else { continue };
            if let Some(session) = session.as_mut() {
                let how = if on { "+FLAGS.SILENT" } else { "-FLAGS.SILENT" };
                let _: Vec<_> = session.uid_store(&set, format!("{how} ({flag})")).await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            }
            self.db.with(|c| {
                for uid in uids {
                    c.execute(&format!("UPDATE email_messages SET {column} = ?4 WHERE account = ?1 AND folder = ?2 AND uid = ?3"), rusqlite::params![account.id, folder, *uid as i64, on as i64])?;
                }
                Ok(())
            })?;
        }
        if let Some(mut session) = session {
            let _ = session.logout().await;
        }
        self.events.append("email.marked", Some(&account.id), json!({ "folder": folder, "uids": uids, "seen": seen, "flagged": flagged }))?;
        Ok(())
    }

    /// Adds Gmail labels to messages and takes others off (`X-GM-LABELS`, Gmail's own IMAP; Y16), on the person's word.
    pub async fn set_labels(&self, account_id: &str, folder: &str, uids: &[u32], add: &[String], remove: &[String]) -> Result<Vec<String>> {
        let set = uid_set(uids)?;
        let (account, mut session) = self.changing_listed(account_id, folder, uids).await?;
        let can = session.capabilities().await.map_err(|e| Error::Net(e.to_string()))?;
        if !can.has_str("X-GM-EXT-1") {
            let _ = session.logout().await;
            return Err(Error::Invalid(format!("{} is not Gmail: labels are Gmail's. Move the message to a folder instead.", account.address)));
        }
        let list = |labels: &[String]| -> Result<String> { Ok(labels.iter().map(|l| if l.starts_with('\\') { Ok(l.clone()) } else { quoted(l) }).collect::<Result<Vec<_>>>()?.join(" ")) };
        for (how, labels) in [("+X-GM-LABELS", add), ("-X-GM-LABELS", remove)] {
            if labels.is_empty() {
                continue;
            }
            let _: Vec<_> = session.uid_store(&set, format!("{how} ({})", list(labels)?)).await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
        }
        let fetched: Vec<async_imap::types::Fetch> = session.uid_fetch(&set, "X-GM-LABELS").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
        let _ = session.logout().await;
        let mut now = Vec::new();
        for f in &fetched {
            let labels: Vec<String> = f.gmail_labels().map(|l| l.iter().map(|x| x.to_string()).collect()).unwrap_or_default();
            if let Some(uid) = f.uid {
                self.db.with(|c| {
                    c.execute(
                        "UPDATE email_messages SET labels = ?4 WHERE account = ?1 AND folder = ?2 AND uid = ?3",
                        rusqlite::params![account.id, folder, uid as i64, serde_json::to_string(&labels).unwrap_or_default()],
                    )
                })?;
            }
            now = labels;
        }
        self.events.append("email.labelled", Some(&account.id), json!({ "folder": folder, "uids": uids, "added": add, "removed": remove }))?;
        Ok(now)
    }

    /// Moves messages to another mailbox (`UID MOVE`, or a copy and then the originals taken out where the server has
    /// no MOVE), one or several at once, for the person's own doing in the window (Y11, Y16).
    pub async fn move_message(&self, account_id: &str, folder: &str, uids: &[u32], to: &str) -> Result<()> {
        if folder == to {
            return Ok(());
        }
        let set = uid_set(uids)?;
        let (account, mut session) = self.changing_listed(account_id, folder, uids).await?;
        let can = session.capabilities().await.map_err(|e| Error::Net(e.to_string()))?;
        if can.has_str("MOVE") {
            session.uid_mv(&set, to).await.map_err(|e| Error::Invalid(format!("It could not be moved to \"{to}\" ({e}).")))?;
        } else {
            session.uid_copy(&set, to).await.map_err(|e| Error::Invalid(format!("It could not be copied to \"{to}\" ({e}).")))?;
            let _: Vec<_> = session.uid_store(&set, "+FLAGS.SILENT (\\Deleted)").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            if can.has_str("UIDPLUS") {
                let _: Vec<_> = session.uid_expunge(&set).await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            } else {
                let _: Vec<_> = session.expunge().await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            }
        }
        let _ = session.logout().await;
        self.forget_kept(&account.id, folder, uids)?;
        self.events.append("email.moved", Some(&account.id), json!({ "folder": folder, "uids": uids, "to": to }))?;
        Ok(())
    }

    fn forget_kept(&self, account: &str, folder: &str, uids: &[u32]) -> Result<()> {
        self.db.with(|c| {
            for uid in uids {
                c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3", rusqlite::params![account, folder, *uid as i64])?;
            }
            Ok(())
        })
    }

    /// Deletes messages: into the trash, from where they can be had back; from the trash, for good (Y11). POP3 has no
    /// trash: there it is for good (Y16).
    pub async fn delete_message(&self, account_id: &str, folder: &str, uids: &[u32]) -> Result<Deleted> {
        let set = uid_set(uids)?;
        let account = self.account(account_id)?;
        if account.incoming == "pop3" {
            self.pop_delete(&account, uids).await?;
            return Ok(Deleted { moved_to: None });
        }
        let trash = self.folders(account_id).await?.into_iter().find(|f| f.role.as_deref() == Some("trash")).map(|f| f.name);
        match trash {
            Some(trash) if trash != folder => {
                self.move_message(account_id, folder, uids, &trash).await?;
                Ok(Deleted { moved_to: Some(trash) })
            }
            _ => {
                let (account, mut session) = self.changing_listed(account_id, folder, uids).await?;
                let can = session.capabilities().await.map_err(|e| Error::Net(e.to_string()))?;
                let _: Vec<_> = session.uid_store(&set, "+FLAGS.SILENT (\\Deleted)").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
                // Without UIDPLUS only a whole EXPUNGE is there: it also takes what another program marked deleted here.
                if can.has_str("UIDPLUS") {
                    let _: Vec<_> = session.uid_expunge(&set).await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
                } else {
                    let _: Vec<_> = session.expunge().await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
                }
                let _ = session.logout().await;
                self.forget_kept(&account.id, folder, uids)?;
                self.events.append("email.deleted", Some(&account.id), json!({ "folder": folder, "uids": uids }))?;
                Ok(Deleted { moved_to: None })
            }
        }
    }

    /// One of a message's files, by its place among them: its name, its type, its bytes (Y13).
    pub async fn file(&self, account_id: &str, folder: &str, uid: u32, n: usize) -> Result<(String, String, Vec<u8>)> {
        let raw = self.whole(account_id, folder, uid).await?;
        tokio::task::spawn_blocking(move || {
            let message = mail_parser::MessageParser::default().parse(&raw).ok_or_else(|| Error::Invalid("The message could not be read.".into()))?;
            let part = message.attachments().nth(n).ok_or_else(|| Error::NotFound(format!("The message has no file number {}.", n + 1)))?;
            let kind = part.content_type().map(|t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("octet-stream"))).unwrap_or_else(|| "application/octet-stream".into());
            let name = name_of(&message, &part).unwrap_or_else(|| "file".into());
            Ok((name, kind, part.decoded().into_owned()))
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?
    }

    /// A whole message as the server has it, fetched without marking it read: `BODY.PEEK[]`, or POP3's `RETR`.
    async fn whole(&self, account_id: &str, folder: &str, uid: u32) -> Result<Vec<u8>> {
        let account = self.account(account_id)?;
        if account.incoming == "pop3" {
            return self.pop_whole(&account, uid).await;
        }
        let password = self.password(&account).await?;
        let mut session = self.open(&account, &password).await?;
        let mailbox = session.examine(folder).await.map_err(|e| Error::Invalid(format!("The mailbox \"{folder}\" could not be opened ({e}).")))?;
        self.numbered_as_listed(&account.id, folder, &mailbox, &[uid])?;
        let fetched: Vec<async_imap::types::Fetch> =
            session.uid_fetch(uid.to_string(), "BODY.PEEK[]").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
        let _ = session.logout().await;
        fetched.iter().find_map(|f| f.body().map(<[u8]>::to_vec)).ok_or_else(|| Error::NotFound("The server has no such message any more.".into()))
    }

    /// The drafts of an account, kept by Demido, the newest first (Y14).
    pub fn drafts(&self, account_id: &str) -> Result<Vec<Draft>> {
        self.account(account_id)?;
        self.db.with(|c| {
            c.prepare("SELECT id, to_who, subject, text, in_reply_to, refs, updated_at, cc, bcc FROM email_drafts WHERE account = ?1 ORDER BY updated_at DESC")?
                .query_map([account_id], |r| {
                    let refs: Option<String> = r.get(5)?;
                    Ok(Draft {
                        id: r.get(0)?,
                        to: r.get(1)?,
                        cc: r.get(7)?,
                        bcc: r.get(8)?,
                        subject: r.get(2)?,
                        text: r.get(3)?,
                        in_reply_to: r.get(4)?,
                        references: refs.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default(),
                        updated_at: r.get(6)?,
                        on_server: false,
                    })
                })?
                .collect()
        })
    }

    /// Keeps a draft: a new one, or what an earlier one became. In Demido's database first; then, for IMAP, in the
    /// server's Drafts folder too (`APPEND`, marked `\\Draft`), in place of the copy kept there before, so that the
    /// person's other mail programs see it (Y16). A server with no Drafts folder keeps none: `on_server` says.
    pub async fn keep_draft(&self, account_id: &str, draft: &Draft) -> Result<Draft> {
        let account = self.account(account_id)?;
        let id = if draft.id.trim().is_empty() { uuid::Uuid::now_v7().to_string() } else { draft.id.clone() };
        let now = now_ms();
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_drafts (id, account, to_who, subject, text, in_reply_to, refs, updated_at, cc, bcc) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (id) DO UPDATE SET to_who = excluded.to_who, subject = excluded.subject, text = excluded.text, in_reply_to = excluded.in_reply_to, refs = excluded.refs, updated_at = excluded.updated_at, cc = excluded.cc, bcc = excluded.bcc",
                rusqlite::params![id, account_id, draft.to, draft.subject, draft.text, draft.in_reply_to, serde_json::to_string(&draft.references).unwrap_or_default(), now, draft.cc, draft.bcc],
            )
        })?;
        let mut kept = Draft { id, updated_at: now, on_server: false, ..draft.clone() };
        if account.incoming == "imap" {
            match self.draft_on_server(&account, &kept).await {
                Ok(on) => kept.on_server = on,
                Err(e) => tracing::warn!("A draft could not be kept on the server of the account {}: {}", account.id, for_the_log(&account, &e)),
            }
        }
        Ok(kept)
    }

    /// Writes a draft into the server's Drafts folder, in place of the copy kept there before (found by the
    /// `Message-ID` Demido gives each draft). `false`: the server names no Drafts folder.
    async fn draft_on_server(&self, account: &Account, draft: &Draft) -> Result<bool> {
        let Some((drafts, mut session)) = self.drafts_folder(account, &draft.id).await? else { return Ok(false) };
        let out = Outgoing {
            to: draft.to.clone(),
            cc: draft.cc.clone(),
            bcc: draft.bcc.clone(),
            subject: draft.subject.clone(),
            text: draft.text.clone(),
            in_reply_to: draft.in_reply_to.clone(),
            references: draft.references.clone(),
            ..Outgoing::default()
        };
        // Who it is to may be unfinished in a draft: it is kept as written, to no one when none is an address yet.
        let message = made(account, &out, &draft_message_id(&draft.id), true, true)?;
        session.append(&drafts, Some("(\\Draft \\Seen)"), None, message.formatted()).await.map_err(|e| Error::Net(format!("The draft could not be kept in {drafts} ({e}).")))?;
        let _ = session.logout().await;
        Ok(true)
    }

    /// The server's Drafts folder, opened to change it, with the copies kept there of a draft already taken out.
    /// `None`: the server names no Drafts folder.
    async fn drafts_folder(&self, account: &Account, id: &str) -> Result<Option<(String, async_imap::Session<Box<dyn Stream>>)>> {
        let Some(drafts) = self.folders(&account.id).await?.into_iter().find(|f| f.role.as_deref() == Some("drafts")).map(|f| f.name) else { return Ok(None) };
        let (_, mut session, _) = self.changing(&account.id, &drafts).await?;
        let found: Vec<u32> = session.uid_search(format!("HEADER Message-ID {}", quoted(&draft_message_id(id))?)).await.map_err(|e| Error::Net(e.to_string()))?.into_iter().collect();
        if !found.is_empty() {
            let set = uid_set(&found)?;
            let _: Vec<_> = session.uid_store(&set, "+FLAGS.SILENT (\\Deleted)").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            let can = session.capabilities().await.map_err(|e| Error::Net(e.to_string()))?;
            if can.has_str("UIDPLUS") {
                let _: Vec<_> = session.uid_expunge(&set).await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            } else {
                let _: Vec<_> = session.expunge().await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            }
        }
        Ok(Some((drafts, session)))
    }

    /// Forgets a draft, and what the server's Drafts folder kept of it.
    pub async fn forget_draft(&self, account_id: &str, id: &str) -> Result<bool> {
        let account = self.account(account_id)?;
        let gone = self.db.with(|c| c.execute("DELETE FROM email_drafts WHERE account = ?1 AND id = ?2", rusqlite::params![account_id, id]))? > 0;
        if account.incoming == "imap" {
            match self.drafts_folder(&account, id).await {
                Ok(Some((_, mut session))) => {
                    let _ = session.logout().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("A draft's copy on the server of the account {} could not be taken out: {}", account.id, for_the_log(&account, &e)),
            }
        }
        Ok(gone)
    }

    /// Asks the server for a mailbox's newest messages, keeps them, and gives them. Read-only: `EXAMINE`, and only the
    /// headers; nothing is marked as read.
    pub async fn refresh(&self, account_id: &str, folder: &str) -> Result<Vec<Summary>> {
        self.refresh_back(account_id, folder, MOST_LISTED).await
    }

    /// The same, `many` of them: further back than the newest. The server is asked which its newest messages are, and
    /// those are the list: a message a search had found, one moved here from elsewhere, one deleted by another program
    /// are all right in it, whatever numbers they have. Only the headers not kept yet are fetched.
    pub async fn refresh_back(&self, account_id: &str, folder: &str, many: usize) -> Result<Vec<Summary>> {
        let account = self.account(account_id)?;
        let turn = self.one_list_at_a_time(&account.id, folder);
        let _turn = turn.lock().await;
        if account.incoming == "pop3" {
            return self.pop_refresh(&account, many).await;
        }
        let password = self.password(&account).await?;
        let mut session = self.open(&account, &password).await?;
        let mailbox = session.examine(folder).await.map_err(|e| Error::Invalid(format!("The mailbox \"{folder}\" could not be opened ({e}).")))?;
        let validity = mailbox.uid_validity.unwrap_or(0) as i64;
        // A mailbox whose numbering started again: what was kept of it is about other messages now.
        self.forget_other_numbering(&account.id, folder, validity)?;
        let (listed, known) = self.known(&account.id, folder)?;
        let depth = many.max(listed.min(LISTED_AGAIN)).min(mailbox.exists as usize) as u32;
        let from = mailbox.exists - depth + 1;
        // The newest by their places in the mailbox, which is the order they arrived in; their numbers need not be.
        let mut now: Vec<(u32, u32, (bool, bool))> = Vec::new();
        if depth > 0 {
            let fetched: Vec<async_imap::types::Fetch> =
                session.fetch(format!("{from}:{}", mailbox.exists), "(UID FLAGS)").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            now = fetched.iter().filter_map(|f| Some((f.message, f.uid?, flags_in(f)))).collect();
            now.sort_unstable_by_key(|(place, ..)| *place);
        }
        let mut missing: Vec<u32> = now.iter().map(|(_, uid, _)| *uid).filter(|uid| !known.contains(uid)).collect();
        // The newest first: they are kept even if the connection ends before the rest came.
        missing.reverse();
        self.fetch_kept(&mut session, &account.id, folder, validity, &missing).await?;
        // Those of the list before that are not among these: further back now, or no longer in the mailbox.
        let there: std::collections::HashSet<u32> = now.iter().map(|(_, uid, _)| *uid).collect();
        let left: Vec<u32> = self.kept_back(&account.id, folder, usize::MAX >> 1)?.iter().map(|s| s.uid).filter(|uid| !there.contains(uid)).collect();
        let mut gone = Vec::new();
        for some in left.chunks(AT_ONCE) {
            // A server that does not say leaves them kept, out of the list.
            if let Ok(still) = session.uid_search(format!("UID {}", uid_set(some)?)).await {
                gone.extend(some.iter().filter(|uid| !still.contains(uid)));
            }
        }
        let _ = session.logout().await;
        let now: Vec<(u32, Option<(bool, bool)>)> = now.into_iter().map(|(_, uid, flags)| (uid, Some(flags))).collect();
        self.list_is(&account.id, folder, &now, &gone, from == 1)?;
        self.kept_back(&account.id, folder, many)
    }

    /// Opens a message: its text kept from before, or fetched once with `BODY.PEEK[]`, which does not mark it read.
    pub async fn open_message(&self, account_id: &str, folder: &str, uid: u32) -> Result<Opened> {
        // Of the list, or found by a search.
        let summary = self.db.with(|c| {
            c.query_row(
                "SELECT account, folder, uid, from_who, to_who, subject, date, seen, size, flagged, cc_who FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3",
                rusqlite::params![account_id, folder, uid as i64],
                summary_row,
            )
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })?;
        let (id, refs, labels, reply_to): (Option<String>, Option<String>, Option<String>, Option<String>) = self.db.with(|c| {
            c.query_row("SELECT message_id, refs, labels, reply_to FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3", rusqlite::params![account_id, folder, uid as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok((None, None, None, None)) } else { Err(e) })
        })?;
        let reply_to = reply_to.unwrap_or_default();
        let labels: Vec<String> = labels.and_then(|l| serde_json::from_str(&l).ok()).unwrap_or_default();
        let references: Vec<String> = refs.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default();
        // `again`: read by a Demido that did not know its charset, so it is read once more.
        let kept: Option<(String, String, bool)> = self.db.with(|c| {
            c.query_row(
                "SELECT text, files, text_again FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND text IS NOT NULL",
                rusqlite::params![account_id, folder, uid as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map(Some)
            .or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })
        })?;
        let summary = summary.ok_or_else(|| Error::NotFound("That message is not among those Demido has listed. List the mailbox again.".into()))?;
        let as_kept = |(text, files, _): (String, String, bool)| Opened {
            summary: summary.clone(),
            text,
            files: serde_json::from_str(&files).unwrap_or_default(),
            message_id: id.clone(),
            references: references.clone(),
            labels: labels.clone(),
            reply_to: reply_to.clone(),
        };
        match kept {
            Some(kept) if !kept.2 => Ok(as_kept(kept)),
            // Not to be had again (gone from the server, or no network): as it was kept.
            Some(kept) => match self.read_whole(account_id, folder, uid).await {
                Ok(whole) => self.keep_text(summary, id, references, labels, reply_to, whole).await,
                Err(_) => Ok(as_kept(kept)),
            },
            None => {
                let whole = self.read_whole(account_id, folder, uid).await?;
                self.keep_text(summary, id, references, labels, reply_to, whole).await
            }
        }
    }

    /// A message whole, with its Gmail labels on a Gmail account.
    async fn read_whole(&self, account_id: &str, folder: &str, uid: u32) -> Result<(Vec<u8>, Option<Vec<String>>)> {
        let account = self.account(account_id)?;
        // Gmail's labels come with it, once (Y16); they are kept, and changed here when the person changes them.
        if account.incoming == "imap" && is_gmail(&account) {
            let password = self.password(&account).await?;
            let mut session = self.open(&account, &password).await?;
            let mailbox = session.examine(folder).await.map_err(|e| Error::Invalid(format!("The mailbox \"{folder}\" could not be opened ({e}).")))?;
            self.numbered_as_listed(&account.id, folder, &mailbox, &[uid])?;
            let fetched: Vec<async_imap::types::Fetch> =
                session.uid_fetch(uid.to_string(), "(BODY.PEEK[] X-GM-LABELS)").await.map_err(|e| Error::Net(e.to_string()))?.try_collect().await.map_err(|e| Error::Net(e.to_string()))?;
            let _ = session.logout().await;
            let raw = fetched.iter().find_map(|f| f.body().map(<[u8]>::to_vec)).ok_or_else(|| Error::NotFound("The server has no such message any more.".into()))?;
            let labels: Vec<String> = fetched.iter().find_map(|f| f.gmail_labels().map(|l| l.iter().map(|x| x.to_string()).collect())).unwrap_or_default();
            Ok((raw, Some(labels)))
        } else {
            Ok((self.whole(account_id, folder, uid).await?, None))
        }
    }

    /// Keeps the text of a message read whole, and gives it opened.
    async fn keep_text(
        &self,
        summary: Summary,
        id: Option<String>,
        references: Vec<String>,
        labels: Vec<String>,
        reply_to: String,
        (raw, said_labels): (Vec<u8>, Option<Vec<String>>),
    ) -> Result<Opened> {
        let labels = said_labels.unwrap_or(labels);
        let (text, files, said_reply_to) = tokio::task::spawn_blocking(move || text_of(&raw)).await.map_err(|e| Error::Other(e.to_string()))?;
        let reply_to = if reply_to.is_empty() { said_reply_to } else { reply_to };
        self.db.with(|c| {
            c.execute(
                "UPDATE email_messages SET text = ?4, files = ?5, labels = ?6, reply_to = ?7, text_again = 0 WHERE account = ?1 AND folder = ?2 AND uid = ?3",
                rusqlite::params![
                    summary.account,
                    summary.folder,
                    summary.uid as i64,
                    text,
                    serde_json::to_string(&files).unwrap_or_default(),
                    serde_json::to_string(&labels).unwrap_or_default(),
                    reply_to
                ],
            )
        })?;
        Ok(Opened { summary, text, files, message_id: id, references, labels, reply_to })
    }

    /// Sends a message from an account. It cannot be taken back: whether it may go was decided before. Then, where
    /// the server keeps no copy of what is sent by itself (Gmail does), a copy goes into its Sent folder (Y16); and the
    /// draft it was written as is forgotten.
    pub async fn send(&self, account_id: &str, out: &Outgoing) -> Result<()> {
        use lettre::AsyncTransport;
        use lettre::transport::smtp::client::{Tls, TlsParameters};
        let account = self.account(account_id)?;
        let password = self.password(&account).await?;
        let id = format!("<{}@{}>", uuid::Uuid::now_v7().simple(), account.address.rsplit('@').next().unwrap_or("demido.local"));
        let message = made(&account, out, &id, false, false)?;
        let wire = self.wire(&account.smtp_host, account.smtp_port, "smtp")?;
        let tls = || TlsParameters::builder(account.smtp_host.clone()).build_rustls().map_err(|e| Error::Other(format!("TLS could not be set up ({e})")));
        let tls = match wire {
            Wire::Tls => Tls::Wrapper(tls()?),
            Wire::StartTls => Tls::Required(tls()?),
            #[cfg(any(test, debug_assertions))]
            Wire::Plain => Tls::None,
        };
        let transport = lettre::AsyncSmtpTransport::<lettre::Tokio1Executor>::builder_dangerous(&account.smtp_host)
            .port(account.smtp_port)
            .tls(tls)
            .credentials(lettre::transport::smtp::authentication::Credentials::new(account.username.clone(), password))
            .timeout(Some(TAKES_AT_MOST))
            .build();
        transport.send(message).await.map_err(|e| Error::Net(format!("The message was not sent: {} said no ({e}).", account.smtp_host)))?;
        // The copy the person keeps shows whom they sent it to without the others seeing (Bcc), as mail programs do.
        let kept = if account.incoming == "imap" && !is_gmail(&account) {
            match self.keep_sent(&account, &made(&account, out, &id, true, false)?).await {
                Ok(Some(folder)) => Some(folder),
                Ok(None) => None,
                Err(e) => {
                    tracing::warn!("The copy of a message sent could not be kept on the server of the account {}: {}", account.id, for_the_log(&account, &e));
                    None
                }
            }
        } else {
            None
        };
        if let Some(draft) = out.draft.as_deref().filter(|d| !d.is_empty()) {
            let _ = self.forget_draft(&account.id, draft).await;
        }
        self.events.append(
            "email.sent",
            Some(&account.id),
            json!({ "to": out.to, "cc": out.cc, "bcc": !out.bcc.trim().is_empty(), "subject": out.subject, "characters": out.text.chars().count(), "files": out.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), "reply": out.in_reply_to.is_some(), "copy_kept_in": kept }),
        )?;
        Ok(())
    }

    /// A message sent, kept in the server's Sent folder, marked read. `None`: the server names no Sent folder.
    async fn keep_sent(&self, account: &Account, message: &lettre::Message) -> Result<Option<String>> {
        let Some(sent) = self.folders(&account.id).await?.into_iter().find(|f| f.role.as_deref() == Some("sent")).map(|f| f.name) else { return Ok(None) };
        let password = self.password(account).await?;
        let mut session = self.open(account, &password).await?;
        session.append(&sent, Some("(\\Seen)"), None, message.formatted()).await.map_err(|e| Error::Net(e.to_string()))?;
        let _ = session.logout().await;
        Ok(Some(sent))
    }
}

/// The `Message-ID` a draft is kept on the server with, the same for each copy of it: how the copy before is found.
fn draft_message_id(id: &str) -> String {
    format!("<draft-{}@demido.local>", id.trim().replace(['<', '>', '"', ' '], ""))
}

/// A message made from what was written: from the account, to, Cc, Bcc, its thread and its files. `keep_bcc`: the Bcc
/// header stays (the copy the person keeps); else it is left out, as it must be of what is sent. `unfinished`: a
/// draft, whose addresses may not be whole yet: those that are not are left out, rather than refused.
fn made(account: &Account, out: &Outgoing, message_id: &str, keep_bcc: bool, unfinished: bool) -> Result<lettre::Message> {
    let from: lettre::message::Mailbox = account.address.parse().map_err(|_| Error::Invalid(format!("{} is not an address mail can be sent from.", account.address)))?;
    let mut message = lettre::Message::builder().from(from).subject(out.subject.trim()).message_id(Some(message_id.to_string()));
    if keep_bcc {
        message = message.keep_bcc();
    }
    // A reply stays in its thread (Y12).
    if let Some(id) = out.in_reply_to.as_deref().filter(|i| !i.trim().is_empty()) {
        message = message.in_reply_to(bracketed(id));
        let mut thread: Vec<String> = out.references.iter().map(|r| bracketed(r)).collect();
        if !thread.contains(&bracketed(id)) {
            thread.push(bracketed(id));
        }
        message = message.references(thread.join(" "));
    }
    let addresses = |line: &str| line.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let mut to_count = 0;
    for (line, how) in [(&out.to, "to"), (&out.cc, "cc"), (&out.bcc, "bcc")] {
        for one in addresses(line) {
            let mailbox: lettre::message::Mailbox = match one.parse() {
                Ok(m) => m,
                Err(_) if unfinished => continue,
                Err(_) => return Err(Error::Invalid(format!("\"{one}\" is not an email address."))),
            };
            to_count += 1;
            message = match how {
                "to" => message.to(mailbox),
                "cc" => message.cc(mailbox),
                _ => message.bcc(mailbox),
            };
        }
    }
    if to_count == 0 && !unfinished {
        return Err(Error::Invalid("A message needs someone to go to.".into()));
    }
    if out.files.is_empty() {
        message.header(lettre::message::header::ContentType::TEXT_PLAIN).body(out.text.clone())
    } else {
        // Its files, with it (Y13): each as its type says, the whole no larger than a mail server takes.
        use base64::Engine as _;
        let mut whole = lettre::message::MultiPart::mixed().singlepart(lettre::message::SinglePart::plain(out.text.clone()));
        let mut size = 0;
        for f in &out.files {
            let bytes = base64::engine::general_purpose::STANDARD.decode(f.base64.trim()).map_err(|_| Error::Invalid(format!("The file {} could not be read.", f.name)))?;
            size += bytes.len();
            if size > MOST_FILES {
                return Err(Error::Invalid("The files are more than 25 MB together: more than a mail server takes.".into()));
            }
            let kind = lettre::message::header::ContentType::parse(f.content_type.as_deref().unwrap_or("application/octet-stream"))
                .unwrap_or(lettre::message::header::ContentType::parse("application/octet-stream").expect("a type"));
            whole = whole.singlepart(lettre::message::Attachment::new(f.name.clone()).body(bytes, kind));
        }
        message.multipart(whole)
    }
    .map_err(|e| Error::Invalid(format!("The message could not be made ({e}).")))
}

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
        seen: r.get::<_, i64>(7)? == 1,
        size: r.get::<_, i64>(8)? as u32,
        flagged: r.get::<_, i64>(9)? == 1,
        cc: r.get(10)?,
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

/// The first of a list of people that is not an email address, as sending reads them; `None` when all are.
pub fn not_an_address(people: &str) -> Option<String> {
    people.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()).find(|p| p.parse::<lettre::message::Mailbox>().is_err()).map(str::to_string)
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
/// with a comma in it ("Lovelace, Ada <ada@x.org>") is not taken for an address.
pub fn addresses(people: &str) -> Vec<String> {
    people
        .split(',')
        .filter_map(|p| {
            let p = p.trim();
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
pub fn answer_to(m: &Opened, mine: &str, everyone: bool) -> (Vec<String>, Vec<String>) {
    let mine = mine.to_lowercase();
    let mut seen: Vec<String> = vec![mine.clone()];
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

/// What an IMAP connection runs over: TLS, or for a stand-in, plain TCP.
pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> Stream for T {}

#[cfg(test)]
mod tests;
