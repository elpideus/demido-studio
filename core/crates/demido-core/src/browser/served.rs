//! What the page of a server a model started may load (DECISIONS T34).
//!
//! Such a server can read the whole of its session's folder, and nothing keeps what it reads out of the page it
//! serves. The server itself reaches nowhere; its page runs in a browser, which reaches the internet. So those pages
//! have a context of their own, with a proxy of their own (`proxy::Goes::Servers`), which lets them load from the
//! servers of their session and from nowhere else, until the person says yes to a host. What they were refused is
//! remembered here, to ask the person about.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

/// The most hosts the person is asked about at once: a question nobody can read is no question. The others wait.
const ASKED_AT_ONCE: usize = 8;
/// The most hosts remembered for a session that nobody answered for yet.
const REMEMBERED: usize = 64;

#[derive(Default)]
struct Hosts {
    yes: BTreeSet<String>,
    no: BTreeSet<String>,
    /// Refused, and not asked about yet.
    wanted: BTreeSet<String>,
    /// The person is being asked now.
    asking: BTreeSet<String>,
}

/// The hosts pages of each session's servers may load from besides those servers, while Demido runs.
#[derive(Clone, Default)]
pub struct Beyond(Arc<Mutex<HashMap<String, Hosts>>>);

impl Beyond {
    fn with<T>(&self, session: &str, f: impl FnOnce(&mut Hosts) -> T) -> T {
        f(self.0.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default())
    }

    /// Whether a page of the session's servers may load from a host. One nobody was asked about is remembered.
    pub fn lets(&self, session: &str, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.with(session, |h| {
            if h.yes.contains(&host) {
                return true;
            }
            if !h.no.contains(&host) && !h.asking.contains(&host) && h.wanted.len() < REMEMBERED {
                h.wanted.insert(host);
            }
            false
        })
    }

    /// The hosts to ask the person about next.
    pub fn wanted(&self, session: &str) -> Vec<String> {
        self.with(session, |h| h.wanted.iter().take(ASKED_AT_ONCE).cloned().collect())
    }

    /// The same, taken to be asked about now: nobody else asks meanwhile. `answered` is to follow.
    pub fn take(&self, session: &str) -> Vec<String> {
        self.with(session, |h| {
            let hosts: Vec<String> = h.wanted.iter().take(ASKED_AT_ONCE).cloned().collect();
            for host in &hosts {
                h.wanted.remove(host);
                h.asking.insert(host.clone());
            }
            hosts
        })
    }

    /// What the person said of hosts they were asked about. Any other is left as it is.
    pub fn answered(&self, session: &str, hosts: &[String], yes: bool) {
        self.with(session, |h| {
            for host in hosts {
                if h.wanted.remove(host) | h.asking.remove(host) {
                    if yes {
                        h.yes.insert(host.clone())
                    } else {
                        h.no.insert(host.clone())
                    };
                }
            }
        });
    }

    /// The person opens the page again themselves: what they said no to may be asked once more.
    pub fn ask_again(&self, session: &str) {
        self.with(session, |h| h.no.clear());
    }

    /// The session was deleted.
    pub fn forget(&self, session: &str) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_let_through_only_after_the_persons_yes_and_asked_about_once() {
        let beyond = Beyond::default();
        assert!(!beyond.lets("s", "CDN.example.") && !beyond.lets("s", "evil.example"));
        assert_eq!(beyond.wanted("s"), ["cdn.example", "evil.example"]);
        assert!(beyond.wanted("another").is_empty());
        assert_eq!(beyond.take("s").len(), 2);
        assert!(!beyond.lets("s", "cdn.example") && beyond.wanted("s").is_empty(), "nobody else asks meanwhile");
        beyond.answered("s", &["cdn.example".into()], true);
        beyond.answered("s", &["evil.example".into(), "never-asked.example".into()], false);
        assert!(beyond.lets("s", "cdn.example") && !beyond.lets("another", "cdn.example"));
        assert!(!beyond.lets("s", "evil.example") && beyond.wanted("s").is_empty(), "a no is not asked again");
        beyond.answered("s", &["evil.example".into(), "sneaky.example".into()], true);
        assert!(!beyond.lets("s", "evil.example") && !beyond.lets("s", "sneaky.example"), "a yes is only for what was asked");
        beyond.ask_again("s");
        assert!(!beyond.lets("s", "evil.example"));
        assert_eq!(beyond.wanted("s"), ["evil.example", "sneaky.example"]);
        beyond.forget("s");
        assert!(!beyond.lets("s", "cdn.example"));
    }

    #[test]
    fn a_question_never_names_more_hosts_than_a_person_reads() {
        let beyond = Beyond::default();
        for n in 0..500 {
            beyond.lets("s", &format!("h{n:03}.example"));
        }
        let first = beyond.take("s");
        assert_eq!(first.len(), ASKED_AT_ONCE);
        assert!(beyond.wanted("s").iter().all(|h| !first.contains(h)), "the others wait for the next question");
    }
}
