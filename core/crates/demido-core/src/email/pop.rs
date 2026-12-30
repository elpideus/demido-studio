//! POP3 (RFC 1939), for an account whose mail is read that way (DECISIONS Y16): one mailbox, the inbox; no flags,
//! folders or labels on the server, so read and starred are kept in Demido. Reading never deletes: a message stays
//! on the server until the person deletes it, which is for good (POP3 has no trash). Only over TLS: on 995, or on 110
//! with STLS (RFC 2595). The server names each message lastingly by its UIDL; Demido gives each a number of its own,
//! kept beside it (`email_pop_ids`), so that it is listed, opened and deleted as an IMAP message is.

use std::collections::{HashMap, HashSet};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::asked::Asked;
use super::line::{Stream, start_tls, upgrade};
use super::list::{Flags, Looked, preview_of};
use super::{Account, LISTED_AGAIN, MOST_LISTED, Mail, Opened, Searched, Summary, Wire, summary_of};
use crate::{Error, Result};

/// How many lines of a message's text are read for the line a list shows of it.
const FIRST_LINES: u32 = 40;
/// Up to how many bytes a message is read whole while it is searched, and how long a search goes on.
const READ_WHOLE: u32 = 300_000;
const SEARCHES_FOR: std::time::Duration = std::time::Duration::from_secs(25);

/// A signed-in POP3 connection.
pub(super) struct Pop {
    reader: BufReader<Box<dyn Stream>>,
    host: String,
}

impl Pop {
    fn off(&self, e: std::io::Error) -> Error {
        super::line::off(&self.host, true, &e)
    }

    async fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        match self.reader.read_line(&mut line).await {
            Ok(0) => Err(Error::Net(format!("{} closed the connection.", self.host))),
            Ok(_) => Ok(line.trim_end_matches(['\r', '\n']).to_string()),
            Err(e) => Err(self.off(e)),
        }
    }

    /// A command with a one-line answer: what follows `+OK`.
    async fn command(&mut self, line: &str) -> Result<String> {
        self.reader.get_mut().write_all(format!("{line}\r\n").as_bytes()).await.map_err(|e| self.off(e))?;
        self.reader.get_mut().flush().await.map_err(|e| self.off(e))?;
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
            match self.reader.read_until(b'\n', &mut raw).await {
                Ok(0) => return Err(Error::Net(format!("{} closed the connection mid-answer.", self.host))),
                Ok(_) => {}
                Err(e) => return Err(self.off(e)),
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

    /// How large each message is, by its number in this connection.
    async fn sizes(&mut self) -> Result<HashMap<u32, u32>> {
        let list = self.many("LIST").await?;
        Ok(String::from_utf8_lossy(&list)
            .lines()
            .filter_map(|l| {
                let mut words = l.split_whitespace();
                Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
            })
            .collect())
    }

    /// A message's header, and so many lines of its text.
    pub(super) async fn beginning(&mut self, n: u32, lines: u32) -> Result<Vec<u8>> {
        self.many(&format!("TOP {n} {lines}")).await
    }

    pub(super) async fn whole(&mut self, n: u32) -> Result<Vec<u8>> {
        self.many(&format!("RETR {n}")).await
    }

    /// Marks a message to go; it goes at QUIT.
    pub(super) async fn delete(&mut self, n: u32) -> Result<()> {
        self.command(&format!("DELE {n}")).await.map(|_| ())
    }

    /// Ends the connection; what was marked to go goes now, or the server says that it did not.
    pub(super) async fn quit(mut self) -> Result<()> {
        self.command("QUIT").await.map(|_| ())
    }
}

impl Mail {
    /// Signs in to an account's POP3 server.
    pub(super) async fn pop(&self, account: &Account, password: &str) -> Result<Pop> {
        let host = account.imap_host.clone();
        let wire = self.wire(&host, account.imap_port, "pop3")?;
        let (tcp, _) = self.reach(&host, account.imap_port).await?;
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
    fn pop_ids(&self, account: &str) -> Result<HashMap<String, u32>> {
        self.db.with(|c| c.prepare("SELECT uidl, uid FROM email_pop_ids WHERE account = ?1")?.query_map([account], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32)))?.collect())
    }

    /// What the server holds, each with the number Demido gave it, the oldest first. What is no longer there is forgotten.
    async fn pop_held(&self, account: &Account, pop: &mut Pop) -> Result<Vec<(u32, String, Option<u32>)>> {
        let on_server = pop.uidl().await?;
        let mut ids = self.pop_ids(&account.id)?;
        let there: HashSet<&str> = on_server.iter().map(|(_, u)| u.as_str()).collect();
        let gone: Vec<(String, u32)> = ids.iter().filter(|(u, _)| !there.contains(u.as_str())).map(|(u, n)| (u.clone(), *n)).collect();
        for (uidl, uid) in &gone {
            self.db.with(|c| {
                c.execute("DELETE FROM email_pop_ids WHERE account = ?1 AND uidl = ?2", rusqlite::params![account.id, uidl])?;
                c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = 'INBOX' AND uid = ?2", rusqlite::params![account.id, *uid as i64])
            })?;
            ids.remove(uidl);
        }
        Ok(on_server
            .into_iter()
            .map(|(n, uidl)| {
                let uid = ids.get(&uidl).copied();
                (n, uidl, uid)
            })
            .collect())
    }

    /// Reads the beginning of a message and keeps it, under the number it has or a new one. A number is never given twice,
    /// also not when the message that had it is gone: a window that still shows that one would open or delete another.
    async fn pop_met(&self, account: &Account, pop: &mut Pop, (n, uidl, uid): &(u32, String, Option<u32>), sizes: &HashMap<u32, u32>) -> Result<u32> {
        let raw = pop.beginning(*n, FIRST_LINES).await?;
        let uid = match uid {
            Some(uid) => *uid,
            None => self.db.with(|c| {
                let tx = c.unchecked_transaction()?;
                let uid: i64 =
                    tx.query_row("SELECT max(pop_next, (SELECT coalesce(max(uid), 0) + 1 FROM email_pop_ids WHERE account = ?1)) FROM email_accounts WHERE id = ?1", [&account.id], |r| r.get(0))?;
                tx.execute("INSERT INTO email_pop_ids (account, uidl, uid) VALUES (?1, ?2, ?3)", rusqlite::params![account.id, uidl, uid])?;
                tx.execute("UPDATE email_accounts SET pop_next = ?2 WHERE id = ?1", rusqlite::params![account.id, uid + 1])?;
                tx.commit()?;
                Ok(uid as u32)
            })?,
        };
        let header = raw.windows(4).position(|w| w == b"\r\n\r\n").map_or(raw.as_slice(), |at| &raw[..at + 4]);
        let (summary, heard) = summary_of(&account.id, "INBOX", 0, uid, Flags::default(), sizes.get(n).copied().unwrap_or(raw.len() as u32), None, header);
        self.keep(&summary, &heard, false)?;
        // A mail with files is of several parts, nearly always `mixed`; what is in it is known for good once it is opened.
        let mixed = String::from_utf8_lossy(header).to_ascii_lowercase().replace("\r\n ", " ").replace("\r\n\t", " ").contains("content-type: multipart/mixed");
        let said = super::read::said_in(&raw);
        self.db.with(|c| {
            c.execute(
                "UPDATE email_messages SET has_files = ?3, preview = ?4 WHERE account = ?1 AND folder = 'INBOX' AND uid = ?2 AND text IS NULL",
                rusqlite::params![account.id, uid as i64, mixed, preview_of(&said.text)],
            )
        })?;
        Ok(uid)
    }

    /// Asks the POP3 server what it holds: the newest are listed, and of those not kept yet the header and the first lines
    /// are read (`TOP`).
    pub(super) async fn pop_look(&self, account: &Account, many: usize) -> Result<Looked> {
        let password = self.password(account).await?;
        let mut pop = self.pop(account, &password).await?;
        // POP3 numbers the oldest first.
        let held = self.pop_held(account, &mut pop).await?;
        let (listed, known) = self.known(&account.id, "INBOX")?;
        let depth = many.max(listed.min(LISTED_AGAIN)).min(held.len());
        let mut sizes = None;
        let mut now = Vec::with_capacity(depth);
        for one in &held[held.len() - depth..] {
            let uid = match one.2.filter(|uid| known.contains(uid)) {
                Some(uid) => uid,
                None => {
                    if sizes.is_none() {
                        sizes = Some(pop.sizes().await.unwrap_or_default());
                    }
                    self.pop_met(account, &mut pop, one, sizes.as_ref().unwrap_or(&HashMap::new())).await?
                }
            };
            now.push((uid, None));
        }
        let _ = pop.quit().await;
        self.list_is(&account.id, "INBOX", &now, &[], depth == held.len())?;
        // New is what stands behind the newest that was known. At the first look nothing is: all of it was there.
        let after = now.iter().rposition(|(uid, _)| known.contains(uid));
        let new: HashSet<u32> = after.map(|at| now[at + 1..].iter().map(|(uid, _)| *uid).collect()).unwrap_or_default();
        let list = self.kept_back(&account.id, "INBOX", many)?;
        let mut arrived: Vec<Summary> = list.iter().filter(|m| new.contains(&m.uid)).cloned().collect();
        if !arrived.is_empty() {
            arrived = self.by_the_rules(account, arrived).await?;
            arrived.retain(|m| !m.seen);
            return Ok(Looked { list: self.kept_back(&account.id, "INBOX", many)?, arrived });
        }
        Ok(Looked { list, arrived })
    }

    /// A search of a POP3 account, whose server has none: its mail is read through here, the newest first, as far back as
    /// it can be in the time there is. What was read is kept, so the next search looks further.
    pub(super) async fn pop_search(&self, account: &Account, asked: &Asked) -> Result<Searched> {
        let password = self.password(account).await?;
        let mut pop = self.pop(account, &password).await?;
        let held = self.pop_held(account, &mut pop).await?;
        let sizes = pop.sizes().await.unwrap_or_default();
        let (_, known) = self.known(&account.id, "INBOX")?;
        let began = std::time::Instant::now();
        let mut out = Searched { mail: Vec::new(), back_to: None, whole: true };
        for one in held.iter().rev() {
            // What is kept costs nothing to look through; what is not is read while there is time.
            let read = one.2.filter(|uid| known.contains(uid));
            let over = Self::long_enough(began, SEARCHES_FOR);
            let uid = match read {
                Some(uid) => uid,
                None if over => break,
                None => self.pop_met(account, &mut pop, one, &sizes).await?,
            };
            let Some(mut m) = self.those(&account.id, "INBOX", 0, &[uid])?.pop() else { continue };
            out.back_to = m.date.or(out.back_to);
            let kept: Option<String> =
                self.one("SELECT text FROM email_messages WHERE account = ?1 AND folder = 'INBOX' AND uid = ?2", rusqlite::params![account.id, uid as i64], |r| r.get(0))?.flatten();
            let mut text = kept.clone().unwrap_or_else(|| m.preview.clone().unwrap_or_default());
            // Its whole text, unless its header says already that it is one, or it is large.
            if kept.is_none() && !asked.fits(&m, &text) && sizes.get(&one.0).is_none_or(|s| *s <= READ_WHOLE) && !over {
                let raw = pop.whole(one.0).await?;
                let mut opened = Opened { summary: m.clone(), ..Opened::default() };
                self.keep_said(&mut opened, (raw, None)).await?;
                text = opened.text;
                m = opened.summary;
            }
            if asked.fits(&m, &text) {
                out.mail.push(m);
                if out.mail.len() >= MOST_LISTED {
                    out.whole = false;
                    break;
                }
            }
            if held.first().is_some_and(|first| first.0 == one.0) {
                out.back_to = None;
            }
        }
        if held.is_empty() {
            out.back_to = None;
        }
        let _ = pop.quit().await;
        out.mail.sort_by_key(|s| std::cmp::Reverse((s.date.unwrap_or(0), s.uid)));
        Ok(out)
    }

    /// A POP3 message, whole, by the number Demido gave it (`RETR`, which takes nothing off the server).
    pub(super) async fn pop_whole(&self, account: &Account, uid: u32) -> Result<Vec<u8>> {
        let password = self.password(account).await?;
        let mut pop = self.pop(account, &password).await?;
        let n = self.pop_number(&mut pop, &account.id, uid).await?;
        let raw = pop.whole(n).await;
        let _ = pop.quit().await;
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
        pop.quit().await?;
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
}
