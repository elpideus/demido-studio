//! The lists: which messages are in a mailbox now, what each of them says of itself before it is opened, a search of
//! them, what is put off until later, and which belong to one conversation (DECISIONS Y3, Y9, Y19, Y24 to Y26).

use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use async_imap::imap_proto::BodyStructure;
use async_imap::imap_proto::SectionPath;
use async_imap::types::Flag;
use serde_json::json;

use super::asked::Asked;
use super::line::{Line, Opened};
use super::{AT_ONCE, COLUMNS, Heard, LISTED_AGAIN, MOST_LISTED, Mail, Searched, Summary, Turn, charset, layout, summary_of, summary_row, uid_set};
use crate::{Error, Result, now_ms};

/// How much of a message's text is fetched for the line under its subject. HTML has its styles first.
const A_LINE_OF_TEXT: usize = 1500;
const A_LINE_OF_HTML: usize = 8000;
/// How many of a mailbox's messages a server is asked the make-up of at once.
const LOOKED_CLOSER: usize = 25;

/// What the server says of a message besides the message: read, starred, answered, passed on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Flags {
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub forwarded: bool,
}

pub(super) fn flags_in(f: &async_imap::types::Fetch) -> Flags {
    let mut out = Flags::default();
    for flag in f.flags() {
        match flag {
            Flag::Seen => out.seen = true,
            Flag::Flagged => out.flagged = true,
            Flag::Answered => out.answered = true,
            // The keyword mail programs share for it (Thunderbird, Apple Mail, Outlook).
            Flag::Custom(k) if k.eq_ignore_ascii_case("$Forwarded") || k.eq_ignore_ascii_case("Forwarded") => out.forwarded = true,
            _ => {}
        }
    }
    out
}

/// Where a message's text is in it, as `BODY[…]` names it, and how it is written.
#[derive(Clone, Debug, PartialEq)]
struct TextAt {
    part: Vec<u32>,
    html: bool,
    charset: Option<String>,
    encoding: String,
}

fn param<'a>(params: &'a async_imap::imap_proto::BodyParams<'_>, name: &str) -> Option<&'a str> {
    params.as_ref()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_ref())
}

/// The parts of a message that hold something: each with its place.
fn leaves<'a, 'b>(b: &'a BodyStructure<'b>, at: Vec<u32>, out: &mut Vec<(Vec<u32>, &'a BodyStructure<'b>)>) {
    match b {
        BodyStructure::Multipart { bodies, .. } => {
            for (i, inner) in bodies.iter().enumerate() {
                leaves(inner, [at.as_slice(), &[i as u32 + 1]].concat(), out);
            }
        }
        _ => out.push((if at.is_empty() { vec![1] } else { at }, b)),
    }
}

/// What a message is made of: whether files came with it, and where its text is.
fn made_of(b: &BodyStructure<'_>) -> (bool, Option<TextAt>) {
    let mut parts = Vec::new();
    leaves(b, Vec::new(), &mut parts);
    let (mut files, mut plain, mut html) = (false, None, None);
    for (at, part) in parts {
        let (common, id, encoding) = match part {
            BodyStructure::Basic { common, other, .. } | BodyStructure::Text { common, other, .. } => (common, other.id.is_some(), Some(&other.transfer_encoding)),
            BodyStructure::Message { .. } => {
                files = true;
                continue;
            }
            BodyStructure::Multipart { .. } => continue,
        };
        let (ty, sub) = (common.ty.ty.to_ascii_lowercase(), common.ty.subtype.to_ascii_lowercase());
        let attached = common.disposition.as_ref().is_some_and(|d| d.ty.eq_ignore_ascii_case("attachment"));
        let named = param(&common.ty.params, "name").is_some() || common.disposition.as_ref().is_some_and(|d| param(&d.params, "filename").is_some() || param(&d.params, "filename*").is_some());
        if ty == "text" && (sub == "plain" || sub == "html") && !attached && !named {
            let is_html = sub == "html";
            let slot = if is_html { &mut html } else { &mut plain };
            if slot.is_none() {
                use async_imap::imap_proto::ContentEncoding as E;
                let encoding = match encoding {
                    Some(E::Base64) => "base64",
                    Some(E::QuotedPrintable) => "quoted-printable",
                    _ => "8bit",
                };
                *slot = Some(TextAt { part: at, html: is_html, charset: param(&common.ty.params, "charset").map(str::to_string), encoding: encoding.into() });
            }
        } else if attached {
            files = true;
        } else {
            // A picture the text shows, and a signature that mail programs check, are not files to the reader.
            let shown = ty == "image" && id;
            let signature = matches!(sub.as_str(), "pgp-signature" | "pkcs7-signature" | "x-pkcs7-signature");
            files |= !shown && !signature && (named || ty != "text");
        }
    }
    (files, plain.or(html))
}

/// The line a list shows of a message's text: its own words, without those it answers.
pub(super) fn preview_of(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('>') || line.is_empty() {
            continue;
        }
        for word in line.split_whitespace() {
            // What newsletters fill the line with, so that nothing of their text shows in it: signs nobody sees.
            let word: String = word.chars().filter(|c| !c.is_control() && !matches!(c, '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}' | '\u{fffd}')).collect();
            if word.is_empty() || (word.len() > 6 && word.chars().all(|c| "-_=*~#.".contains(c))) {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&word);
        }
        if out.chars().count() > 200 {
            break;
        }
    }
    out.chars().take(200).collect()
}

/// The beginning of a text as it was sent, read: only so much of it came as a list shows.
fn beginning(at: &TextAt, bytes: &[u8]) -> String {
    let mut body = bytes.to_vec();
    if at.encoding == "base64" {
        // Cut anywhere: only whole groups of four can be read.
        body.retain(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
        body.truncate(body.len() / 4 * 4);
    }
    let kind = if at.html { "html" } else { "plain" };
    let charset = at.charset.as_deref().map(|c| format!("; charset=\"{}\"", c.replace(['"', '\r', '\n'], ""))).unwrap_or_default();
    let mut raw = format!("Content-Type: text/{kind}{charset}\r\nContent-Transfer-Encoding: {}\r\n\r\n", at.encoding).into_bytes();
    raw.append(&mut body);
    let Some(message) = mail_parser::MessageParser::default().parse(&raw) else { return String::new() };
    let Some(part) = message.parts().next() else { return String::new() };
    let text = charset::read(at.charset.as_deref(), at.html, None, &part.decoded());
    preview_of(&if at.html { layout::words(&text) } else { text })
}

/// What a look at a mailbox gave: its list, and what came since the look before.
pub(super) struct Looked {
    pub list: Vec<Summary>,
    pub arrived: Vec<Summary>,
}

impl Mail {
    /// The newest messages of a mailbox as it was last listed, the newest first. Nothing is asked of the server.
    pub fn kept(&self, account: &str, folder: &str) -> Result<Vec<Summary>> {
        self.kept_back(account, folder, MOST_LISTED)
    }

    /// The same, `many` of them. What a search found is not among them until the list reaches it: between it and the
    /// newest are messages Demido has not seen. Nor is what is put off until later; what came back from that is at the
    /// time it came back, however old it is.
    pub fn kept_back(&self, account: &str, folder: &str, many: usize) -> Result<Vec<Summary>> {
        let kept: Vec<Summary> = self.db.with(|c| {
            c.prepare(&format!(
                "SELECT {COLUMNS} FROM email_messages WHERE account = ?1 AND folder = ?2 AND snoozed_until IS NULL AND (place IS NOT NULL OR back_at IS NOT NULL) ORDER BY back_at IS NULL, place DESC LIMIT ?3"
            ))?
            .query_map(rusqlite::params![account, folder, many as i64], summary_row)?
            .collect()
        })?;
        // By their dates; one with none at all stands by the one that arrived before it.
        let mut before = i64::MIN;
        let mut dated: Vec<(i64, Summary)> = kept
            .into_iter()
            .rev()
            .map(|s| {
                if s.back_at.is_none() {
                    before = s.date.unwrap_or(before);
                }
                (s.back_at.unwrap_or(before), s)
            })
            .collect();
        dated.reverse();
        dated.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        Ok(dated.into_iter().map(|(_, s)| s).collect())
    }

    /// Keeps what a fetch said of a message. `flags`: what the server keeps of it (IMAP does, POP3 does not). Its text,
    /// its files and its place in the list stay as they are.
    pub(super) fn keep(&self, s: &Summary, heard: &Heard, flags: bool) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "INSERT INTO email_messages (account, folder, uid_validity, uid, from_who, to_who, subject, date, seen, size, kept_at, flagged, message_id, refs, cc_who, reply_to, answered, forwarded, thread, unsubscribe)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?18, ?19, ?20, ?21)
                 ON CONFLICT (account, folder, uid_validity, uid) DO UPDATE SET from_who = excluded.from_who, to_who = excluded.to_who, cc_who = excluded.cc_who, subject = excluded.subject,
                    date = excluded.date, message_id = excluded.message_id, refs = excluded.refs, reply_to = excluded.reply_to, thread = excluded.thread, unsubscribe = excluded.unsubscribe, head_again = 0,
                    seen = CASE WHEN ?17 THEN excluded.seen ELSE seen END, flagged = CASE WHEN ?17 THEN excluded.flagged ELSE flagged END,
                    answered = CASE WHEN ?17 THEN excluded.answered ELSE answered END, forwarded = max(forwarded, excluded.forwarded)",
                rusqlite::params![
                    s.account,
                    s.folder,
                    s.validity,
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
                    flags,
                    s.answered as i64,
                    s.forwarded as i64,
                    s.thread,
                    heard.unsubscribe
                ],
            )
        })?;
        Ok(())
    }

    /// Fetches the headers and flags of some messages of the open mailbox, by UID, and keeps them.
    async fn fetch_kept(&self, line: &mut Line, account: &str, folder: &str, validity: i64, uids: &[u32]) -> Result<Vec<Summary>> {
        let mut out = Vec::new();
        for some in uids.chunks(AT_ONCE) {
            for f in line.fetch(&uid_set(some)?, "(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER])").await? {
                // A server may also say, unasked, that a message's flags changed: that has no header with it.
                let Some(uid) = f.uid.filter(|u| some.contains(u) && (f.header().is_some() || f.size.is_some())) else { continue };
                let (summary, heard) = summary_of(account, folder, validity, uid, flags_in(&f), f.size.unwrap_or(0), f.internal_date().map(|d| d.timestamp_millis()), f.header().unwrap_or_default());
                self.keep(&summary, &heard, true)?;
                out.push(summary);
            }
        }
        out.sort_by_key(|s| std::cmp::Reverse((s.date.unwrap_or(0), s.uid)));
        Ok(out)
    }

    /// Asks what the newest messages of the open mailbox are made of, for those not known yet: whether files came with
    /// them, and the first words of their text. A list is whole without it, so trouble here is only written down.
    /// `false`: the connection cannot be used any more.
    async fn look_closer(&self, line: &mut Line, account: &str, folder: &str, validity: i64, uids: &[u32]) -> Result<bool> {
        let tell = |uid: u32, files: bool, preview: Option<&str>| {
            self.db.with(|c| {
                c.prepare_cached("UPDATE email_messages SET has_files = ?5, preview = coalesce(?6, preview) WHERE account = ?1 AND folder = ?2 AND uid_validity = ?3 AND uid = ?4")?
                    .execute(rusqlite::params![account, folder, validity, uid as i64, files as i64, preview])
            })
        };
        for some in uids.chunks(LOOKED_CLOSER) {
            let made = match line.fetch(&uid_set(some)?, "(UID BODYSTRUCTURE)").await {
                Ok(made) => made,
                Err(e) => {
                    // An answer nobody can read ends the connection. These are not asked about again.
                    tracing::warn!("What {} messages of \"{folder}\" are made of could not be read: {e}", some.len());
                    for uid in some {
                        tell(*uid, false, None)?;
                    }
                    return Ok(false);
                }
            };
            // By the part it is in and whether that is HTML: which messages have their text there, and whether with files.
            type Texts = BTreeMap<(Vec<u32>, bool), Vec<(u32, bool, TextAt)>>;
            let mut texts = Texts::new();
            for f in &made {
                let Some(uid) = f.uid else { continue };
                match f.bodystructure().map(made_of) {
                    Some((files, Some(at))) => texts.entry((at.part.clone(), at.html)).or_default().push((uid, files, at)),
                    Some((files, None)) => _ = tell(uid, files, Some(""))?,
                    None => {}
                }
            }
            for ((part, html), of) in texts {
                let name = part.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
                let most = if html { A_LINE_OF_HTML } else { A_LINE_OF_TEXT };
                let set = uid_set(&of.iter().map(|(uid, ..)| *uid).collect::<Vec<_>>())?;
                let came = match line.fetch(&set, &format!("(UID BODY.PEEK[{name}]<0.{most}>)")).await {
                    Ok(came) => came,
                    Err(e) => {
                        tracing::warn!("The first words of messages of \"{folder}\" could not be read: {e}");
                        for (uid, files, _) in &of {
                            tell(*uid, *files, None)?;
                        }
                        return Ok(false);
                    }
                };
                let path = SectionPath::Part(part, None);
                for (uid, files, at) in &of {
                    let text = came.iter().find(|f| f.uid == Some(*uid)).and_then(|f| f.section(&path)).map(|b| beginning(at, b)).unwrap_or_default();
                    tell(*uid, *files, Some(&text))?;
                }
            }
            // One the server said nothing of is not asked about again.
            self.db.with(|c| {
                for uid in some {
                    c.prepare_cached("UPDATE email_messages SET has_files = 0 WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND has_files IS NULL")?.execute(rusqlite::params![
                        account,
                        folder,
                        *uid as i64
                    ])?;
                }
                Ok(())
            })?;
        }
        Ok(true)
    }

    /// Forgets what was kept of a mailbox under another numbering than the server's now (`UIDVALIDITY`): its numbers name
    /// other messages. How many that were.
    pub(super) fn forget_other_numbering(&self, account: &str, folder: &str, validity: i64) -> Result<usize> {
        self.db.with(|c| c.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid_validity != ?3", rusqlite::params![account, folder, validity]))
    }

    /// Refuses to go by numbers that are not kept under the mailbox's numbering now, or that were given by one before it:
    /// a server that numbered it again gives them to other messages, and one of those would be opened, marked, moved or
    /// deleted. `meant`: the numbering the asker knew them by, where it says (Y27).
    pub(super) fn numbered_as_listed(&self, account: &str, folder: &str, opened: &Opened, uids: &[u32], meant: Option<i64>) -> Result<()> {
        let all_kept = meant.is_none_or(|m| m == opened.validity)
            && self.db.with(|c| {
                let mut kept = c.prepare("SELECT 1 FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND uid_validity = ?4")?;
                for uid in uids {
                    if !kept.exists(rusqlite::params![account, folder, *uid as i64, opened.validity])? {
                        return Ok(false);
                    }
                }
                Ok(true)
            })?;
        if all_kept { Ok(()) } else { Err(changed_since(folder)) }
    }

    /// One list at a time is asked for of each mailbox.
    fn one_list_at_a_time(&self, account: &str, folder: &str) -> Turn {
        self.asking.lock().unwrap_or_else(|e| e.into_inner()).entry((account.into(), folder.into())).or_default().clone()
    }

    /// How many messages a mailbox's list has now, and which of the messages kept of it need not be asked for again.
    pub(super) fn known(&self, account: &str, folder: &str) -> Result<(usize, HashSet<u32>)> {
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
    pub(super) fn list_is(&self, account: &str, folder: &str, now: &[(u32, Option<Flags>)], gone: &[u32], all: bool) -> Result<()> {
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("UPDATE email_messages SET place = NULL WHERE account = ?1 AND folder = ?2 AND place IS NOT NULL", [account, folder])?;
            for (place, (uid, flags)) in now.iter().enumerate() {
                tx.prepare_cached(
                    "UPDATE email_messages SET place = ?4, seen = coalesce(?5, seen), flagged = coalesce(?6, flagged), answered = coalesce(?7, answered), forwarded = max(forwarded, coalesce(?8, 0))
                     WHERE account = ?1 AND folder = ?2 AND uid = ?3",
                )?
                .execute(rusqlite::params![
                    account,
                    folder,
                    *uid as i64,
                    place as i64,
                    flags.map(|f| f.seen as i64),
                    flags.map(|f| f.flagged as i64),
                    flags.map(|f| f.answered as i64),
                    flags.map(|f| f.forwarded as i64)
                ])?;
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

    /// Asks the server for a mailbox's newest messages, keeps them, and gives them. Read-only: `EXAMINE`, and only the
    /// headers and the first words; nothing is marked as read.
    pub async fn refresh(&self, account_id: &str, folder: &str) -> Result<Vec<Summary>> {
        self.refresh_back(account_id, folder, MOST_LISTED).await
    }

    /// The same, `many` of them: further back than the newest.
    pub async fn refresh_back(&self, account_id: &str, folder: &str, many: usize) -> Result<Vec<Summary>> {
        let looked = self.look(account_id, folder, many).await?;
        self.came(account_id, folder, &looked.arrived, false)?;
        Ok(looked.list)
    }

    /// Says that new mail is there. `told`: it is to be told to the person, who did not look for it just now.
    pub(super) fn came(&self, account: &str, folder: &str, arrived: &[Summary], told: bool) -> Result<()> {
        if arrived.is_empty() {
            return Ok(());
        }
        let newest: Vec<_> = arrived.iter().take(3).map(|m| json!({ "from": m.from, "subject": m.subject, "uid": m.uid, "validity": m.validity })).collect();
        self.events.append("email.came", Some(account), json!({ "folder": folder, "count": arrived.len(), "newest": newest, "told": told }))?;
        Ok(())
    }

    /// Looks at a mailbox. The server is asked which its newest messages are, and those are the list: a message a search
    /// had found, one moved here from elsewhere, one deleted by another program are all right in it, whatever numbers they
    /// have. Only the headers not kept yet are fetched. New mail in the inbox goes by the person's rules first.
    pub(super) async fn look(&self, account_id: &str, folder: &str, many: usize) -> Result<Looked> {
        let before = self.unseen_in(account_id)?;
        let looked = self.look_at(account_id, folder, many).await?;
        if folder == "INBOX" && looked.arrived.is_empty() {
            self.counted(account_id, before)?;
        }
        Ok(looked)
    }

    async fn look_at(&self, account_id: &str, folder: &str, many: usize) -> Result<Looked> {
        let account = self.account(account_id)?;
        let turn = self.one_list_at_a_time(&account.id, folder);
        let _turn = turn.lock().await;
        if account.incoming == "pop3" {
            return self.pop_look(&account, many).await;
        }
        let mut line = self.line(&account).await?;
        let wire = self.wire_name(&account.id, folder, &line)?;
        let count = line.count(&wire).await?;
        let opened = line.enter(&wire, folder, false).await?;
        let validity = opened.validity;
        // A mailbox whose numbering started again: what was kept of it is about other messages now.
        self.forget_other_numbering(&account.id, folder, validity)?;
        let (listed, known) = self.known(&account.id, folder)?;
        let depth = many.max(listed.min(LISTED_AGAIN)).min(opened.exists as usize) as u32;
        let from = opened.exists - depth + 1;
        // The newest by their places in the mailbox, which is the order they arrived in; their numbers need not be.
        let mut now: Vec<(u32, u32, Flags)> = Vec::new();
        if depth > 0 {
            now = line.fetch_places(&format!("{from}:{}", opened.exists), "(UID FLAGS)").await?.iter().filter_map(|f| Some((f.message, f.uid?, flags_in(f)))).collect();
            now.sort_unstable_by_key(|(place, ..)| *place);
        }
        let mut missing: Vec<u32> = now.iter().map(|(_, uid, _)| *uid).filter(|uid| !known.contains(uid)).collect();
        // The newest first: they are kept even if the connection ends before the rest came.
        missing.reverse();
        self.fetch_kept(&mut line, &account.id, folder, validity, &missing).await?;
        // Those of the list before that are not among these: further back now, or no longer in the mailbox.
        let there: HashSet<u32> = now.iter().map(|(_, uid, _)| *uid).collect();
        let left: Vec<u32> = self.db.with(|c| {
            c.prepare("SELECT uid FROM email_messages WHERE account = ?1 AND folder = ?2 AND (place IS NOT NULL OR back_at IS NOT NULL OR snoozed_until IS NOT NULL)")?
                .query_map([&account.id, folder], |r| Ok(r.get::<_, i64>(0)? as u32))?
                .filter(|uid| !uid.as_ref().is_ok_and(|u| there.contains(u)))
                .collect()
        })?;
        let mut gone = Vec::new();
        for some in left.chunks(AT_ONCE) {
            // A server that does not say leaves them kept, out of the list.
            if let Ok(still) = line.search(&format!("UID {}", uid_set(some)?)).await {
                gone.extend(some.iter().filter(|uid| !still.contains(uid)));
            }
        }
        let list: Vec<(u32, Option<Flags>)> = now.iter().map(|(_, uid, flags)| (*uid, Some(*flags))).collect();
        self.list_is(&account.id, folder, &list, &gone, from == 1)?;
        // What the server numbered since the look before is new. At the first look nothing is: all of it was there.
        let before: Option<i64> =
            self.one("SELECT uid_next FROM email_folders WHERE account = ?1 AND name = ?2 AND uid_validity = ?3", rusqlite::params![account.id, folder, validity], |r| r.get(0))?.flatten();
        let next = count.next.map(i64::from).unwrap_or(0).max(now.iter().map(|(_, uid, _)| *uid as i64 + 1).max().unwrap_or(1));
        let unseen = count.unseen.map(i64::from).or_else(|| (from == 1).then(|| now.iter().filter(|(.., f)| !f.seen).count() as i64));
        self.db.with(|c| {
            // `place` -1: known only from being opened, not from the server's list of its mailboxes.
            c.execute(
                "INSERT INTO email_folders (account, name, wire, role, place, unseen, total, uid_validity, uid_next, counted_at) VALUES (?1, ?2, ?3, CASE WHEN ?2 = 'INBOX' THEN 'inbox' END, -1, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (account, name) DO UPDATE SET unseen = excluded.unseen, total = excluded.total, uid_validity = excluded.uid_validity, uid_next = excluded.uid_next, counted_at = excluded.counted_at",
                rusqlite::params![account.id, folder, wire, unseen, opened.exists, validity, next, now_ms()],
            )
        })?;
        // What each is made of, for those a list shows.
        let closer: Vec<u32> = self.db.with(|c| {
            c.prepare("SELECT uid FROM email_messages WHERE account = ?1 AND folder = ?2 AND place IS NOT NULL AND has_files IS NULL ORDER BY place DESC LIMIT ?3")?
                .query_map(rusqlite::params![account.id, folder, many as i64], |r| Ok(r.get::<_, i64>(0)? as u32))?
                .collect()
        })?;
        if self.look_closer(&mut line, &account.id, folder, validity, &closer).await? {
            self.keep_line(&account, line);
        }
        let mut new: HashSet<u32> = match before {
            Some(before) => now.iter().map(|(_, uid, _)| *uid).filter(|uid| *uid as i64 >= before).collect(),
            None => HashSet::new(),
        };
        if folder == "INBOX" {
            let mut put = self.put_there.lock().unwrap_or_else(|e| e.into_inner());
            new.retain(|uid| !put.contains(&(account.id.clone(), validity, *uid)));
            // One put there since this look began is for the next to see.
            put.retain(|(of, of_validity, uid)| *of != account.id || (*of_validity == validity && i64::from(*uid) >= next));
        }
        let mut arrived: Vec<Summary> = Vec::new();
        if !new.is_empty() {
            arrived = self.kept_back(&account.id, folder, new.len().max(many))?.into_iter().filter(|m| new.contains(&m.uid)).collect();
            // A conversation that goes on is not put off any longer.
            self.woken_by(&account.id, folder, &arrived)?;
            if folder == "INBOX" {
                arrived = self.by_the_rules(&account, arrived).await?;
            }
            arrived.retain(|m| !m.seen);
        }
        Ok(Looked { list: self.kept_back(&account.id, folder, many)?, arrived })
    }

    /// Searches a mailbox: the newest that match, kept like any listed.
    pub async fn search(&self, account_id: &str, folder: &str, text: &str) -> Result<Vec<Summary>> {
        self.search_far(account_id, folder, text, false).await.map(|s| s.mail)
    }

    /// The same, and how far back it looked. `everywhere`: in every mailbox of the account but the trash and the spam.
    /// On the server (`UID SEARCH`; Gmail's own search on Gmail); a POP3 account has none there, so its mail is read
    /// through here (`pop`).
    pub async fn search_far(&self, account_id: &str, folder: &str, text: &str, everywhere: bool) -> Result<Searched> {
        let asked = Asked::read(text)?;
        let account = self.account(account_id)?;
        if asked.is_empty() {
            return Ok(Searched { mail: self.kept(account_id, folder)?, back_to: None, whole: true });
        }
        if account.incoming == "pop3" {
            return self.pop_search(&account, &asked).await;
        }
        let mut line = self.line(&account).await?;
        // Gmail's own search knows more than IMAP's, in the words people know from Gmail.
        let what = if line.can("X-GM-EXT-1") {
            let words = super::quoted(text.trim())?;
            format!("{}X-GM-RAW {words}", if text.is_ascii() { "" } else { "CHARSET UTF-8 " })
        } else {
            asked.for_imap()?
        };
        let mut places = vec![folder.to_string()];
        if everywhere {
            let folders = self.folders_kept(&account.id)?;
            places = match folders.iter().find(|f| f.role.as_deref() == Some("all")) {
                Some(all) => vec![all.name.clone()],
                None => folders.into_iter().filter(|f| !matches!(f.role.as_deref(), Some("trash" | "junk" | "flagged"))).map(|f| f.name).collect(),
            };
            if places.is_empty() {
                places.push(folder.to_string());
            }
        }
        let (mut mail, mut whole) = (Vec::new(), true);
        for place in &places {
            let wire = self.wire_name(&account.id, place, &line)?;
            let opened = match line.enter(&wire, place, false).await {
                Ok(opened) => opened,
                // One of many that cannot be opened hides nothing of the others.
                Err(Error::Invalid(_)) if places.len() > 1 => continue,
                Err(e) => return Err(e),
            };
            self.forget_other_numbering(&account.id, place, opened.validity)?;
            let mut found = line.search(&what).await?;
            found.reverse();
            whole &= found.len() <= MOST_LISTED;
            found.truncate(MOST_LISTED);
            if found.is_empty() {
                continue;
            }
            self.fetch_kept(&mut line, &account.id, place, opened.validity, &found).await?;
            let closer: Vec<u32> = self.db.with(|c| {
                let mut unknown = c.prepare("SELECT 1 FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND has_files IS NULL")?;
                let mut out = Vec::new();
                for uid in &found {
                    if unknown.exists(rusqlite::params![account.id, place, *uid as i64])? {
                        out.push(*uid);
                    }
                }
                Ok(out)
            })?;
            if !self.look_closer(&mut line, &account.id, place, opened.validity, &closer).await? {
                line = self.line(&account).await?;
            }
            mail.extend(self.those(&account.id, place, opened.validity, &found)?);
        }
        self.keep_line(&account, line);
        mail.sort_by_key(|s| std::cmp::Reverse((s.date.unwrap_or(0), s.uid)));
        whole &= mail.len() <= MOST_LISTED;
        mail.truncate(MOST_LISTED);
        Ok(Searched { mail, back_to: None, whole })
    }

    /// Some messages of a mailbox, as they are kept.
    pub(super) fn those(&self, account: &str, folder: &str, validity: i64, uids: &[u32]) -> Result<Vec<Summary>> {
        self.db.with(|c| {
            let mut one = c.prepare(&format!("SELECT {COLUMNS} FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid_validity = ?3 AND uid = ?4"))?;
            let mut out = Vec::new();
            for uid in uids {
                out.extend(one.query_map(rusqlite::params![account, folder, validity, *uid as i64], summary_row)?.collect::<rusqlite::Result<Vec<_>>>()?);
            }
            Ok(out)
        })
    }

    // ----- put off until later (Y25) ---------------------------------------------------------------------------------

    /// Puts messages off: they leave the list until then, and come back at its top. Kept in Demido: the mail server, and
    /// the person's other mail programs, know nothing of it. `None`: back now.
    pub fn snooze(&self, account_id: &str, folder: &str, uids: &[u32], meant: Option<i64>, until: Option<i64>) -> Result<()> {
        let account = self.account(account_id)?;
        uid_set(uids)?;
        if until.is_some_and(|u| u <= now_ms()) {
            return Err(Error::Invalid("That moment has passed: choose one that is still to come.".into()));
        }
        let changed = self.db.with(|c| {
            let mut n = 0;
            for uid in uids {
                n += c.execute(
                    "UPDATE email_messages SET snoozed_until = ?5, back_at = CASE WHEN ?5 IS NULL THEN back_at END WHERE account = ?1 AND folder = ?2 AND uid = ?3 AND (?4 IS NULL OR uid_validity = ?4)",
                    rusqlite::params![account.id, folder, *uid as i64, meant, until],
                )?;
            }
            Ok(n)
        })?;
        if changed == 0 {
            return Err(changed_since(folder));
        }
        self.events.append("email.snoozed", Some(&account.id), json!({ "folder": folder, "uids": uids, "until": until }))?;
        self.stirred.notify_one();
        Ok(())
    }

    /// What is put off, the soonest to come back first.
    pub fn snoozed(&self, account_id: &str) -> Result<Vec<Summary>> {
        self.db.with(|c| {
            c.prepare(&format!("SELECT {COLUMNS} FROM email_messages WHERE account = ?1 AND snoozed_until IS NOT NULL ORDER BY snoozed_until, date DESC"))?
                .query_map([account_id], summary_row)?
                .collect()
        })
    }

    /// Brings back what was put off until now.
    pub(super) fn bring_back(&self) -> Result<()> {
        let now = now_ms();
        let due: Vec<Summary> =
            self.db.with(|c| c.prepare(&format!("SELECT {COLUMNS} FROM email_messages WHERE snoozed_until <= ?1 ORDER BY snoozed_until"))?.query_map([now], summary_row)?.collect())?;
        for m in due {
            self.db.with(|c| {
                c.execute(
                    "UPDATE email_messages SET snoozed_until = NULL, back_at = ?5 WHERE account = ?1 AND folder = ?2 AND uid_validity = ?3 AND uid = ?4",
                    rusqlite::params![m.account, m.folder, m.validity, m.uid as i64, now],
                )
            })?;
            self.events.append("email.back", Some(&m.account), json!({ "folder": m.folder, "uid": m.uid, "validity": m.validity, "from": m.from, "subject": m.subject }))?;
        }
        Ok(())
    }

    /// What was put off comes back when its conversation goes on.
    fn woken_by(&self, account: &str, folder: &str, arrived: &[Summary]) -> Result<()> {
        self.db.with(|c| {
            for thread in arrived.iter().filter_map(|m| m.thread.as_deref()) {
                c.execute(
                    "UPDATE email_messages SET snoozed_until = NULL, back_at = ?4 WHERE account = ?1 AND folder = ?2 AND thread = ?3 AND snoozed_until IS NOT NULL",
                    rusqlite::params![account, folder, thread, now_ms()],
                )?;
            }
            Ok(())
        })
    }

    // ----- conversations (Y26) ---------------------------------------------------------------------------------------

    /// The messages of a conversation that are known here, in whatever mailbox, the oldest first: what the person wrote in
    /// it too, from Sent. One that is in several mailboxes is there once.
    pub fn conversation(&self, account_id: &str, thread: &str) -> Result<Vec<Summary>> {
        let all: Vec<(Summary, Option<String>)> = self.db.with(|c| {
            c.prepare(&format!(
                "SELECT {COLUMNS}, message_id FROM email_messages WHERE account = ?1 AND thread = ?2 AND folder NOT IN (SELECT name FROM email_folders WHERE account = ?1 AND role IN ('trash', 'junk', 'drafts'))
                 ORDER BY upper(folder) != 'INBOX', folder IN (SELECT name FROM email_folders WHERE account = ?1 AND role = 'all'), date"
            ))?
            .query_map([account_id, thread], |r| Ok((summary_row(r)?, r.get(super::COLUMN_COUNT)?)))?
            .collect()
        })?;
        let mut seen = HashSet::new();
        let mut out: Vec<Summary> = all.into_iter().filter(|(_, id)| id.as_ref().is_none_or(|id| seen.insert(id.clone()))).map(|(m, _)| m).collect();
        out.sort_by_key(|m| (m.date.unwrap_or(0), m.uid));
        Ok(out)
    }

    /// Whether so much time went by since `from` that a search stops where it is.
    pub(super) fn long_enough(from: Instant, at_most: std::time::Duration) -> bool {
        from.elapsed() >= at_most
    }
}

/// Said when numbers are no longer those that were listed.
pub(super) fn changed_since(folder: &str) -> Error {
    Error::Invalid(format!("\"{folder}\" has changed on the mail server since it was listed. List it again first."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_a_text_is_its_own_words() {
        assert_eq!(preview_of("\n> quoted\nSee you   at six.\n----------\nAda"), "See you at six. Ada");
        assert_eq!(preview_of("\u{200b}\u{34f} \u{ad}Hello\u{feff}"), "Hello");
        assert_eq!(preview_of(&"word ".repeat(100)).chars().count(), 200);
        let at = |html, encoding: &str| TextAt { part: vec![1], html, charset: Some("utf-8".into()), encoding: encoding.into() };
        assert_eq!(beginning(&at(false, "base64"), b"SGVsbG8g\r\nd29ybGQ"), "Hello wor", "cut in the middle of a group");
        assert_eq!(beginning(&at(false, "quoted-printable"), b"Caf=C3=A9 at si="), "Caf\u{e9} at si");
        assert_eq!(beginning(&at(true, "8bit"), b"<html><head><style>p{color:red}</style></head><body><p>Hello <b>you</b></p><p>Th"), "Hello you Th");
    }
}
