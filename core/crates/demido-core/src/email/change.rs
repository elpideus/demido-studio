//! What the person changes in a mailbox, on their word (DECISIONS Y10, Y11, Y16, Y28): read, starred, labels, moved,
//! deleted, and a move undone. A move says where the messages are now, so that it can be taken back, and what Demido
//! kept of them goes along.

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use super::list::changed_since;
use super::{Deleted, In, Mail, quoted, uid_set};
use crate::{Error, Result};

/// Messages moved: enough to move them back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = EmailMoved)]
pub struct Moved {
    pub from: String,
    pub to: String,
    /// The numbers they have where they are now, and that mailbox's numbering. Empty from a server that does not say:
    /// they are then found by their `Message-ID`.
    #[serde(default)]
    pub uids: Vec<u32>,
    #[serde(default)]
    pub validity: Option<i64>,
    #[serde(default)]
    pub ids: Vec<String>,
    /// How many were moved.
    pub count: usize,
}

impl Mail {
    /// The `Message-ID`s of some messages, and how many of them are not read.
    fn told_of(&self, account: &str, folder: &str, uids: &[u32]) -> Result<(Vec<String>, i64)> {
        self.db.with(|c| {
            let mut one = c.prepare("SELECT message_id, seen FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3")?;
            let (mut ids, mut unseen) = (Vec::new(), 0);
            for uid in uids {
                let mut rows = one.query(rusqlite::params![account, folder, *uid as i64])?;
                while let Some(r) = rows.next()? {
                    ids.extend(r.get::<_, Option<String>>(0)?.filter(|id| !id.is_empty()));
                    unseen += i64::from(r.get::<_, i64>(1)? == 0);
                }
            }
            Ok((ids, unseen))
        })
    }

    /// Marks messages read or unread, starred or not (Y10), one or several at once (Y16). Only when the person says so,
    /// in the window. POP3 keeps no flags on the server: they are kept in Demido.
    pub async fn set_flags(&self, account_id: &str, at: impl Into<In<'_>>, uids: &[u32], seen: Option<bool>, flagged: Option<bool>) -> Result<()> {
        let In { folder, validity } = at.into();
        let set = uid_set(uids)?;
        let account = self.account(account_id)?;
        let mut line = None;
        if account.incoming != "pop3" {
            let (l, opened) = self.change_in(&account, folder).await?;
            self.numbered_as_listed(&account.id, folder, &opened, uids, validity)?;
            line = Some(l);
        }
        for (on, flag, column) in [(seen, "\\Seen", "seen"), (flagged, "\\Flagged", "flagged")] {
            let Some(on) = on else { continue };
            if let Some(line) = line.as_mut() {
                line.store(&set, &format!("{}FLAGS.SILENT ({flag})", if on { "+" } else { "-" })).await?;
            }
            let changed = self.db.with(|c| {
                let mut n = 0;
                for uid in uids {
                    n += c.execute(
                        &format!("UPDATE email_messages SET {column} = ?4 WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND {column} != ?4"),
                        rusqlite::params![account.id, folder, *uid as i64, on as i64],
                    )?;
                }
                Ok(n as i64)
            })?;
            if column == "seen" {
                self.count_moved(&account.id, folder, if on { -changed } else { changed }, 0)?;
            }
        }
        if let Some(line) = line {
            self.keep_line(&account, line);
        }
        self.events.append("email.marked", Some(&account.id), json!({ "folder": folder, "uids": uids, "seen": seen, "flagged": flagged }))?;
        Ok(())
    }

    /// Marks a whole mailbox as read: what is listed and what is further back.
    pub async fn read_all(&self, account_id: &str, folder: &str) -> Result<()> {
        let account = self.account(account_id)?;
        if account.incoming != "pop3" {
            let (mut line, _) = self.change_in(&account, folder).await?;
            let unseen = line.search("UNSEEN").await?;
            for some in unseen.chunks(500) {
                line.store(&uid_set(some)?, "+FLAGS.SILENT (\\Seen)").await?;
            }
            self.keep_line(&account, line);
        }
        self.db.with(|c| {
            c.execute("UPDATE email_messages SET seen = 1 WHERE account = ?1 AND folder = ?2", [&account.id, folder])?;
            c.execute("UPDATE email_folders SET unseen = 0 WHERE account = ?1 AND name = ?2 AND unseen IS NOT NULL", [&account.id, folder])
        })?;
        self.events.append("email.marked", Some(&account.id), json!({ "folder": folder, "all": true, "seen": true }))?;
        Ok(())
    }

    /// Adds Gmail labels to messages and takes others off (`X-GM-LABELS`, Gmail's own IMAP; Y16), on the person's word.
    pub async fn set_labels(&self, account_id: &str, at: impl Into<In<'_>>, uids: &[u32], add: &[String], remove: &[String]) -> Result<Vec<String>> {
        let In { folder, validity } = at.into();
        let set = uid_set(uids)?;
        let account = self.account(account_id)?;
        let (mut line, opened) = self.change_in(&account, folder).await?;
        self.numbered_as_listed(&account.id, folder, &opened, uids, validity)?;
        if !line.can("X-GM-EXT-1") {
            self.keep_line(&account, line);
            return Err(Error::Invalid(format!("{} is not Gmail: labels are Gmail's. Move the message to a folder instead.", account.address)));
        }
        let written = |labels: &[String]| -> Result<String> {
            Ok(labels.iter().map(|l| if l.starts_with('\\') { Ok(l.clone()) } else { quoted(&super::names::write(l)) }).collect::<Result<Vec<_>>>()?.join(" "))
        };
        for (how, labels) in [("+X-GM-LABELS", add), ("-X-GM-LABELS", remove)] {
            if !labels.is_empty() {
                line.store(&set, &format!("{how} ({})", written(labels)?)).await?;
            }
        }
        let fetched = line.fetch(&set, "X-GM-LABELS").await?;
        self.keep_line(&account, line);
        let mut now = Vec::new();
        for f in &fetched {
            let labels = super::read::labels_in(f).unwrap_or_default();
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
    pub async fn move_message(&self, account_id: &str, at: impl Into<In<'_>>, uids: &[u32], to: &str) -> Result<Moved> {
        let In { folder, validity } = at.into();
        if folder == to {
            return Ok(Moved { from: folder.into(), to: to.into(), ..Moved::default() });
        }
        uid_set(uids)?;
        let account = self.account(account_id)?;
        let (mut line, opened) = self.change_in(&account, folder).await?;
        self.numbered_as_listed(&account.id, folder, &opened, uids, validity)?;
        let (ids, unseen) = self.told_of(&account.id, folder, uids)?;
        let wire = self.wire_name(&account.id, to, &line)?;
        let went = line.move_to(uids, &wire).await.map_err(|e| match e {
            Error::Invalid(why) => Error::Invalid(format!("It could not be moved to \"{to}\". {why}")),
            other => other,
        })?;
        self.keep_line(&account, line);
        let mut moved = Moved { from: folder.into(), to: to.into(), ids, count: uids.len(), ..Moved::default() };
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            if let Some((validity, pairs)) = &went {
                // What was kept of them goes along: their text is not asked for again. They are in no list until that
                // mailbox is looked at, as others may have come to it that Demido has not seen.
                for (from, new) in pairs {
                    tx.execute(
                        "UPDATE OR REPLACE email_messages SET folder = ?4, uid_validity = ?5, uid = ?6, place = NULL, snoozed_until = NULL, back_at = NULL WHERE account = ?1 AND folder = ?2 AND uid = ?3",
                        rusqlite::params![account.id, folder, *from as i64, to, validity, *new as i64],
                    )?;
                }
            }
            for uid in uids {
                tx.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3", rusqlite::params![account.id, folder, *uid as i64])?;
            }
            tx.commit()
        })?;
        if let Some((validity, pairs)) = went {
            moved.validity = Some(validity);
            moved.uids = pairs.into_iter().map(|(_, new)| new).collect();
            self.is_put_there(&account.id, to, validity, &moved.uids);
        }
        self.count_moved(&account.id, folder, -unseen, -(uids.len() as i64))?;
        self.count_moved(&account.id, to, unseen, uids.len() as i64)?;
        self.events.append("email.moved", Some(&account.id), json!({ "folder": folder, "uids": uids, "to": to }))?;
        Ok(moved)
    }

    /// What the person puts into the inbox is where they want it: no rule and no block moves it on, and it is no new mail
    /// (`look_at`). What came meanwhile still is.
    fn is_put_there(&self, account: &str, folder: &str, validity: i64, uids: &[u32]) {
        if folder == "INBOX" {
            self.put_there.lock().unwrap_or_else(|e| e.into_inner()).extend(uids.iter().map(|uid| (account.to_string(), validity, *uid)));
        }
    }

    /// Takes a move back: the same messages, to where they were. They are named by the numbers the server gave them where
    /// they are now, or found there by their `Message-ID`.
    pub async fn move_back(&self, account_id: &str, moved: &Moved) -> Result<Moved> {
        let account = self.account(account_id)?;
        let (mut line, opened) = self.change_in(&account, &moved.to).await?;
        let mut uids = moved.uids.clone();
        if uids.is_empty() {
            for id in moved.ids.iter().take(200) {
                uids.extend(line.search(&format!("HEADER Message-ID {}", quoted(id.trim_matches(['<', '>']))?)).await?.last().copied());
            }
        } else if moved.validity.is_some_and(|v| v != opened.validity) {
            return Err(changed_since(&moved.to));
        } else {
            // Those that are still there: one may have been moved on since, here or by another program.
            let there = line.search(&format!("UID {}", uid_set(&uids)?)).await?;
            uids.retain(|u| there.contains(u));
        }
        if uids.is_empty() {
            self.keep_line(&account, line);
            return Err(Error::NotFound(format!("What was moved is no longer in \"{}\", so it cannot be put back.", moved.to)));
        }
        let unseen = line.search(&format!("UID {} UNSEEN", uid_set(&uids)?)).await?.len() as i64;
        let wire = self.wire_name(&account.id, &moved.from, &line)?;
        let went = line.move_to(&uids, &wire).await?;
        self.keep_line(&account, line);
        let mut back = Moved { from: moved.to.clone(), to: moved.from.clone(), ids: moved.ids.clone(), count: uids.len(), ..Moved::default() };
        if let Some((validity, pairs)) = went {
            self.db.with(|c| {
                for (from, new) in &pairs {
                    c.execute(
                        "UPDATE OR REPLACE email_messages SET folder = ?4, uid_validity = ?5, uid = ?6, place = NULL WHERE account = ?1 AND folder = ?2 AND uid = ?3",
                        rusqlite::params![account.id, moved.to, *from as i64, moved.from, validity, *new as i64],
                    )?;
                }
                Ok(())
            })?;
            back.validity = Some(validity);
            back.uids = pairs.into_iter().map(|(_, new)| new).collect();
            self.is_put_there(&account.id, &moved.from, validity, &back.uids);
        }
        self.count_moved(&account.id, &moved.to, -unseen, -(uids.len() as i64))?;
        self.count_moved(&account.id, &moved.from, unseen, uids.len() as i64)?;
        // In its list again before anybody is told, and not only once that is asked for. It is back all the same where this
        // look fails.
        if let Err(e) = self.refresh(&account.id, &moved.from).await {
            tracing::warn!("A mailbox could not be looked at after mail was put back into it: {e}");
        }
        self.events.append("email.moved", Some(&account.id), json!({ "folder": moved.to, "uids": uids, "to": moved.from, "undone": true }))?;
        Ok(back)
    }

    /// Deletes messages: into the trash, from where they can be had back; from the trash, for good (Y11). POP3 has no
    /// trash: there it is for good (Y16).
    pub async fn delete_message(&self, account_id: &str, at: impl Into<In<'_>>, uids: &[u32]) -> Result<Deleted> {
        let at = at.into();
        let set = uid_set(uids)?;
        let account = self.account(account_id)?;
        if account.incoming == "pop3" {
            self.pop_delete(&account, uids).await?;
            return Ok(Deleted { moved_to: None, moved: None });
        }
        match self.folder_for(&account, "trash").await? {
            Some(trash) if trash != at.folder => {
                let moved = self.move_message(account_id, at, uids, &trash).await?;
                Ok(Deleted { moved_to: Some(trash), moved: Some(moved) })
            }
            _ => {
                let In { folder, validity } = at;
                let (mut line, opened) = self.change_in(&account, folder).await?;
                self.numbered_as_listed(&account.id, folder, &opened, uids, validity)?;
                let (_, unseen) = self.told_of(&account.id, folder, uids)?;
                line.take_out(&set).await?;
                self.keep_line(&account, line);
                self.forget_kept(&account.id, folder, uids)?;
                self.count_moved(&account.id, folder, -unseen, -(uids.len() as i64))?;
                self.events.append("email.deleted", Some(&account.id), json!({ "folder": folder, "uids": uids }))?;
                Ok(Deleted { moved_to: None, moved: None })
            }
        }
    }

    /// Empties the trash or the spam, for good: everything in it, also what is not listed. How many that were.
    pub async fn empty(&self, account_id: &str, folder: &str) -> Result<usize> {
        let account = self.account(account_id)?;
        let mut is_one = false;
        for role in ["trash", "junk"] {
            is_one |= self.folder_for(&account, role).await?.as_deref() == Some(folder);
        }
        if !is_one {
            return Err(Error::Invalid("Only the trash and the spam are emptied.".into()));
        }
        let (mut line, _) = self.change_in(&account, folder).await?;
        let all = line.search("ALL").await?;
        for some in all.chunks(500) {
            line.take_out(&uid_set(some)?).await?;
        }
        self.keep_line(&account, line);
        self.db.with(|c| {
            c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2", [&account.id, folder])?;
            c.execute("UPDATE email_folders SET unseen = 0, total = 0 WHERE account = ?1 AND name = ?2", [&account.id, folder])
        })?;
        self.events.append("email.deleted", Some(&account.id), json!({ "folder": folder, "emptied": all.len() }))?;
        Ok(all.len())
    }

    pub(super) fn forget_kept(&self, account: &str, folder: &str, uids: &[u32]) -> Result<()> {
        self.db.with(|c| {
            for uid in uids {
                c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3", rusqlite::params![account, folder, *uid as i64])?;
            }
            Ok(())
        })
    }

    /// Marks the message that was answered or passed on, as mail programs do (Y24), so that every one of the person's
    /// programs shows it. A server that keeps no such mark takes nothing from the list here.
    pub(super) async fn mark_answered(&self, answers: &super::Answers) -> Result<()> {
        let forwarded = answers.how == "forward";
        let column = if forwarded { "forwarded" } else { "answered" };
        let changed = self.db.with(|c| {
            c.execute(
                &format!("UPDATE email_messages SET {column} = 1 WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND (?4 IS NULL OR uid_validity = ?4)"),
                rusqlite::params![answers.account, answers.folder, answers.uid as i64, answers.validity],
            )
        })?;
        let account = self.account(&answers.account)?;
        if changed == 0 || account.incoming == "pop3" {
            return Ok(());
        }
        let (mut line, opened) = self.change_in(&account, &answers.folder).await?;
        self.numbered_as_listed(&account.id, &answers.folder, &opened, &[answers.uid], answers.validity)?;
        let marked = line.store(&answers.uid.to_string(), if forwarded { "+FLAGS.SILENT ($Forwarded)" } else { "+FLAGS.SILENT (\\Answered)" }).await;
        self.keep_line(&account, line);
        marked
    }
}
