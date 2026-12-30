//! The mailboxes of an account: their names as people read them, what each is for, how many messages in each are not
//! read yet, and making, renaming and deleting them (DECISIONS Y21, Y23).
//!
//! **The count is the server's** (`STATUS`), of all there is in a mailbox and not only of what Demido listed. Between two
//! looks it follows what the person does here, so the dock, the home screen and the list say the same number.

use async_imap::imap_proto::{MailboxDatum, NameAttribute, Response, StatusAttribute};
use serde_json::json;

use super::line::{Line, TAKES_AT_MOST};
use super::{Account, Folder, Mail, Unseen, names, quoted};
use crate::{Error, Result, now_ms};

/// The order folders are listed in, by what they are for; then the person's own by name.
const ORDER: [&str; 8] = ["inbox", "drafts", "sent", "archive", "all", "flagged", "junk", "trash"];

/// The names servers and mail programs give the folders of a purpose, for a server that does not say which is which
/// (RFC 6154 is not everywhere): in the languages mail programs made them in.
const BY_NAME: [(&str, &[&str]); 5] = [
    (
        "sent",
        &[
            "sent",
            "sent mail",
            "sent items",
            "sent messages",
            "gesendet",
            "gesendete objekte",
            "gesendete elemente",
            "posta inviata",
            "inviati",
            "inviata",
            "envoyés",
            "messages envoyés",
            "éléments envoyés",
            "enviados",
            "elementos enviados",
            "verzonden",
            "verzonden items",
            "itens enviados",
            "wysłane",
            "отправленные",
            "送信済み",
            "送信済みアイテム",
        ],
    ),
    ("drafts", &["drafts", "draft", "entwürfe", "bozze", "brouillons", "borradores", "concepten", "rascunhos", "szkice", "robocze", "черновики", "下書き"]),
    (
        "trash",
        &[
            "trash",
            "deleted",
            "deleted items",
            "deleted messages",
            "bin",
            "papierkorb",
            "gelöschte objekte",
            "gelöschte elemente",
            "cestino",
            "posta eliminata",
            "corbeille",
            "éléments supprimés",
            "papelera",
            "elementos eliminados",
            "prullenbak",
            "verwijderde items",
            "lixeira",
            "itens excluídos",
            "kosz",
            "корзина",
            "удаленные",
            "ゴミ箱",
            "削除済みアイテム",
        ],
    ),
    (
        "junk",
        &[
            "junk",
            "spam",
            "junk mail",
            "junk e-mail",
            "junk email",
            "bulk mail",
            "spamverdacht",
            "posta indesiderata",
            "indésirables",
            "courrier indésirable",
            "correo no deseado",
            "ongewenste e-mail",
            "lixo eletrônico",
            "wiadomości-śmieci",
            "спам",
            "迷惑メール",
        ],
    ),
    ("archive", &["archive", "archives", "archived", "archiv", "archivio", "archivo", "archief", "arquivo", "archiwum", "архив", "アーカイブ"]),
];

/// A folder's own name, without those it is in.
pub(super) fn leaf<'a>(name: &'a str, delim: Option<&str>) -> &'a str {
    delim.filter(|d| !d.is_empty()).and_then(|d| name.rsplit_once(d)).map_or(name, |(_, leaf)| leaf)
}

/// What the server says a mailbox is for (RFC 6154), in Demido's words.
fn role_said(name: &str, attributes: &[NameAttribute<'_>]) -> Option<&'static str> {
    use NameAttribute as A;
    if name.eq_ignore_ascii_case("INBOX") {
        return Some("inbox");
    }
    attributes.iter().find_map(|a| match a {
        A::Sent => Some("sent"),
        A::Drafts => Some("drafts"),
        A::Trash => Some("trash"),
        A::Junk => Some("junk"),
        A::Archive => Some("archive"),
        A::All => Some("all"),
        A::Flagged => Some("flagged"),
        _ => None,
    })
}

/// How many messages a mailbox holds, how many of them are not read, and how it is numbered.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Count {
    pub total: Option<u32>,
    pub unseen: Option<u32>,
    pub validity: Option<u32>,
    pub next: Option<u32>,
}

const COUNTED: &str = "(MESSAGES UNSEEN UIDNEXT UIDVALIDITY)";

/// What a `STATUS` answer says, and of which mailbox, as the server names it.
fn counted(answer: &Response<'_>) -> Option<(String, Count)> {
    let Response::MailboxData(MailboxDatum::Status { mailbox, status }) = answer else { return None };
    let mut count = Count::default();
    for s in status {
        match s {
            StatusAttribute::Messages(n) => count.total = Some(*n),
            StatusAttribute::Unseen(n) => count.unseen = Some(*n),
            StatusAttribute::UidNext(n) => count.next = Some(*n),
            StatusAttribute::UidValidity(n) => count.validity = Some(*n),
            _ => {}
        }
    }
    Some((mailbox.to_string(), count))
}

/// A folder as the server lists it.
struct Listed {
    wire: String,
    name: String,
    delim: Option<String>,
    role: Option<&'static str>,
    /// It can be opened: it is not only there to hold others.
    opens: bool,
    count: Count,
}

impl Line {
    /// How many messages a mailbox holds. A server that will not say leaves it open; one that no longer answers is given
    /// up, for nothing else would be answered over this connection either.
    pub(super) async fn count(&mut self, wire: &str) -> Result<Count> {
        let Ok(name) = quoted(wire) else { return Ok(Count::default()) };
        match self.ask(&format!("STATUS {name} {COUNTED}"), counted).await {
            Ok(mut said) => Ok(said.pop().map(|(_, count)| count).unwrap_or_default()),
            Err(Error::Invalid(_)) => Ok(Count::default()),
            Err(e) => Err(e),
        }
    }

    /// Every mailbox there is, with its counts: in one question where the server can (RFC 5819), else in one journey.
    async fn mailboxes(&mut self) -> Result<Vec<Listed>> {
        let at_once = self.can("LIST-STATUS");
        let use_ = if self.can("SPECIAL-USE") { "SPECIAL-USE " } else { "" };
        let mut counts: Vec<(String, Count)> = Vec::new();
        let mut out: Vec<Listed> = self
            .ask(&if at_once { format!("LIST \"\" \"*\" RETURN ({use_}STATUS {COUNTED})") } else { "LIST \"\" \"*\"".to_string() }, |a| {
                counts.extend(counted(a));
                let Response::MailboxData(MailboxDatum::List(l)) = a else { return None };
                let wire = l.name.to_string();
                let name = if wire.eq_ignore_ascii_case("INBOX") { "INBOX".to_string() } else { names::read(&wire) };
                let opens = !l.name_attributes.iter().any(|a| matches!(a, NameAttribute::NoSelect));
                Some(Listed { role: role_said(&name, &l.name_attributes), delim: l.delimiter.as_ref().map(|d| d.to_string()), name, wire, opens, count: Count::default() })
            })
            .await?;
        // Two that would read the same are told apart by the server's own writing of them.
        for i in 0..out.len() {
            if out[..i].iter().any(|o| o.name == out[i].name) {
                out[i].name = out[i].wire.clone();
            }
        }
        if !at_once {
            let ask: Vec<String> = out.iter().filter(|f| f.opens).filter_map(|f| quoted(&f.wire).ok()).map(|n| format!("STATUS {n} {COUNTED}")).collect();
            counts = self.ask_all(&ask, counted).await?;
        }
        for (wire, count) in counts {
            if let Some(f) = out.iter_mut().find(|f| f.wire == wire || (f.name == "INBOX" && wire.eq_ignore_ascii_case("INBOX"))) {
                f.count = count;
            }
        }
        // What the server does not say of any of them is read from their names.
        for (role, known) in BY_NAME {
            if !out.iter().any(|f| f.role == Some(role)) {
                let of = known.iter().find_map(|k| out.iter().position(|f| f.role.is_none() && f.opens && leaf(&f.name, f.delim.as_deref()).to_lowercase() == *k));
                if let Some(at) = of {
                    out[at].role = Some(role);
                }
            }
        }
        out.retain(|f| f.opens);
        Ok(out)
    }
}

impl Mail {
    /// The name a server knows a mailbox by.
    pub(super) fn wire_name(&self, account: &str, name: &str, line: &Line) -> Result<String> {
        if name.eq_ignore_ascii_case("INBOX") {
            return Ok("INBOX".into());
        }
        let kept: Option<String> = self.one("SELECT wire FROM email_folders WHERE account = ?1 AND name = ?2", [account, name], |r| r.get(0))?;
        Ok(kept.unwrap_or_else(|| line.wire(name)))
    }

    /// The mailboxes of an account as they were last listed: the inbox first, then those the server says what they are
    /// for, then the person's own by name.
    pub fn folders_kept(&self, account: &str) -> Result<Vec<Folder>> {
        let account = self.account(account)?;
        let mut out: Vec<Folder> = self.db.with(|c| {
            c.prepare("SELECT name, role, unseen, total, delim FROM email_folders WHERE account = ?1 AND place >= 0 ORDER BY place")?
                .query_map([&account.id], |r| Ok(Folder { name: r.get(0)?, role: r.get(1)?, unseen: r.get(2)?, total: r.get(3)?, delim: r.get(4)? }))?
                .collect()
        })?;
        if account.incoming == "pop3" {
            // POP3 has one mailbox, the inbox, and what is read is known only here.
            out = vec![Folder { name: "INBOX".into(), role: Some("inbox".into()), unseen: None, total: None, delim: None }];
        }
        if let Some(inbox) = out.iter_mut().find(|f| f.role.as_deref() == Some("inbox")) {
            inbox.unseen = self.unseen()?.into_iter().find(|u| u.account == account.id).map(|u| u.count).or(Some(0));
        }
        Ok(out)
    }

    /// The same as the server has them now, with their counts.
    pub async fn folders(&self, account_id: &str) -> Result<Vec<Folder>> {
        let account = self.account(account_id)?;
        if account.incoming == "pop3" {
            return self.folders_kept(account_id);
        }
        let before = self.unseen_in(account_id)?;
        let mut line = self.line(&account).await?;
        let mut list = line.mailboxes().await?;
        self.keep_line(&account, line);
        list.sort_by_key(|f| (f.role.and_then(|r| ORDER.iter().position(|o| *o == r)).unwrap_or(ORDER.len()), f.name.to_lowercase()));
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            let gone: Vec<String> = tx
                .prepare("SELECT name FROM email_folders WHERE account = ?1")?
                .query_map([&account.id], |r| r.get(0))?
                .filter(|n| !n.as_ref().is_ok_and(|n: &String| list.iter().any(|f| f.name == *n)))
                .collect::<rusqlite::Result<_>>()?;
            for name in gone {
                tx.execute("DELETE FROM email_folders WHERE account = ?1 AND name = ?2", [&account.id, &name])?;
                tx.execute("DELETE FROM email_messages WHERE account = ?1 AND folder = ?2", [&account.id, &name])?;
            }
            for (place, f) in list.iter().enumerate() {
                // Kept by an earlier Demido under the server's own writing of the name.
                if f.wire != f.name {
                    tx.execute("UPDATE OR IGNORE email_messages SET folder = ?3 WHERE account = ?1 AND folder = ?2", [&account.id, &f.wire, &f.name])?;
                }
                // `uid_next` stays: it says up to where the inbox was looked through for new mail (`list`).
                tx.prepare_cached(
                    "INSERT INTO email_folders (account, name, wire, role, delim, place, unseen, total, uid_validity, counted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT (account, name) DO UPDATE SET wire = excluded.wire, role = excluded.role, delim = excluded.delim, place = excluded.place, unseen = coalesce(excluded.unseen, unseen),
                        total = coalesce(excluded.total, total), counted_at = excluded.counted_at,
                        uid_next = CASE WHEN uid_validity IS excluded.uid_validity THEN uid_next END, uid_validity = excluded.uid_validity",
                )?
                .execute(rusqlite::params![account.id, f.name, f.wire, f.role, f.delim, place as i64, f.count.unseen, f.count.total, f.count.validity, now_ms()])?;
            }
            tx.commit()
        })?;
        self.counted(account_id, before)?;
        self.folders_kept(account_id)
    }

    /// The mailbox of an account that is for something (`sent`, `trash`, ...), if it has one. The server is asked only
    /// when its mailboxes were never listed.
    pub(super) async fn folder_for(&self, account: &Account, role: &str) -> Result<Option<String>> {
        let mut folders = self.folders_kept(&account.id)?;
        if folders.is_empty() {
            folders = self.folders(&account.id).await?;
        }
        Ok(folders.into_iter().find(|f| f.role.as_deref() == Some(role)).map(|f| f.name))
    }

    /// The same, made when the server has none: a person who archives a mail wants it out of the inbox, and has not to
    /// know that this server needs a folder for it.
    pub async fn folder_for_or_new(&self, account_id: &str, role: &str) -> Result<String> {
        let account = self.account(account_id)?;
        let what = if role == "archive" { ["archive", "all"].as_slice() } else { std::slice::from_ref(&role) };
        for w in what {
            if let Some(name) = self.folder_for(&account, w).await? {
                return Ok(name);
            }
        }
        let (name, special) = match role {
            "archive" => ("Archive", "\\Archive"),
            "junk" => ("Junk", "\\Junk"),
            "trash" => ("Trash", "\\Trash"),
            "sent" => ("Sent", "\\Sent"),
            _ => return Err(Error::Invalid(format!("There is no folder for \"{role}\"."))),
        };
        let mut line = self.line(&account).await?;
        // What it is for is said to a server that keeps it, so that other mail programs know too.
        let special = if line.can("CREATE-SPECIAL-USE") { format!(" (USE ({special}))") } else { String::new() };
        // One that is there already, by a name that says something else to Demido, is found when they are listed.
        let made = line.tell(&format!("CREATE {}{special}", quoted(name)?)).await;
        let _ = line.tell(&format!("SUBSCRIBE {}", quoted(name)?)).await;
        self.keep_line(&account, line);
        let folders = self.folders(account_id).await?;
        match folders.iter().find(|f| f.name == name || f.role.as_deref() == Some(role)) {
            Some(f) => Ok(f.name.clone()),
            None => Err(made.err().unwrap_or_else(|| Error::Invalid(format!("The mail server has no folder \"{name}\", and made none.")))),
        }
    }

    /// A folder's name as the person writes one: one line, with none of the server's own signs in it.
    fn new_name(name: &str, delim: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) || name.chars().count() > 120 {
            return Err(Error::Invalid("Give the folder a name of one line.".into()));
        }
        if let Some(d) = delim.filter(|d| !d.is_empty() && name.contains(*d)) {
            return Err(Error::Invalid(format!("This mail server does not take \"{d}\" in a folder's name.")));
        }
        if name.contains(['*', '%']) {
            return Err(Error::Invalid("A folder's name cannot have * or % in it.".into()));
        }
        Ok(name.to_string())
    }

    /// Makes a folder (on Gmail: a label), in another one or beside them all. Its name as Demido lists it.
    pub async fn make_folder(&self, account_id: &str, name: &str, within: Option<&str>) -> Result<String> {
        let account = self.account(account_id)?;
        let folders = self.folders(account_id).await?;
        let delim = folders.iter().find_map(|f| f.delim.clone());
        let name = Self::new_name(name, delim.as_deref())?;
        let full = match within.filter(|w| !w.is_empty()) {
            Some(within) => {
                let parent = folders.iter().find(|f| f.name == within).ok_or_else(|| Error::NotFound(format!("There is no folder \"{within}\".")))?;
                let delim = parent.delim.as_deref().filter(|d| !d.is_empty()).ok_or_else(|| Error::Invalid("This mail server keeps no folders in folders.".into()))?;
                format!("{within}{delim}{name}")
            }
            // Some servers keep every folder in the inbox (Courier, older Cyrus): beside the others means there.
            None => match folders.iter().find(|f| f.role.as_deref().is_some_and(|r| r != "inbox")).and_then(|f| f.name.strip_prefix("INBOX").and_then(|rest| rest.get(..1))) {
                Some(d) if Some(d) == delim.as_deref() => format!("INBOX{d}{name}"),
                _ => name,
            },
        };
        if folders.iter().any(|f| f.name.to_lowercase() == full.to_lowercase()) {
            return Err(Error::Invalid(format!("There is a folder \"{full}\" already.")));
        }
        let mut line = self.line(&account).await?;
        let wire = quoted(&line.wire(&full))?;
        line.tell(&format!("CREATE {wire}")).await?;
        let _ = line.tell(&format!("SUBSCRIBE {wire}")).await;
        self.keep_line(&account, line);
        self.folders(account_id).await?;
        self.events.append("email.folders", Some(&account.id), json!({ "made": full }))?;
        Ok(full)
    }

    /// One of the person's own folders, to be changed: not the inbox, nor one the server keeps for something.
    async fn own_folder(&self, account: &Account, name: &str) -> Result<Folder> {
        let folder = self.folders(&account.id).await?.into_iter().find(|f| f.name == name).ok_or_else(|| Error::NotFound(format!("There is no folder \"{name}\".")))?;
        if folder.role.is_some() {
            return Err(Error::Invalid(format!("\"{name}\" is one the mail server and other mail programs count on: only your own folders are renamed and deleted.")));
        }
        Ok(folder)
    }

    /// Gives one of the person's own folders another name, where it is. What is in it, and in those in it, stays.
    pub async fn rename_folder(&self, account_id: &str, name: &str, to: &str) -> Result<String> {
        let account = self.account(account_id)?;
        let folder = self.own_folder(&account, name).await?;
        let to = Self::new_name(to, folder.delim.as_deref())?;
        let full = format!("{}{to}", &name[..name.len() - leaf(name, folder.delim.as_deref()).len()]);
        if full == name {
            return Ok(full);
        }
        let mut line = self.line(&account).await?;
        let (from, new) = (quoted(&self.wire_name(&account.id, name, &line)?)?, quoted(&line.wire(&full))?);
        line.tell(&format!("RENAME {from} {new}")).await?;
        let _ = line.tell(&format!("SUBSCRIBE {new}")).await;
        let _ = line.tell(&format!("UNSUBSCRIBE {from}")).await;
        self.keep_line(&account, line);
        // What is kept of it goes along, and of those in it: the messages are the same.
        self.db.with(|c| {
            let inner = format!("{name}{}", folder.delim.as_deref().unwrap_or("/"));
            for table in ["email_messages", "email_folders"] {
                let column = if table == "email_messages" { "folder" } else { "name" };
                c.execute(&format!("UPDATE OR IGNORE {table} SET {column} = ?3 WHERE account = ?1 AND {column} = ?2"), [&account.id, name, &full])?;
                c.execute(
                    &format!("UPDATE OR IGNORE {table} SET {column} = ?3 || substr({column}, length(?2)) WHERE account = ?1 AND substr({column}, 1, length(?2)) = ?2"),
                    [&account.id, &inner, &full],
                )?;
            }
            Ok(())
        })?;
        self.rules_follow(&account.id, name, &format!("{name}{}", folder.delim.as_deref().unwrap_or("/")), &full)?;
        self.folders(account_id).await?;
        self.events.append("email.folders", Some(&account.id), json!({ "renamed": name, "to": full }))?;
        Ok(full)
    }

    /// Deletes one of the person's own folders. What is in it goes to the trash first, from where it can be had back. On
    /// Gmail it is a label: that is taken off, and the messages stay.
    pub async fn delete_folder(&self, account_id: &str, name: &str) -> Result<()> {
        let account = self.account(account_id)?;
        let folder = self.own_folder(&account, name).await?;
        let inner = folder.delim.as_deref().filter(|d| !d.is_empty()).map(|d| format!("{name}{d}"));
        if let Some(other) = inner.and_then(|inner| self.folders_kept(&account.id).ok()?.into_iter().find(|f| f.name.starts_with(&inner))) {
            return Err(Error::Invalid(format!("\"{}\" is in this folder: move or delete that one first.", other.name)));
        }
        if !super::is_gmail(&account) && folder.total != Some(0) {
            let trash = self.folder_for_or_new(&account.id, "trash").await?;
            let (mut line, opened) = self.change_in(&account, name).await?;
            if opened.exists > 0 {
                let all = line.search("ALL").await?;
                let to = self.wire_name(&account.id, &trash, &line)?;
                for some in all.chunks(500) {
                    line.move_to(some, &to).await?;
                }
            }
            // The mailbox that is open cannot be deleted on every server.
            line.enter("INBOX", "INBOX", false).await?;
            self.keep_line(&account, line);
        }
        let mut line = self.line(&account).await?;
        let wire = quoted(&self.wire_name(&account.id, name, &line)?)?;
        line.tell(&format!("DELETE {wire}")).await?;
        let _ = line.tell(&format!("UNSUBSCRIBE {wire}")).await;
        self.keep_line(&account, line);
        self.folders(account_id).await?;
        self.events.append("email.folders", Some(&account.id), json!({ "deleted": name }))?;
        Ok(())
    }

    /// Follows in the counts what was done here: so many more, or fewer, not read and in all.
    pub(super) fn count_moved(&self, account: &str, folder: &str, unseen: i64, total: i64) -> Result<()> {
        self.db.with(|c| {
            c.execute("UPDATE email_folders SET unseen = max(0, unseen + ?3), total = max(0, total + ?4) WHERE account = ?1 AND name = ?2", rusqlite::params![account, folder, unseen, total])
        })?;
        Ok(())
    }

    /// How many are not read yet in the inbox of one account.
    pub(super) fn unseen_in(&self, account: &str) -> Result<i64> {
        Ok(self.unseen()?.into_iter().find(|u| u.account == account).map_or(0, |u| u.count))
    }

    /// Says that an inbox has more or less unread mail than `before`, where nothing else says so: at the first look at a
    /// new account, and when mail was read on another device.
    pub(super) fn counted(&self, account: &str, before: i64) -> Result<()> {
        let now = self.unseen_in(account)?;
        if now != before {
            self.events.append("email.counted", Some(account), serde_json::json!({ "unseen": now }))?;
        }
        Ok(())
    }

    /// The mail not read yet in each account's inbox: how many messages, as the server counts them, and the newest of
    /// those that are listed. What the person put off is not among them until it comes back.
    pub fn unseen(&self) -> Result<Vec<Unseen>> {
        const LISTED: &str = "m.account = a.id AND upper(m.folder) = 'INBOX' AND m.seen = 0 AND m.snoozed_until IS NULL AND (m.place IS NOT NULL OR m.back_at IS NOT NULL)";
        let all: Vec<Unseen> = self.db.with(|c| {
            let newest = |what: &str| format!("(SELECT {what} FROM email_messages m WHERE {LISTED} ORDER BY max(coalesce(m.back_at, 0), coalesce(m.date, m.kept_at)) DESC, m.uid DESC LIMIT 1)");
            c.prepare(&format!(
                "SELECT a.id,
                    CASE WHEN f.unseen IS NOT NULL AND a.incoming != 'pop3'
                        THEN max(0, f.unseen - (SELECT count(*) FROM email_messages m WHERE m.account = a.id AND upper(m.folder) = 'INBOX' AND m.seen = 0 AND m.snoozed_until IS NOT NULL))
                        ELSE (SELECT count(*) FROM email_messages m WHERE {LISTED}) END,
                    {}, {}, {}, {}, {}
                 FROM email_accounts a LEFT JOIN email_folders f ON f.account = a.id AND f.name = 'INBOX' ORDER BY a.created_at, a.rowid",
                newest("m.from_who"),
                newest("m.subject"),
                newest("max(coalesce(m.back_at, 0), coalesce(m.date, m.kept_at))"),
                newest("m.folder"),
                newest("m.uid"),
            ))?
            .query_map([], |r| {
                Ok(Unseen {
                    account: r.get(0)?,
                    count: r.get(1)?,
                    newest: match (r.get::<_, Option<String>>(2)?, r.get::<_, Option<i64>>(6)?) {
                        (Some(from), Some(uid)) => Some(super::Newest { from, subject: r.get(3)?, at: r.get(4)?, folder: r.get(5)?, uid: uid as u32 }),
                        _ => None,
                    },
                })
            })?
            .collect()
        })?;
        Ok(all.into_iter().filter(|u| u.count > 0).collect())
    }

    /// One value, or none when there is no such row.
    pub(super) fn one<T>(&self, sql: &str, given: impl rusqlite::Params, read: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>) -> Result<Option<T>> {
        use rusqlite::OptionalExtension;
        self.db.with(|c| c.query_row(sql, given, read).optional())
    }
}

/// How long something of a server's may take that is not one answer: the whole of a look at an account.
pub(super) const LOOK_AT_MOST: std::time::Duration = std::time::Duration::from_secs(TAKES_AT_MOST.as_secs() * 10);
