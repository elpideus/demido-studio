//! Sending (DECISIONS Y5, Y22, Y28): what was written waits here with its time, goes once, and says what became of it.
//!
//! - **It waits first**: a few seconds in which it can be taken back, or until the time the person set. It is kept in
//!   the database, so it goes at its time with the window closed, and after Demido was closed: then it says that it went
//!   late. One whose time is more than a day past is held, and the person asked: its words may be of another day.
//! - **Each mail has a key of its own**, which is its `Message-ID`, made before anything is said to a server. The same
//!   key given twice is one mail, and one that has to be sent again goes with it, by which a mail server that knows it
//!   already puts it away once.
//! - **Not sent, sent, and not known are three things.** Until a server was given the text and its end, a mail has not
//!   gone. After that, a connection that breaks before the answer leaves it open: it is then looked for in Sent, where
//!   servers that keep a copy themselves have it, and Demido says "It is not known whether it went" until it is found
//!   or the person says.

use std::time::Duration;

use lettre::transport::smtp::authentication::{Credentials, DEFAULT_MECHANISMS};
use lettre::transport::smtp::client::{AsyncSmtpConnection, TlsParameters};
use lettre::transport::smtp::commands::{Data, Mail as MailFrom, Rcpt};
use lettre::transport::smtp::extension::{ClientId, Extension, MailBodyParameter, MailParameter};
use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;

use super::write::{each, made};
use super::{Account, Draft, Mail, Outgoing, Wire, addresses, is_gmail, quoted};
use crate::{Error, Result, now_ms};

const MINUTE: i64 = 60_000;
/// One that goes this long after its time says so.
const LATE: i64 = 2 * MINUTE;
/// One whose time is this long past is not sent unasked.
const TOO_LATE: i64 = 24 * 60 * MINUTE;
/// When one that could not be handed over is tried again: after so many minutes each. Then it is given up.
const AGAIN: [i64; 8] = [1, 5, 15, 30, 60, 120, 240, 480];
/// When one is looked for in Sent, after its last try: in seconds.
const LOOKED_FOR: [i64; 5] = [10, 60, 5 * 60, 30 * 60, 3 * 3600];
/// How long what was sent is remembered by its key.
const REMEMBERED: i64 = 30 * 24 * 60 * MINUTE;

/// A mail that is on its way, or did not get there.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = EmailOut)]
pub struct OutMail {
    pub id: String,
    pub account: String,
    /// The address it goes from, where that is not the account's own.
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// The names of its files.
    pub files: Vec<String>,
    /// `waiting` (its time is still to come), `sending`, `sent`, `unknown` (it is not known whether it went), `failed`, or
    /// `held` (its time passed long ago, while Demido was not running).
    pub state: String,
    pub due_at: i64,
    /// The person set this time.
    pub later: bool,
    pub made_at: i64,
    pub tries: i64,
    /// Why it did not go, or is not known to have gone.
    pub problem: Option<String>,
    /// It was looked for in Sent as often as it is, and not found there.
    pub looked: bool,
}

/// What became of a try to hand a mail to a server.
#[derive(Debug)]
enum Went {
    Sent,
    /// It has not gone. `again`: another try may do it.
    Not {
        why: String,
        again: bool,
    },
    /// The server had all of it, and its answer did not come.
    Unknown {
        why: String,
    },
}

fn no(again: bool, why: impl Into<String>) -> Went {
    Went::Not { why: why.into(), again }
}

impl Mail {
    fn out_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<OutMail> {
        let mail: Outgoing = serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default();
        let (state, looked): (String, i64) = (r.get(3)?, r.get(9)?);
        Ok(OutMail {
            id: r.get(0)?,
            account: r.get(1)?,
            from: mail.from.unwrap_or_default(),
            to: mail.to,
            cc: mail.cc,
            bcc: mail.bcc,
            subject: mail.subject,
            text: mail.text,
            files: Vec::new(),
            looked: state == "unknown" && looked as usize >= LOOKED_FOR.len(),
            state,
            due_at: r.get(4)?,
            later: r.get(5)?,
            made_at: r.get(6)?,
            tries: r.get(7)?,
            problem: r.get(8)?,
        })
    }

    /// One mail that is to go, or went.
    pub fn out(&self, id: &str) -> Result<OutMail> {
        let mut out = self
            .one("SELECT id, account, mail, state, due_at, later, made_at, tries, problem, looked FROM email_outbox WHERE id = ?1", [id], Self::out_row)?
            .ok_or_else(|| Error::NotFound("That message is not waiting to be sent any more.".into()))?;
        out.files = self.names_of_files(id)?;
        Ok(out)
    }

    fn names_of_files(&self, owner: &str) -> Result<Vec<String>> {
        self.db.with(|c| c.prepare("SELECT name FROM email_files WHERE owner = ?1 ORDER BY place")?.query_map([owner], |r| r.get(0))?.collect())
    }

    /// What is still to go, or did not get there, of every account: the next to go first.
    pub fn outbox(&self) -> Result<Vec<OutMail>> {
        let mut all: Vec<OutMail> = self.db.with(|c| {
            c.prepare("SELECT id, account, mail, state, due_at, later, made_at, tries, problem, looked FROM email_outbox WHERE state != 'sent' ORDER BY due_at, made_at")?
                .query_map([], Self::out_row)?
                .collect()
        })?;
        for m in &mut all {
            m.files = self.names_of_files(&m.id)?;
        }
        Ok(all)
    }

    fn told_out(&self, id: &str) -> Result<OutMail> {
        let out = self.out(id)?;
        self.events.append(
            "email.out",
            Some(&out.account),
            json!({ "id": id, "state": out.state, "to": out.to, "subject": out.subject, "due_at": out.due_at, "later": out.later, "problem": out.problem }),
        )?;
        self.stirred.notify_one();
        Ok(out)
    }

    /// Takes a mail to be sent: at the time it has (`Outgoing::at`), or in `wait` from now, in which it can be taken
    /// back. Wrong addresses and files too large are said at once. The same key again is the same mail.
    pub fn put_out(&self, account_id: &str, out: &Outgoing, wait: Duration) -> Result<OutMail> {
        self.put_as(account_id, out, wait, "waiting")
    }

    fn put_as(&self, account_id: &str, out: &Outgoing, wait: Duration, state: &str) -> Result<OutMail> {
        let account = self.account(account_id)?;
        let id = match out.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) if k.len() <= 64 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => k.to_string(),
            Some(_) => return Err(Error::Invalid("A mail's key is letters, digits and dashes.".into())),
            None => uuid::Uuid::now_v7().simple().to_string(),
        };
        if let Ok(there) = self.out(&id) {
            return Ok(there);
        }
        let now = now_ms();
        let later = out.at.is_some();
        let due = match out.at {
            Some(at) if at <= now => return Err(Error::Invalid("That moment has passed: choose one that is still to come.".into())),
            Some(at) if at > now + 366 * 24 * 60 * MINUTE => return Err(Error::Invalid("Choose a time within a year from now.".into())),
            Some(at) => at,
            None => now + wait.as_millis() as i64,
        };
        let message_id = format!("<{id}@{}>", account.address.rsplit('@').next().unwrap_or("demido.local"));
        made(&account, out, &message_id, false, false)?;
        self.keep_files(&id, &out.files)?;
        let mail = Outgoing { files: Vec::new(), key: None, at: None, ..out.clone() };
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_outbox (id, account, message_id, mail, state, due_at, later, made_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![id, account.id, message_id, serde_json::to_string(&mail).unwrap_or_default(), state, due, later, now],
            )
        })?;
        // What was a draft is this now; its copy on the server goes once this went.
        if let Some(draft) = out.draft.as_deref().filter(|d| !d.is_empty()) {
            self.forget_draft_here(&account.id, draft)?;
            self.forget_files(draft)?;
        }
        self.told_out(&id)
    }

    /// Takes a mail back that has not gone, or is not known to have: it is a draft again, with its files.
    pub fn take_back(&self, id: &str) -> Result<Draft> {
        let mail = self.out(id)?;
        // Taken before anything else, so that it does not go meanwhile.
        let taken = self.db.with(|c| c.execute("UPDATE email_outbox SET state = 'held' WHERE id = ?1 AND state IN ('waiting', 'failed', 'held', 'unknown')", [id]))?;
        if taken == 0 {
            return Err(Error::Invalid(if mail.state == "sent" { "It has gone already.".into() } else { "It is going out this moment, and cannot be taken back.".into() }));
        }
        let out = self.written(id)?;
        let draft = Draft {
            id: out.draft.clone().unwrap_or_default(),
            from: out.from.unwrap_or_default(),
            to: out.to,
            cc: out.cc,
            bcc: out.bcc,
            subject: out.subject,
            text: out.text,
            in_reply_to: out.in_reply_to,
            references: out.references,
            answers: out.answers,
            files: Some(out.files),
            ..Draft::default()
        };
        let draft = self.keep_draft_here(&mail.account, &draft)?;
        self.db.with(|c| c.execute("DELETE FROM email_outbox WHERE id = ?1", [id]))?;
        self.forget_files(id)?;
        self.events.append("email.out", Some(&mail.account), json!({ "id": id, "state": "taken back", "to": mail.to, "subject": mail.subject }))?;
        self.stirred.notify_one();
        Ok(draft)
    }

    /// Sends one now, or at another time, whatever it waited for. One that is not known to have gone is sent again under
    /// the same `Message-ID`, on the person's word.
    pub fn send_at(&self, id: &str, at: Option<i64>) -> Result<OutMail> {
        let now = now_ms();
        if at.is_some_and(|at| at <= now) {
            return Err(Error::Invalid("That moment has passed: choose one that is still to come.".into()));
        }
        let changed = self.db.with(|c| {
            c.execute(
                "UPDATE email_outbox SET state = 'waiting', due_at = ?2, later = ?3, late = 0, tries = 0, looked = 0, problem = NULL WHERE id = ?1 AND state IN ('waiting', 'failed', 'held', 'unknown')",
                rusqlite::params![id, at.unwrap_or(now), at.is_some()],
            )
        })?;
        if changed == 0 {
            self.out(id)?;
            return Err(Error::Invalid("It is going out this moment, or has gone.".into()));
        }
        self.told_out(id)
    }

    /// The person says that one went, which Demido did not know.
    pub async fn it_went(&self, id: &str) -> Result<()> {
        let taken = self.db.with(|c| c.execute("UPDATE email_outbox SET state = 'sending' WHERE id = ?1 AND state = 'unknown'", [id]))?;
        if taken == 0 {
            return Err(Error::Invalid("Only a message that is not known to have gone can be said to have.".into()));
        }
        self.after_sent(id, false).await
    }

    /// What was written, with its files.
    fn written(&self, id: &str) -> Result<Outgoing> {
        let mail: String = self.one("SELECT mail FROM email_outbox WHERE id = ?1", [id], |r| r.get(0))?.ok_or_else(|| Error::NotFound("That message is not waiting to be sent any more.".into()))?;
        Ok(Outgoing { files: self.files_of(id)?, ..serde_json::from_str(&mail)? })
    }

    /// Sends a message now and waits for what becomes of it: for a model and a schedule, whose asking came before (Y5).
    /// One that did not go is not tried again behind their backs. One of which nobody knows says so.
    pub async fn send(&self, account_id: &str, out: &Outgoing) -> Result<()> {
        let id = self.put_as(account_id, out, Duration::ZERO, "sending")?.id;
        match self.hand_over(&id).await? {
            Went::Sent => self.after_sent(&id, false).await,
            Went::Not { why, .. } => {
                self.db.with(|c| c.execute("DELETE FROM email_outbox WHERE id = ?1", [&id]))?;
                self.forget_files(&id)?;
                Err(Error::Net(format!("The message was not sent: {why}")))
            }
            Went::Unknown { why } => {
                self.not_known(&id, &why)?;
                Err(Error::Net(format!("It is not known whether the message went. {why} It is not sent again by itself, as it would then come twice: the Email screen says what became of it.")))
            }
        }
    }

    /// Hands one over that was claimed (`sending`).
    async fn hand_over(&self, id: &str) -> Result<Went> {
        let (account, message_id): (String, String) = self
            .one("SELECT account, message_id FROM email_outbox WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .ok_or_else(|| Error::NotFound("That message is not waiting to be sent any more.".into()))?;
        self.db.with(|c| c.execute("UPDATE email_outbox SET tried_at = ?2, tries = tries + 1 WHERE id = ?1", rusqlite::params![id, now_ms()]))?;
        let account = self.account(&account)?;
        let message = match made(&account, &self.written(id)?, &message_id, false, false) {
            Ok(m) => m,
            Err(e) => return Ok(no(false, e.to_string())),
        };
        let password = match self.password(&account).await {
            Ok(p) => p,
            // The keyring is often locked for a while after the computer starts: that is no reason to give a mail up.
            Err(e) => return Ok(no(matches!(e, Error::Locked(_) | Error::Keyring(_)), e.to_string())),
        };
        Ok(self.deliver(&account, password, &message).await)
    }

    /// Speaks to the account's SMTP server, step by step: what broke before the text's end was said has not gone, what
    /// broke after it is not known (RFC 5321, 4.2.5).
    async fn deliver(&self, account: &Account, password: String, message: &lettre::Message) -> Went {
        let host = account.smtp_host.as_str();
        let wire = match self.wire(host, account.smtp_port, "smtp") {
            Ok(w) => w,
            Err(e) => return no(false, e.to_string()),
        };
        let tls = || TlsParameters::builder(host.to_string()).build_rustls();
        let (now, then) = match wire {
            Wire::Tls => (tls().map(Some), None),
            Wire::StartTls => (Ok(None), Some(tls())),
            #[cfg(any(test, debug_assertions))]
            Wire::Plain => (Ok(None), None),
        };
        // A server's no: for good, or only for now (4xx, and whatever is about the connection).
        // What lettre says of it goes to the log, without the server's name (F45).
        let told = |words: String, e: &lettre::transport::smtp::Error| {
            tracing::info!("a mail server and a message being sent: {}", crate::refused::whole(e).replace(host, "it"));
            words
        };
        // Its own words after "said no", where it said some.
        let words = |e: &lettre::transport::smtp::Error| match std::error::Error::source(e).map(|said| said.to_string()) {
            Some(said) if !said.trim().is_empty() => format!(": {}.", said.trim().trim_end_matches('.')),
            _ => ".".to_string(),
        };
        let refused = |e: lettre::transport::smtp::Error| {
            if e.is_permanent() {
                no(false, format!("{host} said no{}", words(&e)))
            } else if e.is_transient() {
                no(true, format!("{host} does not take it now{}", words(&e)))
            } else if e.is_client() {
                // What lettre itself finds: a server that offers no way to sign in that it knows, or no TLS.
                no(false, told(format!("{host} does not offer what Demido needs to send mail through it: TLS, and a way to sign in with a password."), &e))
            } else {
                no(true, super::line::off(host, false, &e).to_string())
            }
        };
        let silent = || no(true, format!("{host} stopped answering."));
        let hello = ClientId::default();
        let wait = self.patience;
        macro_rules! step {
            ($what:expr) => {
                match tokio::time::timeout(wait, $what).await {
                    Err(_) => return silent(),
                    Ok(Err(e)) => return refused(e),
                    Ok(Ok(v)) => v,
                }
            };
        }
        let now = match now {
            Ok(n) => n,
            Err(e) => return no(false, crate::refused::logged(super::line::NO_TLS, &e)),
        };
        let mut line = step!(AsyncSmtpConnection::connect_tokio1((host, account.smtp_port), Some(wait), &hello, now, None));
        if let Some(tls) = then {
            let Ok(tls) = tls else { return no(false, super::line::NO_TLS) };
            step!(line.starttls(tls, &hello));
        }
        match tokio::time::timeout(wait, line.auth(DEFAULT_MECHANISMS, &Credentials::new(account.username.clone(), password))).await {
            Err(_) => return silent(),
            Ok(Err(e)) if e.is_permanent() => return no(false, format!("{host} refused the sign-in{}", words(&e))),
            Ok(Err(e)) => return refused(e),
            Ok(Ok(_)) => {}
        }
        let envelope = message.envelope();
        let text = message.formatted();
        let mut how = Vec::new();
        if !text.is_ascii() {
            how.push(MailParameter::Body(MailBodyParameter::EightBitMime));
        }
        if envelope.from().into_iter().chain(envelope.to()).any(|a| !a.to_string().is_ascii()) {
            if !line.server_info().supports_feature(Extension::SmtpUtfEight) {
                return no(false, format!("{host} does not take addresses with letters outside a to z."));
            }
            how.push(MailParameter::SmtpUtfEight);
        }
        step!(line.command(MailFrom::new(envelope.from().cloned(), how)));
        for to in envelope.to() {
            match tokio::time::timeout(wait, line.command(Rcpt::new(to.clone(), vec![]))).await {
                Err(_) => return silent(),
                Ok(Err(e)) if e.is_permanent() => return no(false, format!("{host} does not take mail for {to}{} Nobody got it.", words(&e))),
                Ok(Err(e)) => return refused(e),
                Ok(Ok(_)) => {}
            }
        }
        step!(line.command(Data));
        // Time for the whole text on a slow line, and then for the server to put it away, which may take it minutes.
        let most = wait * 10 + Duration::from_secs(text.len() as u64 / 20_000);
        let went = match tokio::time::timeout(most, line.message(&text)).await {
            Ok(Ok(_)) => Went::Sent,
            // It answered, and its answer is no.
            Ok(Err(e)) if e.is_permanent() || e.is_transient() => refused(e),
            Ok(Err(e)) => Went::Unknown { why: told(format!("The connection to {host} broke off after the message was handed over, before its answer came."), &e) },
            Err(_) => Went::Unknown { why: format!("{host} had the message and did not answer.") },
        };
        if matches!(went, Went::Sent) {
            let _ = tokio::time::timeout(Duration::from_secs(2), line.quit()).await;
        }
        went
    }

    /// Writes down that nobody knows whether one went.
    fn not_known(&self, id: &str, why: &str) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE email_outbox SET state = 'unknown', looked = 0, problem = ?2 WHERE id = ?1", [id, why]))?;
        self.told_out(id).map(|_| ())
    }

    /// What follows once a mail went: a copy in the server's Sent folder, where the server keeps none itself (Gmail does,
    /// Y16), the draft it was gone, the message it answers marked. None of it can make the mail unsent.
    async fn after_sent(&self, id: &str, copied: bool) -> Result<()> {
        let mail = self.written(id)?;
        let (account, message_id, late, due): (String, String, bool, i64) =
            self.one("SELECT account, message_id, late, due_at FROM email_outbox WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.unwrap_or_default();
        let account = self.account(&account)?;
        // Said to be sent before anything else is done: whatever happens next, it is not sent again.
        self.db.with(|c| c.execute("UPDATE email_outbox SET state = 'sent', problem = NULL WHERE id = ?1", [id]))?;
        self.written_to(&mail)?;
        let mut kept = None;
        if account.incoming == "imap" && !is_gmail(&account) && !copied {
            // The copy the person keeps shows whom they sent it to without the others seeing (Bcc), as mail programs do.
            match self.keep_sent(&account, &made(&account, &mail, &message_id, true, false)?).await {
                Ok(folder) => kept = folder,
                Err(e) => tracing::warn!("The copy of a message sent could not be kept on the server of the account {}: {}", account.id, super::for_the_log(&account, &e)),
            }
        }
        if let Some(draft) = mail.draft.as_deref().filter(|d| !d.is_empty()) {
            let _ = self.forget_draft(&account.id, draft).await;
        }
        if let Some(answers) = &mail.answers
            && let Err(e) = self.mark_answered(answers).await
        {
            tracing::warn!("The message that was answered could not be marked so: {e}");
        }
        self.db.with(|c| c.execute("UPDATE email_outbox SET mail = '{}' WHERE id = ?1", [id]))?;
        self.forget_files(id)?;
        self.events.append(
            "email.sent",
            Some(&account.id),
            json!({ "id": id, "to": mail.to, "cc": mail.cc, "bcc": !mail.bcc.trim().is_empty(), "subject": mail.subject, "characters": mail.text.chars().count(), "files": mail.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), "reply": mail.in_reply_to.is_some(), "copy_kept_in": kept, "late": late, "due_at": due }),
        )?;
        Ok(())
    }

    /// A message sent, kept in the server's Sent folder, marked read. `None`: the server names no Sent folder.
    async fn keep_sent(&self, account: &Account, message: &lettre::Message) -> Result<Option<String>> {
        let Some(sent) = self.folder_for(account, "sent").await? else { return Ok(None) };
        let mut line = self.line(account).await?;
        let wire = self.wire_name(&account.id, &sent, &line)?;
        line.put(&wire, "(\\Seen)", &message.formatted()).await?;
        self.keep_line(account, line);
        Ok(Some(sent))
    }

    /// Whether a mail is in Sent, where a server keeps what goes through it, or came back to the person themself.
    async fn is_in_sent(&self, account: &Account, message_id: &str) -> Result<bool> {
        if account.incoming == "pop3" {
            return Ok(false);
        }
        let mut line = self.line(account).await?;
        for role in ["sent", "all", "inbox"] {
            let Some(folder) = self.folder_for(account, role).await? else { continue };
            let wire = self.wire_name(&account.id, &folder, &line)?;
            line.enter(&wire, &folder, false).await?;
            if !line.search(&format!("HEADER Message-ID {}", quoted(message_id.trim_matches(['<', '>']))?)).await?.is_empty() {
                self.keep_line(account, line);
                return Ok(true);
            }
        }
        self.keep_line(account, line);
        Ok(false)
    }

    // ----- what is done as time goes by (`keeper`) --------------------------------------------------------------------

    /// What was going out when Demido ended: nobody knows whether it went.
    pub(super) fn after_a_start(&self) -> Result<()> {
        let cut: Vec<String> = self.db.with(|c| c.prepare("SELECT id FROM email_outbox WHERE state = 'sending'")?.query_map([], |r| r.get(0))?.collect())?;
        for id in cut {
            self.not_known(&id, "Demido was closed while it was being sent.")?;
        }
        self.db.with(|c| {
            c.execute("DELETE FROM email_outbox WHERE state = 'sent' AND due_at < ?1", [now_ms() - REMEMBERED])?;
            // Files of what is no longer there.
            c.execute("DELETE FROM email_files WHERE owner NOT IN (SELECT id FROM email_outbox) AND owner NOT IN (SELECT id FROM email_drafts)", [])
        })?;
        Ok(())
    }

    /// When the next thing is to be done: a mail to go, one to look for, one put off to come back.
    pub(super) fn next_due(&self) -> Result<Option<i64>> {
        let mut next: Vec<i64> = self.one("SELECT min(due_at) FROM email_outbox WHERE state = 'waiting'", [], |r| r.get::<_, Option<i64>>(0))?.flatten().into_iter().collect();
        next.extend(self.one("SELECT min(snoozed_until) FROM email_messages WHERE snoozed_until IS NOT NULL", [], |r| r.get::<_, Option<i64>>(0))?.flatten());
        next.extend(self.looked_for_at()?.into_iter().map(|(_, at)| at));
        Ok(next.into_iter().min())
    }

    /// The mails nobody knows of, and when each is looked for next.
    fn looked_for_at(&self) -> Result<Vec<(String, i64)>> {
        let all: Vec<(String, i64, i64)> = self
            .db
            .with(|c| c.prepare("SELECT id, coalesce(tried_at, made_at), looked FROM email_outbox WHERE state = 'unknown'")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())?;
        Ok(all.into_iter().filter_map(|(id, tried, looked)| LOOKED_FOR.get(looked as usize).map(|s| (id, tried + s * 1000))).collect())
    }

    /// Sends what is due, and looks for what nobody knows of.
    pub(super) async fn send_what_is_due(&self) -> Result<()> {
        let now = now_ms();
        let due: Vec<(String, i64, i64)> = self.db.with(|c| {
            c.prepare("SELECT id, due_at, tries FROM email_outbox WHERE state = 'waiting' AND due_at <= ?1 ORDER BY due_at")?.query_map([now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
        })?;
        for (id, due_at, tries) in due {
            let past = now - due_at;
            if tries == 0 && past > TOO_LATE {
                self.db.with(|c| {
                    c.execute(
                        "UPDATE email_outbox SET state = 'held', problem = 'Demido was not running at its time, more than a day ago, so it was not sent.' WHERE id = ?1 AND state = 'waiting'",
                        [&id],
                    )
                })?;
                self.told_out(&id)?;
                continue;
            }
            let late = tries == 0 && past > LATE;
            let claimed = self.db.with(|c| c.execute("UPDATE email_outbox SET state = 'sending', late = max(late, ?2) WHERE id = ?1 AND state = 'waiting'", rusqlite::params![id, late]))?;
            if claimed == 0 {
                continue;
            }
            self.told_out(&id)?;
            match self.hand_over(&id).await? {
                Went::Sent => self.after_sent(&id, false).await?,
                Went::Unknown { why } => self.not_known(&id, &why)?,
                Went::Not { why, again } => {
                    let next = again.then(|| AGAIN.get(tries as usize)).flatten().map(|m| now_ms() + m * MINUTE);
                    self.db.with(|c| {
                        c.execute(
                            "UPDATE email_outbox SET state = CASE WHEN ?3 IS NULL THEN 'failed' ELSE 'waiting' END, due_at = coalesce(?3, due_at), problem = ?2 WHERE id = ?1",
                            rusqlite::params![id, why, next],
                        )
                    })?;
                    self.told_out(&id)?;
                }
            }
        }
        for (id, at) in self.looked_for_at()? {
            if at > now_ms() {
                continue;
            }
            let (account, message_id): (String, String) = self.one("SELECT account, message_id FROM email_outbox WHERE id = ?1", [&id], |r| Ok((r.get(0)?, r.get(1)?)))?.unwrap_or_default();
            let Ok(account) = self.account(&account) else { continue };
            let found = self.is_in_sent(&account, &message_id).await.unwrap_or_else(|e| {
                tracing::warn!("A mail could not be looked for in Sent: {e}");
                false
            });
            // The person may have said what became of it meanwhile.
            let still = self.db.with(|c| {
                c.execute("UPDATE email_outbox SET looked = looked + 1, state = CASE WHEN ?2 THEN 'sending' ELSE state END WHERE id = ?1 AND state = 'unknown'", rusqlite::params![id, found])
            })?;
            if found && still > 0 {
                self.after_sent(&id, true).await?;
            } else if still > 0 {
                self.told_out(&id)?;
            }
        }
        Ok(())
    }

    /// Remembers whom the person writes to, for the next time they write an address.
    fn written_to(&self, mail: &Outgoing) -> Result<()> {
        let now = now_ms();
        self.db.with(|c| {
            for one in [&mail.to, &mail.cc, &mail.bcc].into_iter().flat_map(|line| each(line)) {
                let Some(address) = addresses(&one).into_iter().next().map(|a| a.to_lowercase()) else { continue };
                let name = one.split_once('<').map(|(n, _)| n.trim().trim_matches('"').trim().to_string()).unwrap_or_default();
                c.execute(
                    "INSERT INTO email_people (address, name, written, last_at) VALUES (?1, ?2, 1, ?3)
                     ON CONFLICT (address) DO UPDATE SET written = written + 1, last_at = excluded.last_at, name = CASE WHEN name = '' THEN excluded.name ELSE name END",
                    rusqlite::params![address, name, now],
                )?;
            }
            Ok(())
        })
    }
}
