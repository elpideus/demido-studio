//! The lines to a mail server: TLS, a server that stops answering, and an IMAP connection kept for the next question.
//!
//! - **A server is given a time to answer, everywhere** (DECISIONS Y22). A connection that says nothing for that long,
//!   or takes nothing, is given up, whatever was being asked: the time is watched where the bytes go (`Patient`), so that
//!   no command can be forgotten. One that goes on sending is never cut off, however large the mail.
//! - **A signed-in connection is kept a little while** and used again: signing in takes the server and the person longer
//!   than what is asked.

use std::collections::HashSet;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use async_imap::imap_proto::rfc4315::UidSetMember;
use async_imap::imap_proto::{Response, ResponseCode, Status};
use async_imap::types::Fetch;
use futures_util::TryStreamExt;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Sleep;
use tokio_rustls::rustls;

use super::{Account, Mail, Wire, names, uid_set};
use crate::{Error, Result};

/// Said where this computer has no certificates to check a server by.
pub(super) const NO_TLS: &str = "Demido could not begin a private connection on this computer, so nothing was sent.";
/// How long a server may say nothing.
pub(super) const TAKES_AT_MOST: Duration = Duration::from_secs(30);
/// How long a connection nobody uses is kept, and how many of an account's.
const KEPT_FOR: Duration = Duration::from_secs(150);
const MOST_KEPT: usize = 2;

/// What an IMAP connection runs over: TLS, or for a stand-in, plain TCP.
pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> Stream for T {}

/// How long a server is waited for, in milliseconds: shared with the connection, as waiting for news takes longer.
pub(super) type Patience = Arc<AtomicU64>;

fn patience_of(d: Duration) -> Patience {
    Arc::new(AtomicU64::new(d.as_millis() as u64))
}

/// A connection that is given up once its server has said nothing, or taken nothing, for as long as it is waited for.
#[derive(Debug)]
pub(super) struct Patient<S> {
    inner: S,
    host: String,
    patience: Patience,
    reading: Option<Pin<Box<Sleep>>>,
    writing: Option<Pin<Box<Sleep>>>,
}

impl<S> Patient<S> {
    fn new(inner: S, host: &str, patience: Patience) -> Self {
        Self { inner, host: host.into(), patience, reading: None, writing: None }
    }

    fn timed<T>(&mut self, cx: &mut Context<'_>, writes: bool, came: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if came.is_ready() {
            // Something new was asked: the wait for its answer begins now, whatever was waited for before.
            self.reading = None;
            if writes {
                self.writing = None;
            }
            return came;
        }
        let after = Duration::from_millis(self.patience.load(Ordering::Relaxed));
        let wait = if writes { &mut self.writing } else { &mut self.reading };
        let over = wait.get_or_insert_with(|| Box::pin(tokio::time::sleep(after))).as_mut().poll(cx).is_ready();
        if over {
            *wait = None;
            return Poll::Ready(Err(io::Error::new(io::ErrorKind::TimedOut, format!("{} stopped answering", self.host))));
        }
        Poll::Pending
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Patient<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let came = Pin::new(&mut self.inner).poll_read(cx, buf);
        self.timed(cx, false, came)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Patient<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let came = Pin::new(&mut self.inner).poll_write(cx, buf);
        self.timed(cx, true, came)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let came = Pin::new(&mut self.inner).poll_flush(cx);
        self.timed(cx, true, came)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let came = Pin::new(&mut self.inner).poll_shutdown(cx);
        self.timed(cx, true, came)
    }
}

/// A mail server that was not reached, or that broke off (`held`: it had been reached), in words for the person. What the
/// computers said of it goes to the log, without the server's name, which may be the person's own (F45).
pub(super) fn off(host: &str, held: bool, e: &(dyn std::error::Error + 'static)) -> Error {
    // A server that says nothing any more: `Patient` wrote those words, for the person.
    if let Some(e) = e.downcast_ref::<io::Error>().filter(|e| e.kind() == io::ErrorKind::TimedOut && e.raw_os_error().is_none()) {
        return Error::Net(format!("{e}."));
    }
    let said = crate::refused::whole(e);
    tracing::info!("a mail server was not reached, or broke off: {}", if host.is_empty() { said.clone() } else { said.replace(host, "it") });
    if said.to_lowercase().contains("certificate") {
        return Error::Net(format!(
            "{host} did not prove that it is {host}: this computer does not trust its certificate. Nothing was sent to it, not even the password. Look whether the server's name is right."
        ));
    }
    Error::Net(crate::connection::in_words(host, held, &Error::Net(said)))
}

/// The TLS settings for every mail server: the system's own certificates, Rust's own crypto.
fn tls() -> Result<Arc<rustls::ClientConfig>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|e| Error::Other(crate::refused::logged(NO_TLS, &e)))?
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// TLS over a connection, the server's certificate checked against the system's own.
pub(super) async fn upgrade(tcp: Patient<TcpStream>, host: &str) -> Result<tokio_rustls::client::TlsStream<Patient<TcpStream>>> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| Error::Invalid(format!("\"{host}\" is not a server's name.")))?;
    tokio_rustls::TlsConnector::from(tls()?).connect(name, tcp).await.map_err(|e| off(host, false, &e))
}

/// The exchange before TLS on a port that starts in the clear (IMAP's STARTTLS on 143, POP3's STLS on 110, a sieve
/// server's STARTTLS): the server's greeting, the command, and the server's yes, and nothing else. The password is never
/// said before it.
pub(super) async fn start_tls(tcp: Patient<TcpStream>, host: &str, command: &str, yes: &str, refused: &str) -> Result<Patient<TcpStream>> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let mut reader = tokio::io::BufReader::new(tcp);
    let mut line = String::new();
    let said = |e: io::Error| off(host, true, &e);
    let read = async |reader: &mut tokio::io::BufReader<Patient<TcpStream>>, line: &mut String| -> Result<usize> {
        line.clear();
        reader.read_line(line).await.map_err(said)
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
            // What came with the yes was not said by TLS, so it is not listened to (CVE-2011-0411 and its kind).
            if !reader.buffer().is_empty() {
                return Err(Error::Net(format!("{host} said more than its yes before TLS, which is not safe to go on with.")));
            }
            return Ok(reader.into_inner());
        }
        if line.starts_with(refused) || line.starts_with("-ERR") {
            return Err(Error::Invalid(format!("{host} does not offer STARTTLS here ({}), and Demido never signs in without TLS.", line.trim())));
        }
    }
}

/// What a mail server's trouble is called, in words for the person.
pub(super) fn net(e: async_imap::error::Error) -> Error {
    use async_imap::error::Error as E;
    match e {
        E::Io(e) => match off("the mail server", true, &e) {
            Error::Net(said) if said.starts_with("the ") => Error::Net(said.replacen("the ", "The ", 1)),
            other => other,
        },
        E::ConnectionLost => Error::Net("The mail server closed the connection.".into()),
        E::No(why) | E::Bad(why) => Error::Invalid(format!("The mail server said no ({}).", said(&why))),
        other => Error::Net(format!("The mail server's answer could not be read ({}).", said(&other.to_string()))),
    }
}

/// A server's own words, cut to what is worth showing: without what async-imap puts around them
/// (`code: None, info: Some("...")`), and without the code for programs that may stand first (`[AUTHENTICATIONFAILED]`).
fn said(why: &str) -> String {
    let why = match why.strip_prefix("code: ").and_then(|w| w.split_once(", info: ")) {
        None => why.to_string(),
        Some((_, "None")) => String::new(),
        Some((_, info)) => info.strip_prefix("Some(\"").and_then(|i| i.strip_suffix("\")")).unwrap_or(info).replace("\\\"", "\"").replace("\\\\", "\\"),
    };
    let why = match why.trim().strip_prefix('[').and_then(|w| w.split_once(']')) {
        Some((_, words)) if !words.trim().is_empty() => words,
        _ => &why,
    };
    let why = why.trim().trim_end_matches('.');
    if why.is_empty() {
        return "no reason given".into();
    }
    why.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_string()
}

/// The numbers a set names: `3:5,9`. No more of them than were asked about.
fn numbers(set: &[UidSetMember], most: usize) -> Vec<u32> {
    set.iter()
        .flat_map(|m| match m {
            UidSetMember::Uid(n) => *n..=*n,
            UidSetMember::UidRange(r) => r.clone(),
        })
        .take(most)
        .collect()
}

/// A mailbox opened: how many messages are in it, and how it is numbered.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Opened {
    pub exists: u32,
    pub validity: i64,
}

/// Where messages went: the numbers they have there, in the order they were asked for, and that mailbox's numbering.
/// `None` from a server that does not say (one without UIDPLUS).
pub(super) type Went = Option<(i64, Vec<(u32, u32)>)>;

/// A signed-in IMAP connection.
#[derive(Debug)]
pub(super) struct Line {
    session: async_imap::Session<Box<dyn Stream>>,
    /// What the server can do, in capitals.
    can: HashSet<String>,
    /// The server writes mailbox names in UTF-8.
    utf8: bool,
    pub(super) patience: Patience,
}

impl Line {
    pub(super) fn can(&self, what: &str) -> bool {
        self.can.contains(what)
    }

    /// A mailbox's name as this server is told it.
    pub(super) fn wire(&self, name: &str) -> String {
        if self.utf8 { name.to_string() } else { names::write(name) }
    }

    /// Sends a command. A no is an error.
    pub(super) async fn tell(&mut self, command: &str) -> Result<()> {
        self.ask(command, |_| None::<()>).await.map(|_| ())
    }

    /// Sends a command, and gives what `take` makes of everything that is answered before its end. A no is an error.
    pub(super) async fn ask<T>(&mut self, command: &str, take: impl FnMut(&Response<'_>) -> Option<T>) -> Result<Vec<T>> {
        self.ask_all(std::slice::from_ref(&command), take).await
    }

    /// The same for several commands sent one behind the other, without waiting for each: one journey to the server
    /// instead of many. A command that is refused leaves nothing, and fails only when it is the only one.
    pub(super) async fn ask_all<S: AsRef<str>, T>(&mut self, commands: &[S], mut take: impl FnMut(&Response<'_>) -> Option<T>) -> Result<Vec<T>> {
        let mut out = Vec::new();
        // Not too many at once: a server that must send before it reads on would wait for us while we wait for it.
        for some in commands.chunks(40) {
            let mut waits = HashSet::new();
            for command in some {
                waits.insert(self.session.run_command(command.as_ref()).await.map_err(net)?.0);
            }
            while !waits.is_empty() {
                let came = self.session.read_response().await.map_err(|e| net(e.into()))?.ok_or_else(|| net(async_imap::error::Error::ConnectionLost))?;
                if let Response::Done { tag, status, outcome } = came.parsed()
                    && waits.remove(&tag.0)
                    && *status != Status::Ok
                    && commands.len() == 1
                {
                    return Err(Error::Invalid(format!("The mail server said no ({}).", said(outcome.information.as_deref().unwrap_or("")))));
                }
                out.extend(take(came.parsed()));
            }
        }
        Ok(out)
    }

    /// Opens a mailbox: to look only (`EXAMINE`), or to change it (`SELECT`).
    pub(super) async fn enter(&mut self, wire: &str, name: &str, to_change: bool) -> Result<Opened> {
        let opened = if to_change { self.session.select(wire).await } else { self.session.examine(wire).await };
        let mailbox = opened.map_err(|e| match e {
            async_imap::error::Error::No(why) | async_imap::error::Error::Bad(why) => Error::Invalid(format!("The mailbox \"{name}\" could not be opened ({}).", said(&why))),
            e => net(e),
        })?;
        Ok(Opened { exists: mailbox.exists, validity: mailbox.uid_validity.unwrap_or(0) as i64 })
    }

    pub(super) async fn fetch(&mut self, set: &str, what: &str) -> Result<Vec<Fetch>> {
        self.session.uid_fetch(set, what).await.map_err(net)?.try_collect().await.map_err(net)
    }

    /// The same by the messages' places in the mailbox.
    pub(super) async fn fetch_places(&mut self, set: &str, what: &str) -> Result<Vec<Fetch>> {
        self.session.fetch(set, what).await.map_err(net)?.try_collect().await.map_err(net)
    }

    pub(super) async fn search(&mut self, what: &str) -> Result<Vec<u32>> {
        let mut found: Vec<u32> = self.session.uid_search(what).await.map_err(net)?.into_iter().collect();
        found.sort_unstable();
        Ok(found)
    }

    pub(super) async fn store(&mut self, set: &str, how: &str) -> Result<()> {
        self.tell(&format!("UID STORE {set} {how}")).await
    }

    /// Takes messages out for good. Without UIDPLUS only a whole EXPUNGE is there: it also takes what another program
    /// marked deleted here.
    pub(super) async fn take_out(&mut self, set: &str) -> Result<()> {
        self.store(set, "+FLAGS.SILENT (\\Deleted)").await?;
        let command = if self.can("UIDPLUS") { format!("UID EXPUNGE {set}") } else { "EXPUNGE".into() };
        self.tell(&command).await
    }

    /// Moves messages of the open mailbox to another: `UID MOVE`, or a copy and then the originals taken out where the
    /// server has no MOVE. Where they are now, as the server says (`COPYUID`).
    pub(super) async fn move_to(&mut self, uids: &[u32], wire: &str) -> Result<Went> {
        let set = uid_set(uids)?;
        let moves = self.can("MOVE");
        let command = format!("UID {} {set} {}", if moves { "MOVE" } else { "COPY" }, super::quoted(wire)?);
        let answer = self.ask(&command, |a| {
            let (Response::Done { outcome, .. } | Response::Data { outcome, .. }) = a else { return None };
            let Some(ResponseCode::CopyUid(validity, from, to)) = &outcome.code else { return None };
            let (from, to) = (numbers(from, uids.len()), numbers(to, uids.len()));
            (from.len() == to.len()).then(|| (*validity as i64, from.into_iter().zip(to).collect()))
        });
        let went = answer.await?.pop();
        if !moves {
            self.take_out(&set).await?;
        }
        Ok(went)
    }

    /// Puts a message into a mailbox.
    pub(super) async fn put(&mut self, wire: &str, flags: &str, message: &[u8]) -> Result<()> {
        self.session.append(wire, Some(flags), None, message).await.map_err(net)
    }

    /// Waits until something changes in the open mailbox (`IDLE`, RFC 2177), for so long at most. `true`: something did.
    pub(super) async fn wait_for_news(&mut self, at_most: Duration) -> Result<bool> {
        let before = self.patience.swap((at_most + TAKES_AT_MOST).as_millis() as u64, Ordering::Relaxed);
        let tag = self.session.run_command("IDLE").await.map_err(net)?.0;
        let until = tokio::time::Instant::now() + at_most;
        let mut news = loop {
            let Ok(came) = tokio::time::timeout_at(until, self.session.read_response()).await else { break false };
            let came = came.map_err(|e| net(e.into()))?.ok_or_else(|| net(async_imap::error::Error::ConnectionLost))?;
            match came.parsed() {
                Response::Done { .. } => return Err(Error::Invalid("The mail server does not say when something new is there.".into())),
                Response::Continue { .. } | Response::Data { .. } => {}
                _ => break true,
            }
        };
        self.patience.store(before, Ordering::Relaxed);
        self.session.run_command_untagged("DONE").await.map_err(net)?;
        loop {
            let came = self.session.read_response().await.map_err(|e| net(e.into()))?.ok_or_else(|| net(async_imap::error::Error::ConnectionLost))?;
            match came.parsed() {
                Response::Done { tag: t, .. } if t.0 == tag => return Ok(news),
                // Said just as the waiting ended: it would not be said again.
                Response::MailboxData(_) | Response::Expunge(_) => news = true,
                _ => {}
            }
        }
    }

    pub(super) async fn bye(mut self) {
        let _ = self.session.logout().await;
    }
}

impl Mail {
    /// A connection to a mail server, within the time a server is given, and given up when it stops answering.
    pub(super) async fn reach(&self, host: &str, port: u16) -> Result<(Patient<TcpStream>, Patience)> {
        let tcp = tokio::time::timeout(self.patience, TcpStream::connect((host, port))).await.map_err(|_| Error::Net(format!("{host} did not answer in time.")))?.map_err(|e| off(host, false, &e))?;
        let patience = patience_of(self.patience);
        Ok((Patient::new(tcp, host, patience.clone()), patience))
    }

    /// Signs in to an account's IMAP server.
    pub(super) async fn sign_in(&self, account: &Account, password: &str) -> Result<Line> {
        let host = &account.imap_host;
        if account.incoming == "pop3" {
            return Err(Error::Invalid(format!("{} is read by POP3, which keeps no folders, flags or labels on the server.", account.address)));
        }
        let wire = self.wire(host, account.imap_port, "imap")?;
        let (tcp, patience) = self.reach(host, account.imap_port).await?;
        let stream: Box<dyn Stream> = match wire {
            #[cfg(any(test, debug_assertions))]
            Wire::Plain => Box::new(tcp),
            Wire::Tls => Box::new(upgrade(tcp, host).await?),
            // On 143: the greeting, then STARTTLS, in the clear; nothing else is said before TLS. No new greeting after.
            Wire::StartTls => Box::new(upgrade(start_tls(tcp, host, "a0 STARTTLS", "a0 OK", "a0 ").await?, host).await?),
        };
        let mut client = async_imap::Client::new(stream);
        // The server's greeting comes first, but not again after STARTTLS.
        if wire != Wire::StartTls {
            client.read_response().await.map_err(|e| net(e.into()))?.ok_or_else(|| Error::Net(format!("{host} closed the connection.")))?;
        }
        let mut session = client.login(&account.username, password).await.map_err(|(e, _)| match e {
            async_imap::error::Error::No(why) | async_imap::error::Error::Bad(why) => Error::Invalid(format!("{host} refused the sign-in ({}).", said(&why))),
            e => net(e),
        })?;
        let can: HashSet<String> = session
            .capabilities()
            .await
            .map_err(net)?
            .iter()
            .map(|c| match c {
                async_imap::types::Capability::Imap4rev1 => "IMAP4REV1".to_string(),
                async_imap::types::Capability::Auth(a) => format!("AUTH={}", a.to_ascii_uppercase()),
                async_imap::types::Capability::Atom(a) => a.to_ascii_uppercase(),
            })
            .collect();
        let mut line = Line { session, utf8: can.contains("UTF8=ONLY"), can, patience };
        // Only where the server knows nothing else (`names`).
        if line.utf8 {
            line.tell("ENABLE UTF8=ACCEPT").await?;
        }
        Ok(line)
    }

    /// A signed-in connection of an account: one kept from before, once it answered, or a new one.
    pub(super) async fn line(&self, account: &Account) -> Result<Line> {
        loop {
            let kept = self.lines.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&account.id).and_then(Vec::pop);
            let Some((at, mut line)) = kept else { break };
            if at.elapsed() < KEPT_FOR && line.tell("NOOP").await.is_ok() {
                return Ok(line);
            }
        }
        let password = self.password(account).await?;
        self.sign_in(account, &password).await
    }

    /// Keeps a connection for the next question. One on which something went wrong is let go instead.
    pub(super) fn keep_line(&self, account: &Account, line: Line) {
        let mut lines = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        let kept = lines.entry(account.id.clone()).or_default();
        if kept.len() < MOST_KEPT {
            kept.push((Instant::now(), line));
        }
    }

    /// Says goodbye on the connections nobody used for a while; with an account named, on all of its.
    pub(super) async fn drop_lines(&self, account: Option<&str>) {
        let mut over = Vec::new();
        {
            let mut lines = self.lines.lock().unwrap_or_else(|e| e.into_inner());
            for (id, kept) in lines.iter_mut() {
                let all = account == Some(id.as_str());
                over.extend(kept.extract_if(.., |(at, _)| all || (account.is_none() && at.elapsed() >= KEPT_FOR)).map(|(_, line)| line));
            }
            lines.retain(|_, kept| !kept.is_empty());
        }
        for line in over {
            line.bye().await;
        }
    }

    /// Opens a mailbox to look at it only (`EXAMINE`, Y3).
    pub(super) async fn look_into(&self, account: &Account, folder: &str) -> Result<(Line, Opened)> {
        let mut line = self.line(account).await?;
        let wire = self.wire_name(&account.id, folder, &line)?;
        let opened = line.enter(&wire, folder, false).await?;
        Ok((line, opened))
    }

    /// Opens a mailbox to change it (`SELECT`), on the person's word (Y10, Y11).
    pub(super) async fn change_in(&self, account: &Account, folder: &str) -> Result<(Line, Opened)> {
        let mut line = self.line(account).await?;
        let wire = self.wire_name(&account.id, folder, &line)?;
        let opened = line.enter(&wire, folder, true).await?;
        Ok((line, opened))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_is_not_reached_is_said_without_the_computers_words() {
        for (held, e, words) in [
            (false, io::Error::from_raw_os_error(if cfg!(windows) { 10061 } else { 111 }), "mail.heron.example could not be reached."),
            (false, io::Error::other("failed to lookup address information: Name or service not known"), "mail.heron.example cannot be found. This computer may not be connected to the internet."),
            (true, io::Error::from(io::ErrorKind::UnexpectedEof), "The connection to mail.heron.example broke."),
            // What `Patient` says is said as it is.
            (true, io::Error::new(io::ErrorKind::TimedOut, "mail.heron.example stopped answering"), "mail.heron.example stopped answering."),
        ] {
            assert_eq!(off("mail.heron.example", held, &e).to_string(), words);
        }
        let wrong = off("mail.heron.example", false, &io::Error::other("invalid peer certificate: UnknownIssuer")).to_string();
        assert!(wrong.starts_with("mail.heron.example did not prove that it is mail.heron.example") && !wrong.contains("UnknownIssuer"), "{wrong}");
        assert_eq!(net(io::Error::from(io::ErrorKind::ConnectionReset).into()).to_string(), "The connection to the mail server broke.");
        assert_eq!(net(io::Error::other("timed out").into()).to_string(), "The mail server did not answer in time.");
    }
}
