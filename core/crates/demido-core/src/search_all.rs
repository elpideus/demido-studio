//! One search across all of Demido (DECISIONS I38): the sessions, the chats, the mail, the notes of every vault, the
//! files, models, characters, schedules, tools and the person's own apps, in one answer of one shape.
//!
//! - Each part is searched by its own search (`sessions::find`, `linked`, `email::kept`, a vault's index), in one
//!   language (`sessions::find::Query`). Nothing is kept for this one: no index, no second copy of what was said.
//! - Names come first: a search that is not `deep` reads only what things are called. A deep one reads what is in them
//!   too, and holds the names as well: it takes the first one's place.
//! - Each part has its own thread and a time limit. One that is slow or broken is named in the answer (`missed`), and
//!   holds nobody up.
//! - A search nobody waits for any more is ended: the window's next one, a letter later, stops this one.
//! - Only what is kept on this computer is read. No mail server, chat service or website is asked: for mail that is only
//!   on its server, the answer says so (`elsewhere`).
//! - Keys, passwords and settings' values are not searched at all.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use utoipa::ToSchema;

use crate::sessions::find::{Query, fold};
use crate::{Error, Result, now_ms};

/// What can be searched, each by itself: what `kinds` names.
pub const PARTS: [&str; 11] = ["sessions", "chats", "mail", "notes", "files", "models", "characters", "schedules", "tools", "apps", "pages"];
/// How long a part may take over its names, and over all it has.
const NAMES_TAKE: Duration = Duration::from_millis(400);
const ALL_TAKES: Duration = Duration::from_secs(6);
/// The most names of files that are looked at in one place.
const MOST_NAMES: usize = 200_000;
/// The most pages the person was on that are looked at, the last first.
const PAGES_LOOKED_AT: usize = 20_000;
/// How deep in a folder names are looked at.
const DEEPEST: usize = 24;

/// How good an answer something is, from 0 to 110: the window puts its own (the apps, the settings) among them by the
/// same numbers (`data/find.ts`).
mod score {
    /// The words are its whole name.
    pub const WHOLE: u32 = 100;
    /// Its name begins with them.
    pub const BEGINS: u32 = 90;
    /// Each begins a word of its name.
    pub const WORDS: u32 = 80;
    /// They are somewhere in its name.
    pub const NAME: u32 = 65;
    /// They are in the subject of a mail, or who it is from: a mailbox has many of those.
    pub const SUBJECT: u32 = 55;
    /// Some are only in what is said about it.
    pub const ABOUT: u32 = 45;
    /// One letter of its name is another than was typed.
    pub const NEAR: u32 = 30;
    /// They are in what is in it.
    pub const INSIDE: u32 = 20;
}

/// Something a search found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = SearchHit)]
pub struct Hit {
    /// `session`, `chat`, `message`, `mail`, `note`, `file`, `folder`, `place` (of Files), `model`, `character`,
    /// `schedule`, `tool`, `app`, `bookmark` or `page` (one of the web the person was on).
    pub kind: String,
    /// Its own among everything that can be found, and the same in every answer.
    pub key: String,
    /// What it is called: for a message, its chat.
    pub title: String,
    /// Who wrote it: for a message in a group, and a mail. `null` for a message of the only other one in a chat.
    pub who: Option<String>,
    /// The person wrote it themselves.
    pub mine: bool,
    /// Where it is, in words: a vault and a folder in it, a mail account.
    pub within: Option<String>,
    /// The piece of it that has the words, or what is said about it.
    pub text: Option<String>,
    /// Words of its name that are one letter other than what was typed: marked as found too.
    pub near: Vec<String>,
    /// When it was said, sent or changed.
    pub at: Option<i64>,
    /// How good an answer it is: the higher the better.
    pub score: u32,
    pub open: Open,
}

/// What opens it. Which of these there are goes by its kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = SearchOpens)]
pub struct Open {
    /// The session, the account, or the place of Files it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// For a chat: `whatsapp`, `telegram` or `discord`. For a tool: `installed`, `servers` or `skills`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub among: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// A mail's folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The message, the mail's number, the path, or the thing's own id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The line of a note, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// What was found in a session's message, as it is written there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit: Option<String>,
}

/// How many were found in a part, those not given included: of the chats in each account, of the notes in each vault.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SearchCount)]
pub struct Count {
    pub part: String,
    /// For the chats: which service's.
    pub among: Option<String>,
    /// The account, or the vault.
    pub of: Option<String>,
    /// What that is called, where the service has more than one, or there is more than one vault.
    pub name: Option<String>,
    pub found: usize,
}

/// A part that did not answer, or not whole.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SearchMissed)]
pub struct Missed {
    pub part: String,
    /// It took too long, rather than failed.
    pub slow: bool,
    /// What went wrong, for a person.
    pub why: String,
}

/// Where more may be that Demido does not keep: a mail account's server.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SearchElsewhere)]
pub struct Elsewhere {
    pub part: String,
    /// The account.
    pub of: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = SearchAnswer)]
pub struct Answer {
    /// The best first, whatever their kind.
    pub hits: Vec<Hit>,
    pub found: Vec<Count>,
    pub missed: Vec<Missed>,
    pub elsewhere: Vec<Elsewhere>,
}

/// How many were found in one place: see `Count`.
#[derive(Default)]
struct Tally {
    among: Option<String>,
    of: Option<String>,
    name: Option<String>,
    found: usize,
    /// How many of those are only near what was typed.
    near: usize,
}

impl Tally {
    fn count(&mut self, hits: &[Hit]) {
        self.found += hits.len();
        self.near += hits.iter().filter(|h| !h.near.is_empty()).count();
    }
}

/// What one part found.
#[derive(Default)]
struct Part {
    hits: Vec<Hit>,
    found: Vec<Tally>,
    missed: Vec<(bool, String)>,
    elsewhere: Vec<(String, String)>,
}

impl Part {
    /// Its hits, the best first, and at most so many.
    fn of(mut hits: Vec<Hit>, most: usize) -> Self {
        let mut all = Tally::default();
        all.count(&hits);
        best_first(&mut hits);
        hits.truncate(most);
        Self { hits, found: vec![all], ..Self::default() }
    }

    fn cut_short(&mut self, what: &str) {
        self.missed.push((true, format!("There was no time to look through all of {what}.")));
    }
}

fn best_first(hits: &mut [Hit]) {
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| b.at.cmp(&a.at)).then_with(|| a.title.cmp(&b.title)));
}

/// Whether a search is still waited for: until its time is up, or whoever asked is gone.
#[derive(Clone)]
struct Wanted {
    gone: Arc<AtomicBool>,
    until: Instant,
}

impl Wanted {
    fn no_more(&self) -> bool {
        self.gone.load(Ordering::Relaxed) || Instant::now() >= self.until
    }
}

/// Held by the one who waits: a request whose window went on to its next search is dropped, and this with it.
struct Waiting(Arc<AtomicBool>);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

type Doing = Pin<Box<dyn Future<Output = Result<Part>> + Send>>;

/// A part's search on a thread of its own.
fn apart(f: impl FnOnce() -> Result<Part> + Send + 'static) -> Doing {
    Box::pin(async move { tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))? })
}

/// Every part at once, each for at most so long, in one answer. What is one letter off is only for when nothing is right
/// in any of them: with a train found, a trail is not what was meant.
async fn together(parts: Vec<(&'static str, Doing)>, limit: Duration) -> Answer {
    let done = futures_util::future::join_all(parts.into_iter().map(|(name, doing)| async move { (name, tokio::time::timeout(limit, doing).await) })).await;
    let right = done.iter().any(|(_, done)| matches!(done, Ok(Ok(p)) if p.hits.iter().any(|h| h.near.is_empty())));
    let mut answer = Answer::default();
    for (part, done) in done {
        let missed = |slow: bool, why: String| Missed { part: part.into(), slow, why };
        match done {
            Ok(Ok(mut p)) => {
                if right {
                    p.hits.retain(|h| h.near.is_empty());
                    p.found.iter_mut().for_each(|t| t.found = t.found.saturating_sub(t.near));
                }
                answer.hits.extend(p.hits);
                answer.found.extend(p.found.into_iter().filter(|t| t.found > 0).map(|t| Count { part: part.into(), among: t.among, of: t.of, name: t.name, found: t.found }));
                answer.missed.extend(p.missed.into_iter().map(|(slow, why)| missed(slow, why)));
                answer.elsewhere.extend(p.elsewhere.into_iter().map(|(of, name)| Elsewhere { part: part.into(), of, name }));
            }
            Ok(Err(e)) => answer.missed.push(missed(false, e.to_string())),
            Err(_) => answer.missed.push(missed(true, "It did not answer in time.".into())),
        }
    }
    best_first(&mut answer.hits);
    answer
}

/// How much sooner something of today is shown than the same of long ago.
fn lately(at: Option<i64>) -> u32 {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    match at.map(|at| (now_ms() - at) / DAY) {
        Some(..1) => 9,
        Some(..7) => 7,
        Some(..31) => 5,
        Some(..366) => 2,
        _ => 0,
    }
}

/// The words of a name, as it is written.
fn words_of(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// How well something answers to the words by its name, and by what is said about it: 0 for not at all.
fn by_name(q: &Query, name: &str, about: &str) -> u32 {
    let (name, about) = (fold(name), fold(about));
    if q.words.is_empty() || q.of_sessions() || q.not.iter().any(|w| name.contains(w.as_str()) || about.contains(w.as_str())) {
        return 0;
    }
    let (mut all_begin, mut all_named) = (true, true);
    for w in &q.words {
        let begins = words_of(&name).any(|x| x.starts_with(w.as_str()));
        let named = begins || name.contains(w.as_str());
        // A word about it counts from its start: "pin" is not in "typing".
        if !named && !(about.starts_with(w.as_str()) || about.match_indices(w.as_str()).any(|(at, _)| !about[..at].ends_with(char::is_alphanumeric))) {
            return 0;
        }
        all_begin &= begins;
        all_named &= named;
    }
    let typed = q.words.join(" ");
    match () {
        _ if name == typed => score::WHOLE,
        _ if name.starts_with(&typed) => score::BEGINS,
        _ if all_begin => score::WORDS,
        _ if all_named => score::NAME,
        _ => score::ABOUT,
    }
}

/// Whether a word is another, or the beginning of it, but for one letter: another, one too many, one too few, or two
/// that changed places. The first one is as typed.
fn is_near(typed: &str, other: &str) -> bool {
    let (t, o): (Vec<char>, Vec<char>) = (typed.chars().collect(), other.chars().collect());
    if t.len() < 5 || o.len() + 1 < t.len() || t[0] != o[0] {
        return false;
    }
    let at = t.iter().zip(&o).take_while(|(a, b)| a == b).count();
    let (t, o) = (&t[at..], &o[at..]);
    let rest = |t: &[char], from: usize| o.get(from..).is_some_and(|o| o.starts_with(t));
    t.is_empty() || rest(&t[1..], 1) || rest(t, 1) || rest(&t[1..], 0) || (t.len() > 1 && o.len() > 1 && t[0] == o[1] && t[1] == o[0] && rest(&t[2..], 2))
}

/// The words of a name that are one letter other than what was typed, when each word typed is in the name or near a
/// word of it.
fn near(q: &Query, name: &str) -> Option<Vec<String>> {
    if q.words.is_empty() || q.of_sessions() || !q.not.is_empty() {
        return None;
    }
    let folded = fold(name);
    let mut other = Vec::new();
    for w in q.words.iter().filter(|w| !folded.contains(w.as_str())) {
        other.push(words_of(name).find(|x| is_near(w, &fold(x)))?.to_string());
    }
    (!other.is_empty()).then_some(other)
}

/// Those of a list that answer by their names; only when none does, those with one letter other than typed.
fn named<T>(q: &Query, all: impl IntoIterator<Item = T>, of: impl Fn(&T) -> (String, String), hit: impl Fn(T) -> Hit) -> Vec<Hit> {
    let (mut found, mut close) = (Vec::new(), Vec::new());
    for one in all {
        let (name, about) = of(&one);
        let score = by_name(q, &name, &about);
        if score > 0 {
            let h = hit(one);
            found.push(Hit { score: score + lately(h.at), ..h });
        } else if found.is_empty()
            && let Some(near) = near(q, &name)
        {
            let h = hit(one);
            close.push(Hit { score: score::NEAR + lately(h.at), near, ..h });
        }
    }
    if found.is_empty() { close } else { found }
}

/// The piece of a text around the first of the words.
fn piece(q: &Query, text: &str) -> String {
    let (before, hit, after) = q.cut(text);
    format!("{before}{hit}{after}")
}

/// Who a mail is from, as a person says it: `Anna Keller` of `Anna Keller <anna@mail.example>`.
fn person_of(from: &str) -> String {
    let name = from.split_once('<').map_or("", |(name, _)| name.trim().trim_matches('"'));
    if name.is_empty() { from.trim().trim_matches(['<', '>']).to_string() } else { name.to_string() }
}

/// The parts of the core that are searched.
#[derive(Clone)]
pub struct Everything {
    pub sessions: Arc<crate::sessions::Sessions>,
    pub linked: Arc<crate::linked::Linked>,
    pub mail: Arc<crate::email::Mail>,
    pub vaults: Arc<crate::vaults::Vaults>,
    pub engine: Arc<crate::engine::Engine>,
    pub characters: Arc<crate::characters::Characters>,
    pub schedules: Arc<crate::schedules::Scheduler>,
    pub packages: Arc<crate::packages::Packages>,
    pub apps: Arc<crate::apps::Apps>,
    /// The person's bookmarks and the pages they were on (Z29).
    pub pages: Option<Arc<crate::browser::kept::Kept>>,
}

impl Everything {
    /// What answers to the words, in some parts or in all of them: at most `most` of each.
    pub async fn search(&self, typed: &str, only: Option<&[&str]>, deep: bool, most: usize) -> Result<Answer> {
        if let Some(unknown) = only.unwrap_or_default().iter().find(|p| !PARTS.contains(p)) {
            return Err(Error::Invalid(format!("There is no \"{unknown}\" to search. There are: {}.", PARTS.join(", "))));
        }
        let q = Arc::new(Query::from(typed));
        if q.words.is_empty() && !q.of_sessions() {
            return Ok(Answer::default());
        }
        let limit = if deep { ALL_TAKES } else { NAMES_TAKE };
        let waiting = Waiting(Arc::default());
        // A part that looks at the time itself ends a little before it is up, and gives what it has.
        let wanted = Wanted { gone: waiting.0.clone(), until: Instant::now() + limit * 9 / 10 };
        let parts = PARTS.into_iter().filter(|p| only.is_none_or(|only| only.contains(p))).map(|p| (p, self.part(p, typed, &q, deep, most, &wanted))).collect();
        Ok(together(parts, limit).await)
    }

    fn part(&self, part: &str, typed: &str, q: &Arc<Query>, deep: bool, most: usize, wanted: &Wanted) -> Doing {
        let (all, q, wanted, typed) = (self.clone(), q.clone(), wanted.clone(), typed.to_string());
        match part {
            "sessions" => apart(move || all.in_sessions(&typed, &q, deep, most, &wanted)),
            "chats" => apart(move || all.in_chats(&q, deep, most, &wanted)),
            "mail" if deep => apart(move || all.in_mail(&q, most, &wanted)),
            "notes" => apart(move || all.in_notes(&typed, &q, deep, most, &wanted)),
            "files" => apart(move || all.in_files(&q, deep, most, &wanted)),
            "models" => Box::pin(async move { all.in_models(&q, most).await }),
            "characters" => apart(move || all.in_characters(&q, most)),
            "schedules" => apart(move || all.in_schedules(&q, most)),
            "tools" => apart(move || all.in_tools(&q, most)),
            "apps" => apart(move || all.in_apps(&q, most)),
            "pages" => apart(move || all.in_pages(&q, most)),
            // A mail's names are its subjects, and a mailbox is read whole for them too: that is for the deep one.
            _ => Box::pin(async { Ok(Part::default()) }),
        }
    }

    fn in_sessions(&self, typed: &str, q: &Query, deep: bool, most: usize, wanted: &Wanted) -> Result<Part> {
        let all = self.sessions.list()?;
        let found = self.sessions.find_among(all.iter(), typed, deep, &|| wanted.no_more())?;
        let hit = |s: &crate::sessions::Session| Hit {
            kind: "session".into(),
            key: format!("session:{}", s.id),
            title: s.title.clone(),
            at: Some(s.updated_at),
            open: Open { of: Some(s.id.clone()), ..Open::default() },
            ..Hit::default()
        };
        if found.is_empty() {
            return Ok(Part::of(named(q, &all, |s| (s.title.clone(), String::new()), hit), most));
        }
        let groups: HashMap<String, String> = self.sessions.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
        // Its group and its tags that hold what its title does not: why it was found.
        let why = |s: &crate::sessions::Session| {
            let missing = q.bits() & !q.bits_in(&fold(&s.title));
            let all = s.group_id.iter().filter_map(|g| groups.get(g)).chain(&s.tags);
            let why: Vec<&str> = all.filter(|name| q.bits_in(&fold(name)) & missing != 0).map(String::as_str).collect();
            (!why.is_empty()).then(|| why.join(" · "))
        };
        let by_id: HashMap<&str, &crate::sessions::Session> = all.iter().map(|s| (s.id.as_str(), s)).collect();
        let hits = found
            .iter()
            .filter_map(|f| {
                let s = by_id.get(f.session.as_str())?;
                let h = Hit { within: if f.by_name { why(s) } else { None }, ..hit(s) };
                // Its tag or its group, when it is not its title.
                let score = if f.by_name { by_name(q, &h.title, "").max(score::ABOUT) } else { score::INSIDE } + lately(h.at);
                // One found by its name is opened as it is; one found by what was said, there.
                Some(match f.said.first().filter(|_| !f.by_name) {
                    Some(bit) => Hit {
                        score,
                        text: Some(format!("{}{}{}", bit.before, bit.hit, bit.after)),
                        mine: bit.role == "user",
                        open: Open { id: Some(bit.message.clone()), hit: Some(bit.hit.clone()), ..h.open },
                        ..h
                    },
                    None => Hit { score, ..h },
                })
            })
            .collect();
        let mut part = Part::of(hits, most);
        if wanted.no_more() {
            part.cut_short("what was said");
        }
        Ok(part)
    }

    fn in_chats(&self, q: &Query, deep: bool, most: usize, wanted: &Wanted) -> Result<Part> {
        let accounts = self.linked.all()?;
        let mut chats = Vec::new();
        for a in &accounts {
            chats.extend(self.linked.chats(&a.id)?.into_iter().map(|c| (a, c)));
        }
        // Which account a chat is in is said where the service has more than one; by its number or username too, where two
        // are called the same.
        let which = |a: &crate::linked::Account| {
            let others: Vec<&crate::linked::Account> = accounts.iter().filter(|x| x.service == a.service && x.id != a.id).collect();
            let alone = !a.name.is_empty() && others.iter().all(|x| x.name != a.name);
            let said: Vec<&str> = [Some(&a.name), (!alone).then_some(&a.handle)].into_iter().flatten().map(String::as_str).filter(|s| !s.is_empty()).collect();
            (!others.is_empty() && !said.is_empty()).then(|| said.join(" "))
        };
        let within = |a: &crate::linked::Account, c: &crate::linked::Chat| {
            let all: Vec<String> = [c.place.clone(), which(a)].into_iter().flatten().filter(|s| !s.is_empty()).collect();
            (!all.is_empty()).then(|| all.join(" · "))
        };
        let mut found: Vec<Tally> = accounts.iter().map(|a| Tally { among: Some(a.service.clone()), of: Some(a.id.clone()), name: which(a), ..Tally::default() }).collect();
        let mut names = named(
            q,
            chats.iter().filter(|(_, c)| !crate::linked::is_placeholder(&c.name, &c.id)),
            |(_, c)| (c.name.clone(), c.place.clone().unwrap_or_default()),
            |(a, c)| Hit {
                kind: "chat".into(),
                key: format!("chat:{}:{}", a.id, c.id),
                title: c.name.clone(),
                within: within(a, c),
                at: c.last_at.filter(|at| *at > 0),
                open: Open { of: Some(a.id.clone()), among: Some(a.service.clone()), chat: Some(c.id.clone()), ..Open::default() },
                ..Hit::default()
            },
        );
        for h in &names {
            found.iter_mut().filter(|t| t.of == h.open.of).for_each(|t| t.count(std::slice::from_ref(h)));
        }
        best_first(&mut names);
        names.truncate(most);
        let mut part = Part { hits: names, ..Part::default() };
        if deep {
            let said = self.linked.find_said(None, None, q, most, &|| wanted.no_more())?;
            for t in &mut found {
                t.found += t.of.as_ref().and_then(|id| said.count.get(id)).copied().unwrap_or(0);
            }
            let by_id: HashMap<(&str, &str), &(&crate::linked::Account, crate::linked::Chat)> = chats.iter().map(|x| ((x.0.id.as_str(), x.1.id.as_str()), x)).collect();
            part.hits.extend(said.lines.into_iter().filter_map(|(account, line)| {
                let (a, c) = by_id.get(&(account.as_str(), line.chat.as_str()))?;
                Some(Hit {
                    kind: "message".into(),
                    key: format!("message:{account}:{}:{}", line.chat, line.id),
                    title: if crate::linked::is_placeholder(&c.name, &c.id) { line.from_name.clone() } else { c.name.clone() },
                    who: (!line.mine && c.kind != "direct" && c.kind != "secret").then(|| line.from_name.clone()),
                    mine: line.mine,
                    within: within(a, c),
                    text: Some(piece(q, &line.text)),
                    at: Some(line.at),
                    score: score::INSIDE + lately(Some(line.at)),
                    open: Open { of: Some(account.clone()), among: Some(a.service.clone()), chat: Some(line.chat.clone()), id: Some(line.id.clone()), ..Open::default() },
                    ..Hit::default()
                })
            }));
            if !said.whole {
                part.cut_short("the messages");
            }
        }
        part.found = found;
        Ok(part)
    }

    fn in_mail(&self, q: &Query, most: usize, wanted: &Wanted) -> Result<Part> {
        let accounts = self.mail.accounts()?;
        let kept = self.mail.find_kept(None, q, most, &|| wanted.no_more())?;
        let hits = kept
            .mail
            .into_iter()
            .map(|(m, text)| {
                let from = person_of(&m.from);
                let account = accounts.iter().find(|a| a.id == m.account && accounts.len() > 1).map(|a| a.address.as_str());
                let folder = (!m.folder.eq_ignore_ascii_case("INBOX")).then(|| m.folder.rsplit(['/', '.']).next().unwrap_or(&m.folder));
                let within = account.into_iter().chain(folder).collect::<Vec<_>>().join(" · ");
                let named = by_name(q, &m.subject, &format!("{} {}", m.from, m.to));
                Hit {
                    kind: "mail".into(),
                    key: format!("mail:{}:{}:{}", m.account, m.folder, m.uid),
                    title: crate::email::titled(&m.subject),
                    who: Some(from),
                    within: Some(within).filter(|w| !w.is_empty()),
                    text: text.filter(|t| q.bits_in(&fold(t)) != 0).map(|t| piece(q, &t)),
                    at: m.date,
                    score: if named > 0 { score::SUBJECT } else { score::INSIDE } + lately(m.date),
                    open: Open { of: Some(m.account), folder: Some(m.folder), id: Some(m.uid.to_string()), ..Open::default() },
                    ..Hit::default()
                }
            })
            .collect();
        let mut part = Part { found: vec![Tally { found: kept.count, ..Tally::default() }], ..Part::of(hits, most) };
        // Demido keeps the newest of each mailbox, and the text of what was opened. The rest is on the server.
        part.elsewhere = accounts.into_iter().filter(|a| a.incoming != "pop3").map(|a| (a.id, a.address)).collect();
        if !kept.whole {
            part.cut_short("the mail");
        }
        Ok(part)
    }

    fn in_notes(&self, typed: &str, q: &Query, deep: bool, most: usize, wanted: &Wanted) -> Result<Part> {
        let (mut hits, mut found, mut missed) = (Vec::new(), Vec::new(), Vec::new());
        let vaults: Vec<crate::places::Place> = self.vaults.places().list()?.into_iter().filter(|p| p.kind == "vault" && !p.missing).collect();
        let several = vaults.len() > 1;
        for place in vaults {
            if wanted.no_more() {
                missed.push((true, format!("The vault \"{}\" was not read in time.", place.name)));
                continue;
            }
            let index = match self.vaults.index(&place) {
                Ok(index) => index,
                Err(e) => {
                    missed.push((false, e.to_string()));
                    continue;
                }
            };
            let index = index.read().unwrap_or_else(|e| e.into_inner());
            let hit = |path: &str, title: &str, at: Option<i64>| Hit {
                kind: "note".into(),
                key: format!("note:{}:{path}", place.id),
                title: title.into(),
                within: Some(within(&place.name, path)),
                at,
                open: Open { of: Some(place.id.clone()), id: Some(path.into()), ..Open::default() },
                ..Hit::default()
            };
            let inside = if deep { index.search(typed, usize::MAX) } else { Vec::new() };
            let mut here: Vec<Hit> = inside
                .into_iter()
                .map(|f| {
                    let h = hit(&f.path, &f.title, f.modified);
                    let score = by_name(q, &f.title, "");
                    if score > 0 {
                        return Hit { score: score + lately(h.at), ..h };
                    }
                    // The line with the most of the words.
                    let best = f.lines.into_iter().rev().max_by_key(|l| q.bits_in(&fold(&l.text)).count_ones());
                    let (line, text) = best.map(|l| (l.line, l.text)).unzip();
                    Hit { score: score::INSIDE + lately(h.at), text, open: Open { line, ..h.open }, ..h }
                })
                .collect();
            if here.is_empty() {
                here = named(q, index.notes(), |(_, title, aliases, _)| (title.to_string(), aliases.join("\n")), |(path, title, _, at)| hit(path, title, at));
            }
            let mut tally = Tally { of: Some(place.id.clone()), name: several.then(|| place.name.clone()), ..Tally::default() };
            tally.count(&here);
            found.push(tally);
            hits.extend(here);
        }
        Ok(Part { found, missed, ..Part::of(hits, most) })
    }

    /// The places of Files, and, in a deep search, every file and folder in them by its name. A session's folder is one
    /// of them. What programs keep for themselves is not looked at, nor is anything hidden, nor Demido's own folder.
    fn in_files(&self, q: &Query, deep: bool, most: usize, wanted: &Wanted) -> Result<Part> {
        let places = self.vaults.places().list()?;
        let mut hits = named(
            q,
            places.iter().filter(|p| !p.missing),
            |p| (p.name.clone(), String::new()),
            |p| Hit {
                kind: "place".into(),
                key: format!("place:{}", p.id),
                title: p.name.clone(),
                open: Open { of: Some(p.id.clone()), among: Some(p.kind.clone()), ..Open::default() },
                ..Hit::default()
            },
        );
        let mut missed = Vec::new();
        if deep && !q.words.is_empty() && !q.of_sessions() {
            // Each folder once: the places the person made, then the folders of sessions.
            let mut roots: Vec<(String, String, PathBuf, bool)> =
                places.into_iter().filter(|p| !p.missing).filter_map(|p| Some((p.id, p.name, PathBuf::from(p.path).canonicalize().ok()?, p.kind == "vault"))).collect();
            for s in self.sessions.list()? {
                if let Some(folder) = s.folder.and_then(|f| PathBuf::from(f).canonicalize().ok())
                    && !roots.iter().any(|(_, _, root, _)| *root == folder)
                {
                    roots.push((format!("session:{}", s.id), s.title, folder, false));
                }
            }
            let known: HashSet<PathBuf> = roots.iter().map(|(_, _, root, _)| root.clone()).collect();
            let mut found = Vec::new();
            for (id, name, root, vault) in roots {
                let last = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
                let hit = |(path, folder): &(String, bool)| Hit {
                    kind: if *folder { "folder" } else { "file" }.into(),
                    key: format!("file:{id}:{path}"),
                    title: last(path),
                    within: Some(within(&name, path)),
                    open: Open { of: Some(id.clone()), id: Some(path.clone()), ..Open::default() },
                    ..Hit::default()
                };
                let mut names = Vec::new();
                match names_under(&root, &known, &|| wanted.no_more(), &mut |path, folder| {
                    // A vault's notes are found as notes.
                    if folder || !vault || !path.to_lowercase().ends_with(".md") {
                        names.push((path, folder));
                    }
                }) {
                    Looked::Whole => {}
                    Looked::Stopped => missed.push((true, format!("Not all of \"{name}\" was looked at in time."))),
                    Looked::Many => missed.push((false, format!("\"{name}\" has more than {MOST_NAMES} files: those deepest in it were not looked at."))),
                }
                let here = named(q, &names, |(path, _)| (last(path), path.clone()), hit);
                // The words may be in the folders it is in ("travel tickets"), and one at least in its own name.
                found.extend(here.into_iter().filter(|h| !h.near.is_empty() || q.bits_in(&fold(&h.title)) != 0).map(|h| (root.clone(), h)));
            }
            let close = found.iter().all(|(_, h)| !h.near.is_empty());
            found.retain(|(_, h)| close || h.near.is_empty());
            found.sort_by(|(_, a), (_, b)| b.score.cmp(&a.score).then_with(|| a.key.len().cmp(&b.key.len())));
            let mut all = Tally::default();
            all.count(&hits);
            found.iter().for_each(|(_, h)| all.count(std::slice::from_ref(h)));
            let mut part = Part { found: vec![all], missed, ..Part::default() };
            // When each was changed is asked only of those shown.
            hits.extend(found.into_iter().take(most).map(|(root, h)| {
                let changed = h.open.id.as_ref().and_then(|p| root.join(p).metadata().ok()).and_then(|m| m.modified().ok());
                let at = changed.and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
                Hit { score: h.score + lately(at), at, ..h }
            }));
            part.hits = Part::of(hits, most).hits;
            return Ok(part);
        }
        Ok(Part { missed, ..Part::of(hits, most) })
    }

    async fn in_models(&self, q: &Query, most: usize) -> Result<Part> {
        let models = self.engine.list().await?.models;
        let hit = |m: crate::engine::LocalModel| Hit {
            kind: "model".into(),
            key: format!("model:{}", m.id),
            title: m.id.clone(),
            within: m.folder,
            open: Open { id: Some(m.id), ..Open::default() },
            ..Hit::default()
        };
        Ok(Part::of(named(q, models, |m| (m.id.clone(), m.folder.clone().unwrap_or_default()), hit), most))
    }

    fn in_characters(&self, q: &Query, most: usize) -> Result<Part> {
        let hit = |c: crate::characters::Character| Hit {
            kind: "character".into(),
            key: format!("character:{}", c.id),
            title: c.name,
            text: Some(c.about).filter(|a| !a.is_empty()),
            open: Open { id: Some(c.id), ..Open::default() },
            ..Hit::default()
        };
        Ok(Part::of(named(q, self.characters.list()?, |c| (c.name.clone(), c.about.clone()), hit), most))
    }

    fn in_schedules(&self, q: &Query, most: usize) -> Result<Part> {
        let hit = |s: crate::schedules::Schedule| Hit {
            kind: "schedule".into(),
            key: format!("schedule:{}", s.id),
            title: s.what,
            text: Some(s.watch_said.unwrap_or(s.when_said)),
            at: s.last_run_at,
            open: Open { of: Some(s.session_id), id: Some(s.id), ..Open::default() },
            ..Hit::default()
        };
        let about = |s: &crate::schedules::Schedule| format!("{} {} {}", s.said, s.when_said, s.watch_said.as_deref().unwrap_or_default());
        Ok(Part::of(named(q, self.schedules.schedules().list()?, |s| (s.what.clone(), about(s)), hit), most))
    }

    fn in_tools(&self, q: &Query, most: usize) -> Result<Part> {
        let mut all: Vec<(&str, String, String, String, String)> = Vec::new();
        for t in self.packages.all() {
            all.push(("installed", t.manifest.name.replace('_', " "), t.manifest.name, t.manifest.about, t.manifest.publisher));
        }
        for s in self.packages.servers()? {
            let tools = s.tools.iter().map(|t| t.title.as_deref().unwrap_or(&t.name)).collect::<Vec<_>>().join(", ");
            // Its prompts, what it has to read, and the name the person gave it are looked through too.
            let more = s.prompts.iter().map(|p| p.title.as_deref().unwrap_or(&p.name)).chain(s.resources.iter().map(|r| r.title.as_deref().unwrap_or(&r.name))).chain([s.name.as_str()]);
            let more = more.collect::<Vec<_>>().join(" ").replace('_', " ");
            all.push(("servers", s.called().replace('_', " "), s.name, tools, more));
        }
        for s in self.packages.skills()? {
            all.push(("skills", s.name.replace('_', " "), s.name, s.description, String::new()));
        }
        let hit = |(among, title, name, about, _): (&str, String, String, String, String)| Hit {
            kind: "tool".into(),
            key: format!("tool:{among}:{name}"),
            title,
            text: Some(about).filter(|a| !a.is_empty()),
            open: Open { among: Some(among.into()), id: Some(name), ..Open::default() },
            ..Hit::default()
        };
        Ok(Part::of(named(q, all, |(_, title, name, about, by)| (title.clone(), format!("{name} {about} {by}")), hit), most))
    }

    fn in_apps(&self, q: &Query, most: usize) -> Result<Part> {
        let hit = |a: crate::apps::AppSummary| Hit {
            kind: "app".into(),
            key: format!("app:{}", a.id),
            title: a.name,
            text: Some(a.description).filter(|d| !d.is_empty()),
            open: Open { id: Some(a.id), ..Open::default() },
            ..Hit::default()
        };
        Ok(Part::of(named(q, self.apps.list(), |a| (a.name.clone(), format!("{} {}", a.own_name.as_deref().unwrap_or_default(), a.description)), hit), most))
    }

    /// The person's bookmarks, and the pages they were on that are none: by what they are called, and their addresses.
    fn in_pages(&self, q: &Query, most: usize) -> Result<Part> {
        let Some(kept) = &self.pages else { return Ok(Part::default()) };
        let marked: Vec<_> = kept.bookmarks()?.into_iter().filter_map(|b| Some((b.address?, b.title, b.at))).collect();
        let addresses: HashSet<String> = marked.iter().map(|(address, _, _)| address.clone()).collect();
        let were = kept.visited(None, PAGES_LOOKED_AT)?.into_iter().filter(|v| !addresses.contains(&v.address)).map(|v| ("page", v.address, v.title, v.at));
        let plain = |address: &str| address.split_once("://").map_or(address, |(_, rest)| rest).trim_start_matches("www.").trim_end_matches('/').to_string();
        let hit = |(kind, address, title, at): (&str, String, String, i64)| Hit {
            kind: kind.into(),
            key: format!("{kind}:{address}"),
            title: if title.is_empty() { plain(&address) } else { title },
            text: Some(plain(&address)),
            at: Some(at),
            open: Open { id: Some(address), ..Open::default() },
            ..Hit::default()
        };
        let all = marked.into_iter().map(|(address, title, at)| ("bookmark", address, title, at)).chain(were);
        Ok(Part::of(named(q, all, |(_, address, title, _)| (title.clone(), plain(address)), hit), most))
    }
}

/// Where a file is, in words: its place, and its folder in it.
fn within(place: &str, path: &str) -> String {
    match path.rfind('/') {
        Some(at) => format!("{place} · {}", &path[..at]),
        None => place.to_string(),
    }
}

enum Looked {
    Whole,
    Stopped,
    /// There are more than are looked at.
    Many,
}

/// The files and folders under a folder, by their paths from it, the near ones first. Not into what programs make, what
/// is hidden, a link, Demido's own folder, or another of the places, which is looked at by itself.
fn names_under(root: &Path, places: &HashSet<PathBuf>, stopped: &dyn Fn() -> bool, take: &mut dyn FnMut(String, bool)) -> Looked {
    let (mut waiting, mut n) = (VecDeque::from([(String::new(), 0usize)]), 0usize);
    while let Some((dir, depth)) = waiting.pop_front() {
        let here = if dir.is_empty() { root.to_path_buf() } else { root.join(&dir) };
        if (depth > 0 && places.contains(&here)) || crate::places::is_demidos_own(&here) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&here) else { continue };
        for entry in entries.flatten() {
            n += 1;
            if n > MOST_NAMES {
                return Looked::Many;
            }
            if n.is_multiple_of(256) && stopped() {
                return Looked::Stopped;
            }
            let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type()) else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let path = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            if kind.is_dir() {
                if crate::tools::files::NOT_SEARCHED.contains(&name.as_str()) {
                    continue;
                }
                if depth < DEEPEST {
                    waiting.push_back((path.clone(), depth + 1));
                }
            }
            take(path, kind.is_dir());
        }
    }
    Looked::Whole
}

#[cfg(test)]
mod tests;
