//! A message opened: its text, its own layout, its files, and the whole of it as it was sent (DECISIONS Y3, Y13, Y27,
//! Y29). It is fetched once, without being marked read, and kept.

use std::collections::BTreeMap;

use base64::Engine as _;

use super::list::{changed_since, preview_of};
use super::{Account, COLUMNS, In, MOST_TEXT, Mail, Opened, Summary, charset, is_gmail, people, summary_row};
use crate::{Error, Result};

/// How much of a mail's own HTML is kept, and of the pictures that came with it.
const MOST_HTML: usize = 2_000_000;
const MOST_PICTURES: usize = 15_000_000;

/// What a message read whole says.
#[derive(Clone, Debug, Default)]
pub(super) struct Said {
    pub text: String,
    pub files: Vec<String>,
    /// Where answers go (`Reply-To`), for a message kept before Demido kept that (Y17).
    pub reply_to: String,
    /// Its own layout, empty when it has none, and the pictures that came with it, by their `Content-ID`, as `data:`.
    pub html: String,
    pub pictures: BTreeMap<String, String>,
}

pub(super) fn labels_in(f: &async_imap::types::Fetch) -> Option<Vec<String>> {
    f.gmail_labels().map(|l| l.iter().map(|x| super::names::read(x)).collect())
}

/// Which of a message's parts are its files, in the order a person sees them: not the pictures its layout shows.
fn files_in<'a>(message: &'a mail_parser::Message<'_>) -> Vec<mail_parser::MessagePart<'a>> {
    let html = html_of(message).unwrap_or_default().to_lowercase();
    message.attachments().filter(|a| !a.content_id().is_some_and(|id| !id.is_empty() && html.contains(&format!("cid:{}", id.trim_matches(['<', '>']).to_lowercase())))).collect()
}

/// A message's own HTML, in whatever charset it is written.
fn html_of(message: &mail_parser::Message<'_>) -> Option<String> {
    let country = charset::country(message.root_part().raw_headers());
    let part = message.html_body().next().filter(|p| matches!(p.kind(), mail_parser::PartKind::Html))?;
    Some(charset::read(part.content_type().and_then(|t| t.attribute("charset")), true, country.as_deref(), &part.decoded()))
}

/// A message's readable text: its plain part, or its HTML part read as a page is read; its files' names; and its layout.
pub(super) fn said_in(raw: &[u8]) -> Said {
    let Some(message) = mail_parser::MessageParser::default().parse(raw) else { return Said { text: "(The message could not be read.)".into(), ..Said::default() } };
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
    let files = files_in(&message).iter().map(|a| name_of(&message, a).unwrap_or_else(|| "file".into())).collect();
    let header = charset::header(message.root_part().raw_headers(), None, None);
    let reply_to = mail_parser::MessageParser::default().parse_headers(&header).map(|m| people(m.reply_to())).unwrap_or_default();
    let mut layout = html_of(&message).unwrap_or_default();
    let mut pictures = BTreeMap::new();
    if layout.len() > MOST_HTML {
        layout.truncate(layout.floor_char_boundary(MOST_HTML));
    }
    if !layout.is_empty() {
        let mut room = MOST_PICTURES;
        for part in message.parts() {
            let Some(id) = part.content_id() else { continue };
            let bytes = part.decoded();
            let Some(kind) = picture_kind(&bytes) else { continue };
            if bytes.len() > room {
                continue;
            }
            room -= bytes.len();
            pictures.insert(id.trim_matches(['<', '>']).to_lowercase(), format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
        }
    }
    Said { text, files, reply_to, html: layout, pictures }
}

/// The type of a picture that is shown in a mail: what its bytes are, whatever it says of itself. Pictures made of dots
/// and nothing else: an SVG can hold more than a picture.
pub(super) fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'B', b'M', ..] => Some("image/bmp"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => Some("image/avif"),
        [0, 0, 1, 0, ..] => Some("image/x-icon"),
        _ => None,
    }
}

/// The name a message gives one of its files, in whatever charset it is written: when it does not say which, most often
/// the one its text is in.
fn name_of(message: &mail_parser::Message<'_>, file: &mail_parser::MessagePart<'_>) -> Option<String> {
    let text = message.text_body().next().or_else(|| message.html_body().next());
    let label = text.and_then(|p| p.content_type()).and_then(|t| t.attribute("charset").map(str::to_string));
    let country = charset::country(message.root_part().raw_headers());
    let named = match charset::header(file.raw_headers(), label.as_deref(), country.as_deref()) {
        std::borrow::Cow::Borrowed(_) => file.attachment_name().map(str::to_string),
        std::borrow::Cow::Owned(header) => mail_parser::MessageParser::default().parse_headers(&header)?.attachment_name().map(str::to_string),
    };
    // A message passed on as a file has a subject for a name.
    named.or_else(|| {
        let kind = file.content_type()?;
        (kind.ctype().eq_ignore_ascii_case("message")).then(|| "message.eml".to_string())
    })
}

impl Mail {
    /// One of a message's files, by its place among them: its name, its type, its bytes (Y13).
    pub async fn file(&self, account_id: &str, at: impl Into<In<'_>>, uid: u32, n: usize) -> Result<(String, String, Vec<u8>)> {
        let raw = self.whole(account_id, at, uid).await?;
        tokio::task::spawn_blocking(move || {
            let message = mail_parser::MessageParser::default().parse(&raw).ok_or_else(|| Error::Invalid("The message could not be read.".into()))?;
            let files = files_in(&message);
            let part = files.get(n).ok_or_else(|| Error::NotFound(format!("The message has no file number {}.", n + 1)))?;
            let kind = part.content_type().map(|t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("octet-stream"))).unwrap_or_else(|| "application/octet-stream".into());
            let name = name_of(&message, part).unwrap_or_else(|| "file".into());
            Ok((name, kind, part.decoded().into_owned()))
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?
    }

    /// A whole message as the server has it, fetched without marking it read: `BODY.PEEK[]`, or POP3's `RETR`.
    pub async fn whole(&self, account_id: &str, at: impl Into<In<'_>>, uid: u32) -> Result<Vec<u8>> {
        let account = self.account(account_id)?;
        self.read_whole(&account, at.into(), uid).await.map(|(raw, _)| raw)
    }

    /// The same, with its Gmail labels on a Gmail account: they come with it, once (Y16); they are kept, and changed here
    /// when the person changes them.
    async fn read_whole(&self, account: &Account, at: In<'_>, uid: u32) -> Result<(Vec<u8>, Option<Vec<String>>)> {
        if account.incoming == "pop3" {
            return Ok((self.pop_whole(account, uid).await?, None));
        }
        let (mut line, opened) = self.look_into(account, at.folder).await?;
        self.numbered_as_listed(&account.id, at.folder, &opened, &[uid], at.validity)?;
        let gmail = is_gmail(account) && line.can("X-GM-EXT-1");
        let fetched = line.fetch(&uid.to_string(), if gmail { "(BODY.PEEK[] X-GM-LABELS)" } else { "BODY.PEEK[]" }).await?;
        self.keep_line(account, line);
        let raw = fetched.iter().find_map(|f| f.body().map(<[u8]>::to_vec)).ok_or_else(|| Error::NotFound("The server has no such message any more.".into()))?;
        Ok((raw, gmail.then(|| fetched.iter().find_map(labels_in).unwrap_or_default())))
    }

    /// The message that is meant, as it is kept: of the list, or found by a search.
    fn meant(&self, account: &str, at: In<'_>, uid: u32) -> Result<Summary> {
        let found = self.one(
            &format!("SELECT {COLUMNS} FROM email_messages WHERE account = ?1 AND folder = ?2 AND uid = ?3 ORDER BY uid_validity = ?4 DESC, kept_at DESC LIMIT 1"),
            rusqlite::params![account, at.folder, uid as i64, at.validity],
            summary_row,
        )?;
        let summary = found.ok_or_else(|| {
            // The number is of a mailbox that was numbered again since: the message it named is there under another.
            if at.validity.is_some() { changed_since(at.folder) } else { Error::NotFound("That message is not among those Demido has listed. List the mailbox again.".into()) }
        })?;
        if at.validity.is_some_and(|v| v != summary.validity) {
            return Err(changed_since(at.folder));
        }
        Ok(summary)
    }

    /// Opens a message: its text kept from before, or fetched once with `BODY.PEEK[]`, which does not mark it read.
    pub async fn open_message(&self, account_id: &str, at: impl Into<In<'_>>, uid: u32) -> Result<Opened> {
        let at = at.into();
        let summary = self.meant(account_id, at, uid)?;
        let place = |s: &Summary| (s.account.clone(), s.folder.clone(), s.validity, s.uid as i64);
        type Kept = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, bool, Option<String>, Option<bool>);
        let kept: Kept = self
            .one(
                "SELECT message_id, refs, labels, reply_to, text, files, text_again, unsubscribe, (SELECT html != '' FROM email_layouts l WHERE l.account = m.account AND l.folder = m.folder AND l.uid_validity = m.uid_validity AND l.uid = m.uid)
                 FROM email_messages m WHERE account = ?1 AND folder = ?2 AND uid_validity = ?3 AND uid = ?4",
                place(&summary),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
            )?
            .unwrap_or_default();
        let (message_id, refs, labels, reply_to, text, files, again, unsubscribe, layout) = kept;
        let list = |json: Option<String>| -> Vec<String> { json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default() };
        let mut opened = Opened {
            summary,
            text: text.clone().unwrap_or_default(),
            files: list(files),
            message_id,
            references: list(refs),
            labels: list(labels),
            reply_to: reply_to.unwrap_or_default(),
            layout: layout.unwrap_or(false),
            unsubscribe: unsubscribe.and_then(|u| serde_json::from_str(&u).ok()),
        };
        // `again`: read by a Demido that did not know its charset, so it is read once more; and once more for its
        // layout, by one that kept none.
        if text.is_some() && !again && layout.is_some() {
            return Ok(opened);
        }
        let account = self.account(account_id)?;
        let at = In { folder: at.folder, validity: Some(opened.summary.validity) };
        let whole = match self.read_whole(&account, at, uid).await {
            Ok(whole) => whole,
            // Not to be had again (gone from the server, or no network): as it was kept.
            Err(_) if text.is_some() => return Ok(opened),
            Err(e) => return Err(e),
        };
        self.keep_said(&mut opened, whole).await?;
        Ok(opened)
    }

    /// Keeps what a message read whole says.
    pub(super) async fn keep_said(&self, opened: &mut Opened, (raw, labels): (Vec<u8>, Option<Vec<String>>)) -> Result<()> {
        let said = tokio::task::spawn_blocking(move || said_in(&raw)).await.map_err(|e| Error::Other(e.to_string()))?;
        if opened.reply_to.is_empty() {
            opened.reply_to = said.reply_to;
        }
        if let Some(labels) = labels {
            opened.labels = labels;
        }
        opened.text = said.text;
        opened.files = said.files;
        opened.layout = !said.html.is_empty();
        let s = &mut opened.summary;
        s.has_files = !opened.files.is_empty();
        s.preview = Some(preview_of(&opened.text));
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            let there = tx.execute(
                "UPDATE email_messages SET text = ?5, files = ?6, labels = ?7, reply_to = ?8, text_again = 0, has_files = ?9, preview = ?10 WHERE account = ?1 AND folder = ?2 AND uid_validity = ?3 AND uid = ?4",
                rusqlite::params![
                    s.account,
                    s.folder,
                    s.validity,
                    s.uid as i64,
                    opened.text,
                    serde_json::to_string(&opened.files).unwrap_or_default(),
                    serde_json::to_string(&opened.labels).unwrap_or_default(),
                    opened.reply_to,
                    s.has_files as i64,
                    s.preview
                ],
            )?;
            if there > 0 {
                tx.execute(
                    "INSERT OR REPLACE INTO email_layouts (account, folder, uid_validity, uid, html, pictures) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    rusqlite::params![s.account, s.folder, s.validity, s.uid as i64, said.html, serde_json::to_string(&said.pictures).unwrap_or_default()],
                )?;
            }
            tx.commit()
        })
    }

    /// Leaves the mailing list a message came by. Where the list offers it (RFC 8058), its page is told once, and that is
    /// all; else what is given back says where it is done. `true`: it is done.
    pub async fn leave_list(&self, account_id: &str, at: impl Into<In<'_>>, uid: u32) -> Result<(bool, super::Unsubscribe)> {
        let mail = self.open_message(account_id, at, uid).await?;
        let how = mail.unsubscribe.ok_or_else(|| Error::Invalid("This message does not say how to leave its list.".into()))?;
        let Some(page) = how.page.as_deref().filter(|_| how.at_once) else { return Ok((false, how)) };
        let url = super::layout::outside(page).map_err(Error::Invalid)?;
        let host = url.host_str().unwrap_or_default().to_string();
        let answer = super::layout::http()
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body("List-Unsubscribe=One-Click")
            .send()
            .await
            .map_err(|e| super::line::off(&host, false, &e.without_url()))?;
        let done = answer.status().is_success();
        self.events.append("email.left_list", Some(account_id), serde_json::json!({ "from": mail.summary.from, "done": done }))?;
        Ok((done, how))
    }
}
