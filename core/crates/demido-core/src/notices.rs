//! What Demido tells the person when something needs them, or happened while they were elsewhere (DECISIONS I48): a
//! question or a plan that waits, what a schedule gave, a price alert, a call, a job of Demido's own that keeps failing.
//!
//! Each is said once, as an event of its own (`notice.new`) that the window and the desktop app both show, so that
//! neither works out for itself what is worth telling. Nothing new is kept for it: the notices that went by are read back
//! from the log of what happened, and so are the person's own words about them (cleared, taken off, seen, silenced).
//! Where a notice leads is always a place in Demido, made here from ids: no text in it is ever an address.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_stream::StreamExt;
use utoipa::ToSchema;

use crate::chat::Chat;
use crate::events::{Event, EventLog};
use crate::linked::Linked;
use crate::sessions::Sessions;
use crate::{Error, Result, now_ms};

/// Told, and not kept, when there is something to tell: `data` is the notice, and `quiet`.
pub const NEW: &str = "notice.new";

/// What the person did with the list.
const CLEARED: &str = "notices.cleared";
const TAKEN_OFF: &str = "notices.taken_off";
const SEEN: &str = "notices.seen";
const QUIET: &str = "notices.quiet";
/// These, and what is worth reading again later.
const ALL: [&str; 16] = [
    CLEARED,
    TAKEN_OFF,
    SEEN,
    QUIET,
    "permission.asked",
    "plan.proposed",
    "schedule.ran",
    "markets.alert",
    "linked.missed",
    "job.failing",
    "job.mended",
    "email.came",
    "email.back",
    "email.out",
    "email.sent",
    "email.account.state",
];
/// How many of the last things that happened are looked through: weeks of them, in some tens of milliseconds. A notice
/// from before that is in the log only, and so is what was done with it.
const FAR_BACK: i64 = 50_000;

/// The most the list has: what is older is in the log of what happened.
const MOST: usize = 60;
/// The longest silence that is asked for in one go: a week.
const LONGEST_QUIET_MINUTES: u32 = 7 * 24 * 60;
/// A session that asks again this soon after it asked is one the person is answering: that is in the list, and rings
/// nothing again.
const SAME_CONVERSATION_MS: i64 = 60_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Notice {
    /// Its number in the log. 0 for what is not in the list: a call that rings.
    pub seq: i64,
    pub at: i64,
    /// `question`, `plan`, `schedule`, `failed` (a schedule that failed, did not run or paused itself, or a job of Demido's
    /// own that keeps failing), `mended` (that job goes well again), `price`, `call`, `missed_call`, `mail` (new, or back from
    /// being put off) or `mail_out` (one that did not go, or went late).
    pub kind: String,
    /// What it is about: a session, a schedule, a symbol, a person.
    pub title: String,
    pub text: String,
    /// Where it leads: a place in Demido, as the window writes it (`/sessions/…`).
    pub path: String,
    /// It still waits for the person.
    pub waits: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct NoticesNow {
    /// The newest first.
    pub notices: Vec<Notice>,
    /// The number of the newest one the person has seen in the list.
    pub seen: i64,
    /// Until when nothing is shown as it comes. 0: it is shown.
    pub quiet_until: i64,
}

/// What the person does with the list. Only what is given is done.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NoticesChange {
    /// They have seen those up to this number.
    pub seen: Option<i64>,
    /// Those up to this number go: one that came meanwhile stays.
    pub clear: Option<i64>,
    /// This one goes.
    pub take_off: Option<i64>,
    /// Nothing is shown as it comes for so many minutes. 0: it is shown again.
    pub quiet_minutes: Option<u32>,
}

pub struct Notices {
    events: Arc<EventLog>,
    sessions: Arc<Sessions>,
    chat: Arc<Chat>,
    linked: Arc<Linked>,
}

/// An id or a symbol as a part of an address.
fn part(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_') { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn text_of(data: &Value, key: &str) -> String {
    data[key].as_str().unwrap_or_default().trim().to_string()
}

/// What a run of a schedule says (J6): what a task gave, a monitor that spoke up, a run that failed or did not run, a
/// schedule that paused itself. A monitor with nothing new says nothing, one that was deleted meanwhile neither, and each
/// says no more than the person wants of it (J22); that it paused itself is told in any case.
fn of_a_run(d: &Value) -> Option<(&'static str, String, String)> {
    let paused = d["paused"] == true;
    let wanted = match d["tell"].as_str() {
        Some("never") => false,
        Some("trouble") => matches!(d["state"].as_str(), Some("failed" | "skipped")),
        _ => true,
    };
    if d["deleted"] == true || (!paused && !wanted) {
        return None;
    }
    let title = [text_of(d, "watch"), text_of(d, "what")].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| "A schedule".into());
    let late = if d["late"] == true { " (late: the computer was asleep or Demido was not running at its time)" } else { "" };
    let note = text_of(d, "note");
    let (kind, text) = if paused {
        ("failed", format!("Paused itself. {}", d["paused_why"].as_str().unwrap_or(&note)))
    } else {
        match d["state"].as_str()? {
            "told" => ("schedule", note),
            "done" => ("schedule", format!("{note}{late}")),
            "failed" => ("failed", format!("Failed{late}. {note}")),
            "skipped" => ("failed", format!("Did not run. {note}")),
            _ => return None,
        }
    };
    // What it changed, said by Demido whatever its answer says (J15): the first two, and how many more.
    let made: Vec<_> = d["made"].as_array().into_iter().flatten().filter_map(|m| m["said"].as_str()).collect();
    let changed = match made.len() {
        0 => String::new(),
        n => format!(" It changed: {}{}.", made[..n.min(2)].join("; "), if n > 2 { format!(", and {} more", n - 2) } else { String::new() }),
    };
    Some((kind, title, format!("{text}{changed}").trim().to_string()))
}

/// What the person's mail says (Y31): what came, as they want to be told of it, and what they put off until now; a mail
/// that did not go, that nobody knows of, or that went late; a password that is refused. What they see happen, sent as it
/// should be, is not told.
fn of_mail(kind: &str, account: &str, d: &Value) -> Option<(&'static str, String, String, String)> {
    let folder = text_of(d, "folder");
    match kind {
        "email.came" if d["told"] == true => {
            let newest = &d["newest"][0];
            let (from, subject) = (sender(&text_of(newest, "from")), text_of(newest, "subject"));
            let subject = crate::email::titled(&subject);
            let more = d["count"].as_u64().unwrap_or(1).saturating_sub(1);
            let text = if more == 0 { subject } else { format!("{subject}, and {more} more") };
            Some(("mail", from, text, mail_path(account, &folder, newest)))
        }
        "email.back" => Some(("mail", sender(&text_of(d, "from")), format!("Back, as you asked: {}", crate::email::titled(&text_of(d, "subject"))), mail_path(account, &folder, d))),
        "email.out" => {
            let why = text_of(d, "problem");
            let text = match d["state"].as_str()? {
                "failed" | "held" => format!("Not sent. {why}"),
                "unknown" => format!("It is not known whether it went. {why}"),
                _ => return None,
            };
            Some(("mail_out", format!("Your mail to {}", others(&text_of(d, "to"))), text, "/email/outbox".into()))
        }
        "email.sent" if d["late"] == true => Some((
            "mail_out",
            format!("Your mail to {}", others(&text_of(d, "to"))),
            "Sent late: the computer was off or asleep, or Demido was not running, at the time you set.".into(),
            "/email".into(),
        )),
        "email.account.state" if d["refused"] == true => Some((
            "failed",
            text_of(d, "address"),
            "The mail server refused the password, so this account is no longer looked at. Give the new one in Email.".into(),
            format!("/email/{}", part(account)),
        )),
        _ => None,
    }
}

/// Where a job of Demido's own can be seen at work (`jobs.rs`), by its name there.
fn place_of_a_job(name: &str) -> &'static str {
    match name {
        "schedules" | "schedule tasks" => "/schedules",
        "alerts" => "/markets",
        "model care" => "/models",
        "tool updates" => "/tools",
        "mail" | "mail out" => "/email",
        _ => "/settings",
    }
}

/// What a chat service is called.
fn service_name(id: &str) -> &str {
    match id {
        "whatsapp" => "WhatsApp",
        "telegram" => "Telegram",
        "discord" => "Discord",
        other => other,
    }
}

/// Which notices ring, as they come.
#[derive(Default)]
struct Once {
    asked: HashMap<String, i64>,
    rang: HashSet<String>,
}

impl Once {
    /// `None`: it was told already. `Some(true)`: it is told quietly.
    fn how(&mut self, event: &Event, notice: &Notice) -> Option<bool> {
        match notice.kind.as_str() {
            // A call is told of each time something about it changes.
            "call" => self.rang.insert(text_of(&event.data, "id")).then_some(false),
            "question" | "plan" => {
                let before = self.asked.insert(notice.path.clone(), notice.at);
                Some(before.is_some_and(|at| notice.at - at < SAME_CONVERSATION_MS))
            }
            _ => Some(false),
        }
    }
}

impl Notices {
    pub fn new(events: Arc<EventLog>, sessions: Arc<Sessions>, chat: Arc<Chat>, linked: Arc<Linked>) -> Self {
        Self { events, sessions, chat, linked }
    }

    /// What an event tells the person, if anything. Nothing for what is gone since: a notice leads somewhere.
    fn of(&self, e: &Event) -> Option<Notice> {
        let d = &e.data;
        let about = e.subject.as_deref().unwrap_or_default();
        let notice = |kind: &str, title: String, text: String, path: String, waits: bool| Notice { seq: e.seq, at: e.at, kind: kind.into(), title, text, path, waits };
        match e.kind.as_str() {
            "permission.asked" => {
                let session = self.sessions.get(about).ok()?;
                let waits = self.chat.waiting_for(about).is_some_and(|q| d["id"] == q.id.as_str());
                Some(notice("question", session.title, text_of(d, "what"), format!("/sessions/{}", part(about)), waits))
            }
            "plan.proposed" => {
                let session = self.sessions.get(about).ok()?;
                let steps = d["steps"].as_array().map_or(0, Vec::len);
                let waits = self.chat.plan_waiting(about).is_some_and(|p| d["message_id"] == p.message_id.as_str());
                Some(notice("plan", session.title, format!("A plan of {steps} {}", if steps == 1 { "step" } else { "steps" }), format!("/sessions/{}", part(about)), waits))
            }
            "schedule.ran" => {
                let (kind, title, text) = of_a_run(d)?;
                let session = text_of(d, "session");
                let path = if self.sessions.get(&session).is_ok() { format!("/sessions/{}", part(&session)) } else { "/schedules".into() };
                Some(notice(kind, title, text, path, false))
            }
            "markets.alert" => {
                let (symbol, said) = (text_of(d, "symbol"), text_of(d, "said"));
                // What was said begins with the symbol, which is its title here.
                let text = said.strip_prefix(symbol.as_str()).unwrap_or(&said).trim();
                let text = text.chars().take(1).flat_map(char::to_uppercase).chain(text.chars().skip(1)).collect::<String>();
                (!symbol.is_empty() && !text.is_empty()).then(|| notice("price", symbol.clone(), text, format!("/markets?symbol={}", part(&symbol)), false))
            }
            "job.failing" => {
                let problem = text_of(d, "problem");
                let text = format!("This keeps failing. {}. Demido goes on trying, and says when it works again.", problem.trim_end_matches('.'));
                Some(notice("failed", text_of(d, "what"), text, place_of_a_job(about).into(), false))
            }
            kind if kind.starts_with("email.") => {
                let (kind, title, text, path) = of_mail(kind, about, d)?;
                Some(notice(kind, title, text, path, false))
            }
            "job.mended" => Some(notice("mended", text_of(d, "what"), "Working again.".into(), place_of_a_job(about).into(), false)),
            "linked.missed" => {
                let account = self.linked.get(about).ok()?;
                let chat = text_of(d, "chat");
                let name = self.linked.chats(about).ok()?.into_iter().find(|c| c.id == chat)?.name;
                let text = format!("Missed {} call on {}", if d["video"] == true { "video" } else { "voice" }, service_name(&account.service));
                Some(notice("missed_call", name, text, chat_path(&account.service, about, &chat), false))
            }
            "linked.call" if d["state"] == "ringing" => {
                let service = text_of(d, "service");
                let text = format!("{} {} call", service_name(&service), if d["video"] == true { "video" } else { "voice" });
                Some(notice("call", text_of(d, "name"), text, chat_path(&service, about, &text_of(d, "chat")), true))
            }
            _ => None,
        }
    }

    /// The list, as the person left it.
    pub fn now(&self) -> Result<NoticesNow> {
        let mut now = NoticesNow { notices: Vec::new(), seen: 0, quiet_until: 0 };
        let (mut cleared, mut quiet) = (0, None);
        let mut off = HashSet::new();
        // The newest first: what the person did with a notice comes before the notice itself.
        for e in self.events.of_kinds(&ALL, FAR_BACK)? {
            let number = |key: &str| e.data[key].as_i64().unwrap_or(0);
            match e.kind.as_str() {
                // The furthest of them: a window that was behind brings nothing back.
                CLEARED => cleared = cleared.max(number("upto")),
                SEEN => now.seen = now.seen.max(number("upto")),
                QUIET => _ = quiet.get_or_insert(number("until")),
                TAKEN_OFF => _ = off.insert(number("seq")),
                _ if now.notices.len() < MOST && e.seq > cleared && !off.contains(&e.seq) => now.notices.extend(self.of(&e)),
                _ => {}
            }
        }
        now.quiet_until = quiet.filter(|until| *until > now_ms()).unwrap_or(0);
        Ok(now)
    }

    pub fn change(&self, change: &NoticesChange) -> Result<NoticesNow> {
        if change.quiet_minutes.is_some_and(|m| m > LONGEST_QUIET_MINUTES) {
            return Err(Error::Invalid("Notices can be silenced for a week at most, in one go.".into()));
        }
        // Never past what there is: a number from nowhere would hide what is still to come.
        let newest = self.events.newest()?;
        if let Some(n) = change.seen {
            self.events.append(SEEN, None, json!({ "upto": n.clamp(0, newest) }))?;
        }
        if let Some(n) = change.clear {
            self.events.append(CLEARED, None, json!({ "upto": n.clamp(0, newest) }))?;
        }
        if let Some(n) = change.take_off {
            self.events.append(TAKEN_OFF, None, json!({ "seq": n }))?;
        }
        if let Some(minutes) = change.quiet_minutes {
            let until = if minutes == 0 { 0 } else { now_ms() + i64::from(minutes) * 60_000 };
            self.events.append(QUIET, None, json!({ "until": until }))?;
        }
        self.now()
    }

    /// Says what there is to tell, as it happens, for as long as the core runs.
    pub async fn watch(self) {
        let mut news = Box::pin(self.events.follow(None));
        let mut once = Once::default();
        while let Some(event) = news.next().await {
            let Some(notice) = self.of(&event) else { continue };
            let Some(quietly) = once.how(&event, &notice) else { continue };
            let quiet = quietly || self.now().is_ok_and(|now| now.quiet_until > 0);
            let mut data = serde_json::to_value(&notice).unwrap_or_default();
            data["quiet"] = json!(quiet);
            self.events.tell(NEW, None, data);
        }
    }
}

/// Who a mail is from, as it is said: the name, or else the address.
fn sender(from: &str) -> String {
    let name = from.split_once('<').map_or(from, |(name, _)| name).trim().trim_matches('"').trim();
    let name = if name.is_empty() { from.trim_matches(['<', '>', ' ']) } else { name };
    if name.is_empty() { "Nobody named".into() } else { name.to_string() }
}

/// Whom a mail goes to, in few words: the first of them, and how many more.
fn others(to: &str) -> String {
    let all = crate::email::each(to);
    let first = all.first().map(|t| sender(t)).unwrap_or_default();
    if all.len() > 1 { format!("{first} and {} more", all.len() - 1) } else { first }
}

/// A mail's address in the window (I40).
fn mail_path(account: &str, folder: &str, m: &Value) -> String {
    let folder = if folder.is_empty() { "INBOX" } else { folder };
    format!("/email/{}/{}?m={}", part(account), part(folder), part(&format!("{account}/{folder}/{}", m["uid"].as_u64().unwrap_or(0))))
}

/// A chat's address in the window (I40).
fn chat_path(service: &str, account: &str, chat: &str) -> String {
    format!("/messages/{}?account={}&chat={}", part(service), part(account), part(chat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_says_what_it_gave_and_a_monitor_with_nothing_new_says_nothing() {
        let said = |d: Value| of_a_run(&d);
        assert_eq!(said(json!({ "state": "done", "what": "Morning report", "note": "3 new emails." })), Some(("schedule", "Morning report".into(), "3 new emails.".into())));
        let failed = said(json!({ "state": "failed", "watch": "Price of oats", "what": "x", "note": "No answer.", "late": true })).unwrap();
        assert_eq!((failed.0, failed.1.as_str()), ("failed", "Price of oats"));
        assert_eq!(failed.2, "Failed (late: the computer was asleep or Demido was not running at its time). No answer.");
        assert_eq!(said(json!({ "state": "done", "paused": true, "paused_why": "It failed three times." })).unwrap().2, "Paused itself. It failed three times.");
        assert_eq!(said(json!({ "state": "quiet" })), None);
        // No more than the person wants of it, but always that it paused itself; and nothing of one that was deleted.
        let of = |state: &str, tell: &str, paused: bool| said(json!({ "state": state, "note": "x", "tell": tell, "paused": paused })).is_some();
        assert_eq!(
            [of("done", "all", false), of("done", "trouble", false), of("failed", "trouble", false), of("skipped", "trouble", false), of("failed", "never", false), of("failed", "never", true)],
            [true, false, true, true, false, true]
        );
        assert_eq!(said(json!({ "state": "failed", "deleted": true, "paused": true })), None);
        let made = said(json!({ "state": "done", "what": "x", "note": "Done.", "made": [{ "said": "wrote a.md" }, { "said": "wrote b.md" }, { "said": "sent a mail" }] })).unwrap();
        assert_eq!(made.2, "Done. It changed: wrote a.md; wrote b.md, and 1 more.");
    }

    /// Safety: whatever a name or an id holds, a notice leads to a place in Demido.
    #[test]
    fn where_a_notice_leads_is_never_what_someone_wrote() {
        assert_eq!(chat_path("whatsapp", "a", "39 1@s.net&message=x#/settings"), "/messages/whatsapp?account=a&chat=39%201%40s.net%26message%3Dx%23%2Fsettings");
        assert_eq!(part("https://evil.example/?d=1"), "https%3A%2F%2Fevil.example%2F%3Fd%3D1");
        assert_eq!(part("BTC/EUR"), "BTC%2FEUR");
    }

    #[test]
    fn mail_is_told_when_it_is_news_and_leads_to_itself() {
        let came =
            |told: bool, count: u32| json!({ "folder": "INBOX", "count": count, "told": told, "newest": [{ "from": "\"Keller, Anna\" <anna@mail.example>", "subject": "Lunch?m=x&y", "uid": 7 }] });
        let (kind, title, text, path) = of_mail("email.came", "ab12", &came(true, 3)).unwrap();
        assert_eq!((kind, title.as_str(), text.as_str(), path.as_str()), ("mail", "Keller, Anna", "Lunch?m=x&y, and 2 more", "/email/ab12/INBOX?m=ab12%2FINBOX%2F7"));
        assert_eq!(of_mail("email.came", "ab12", &came(false, 3)), None, "not what the person does not want to hear of");
        let out = |state: &str| of_mail("email.out", "ab12", &json!({ "state": state, "to": "Ada <ada@x.example>, bo@x.example, cy@x.example", "problem": "The server said no." }));
        assert!(["waiting", "sending", "sent", "taken back"].iter().all(|s| out(s).is_none()));
        let (_, title, text, path) = out("unknown").unwrap();
        assert_eq!((title.as_str(), text.as_str(), path.as_str()), ("Your mail to Ada and 2 more", "It is not known whether it went. The server said no.", "/email/outbox"));
        assert!(of_mail("email.sent", "ab12", &json!({ "late": false, "to": "a@x.example" })).is_none() && of_mail("email.sent", "ab12", &json!({ "late": true, "to": "a@x.example" })).is_some());
    }

    #[test]
    fn a_call_rings_once_and_a_session_that_goes_on_asking_does_not_ring_again() {
        let mut once = Once::default();
        let event = |id: &str| Event { data: json!({ "id": id }), ..Event::default() };
        let of = |kind: &str, path: &str, at: i64| Notice { kind: kind.into(), path: path.into(), at, ..Notice::default() };
        assert_eq!(once.how(&event("c1"), &of("call", "/messages/x", 1)), Some(false));
        assert_eq!(once.how(&event("c1"), &of("call", "/messages/x", 2)), None, "the same call, told of again");
        assert_eq!(once.how(&event("c2"), &of("call", "/messages/x", 3)), Some(false));
        assert_eq!(once.how(&event("q1"), &of("question", "/sessions/a", 0)), Some(false));
        assert_eq!(once.how(&event("q2"), &of("question", "/sessions/a", 20_000)), Some(true));
        assert_eq!(once.how(&event("q3"), &of("question", "/sessions/b", 21_000)), Some(false), "another session");
        assert_eq!(once.how(&event("q4"), &of("question", "/sessions/a", 200_000)), Some(false), "much later");
    }
}
