//! Writing: a message made from what was written, and drafts, kept here with their files and in the server's Drafts
//! folder too (DECISIONS Y12 to Y16, Y28).

use base64::Engine as _;

use super::line::Line;
use super::{Account, Draft, KeptFile, MOST_FILES, Mail, OutFile, Outgoing, bracketed, quoted, uid_set};
use crate::{Error, Result, now_ms};

/// The `Message-ID` a draft is kept on the server with, the same for each copy of it: how the copy before is found.
fn draft_message_id(id: &str) -> String {
    format!("<draft-{}@demido.local>", id.trim().replace(['<', '>', '"', ' '], ""))
}

/// The people a line names, each as it is written: a comma inside a name in quotes or inside the angle brackets parts
/// nobody (`"Lovelace, Ada" <ada@example.org>`).
pub fn each(people: &str) -> Vec<String> {
    let (mut out, mut one, mut quoted, mut angle) = (Vec::new(), String::new(), false, false);
    for c in people.chars() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angle = true,
            '>' if !quoted => angle = false,
            ',' | ';' | '\n' if !quoted && !angle => {
                out.push(std::mem::take(&mut one));
                continue;
            }
            _ => {}
        }
        one.push(c);
    }
    out.push(one);
    out.into_iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect()
}

/// A person as mail is sent to them. A name with a sign in it that has a meaning in an address ("Lovelace, Ada") is
/// taken all the same, as it was picked from a list and not typed.
fn mailbox(one: &str) -> Option<lettre::message::Mailbox> {
    if let Ok(m) = one.parse() {
        return Some(m);
    }
    let (name, address) = one.strip_suffix('>')?.rsplit_once('<')?;
    let name = name.trim().trim_matches('"').replace("\\\"", "\"");
    Some(lettre::message::Mailbox::new((!name.is_empty()).then_some(name), address.trim().parse().ok()?))
}

/// The first of a list of people that is not an email address, as sending reads them; `None` when all are.
pub fn not_an_address(people: &str) -> Option<String> {
    each(people).into_iter().find(|p| mailbox(p).is_none())
}

/// A message made from what was written: from the account, to, Cc, Bcc, its thread and its files. `keep_bcc`: the Bcc
/// header stays (the copy the person keeps); else it is left out, as it must be of what is sent. `unfinished`: a
/// draft, whose addresses may not be whole yet: those that are not are left out, rather than refused.
pub(super) fn made(account: &Account, out: &Outgoing, message_id: &str, keep_bcc: bool, unfinished: bool) -> Result<lettre::Message> {
    let sent_from = match out.from.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(from) if !account.own().contains(&from.to_lowercase()) => return Err(Error::Invalid(format!("{from} is not an address of {}. Add it in the account's settings first.", account.address))),
        from => from.unwrap_or(&account.address),
    };
    let address = sent_from.parse().map_err(|_| Error::Invalid(format!("{sent_from} is not an address mail can be sent from.")))?;
    let from = lettre::message::Mailbox::new(Some(account.name.trim().to_string()).filter(|n| !n.is_empty()), address);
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
    let mut to_count = 0;
    for (line, how) in [(&out.to, "to"), (&out.cc, "cc"), (&out.bcc, "bcc")] {
        for one in each(line) {
            let mailbox = match mailbox(&one) {
                Some(m) => m,
                None if unfinished => continue,
                None => return Err(Error::Invalid(format!("\"{one}\" is not an email address."))),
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
    if to_count == 0 {
        // A draft to nobody yet still needs an envelope to be written out.
        message = message.envelope(
            lettre::address::Envelope::new(None, vec![account.address.parse().map_err(|_| Error::Invalid(format!("{} is not an address.", account.address)))?])
                .map_err(|e| Error::Invalid(e.to_string()))?,
        );
    }
    if out.files.is_empty() {
        message.header(lettre::message::header::ContentType::TEXT_PLAIN).body(out.text.clone())
    } else {
        // Its files, with it (Y13): each as its type says, the whole no larger than a mail server takes.
        let mut whole = lettre::message::MultiPart::mixed().singlepart(lettre::message::SinglePart::plain(out.text.clone()));
        let mut size = 0;
        for f in &out.files {
            let bytes = f.bytes()?;
            size += bytes.len();
            if size > MOST_FILES {
                return Err(Error::Invalid("The files are more than 25 MB together: more than a mail server takes.".into()));
            }
            let kind = lettre::message::header::ContentType::parse(f.content_type.as_deref().unwrap_or_else(|| super::type_by_name(&f.name)))
                .unwrap_or(lettre::message::header::ContentType::parse("application/octet-stream").expect("a type"));
            whole = whole.singlepart(lettre::message::Attachment::new(f.name.clone()).body(bytes, kind));
        }
        message.multipart(whole)
    }
    .map_err(|e| Error::Invalid(crate::refused::logged("The message could not be put together. Look at its addresses and at the names of its files.", &e)))
}

impl OutFile {
    fn bytes(&self) -> Result<Vec<u8>> {
        base64::engine::general_purpose::STANDARD.decode(self.base64.trim()).map_err(|_| Error::Invalid(format!("The file {} could not be read.", self.name)))
    }
}

impl Mail {
    /// The files kept for a draft or for a mail that waits to be sent.
    pub(super) fn files_of(&self, owner: &str) -> Result<Vec<OutFile>> {
        self.db.with(|c| {
            c.prepare("SELECT name, content_type, bytes FROM email_files WHERE owner = ?1 ORDER BY place")?
                .query_map([owner], |r| Ok(OutFile { name: r.get(0)?, content_type: Some(r.get(1)?), base64: base64::engine::general_purpose::STANDARD.encode(r.get_ref(2)?.as_blob()?) }))?
                .collect()
        })
    }

    /// Keeps files for a draft or a mail to be sent, in place of those kept for it before.
    pub(super) fn keep_files(&self, owner: &str, files: &[OutFile]) -> Result<()> {
        let mut read = Vec::with_capacity(files.len());
        let mut size = 0;
        for f in files {
            let bytes = f.bytes()?;
            size += bytes.len();
            if size > MOST_FILES {
                return Err(Error::Invalid("The files are more than 25 MB together: more than a mail server takes.".into()));
            }
            read.push((f.name.as_str(), f.content_type.as_deref().unwrap_or_else(|| super::type_by_name(&f.name)), bytes));
        }
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("DELETE FROM email_files WHERE owner = ?1", [owner])?;
            for (place, (name, kind, bytes)) in read.iter().enumerate() {
                tx.execute("INSERT INTO email_files (owner, place, name, content_type, bytes) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![owner, place as i64, name, kind, bytes])?;
            }
            tx.commit()
        })
    }

    pub(super) fn forget_files(&self, owner: &str) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM email_files WHERE owner = ?1", [owner]))?;
        Ok(())
    }

    /// The files kept with a draft, whole: for going on with it.
    pub fn draft_files(&self, account_id: &str, id: &str) -> Result<Vec<OutFile>> {
        if !self.drafts(account_id)?.iter().any(|d| d.id == id) {
            return Err(Error::NotFound("There is no such draft any more.".into()));
        }
        self.files_of(id)
    }

    /// The drafts of an account, kept by Demido, the newest first (Y14).
    pub fn drafts(&self, account_id: &str) -> Result<Vec<Draft>> {
        self.account(account_id)?;
        self.db.with(|c| {
            let mut files = c.prepare("SELECT name, content_type, length(bytes) FROM email_files WHERE owner = ?1 ORDER BY place")?;
            c.prepare("SELECT id, to_who, subject, text, in_reply_to, refs, updated_at, cc, bcc, answers, sent_from FROM email_drafts WHERE account = ?1 ORDER BY updated_at DESC")?
                .query_map([account_id], |r| {
                    let id: String = r.get(0)?;
                    let refs: Option<String> = r.get(5)?;
                    let answers: Option<String> = r.get(9)?;
                    let kept_files = files.query_map([&id], |f| Ok(KeptFile { name: f.get(0)?, content_type: f.get(1)?, size: f.get(2)? }))?.collect::<rusqlite::Result<_>>()?;
                    Ok(Draft {
                        id,
                        from: r.get(10)?,
                        to: r.get(1)?,
                        cc: r.get(7)?,
                        bcc: r.get(8)?,
                        subject: r.get(2)?,
                        text: r.get(3)?,
                        in_reply_to: r.get(4)?,
                        references: refs.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default(),
                        updated_at: r.get(6)?,
                        on_server: false,
                        answers: answers.and_then(|a| serde_json::from_str(&a).ok()),
                        files: None,
                        kept_files,
                    })
                })?
                .collect()
        })
    }

    /// Keeps a draft in Demido's own database: a new one, or what an earlier one became. Its files too, where they are
    /// given; else they stay as they were.
    pub(super) fn keep_draft_here(&self, account_id: &str, draft: &Draft) -> Result<Draft> {
        let id = if draft.id.trim().is_empty() { uuid::Uuid::now_v7().to_string() } else { draft.id.clone() };
        if let Some(files) = &draft.files {
            self.keep_files(&id, files)?;
        }
        let answers = draft.answers.as_ref().map(serde_json::to_string).transpose()?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_drafts (id, account, to_who, subject, text, in_reply_to, refs, updated_at, cc, bcc, answers, sent_from) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT (id) DO UPDATE SET account = excluded.account, to_who = excluded.to_who, subject = excluded.subject, text = excluded.text, in_reply_to = excluded.in_reply_to, refs = excluded.refs,
                    updated_at = excluded.updated_at, cc = excluded.cc, bcc = excluded.bcc, answers = excluded.answers, sent_from = excluded.sent_from",
                rusqlite::params![id, account_id, draft.to, draft.subject, draft.text, draft.in_reply_to, serde_json::to_string(&draft.references).unwrap_or_default(), now_ms(), draft.cc, draft.bcc, answers, draft.from],
            )
        })?;
        self.drafts(account_id)?.into_iter().find(|d| d.id == id).ok_or_else(|| Error::Other("The draft was not kept.".into()))
    }

    /// Keeps a draft. In Demido's database first; then, for IMAP, in the server's Drafts folder too (`APPEND`, marked
    /// `\\Draft`), in place of the copy kept there before, so that the person's other mail programs see it (Y16). A server
    /// with no Drafts folder keeps none: `on_server` says.
    pub async fn keep_draft(&self, account_id: &str, draft: &Draft) -> Result<Draft> {
        let account = self.account(account_id)?;
        let mut kept = self.keep_draft_here(account_id, draft)?;
        if account.incoming == "imap" {
            match self.draft_on_server(&account, &kept).await {
                Ok(on) => kept.on_server = on,
                Err(e) => tracing::warn!("A draft could not be kept on the server of the account {}: {}", account.id, super::for_the_log(&account, &e)),
            }
        }
        Ok(kept)
    }

    /// Writes a draft into the server's Drafts folder, in place of the copy kept there before (found by the
    /// `Message-ID` Demido gives each draft). `false`: the server names no Drafts folder.
    async fn draft_on_server(&self, account: &Account, draft: &Draft) -> Result<bool> {
        let Some((wire, mut line)) = self.drafts_folder(account, &draft.id).await? else { return Ok(false) };
        let out = Outgoing {
            from: Some(draft.from.clone()),
            to: draft.to.clone(),
            cc: draft.cc.clone(),
            bcc: draft.bcc.clone(),
            subject: draft.subject.clone(),
            text: draft.text.clone(),
            in_reply_to: draft.in_reply_to.clone(),
            references: draft.references.clone(),
            files: self.files_of(&draft.id)?,
            ..Outgoing::default()
        };
        // Who it is to may be unfinished in a draft: it is kept as written, to no one when none is an address yet.
        let message = made(account, &out, &draft_message_id(&draft.id), true, true)?;
        line.put(&wire, "(\\Draft \\Seen)", &message.formatted()).await?;
        self.keep_line(account, line);
        Ok(true)
    }

    /// The server's Drafts folder, opened to change it, with the copies kept there of a draft already taken out, and the
    /// server's own name for it. `None`: the server names no Drafts folder.
    async fn drafts_folder(&self, account: &Account, id: &str) -> Result<Option<(String, Line)>> {
        let Some(drafts) = self.folder_for(account, "drafts").await? else { return Ok(None) };
        let (mut line, _) = self.change_in(account, &drafts).await?;
        let found = line.search(&format!("HEADER Message-ID {}", quoted(&draft_message_id(id))?)).await?;
        if !found.is_empty() {
            line.take_out(&uid_set(&found)?).await?;
        }
        Ok(Some((self.wire_name(&account.id, &drafts, &line)?, line)))
    }

    /// Forgets a draft, and what the server's Drafts folder kept of it.
    pub async fn forget_draft(&self, account_id: &str, id: &str) -> Result<bool> {
        let account = self.account(account_id)?;
        let gone = self.forget_draft_here(account_id, id)?;
        self.forget_files(id)?;
        if account.incoming == "imap" {
            match self.drafts_folder(&account, id).await {
                Ok(Some((_, line))) => self.keep_line(&account, line),
                Ok(None) => {}
                Err(e) => tracing::warn!("A draft's copy on the server of the account {} could not be taken out: {}", account.id, super::for_the_log(&account, &e)),
            }
        }
        Ok(gone)
    }

    pub(super) fn forget_draft_here(&self, account_id: &str, id: &str) -> Result<bool> {
        Ok(self.db.with(|c| c.execute("DELETE FROM email_drafts WHERE account = ?1 AND id = ?2", rusqlite::params![account_id, id]))? > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_told_apart_by_the_commas_between_them() {
        assert_eq!(each("Ada <ada@x.org>, \"Lovelace, Ada\" <a@x.org>; bob@y.org,"), ["Ada <ada@x.org>", "\"Lovelace, Ada\" <a@x.org>", "bob@y.org"]);
        assert_eq!(mailbox("Smith (Work) <s@x.org>").unwrap().email.to_string(), "s@x.org", "a name mail programs write in quotes");
        assert_eq!(not_an_address("ada@x.org, bob"), Some("bob".into()));
        assert_eq!(not_an_address("Ann: the boss <ann@x.org>"), None);
        assert!(mailbox("<>").is_none() && mailbox("Ada <not an address>").is_none());
    }
}
