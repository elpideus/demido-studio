//! What goes on with the mail while nobody looks (DECISIONS Y22, Y25, Y31): mail is sent at its time, what was put off
//! comes back, and new mail is noticed.
//!
//! **New mail** is not asked for over and over: a server that can says when some is there (`IDLE`, RFC 2177), on one quiet
//! connection for each account; the others are asked every so many minutes, as the person set it. A server that cannot be
//! reached is asked less and less often, and one that refused the sign-in not again until the person does something about
//! it: a password said wrong over and over locks accounts.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::{Account, MOST_LISTED, Mail, Summary, addresses};
use crate::{Error, Result, now_ms};

/// How often it is looked whether an account is to be asked: they have times of their own.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// How long a server is listened to before it is asked anew to say when mail is there: they let go after half an hour.
const LISTENS_FOR: Duration = Duration::from_secs(24 * 60);
/// The minutes until an account that could not be reached is asked again.
const AFTER_TROUBLE: [i64; 5] = [1, 3, 10, 30, 60];
const MINUTE: i64 = 60_000;

/// What the keeper knows of an account.
#[derive(Default)]
struct Watched {
    /// It was told by its server when mail is there; else it is asked at times.
    listening: Option<tokio::task::JoinHandle<()>>,
    next: i64,
    failed: usize,
    /// The sign-in was refused: until the account changes, or was read again by the person.
    refused: bool,
    /// The Sent folder is looked at now and then, for the conversations.
    sent_at: i64,
}

impl Drop for Watched {
    fn drop(&mut self) {
        if let Some(task) = self.listening.take() {
            task.abort();
        }
    }
}

/// Whether trouble is a sign-in that was refused, which asking again does not mend.
fn refused(e: &Error) -> bool {
    let said = e.to_string();
    said.contains("refused the sign-in") || said.contains("is no longer there. Give it again")
}

impl Mail {
    /// Sends and brings back what is due, for as long as Demido runs.
    pub async fn keep_time(self: Arc<Self>) {
        if let Err(e) = self.after_a_start() {
            tracing::error!("What was being sent when Demido ended could not be looked at: {e}");
        }
        let events = self.events.clone();
        let round = || async {
            self.bring_back()?;
            self.send_what_is_due().await?;
            self.drop_lines(None).await;
            // Until the next is due, or something changes.
            let next = self.next_due()?.map_or(60_000, |at| (at - now_ms()).clamp(0, 60_000));
            let _ = tokio::time::timeout(Duration::from_millis(next as u64), self.stirred.notified()).await;
            Ok(())
        };
        crate::jobs::kept_running("mail out", "The mail that waits to be sent", Duration::from_millis(200), events, round).await;
    }

    /// Notices new mail, for as long as Demido runs.
    pub async fn keep_looking(self: Arc<Self>) {
        let events = self.events.clone();
        let watched = Arc::new(tokio::sync::Mutex::new(HashMap::<String, Watched>::new()));
        let round = || async {
            let mut watched = watched.lock().await;
            self.look_round(&mut watched).await
        };
        crate::jobs::kept_running("mail", "The look for new mail", LOOK_EVERY, events, round).await;
    }

    async fn look_round(self: &Arc<Self>, watched: &mut HashMap<String, Watched>) -> Result<()> {
        // How often: `now` (a server that can says at once), a number of minutes, or `never`.
        let every: String = self.setting("email.check", "now".to_string());
        if every == "never" {
            watched.clear();
            return Ok(());
        }
        let minutes: i64 = every.parse().unwrap_or(5);
        let accounts = self.accounts()?;
        watched.retain(|id, _| accounts.iter().any(|a| a.id == *id));
        for account in accounts {
            let w = watched.entry(account.id.clone()).or_default();
            // The person's own look at it went well meanwhile: it is asked again.
            let problem: Option<String> = self.one("SELECT problem FROM email_accounts WHERE id = ?1", [&account.id], |r| r.get(0))?.flatten();
            if w.refused && problem.is_none() {
                (w.refused, w.failed, w.next) = (false, 0, 0);
            }
            let listens = w.listening.as_ref().is_some_and(|t| !t.is_finished());
            if every != "now" && listens {
                w.listening.take().inspect(tokio::task::JoinHandle::abort);
            }
            if w.refused || now_ms() < w.next {
                continue;
            }
            match self.look_unasked(&account).await {
                Ok(()) => {
                    (w.failed, w.next) = (0, now_ms() + if listens { 30 } else { minutes } * MINUTE);
                    if every == "now" && !listens && account.incoming == "imap" {
                        let (mail, account) = (self.clone(), account.clone());
                        w.listening = Some(tokio::spawn(async move { mail.listen(&account).await }));
                    }
                    if now_ms() - w.sent_at > 30 * MINUTE {
                        w.sent_at = now_ms();
                        if let Ok(Some(sent)) = self.folder_for(&account, "sent").await {
                            let _ = self.look(&account.id, &sent, MOST_LISTED).await;
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("The mail of an account could not be looked at: {e}");
                    w.refused = refused(&e);
                    w.next = now_ms() + AFTER_TROUBLE[w.failed.min(AFTER_TROUBLE.len() - 1)] * MINUTE;
                    w.failed += 1;
                }
            }
        }
        Ok(())
    }

    /// Looks at an account's inbox when nobody asked, and tells the person of what came, as they want it.
    async fn look_unasked(&self, account: &Account) -> Result<()> {
        if self.one("SELECT 1 FROM email_folders WHERE account = ?1 AND place >= 0", [&account.id], |_| Ok(()))?.is_none() {
            self.noted(account, self.folders(&account.id).await)?;
        }
        let looked = self.noted(
            account,
            tokio::time::timeout(super::folders::LOOK_AT_MOST, self.look(&account.id, "INBOX", MOST_LISTED)).await.unwrap_or_else(|_| Err(Error::Net(format!("{} took too long.", account.imap_host)))),
        )?;
        if looked.arrived.is_empty() {
            return Ok(());
        }
        let (told, rest) = self.worth_telling(looked.arrived)?;
        self.came(&account.id, "INBOX", &told, true)?;
        self.came(&account.id, "INBOX", &rest, false)
    }

    /// Which of the mail that came the person wants to be told of, and the rest.
    fn worth_telling(&self, arrived: Vec<Summary>) -> Result<(Vec<Summary>, Vec<Summary>)> {
        match self.setting("email.tell", "all".to_string()).as_str() {
            "none" => Ok((Vec::new(), arrived)),
            "people" => {
                let known = self.known_people()?;
                Ok(arrived.into_iter().partition(|m| addresses(&m.from).first().is_some_and(|a| known.contains(&a.to_lowercase()))))
            }
            _ => Ok((arrived, Vec::new())),
        }
    }

    /// Listens on one connection for what the server says of the inbox, and looks when it says something. Ends when the
    /// server cannot, or on trouble: then the account is asked at its times, and listened to again from there.
    async fn listen(&self, account: &Account) {
        let heard: Result<()> = async {
            let (mut line, opened) = self.look_into(account, "INBOX").await?;
            if !line.can("IDLE") {
                self.keep_line(account, line);
                // Nothing to listen to: asked at its times, and not tried again every time.
                std::future::pending::<()>().await;
                return Ok(());
            }
            // What came between the look before and now: nothing says so any more.
            let total: Option<i64> =
                self.one("SELECT total FROM email_folders WHERE account = ?1 AND name = 'INBOX' AND uid_validity = ?2", rusqlite::params![account.id, opened.validity], |r| r.get(0))?.flatten();
            if total != Some(opened.exists.into()) {
                self.look_unasked(account).await?;
            }
            loop {
                if line.wait_for_news(LISTENS_FOR).await? {
                    // What comes together is looked at together.
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    self.look_unasked(account).await?;
                }
            }
        }
        .await;
        if let Err(e) = heard {
            tracing::debug!("A mail server is no longer listened to: {e}");
        }
    }

    /// Writes down how a look at an account went, and says so when that changed.
    pub(super) fn noted<T>(&self, account: &Account, came: Result<T>) -> Result<T> {
        let problem = came.as_ref().err().map(ToString::to_string);
        let before: Option<String> = self.one("SELECT problem FROM email_accounts WHERE id = ?1", [&account.id], |r| r.get(0))?.flatten();
        self.db.with(|c| {
            c.execute("UPDATE email_accounts SET problem = ?2, checked_at = CASE WHEN ?2 IS NULL THEN ?3 ELSE checked_at END WHERE id = ?1", rusqlite::params![account.id, problem, now_ms()])
        })?;
        if problem.is_some() != before.is_some() {
            let refused = came.as_ref().err().is_some_and(refused);
            self.events.append("email.account.state", Some(&account.id), json!({ "address": account.address, "problem": problem, "refused": refused }))?;
        }
        came
    }
}
