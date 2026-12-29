//! Who has a place's browser now (DECISIONS Z23): the model and the person take turns on a page, never both at once.
//!
//! While a model's tool acts on a page the window says so, with a way to take over. The person who takes over holds
//! the browser: the model's next use of it waits until they give it back (or the answer is stopped). And whatever the
//! person does on a page holds the model back a moment too, until they have been still for a little while, so that a
//! click of theirs and a press of the model's never land together.
//!
//! Two tools of one session take turns as well (its tasks may be done apart): each has the page to itself from what it
//! does until it has read what came of it.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::broadcast;
use utoipa::ToSchema;

/// How long the person must have been still before a model's tool acts on the page they were using.
const STILL_FOR: Duration = Duration::from_secs(2);
/// The longest a model's tool waits for a person who keeps using the page without taking it over.
const WAITS_AT_MOST_FOR_STILL: Duration = Duration::from_secs(30);

/// A place's turn, as the window shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = PlaceTurn)]
pub struct Turn {
    /// The person took the browser: a model's tools wait until they give it back.
    pub held: bool,
    /// The tool a model is using on the page now, if one is.
    pub acting: Option<String>,
    /// A model's tool is waiting for the person to give the browser back.
    pub waiting: bool,
}

#[derive(Default)]
struct State {
    turn: Turn,
    touched: Option<Instant>,
    /// Which of the turns taken is the one acting.
    acting: u64,
}

pub struct Turns {
    all: Mutex<HashMap<String, State>>,
    /// The owner of a place whose turn changed.
    news: broadcast::Sender<String>,
    /// The number the next turn has.
    next: AtomicU64,
}

impl Default for Turns {
    fn default() -> Self {
        Self { all: Mutex::default(), news: broadcast::channel(64).0, next: AtomicU64::new(1) }
    }
}

/// A model's tool acting on a place, until it is dropped.
pub struct Acting<'a> {
    turns: &'a Turns,
    owner: String,
    n: u64,
}

impl Drop for Acting<'_> {
    fn drop(&mut self) {
        self.turns.change(&self.owner, |s| {
            // The place may have been closed meanwhile, and be another's since.
            if s.acting == self.n {
                s.turn.acting = None;
            }
        });
    }
}

impl Turns {
    fn change(&self, owner: &str, f: impl FnOnce(&mut State)) {
        let changed = {
            let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
            let state = all.entry(owner.to_string()).or_default();
            let before = state.turn.clone();
            f(state);
            state.turn != before
        };
        if changed {
            let _ = self.news.send(owner.to_string());
        }
    }

    /// A place's turn now.
    pub fn of(&self, owner: &str) -> Turn {
        self.all.lock().unwrap_or_else(|e| e.into_inner()).get(owner).map(|s| s.turn.clone()).unwrap_or_default()
    }

    /// The owners whose turn changed, from now on.
    pub fn listen(&self) -> broadcast::Receiver<String> {
        self.news.subscribe()
    }

    /// The person did something on a page of the place.
    pub fn touched(&self, owner: &str) {
        self.all.lock().unwrap_or_else(|e| e.into_inner()).entry(owner.to_string()).or_default().touched = Some(Instant::now());
    }

    /// The person takes the browser, or gives it back.
    pub fn hold(&self, owner: &str, held: bool) {
        self.change(owner, |s| s.turn.held = held);
    }

    /// Waits for the model's turn on a place, and takes it for `tool`: while the person holds the browser, until they
    /// give it back; while they are using it, until they have been still a moment; while another tool is, until it is
    /// done. `Err` when the answer is stopped.
    pub async fn take<'a>(&'a self, owner: &str, tool: &str, stop: &AtomicBool) -> Result<Acting<'a>, String> {
        let started = Instant::now();
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        loop {
            if let Err(why) = super::stopped(stop) {
                self.change(owner, |s| s.turn.waiting = false);
                return Err(why);
            }
            let mut taken = false;
            self.change(owner, |s| {
                let busy = s.touched.is_some_and(|t| t.elapsed() < STILL_FOR) && started.elapsed() <= WAITS_AT_MOST_FOR_STILL;
                if s.turn.held {
                    s.turn.waiting = true;
                } else if s.turn.acting.is_none() && !busy {
                    (s.turn.waiting, s.turn.acting, s.acting) = (false, Some(tool.to_string()), n);
                    taken = true;
                }
            });
            if taken {
                return Ok(Acting { turns: self, owner: owner.to_string(), n });
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// Forgets a place's turn: when it closes.
    pub fn forget(&self, owner: &str) {
        self.all.lock().unwrap_or_else(|e| e.into_inner()).remove(owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_model_waits_while_the_person_holds_the_browser_and_says_what_it_does() {
        let turns = std::sync::Arc::new(Turns::default());
        let go = AtomicBool::new(false);
        {
            let acting = turns.take("s1", "press", &go).await.unwrap();
            assert_eq!(turns.of("s1").acting.as_deref(), Some("press"));
            drop(acting);
        }
        assert_eq!(turns.of("s1"), Turn::default());
        // Held: the model's next use waits, and says it waits, until the person gives it back.
        turns.hold("s1", true);
        let waiting = turns.clone();
        let taken = tokio::spawn(async move {
            let go = AtomicBool::new(false);
            waiting.take("s1", "open_page", &go).await.map(|_| ())
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(!taken.is_finished());
        assert!(turns.of("s1").waiting);
        turns.hold("s1", false);
        taken.await.unwrap().unwrap();
        // Stopped while waiting: it gives up, and waits no more.
        turns.hold("s1", true);
        let stop = AtomicBool::new(false);
        let (gave_up, ()) = tokio::join!(turns.take("s1", "press", &stop), async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(turns.of("s1").waiting);
            stop.store(true, Ordering::Relaxed);
        });
        assert!(gave_up.is_err());
        assert_eq!(turns.of("s1"), Turn { held: true, ..Turn::default() });
    }

    #[tokio::test]
    async fn two_tools_of_one_session_act_one_after_the_other_and_another_session_does_not_wait() {
        let turns = Turns::default();
        let go = AtomicBool::new(false);
        let first = turns.take("s1", "open_page", &go).await.unwrap();
        let soon = |owner: &'static str| tokio::time::timeout(Duration::from_millis(500), turns.take(owner, "press", &go));
        assert!(soon("s1").await.is_err(), "the first has the page still");
        assert!(soon("s2").await.unwrap().is_ok());
        assert_eq!(turns.of("s1").acting.as_deref(), Some("open_page"));
        drop(first);
        let second = soon("s1").await.expect("its turn now").unwrap();
        // The place was closed under it, and another tool has the new one: that turn is not ended by this one's end.
        turns.forget("s1");
        let third = soon("s1").await.unwrap().unwrap();
        drop(second);
        assert_eq!(turns.of("s1").acting.as_deref(), Some("press"));
        drop(third);
        assert_eq!(turns.of("s1"), Turn::default());
    }
}
