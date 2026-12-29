//! The core's news as it happens, as every window follows it: over a WebSocket.
//!
//! A browser opens at most six HTTP connections to one address, for all its tabs together, and an event stream
//! (`/events/stream`) keeps one for as long as it is open: with six windows, nothing else got through. WebSockets are
//! counted apart, by the hundred.

use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{Query, State};
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use tokio_stream::{Stream, StreamExt};

use super::{App, LetIn, STOPPING};
use crate::events::{Event, EventLog, HERE};
use crate::now_ms;

/// How often a listener is told that the connection is alive. Well under a minute: a proxy in front closes a connection
/// that is silent for that long.
pub(super) const BEAT: Duration = Duration::from_secs(15);
/// A listener that answered none of this many beats is gone: its computer sleeps, or its network is away.
const BEATS_UNANSWERED: u32 = 3;
/// A listener has nothing to say but that it is there.
const MOST_SAID_BACK: usize = 4096;

/// Everything that happens from now on, or since `seen`, the number of the last event the listener was given; with
/// `events.here` at once and every `beat`. It ends when the server stops, with the event that says why (F44): left open,
/// it would keep the server from it.
pub(super) fn news(events: &Arc<EventLog>, seen: Option<i64>, beat: Duration) -> impl Stream<Item = Event> + Send + use<> {
    // From where the log is now, so that the listener knows its place in it before anything is stored.
    let start = seen.or_else(|| events.newest().ok());
    let told = Box::pin(events.follow(start));
    let mut beats = interval_at(Instant::now() + beat, beat);
    beats.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let upto = start.unwrap_or(0);
    tokio_stream::once(here(upto)).chain(futures_util::stream::unfold(Some((told, beats, upto)), async |on| {
        let (mut told, mut beats, mut upto) = on?;
        let event = tokio::select! {
            biased;
            _ = beats.tick() => here(upto),
            event = told.next() => event?,
        };
        if event.seq > 0 {
            upto = event.seq;
        }
        let goes_on = event.kind != STOPPING;
        Some((event, goes_on.then_some((told, beats, upto))))
    }))
}

fn here(upto: i64) -> Event {
    Event { at: now_ms(), kind: HERE.into(), data: json!({ "upto": upto }), ..Event::default() }
}

#[derive(Deserialize)]
pub(super) struct Since {
    after: Option<i64>,
}

/// The log, live, over a WebSocket: each message is one event, as JSON. What `/events/stream` says of what was missed is
/// true here too; a client that reconnects gives the number of the last event it was given as `after`. Nothing is read
/// from the client but its answers to pings, which a browser gives by itself.
#[utoipa::path(get, path = "/api/v1/events/socket", tag = "events", params(("after" = Option<i64>, Query, description = "The number of the last event it was given: what was stored since comes first")), responses((status = 101, description = "A WebSocket of events. `events.here` comes at once and every 15 seconds, and says in `data.upto` up to which number everything was sent.")))]
pub(super) async fn events_socket(State(app): State<App>, Extension(who): Extension<LetIn>, Query(since): Query<Since>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.max_message_size(MOST_SAID_BACK).max_frame_size(MOST_SAID_BACK).on_upgrade(move |socket| tell(socket, app.events.clone(), since.after, BEAT, who.gone(app)))
}

/// Tells one listener the news until it goes, it is let in no more (`gone`), or the server stops.
async fn tell(mut socket: WebSocket, events: Arc<EventLog>, seen: Option<i64>, beat: Duration, gone: impl Future<Output = ()>) {
    let gone_after = beat * BEATS_UNANSWERED;
    let mut news = Box::pin(news(&events, seen, beat));
    let mut heard = Instant::now();
    let mut gone = std::pin::pin!(gone);
    let goodbye = loop {
        let event = tokio::select! {
            // Its answers before the news: one that was slow to take what it was sent is not taken for one that is gone.
            biased;
            () = &mut gone => break CloseFrame { code: close_code::POLICY, reason: "This browser was signed out.".into() },
            said = socket.recv() => match said {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {
                    heard = Instant::now();
                    continue;
                }
            },
            event = news.next() => event,
        };
        let Some(event) = event else { break CloseFrame { code: close_code::AWAY, reason: "Demido is stopping.".into() } };
        let is_beat = event.kind == HERE;
        if is_beat && heard.elapsed() > gone_after {
            return;
        }
        let sent = async {
            if is_beat {
                socket.send(Message::Ping(Default::default())).await?;
            }
            socket.send(Message::Text(serde_json::to_string(&event).unwrap_or_default().into())).await
        };
        // One that takes nothing for that long is gone as well.
        if !matches!(timeout(gone_after, sent).await, Ok(Ok(()))) {
            return;
        }
    };
    // Until it says goodbye too: a connection dropped with something of its unread is cut, and it would not hear why.
    let _ = timeout(Duration::from_secs(1), async {
        if socket.send(Message::Close(Some(goodbye))).await.is_ok() {
            while let Some(Ok(_)) = socket.recv().await {}
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::events::MISSED;
    use axum::routing::get;
    use tokio::net::TcpStream;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::Message as Heard;

    type Window = WebSocketStream<TcpStream>;

    struct Served {
        events: Arc<EventLog>,
        at: std::net::SocketAddr,
        /// One for each listener the server is done with.
        done: tokio::sync::mpsc::UnboundedReceiver<()>,
        stop: Arc<tokio::sync::Notify>,
        server: tokio::task::JoinHandle<()>,
    }

    /// A real server with nothing but the socket, at the pace of a test.
    async fn serve(beat: Duration) -> Served {
        let events = Arc::new(EventLog::new(Arc::new(Db::memory().unwrap())));
        let (tell_done, done) = tokio::sync::mpsc::unbounded_channel();
        let log = events.clone();
        let router = axum::Router::new().route(
            "/",
            get(move |Query(since): Query<Since>, upgrade: WebSocketUpgrade| async move {
                upgrade.on_upgrade(async move |socket| {
                    tell(socket, log, since.after, beat, std::future::pending()).await;
                    let _ = tell_done.send(());
                })
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let stop = Arc::new(tokio::sync::Notify::new());
        let asked = stop.clone();
        let server = tokio::spawn(async move { axum::serve(listener, router).with_graceful_shutdown(async move { asked.notified().await }).await.unwrap() });
        Served { events, at, done, stop, server }
    }

    impl Served {
        async fn window(&self, after: Option<i64>) -> Window {
            let query = after.map(|n| format!("?after={n}")).unwrap_or_default();
            tokio_tungstenite::client_async(format!("ws://{}/{query}", self.at), TcpStream::connect(self.at).await.unwrap()).await.unwrap().0
        }
    }

    /// The next event, or the code the server closed with.
    async fn next(window: &mut Window) -> Result<Event, Option<u16>> {
        loop {
            let said = timeout(Duration::from_secs(10), StreamExt::next(window)).await.expect("something is said");
            match said {
                Some(Ok(Heard::Text(text))) => return Ok(serde_json::from_str(&text).unwrap()),
                Some(Ok(Heard::Close(why))) => return Err(why.map(|w| w.code.into())),
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return Err(None),
            }
        }
    }
    /// The next `n` events that are not beats.
    async fn heard(window: &mut Window, n: usize) -> Vec<Event> {
        let mut all = Vec::new();
        while all.len() < n {
            let e = next(window).await.expect("the socket is open");
            if e.kind != HERE {
                all.push(e);
            }
        }
        all
    }
    /// What it is told at once: that the connection is there, and up to which number it was given everything.
    async fn begun(window: &mut Window) -> i64 {
        let here = next(window).await.unwrap();
        assert_eq!((here.kind.as_str(), here.seq), (HERE, 0));
        here.data["upto"].as_i64().unwrap()
    }

    #[tokio::test]
    async fn news_comes_in_order_and_after_a_break_from_where_it_broke() {
        let s = serve(BEAT).await;
        s.events.append("test.before", None, json!({})).unwrap();
        let mut window = s.window(None).await;
        assert_eq!(begun(&mut window).await, 1, "what was there before it is not news, and its place in the log is told");
        s.events.append("test.kept", Some("a"), json!({ "n": 1 })).unwrap();
        s.events.tell("test.told", None, json!({ "n": 2 }));
        s.events.append("test.kept", Some("b"), json!({ "n": 3 })).unwrap();
        let got = heard(&mut window, 3).await;
        assert_eq!(got.iter().map(|e| (e.kind.as_str(), e.seq, e.data["n"].as_i64().unwrap())).collect::<Vec<_>>(), [("test.kept", 2, 1), ("test.told", 0, 2), ("test.kept", 3, 3)]);
        drop(window);
        for n in 4..7 {
            s.events.append("test.away", None, json!({ "n": n })).unwrap();
        }
        let mut back = s.window(Some(3)).await;
        assert_eq!(begun(&mut back).await, 3);
        assert_eq!(heard(&mut back, 3).await.iter().map(|e| e.seq).collect::<Vec<_>>(), [4, 5, 6]);
        // Away for more than is given again: told so, before the newest of them.
        for _ in 0..1000 {
            s.events.append("test.away", None, json!({})).unwrap();
        }
        let mut long_away = s.window(Some(3)).await;
        begun(&mut long_away).await;
        let got = heard(&mut long_away, 1001).await;
        assert_eq!((got[0].kind.as_str(), &got[0].data["missed"]), (MISSED, &json!(3)));
        assert_eq!((got[1].seq, got[1000].seq), (7, 1006));
    }

    #[tokio::test]
    async fn a_window_too_slow_to_take_it_all_is_told_so_and_is_not_put_out() {
        let s = serve(BEAT).await;
        let mut window = s.window(None).await;
        begun(&mut window).await;
        // More than the connection holds and than is kept for it, while it reads nothing.
        let long = "x".repeat(16 * 1024);
        for _ in 0..4000 {
            s.events.tell("test.words", None, json!({ "text": long }));
            tokio::task::yield_now().await;
        }
        let last = s.events.append("test.last", None, json!({})).unwrap();
        let (mut words, mut missed) = (0, 0);
        loop {
            let e = next(&mut window).await.expect("the socket is open");
            match e.kind.as_str() {
                "test.words" => words += 1,
                MISSED => missed += e.data["missed"].as_i64().unwrap(),
                "test.last" => {
                    assert_eq!(e.seq, last.seq);
                    break;
                }
                _ => {}
            }
        }
        assert!(missed > 0 && words < 4000, "{words} came, {missed} were said to be missed");
    }

    #[tokio::test]
    async fn twenty_windows_hear_one_change_once_each() {
        let s = serve(BEAT).await;
        let mut windows = Vec::new();
        for _ in 0..20 {
            let mut window = s.window(None).await;
            begun(&mut window).await;
            windows.push(window);
        }
        for n in 0..50 {
            s.events.append("test.change", None, json!({ "n": n })).unwrap();
        }
        for window in &mut windows {
            assert_eq!(heard(window, 50).await.iter().map(|e| e.data["n"].as_i64().unwrap()).collect::<Vec<_>>(), (0..50).collect::<Vec<_>>());
        }
    }

    #[tokio::test]
    async fn an_open_socket_is_told_why_the_server_stops_and_closed_and_does_not_keep_it() {
        let mut s = serve(BEAT).await;
        let (mut reads, asleep) = (s.window(None).await, s.window(None).await);
        begun(&mut reads).await;
        s.events.append("test.last", None, json!({})).unwrap();
        s.events.tell(STOPPING, None, json!({ "kind": "update" }));
        s.events.append("test.after", None, json!({})).unwrap();
        s.stop.notify_one();
        let last = heard(&mut reads, 2).await;
        assert_eq!((last[0].kind.as_str(), last[1].kind.as_str(), &last[1].data["kind"]), ("test.last", STOPPING, &json!("update")));
        assert_eq!(next(&mut reads).await.unwrap_err(), Some(1001), "nothing more, and why");
        timeout(Duration::from_secs(3), &mut s.server).await.expect("the server stopped").unwrap();
        for _ in 0..2 {
            timeout(Duration::from_secs(3), s.done.recv()).await.expect("both were let go");
        }
        drop(asleep);
    }

    #[tokio::test]
    async fn a_window_that_answers_is_kept_and_one_that_does_not_is_let_go() {
        let beat = Duration::from_millis(200);
        let mut s = serve(beat).await;
        // A window that reads answers each ping by itself, as a browser does.
        let mut awake = s.window(None).await;
        for _ in 0..12 {
            assert_eq!(next(&mut awake).await.unwrap().kind, HERE);
        }
        assert!(s.done.try_recv().is_err(), "it is still followed");
        // Its computer sleeps: nothing is closed, and nothing is answered.
        let _asleep = s.window(None).await;
        let reading = tokio::spawn(async move { while next(&mut awake).await.is_ok() {} });
        timeout(beat * 10, s.done.recv()).await.expect("it was let go");
        assert!(!reading.is_finished(), "and only it");
        reading.abort();
    }
}
