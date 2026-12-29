//! Waiting for something, or for the person to stop it, whichever comes first.
//!
//! What can be stopped carries a flag that anyone may set. Whatever waits (for a model to load, for a provider to
//! answer, for a program to end) waits beside this, so that a stop is heard at once and not when the wait is over.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often the flag is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(40);

/// Ends when `stop` is set.
pub(crate) async fn stopped(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// What `work` gives, or `None` when it was stopped first. What was not done then is dropped where it stood: only for
/// work that may be. Work that is ready goes before a stop: whoever asks for one piece after another looks at the flag
/// between them.
pub(crate) async fn unless_stopped<T>(stop: &AtomicBool, work: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        // Asked in this order, so that what is ready is never lost to a stop that came in the same moment.
        biased;
        done = work => Some(done),
        _ = stopped(stop) => None,
    }
}
