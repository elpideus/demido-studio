//! The jobs that go on for as long as Demido runs: schedules, price alerts, the care of models (DECISIONS J24).
//!
//! A bare `tokio::spawn` ends at the first fault in it, and nobody hears: schedules then run no more until Demido is
//! started again, and nothing says so. Here each round of a job stands by itself. A fault in one is written in the log,
//! the next round comes at its time, and a job that fails round after round says so in the window, once, and again when
//! it goes well.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use serde_json::json;

use crate::Result;
use crate::events::EventLog;

/// Rounds in a row that fail before the window is told.
const SAYS_AFTER: u32 = 3;

/// What a panic said.
pub(crate) fn said_by(panic: &(dyn std::any::Any + Send)) -> String {
    panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_else(|| "a fault with no words".into())
}

/// Runs a round of a job every so often. `name`: for the log and the event; `what`: what it does, as the window says it
/// ("Schedules"). Ends only when its task is ended, and what a round was doing ends with it.
pub async fn kept_running<F, Fut>(name: &'static str, what: &'static str, every: Duration, events: Arc<EventLog>, mut round: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let mut every = tokio::time::interval(every);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut failed: u32 = 0;
    loop {
        every.tick().await;
        // The making of the round is inside too: it runs the job's own words before the first wait.
        let problem = match AssertUnwindSafe(async { round().await }).catch_unwind().await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e.to_string()),
            Err(panic) => Some(said_by(panic.as_ref())),
        };
        match problem {
            None => {
                if failed >= SAYS_AFTER {
                    tell(&events, "job.mended", name, json!({ "what": what }));
                }
                failed = 0;
            }
            Some(problem) => {
                failed = failed.saturating_add(1);
                tracing::error!("The job \"{name}\" failed {failed} times in a row: {problem}");
                if failed == SAYS_AFTER {
                    tell(&events, "job.failing", name, json!({ "what": what, "problem": problem }));
                }
            }
        }
    }
}

/// Kept in the log where it can be, and told to the open windows in any case: a full disk is one of the reasons to say it.
pub(crate) fn tell(events: &EventLog, kind: &str, subject: &str, data: serde_json::Value) {
    if events.append(kind, Some(subject), data.clone()).is_err() {
        events.tell(kind, Some(subject), data);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::Error;

    fn log() -> Arc<EventLog> {
        Arc::new(EventLog::new(Arc::new(crate::db::Db::memory().unwrap())))
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_goes_on_after_a_fault_and_says_so_when_it_keeps_failing() {
        let events = log();
        let rounds = Arc::new(AtomicU32::new(0));
        let job = {
            let rounds = rounds.clone();
            kept_running("trial", "The trial", Duration::from_secs(1), events.clone(), move || {
                let n = rounds.fetch_add(1, Ordering::Relaxed) + 1;
                async move {
                    match n {
                        // One fault, in the middle of a round: the next goes well, and nobody is bothered with it.
                        2 => panic!("a fault in round {n}"),
                        5..=9 => Err(Error::Other("the disk is full".into())),
                        _ => Ok(()),
                    }
                }
            })
        };
        let kept = tokio::spawn(job);
        tokio::time::sleep(Duration::from_millis(3_500)).await;
        assert_eq!(rounds.load(Ordering::Relaxed), 4, "it went on after the fault");
        assert!(events.after(0, 10).unwrap().is_empty());
        tokio::time::sleep(Duration::from_secs(8)).await;
        let said: Vec<(String, String)> = events.after(0, 10).unwrap().into_iter().map(|e| (e.kind, e.data["problem"].as_str().unwrap_or_default().to_string())).collect();
        assert_eq!(said, [("job.failing".to_string(), "the disk is full".to_string()), ("job.mended".to_string(), String::new())], "said once, and once when it goes well again");
        kept.abort();
        let _ = kept.await;
        let then = rounds.load(Ordering::Relaxed);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(rounds.load(Ordering::Relaxed), then, "ended with its task");
    }

    #[tokio::test(start_paused = true)]
    async fn a_fault_before_the_first_wait_of_a_round_ends_no_job() {
        let rounds = Arc::new(AtomicU32::new(0));
        let counted = rounds.clone();
        let kept = tokio::spawn(kept_running("trial", "The trial", Duration::from_secs(1), log(), move || {
            if counted.fetch_add(1, Ordering::Relaxed) == 0 {
                panic!("before any wait");
            }
            async { Ok(()) }
        }));
        tokio::time::sleep(Duration::from_millis(2_500)).await;
        assert_eq!(rounds.load(Ordering::Relaxed), 3);
        kept.abort();
    }
}
