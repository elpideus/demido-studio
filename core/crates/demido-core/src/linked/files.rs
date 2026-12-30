//! What an account keeps on the disk, and when it goes. A message's file and its small picture go with the message:
//! deleted for everyone, deleted for the person, or cleared with its chat, nothing of it stays here. So does a story's.
//! Only files in the account's own folder, by the names Demido gave them: what the person saved elsewhere is theirs.
//!
//! What a stop in the middle leaves behind (a part of a file, one no message names) is looked for when Demido starts.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use sha2::Digest;

use super::Linked;
use super::more::safe;
use crate::{Error, Result, now_ms};

/// A message that goes: its chat, its id, and the name of its file, if it had one.
pub(super) type Gone = (String, String, Option<String>);

/// A file nothing names is left alone for this long: it may be on its way.
const NEW: Duration = Duration::from_secs(10 * 60);
/// How long a file added and never sent waits.
const ADDED: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Removes a file of a folder of Demido's, by its bare name.
fn remove(dir: &Path, name: &str) {
    if Path::new(name).file_name().is_none_or(|n| n != name) {
        return;
    }
    if let Err(e) = std::fs::remove_file(dir.join(name))
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("a file whose message is gone is still there: {e}");
    }
}

/// The names of a message's small picture, and of the mark that it has none.
fn thumbs(chat: &str, msg: &str) -> [String; 2] {
    let name = format!("{}-{}", safe(chat), safe(msg));
    [format!("{name}.jpg"), format!("{name}.none")]
}

/// The files of a folder that nothing was written to for some time.
fn older(dir: &Path, than: Duration) -> Vec<String> {
    let old = |e: &std::fs::DirEntry| e.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok()).is_some_and(|t| SystemTime::now().duration_since(t).is_ok_and(|age| age > than));
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(old).filter_map(|e| e.file_name().into_string().ok()).collect()
}

/// What a file is, to tell it from another of the same name and size.
pub(super) async fn digest(path: &Path) -> Result<String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let (mut sum, mut from) = (sha2::Sha256::new(), std::fs::File::open(path)?);
        let mut piece = vec![0; 256 * 1024];
        loop {
            match std::io::Read::read(&mut from, &mut piece)? {
                0 => break,
                n => sum.update(&piece[..n]),
            }
        }
        Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
    })
    .await
    .map_err(|e| Error::Other(e.to_string()))?
}

impl Linked {
    /// The files of messages that are gone, removed. One another message names stays.
    pub(super) fn files_gone(&self, id: &str, gone: &[Gone]) -> Result<()> {
        let folder = self.folder(id);
        let files: Vec<&String> = gone.iter().filter_map(|(_, _, file)| file.as_ref()).collect();
        if !files.is_empty() {
            let still: HashSet<String> = self.db.with(|c| {
                c.prepare("SELECT DISTINCT file FROM linked_messages WHERE account = ?1 AND file IN (SELECT value FROM json_each(?2))")?
                    .query_map([id, &json!(files).to_string()], |r| r.get(0))?
                    .collect()
            })?;
            files.into_iter().filter(|f| !still.contains(*f)).for_each(|f| remove(&folder.join("media"), f));
        }
        for (chat, msg, _) in gone {
            thumbs(chat, msg).iter().for_each(|t| remove(&folder.join("thumbs"), t));
        }
        // A Discord message's further files are named after it and their place (`more::part_of`).
        if self.get(id).is_ok_and(|a| a.service == "discord") {
            let theirs: Vec<String> = gone.iter().map(|(chat, msg, _)| format!("{}-{}_", safe(chat), safe(msg))).collect();
            for dir in ["media", "thumbs"].map(|d| folder.join(d)) {
                older(&dir, Duration::ZERO).iter().filter(|f| theirs.iter().any(|t| f.starts_with(t.as_str()))).for_each(|f| remove(&dir, f));
            }
        }
        Ok(())
    }

    /// The messages of a chat with what they keep on the disk: all of them, or some.
    pub(super) fn files_of(&self, id: &str, chat: &str, msgs: Option<&[String]>) -> Result<Vec<Gone>> {
        self.db.with(|c| {
            c.prepare("SELECT chat, id, file FROM linked_messages WHERE account = ?1 AND chat = ?2 AND (?3 IS NULL OR id IN (SELECT value FROM json_each(?3)))")?
                .query_map(rusqlite::params![id, chat, msgs.map(|m| json!(m).to_string())], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })
    }

    /// A message's file came, and is the message's now; unless the message went meanwhile: then the file goes too.
    pub(super) fn file_came(&self, id: &str, chat: &str, msg: &str, file: &str) -> Result<()> {
        let kept = self.db.with(|c| c.execute("UPDATE linked_messages SET file = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 0", [id, chat, msg, file]))?;
        if kept > 0 {
            return Ok(());
        }
        remove(&self.folder(id).join("media"), file);
        Err(Error::NotFound("This message was deleted.".into()))
    }

    /// One of its further files came: named after the message, which does not name it.
    pub(super) fn part_came(&self, id: &str, chat: &str, msg: &str, file: &str) -> Result<()> {
        if self.one(id, chat, msg).is_ok_and(|line| !line.deleted) {
            return Ok(());
        }
        remove(&self.folder(id).join("media"), file);
        Err(Error::NotFound("This message was deleted.".into()))
    }

    /// The same of its small picture, which the message does not name.
    pub(super) fn thumb_came(&self, id: &str, chat: &str, msg: &str) -> Result<()> {
        if self.one(id, chat, msg).is_ok_and(|line| !line.deleted) {
            return Ok(());
        }
        self.files_gone(id, &[(chat.into(), msg.into(), None)])?;
        Err(Error::NotFound("This message was deleted.".into()))
    }

    /// A story's file came, or the story went meanwhile.
    pub(super) fn story_file_came(&self, id: &str, who: &str, story: &str, file: &str) -> Result<()> {
        if self.db.with(|c| c.execute("UPDATE linked_stories SET file = ?4 WHERE account = ?1 AND who = ?2 AND id = ?3", [id, who, story, file]))? > 0 {
            return Ok(());
        }
        self.story_file_gone(id, file);
        Err(Error::NotFound("This story is gone.".into()))
    }

    pub(super) fn story_file_gone(&self, id: &str, file: &str) {
        remove(&self.folder(id).join("stories"), file);
    }

    /// A file that was added to be sent, and is not needed for it any more.
    pub(super) fn added_gone(&self, id: &str, upload: &str) {
        remove(&self.folder(id).join("outbox"), &safe(upload));
    }

    /// When Demido starts, before any account does: what no message, story or sending names goes.
    pub(super) fn left_files(&self) {
        for account in self.all().unwrap_or_default() {
            if let Err(e) = self.left_files_of(&account.id) {
                tracing::warn!("the files an account no longer needs could not be looked for: {e}");
            }
        }
    }

    fn left_files_of(&self, id: &str) -> Result<()> {
        let folder = self.folder(id);
        let names = |sql: &str| -> Result<HashSet<String>> { self.db.with(|c| c.prepare(sql)?.query_map([id], |r| r.get(0))?.collect()) };
        let sweep = |dir: &str, than: Duration, named: &dyn Fn() -> Result<HashSet<String>>| -> Result<()> {
            let (dir, mut left) = (folder.join(dir), Vec::new());
            left.extend(older(&dir, than));
            if left.is_empty() {
                return Ok(());
            }
            let named = named()?;
            left.iter().filter(|f| !named.contains(*f)).for_each(|f| remove(&dir, f));
            Ok(())
        };
        // Of each message, by its chat and its id: a further file of one is known by what it begins with.
        let parts = |dir: &str, named: HashSet<String>| -> Result<HashSet<String>> {
            let all: Vec<(String, String)> = self.db.with(|c| {
                c.prepare("SELECT chat, id FROM linked_messages WHERE account = ?1 AND deleted = 0 AND json_extract(extra, '$.more') IS NOT NULL")?
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect()
            })?;
            let theirs: Vec<String> = all.iter().map(|(chat, msg)| format!("{}-{}_", safe(chat), safe(msg))).collect();
            Ok(older(&folder.join(dir), Duration::ZERO).into_iter().filter(|f| theirs.iter().any(|t| f.starts_with(t.as_str()))).chain(named).collect())
        };
        sweep("media", NEW, &|| parts("media", names("SELECT file FROM linked_messages WHERE account = ?1 AND file IS NOT NULL")?))?;
        sweep("stories", NEW, &|| names("SELECT file FROM linked_stories WHERE account = ?1 AND file IS NOT NULL"))?;
        sweep("thumbs", NEW, &|| {
            let all: Vec<(String, String)> =
                self.db.with(|c| c.prepare("SELECT chat, id FROM linked_messages WHERE account = ?1 AND deleted = 0")?.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())?;
            parts("thumbs", all.iter().flat_map(|(chat, msg)| thumbs(chat, msg)).collect())
        })?;
        // A message that waits for its time has its file; one whose fate is not known has what it is sent again with.
        sweep("outbox", ADDED, &|| {
            let mut named: HashSet<String> = HashSet::new();
            for body in names("SELECT body FROM linked_scheduled WHERE account = ?1 AND state != 'sent'")? {
                let body: Value = serde_json::from_str(&body).unwrap_or_default();
                named.extend(body["file"]["upload"].as_str().map(safe));
            }
            for note in names("SELECT note FROM linked_sends WHERE account = ?1 AND note IS NOT NULL")? {
                let note: Value = serde_json::from_str(&note).unwrap_or_default();
                named.extend(note["path"].as_str().and_then(|p| Path::new(p).file_name()).and_then(|n| n.to_str()).map(str::to_string));
            }
            Ok(named)
        })
    }

    /// Scheduled messages that were sent a day ago are shown no more, nor kept.
    pub(super) fn sent_schedules_gone(&self) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM linked_scheduled WHERE state = 'sent' AND at < ?1", [now_ms() - 24 * 60 * 60 * 1000]))?;
        Ok(())
    }
}
