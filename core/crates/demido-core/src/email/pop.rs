//! POP3 (RFC 1939), for an account whose mail is read that way (DECISIONS Y16): one mailbox, the inbox; no flags,
//! folders or labels on the server, so read and starred are kept in Demido. Reading never deletes: a message stays
//! on the server until the person deletes it, which is for good (POP3 has no trash). Only over TLS: on 995, or on 110
//! with STLS (RFC 2595). The server names each message lastingly by its UIDL; Demido gives each a number of its own,
//! kept beside it (`email_pop_ids`), so that it is listed, opened and deleted as an IMAP message is.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::{Account, LISTED_AGAIN, MOST_LISTED, Mail, Stream, Summary, TAKES_AT_MOST, Wire, connect, start_tls, summary_of, upgrade};
use crate::{Error, Result};

/// A signed-in POP3 connection.
pub(super) struct Pop {
    reader: BufReader<Box<dyn Stream>>,
    host: String,
}

impl Pop {
    async fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        let read = tokio::time::timeout(TAKES_AT_MOST, self.reader.read_line(&mut line)).await.map_err(|_| Error::Net(format!("{} said nothing.", self.host)))?;
        match read {
            Ok(0) => Err(Error::Net(format!("{} closed the connection.", self.host))),
            Ok(_) => Ok(line.trim_end_matches(['\r', '\n']).to_string()),
            Err(e) => Err(Error::Net(format!("{} stopped answering ({e}).", self.host))),
        }
    }

    /// A command with a one-line answer: what follows `+OK`.
    async fn command(&mut self, line: &str) -> Result<String> {
        self.reader.get_mut().write_all(format!("{line}\r\n").as_bytes()).await.map_err(|e| Error::Net(format!("{} could not be written to ({e}).", self.host)))?;
        self.reader.get_mut().flush().await.map_err(|e| Error::Net(e.to_string()))?;
        let answer = self.line().await?;
        match answer.strip_prefix("+OK") {
            Some(rest) => Ok(rest.trim().to_string()),
            None => Err(Error::Invalid(format!("{} said no to {} ({}).", self.host, line.split(' ').next().unwrap_or(line), answer.trim_start_matches("-ERR").trim()))),
        }
    }

    /// A command with an answer of many lines, ended by a line with a dot alone; dots doubled at a line's start taken
    /// back (RFC 1939, 3).
    async fn many(&mut self, line: &str) -> Result<Vec<u8>> {
        self.command(line).await?;
        let mut out = Vec::new();
        loop {
            let mut raw = Vec::new();
            let read = tokio::time::timeout(TAKES_AT_MOST, self.reader.read_until(b'\n', &mut raw)).await.map_err(|_| Error::Net(format!("{} said nothing.", self.host)))?;
            match read {
                Ok(0) => return Err(Error::Net(format!("{} closed the connection mid-answer.", self.host))),
                Ok(_) => {}
                Err(e) => return Err(Error::Net(e.to_string())),
            }
            if raw == b".\r\n" || raw == b".\n" {
                return Ok(out);
            }
            out.extend_from_slice(if raw.starts_with(b"..") { &raw[1..] } else { &raw });
            if out.len() > 60 * 1024 * 1024 {
                return Err(Error::Invalid("The message is larger than Demido reads.".into()));
            }
        }
    }

    /// Each message's number in this connection and its lasting name.
    pub(super) async fn uidl(&mut self) -> Result<Vec<(u32, String)>> {
        let list = self.many("UIDL").await?;
        Ok(String::from_utf8_lossy(&list)
            .lines()
            .filter_map(|l| {
                let mut words = l.split_whitespace();
                Some((words.next()?.parse().ok()?, words.next()?.to_string()))
            })
            .collect())
    }

    pub(super) async fn headers(&mut self, n: u32) -> Result<Vec<u8>> {
        self.many(&format!("TOP {n} 0")).await
    }

    pub(super) async fn whole(&mut self, n: u32) -> Result<Vec<u8>> {
        self.many(&format!("RETR {n}")).await
    }

    /// Marks a message to go; it goes at QUIT.
    pub(super) async fn delete(&mut self, n: u32) -> Result<()> {
        self.command(&format!("DELE {n}")).await.map(|_| ())
    }

    /// Ends the connection; what was marked to go goes now.
    pub(super) async fn quit(mut self) {
        let _ = self.command("QUIT").await;
    }
}

impl Mail {
    /// Signs in to an account's POP3 server.
    pub(super) async fn pop(&self, account: &Account, password: &str) -> Result<Pop> {
        let host = account.imap_host.clone();
        let wire = self.wire(&host, account.imap_port, "pop3")?;
        let tcp = connect(&host, account.imap_port).await?;
        let (stream, greeted): (Box<dyn Stream>, bool) = match wire {
            #[cfg(any(test, debug_assertions))]
            Wire::Plain => (Box::new(tcp), false),
            Wire::Tls => (Box::new(upgrade(tcp, &host).await?), false),
            // On 110: the greeting and STLS in the clear, nothing else; no new greeting after.
            Wire::StartTls => (Box::new(upgrade(start_tls(tcp, &host, "STLS", "+OK", "-ERR").await?, &host).await?), true),
        };
        let mut pop = Pop { reader: BufReader::new(stream), host: host.clone() };
        if !greeted {
            let greeting = pop.line().await?;
            if !greeting.starts_with("+OK") {
                return Err(Error::Net(format!("{host} did not greet as a POP3 server does.")));
            }
        }
        pop.command(&format!("USER {}", account.username)).await?;
        pop.command(&format!("PASS {password}")).await.map_err(|_| Error::Invalid(format!("{host} refused the sign-in.")))?;
        Ok(pop)
    }

    /// The numbers Demido gave the messages of a POP3 account, by their lasting names.
    fn pop_ids(&self, account: &str) -> Result<std::collections::HashMap<String, u32>> {
        self.db.with(|c| c.prepare("SELECT uidl, uid FROM email_pop_ids WHERE account = ?1")?.query_map([account], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32)))?.collect())
    }

    /// Asks the POP3 server what it holds: the newest are listed, those not kept yet read by their headers only
    /// (`TOP n 0`), and what is no longer there forgotten.
    pub(super) async fn pop_refresh(&self, account: &Account, many: usize) -> Result<Vec<Summary>> {
        let password = self.password(account).await?;
        let mut pop = self.pop(account, &password).await?;
        // POP3 numbers the oldest first.
        let on_server = pop.uidl().await?;
        let mut ids = self.pop_ids(&account.id)?;
        // A number is never given twice, also not when the message that had it is gone: a window that still shows that one
        // would open or delete another.
        let next: i64 = self.db.with(|c| c.query_row("SELECT pop_next FROM email_accounts WHERE id = ?1", [&account.id], |r| r.get(0)))?;
        let mut next = (next as u32).max(ids.values().copied().max().unwrap_or(0) + 1);
        // Gone from the server: forgotten here.
        let there: std::collections::HashSet<&str> = on_server.iter().map(|(_, u)| u.as_str()).collect();
        let gone: Vec<(String, u32)> = ids.iter().filter(|(u, _)| !there.contains(u.as_str())).map(|(u, n)| (u.clone(), *n)).collect();
        for (uidl, uid) in &gone {
            self.db.with(|c| {
                c.execute("DELETE FROM email_pop_ids WHERE account = ?1 AND uidl = ?2", rusqlite::params![account.id, uidl])?;
                c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = 'INBOX' AND uid = ?2", rusqlite::params![account.id, *uid as i64])
            })?;
            ids.remove(uidl);
        }
        let (listed, known) = self.known(&account.id, "INBOX")?;
        let depth = many.max(listed.min(LISTED_AGAIN)).min(on_server.len());
        let mut now = Vec::with_capacity(depth);
        for (n, uidl) in &on_server[on_server.len() - depth..] {
            let uid = ids.get(uidl).copied().unwrap_or(next);
            if !known.contains(&uid) {
                let header = pop.headers(*n).await?;
                let (summary, heard) = summary_of(&account.id, "INBOX", uid, false, false, header.len() as u32, None, &header);
                self.db.with(|c| {
                    c.execute("INSERT OR IGNORE INTO email_pop_ids (account, uidl, uid) VALUES (?1, ?2, ?3)", rusqlite::params![account.id, uidl, uid as i64])?;
                    c.execute("UPDATE email_accounts SET pop_next = max(pop_next, ?2) WHERE id = ?1", rusqlite::params![account.id, uid as i64 + 1])
                })?;
                self.keep(&summary, 0, &heard, false)?;
                ids.insert(uidl.clone(), uid);
                next = next.max(uid + 1);
            }
            now.push((uid, None));
        }
        pop.quit().await;
        self.list_is(&account.id, "INBOX", &now, &[], depth == on_server.len())?;
        self.kept_back(&account.id, "INBOX", many)
    }

    /// A POP3 message, whole, by the number Demido gave it (`RETR`, which takes nothing off the server).
    pub(super) async fn pop_whole(&self, account: &Account, uid: u32) -> Result<Vec<u8>> {
        let password = self.password(account).await?;
        let mut pop = self.pop(account, &password).await?;
        let n = self.pop_number(&mut pop, &account.id, uid).await?;
        let raw = pop.whole(n).await;
        pop.quit().await;
        raw
    }

    /// The number a message has in this connection, from the lasting name kept for Demido's number.
    async fn pop_number(&self, pop: &mut Pop, account: &str, uid: u32) -> Result<u32> {
        let uidl = self
            .pop_ids(account)?
            .into_iter()
            .find(|(_, n)| *n == uid)
            .map(|(u, _)| u)
            .ok_or_else(|| Error::NotFound("That message is not among those Demido has listed. List the inbox again.".into()))?;
        pop.uidl().await?.into_iter().find(|(_, u)| *u == uidl).map(|(n, _)| n).ok_or_else(|| Error::NotFound("The server has no such message any more.".into()))
    }

    /// Deletes POP3 messages for good (`DELE`, done at `QUIT`): POP3 has no trash.
    pub(super) async fn pop_delete(&self, account: &Account, uids: &[u32]) -> Result<()> {
        let password = self.password(account).await?;
        let mut pop = self.pop(account, &password).await?;
        for uid in uids {
            let n = self.pop_number(&mut pop, &account.id, *uid).await?;
            pop.delete(n).await?;
        }
        pop.quit().await;
        let ids = self.pop_ids(&account.id)?;
        self.db.with(|c| {
            for uid in uids {
                c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = 'INBOX' AND uid = ?2", rusqlite::params![account.id, *uid as i64])?;
                if let Some((uidl, _)) = ids.iter().find(|(_, n)| **n == *uid) {
                    c.execute("DELETE FROM email_pop_ids WHERE account = ?1 AND uidl = ?2", rusqlite::params![account.id, uidl])?;
                }
            }
            Ok(())
        })?;
        self.events.append("email.deleted", Some(&account.id), serde_json::json!({ "folder": "INBOX", "uids": uids, "pop3": true }))?;
        Ok(())
    }

    /// A search of what is kept of an account's mail, for POP3, which has no search on the server: the words in who
    /// it is from or to, its subject, or its text once read.
    pub(super) fn search_kept(&self, account: &str, words: &str) -> Result<Vec<Summary>> {
        let like = format!("%{}%", words.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        self.db.with(|c| {
            c.prepare(
                "SELECT account, folder, uid, from_who, to_who, subject, date, seen, size, flagged, cc_who FROM email_messages
                 WHERE account = ?1 AND (from_who LIKE ?2 ESCAPE '\\' OR to_who LIKE ?2 ESCAPE '\\' OR subject LIKE ?2 ESCAPE '\\' OR coalesce(text, '') LIKE ?2 ESCAPE '\\')
                 ORDER BY coalesce(date, 0) DESC, uid DESC LIMIT ?3",
            )?
            .query_map(rusqlite::params![account, like, MOST_LISTED as i64], super::summary_row)?
            .collect()
        })
    }
}
