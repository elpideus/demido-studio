//! Keeping an account or a bot connected to its service, by itself: one loop for all of them (the linked accounts
//! of `linked`, the bots of `bots`).
//!
//! A connection ends for one of a few reasons, and each has its own way on:
//!
//! - **It broke** (the network, the service restarting, a request to connect again): it is made again after a
//!   pause. The pauses grow, from about 5 seconds to about 5 minutes, and start small again once a connection has
//!   held for a minute. Each has some chance in it, so the accounts that all broke together (the computer woke, the
//!   network came back) do not all come back in the same second.
//! - **Its key cannot be read now**: the vault is locked (it goes on once unlocked, U43), or the system's keyring
//!   gives nothing (asked again after a minute, then less and less often: each time may show the person a prompt).
//! - **The service refused it** (signed out, banned, a wrong token): nothing is tried again until the person does
//!   something about it, or says to try again.
//! - **It is over**: the person signed it out.
//!
//! How it stands is kept in a [`Link`], which the window shows.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Notify;
use tokio::time::Instant;
use utoipa::ToSchema;

use crate::events::EventLog;
use crate::vault::Vault;
use crate::{Error, Result, now_ms};

/// The first pause, and the longest.
const SHORTEST: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_secs(300);
/// A connection that held this long was a good one: the next pause is a short one again.
const GOOD: Duration = Duration::from_secs(60);
/// The keyring is asked again after a minute first, then less and less often.
const KEYRING_FIRST: Duration = Duration::from_secs(60);
const KEYRING_LONGEST: Duration = Duration::from_secs(900);
/// What the person can do about a keyring that gives nothing, whatever it said itself.
const KEYRING_WORDS: &str = "Its key is in this computer's keyring, which did not give it. If the keyring is locked, unlock it.";

/// How a connection stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
// Named apart from a model's sight (`sight::State`) in the API's description.
#[schema(as = ConnectionState)]
pub enum State {
    /// Being made.
    #[default]
    Connecting,
    /// The service answers.
    Connected,
    /// It broke, and is made again by itself at `again_at`.
    Waiting,
    /// Its key cannot be read now: the vault is locked, or the system's keyring gives nothing.
    Locked,
    /// The service refused it. Only the person can go on: link it again, or try again.
    Refused,
    /// It is over: signed out.
    Stopped,
}

/// How a connection stands, as the window sees it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Standing {
    pub state: State,
    /// Since when (milliseconds since 1970).
    pub since: i64,
    /// Why it is not connected, in words for the person: what the computers said of it is in Demido's own log.
    pub why: Option<String>,
    /// When it is tried again by itself, if it is.
    pub again_at: Option<i64>,
    /// How many times in a row it was tried with no good connection.
    pub tries: u32,
}

/// Told of each change: how it stands now, and whether that is news (it was connected and broke, it is refused…)
/// rather than one more try of what already did not go.
type Told = Box<dyn Fn(&Standing, bool) + Send + Sync>;

/// One connection's standing, shared by the loop that keeps it, the service that says when it is connected, and the
/// window that shows it.
pub struct Link {
    /// The service's name, as the person knows it.
    service: &'static str,
    standing: Mutex<Standing>,
    /// When the service last said it is connected, while it still is; and how long the last connection held, if there
    /// was one.
    connected: Mutex<(Option<Instant>, Option<Duration>)>,
    again: Notify,
    told: Told,
    /// The last state that was not a try.
    settled: Mutex<Option<State>>,
}

impl Link {
    /// `told`: called with every change of how it stands.
    pub fn new(service: &'static str, told: impl Fn(&Standing, bool) + Send + Sync + 'static) -> Self {
        Self { service, standing: Mutex::new(Standing { since: now_ms(), ..Standing::default() }), connected: Mutex::default(), again: Notify::new(), told: Box::new(told), settled: Mutex::default() }
    }

    /// A link whose changes are said as events: `<what>.connection` of each, for the window; and in the log, what is
    /// news: `<what>.waiting` (for the vault or the keyring) and `<what>.stopped` (why, and whether it is tried again).
    pub fn said_as(events: Arc<EventLog>, what: &'static str, service: &'static str, id: &str) -> Self {
        let id = id.to_string();
        Self::new(service, move |s, news| {
            events.tell(&format!("{what}.connection"), Some(&id), json!(s));
            let kept = match s.state {
                State::Locked if news => events.append(&format!("{what}.waiting"), Some(&id), json!({ "for": "the vault", "why": s.why })),
                State::Waiting | State::Refused if news => events.append(&format!("{what}.stopped"), Some(&id), json!({ "problem": s.why, "again": s.state == State::Waiting })),
                _ => return,
            };
            if let Err(e) = kept {
                tracing::warn!("what happened to the connection of {what} {id} could not be kept: {e}");
            }
        })
    }

    pub fn standing(&self) -> Standing {
        self.standing.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The service answers: said by the connection itself, as often as it likes.
    pub fn connected(&self) {
        {
            let mut c = self.connected.lock().unwrap_or_else(|e| e.into_inner());
            c.0.get_or_insert_with(Instant::now);
        }
        self.set(State::Connected, None, None, None);
    }

    /// The connection broke, and is being made again by what made it (WhatsApp's helper does so itself).
    pub fn broke(&self, why: &str) {
        self.hold();
        self.set(State::Waiting, Some(why.into()), None, None);
    }

    /// Tries again now what waits to be tried again.
    pub fn try_now(&self) {
        self.again.notify_waiters();
    }

    /// The connection is over: how long it held is noted.
    fn hold(&self) {
        let mut c = self.connected.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(since) = c.0.take() {
            c.1 = c.1.max(Some(since.elapsed()));
        }
    }

    /// How long the run that just ended was connected, if it ever was.
    fn held(&self) -> Option<Duration> {
        self.hold();
        self.connected.lock().unwrap_or_else(|e| e.into_inner()).1.take()
    }

    fn set(&self, state: State, why: Option<String>, again_in: Option<Duration>, tries: Option<u32>) {
        let now = {
            let mut s = self.standing.lock().unwrap_or_else(|e| e.into_inner());
            let next = Standing { state, since: if s.state == state { s.since } else { now_ms() }, why, again_at: again_in.map(|d| now_ms() + d.as_millis() as i64), tries: tries.unwrap_or(s.tries) };
            if *s == next {
                return;
            }
            *s = next.clone();
            next
        };
        let news = now.state != State::Connecting && self.settled.lock().unwrap_or_else(|e| e.into_inner()).replace(now.state) != Some(now.state);
        (self.told)(&now, news);
    }
}

/// Why a connection broke, in words for the person. What the computers said of it ("Connection refused (os error 111)")
/// helps nobody at the window: that goes to the log. `held`: it was connected before it broke.
pub(crate) fn in_words(service: &str, held: bool, e: &Error) -> String {
    let said = match e {
        Error::Net(said) => said.to_lowercase(),
        Error::Db(_) | Error::Io(_) | Error::Json(_) | Error::Other(_) => return format!("Something went wrong in Demido itself, so it is not connected to {service}."),
        // The others were written for the person.
        _ => return e.to_string(),
    };
    // The system's number for it: its words are in the person's language on Windows.
    let number = said.split("os error ").nth(1).and_then(|n| n.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok());
    let any = |of: &[&str]| of.iter().any(|w| said.contains(w));
    // No network, no way there, or no address for its name: on Linux, macOS and Windows.
    if matches!(number, Some(100 | 101 | 113 | 50 | 51 | 65 | 10050 | 10051 | 10065 | 11001 | 11002 | 11004))
        || any(&["dns error", "lookup address", "unreachable", "no route to host", "cannot be found. this computer"])
    {
        format!("{service} cannot be found. This computer may not be connected to the internet.")
    } else if matches!(number, Some(110 | 60 | 10060)) || any(&["timed out", "timeout", "did not answer in time"]) {
        format!("{service} did not answer in time.")
    } else if any(&["said no", "did not let demido in", "did not allow", "a problem of its own"]) {
        format!("{service} did not let Demido in this time.")
    } else if said.contains("'s helper") {
        format!("The part of Demido that speaks with {service} stopped.")
    } else if held {
        format!("The connection to {service} broke.")
    } else {
        format!("{service} could not be reached.")
    }
}

/// The pauses between tries: each about twice the one before, up to a longest.
struct Pauses {
    next: Duration,
    first: Duration,
    longest: Duration,
}

impl Pauses {
    fn new(first: Duration, longest: Duration) -> Self {
        Self { next: first, first, longest }
    }

    /// The next pause: between three quarters of it and all of it, by chance.
    fn take(&mut self) -> Duration {
        let mut b = [0u8; 2];
        // Without the system's randomness the pause is whole, which is as good.
        let chance = getrandom::fill(&mut b).map_or(1.0, |()| f64::from(u16::from_le_bytes(b)) / f64::from(u16::MAX));
        let pause = self.next.mul_f64(0.75 + 0.25 * chance);
        self.next = (self.next * 2).min(self.longest);
        pause
    }

    fn reset(&mut self) {
        self.next = self.first;
    }
}

/// Runs a connection, and runs it again each time it breaks, until it is over or refused. `run` answers why it ended:
/// `Invalid` is a refusal, `Locked` and `Keyring` a key that cannot be read now, `NotFound` something that is no
/// longer in Demido; any other error is a connection that broke; no error is one the person ended. Answers how it
/// ended for good: `None` when it is over.
pub async fn keep_connected<R, F>(link: &Link, vault: &Vault, mut run: R) -> Option<String>
where
    R: FnMut() -> F,
    F: Future<Output = Result<()>>,
{
    let mut pauses = Pauses::new(SHORTEST, LONGEST);
    let mut keyring = Pauses::new(KEYRING_FIRST, KEYRING_LONGEST);
    let mut tries = 0u32;
    // What the log says of it, once for as long as it is the same.
    let mut logged = String::new();
    let mut log = |e: &Error| {
        let said = e.to_string();
        if said != logged {
            tracing::warn!("not connected to {}: {said}", link.service);
            logged = said;
        }
    };
    loop {
        link.set(State::Connecting, link.standing().why, None, Some(tries));
        let ended = run().await;
        let held = link.held();
        if held.is_some_and(|h| h >= GOOD) {
            pauses.reset();
            tries = 0;
        }
        tries += 1;
        match ended {
            Ok(()) | Err(Error::NotFound(_)) => {
                link.set(State::Stopped, None, None, Some(0));
                return None;
            }
            Err(Error::Invalid(why)) => {
                link.set(State::Refused, Some(why.clone()), None, Some(tries));
                return Some(why);
            }
            Err(Error::Locked(why)) => {
                // Said by a vault that is not locked: its key does not open what it should. It is asked again as the
                // keyring is, and not at once, over and over.
                if !vault.is_locked() {
                    let pause = keyring.take();
                    link.set(State::Locked, Some(why), Some(pause), Some(0));
                    pause_or_now(link, pause).await;
                    (tries, pauses.next) = (0, SHORTEST);
                    continue;
                }
                link.set(State::Locked, Some(why), None, Some(0));
                tokio::select! {
                    _ = vault.until_unlocked() => {}
                    _ = link.again.notified() => {}
                }
                (tries, pauses.next) = (0, SHORTEST);
                continue;
            }
            Err(e @ Error::Keyring(_)) => {
                log(&e);
                let pause = keyring.take();
                link.set(State::Locked, Some(KEYRING_WORDS.into()), Some(pause), Some(0));
                pause_or_now(link, pause).await;
                (tries, pauses.next) = (0, SHORTEST);
                continue;
            }
            // The service says when it may be asked again, and the person cannot make that sooner.
            Err(Error::TooFast { why, wait }) => {
                let pause = pauses.take().max(wait);
                link.set(State::Waiting, Some(why), Some(pause), Some(tries));
                tokio::time::sleep(pause).await;
            }
            Err(e) => {
                log(&e);
                let pause = pauses.take();
                link.set(State::Waiting, Some(in_words(link.service, held.is_some(), &e)), Some(pause), Some(tries));
                pause_or_now(link, pause).await;
            }
        }
        keyring.reset();
    }
}

/// Waits a pause out, or until the person says to try again.
async fn pause_or_now(link: &Link, pause: Duration) {
    tokio::select! {
        _ = tokio::time::sleep(pause) => {}
        _ = link.again.notified() => {}
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// How a connection of a test goes: how long until it is connected (if it is), how long it holds, how it ends.
    type Turn = (Option<Duration>, Duration, Result<()>);

    /// Keeps a connection that goes as `turns` say, and answers when each try began (since the start), what was told,
    /// and how it ended.
    async fn kept(turns: Vec<Turn>) -> (Vec<Duration>, Vec<Standing>, Option<String>) {
        let home = crate::testing::TempDir::new("connection");
        let vault = Vault::in_file(&home);
        let said: Arc<Mutex<Vec<Standing>>> = Arc::default();
        let link = Arc::new(Link::new("Discord", {
            let said = said.clone();
            move |s, _| said.lock().unwrap().push(s.clone())
        }));
        let turns = Mutex::new(VecDeque::from(turns));
        let (start, began) = (Instant::now(), Mutex::new(Vec::new()));
        let ended = keep_connected(&link, &vault, || {
            began.lock().unwrap().push(start.elapsed());
            let turn = turns.lock().unwrap().pop_front().expect("tried once more than the test plays");
            let link = link.clone();
            async move {
                if let Some(after) = turn.0 {
                    tokio::time::sleep(after).await;
                    link.connected();
                }
                tokio::time::sleep(turn.1).await;
                turn.2
            }
        })
        .await;
        let said = said.lock().unwrap().clone();
        (began.into_inner().unwrap(), said, ended)
    }

    fn broke() -> Result<()> {
        Err(Error::Net("The network went away.".into()))
    }

    const NONE: Duration = Duration::ZERO;

    #[tokio::test(start_paused = true)]
    async fn the_pauses_grow_and_start_small_again_after_a_good_connection() {
        let mut turns: Vec<Turn> = (0..9).map(|_| (None, NONE, broke())).collect();
        // An hour of good connection, then a drop; and one that broke as soon as it was made.
        turns.push((Some(NONE), Duration::from_secs(3600), broke()));
        turns.push((Some(NONE), Duration::from_secs(1), broke()));
        turns.push((None, NONE, Ok(())));
        let (began, said, ended) = kept(turns).await;
        assert_eq!(ended, None);
        let pauses: Vec<f64> = began.windows(2).map(|w| (w[1] - w[0]).as_secs_f64()).collect();
        for (n, whole) in [5.0, 10.0, 20.0, 40.0, 80.0, 160.0, 300.0, 300.0, 300.0].into_iter().enumerate() {
            assert!(pauses[n] <= whole + 0.01 && pauses[n] >= whole * 0.75 - 0.01, "pause {n}: {pauses:?}");
        }
        assert!((3600.0..=3605.01).contains(&pauses[9]), "after a good hour, a few seconds: {pauses:?}");
        assert!((8.5..=11.01).contains(&pauses[10]), "one that broke at once is not a good one: {pauses:?}");
        // The window is told of each: connected clears why it was not, and the tries are counted anew.
        let connected = said.iter().position(|s| s.state == State::Connected).unwrap();
        assert_eq!((said[connected].why.clone(), said[connected - 1].tries), (None, 9));
        assert_eq!((said[connected + 1].state, said[connected + 1].tries), (State::Waiting, 1));
        assert!(said[connected + 1].again_at.is_some() && said[connected + 1].why.as_deref() == Some("The connection to Discord broke."));
        assert_eq!(said.last().unwrap().state, State::Stopped);
    }

    /// Said to the person in words of Demido's, never in the computers'.
    #[test]
    fn why_a_connection_broke_is_said_in_plain_words() {
        let net = |said: &str| Error::Net(said.into());
        let cases = [
            (false, net("Connection refused (os error 111)"), "Discord could not be reached."),
            (false, net("Discord could not be reached (error sending request)."), "Discord could not be reached."),
            (true, net("Discord's Gateway closed (IO error: Connection reset by peer (os error 104))."), "The connection to Discord broke."),
            (true, net("Discord's Gateway could not be reached (Network is unreachable (os error 101))."), "Discord cannot be found. This computer may not be connected to the internet."),
            (false, net("failed to lookup address information: Name or service not known"), "Discord cannot be found. This computer may not be connected to the internet."),
            // As Windows says it, in the person's language.
            (false, net("Discord's Gateway could not be reached (Host sconosciuto. (os error 11001))."), "Discord cannot be found. This computer may not be connected to the internet."),
            (true, net("Discord's Gateway could not be reached (Connection timed out (os error 110))."), "Discord did not answer in time."),
            (false, net("Discord said no (503 Service Unavailable): no reason given"), "Discord did not let Demido in this time."),
            (true, net("Discord's helper stopped: the store could not be opened (disk I/O error)."), "The part of Demido that speaks with Discord stopped."),
            (true, Error::Io(std::io::Error::from_raw_os_error(28)), "Something went wrong in Demido itself, so it is not connected to Discord."),
            // Written for the person already.
            (true, Error::Busy("Demido is stopping.".into()), "Demido is stopping."),
        ];
        for (held, e, words) in cases {
            assert_eq!(in_words("Discord", held, &e), words, "{e}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_keyring_said_itself_is_not_what_the_person_is_told() {
        let keyring = Error::Keyring("The Secret Service did not give the bot's token: Platform secure storage failure: zbus error. If the keyring is locked, unlock it.".into());
        let (_, said, _) = kept(vec![(None, Duration::ZERO, Err(keyring)), (None, Duration::ZERO, Ok(()))]).await;
        let locked = said.iter().find(|s| s.state == State::Locked).unwrap();
        assert!(locked.why.as_deref().is_some_and(|w| w.contains("unlock it") && !w.contains("zbus")), "{locked:?}");
    }

    /// Not one second before the time the service gave, nor by a `connect` of the person's.
    #[tokio::test(start_paused = true)]
    async fn a_service_that_says_too_fast_is_left_alone_for_as_long_as_it_says() {
        let fast = |s: u64| Err(Error::too_fast("Telegram", Duration::from_secs(s)));
        let (began, said, _) = kept(vec![(None, NONE, fast(420)), (None, NONE, fast(0)), (None, NONE, Ok(()))]).await;
        let pauses: Vec<f64> = began.windows(2).map(|w| (w[1] - w[0]).as_secs_f64()).collect();
        assert!(pauses[0] >= 420.0 && pauses[0] < 450.0 && pauses[1] >= 3.0, "{pauses:?}");
        let waiting = said.iter().find(|s| s.state == State::Waiting).unwrap();
        assert!(waiting.why.as_deref().is_some_and(|w| w.contains("7 minutes")) && waiting.again_at.is_some(), "{waiting:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_is_not_tried_again_and_a_keyring_is_less_and_less_often() {
        let no = || Err(Error::Keyring("The keyring is locked.".into()));
        let (began, said, ended) = kept(vec![(None, NONE, no()), (None, NONE, no()), (None, NONE, broke()), (None, NONE, Err(Error::Invalid("Signed out on the phone.".into())))]).await;
        assert_eq!(ended.as_deref(), Some("Signed out on the phone."));
        assert_eq!(began.len(), 4);
        assert!((45.0..=60.01).contains(&(began[1] - began[0]).as_secs_f64()), "{began:?}");
        assert!((90.0..=120.01).contains(&(began[2] - began[1]).as_secs_f64()), "{began:?}");
        assert!((began[3] - began[2]).as_secs_f64() <= 5.01, "the keyring's pauses are not the network's: {began:?}");
        assert_eq!((said[0].state, said.last().unwrap().state), (State::Locked, State::Refused));
    }

    #[tokio::test(start_paused = true)]
    async fn the_person_can_say_to_try_again_now() {
        let home = crate::testing::TempDir::new("connection-now");
        let vault = Vault::in_file(&home);
        let link = Arc::new(Link::new("Discord", |_, _| {}));
        let tried = Mutex::new(0);
        let start = Instant::now();
        let pressing = tokio::spawn({
            let link = link.clone();
            async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                link.try_now();
            }
        });
        keep_connected(&link, &vault, || {
            *tried.lock().unwrap() += 1;
            let first = *tried.lock().unwrap() == 1;
            async move { if first { broke() } else { Ok(()) } }
        })
        .await;
        pressing.await.unwrap();
        assert_eq!(*tried.lock().unwrap(), 2);
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }

    #[test]
    fn things_that_broke_together_do_not_come_back_together() {
        let pauses: std::collections::BTreeSet<u128> = (0..20).map(|_| Pauses::new(SHORTEST, LONGEST).take().as_millis()).collect();
        assert!(pauses.len() > 10, "{pauses:?}");
        assert!(pauses.iter().all(|p| (3750..=5000).contains(p)), "{pauses:?}");
    }
}
