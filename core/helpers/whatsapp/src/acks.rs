//! Whether what was sent reached WhatsApp. The library answers once something is written to the connection, which says
//! little when the connection is dying: only WhatsApp's own word on it (its ack, by the id it was sent with) means that
//! it arrived. A message is sent with an id of its own, chosen by the core and the same at every try: WhatsApp, and the
//! phones it reaches, take a second one with the same id for the first. So one that got no word is sent again as soon as
//! WhatsApp is connected again, as long as its time is not up; after that it is neither done nor refused, but unknown.

use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::Instant;
use whatsapp_rust::prelude::*;
use whatsapp_rust::request::IqError;
use whatsapp_rust::{SendError, SendResult};

/// Why an order has no answer to give.
#[derive(Debug, PartialEq)]
pub enum Fail {
    /// It was certainly not done.
    Not(String),
    /// It may have been done all the same.
    Unknown(String),
}

impl From<String> for Fail {
    fn from(why: String) -> Self {
        Fail::Not(why)
    }
}

impl From<&str> for Fail {
    fn from(why: &str) -> Self {
        Fail::Not(why.into())
    }
}

pub type Answer = Result<Value, Fail>;

/// How long WhatsApp's word on something sent is waited for, and how much longer than the order's own time: the core
/// waits ten seconds past it for an answer.
const WORD: Duration = Duration::from_secs(20);
const PAST: Duration = Duration::from_secs(8);
/// How long a word is kept for whoever asks for it, and a message with no word for a word that comes late.
const KEPT: Duration = Duration::from_secs(120);
const LATE: Duration = Duration::from_secs(3600);

#[derive(Default)]
struct Book {
    /// What WhatsApp said, by the id it was said of: when, and why not, if it refused.
    said: HashMap<String, (Instant, Option<String>)>,
    /// Messages answered as unknown, with their chats.
    late: HashMap<String, (Instant, String)>,
    /// How many times the connection broke.
    breaks: u64,
}

/// WhatsApp's words on what was sent.
#[derive(Default)]
pub struct Acks {
    book: Mutex<Book>,
    news: Notify,
}

pub static ACKS: LazyLock<Acks> = LazyLock::new(Acks::default);

impl Acks {
    fn book(&self) -> std::sync::MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// WhatsApp took it, or refused it (`error`). Answers its chat when it is a message whose fate was not known until
    /// now, and it arrived.
    pub fn heard(&self, id: &str, error: Option<String>) -> Option<String> {
        let mut book = self.book();
        let now = Instant::now();
        if book.said.len() > 500 {
            book.said.retain(|_, (at, _)| now - *at < KEPT);
        }
        let late = if error.is_none() { book.late.remove(id).map(|(_, chat)| chat) } else { None };
        book.said.insert(id.into(), (now, error));
        drop(book);
        self.news.notify_waiters();
        late
    }

    /// The connection broke: no word comes any more on what was sent over it.
    pub fn broke(&self) {
        self.book().breaks += 1;
        self.news.notify_waiters();
    }

    pub fn breaks(&self) -> u64 {
        self.book().breaks
    }

    /// WhatsApp's word on something sent when `breaks` breaks had been: `None` when none came.
    async fn word(&self, id: &str, breaks: u64, until: Instant) -> Option<Option<String>> {
        loop {
            let news = self.news.notified();
            tokio::pin!(news);
            news.as_mut().enable();
            {
                let mut book = self.book();
                if let Some((_, error)) = book.said.remove(id) {
                    return Some(error);
                }
                if book.breaks != breaks {
                    return None;
                }
            }
            if tokio::time::timeout_at(until, news).await.is_err() {
                return None;
            }
        }
    }

    /// A word kept for an id that is used again (a channel's post is edited under its own id) is not about what comes now.
    pub fn forget(&self, id: &str) {
        self.book().said.remove(id);
    }

    /// Whether WhatsApp took something sent when `breaks` breaks had been.
    pub async fn taken(&self, id: &str, breaks: u64, until: Instant) -> Answer {
        match self.word(id, breaks, (Instant::now() + WORD).min(until + PAST)).await {
            Some(None) => Ok(serde_json::json!({})),
            Some(Some(code)) => Err(Fail::Not(refused(&code))),
            None => Err(Fail::Unknown("WhatsApp did not say that it has it".into())),
        }
    }

    fn unknown(&self, id: &str, chat: &str) {
        let mut book = self.book();
        let now = Instant::now();
        book.late.retain(|_, (at, _)| now - *at < LATE);
        book.late.insert(id.into(), (now, chat.into()));
    }
}

/// What WhatsApp's refusals mean, where it is known.
fn refused(code: &str) -> String {
    match code {
        "463" => "WhatsApp does not let this account write to this person now (463): they have to write first".into(),
        "404" => "WhatsApp does not know this chat (404)".into(),
        _ => format!("WhatsApp refused it ({code})"),
    }
}

/// The library's errors that come before anything of the message is written: it was certainly not sent.
fn nothing_sent(e: &SendError) -> bool {
    match e {
        SendError::Client(e) => matches!(e, whatsapp_rust::ClientError::NotConnected | whatsapp_rust::ClientError::NotLoggedIn),
        SendError::MessageRef(_)
        | SendError::InvalidSecret(_)
        | SendError::NotLoggedIn
        | SendError::Iq(_)
        | SendError::InvalidRequest(_)
        | SendError::StatusRecipients(_)
        | SendError::NoRecipientDevice(_)
        | SendError::PrimaryDeviceRejected(_)
        | SendError::RequiredSenderKeyDistribution(_)
        | SendError::RecipientNoLid(_)
        | SendError::Reaction(_)
        | SendError::Addon(_) => true,
        _ => false,
    }
}

/// Of those: the connection broke before the message went, and it can go over the next one.
fn broke_before(e: &SendError) -> bool {
    use whatsapp_rust::ClientError::NotConnected;
    matches!(e, SendError::Client(NotConnected) | SendError::Iq(IqError::Timeout | IqError::NotConnected | IqError::Disconnected(_) | IqError::Socket(_) | IqError::InternalChannelClosed))
}

/// An error of the library's: whether what was asked may have been done although it says so.
pub fn failed<E: Error + 'static>(e: E) -> Fail {
    let mut at: Option<&(dyn Error + 'static)> = Some(&e);
    let mut unknown = false;
    while let Some(cause) = at {
        if let Some(send) = cause.downcast_ref::<SendError>() {
            unknown = !nothing_sent(send);
            break;
        }
        // A question WhatsApp did not answer may have been taken all the same.
        if let Some(iq) = cause.downcast_ref::<IqError>() {
            unknown = matches!(iq, IqError::Timeout | IqError::Disconnected(_) | IqError::InternalChannelClosed | IqError::Socket(_) | IqError::EncryptSend(_));
            break;
        }
        at = cause.source();
    }
    if unknown { Fail::Unknown(e.to_string()) } else { Fail::Not(e.to_string()) }
}

/// Sends a message with an id of its own, until WhatsApp says it has it, refuses it, or its time is up. `ready`: waits
/// for WhatsApp to be connected, as long as it is told; `go`: sends it, each time with the same id.
pub async fn once<R, RF, G, GF>(acks: &Acks, chat: &str, id: &str, until: Instant, ready: R, mut go: G) -> Result<(), Fail>
where
    R: Fn(Duration) -> RF,
    RF: Future<Output = bool>,
    G: FnMut() -> GF,
    GF: Future<Output = Result<(), SendError>>,
{
    // Why nobody knows whether it arrived, once a try may have.
    let mut unsure: Option<String> = None;
    let mut refusals = 0;
    let over = |unsure: Option<String>, why: &str| match unsure {
        Some(first) => {
            acks.unknown(id, chat);
            Fail::Unknown(first)
        }
        None => Fail::Not(why.into()),
    };
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || !ready(left).await || Instant::now() >= until {
            return Err(over(unsure, "WhatsApp is not connected now"));
        }
        let breaks = acks.breaks();
        let why = match go().await {
            Ok(()) => "WhatsApp did not say that it has it".to_string(),
            // Once more when there is a connection again.
            Err(e) if broke_before(&e) => {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
            Err(e) if nothing_sent(&e) => return Err(over(unsure, &e.to_string())),
            Err(e) => e.to_string(),
        };
        match acks.word(id, breaks, (Instant::now() + WORD).min(until + PAST)).await {
            Some(None) => return Ok(()),
            // The group's people changed since, or WhatsApp is busy: the library looks again who is in it, and WhatsApp
            // did not take this one.
            Some(Some(code)) if refusals < 2 && matches!(code.as_str(), "420" | "421" | "500" | "503") => {
                refusals += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            Some(Some(code)) => return Err(over(unsure, &refused(&code))),
            None => unsure = Some(why),
        }
    }
}

/// The same for a message, through the library.
pub async fn send(client: &Client, to: &Jid, message: &wa::Message, id: &whatsapp_rust::MessageId, until: Instant) -> Result<(), Fail> {
    let ready = |left: Duration| async move { client.wait_for_session_ready(left).await.is_ok() };
    once(&ACKS, &to.to_string(), id.as_str(), until, ready, || async {
        let options = whatsapp_rust::SendOptions::default().with_message_id(id.clone());
        client.send(whatsapp_rust::SendRequest::new(to, message.clone()).with_options(options)).await.map(|_| ())
    })
    .await
}

/// Something done to a message (a reaction, an edit, a deletion, a pin, a vote): whether WhatsApp took it. `breaks`: how
/// many there had been before it was done.
pub async fn acted<E: Error + 'static>(went: Result<SendResult, E>, breaks: u64, until: Instant) -> Answer {
    let sent = went.map_err(failed)?;
    ACKS.taken(sent.message_id.as_str(), breaks, until).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    /// Sends "m1" within ten seconds over a connection that behaves as `each` says, at each try (counted from 1).
    async fn sent(acks: &Arc<Acks>, each: impl Fn(usize) -> Result<(), SendError>) -> (Result<(), Fail>, usize) {
        let tries = AtomicUsize::new(0);
        let went = once(
            acks,
            "chat",
            "m1",
            Instant::now() + Duration::from_secs(10),
            |_| async { true },
            || {
                let went = each(tries.fetch_add(1, SeqCst) + 1);
                async move { went }
            },
        )
        .await;
        (went, tries.load(SeqCst))
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_is_sent_only_when_whatsapp_says_it_has_it() {
        let acks = Arc::new(Acks::default());
        let word = |error: Option<&'static str>| {
            let acks = acks.clone();
            move |_| {
                acks.heard("m1", error.map(str::to_string));
                Ok(())
            }
        };
        assert_eq!(sent(&acks, word(None)).await, (Ok(()), 1));
        let (went, tries) = sent(&acks, word(Some("463"))).await;
        assert!(matches!(went, Err(Fail::Not(why)) if why.contains("463")));
        assert_eq!(tries, 1, "a refusal is not tried again");
        // Written to the connection, and not a word: nobody knows.
        let (went, _) = sent(&acks, |_| Ok(())).await;
        assert!(matches!(went, Err(Fail::Unknown(_))), "{went:?}");
        // Its word comes after all: it arrived, and its chat is told.
        assert_eq!(acks.heard("m1", None).as_deref(), Some("chat"));
        assert_eq!(acks.heard("m1", None), None, "told once");
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_the_connection_broke_under_goes_again_with_the_same_id_while_it_has_time() {
        let acks = Arc::new(Acks::default());
        let started = Instant::now();
        let (went, tries) = sent(&acks, |n| {
            if n == 1 {
                acks.broke()
            } else {
                drop(acks.heard("m1", None))
            }
            Ok(())
        })
        .await;
        assert_eq!((went, tries), (Ok(()), 2));
        assert!(started.elapsed() < Duration::from_secs(1), "at once when it is connected again");
        // Not connected at all: it was certainly not sent, and is not sent once its time is up.
        let (went, _) = sent(&acks, |_| Err(SendError::Client(whatsapp_rust::ClientError::NotConnected))).await;
        assert!(matches!(went, Err(Fail::Not(_))), "{went:?}");
        // The first try may have arrived; what the second one says does not change that.
        let (went, _) = sent(&acks, |n| {
            if n == 1 {
                acks.broke();
                Ok(())
            } else {
                Err(SendError::NotLoggedIn)
            }
        })
        .await;
        assert!(matches!(went, Err(Fail::Unknown(_))), "{went:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_whose_time_is_up_is_not_sent() {
        let acks = Acks::default();
        let tries = AtomicUsize::new(0);
        let ready = |left: Duration| async move {
            // Connected again only once its time is over.
            tokio::time::sleep(left).await;
            true
        };
        let went = once(&acks, "chat", "m1", Instant::now() + Duration::from_secs(5), ready, || {
            tries.fetch_add(1, SeqCst);
            async { Ok(()) }
        })
        .await;
        assert!(matches!(went, Err(Fail::Not(_))));
        assert_eq!(tries.load(SeqCst), 0);
    }

    #[test]
    fn a_question_without_an_answer_may_have_been_done() {
        assert!(matches!(failed(IqError::Timeout), Fail::Unknown(_)));
        assert!(matches!(failed(IqError::NotConnected), Fail::Not(_)));
        assert!(matches!(failed(whatsapp_rust::ClientError::Iq(IqError::Timeout)), Fail::Unknown(_)), "also inside another error");
        assert!(matches!(failed(SendError::Iq(IqError::Timeout)), Fail::Not(_)), "asked before the message goes");
    }
}
