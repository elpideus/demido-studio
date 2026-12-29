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
//! This is for one user on one computer. Use from other devices adds passkeys and encryption later.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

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

pub struct Auth {
    key: String,
    links: Mutex<HashMap<String, Instant>>,
    /// Each live session, by its fingerprint.
    sessions: Mutex<HashMap<String, Signed>>,
    /// Where the fingerprints are kept, so a restart does not sign every browser out. `None` in tests.
    kept: Option<PathBuf>,
}

/// A browser that signed in.
#[derive(Clone, Debug)]
struct Signed {
    /// When, in milliseconds since 1970.
    made: i64,
    /// The address it signed in at (`signed_in_at`), the only one its session is good at.
    at: String,
}

impl Signed {
    fn live(&self) -> bool {
        now_ms() - self.made < SESSION_LIFETIME_MS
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
                // Its fingerprint, when, and where; without the last it is this computer's (all of them, before 29 December 2026).
                let mut parts = line.splitn(3, ' ');
                Some((parts.next()?.to_string(), Signed { made: parts.next()?.parse().ok()?, at: parts.next().unwrap_or_default().to_string() }))
            })
            .filter(|(print, signed)| print.len() == 64 && signed.live())
            .collect();
        Ok(Self { key, links: Mutex::new(HashMap::new()), sessions: Mutex::new(sessions), kept: Some(kept) })
    }

    pub fn with_key(key: String) -> Self {
        Self { key, links: Mutex::new(HashMap::new()), sessions: Mutex::new(HashMap::new()), kept: None }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// True for `Bearer <the key>`.
    pub fn bearer_ok(&self, header: Option<&str>) -> bool {
        header.and_then(|h| h.strip_prefix("Bearer ")).is_some_and(|k| same(k.trim(), &self.key))
    }

    /// Makes a link that works once, for a minute.
    pub fn new_link(&self) -> String {
        let code = random();
        let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
        links.retain(|_, made| made.elapsed() < LINK_LIFETIME);
        links.insert(code.clone(), Instant::now());
        code
    }

    /// Trades a link for a session, good at the address it is traded at (`signed_in_at`). A link works once.
    pub fn redeem(&self, code: &str, at: &str) -> Option<String> {
        let made = self.links.lock().unwrap_or_else(|e| e.into_inner()).remove(code)?;
        if made.elapsed() >= LINK_LIFETIME {
            return None;
        }
        Some(self.new_session(at))
    }

    /// A new session for a browser that proved it may come in: by a link, a passkey, or the password and a code
    /// (DECISIONS F24, F25). `at`: the address it is at (`signed_in_at`).
    pub fn new_session(&self, at: &str) -> String {
        let session = random();
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.insert(fingerprint(&session), Signed { made: now_ms(), at: at.to_string() });
        sessions.retain(|_, signed| signed.live());
        while sessions.len() > MOST_SESSIONS {
            let oldest = sessions.iter().min_by_key(|(_, signed)| signed.made).map(|(print, _)| print.clone()).expect("not empty");
            sessions.remove(&oldest);
        }
        self.keep(&sessions);
        session
    }

    fn keep(&self, sessions: &HashMap<String, Signed>) {
        if let Some(kept) = &self.kept {
            let lines: String = sessions.iter().map(|(print, Signed { made, at })| if at.is_empty() { format!("{print} {made}\n") } else { format!("{print} {made} {at}\n") }).collect();
            if let Err(e) = crate::files::write_private(kept, &lines) {
                tracing::warn!("The sign-in could not be kept on disk, so a restart will ask for it again: {e}");
            }
        }
    }

    /// The sessions the `Cookie` header carries, live: the cookie, its fingerprint, and what is known of it. The cookie
    /// is named after the port it was given on (`cookie_name`): a browser keeps one jar for a host whatever the port, so
    /// two servers on one computer would otherwise take each other's place.
    fn carried<'a>(&self, header: Option<&'a str>) -> Vec<(&'a str, String, Signed)> {
        let Some(header) = header else { return Vec::new() };
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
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
        let good: Vec<&str> = self.carried(header).into_iter().filter(|(_, _, signed)| signed.at == at).map(|(cookie, _, _)| cookie).collect();
        (!good.is_empty()).then(|| good.join("; "))
    }

    /// How long ago the session a `Cookie` header carries was made: a sign-in recent enough may change how one signs
    /// in (DECISIONS F24).
    pub fn session_age(&self, header: Option<&str>) -> Option<Duration> {
        self.carried(header).into_iter().map(|(_, _, signed)| signed.made).max().map(|made| Duration::from_millis((now_ms() - made).max(0) as u64))
    }

    /// How many browsers are signed in.
    pub fn browsers(&self) -> usize {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).values().filter(|signed| signed.live()).count()
    }

    /// Signs every browser out but the one whose `Cookie` header this is. How many were signed out.
    pub fn sign_out_others(&self, header: Option<&str>) -> usize {
        let keep: Vec<String> = self.carried(header).into_iter().map(|(_, print, _)| print).collect();
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let before = sessions.len();
        sessions.retain(|print, _| keep.contains(print));
        let gone = before - sessions.len();
        self.keep(&sessions);
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Auth {
        /// Whether a `Cookie` header lets a browser in on this computer.
        fn cookie_ok(&self, header: Option<&str>) -> bool {
            self.good_at(header, "").is_some()
        }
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
        let link = a.new_link();
        let session = a.redeem(&link, "").expect("the link is fresh");
        assert!(a.redeem(&link, "").is_none(), "a link must not work twice");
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
        let session = first.redeem(&first.new_link(), "").unwrap();
        let cookie = format!("{COOKIE}={session}");
        drop(first);

        // A new start: the same browser is still let in, and a made-up session is not.
        let again = Auth::open(&path).unwrap();
        assert!(again.cookie_ok(Some(&cookie)));
        assert!(!again.cookie_ok(Some(&format!("{COOKIE}={}", "f".repeat(64)))));

        // What is on disk recognises the session and cannot be used as one.
        let on_disk = std::fs::read_to_string(dir.join("browsers")).unwrap();
        assert!(!on_disk.contains(&session), "the session itself is never written down");
        let print = on_disk.split(' ').next().unwrap().to_string();
        assert!(!again.cookie_ok(Some(&format!("{COOKIE}={print}"))), "the fingerprint does not get anyone in");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("browsers")).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // A session made more than thirty days ago is forgotten at the next start.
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
        let (ours, theirs) = (cookie(auth.new_session(&here)), cookie(auth.new_session(&away)));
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
