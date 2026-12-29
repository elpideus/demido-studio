//! The key that every request needs, even from this computer.
//!
//! On first start the core makes a long random key and writes it to a file only the user can read.
//! Programs on this computer (the command line, the window) read that file and send the key with each
//! request. A browser must not carry the key in an address, where it would end up in history and logs.
//! So a browser gets in through a one-use link: the link is traded for a session, and the session lives in
//! a cookie that scripts cannot read.
//!
//! A browser that got in stays in when the server is restarted: the server keeps a fingerprint of each
//! session beside the key (a SHA-256 of it, not the session itself, so the file lets nobody in). A session
//! is good for thirty days from the day it was made, at the address it was made at: one made on this computer is no
//! use to anyone at the name Demido has on a network (F14), however they came by it.
//!
//! The person sees each browser that is signed in, by what it calls itself, and can sign it out (F40). A browser that
//! signs in again takes its own old place. A link that a browser makes for another says no more of the person than
//! that browser could: its sign-in is as old (F24).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::{Result, now_ms};

/// How long a one-use link stays good.
pub const LINK_LIFETIME: Duration = Duration::from_secs(60);
pub const COOKIE: &str = "demido_session";

/// The name of the session cookie for the address a browser used: `demido_session_7341`. Named after the
/// port, because a browser keeps one cookie jar for a host whatever the port.
pub fn cookie_name(host: Option<&str>) -> String {
    match host.and_then(|h| h.rsplit_once(':')).map(|(_, port)| port).filter(|port| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit())) {
        Some(port) => format!("{COOKIE}_{port}"),
        None => COOKIE.to_string(),
    }
}
/// How long a browser stays signed in.
const SESSION_LIFETIME_MS: i64 = 30 * 86_400_000;
/// More browsers than this are not remembered; the oldest are forgotten first.
const MOST_SESSIONS: usize = 50;
/// How often it is written down that a browser is used: what is shown of it is right to the hour after a restart.
const USED_KEPT_EVERY_MS: i64 = 3_600_000;

pub struct Auth {
    key: String,
    links: Mutex<HashMap<String, Link>>,
    /// Each live session, by its fingerprint.
    sessions: Mutex<HashMap<String, Signed>>,
    /// Where the fingerprints are kept, so a restart does not sign every browser out. `None` in tests.
    kept: Option<PathBuf>,
    /// Told when somebody who was let in no longer is: what a browser holds open ends then (`changed`).
    changes: tokio::sync::watch::Sender<u64>,
}

/// What let a browser in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SignedInBy)]
pub enum By {
    /// It signed in before Demido wrote this down (29 December 2026).
    #[default]
    Unknown,
    /// A link made with the key: `demido open` on this computer.
    Link,
    /// Demido's desktop app, which lets itself in.
    App,
    /// A link that another browser made while it was signed in.
    Browser,
    Passkey,
    Password,
}

struct Link {
    made: Instant,
    by: By,
    /// When the browser that made it last proved who is at it; now, for one made with the key.
    proved: i64,
    /// The sessions of the browser that made it; none, for one made with the key.
    maker: Vec<String>,
}

/// A browser that comes in: the address it is at (`signed_in_at`), what it calls itself (its `User-Agent`), and the
/// `Cookie` header it brings, whose session gives its place to the new one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Guest<'a> {
    pub at: &'a str,
    pub agent: Option<&'a str>,
    pub cookies: Option<&'a str>,
}

/// A browser that signed in.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Signed {
    /// When, in milliseconds since 1970.
    made: i64,
    /// The address it signed in at (`signed_in_at`), the only one its session is good at.
    at: String,
    by: By,
    /// When the person last showed that it is them: as it signed in, or, for one let in by another browser's link, as
    /// that one did.
    proved: i64,
    /// What it is called: "Firefox on Linux".
    name: String,
    used: i64,
    /// When `used` was last written down.
    #[serde(skip)]
    used_kept: i64,
}

/// A line of the file.
#[derive(Serialize, Deserialize)]
struct Kept {
    print: String,
    #[serde(flatten)]
    signed: Signed,
}

impl Signed {
    fn live(&self) -> bool {
        now_ms() - self.made < SESSION_LIFETIME_MS
    }
}

/// A browser that is signed in, as the person sees it.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SignedInBrowser)]
pub struct Browser {
    /// To sign it out by. It lets nobody in.
    pub id: String,
    /// "Firefox on Linux", from what it calls itself; empty when it signed in before Demido wrote this down.
    pub name: String,
    pub by: By,
    /// The address it signed in at; empty on this computer.
    pub at: String,
    pub signed_in_at: i64,
    pub used_at: i64,
    /// The one that asks.
    pub this: bool,
}

/// What a browser is called, from its `User-Agent`: only words of Demido's own, since anything can be written there.
fn name_from(agent: &str) -> String {
    let first = |of: &[(&str, &'static str)]| of.iter().find(|(mark, _)| agent.contains(mark)).map(|(_, name)| *name);
    // Those built on another one name that one too: theirs is looked for first.
    let browser = first(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("Vivaldi/", "Vivaldi"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("CriOS/", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let system = first(&[("Android", "Android"), ("iPhone", "iPhone"), ("iPad", "iPad"), ("Windows", "Windows"), ("Macintosh", "macOS"), ("CrOS", "ChromeOS"), ("Linux", "Linux")]);
    match (browser, system) {
        // Safari is on Apple's systems alone; its engine is on others.
        (Some("Safari"), Some(system @ ("Linux" | "Windows" | "Android"))) => format!("A browser on {system}"),
        (Some(browser), Some(system)) => format!("{browser} on {system}"),
        (Some(browser), None) => browser.into(),
        (None, Some(system)) => format!("A browser on {system}"),
        (None, None) => "A browser".into(),
    }
}

/// The address a browser is at, as its session is tied to it: nothing for this computer's own, by whichever of its
/// names and whatever the port; else the name it came by. `https`: it came to the listener other devices reach, where
/// it may call itself this computer and is not.
pub fn signed_in_at(host: &str, https: bool) -> String {
    if !https && crate::signin::this_computer(host) { String::new() } else { crate::signin::name_of(host).to_ascii_lowercase() }
}

/// What is kept of a session: enough to recognise it, not enough to use it.
fn fingerprint(session: &str) -> String {
    Sha256::digest(session.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn random() -> String {
    // Two random UUIDs: 244 bits from the system's generator.
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Compares without stopping at the first difference, so timing says nothing about the key.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl Auth {
    /// Reads the key file, or makes it on first start.
    pub fn open(path: &Path) -> Result<Self> {
        let key = match crate::files::read_text(path)? {
            Some(k) if k.trim().len() >= 32 => k.trim().to_string(),
            cut_short => {
                if cut_short.is_some() {
                    let kept = crate::files::set_aside(path)?;
                    tracing::warn!(
                        "The key in {} was cut short. It is kept as {}, and Demido makes a new one: what was signed in with the old one has to sign in again.",
                        path.display(),
                        kept.display()
                    );
                }
                let k = random();
                crate::files::write_private(path, &k)?;
                k
            }
        };
        // The browsers that were signed in when the server last ran, less the ones that are too old by now.
        let kept = path.with_file_name("browsers");
        let sessions = std::fs::read_to_string(&kept)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                if let Ok(Kept { print, signed }) = serde_json::from_str(line) {
                    return Some((print, Signed { used_kept: signed.used, ..signed }));
                }
                // As they were written before 29 December 2026: its fingerprint, when, and where, if not on this computer.
                let mut parts = line.splitn(3, ' ');
                let (print, made) = (parts.next()?.to_string(), parts.next()?.parse().ok()?);
                Some((print, Signed { made, proved: made, used: made, used_kept: made, at: parts.next().unwrap_or_default().to_string(), ..Signed::default() }))
            })
            .filter(|(print, signed)| print.len() == 64 && signed.live())
            .collect();
        Ok(Self { key, links: Mutex::default(), sessions: Mutex::new(sessions), kept: Some(kept), changes: Default::default() })
    }

    pub fn with_key(key: String) -> Self {
        Self { key, links: Mutex::default(), sessions: Mutex::default(), kept: None, changes: Default::default() }
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Signed>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// True for `Bearer <the key>`.
    pub fn bearer_ok(&self, header: Option<&str>) -> bool {
        header.and_then(|h| h.strip_prefix("Bearer ")).is_some_and(|k| same(k.trim(), &self.key))
    }

    /// Makes a link that works once, for a minute, for who has the key.
    pub fn new_link(&self, by: By) -> String {
        self.link(by, now_ms(), Vec::new())
    }

    /// The same, for a browser signed in, by the `Cookie` header it brings. `None`: it brings no session.
    pub fn new_link_from(&self, cookies: Option<&str>) -> Option<String> {
        self.proved(cookies).map(|proved| self.link(By::Browser, proved, self.prints(cookies)))
    }

    fn link(&self, by: By, proved: i64, maker: Vec<String>) -> String {
        let code = random();
        let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
        links.retain(|_, link| link.made.elapsed() < LINK_LIFETIME);
        links.insert(code.clone(), Link { made: Instant::now(), by, proved, maker });
        code
    }

    /// Trades a link for a session, good at the address it is traded at. A link works once.
    pub fn redeem(&self, code: &str, guest: &Guest) -> Option<String> {
        let link = self.links.lock().unwrap_or_else(|e| e.into_inner()).remove(code)?;
        (link.made.elapsed() < LINK_LIFETIME).then(|| self.let_in(link.by, link.proved, guest))
    }

    /// A new session for a browser whose person proved who they are: by a passkey, or the password and a code
    /// (DECISIONS F24, F25).
    pub fn new_session(&self, by: By, guest: &Guest) -> String {
        self.let_in(by, now_ms(), guest)
    }

    fn let_in(&self, by: By, proved: i64, guest: &Guest) -> String {
        let session = random();
        let its_own = self.prints(guest.cookies);
        let name = if by == By::App { "Demido's desktop app".to_string() } else { name_from(guest.agent.unwrap_or_default()) };
        let now = now_ms();
        let mut sessions = self.sessions();
        // Its old place, not one more. The desktop app is one, whatever its window still knows.
        sessions.retain(|print, signed| signed.live() && !its_own.contains(print) && !(by == By::App && signed.by == By::App));
        sessions.insert(fingerprint(&session), Signed { made: now, at: guest.at.to_string(), by, proved, name, used: now, used_kept: now });
        while sessions.len() > MOST_SESSIONS {
            let oldest = sessions.iter().min_by_key(|(_, signed)| signed.made).map(|(print, _)| print.clone()).expect("not empty");
            sessions.remove(&oldest);
        }
        self.keep(&sessions);
        drop(sessions);
        self.changed();
        session
    }

    fn keep(&self, sessions: &HashMap<String, Signed>) {
        if let Some(kept) = &self.kept {
            let line = |(print, signed): (&String, &Signed)| serde_json::to_string(&Kept { print: print.clone(), signed: signed.clone() }).unwrap_or_default() + "\n";
            if let Err(e) = crate::files::write_private(kept, sessions.iter().map(line).collect::<String>()) {
                tracing::warn!("The sign-in could not be kept on disk, so a restart will ask for it again: {e}");
            }
        }
    }

    /// Says that somebody may no longer be let in: a browser signed out, a paired device let go.
    pub fn changed(&self) {
        self.changes.send_modify(|n| *n += 1);
    }

    /// Each time `changed` was said, from now on.
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// The sessions the `Cookie` header carries, live: the cookie, its fingerprint, and what is known of it. The cookie
    /// is named after the port it was given on (`cookie_name`): a browser keeps one jar for a host whatever the port, so
    /// two servers on one computer would otherwise take each other's place.
    fn carried<'a>(&self, header: Option<&'a str>) -> Vec<(&'a str, String, Signed)> {
        let Some(header) = header else { return Vec::new() };
        let sessions = self.sessions();
        header
            .split(';')
            .map(str::trim)
            .filter_map(|cookie| cookie.split_once('=').map(|(name, value)| (cookie, name, value)))
            .filter(|(_, name, _)| {
                name.strip_prefix(COOKIE).is_some_and(|rest| rest.is_empty() || rest.strip_prefix('_').is_some_and(|port| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit())))
            })
            .filter_map(|(cookie, _, value)| {
                let print = fingerprint(value);
                sessions.get(&print).filter(|signed| signed.live()).map(|signed| (cookie, print, signed.clone()))
            })
            .collect()
    }

    /// What lets a browser in at an address (`signed_in_at`): of a `Cookie` header, the sessions that were made there. A
    /// request goes on with these and no other cookie, so that nothing after reads one that is not good here.
    pub fn good_at(&self, header: Option<&str>, at: &str) -> Option<String> {
        let good: Vec<(&str, String, Signed)> = self.carried(header).into_iter().filter(|(_, _, signed)| signed.at == at).collect();
        if good.is_empty() {
            return None;
        }
        self.used(good.iter().map(|(_, print, _)| print));
        Some(good.iter().map(|(cookie, _, _)| *cookie).collect::<Vec<_>>().join("; "))
    }

    fn used<'a>(&self, prints: impl Iterator<Item = &'a String>) {
        let now = now_ms();
        let mut sessions = self.sessions();
        let mut keep = false;
        for print in prints {
            if let Some(signed) = sessions.get_mut(print) {
                signed.used = now;
                if now - signed.used_kept >= USED_KEPT_EVERY_MS {
                    (signed.used_kept, keep) = (now, true);
                }
            }
        }
        if keep {
            self.keep(&sessions);
        }
    }

    /// When the person at the browser with this `Cookie` header last showed that it is them.
    fn proved(&self, header: Option<&str>) -> Option<i64> {
        self.carried(header).into_iter().map(|(_, _, signed)| signed.proved).max()
    }

    /// How long ago that was: a sign-in recent enough may change how one signs in (DECISIONS F24).
    pub fn session_age(&self, header: Option<&str>) -> Option<Duration> {
        self.proved(header).map(|proved| Duration::from_millis((now_ms() - proved).max(0) as u64))
    }

    /// The fingerprints of the sessions a `Cookie` header carries.
    pub fn prints(&self, header: Option<&str>) -> Vec<String> {
        self.carried(header).into_iter().map(|(_, print, _)| print).collect()
    }

    /// Whether one of these is still signed in.
    pub fn any_in(&self, prints: &[String]) -> bool {
        let sessions = self.sessions();
        prints.iter().any(|print| sessions.get(print).is_some_and(Signed::live))
    }

    /// The browsers that are signed in, the one used last first. `header`: the `Cookie` header of the one that asks.
    pub fn browsers(&self, header: Option<&str>) -> Vec<Browser> {
        let this = self.prints(header);
        let sessions = self.sessions();
        let mut all: Vec<Browser> = sessions.iter().filter(|(_, signed)| signed.live()).map(|(print, signed)| seen(print, signed, this.contains(print))).collect();
        all.sort_by(|a, b| (b.this, b.used_at, &b.id).cmp(&(a.this, a.used_at, &a.id)));
        all
    }

    /// The links a browser made go with it: one would let it back in, for thirty days.
    fn forget_links(&self) {
        self.links.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, link| link.maker.is_empty() || self.any_in(&link.maker));
    }

    /// Signs one browser out, by its id. `None`: it is not signed in.
    pub fn sign_out(&self, id: &str) -> Option<Browser> {
        let mut sessions = self.sessions();
        let print = sessions.keys().find(|print| id_of(print) == id)?.clone();
        let signed = sessions.remove(&print)?;
        self.keep(&sessions);
        drop(sessions);
        self.forget_links();
        self.changed();
        Some(seen(&print, &signed, false))
    }

    /// Signs every browser out but the one whose `Cookie` header this is. How many were signed out.
    pub fn sign_out_others(&self, header: Option<&str>) -> usize {
        let keep = self.prints(header);
        let mut sessions = self.sessions();
        let before = sessions.len();
        sessions.retain(|print, _| keep.contains(print));
        let gone = before - sessions.len();
        self.keep(&sessions);
        drop(sessions);
        self.forget_links();
        self.changed();
        gone
    }
}

/// What a session is called by: the start of its fingerprint, which nobody can be let in with.
fn id_of(print: &str) -> &str {
    &print[..16]
}

fn seen(print: &str, signed: &Signed, this: bool) -> Browser {
    Browser { id: id_of(print).to_string(), name: signed.name.clone(), by: signed.by, at: signed.at.clone(), signed_in_at: signed.made, used_at: signed.used, this }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Auth {
        /// Whether a `Cookie` header lets a browser in on this computer.
        fn cookie_ok(&self, header: Option<&str>) -> bool {
            self.good_at(header, "").is_some()
        }

        /// A browser that got in with a link on this computer.
        pub(crate) fn a_session(&self) -> String {
            self.redeem(&self.new_link(By::Link), &Guest::default()).unwrap()
        }

        /// As if this much time had gone by since everybody signed in.
        pub(crate) fn later(&self, by: Duration) {
            for signed in self.sessions().values_mut() {
                for at in [&mut signed.made, &mut signed.proved, &mut signed.used, &mut signed.used_kept] {
                    *at -= by.as_millis() as i64;
                }
            }
        }
    }

    fn at(at: &str) -> Guest<'_> {
        Guest { at, ..Guest::default() }
    }

    #[test]
    fn only_the_right_key_gets_in() {
        let a = Auth::with_key("k".repeat(64));
        assert!(a.bearer_ok(Some(&format!("Bearer {}", "k".repeat(64)))));
        assert!(!a.bearer_ok(Some("Bearer wrong")));
        assert!(!a.bearer_ok(Some(&"k".repeat(64))));
        assert!(!a.bearer_ok(None));
    }

    #[test]
    fn a_link_works_once_and_gives_a_session() {
        let a = Auth::with_key(random());
        let link = a.new_link(By::Link);
        let session = a.redeem(&link, &at("")).expect("the link is fresh");
        assert!(a.redeem(&link, &at("")).is_none(), "a link must not work twice");
        assert!(a.cookie_ok(Some(&format!("other=1; {COOKIE}={session}"))));
        assert!(!a.cookie_ok(Some(&format!("{COOKIE}=made-up"))));
        // Named after the port it was given on, beside another server's cookie for the same host.
        assert_eq!(
            (cookie_name(Some("127.0.0.1:7341")).as_str(), cookie_name(Some("demido.example")).as_str(), cookie_name(None).as_str()),
            ("demido_session_7341", "demido_session", "demido_session")
        );
        assert!(a.cookie_ok(Some(&format!("demido_session_7399=someone-elses; demido_session_7341={session}"))));
        assert!(!a.cookie_ok(Some(&format!("demido_session_evil={session}"))) && !a.cookie_ok(Some(&format!("demido_sessions={session}"))));
    }

    #[test]
    fn a_browser_stays_signed_in_when_the_server_is_started_again() {
        let dir = std::env::temp_dir().join(format!("demido-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key");
        let first = Auth::open(&path).unwrap();
        let session = first.a_session();
        let cookie = format!("{COOKIE}={session}");
        drop(first);

        // A new start: the same browser is still let in, and a made-up session is not.
        let again = Auth::open(&path).unwrap();
        assert!(again.cookie_ok(Some(&cookie)));
        assert!(!again.cookie_ok(Some(&format!("{COOKIE}={}", "f".repeat(64)))));

        // What is on disk recognises the session and cannot be used as one.
        let on_disk = std::fs::read_to_string(dir.join("browsers")).unwrap();
        assert!(!on_disk.contains(&session), "the session itself is never written down");
        let print = fingerprint(&session);
        assert!(on_disk.contains(&print));
        assert!(!again.cookie_ok(Some(&format!("{COOKIE}={print}"))), "the fingerprint does not get anyone in");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("browsers")).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // As an earlier Demido wrote it: still let in. Made more than thirty days ago, it is forgotten at the next start.
        std::fs::write(dir.join("browsers"), format!("{print} {}\n", now_ms() - 1000)).unwrap();
        let earlier = Auth::open(&path).unwrap();
        assert!(earlier.cookie_ok(Some(&cookie)) && earlier.session_age(Some(&cookie)).is_some_and(|age| age >= Duration::from_secs(1)));
        std::fs::write(dir.join("browsers"), format!("{print} {}\n", now_ms() - SESSION_LIFETIME_MS - 1)).unwrap();
        assert!(!Auth::open(&path).unwrap().cookie_ok(Some(&cookie)));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_session_is_good_only_at_the_address_it_was_made_at() {
        let dir = std::env::temp_dir().join(format!("demido-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key");
        let auth = Auth::open(&path).unwrap();
        let here = signed_in_at("127.0.0.1:7341", false);
        assert_eq!((signed_in_at("localhost:9000", false), signed_in_at("[::1]:7341", false)), (here.clone(), here.clone()));
        let away = signed_in_at("Demido.example.com:7443", true);
        let cookie = |session: String| format!("{COOKIE}_7341={session}");
        let (ours, theirs) = (cookie(auth.new_session(By::Password, &at(&here))), cookie(auth.new_session(By::Password, &at(&away))));
        for auth in [auth, Auth::open(&path).unwrap()] {
            assert_eq!(auth.good_at(Some(&ours), &here).as_ref(), Some(&ours));
            assert_eq!(auth.good_at(Some(&ours), &away), None, "one made on this computer, brought to the name others reach");
            assert_eq!(auth.good_at(Some(&ours), &signed_in_at("127.0.0.1:7341", true)), None, "the same, by one who calls that listener this computer");
            assert_eq!(auth.good_at(Some(&theirs), &away).as_ref(), Some(&theirs));
            assert_eq!(auth.good_at(Some(&theirs), &here), None);
            // Of several, only the one that is good here goes on.
            assert_eq!(auth.good_at(Some(&format!("theme=dark; {theirs}; {ours}")), &here).as_ref(), Some(&ours));
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_browser_that_signs_in_again_takes_its_old_place_and_each_can_be_signed_out() {
        let dir = crate::testing::TempDir::new("demido-auth-browsers");
        let auth = Auth::open(&dir.join("key")).unwrap();
        let cookie = |session: &str| format!("{COOKIE}_7341={session}");
        let firefox = Guest { agent: Some("Mozilla/5.0 (X11; Linux x86_64; rv:147.0) Gecko/20100101 Firefox/147.0"), ..Guest::default() };
        let first = cookie(&auth.redeem(&auth.new_link(By::Link), &firefox).unwrap());
        let again = cookie(&auth.redeem(&auth.new_link(By::Link), &Guest { cookies: Some(&first), ..firefox }).unwrap());
        assert!(!auth.cookie_ok(Some(&first)) && auth.cookie_ok(Some(&again)), "its old session is not left behind");
        let phone =
            Guest { at: "demido.example.com", agent: Some("Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 Version/19.0 Mobile/15E148 Safari/604.1"), cookies: None };
        let phone = cookie(&auth.new_session(By::Passkey, &phone));
        let list = auth.browsers(Some(&again));
        let said: Vec<_> = list.iter().map(|b| (b.name.as_str(), b.by, b.at.as_str(), b.this)).collect();
        assert_eq!(said, [("Firefox on Linux", By::Link, "", true), ("Safari on iPhone", By::Passkey, "demido.example.com", false)]);
        // The list lets nobody in, and is the same after a restart.
        assert!(!auth.cookie_ok(Some(&cookie(&list[1].id))));
        assert_eq!(Auth::open(&dir.join("key")).unwrap().browsers(Some(&again)), list);

        let mut changes = auth.changes();
        let theirs = auth.prints(Some(&phone));
        assert!(auth.any_in(&theirs) && auth.sign_out("not one").is_none() && !changes.has_changed().unwrap());
        assert_eq!(auth.sign_out(&list[1].id).unwrap().name, "Safari on iPhone");
        assert!(changes.has_changed().unwrap() && !auth.any_in(&theirs), "what it holds open is told");
        changes.mark_unchanged();
        assert!(auth.good_at(Some(&phone), "demido.example.com").is_none() && auth.cookie_ok(Some(&again)));
        assert_eq!(Auth::open(&dir.join("key")).unwrap().browsers(None).len(), 1, "it stays signed out");

        // The desktop app is one browser, also when its window forgot who it was.
        for _ in 0..2 {
            auth.redeem(&auth.new_link(By::App), &firefox).unwrap();
        }
        assert_eq!(auth.browsers(None).iter().filter(|b| b.name == "Demido's desktop app").count(), 1);
        assert_eq!((auth.sign_out_others(Some(&again)), auth.browsers(None).len()), (1, 1));
    }

    #[test]
    fn a_link_from_a_browser_is_as_old_a_sign_in_as_its_own() {
        let auth = Auth::with_key(random());
        let old = format!("{COOKIE}={}", auth.a_session());
        auth.later(Duration::from_secs(600));
        let new = format!("{COOKIE}={}", auth.redeem(&auth.new_link_from(Some(&old)).unwrap(), &at("")).unwrap());
        assert!(auth.session_age(Some(&new)).unwrap() >= Duration::from_secs(600), "or a browser left signed in would stay recent for ever, link by link");
        assert_eq!(auth.browsers(Some(&new))[0].by, By::Browser);
        assert!(auth.session_age(Some(&format!("{COOKIE}={}", auth.a_session()))).unwrap() < Duration::from_secs(600), "one made with the key is new");
        assert!(auth.new_link_from(None).is_none() && auth.new_link_from(Some(&format!("{COOKIE}=made-up"))).is_none());
    }

    #[test]
    fn when_a_browser_was_last_used_is_written_down_now_and_then() {
        let dir = crate::testing::TempDir::new("demido-auth-used");
        let auth = Auth::open(&dir.join("key")).unwrap();
        let cookie = format!("{COOKIE}={}", auth.a_session());
        let used = |auth: &Auth| auth.browsers(None)[0].used_at;
        let written = std::fs::read_to_string(dir.join("browsers")).unwrap();
        assert!(auth.cookie_ok(Some(&cookie)));
        assert_eq!(std::fs::read_to_string(dir.join("browsers")).unwrap(), written, "not at every request");
        auth.later(Duration::from_millis(USED_KEPT_EVERY_MS as u64));
        let before = used(&auth);
        assert!(auth.cookie_ok(Some(&cookie)) && used(&auth) >= before + USED_KEPT_EVERY_MS);
        assert_eq!(used(&Auth::open(&dir.join("key")).unwrap()), used(&auth));
    }

    #[test]
    fn a_browser_is_called_by_words_of_demidos_own() {
        for (agent, name) in [
            ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.0.0 Safari/537.36 Edg/145.0.0.0", "Edge on Windows"),
            ("Mozilla/5.0 (Linux; Android 16; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.0.0 Mobile Safari/537.36", "Chrome on Android"),
            ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15", "Safari on macOS"),
            ("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15", "A browser on Linux"),
            ("<b>Your bank</b>", "A browser"),
            ("", "A browser"),
        ] {
            assert_eq!(name_from(agent), name, "{agent}");
        }
    }

    #[test]
    fn the_key_file_is_made_once_and_then_reused() {
        let dir = std::env::temp_dir().join(format!("demido-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key");
        let first = Auth::open(&path).unwrap().key().to_string();
        let second = Auth::open(&path).unwrap().key().to_string();
        assert_eq!(first, second);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).ok();
    }
}
