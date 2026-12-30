//! What the window asks of an account's connection, and how it is answered.
//!
//! An order waits for the connection up to a time. When the time is up and nothing was begun, it is **given up**: the
//! person is told it was not done, and it never is, however late the connection comes back. Once begun it can no
//! longer be given up: then either its answer comes, or nobody can say whether it was done, which is a thing of its
//! own (`Error::Unsure`), never said as a failure. The two are told apart by one mark both sides change at once
//! ([`Reply::begin`], [`Ticket::answer`]), so an order is never both given up and done.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::{Heard, Linked};
use crate::connection::State;
use crate::{Error, Result};

/// What the window asks of a running connection.
#[derive(Debug)]
pub enum Order {
    /// Something the service's connection does, said in JSON (WhatsApp's helper: `linked/whatsapp.rs`), before `until`.
    Ask { what: Value, until: Instant, done: Reply<Value> },
    /// The person removes the account: sign out at the service where it can be done.
    SignOut { done: oneshot::Sender<()> },
    /// Something for the connection that waits for no answer (a frame of the person's voice in a call).
    Tell { what: Value },
    /// A message's file from a byte on, as it comes (`{ chat, id, from }`): Telegram's, chunk by chunk, until the
    /// one who asked stops wanting it.
    Fetch { what: Value, chunks: mpsc::Sender<Result<Vec<u8>>> },
}

impl Order {
    /// Whether nobody waits for it any more: it is not to be done.
    pub(super) fn given_up(&self) -> bool {
        match self {
            Order::Ask { done, .. } => done.turn.load(Ordering::Acquire) == GIVEN_UP,
            Order::Fetch { chunks, .. } => chunks.is_closed(),
            Order::SignOut { .. } | Order::Tell { .. } => false,
        }
    }
}

const WAITING: u8 = 0;
const BEGUN: u8 = 1;
const GIVEN_UP: u8 = 2;

/// Where an order's answer goes: held by the one who does it.
#[derive(Debug)]
pub struct Reply<T> {
    turn: Arc<AtomicU8>,
    done: oneshot::Sender<Result<T>>,
}

/// An order's answer, waited for by the one who gave it.
#[derive(Debug)]
pub struct Ticket<T> {
    turn: Arc<AtomicU8>,
    wait: oneshot::Receiver<Result<T>>,
}

/// What became of an order.
#[derive(Debug)]
pub enum Came<T> {
    Answered(Result<T>),
    /// It was given up before it was begun: it was not done, and will not be.
    NotDone,
    /// It was begun, and the connection broke before its answer.
    Unknown,
    /// It was begun, and its answer takes longer than anyone waits: it may still come here.
    Late(oneshot::Receiver<Result<T>>),
}

/// How much longer an order that was begun is waited for, once its time is up.
const GRACE: Duration = Duration::from_secs(10);

impl<T> Reply<T> {
    pub fn new() -> (Self, Ticket<T>) {
        let (done, wait) = oneshot::channel();
        let turn = Arc::new(AtomicU8::new(WAITING));
        (Self { turn: turn.clone(), done }, Ticket { turn, wait })
    }

    /// Said just before doing it. `false`: it was given up, and must not be done.
    #[must_use]
    pub fn begin(&self) -> bool {
        match self.turn.compare_exchange(WAITING, BEGUN, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => true,
            Err(now) => now == BEGUN,
        }
    }

    pub fn send(self, got: Result<T>) {
        // Nobody may wait for it any more; one who gave a sending does (`Came::Late`).
        let _ = self.done.send(got);
    }
}

/// What an order that was given up while it was being prepared answers: nobody hears it.
pub(super) fn given_up() -> Error {
    Error::Net("This was given up before it was done.".into())
}

impl<T> Ticket<T> {
    /// Waits for the answer until then, and no longer for one that was not begun.
    pub async fn answer(mut self, until: Instant) -> Came<T> {
        // Dropped with no answer: begun or not says which it is.
        let dropped = |turn: &AtomicU8| if turn.load(Ordering::Acquire) == BEGUN { Came::Unknown } else { Came::NotDone };
        match tokio::time::timeout_at(until, &mut self.wait).await {
            Ok(Ok(got)) => return Came::Answered(got),
            Ok(Err(_)) => return dropped(&self.turn),
            Err(_) => {}
        }
        if self.turn.compare_exchange(WAITING, GIVEN_UP, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return Came::NotDone;
        }
        match tokio::time::timeout(GRACE, &mut self.wait).await {
            Ok(Ok(got)) => Came::Answered(got),
            Ok(Err(_)) => dropped(&self.turn),
            Err(_) => Came::Late(self.wait),
        }
    }
}

/// A service's name as the person knows it.
pub(crate) fn service_name(service: &str) -> &'static str {
    match service {
        "whatsapp" => "WhatsApp",
        "telegram" => "Telegram",
        _ => "Discord",
    }
}

impl Linked {
    /// Gives an order to an account's connection and waits for what becomes of it. Discord's are done here, by REST,
    /// whether or not its Gateway is connected. Only what needs what the Gateway told goes to the connection: member lists
    /// and whom a message may name; threads and posts, which are chats by what it told of their server; friends; and read
    /// marks while it is connected, for it told each channel's newest, which may not be kept here.
    pub(super) async fn place(&self, id: &str, what: Value, within: Duration) -> Result<Came<Value>> {
        self.place_until(id, what, Instant::now() + within).await
    }

    pub(super) async fn place_until(&self, id: &str, what: Value, until: Instant) -> Result<Came<Value>> {
        let (account, me) = self.with_me(id)?;
        let (done, ticket) = Reply::new();
        let told = match what["do"].as_str() {
            Some("members" | "people" | "posts" | "post_new" | "thread_new" | "friends" | "befriend" | "block") => true,
            Some("read" | "server_read") => self.connected(id),
            _ => false,
        };
        if account.service == "discord" && !told {
            let client = self.discord_client(id).await?;
            tokio::spawn(async move {
                let got = super::discord::answer(&client, None, &me, &what, &done).await;
                done.send(got);
            });
            return Ok(ticket.answer(until).await);
        }
        let Some(orders) = self.lock().orders.get(id).cloned() else { return Ok(Came::NotDone) };
        // Given in time, or not at all: an order that could not be given is dropped with the wait for its place.
        match tokio::time::timeout_at(until, orders.send(Order::Ask { what, until, done })).await {
            Ok(Ok(())) => Ok(ticket.answer(until).await),
            _ => Ok(Came::NotDone),
        }
    }

    /// Anything a service's connection does that changes nothing there, or whose doing twice does no harm: said in
    /// JSON, answered in JSON.
    pub(super) async fn ask(&self, id: &str, what: Value, within: Duration) -> Result<Value> {
        match self.place(id, what, within).await? {
            Came::Answered(got) => got,
            Came::NotDone => Err(self.not_done(id)),
            Came::Unknown | Came::Late(_) => Err(Error::Net(format!("{} did not answer in time. Try again in a moment.", self.named(id)))),
        }
    }

    /// Something done at the service, and what is then true here (`then`): kept when the service has done it, also
    /// when its answer comes after the wait for it ended.
    pub(super) async fn act(&self, id: &str, what: Value, within: Duration, then: Vec<Heard>) -> Result<Value> {
        let unsure = || Error::Unsure(format!("{} did not answer in time, so it is not known whether this was done. Look again in a moment.", self.named(id)));
        match self.place(id, what, within).await? {
            Came::Answered(got) => {
                let got = got?;
                for heard in then {
                    self.heard(id, heard)?;
                }
                Ok(got)
            }
            Came::NotDone => Err(self.not_done(id)),
            Came::Unknown => Err(unsure()),
            Came::Late(wait) => {
                if let Some(me) = self.shared() {
                    let id = id.to_string();
                    tokio::spawn(async move {
                        if let Ok(Ok(_)) = wait.await {
                            for heard in then {
                                me.hear(&id, heard);
                            }
                        }
                    });
                }
                Err(unsure())
            }
        }
    }

    pub(super) fn named(&self, id: &str) -> &'static str {
        self.get(id).map_or("The service", |a| service_name(&a.service))
    }

    /// Why an order was not done: how the connection stands.
    pub(super) fn not_done(&self, id: &str) -> Error {
        let name = self.named(id);
        let standing = self.lock().links.get(id).map(|l| l.standing()).unwrap_or_default();
        let why = standing.why.map(|w| format!(" {w}")).unwrap_or_default();
        match standing.state {
            State::Connected => Error::Net(format!("{name} took too long, so this was not done. Try again in a moment.")),
            State::Connecting | State::Waiting => Error::Net(format!("{name} is not connected now, so this was not done. Demido is connecting again: try again in a moment.")),
            State::Locked => Error::Net(format!("{name} is not connected, so this was not done.{why}")),
            State::Refused | State::Stopped => Error::Net(format!("{name} is not connected, so this was not done.{why} Look at the account in Messages.")),
        }
    }

    /// Something for the connection that waits for no answer, and is worth nothing later (a frame of a call): one there
    /// is no room for now is dropped.
    pub(super) fn tell_connection(&self, id: &str, what: Value) -> Result<()> {
        let taken = self.lock().orders.get(id).is_some_and(|orders| !matches!(orders.try_send(Order::Tell { what }), Err(mpsc::error::TrySendError::Closed(_))));
        if taken { Ok(()) } else { Err(self.not_done(id)) }
    }

    /// Lines a service answered.
    pub(super) fn lines_of(answer: &Value) -> Vec<super::Line> {
        answer["lines"].as_array().into_iter().flatten().map(super::whatsapp::line_from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_order_given_up_is_never_begun_and_one_begun_is_never_given_up() {
        // Nobody took it in time: it was not done, and may not be any more.
        let (reply, ticket) = Reply::<u8>::new();
        assert!(matches!(ticket.answer(Instant::now() + Duration::from_secs(5)).await, Came::NotDone));
        assert!(!reply.begin(), "given up: it must not be done");
        // Begun in time, and answered late: the answer still comes, to one who waits for it.
        let (reply, ticket) = Reply::<u8>::new();
        assert!(reply.begin() && reply.begin());
        let Came::Late(wait) = ticket.answer(Instant::now() + Duration::from_secs(5)).await else { panic!("not late") };
        reply.send(Ok(7));
        assert_eq!(wait.await.unwrap().unwrap(), 7);
        // The connection broke: before it was begun it is certain, after it is not.
        let (reply, ticket) = Reply::<u8>::new();
        drop(reply);
        assert!(matches!(ticket.answer(Instant::now() + Duration::from_secs(5)).await, Came::NotDone));
        let (reply, ticket) = Reply::<u8>::new();
        assert!(reply.begin());
        drop(reply);
        assert!(matches!(ticket.answer(Instant::now() + Duration::from_secs(5)).await, Came::Unknown));
    }
}
