//! Why the server stops, said to the windows as it does (`server.stopping`, DECISIONS F44): whether it comes back, and as
//! what, is not theirs to guess.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Somebody asked for it: it stays stopped.
    Asked,
    /// It starts again, as it was.
    Restart,
    /// It starts again as a new version.
    Update,
    /// It starts again as the version before.
    Back,
    /// The system ended it: the computer goes off, or whoever started it stops it.
    System,
}

#[derive(Default)]
pub struct Stop {
    asked: tokio::sync::Notify,
    why: Mutex<Option<Why>>,
    begun: AtomicBool,
}

impl Stop {
    fn why(&self) -> std::sync::MutexGuard<'_, Option<Why>> {
        self.why.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stops the server.
    pub fn now(&self, why: Why) {
        *self.why() = Some(why);
        self.asked.notify_one();
    }

    /// The service manager was asked to start the server again: it stops it with the system's signal, for this reason.
    pub fn expect(&self, why: Why) {
        *self.why() = Some(why);
    }

    /// It did not, and the server goes on.
    pub fn no_more(&self) {
        *self.why() = None;
    }

    /// Ends when the server is asked to stop from within.
    pub async fn asked(&self) {
        self.asked.notified().await;
    }

    /// The server stops from here on. Why it does.
    pub fn begins(&self) -> Why {
        self.begun.store(true, Ordering::SeqCst);
        self.why().unwrap_or(Why::System)
    }

    pub fn has_begun(&self) -> bool {
        self.begun.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stop_says_why_and_the_systems_own_is_told_apart() {
        let stop = Stop::default();
        stop.now(Why::Asked);
        stop.asked().await;
        assert!(!stop.has_begun());
        assert_eq!(stop.begins(), Why::Asked);
        assert!(stop.has_begun());
        // The service manager's signal says nothing of its reason: what it was asked for is remembered.
        let stop = Stop::default();
        stop.expect(Why::Update);
        assert_eq!(stop.begins(), Why::Update);
        let stop = Stop::default();
        stop.expect(Why::Update);
        stop.no_more();
        assert_eq!(stop.begins(), Why::System);
        assert_eq!(serde_json::to_value(Why::Back).unwrap(), "back");
    }
}
