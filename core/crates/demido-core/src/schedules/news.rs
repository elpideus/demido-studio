//! What is new since a schedule's last run (DECISIONS J14, J18): the mail that came, what was said in the chats, the
//! files of a folder that changed, what stands on a page that did not stand there before.
//!
//! Left to find the news itself, a small model does not (research note 59): it lists the mail and reads none of it. So
//! Demido reads it first and shows it to the run as someone else's words, with `read_shown`, as the ask panel shows a
//! thing (I26): fenced, and never in the person's own message, where a mail's subject could pass for their words. What
//! a run may do stays as it was (J2). How far each run got is kept with its schedule only once the run went well, so
//! that what a failed run was given is given again to the next.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::Error;
use crate::chat::Chat;
use crate::connection::State;
use crate::email::{Account, Mail, Summary};
use crate::linked::Linked;
use crate::linked::models::one_line;

/// Where a schedule's runs get what is new from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ScheduleSource)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// The person's inbox: every account's, or one's by its id.
    Mail {
        #[serde(default)]
        account: Option<String>,
    },
    /// The person's chats that models may read: all of them, or one by its service and its id or name (`whatsapp:Ana`).
    /// Chats put away or muted are among "all" only when they are named.
    Chats {
        #[serde(default)]
        chat: Option<String>,
    },
    /// The files of a folder on this computer, by its full path.
    Folder { path: String },
    /// A page, by its address.
    Page { url: String },
}

/// The most of one source a run is given, in characters: what `read_shown` gives of a thing whole.
const MOST: usize = 4_900;
/// The most sources of one schedule.
pub const MOST_SOURCES: usize = 4;
/// The most messages opened for their text; those after them are given by sender and subject.
const OPENED: usize = 12;
/// The most chats of one run.
const CHATS: usize = 20;
/// The first run is given the chats of the last day, and the files of the last week.
const DAY: i64 = 86_400_000;
/// A service stamps a message with its own clock, and it can arrive a little after that.
const LATE_BY: i64 = 10 * 60_000;
/// How long an account that is connecting is waited for: a computer that wakes owes its runs before its chats are back.
const CONNECTS_WITHIN: Duration = if cfg!(test) { Duration::from_millis(50) } else { Duration::from_secs(60) };
/// The most files of a folder looked at, and how deep in it.
const LOOKED_AT: usize = 50_000;
const DEEP: usize = 6;
/// The most files of a folder remembered from one run to the next: those that came or changed last.
const FILES: usize = 3_000;
/// The most lines of a page remembered.
const LINES: usize = 6_000;

/// Why a source could not be read. `away`: the other side did not answer, which is nothing wrong with the schedule.
#[derive(Debug)]
pub(super) struct NotRead {
    pub away: bool,
    pub why: String,
}

impl From<String> for NotRead {
    fn from(why: String) -> Self {
        Self { away: false, why }
    }
}

impl From<Error> for NotRead {
    fn from(e: Error) -> Self {
        Self { away: matches!(e, Error::Net(_) | Error::TooFast { .. }), why: e.to_string() }
    }
}

/// What one source gives a run.
#[derive(Debug, Default)]
pub(super) struct Fresh {
    /// How many things are new: messages, files, lines of a page.
    pub count: usize,
    /// What it is, as it is kept with the session: `new mail`.
    pub kind: &'static str,
    pub title: String,
    pub address: Option<String>,
    pub text: String,
    /// How far this run got, kept once it went well.
    pub mark: Value,
    /// What could not be read of it, in sentences: then "nothing new" is not known. It stands in `text` too.
    pub missing: Option<String>,
}

impl Source {
    /// What it is called where its marks are kept.
    pub(super) fn key(&self) -> String {
        match self {
            Self::Mail { account } => format!("mail:{}", account.as_deref().unwrap_or_default()),
            Self::Chats { chat } => format!("chats:{}", chat.as_deref().unwrap_or_default()),
            Self::Folder { path } => format!("folder:{path}"),
            Self::Page { url } => format!("page:{url}"),
        }
    }

    /// Whether it can be kept, before anything is read: a folder models may be shown, a real address.
    pub fn check(&self) -> std::result::Result<(), String> {
        match self {
            Self::Folder { path } => {
                let folder = Path::new(path.trim());
                if !folder.is_absolute() {
                    return Err(format!("\"{path}\" is not a full path. Write it from the root, like /home/you/Downloads."));
                }
                let real = folder.canonicalize().map_err(|_| format!("There is no folder \"{path}\" on this computer."))?;
                if !real.is_dir() {
                    return Err(format!("\"{path}\" is a file, not a folder."));
                }
                // As a session's folder: a model is shown what is in it.
                if real.parent().is_none() || crate::places::holds_the_home(&real) {
                    return Err("That folder holds your passwords and keys. Choose a folder inside it.".into());
                }
                if crate::places::is_demidos_own(&real) {
                    return Err("That is Demido's own folder, where it keeps your sessions and keys. Choose another one.".into());
                }
                Ok(())
            }
            Self::Page { url } => crate::web::guard::address(url).map(|_| ()).map_err(|e| format!("The page's address cannot be read: {e}.")),
            Self::Mail { .. } | Self::Chats { .. } => Ok(()),
        }
    }

    /// What it is, for the person: "your new mail".
    pub fn said(&self) -> String {
        match self {
            Self::Mail { .. } => "your new mail".into(),
            Self::Chats { chat: None } => "what is new in your chats".into(),
            Self::Chats { chat: Some(chat) } => format!("what is new in {chat}"),
            Self::Folder { path } => format!("what changed in {path}"),
            Self::Page { url } => format!("what is new on {url}"),
        }
    }

    /// How the run's own message names what is shown, in the person's words. `n`: its number for `read_shown`.
    pub(super) fn told(&self, n: Option<u32>) -> String {
        let (what, nothing) = match self {
            Self::Mail { .. } => ("My new mail", "There is no new mail."),
            Self::Chats { .. } => ("What is new in my chats", "There is nothing new in my chats."),
            Self::Folder { .. } => ("What changed in a folder of mine", "Nothing changed in the folder."),
            Self::Page { .. } => ("What is new on a page I follow", "There is nothing new on the page."),
        };
        match n {
            Some(n) => format!("({what} is shown to you as number {n}: read it with read_shown({n}).)"),
            None => format!("({nothing})"),
        }
    }

    /// What is new since `mark`, or what there is to begin with when there is none.
    pub(super) async fn fresh(&self, chat: &Chat, session: &str, mark: Option<&Value>, now: i64) -> std::result::Result<Fresh, NotRead> {
        match self {
            Self::Mail { account } => mail(chat, session, account.as_deref(), mark, now).await,
            Self::Chats { chat: named } => chats(chat, named.as_deref(), mark, now).await,
            Self::Folder { path } => folder(chat, path, mark, now).await,
            Self::Page { url } => page(chat, url, mark).await,
        }
    }
}

/// A time as the person reads one.
fn when(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%a %-d %b %H:%M").to_string()).unwrap_or_default()
}

fn cut(text: &str, at_most: usize) -> String {
    match text.char_indices().nth(at_most) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_string(),
    }
}

/// The end of a text: of a chat, the newest is what matters.
fn end_of(text: &str, at_most: usize) -> String {
    let many = text.chars().count();
    if many <= at_most { text.to_string() } else { format!("…{}", text.chars().skip(many - at_most).collect::<String>().trim_start()) }
}

/// One thing that is new: a line that names it, and what it says.
struct Item {
    head: String,
    body: String,
}

/// Every item that fits, each with its head and as much of what it says as there is room for: short ones whole, the room
/// left shared by the long ones. Those that do not fit are counted, never left out in silence.
fn fitted(opening: &str, items: &[Item], cut_to: fn(&str, usize) -> String) -> String {
    let room = MOST.saturating_sub(opening.chars().count() + 80);
    let (mut used, mut shown) = (0, 0);
    for item in items {
        let size = item.head.chars().count() + 2;
        if used + size > room {
            break;
        }
        used += size;
        shown += 1;
    }
    let mut left = room - used;
    let mut shares = vec![0; shown];
    let mut order: Vec<usize> = (0..shown).collect();
    order.sort_by_key(|i| items[*i].body.chars().count());
    for (done, i) in order.iter().enumerate() {
        // A little less than its share: the marks around it take room too.
        let share = (left / (shown - done)).saturating_sub(4);
        shares[*i] = items[*i].body.chars().count().min(share);
        left -= shares[*i] + (left - shares[*i]).min(4);
    }
    let mut out = opening.to_string();
    for (item, share) in items.iter().zip(&shares) {
        out.push_str("\n\n");
        out.push_str(&item.head);
        // A few letters of a text say nothing.
        if !item.body.is_empty() && (*share >= 40 || *share == item.body.chars().count()) {
            out.push('\n');
            out.push_str(&cut_to(&item.body, *share));
        }
    }
    if items.len() > shown {
        out.push_str(&format!("\n\n(And {} more, which did not fit here.)", items.len() - shown));
    }
    out
}

// ───────── mail ─────────

/// The messages of a list that a run was not given yet. An inbox's numbers grow with what comes in; where the server
/// began to count anew they do not, and there a message's own date tells.
fn unread_of(list: Vec<Summary>, mark: &Value) -> Vec<Summary> {
    if mark.is_null() {
        return list.into_iter().filter(|m| !m.seen).collect();
    }
    let (last, at) = (mark["uid"].as_u64().unwrap_or(0), mark["at"].as_i64().unwrap_or(0));
    let given: HashSet<u64> = mark["uids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    list.into_iter().filter(|m| !given.contains(&u64::from(m.uid)) && (u64::from(m.uid) > last || m.date.is_some_and(|d| d > at))).collect()
}

async fn mail(chat: &Chat, session: &str, only: Option<&str>, mark: Option<&Value>, now: i64) -> std::result::Result<Fresh, NotRead> {
    let (mail, _) = chat.mail_account().ok_or_else(|| "Models may not read your mail, or there is no mail account in Demido (Settings, Email)".to_string())?;
    let accounts: Vec<Account> = mail.accounts_for_models()?.into_iter().filter(|a| only.is_none_or(|id| a.id == id)).collect();
    if accounts.is_empty() {
        return Err("The mail account it reads is not in Demido any more, or is kept from models".to_string().into());
    }
    let mut marks = serde_json::Map::new();
    let mut all: Vec<Summary> = Vec::new();
    for account in &accounts {
        let list = mail.refresh(&account.id, "INBOX").await?;
        let before = mark.map_or(&Value::Null, |m| &m[account.id.as_str()]);
        let last = list.iter().map(|m| u64::from(m.uid)).max().unwrap_or(0).max(before["uid"].as_u64().unwrap_or(0));
        marks.insert(account.id.clone(), json!({ "uid": last, "at": now, "uids": list.iter().map(|m| m.uid).collect::<Vec<_>>() }));
        all.extend(unread_of(list, before));
    }
    all.sort_by_key(|m| std::cmp::Reverse(m.date.unwrap_or(0)));
    let mut items = Vec::new();
    for (n, m) in all.iter().enumerate() {
        let to = if accounts.len() > 1 { accounts.iter().find(|a| a.id == m.account).map(|a| format!(", to {}", a.address)).unwrap_or_default() } else { String::new() };
        let head = format!("{}. From {}: {} ({}{to}{})", n + 1, cut(&m.from, 80), cut(&m.subject, 120), m.date.map(when).unwrap_or_default(), if m.seen { "" } else { ", unread" });
        let body = if n < OPENED { text_of(&mail, m).await } else { String::new() };
        items.push(Item { head, body });
    }
    // Its numbers are those `read_mail` reads by, for a run that wants all of one.
    chat.remember_mail(session, &all);
    let title = format!("New mail, {}", when(now));
    let opening = format!("{} new in the inbox, the newest first. read_mail with a number gives all of one.", counted(all.len(), "message"));
    Ok(Fresh { count: all.len(), kind: "new mail", title, address: None, text: fitted(&opening, &items, cut), mark: Value::Object(marks), missing: None })
}

/// What a message says, without what it quotes of those before it. One that cannot be opened is still named.
async fn text_of(mail: &Mail, m: &Summary) -> String {
    let Ok(opened) = mail.open_message(&m.account, crate::email::In::of(m), m.uid).await else { return String::new() };
    let mut text = opened.text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('>')).collect::<Vec<_>>().join("\n");
    if !opened.files.is_empty() {
        text = format!("(Files with it: {})\n{text}", cut(&opened.files.join(", "), 200));
    }
    text
}

fn counted(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

// ───────── chats ─────────

/// The accounts among these that are connected, and of the others why nothing of theirs can be read, in a sentence each.
/// What Demido keeps of a chat is what it heard while it was connected: read without that, it passes for all there is.
async fn connected(linked: &Linked, of: impl Fn(&crate::linked::Account) -> bool) -> crate::Result<(Vec<crate::linked::Account>, Vec<String>)> {
    let until = tokio::time::Instant::now() + CONNECTS_WITHIN;
    loop {
        let all: Vec<_> = linked.all()?.into_iter().filter(|a| a.state == "linked" && of(a)).collect();
        let state = |a: &crate::linked::Account| a.connection.as_ref().map_or(State::Connecting, |c| c.state);
        if all.iter().any(|a| matches!(state(a), State::Connecting | State::Waiting)) && tokio::time::Instant::now() < until {
            tokio::time::sleep(CONNECTS_WITHIN / 60).await;
            continue;
        }
        let several = |a: &crate::linked::Account| all.iter().filter(|b| b.service == a.service).count() > 1;
        let away = all.iter().filter(|a| state(a) != State::Connected).map(|a| {
            // Which one, where the person has two.
            let which = [&a.name, &a.handle].into_iter().find(|n| !n.trim().is_empty() && several(a)).map(|n| format!(" ({})", n.trim())).unwrap_or_default();
            let why = a.connection.as_ref().and_then(|c| c.why.as_deref()).map(|why| format!(": {}", why.trim_end_matches('.'))).unwrap_or_default();
            format!("{}{which} is not connected now{why}.", crate::linked::orders::service_name(&a.service))
        });
        let away = away.collect();
        return Ok((all.into_iter().filter(|a| state(a) == State::Connected).collect(), away));
    }
}

async fn chats(chat: &Chat, named: Option<&str>, mark: Option<&Value>, now: i64) -> std::result::Result<Fresh, NotRead> {
    let linked = chat.linked().ok_or_else(|| "Models may not read your chats, or no chat account is linked (Settings, Messages)".to_string())?;
    let named = named.map(|named| linked.find_chat(named)).transpose()?;
    let (accounts, away) = connected(&linked, |a| named.as_ref().is_none_or(|(of, _)| of.id == a.id)).await?;
    // Nothing can be read: the run is left out, as one whose mail server does not answer.
    if accounts.is_empty() && !away.is_empty() {
        return Err(NotRead { away: true, why: away.join(" ") });
    }
    // How far each chat was known at the last run, by its own newest message and not by that run's time: a computer that
    // slept hears of the night's messages after it wakes, one chat after another, and perhaps after the run it owed.
    let first = mark.and_then(|m| m["first"].as_i64()).unwrap_or(now - DAY);
    let mut known = mark.and_then(|m| m["chats"].as_object()).cloned().unwrap_or_default();
    let key = |account: &str, chat: &str| format!("{account}/{chat}");
    let until = |known: &serde_json::Map<String, Value>, key: &str| known.get(key).and_then(|k| k["at"].as_i64()).unwrap_or(first);
    let mut some = Vec::new();
    let one = named.is_some();
    match named {
        Some(named) => some.push(named),
        None => {
            for account in accounts {
                for c in linked.chats(&account.id)? {
                    let key = key(&account.id, &c.id);
                    let Some(at) = c.last_at.filter(|at| *at > until(&known, &key)) else { continue };
                    let muted = c.muted_until < 0 || c.muted_until > now;
                    // A secret chat stays with the person (G45).
                    if c.kind != "secret" && !c.archived && !muted {
                        some.push((account.clone(), c));
                    } else {
                        known.insert(key, json!({ "at": at, "ids": [] }));
                    }
                }
            }
            some.sort_by_key(|(_, c)| std::cmp::Reverse(c.last_at));
        }
    }
    let (mut items, mut count) = (Vec::new(), 0);
    let left_out = some.len().saturating_sub(CHATS);
    for (account, c) in some.iter().skip(CHATS) {
        known.insert(key(&account.id, &c.id), json!({ "at": c.last_at, "ids": [] }));
    }
    for (account, c) in some.into_iter().take(CHATS) {
        // One chat that is named is asked of its service; for all of them, what Demido keeps is enough.
        let lines = linked.lines(&account.id, &c.id, one).await?;
        let key = key(&account.id, &c.id);
        let had = until(&known, &key);
        let given: HashSet<&str> = known.get(&key).map_or(&Value::Null, |k| &k["ids"]).as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let fresh: Vec<_> = lines.iter().filter(|l| l.at > had - LATE_BY && !l.deleted && !given.contains(l.id.as_str())).collect();
        let newest = lines.iter().map(|l| l.at).max().unwrap_or(had).max(had);
        let ids: Vec<&str> = lines.iter().filter(|l| l.at > newest - LATE_BY).map(|l| l.id.as_str()).collect();
        known.insert(key, json!({ "at": newest, "ids": ids }));
        let theirs = fresh.iter().filter(|l| !l.mine).count();
        if theirs == 0 {
            continue;
        }
        count += theirs;
        let who = |l: &crate::linked::Line| match (l.mine, l.from_name.trim()) {
            (true, _) => "you".to_string(),
            (false, "") => c.name.clone(),
            (false, name) if crate::linked::is_placeholder(name, &l.from_id) => c.name.clone(),
            (false, name) => name.to_string(),
        };
        let body = fresh.iter().map(|l| one_line(&format!("{} · {}: {}", when(l.at), who(l), cut(&crate::linked::preview(l), 600)))).collect::<Vec<_>>().join("\n");
        items.push(Item { head: one_line(&format!("{}:{} ({} new{})", account.service, c.name, theirs, if c.kind == "group" { ", a group" } else { "" })), body });
    }
    let more = if left_out > 0 { format!(" {left_out} chats more have something new: list_chats shows them.") } else { String::new() };
    // What came there is given to the first run that can read it: how far that account was read stays as it was.
    let missing = (!away.is_empty()).then(|| away.join(" "));
    let not_read = missing.as_ref().map(|why| format!(" Not everything could be read. {why} What is new there is not known.")).unwrap_or_default();
    let opening = match count {
        0 => format!("Nothing is new in the chats that could be read.{not_read}"),
        _ => format!("{} new, by chat, each from the oldest to the newest.{more}{not_read}", counted(count, "message")),
    };
    let (title, text) = (format!("New in the chats, {}", when(now)), fitted(&opening, &items, end_of));
    Ok(Fresh { count, kind: "new messages", title, address: None, text, mark: json!({ "first": first, "chats": known }), missing })
}

// ───────── a folder ─────────

/// A file as a run finds it.
#[derive(Clone, Copy)]
struct Found {
    changed: i64,
    size: u64,
    /// When it came to be here as it is. A file that is moved or copied here may have been changed last years ago.
    came: i64,
}

/// Every file of a folder, a few folders deep, by its place in it. Hidden ones and what programs keep for themselves are
/// left out, and links are not followed. The second value: whether that is all.
fn files_of(root: &Path) -> (BTreeMap<String, Found>, bool) {
    let ms = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    let mut found = BTreeMap::new();
    // The files near the top first: where there are too many, those are what the person sees.
    let mut next: VecDeque<(PathBuf, usize)> = VecDeque::from([(root.to_path_buf(), 0)]);
    while let Some((dir, depth)) = next.pop_front() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if name.starts_with('.') || (kind.is_dir() && matches!(name.as_str(), "node_modules" | "target" | "__pycache__")) {
                continue;
            }
            if kind.is_dir() && depth < DEEP {
                next.push_back((entry.path(), depth + 1));
            } else if kind.is_file()
                && let Ok(meta) = entry.metadata()
            {
                if found.len() >= LOOKED_AT {
                    return (found, false);
                }
                let changed = ms(meta.modified());
                #[cfg(unix)]
                let placed = std::os::unix::fs::MetadataExt::ctime(&meta) * 1_000 + std::os::unix::fs::MetadataExt::ctime_nsec(&meta) / 1_000_000;
                #[cfg(not(unix))]
                let placed = ms(meta.created());
                let path = entry.path().strip_prefix(root).unwrap_or(&entry.path()).to_string_lossy().replace('\\', "/");
                found.insert(path, Found { changed, size: meta.len(), came: changed.max(placed) });
            }
        }
    }
    (found, true)
}

/// A file that by its name holds a key or a password: named, never read out.
fn is_secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    name.starts_with("id_")
        || [".pem", ".key", ".kdbx", ".p12", ".pfx", ".ovpn", ".gpg", ".asc"].iter().any(|e| name.ends_with(e))
        || ["password", "passwd", "secret", "credential"].iter().any(|w| name.contains(w))
}

fn sized(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// What each file that is new or changed is called in what a run is given.
type Changed<'a> = Vec<(&'a String, i64, u64, &'static str)>;

/// What is new or changed among these files since the last run, what is gone, and what to remember for the next. Of a very
/// large folder only a part is remembered (`FILES`): there a file nobody remembers is new when it came since the last
/// run, and else an old one.
fn since<'a>(there: &'a BTreeMap<String, Found>, whole: bool, mark: Option<&'a Value>, now: i64) -> (Changed<'a>, Vec<&'a str>, Value) {
    let before = mark.and_then(|m| m["files"].as_object());
    let changed_at = |was: &Value| was[0].as_i64().unwrap_or(0);
    // Kept by a Demido that did not say: it remembered them all up to `FILES`, and then as many as it came upon first.
    let knew_all = mark.and_then(|m| m["all"].as_bool()).unwrap_or_else(|| before.is_none_or(|b| b.len() < FILES));
    let last_run = mark.and_then(|m| m["at"].as_i64()).unwrap_or_else(|| before.into_iter().flatten().map(|(_, was)| changed_at(was)).max().unwrap_or(0));
    let mut fresh: Changed<'_> = there
        .iter()
        .filter_map(|(path, &Found { changed, size, came })| {
            let how = match before {
                None => (changed > now - 7 * DAY).then_some("changed this week"),
                Some(before) => match before.get(path) {
                    Some(was) => (*was != json!([changed, size])).then_some("changed"),
                    None if knew_all => Some("new"),
                    None => (came > last_run).then_some("new or changed"),
                },
            };
            how.map(|how| (path, changed, size, how))
        })
        .collect();
    fresh.sort_by_key(|(_, changed, ..)| std::cmp::Reverse(*changed));
    // What is gone is known only where every file was seen.
    let gone = if whole { before.into_iter().flatten().filter(|(p, _)| !there.contains_key(*p)).map(|(p, _)| p.as_str()).collect() } else { Vec::new() };
    let mut last: Vec<(&String, &Found)> = there.iter().collect();
    last.sort_by_key(|(_, f)| std::cmp::Reverse(f.came));
    last.truncate(FILES);
    let files: serde_json::Map<String, Value> = last.iter().map(|(path, f)| ((*path).clone(), json!([f.changed, f.size]))).collect();
    let mark = json!({ "all": whole && files.len() == there.len(), "files": files, "at": now });
    (fresh, gone, mark)
}

async fn folder(chat: &Chat, path: &str, mark: Option<&Value>, now: i64) -> std::result::Result<Fresh, NotRead> {
    // Looked at again: the folder may have gone, or become a way into another.
    Source::Folder { path: path.to_string() }.check()?;
    let root = Path::new(path.trim()).canonicalize().map_err(|e| e.to_string())?;
    let (there, whole) = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || files_of(&root)).await.map_err(|e| e.to_string())?
    };
    let (fresh, gone, mark) = since(&there, whole, mark, now);
    let mut items = Vec::new();
    for (n, (path, changed, size, how)) in fresh.iter().enumerate() {
        let body = if n < OPENED && !is_secret(path) { file_text(chat, &root, path, *size).await } else { String::new() };
        items.push(Item { head: format!("{path} ({how}, {}, {})", sized(*size), when(*changed)), body });
    }
    if !gone.is_empty() {
        items.push(Item { head: format!("No longer there: {}", cut(&gone.join(", "), 600)), body: String::new() });
    }
    let count = fresh.len() + gone.len();
    let opening =
        format!("{} new or changed, the newest first.{}", counted(fresh.len(), "file"), if whole { "" } else { " The folder holds more files than Demido looks at (50,000), so there may be others." });
    let title = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = fitted(&opening, &items, cut);
    Ok(Fresh { count, kind: "new files", title, address: Some(root.display().to_string()), text, mark, missing: None })
}

/// The start of what a file says, where it is text or a PDF.
async fn file_text(chat: &Chat, root: &Path, path: &str, size: u64) -> String {
    use tokio::io::AsyncReadExt;
    if size > 20_000_000 {
        return String::new();
    }
    let (root, path) = (root.to_path_buf(), path.to_string());
    let Ok(Ok(opened)) = tokio::task::spawn_blocking(move || crate::folder::open(&root, &path)).await else { return String::new() };
    let pdf = opened.content_type.starts_with("application/pdf");
    if !pdf && !opened.kind.is_text() {
        return String::new();
    }
    let mut bytes = Vec::new();
    let most = if pdf { 20_000_000 } else { 4 * MOST as u64 };
    if tokio::fs::File::from_std(opened.file).take(most).read_to_end(&mut bytes).await.is_err() {
        return String::new();
    }
    match pdf {
        true => chat.web().pdf_text(bytes).await.unwrap_or_default().trim().to_string(),
        false => String::from_utf8_lossy(&bytes).trim().trim_end_matches('\u{FFFD}').to_string(),
    }
}

// ───────── a page ─────────

/// A line of a page as it is remembered: enough to know it again, and not what it says.
fn known_as(line: &str) -> String {
    Sha256::digest(line.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The lines of a page that were not there before.
fn new_lines<'a>(text: &'a str, before: Option<&HashSet<&str>>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).filter(|l| before.is_none_or(|b| !b.contains(known_as(l).as_str()))).filter(|l| seen.insert(*l)).collect()
}

async fn page(chat: &Chat, url: &str, mark: Option<&Value>) -> std::result::Result<Fresh, NotRead> {
    let (address, text) = chat.whole_page(url, &AtomicBool::new(false)).await.map_err(|e| format!("The page could not be read: {e}"))?;
    let before: Option<HashSet<&str>> = mark.and_then(|m| m["lines"].as_array()).map(|lines| lines.iter().filter_map(Value::as_str).collect());
    let fresh = new_lines(&text, before.as_ref());
    let opening = if before.is_some() { "What stands on the page now and did not at the last run:" } else { "The page as it is now:" };
    let body = fresh.join("\n");
    let shown = if body.is_empty() { opening.to_string() } else { format!("{opening}\n\n{}", cut(&body, MOST - 100)) };
    let mut lines: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(known_as).collect();
    lines.sort_unstable();
    lines.dedup();
    lines.truncate(LINES);
    Ok(Fresh { count: fresh.len(), kind: "page", title: address.clone(), address: Some(address), text: shown, mark: json!({ "lines": lines }), missing: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(uid: u32, date: i64, seen: bool) -> Summary {
        Summary {
            account: "a".into(),
            folder: "INBOX".into(),
            uid,
            from: "Ada".into(),
            to: "me".into(),
            cc: String::new(),
            subject: format!("No. {uid}"),
            date: Some(date),
            seen,
            size: 1,
            ..Summary::default()
        }
    }

    #[test]
    fn a_message_is_given_to_one_run_and_none_is_missed() {
        let uids = |list: Vec<Summary>, mark: &Value| unread_of(list, mark).iter().map(|m| m.uid).collect::<Vec<_>>();
        let first = vec![message(12, 120, false), message(11, 110, true), message(10, 100, false)];
        assert_eq!(uids(first, &Value::Null), [12, 10], "the first time, those not read yet");
        let mark = json!({ "uid": 12, "at": 125, "uids": [12, 11, 10] });
        // One that came since, read elsewhere or not; one dated in the past that arrived late; and one that slid into the
        // list because another was deleted.
        let then = vec![message(14, 130, true), message(13, 90, false), message(12, 120, false), message(9, 80, false)];
        assert_eq!(uids(then, &mark), [14, 13]);
        // Dated in the future, and given already: not given again and again.
        let mark = json!({ "uid": 20, "at": 200, "uids": [20] });
        assert!(uids(vec![message(20, 900, false)], &mark).is_empty());
        // The server began to count anew: the dates tell.
        assert_eq!(uids(vec![message(2, 230, false), message(1, 150, false)], &mark), [2]);
    }

    #[test]
    fn what_does_not_fit_is_cut_fairly_and_counted() {
        let item = |head: &str, long: usize| Item { head: head.into(), body: "x".repeat(long) };
        let text = fitted("Three:", &[item("one", 20), item("two", 9_000), item("three", 9_000)], cut);
        assert!(text.chars().count() <= MOST, "{}", text.chars().count());
        assert!(text.contains(&format!("one\n{}\n", "x".repeat(20))), "a short one is whole");
        let long: Vec<usize> = text.split("\n\n").skip(2).map(|p| p.chars().count()).collect();
        assert!(long.len() == 2 && long[0].abs_diff(long[1]) < 20 && long[0] > 2_000, "the long ones share: {long:?}");
        let many: Vec<Item> = (0..200).map(|n| item(&format!("{n}: {}", "a subject of some length ".repeat(3)), 10)).collect();
        let text = fitted("Many:", &many, cut);
        assert!(text.chars().count() <= MOST && text.contains("more, which did not fit here"), "{}", text.chars().count());
        assert_eq!(end_of("the oldest, the newest", 10), "…the newest");
    }

    #[test]
    fn a_folder_is_read_without_what_is_hidden_and_a_key_is_only_named() {
        let home = crate::testing::TempDir::new("demido-news-folder");
        std::fs::create_dir_all(home.join("notes")).unwrap();
        std::fs::create_dir_all(home.join("node_modules/x")).unwrap();
        for (path, text) in [("a.txt", "one"), ("notes/b.md", "two"), (".env", "KEY=1"), ("node_modules/x/c.js", "3")] {
            std::fs::write(home.join(path), text).unwrap();
        }
        let (files, whole) = files_of(&home);
        assert_eq!((files.keys().map(String::as_str).collect::<Vec<_>>(), whole), (vec!["a.txt", "notes/b.md"], true));
        assert!(is_secret("keys/server.PEM") && is_secret("my passwords.txt") && is_secret("id_ed25519") && !is_secret("notes/keyboard.md"));
        assert!(Source::Folder { path: "Downloads".into() }.check().is_err() && Source::Folder { path: "/".into() }.check().is_err());
        assert!(Source::Folder { path: home.join("notes").display().to_string() }.check().is_ok());
        assert!(Source::Page { url: "not an address".into() }.check().is_err());
    }

    #[test]
    fn a_page_gives_the_lines_that_are_new() {
        let first = "News\nThe herons are back.\n\nNews\n";
        assert_eq!(new_lines(first, None), ["News", "The herons are back."], "each line once");
        let known: Vec<String> = ["News", "The herons are back."].iter().map(|l| known_as(l)).collect();
        let before: HashSet<&str> = known.iter().map(String::as_str).collect();
        assert_eq!(new_lines("News\nTwo storks were seen.\nThe herons are back.", Some(&before)), ["Two storks were seen."]);
        assert!(new_lines(first, Some(&before)).is_empty());
    }

    #[test]
    fn what_is_shown_is_said_without_a_word_of_it() {
        assert_eq!(Source::Mail { account: None }.told(Some(3)), "(My new mail is shown to you as number 3: read it with read_shown(3).)");
        assert_eq!(Source::Chats { chat: None }.told(None), "(There is nothing new in my chats.)");
    }
}
