//! What goes wrong between Demido and the services, played one by one at their stand-ins: a connection that drops, one
//! that drops while a message goes, an answer that comes after everyone gave up, a refusal, a burst of news, messages
//! missed while away. These messages reach real people: none may go twice, late, or to another chat.

use std::collections::{HashMap, VecDeque};

use tokio::sync::broadcast;

use super::*;
use crate::events::Event;
use telegram::Fate;

const CHARLES: &str = "15550002@s.whatsapp.net";
const MARY: &str = "15550003@s.whatsapp.net";
/// A channel at Telegram's stand-in: its messages have ids of their own.
const CHANNEL: &str = "-1000000000077";
const OTHER: &str = "-1000000000078";

struct There {
    linked: Arc<Linked>,
    _home: crate::testing::TempDir,
}

fn there(name: &str, set: impl FnOnce(&mut Linked)) -> There {
    let mut w = world(name);
    w.linked.pace_scale = 0.01;
    set(&mut w.linked);
    There { linked: Arc::new(w.linked), _home: w._home }
}

impl There {
    /// Links Telegram's stand-in, and does not wait for its connection.
    async fn telegram(&self) -> String {
        let new = NewLink { service: "telegram".into(), understood: true, api_id: Some(1), api_hash: Some("h".into()), phone: Some("+15550001".into()), ..NewLink::default() };
        let id = self.linked.link(new).await.unwrap().id;
        self.linked.answer(&id, Answer { code: Some("12345".into()), password: None }).await.unwrap();
        id
    }

    async fn whatsapp(&self) -> String {
        let id = self.linked.link(NewLink { service: "whatsapp".into(), understood: true, ..NewLink::default() }).await.unwrap().id;
        until(|| self.linked.chats(&id).ok().filter(|c| c.len() == 2 && self.linked.connected(&id))).await;
        id
    }

    async fn discord(&self) -> String {
        self.linked.link(NewLink { service: "discord".into(), understood: true, token: Some("person-token".into()), ..NewLink::default() }).await.unwrap().id
    }

    fn standing(&self, id: &str) -> Standing {
        self.linked.get(id).unwrap().connection.unwrap_or_default()
    }

    async fn stands(&self, id: &str, state: State) -> Standing {
        for _ in 0..2400 {
            let now = self.standing(id);
            if now.state == state {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("it did not come to stand at {state:?}: {:?}", self.standing(id));
    }

    fn texts(&self, id: &str, chat: &str) -> Vec<String> {
        self.linked.kept(id, chat, None).unwrap().into_iter().map(|l| l.text).collect()
    }

    fn chat(&self, id: &str, chat: &str) -> Option<Chat> {
        self.linked.chats(id).unwrap().into_iter().find(|c| c.id == chat)
    }
}

/// Telegram's stand-in, with the code the tests give.
fn telegram_stand_in(more: telegram::StandIn) -> (Arc<telegram::StandIn>, telegram::Way) {
    let s = Arc::new(telegram::StandIn { code: "12345".into(), ..more });
    (s.clone(), telegram::Way::StandIn(s))
}

fn words(text: &str, key: &str) -> more::Outgoing {
    more::Outgoing { text: text.into(), key: Some(key.into()), ..more::Outgoing::default() }
}

/// The next event of a kind that says so.
async fn told(events: &mut broadcast::Receiver<Event>, kind: &str, is: impl Fn(&Value) -> bool) -> Value {
    let next = async {
        loop {
            match events.recv().await {
                Ok(e) if e.kind == kind && is(&e.data) => return e.data,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("{e}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(600), next).await.unwrap_or_else(|_| panic!("no {kind} was told"))
}

/// Channel messages, one a second.
fn posts(chat: &str, ids: std::ops::RangeInclusive<i64>) -> Vec<Line> {
    ids.map(|i| Line { chat: chat.into(), id: i.to_string(), from_id: "300".into(), from_name: "Grace".into(), text: format!("Post {i}"), at: 1_000_000 + i * 1000, ..Line::default() }).collect()
}

fn ids(lines: &[Line]) -> Vec<i64> {
    lines.iter().filter_map(|l| l.id.parse().ok()).collect()
}

/* ───────── the connection ───────── */

#[tokio::test(start_paused = true)]
async fn a_connection_that_drops_is_made_again_by_itself_says_how_it_stands_and_keeps_the_chats() {
    let (s, way) = telegram_stand_in(telegram::StandIn { down: 2.into(), ..telegram::StandIn::default() });
    let t = there("demido-faults-drop", |l| l.telegram = way);
    let id = t.telegram().await;
    let waiting = t.stands(&id, State::Waiting).await;
    assert_eq!(waiting.tries, 1);
    assert!(waiting.why.as_deref().is_some_and(|w| w.contains("could not be reached")) && waiting.again_at.is_some(), "{waiting:?}");
    // Written while it is not connected: it goes once it is, by itself, and once.
    let sent = t.linked.send(&id, "100", "On my way.").await.unwrap();
    assert_eq!((sent.text.as_str(), s.sent.lock().unwrap().len()), ("On my way.", 1));
    let up = t.standing(&id);
    assert_eq!((up.state, up.why, up.again_at), (State::Connected, None, None));
    assert_eq!(s.tried.load(std::sync::atomic::Ordering::SeqCst), 3);

    // It drops, and the person does not wait for the next try.
    let mut events = t.linked.events.listen();
    s.breaks.notify_one();
    let said = told(&mut events, "linked.connection", |d| d["state"] == "waiting").await;
    assert!(said["again_at"].is_i64() && said["why"].is_string(), "{said}");
    assert_eq!(t.linked.connect(&id).unwrap().state, "linked");
    t.stands(&id, State::Connected).await;
    assert_eq!(t.texts(&id, "100"), ["The engine is ready.", "On my way."], "what was kept stays, once");
    assert_eq!(t.chat(&id, "100").unwrap().unread, 1, "and is not counted again");
}

#[tokio::test(start_paused = true)]
async fn a_service_that_refuses_is_not_asked_again_until_the_person_says_so() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let w = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-refused", |l| (l.telegram, l.whatsapp) = (way, whatsapp::Way::StandIn(w.clone())));
    let tried = |n: &std::sync::atomic::AtomicUsize| n.load(std::sync::atomic::Ordering::SeqCst);
    // Telegram: signed out from the phone.
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    s.ended.store(true, std::sync::atomic::Ordering::SeqCst);
    s.breaks.notify_one();
    let refused = t.stands(&id, State::Refused).await;
    assert!(refused.why.is_some_and(|w| w.contains("ended this sign-in")) && refused.again_at.is_none());
    tokio::time::sleep(Duration::from_secs(3600)).await;
    assert_eq!((tried(&s.tried), t.linked.get(&id).unwrap().state.as_str()), (1, "gone"), "not tried again by itself");
    let no = t.linked.send(&id, "100", "Hello?").await.unwrap_err();
    assert!(matches!(no, Error::Net(_)), "certainly not sent: {no:?}");
    // The person tries again, and it is taken in.
    s.ended.store(false, std::sync::atomic::Ordering::SeqCst);
    t.linked.connect(&id).unwrap();
    t.stands(&id, State::Connected).await;
    assert_eq!(t.linked.get(&id).unwrap().state, "linked");

    // WhatsApp: banned for a while. The link holds, and only the person tries again.
    let id = t.whatsapp().await;
    w.says.lock().unwrap().push(json!({ "event": "refused", "why": "WhatsApp banned this account until tomorrow." }));
    w.news.notify_one();
    let refused = t.stands(&id, State::Refused).await;
    assert_eq!(refused.why.as_deref(), Some("WhatsApp banned this account until tomorrow."));
    tokio::time::sleep(Duration::from_secs(3600)).await;
    assert_eq!((tried(&w.tried), t.linked.get(&id).unwrap().state.as_str()), (1, "linked"));
    t.linked.connect(&id).unwrap();
    t.stands(&id, State::Connected).await;
    assert_eq!(tried(&w.tried), 2);
}

/* ───────── sending once ───────── */

#[tokio::test(start_paused = true)]
async fn a_message_given_up_is_never_sent_later() {
    let (s, way) = telegram_stand_in(telegram::StandIn { down: 1000.into(), ..telegram::StandIn::default() });
    let t = there("demido-faults-given-up", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Waiting).await;
    let no = t.linked.send_full(&id, "100", words("I am outside.", "k1")).await.unwrap_err();
    assert!(matches!(&no, Error::Net(why) if why.contains("not connected")), "certainly not sent, and said so: {no:?}");
    // The connection comes back: what was given up does not go.
    s.down.store(0, std::sync::atomic::Ordering::SeqCst);
    t.linked.connect(&id).unwrap();
    t.stands(&id, State::Connected).await;
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert!(s.sent.lock().unwrap().is_empty() && !t.texts(&id, "100").contains(&"I am outside.".to_string()));
    // Tried again by the person, also with other words: it was not sent, so it may still be changed.
    t.linked.send_full(&id, "100", words("I was outside.", "k1")).await.unwrap();
    assert_eq!(*s.sent.lock().unwrap(), [("100".to_string(), "I was outside.".to_string())]);
}

#[tokio::test(start_paused = true)]
async fn a_message_that_may_have_arrived_is_said_so_and_a_second_try_does_not_send_it_twice() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let w = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-unknown", |l| (l.telegram, l.whatsapp) = (way, whatsapp::Way::StandIn(w.clone())));
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;

    // It arrives, and the connection breaks before Telegram can say so.
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    let e = t.linked.send_full(&id, "100", words("Four o'clock.", "k1")).await.unwrap_err();
    assert!(matches!(e, Error::Unsure(_)), "{e:?}");
    // Other words under its key are another message, and its key is no other chat's.
    assert!(matches!(t.linked.send_full(&id, "100", words("Five o'clock.", "k1")).await.unwrap_err(), Error::Invalid(_)));
    assert!(matches!(t.linked.send_full(&id, "-200", words("Four o'clock.", "k1")).await.unwrap_err(), Error::Invalid(_)));
    let sent = t.linked.send_full(&id, "100", words("Four o'clock.", "k1")).await.unwrap();
    let again = t.linked.send_full(&id, "100", words("Four o'clock.", "k1")).await.unwrap();
    assert_eq!((again.id.as_str(), s.sent.lock().unwrap().len()), (sent.id.as_str(), 1), "one message, however often it is tried");
    assert_eq!(t.texts(&id, "100").iter().filter(|w| *w == "Four o'clock.").count(), 1);

    // Without a key: the same words again are the second try, and once that is settled they are a new message.
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    assert!(matches!(t.linked.send(&id, "100", "ok").await.unwrap_err(), Error::Unsure(_)));
    t.linked.send(&id, "100", "ok").await.unwrap();
    assert_eq!(s.sent.lock().unwrap().len(), 2);
    t.linked.send(&id, "100", "ok").await.unwrap();
    assert_eq!(s.sent.lock().unwrap().len(), 3, "\"ok\" may be said twice");

    // A no is a no: certain, and not mistaken for the other.
    s.fates.lock().unwrap().push_back(Fate::No("CHAT_WRITE_FORBIDDEN"));
    let no = t.linked.send_full(&id, "100", words("May I?", "k2")).await.unwrap_err();
    assert!(matches!(&no, Error::Net(why) if why == "You may not write in this chat."), "{no:?}");

    // WhatsApp's helper stops while a message goes; then Charles's phone says it arrived.
    let id = t.whatsapp().await;
    let mut events = t.linked.events.listen();
    w.fates.lock().unwrap().push_back(Fate::Breaks);
    assert!(matches!(t.linked.send_full(&id, CHARLES, words("Bring bread.", "k3")).await.unwrap_err(), Error::Unsure(_)));
    assert_eq!(told(&mut events, "linked.not_known", |_| true).await["key"], "k3");
    assert!(!t.texts(&id, CHARLES).contains(&"Bring bread.".to_string()), "not shown as sent while nobody knows");
    t.stands(&id, State::Connected).await;
    let sid = w.sent_ids.lock().unwrap()[0].clone();
    w.says.lock().unwrap().push(json!({ "event": "receipt", "chat": CHARLES, "ids": [sid], "state": "delivered" }));
    w.news.notify_one();
    let settled = told(&mut events, "linked.message", |d| d["key"] == "k3").await;
    assert_eq!((settled["chat"].as_str(), settled["id"].as_str(), settled["mine"].as_bool()), (Some(CHARLES), Some(sid.as_str()), Some(true)));
    let line = until(|| t.linked.one(&id, CHARLES, &sid).ok().filter(|l| l.state.as_deref() == Some("delivered"))).await;
    assert_eq!((line.text.as_str(), line.mine), ("Bring bread.", true));
    assert_eq!(t.linked.send_full(&id, CHARLES, words("Bring bread.", "k3")).await.unwrap().id, sid);
    assert_eq!(w.sent.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_comes_after_demido_gave_up_is_kept_as_the_message_it_is() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-late", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    let mut events = t.linked.events.listen();
    s.fates.lock().unwrap().push_back(Fate::Late(Duration::from_secs(200)));
    let e = t.linked.send_full(&id, "100", words("Slowly.", "k1")).await.unwrap_err();
    assert!(matches!(e, Error::Unsure(_)), "{e:?}");
    let late = told(&mut events, "linked.message", |d| d["key"] == "k1").await;
    assert_eq!(late["chat"], "100");
    let line = t.linked.one(&id, "100", late["id"].as_str().unwrap()).unwrap();
    assert_eq!((line.text.as_str(), line.mine), ("Slowly.", true));
    // The person presses "Try again" all the same: it is the message that arrived.
    assert_eq!(t.linked.send_full(&id, "100", words("Slowly.", "k1")).await.unwrap().id, line.id);
    assert_eq!(s.sent.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn words_written_quickly_arrive_in_their_order() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-order", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    s.fates.lock().unwrap().push_back(Fate::Late(Duration::from_secs(5)));
    let (a, b, c) = tokio::join!(t.linked.send(&id, "100", "First."), t.linked.send(&id, "100", "Second."), t.linked.send(&id, "-200", "Elsewhere."));
    for went in [a, b, c] {
        went.unwrap();
    }
    let sent: Vec<String> = s.sent.lock().unwrap().iter().filter(|(chat, _)| chat == "100").map(|(_, text)| text.clone()).collect();
    assert_eq!(sent, ["First.", "Second."]);
}

#[tokio::test(start_paused = true)]
async fn a_secret_messages_number_is_given_back_only_when_it_certainly_did_not_go() {
    use base64::Engine;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let unb64 = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).unwrap();
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-secret", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.chat(&id, "100")).await;
    let asked = |what: &str| s.asked.lock().unwrap().iter().filter(|v| v["do"] == what).cloned().collect::<Vec<_>>();
    let chat = t.linked.secret_start(&id, "100").await.unwrap();
    let group = secret::stand_in_group();
    let g_a = unb64(asked("secret_request")[0]["g_a"].as_str().unwrap());
    let (b, g_b) = group.half(&[]);
    let key = group.key(&b, &g_a).unwrap();
    t.linked.secret_queued(&id, json!({ "chat": { "kind": "ready", "id": 900, "access_hash": "77", "admin": "42", "participant": "100", "g_a_or_b": b64(&g_b), "fingerprint": key.id.to_string() } }));
    until(|| asked("secret_send").last().cloned()).await;
    let number = || secret::Layered::from_bytes(&secret::decrypt(&[&key], false, &unb64(asked("secret_send").last().unwrap()["data"].as_str().unwrap())).unwrap().1).unwrap().out_seq;
    let first = number();
    // Telegram says no: the next message has the number this one had, and Charles misses none.
    s.fates.lock().unwrap().push_back(Fate::No("FLOOD_WAIT"));
    assert!(matches!(t.linked.send_full(&id, &chat, words("One.", "k1")).await.unwrap_err(), Error::Net(_)));
    let refused = number();
    t.linked.send_full(&id, &chat, words("Two.", "k2")).await.unwrap();
    assert_eq!((refused, number()), (first + 2, first + 2));
    // Nobody knows: its number stays its own, and the second try is the very same message.
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    assert!(matches!(t.linked.send_full(&id, &chat, words("Three.", "k3")).await.unwrap_err(), Error::Unsure(_)));
    let lost = asked("secret_send").last().unwrap().clone();
    t.linked.send_full(&id, &chat, words("Three.", "k3")).await.unwrap();
    let again = asked("secret_send").last().unwrap().clone();
    assert_eq!((&again["random_id"], &again["data"]), (&lost["random_id"], &lost["data"]));
    t.linked.send_full(&id, &chat, words("Four.", "k4")).await.unwrap();
    assert_eq!(number(), first + 6);
}

/* ───────── at their time ───────── */

#[tokio::test(start_paused = true)]
async fn a_scheduled_message_goes_once_at_its_time_and_one_that_is_late_asks_the_person() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-scheduled", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let id = t.whatsapp().await;
    let hour = 60 * 60 * 1000;
    // Scheduled, then its time moved: this long ago.
    let due = async |text: &str, ago: i64| {
        let one = t.linked.schedule(&id, CHARLES, now_ms() + hour, more::Outgoing { text: text.into(), ..more::Outgoing::default() }).await.unwrap();
        t.linked.db.with(|c| c.execute("UPDATE linked_scheduled SET at = ?2 WHERE id = ?1", rusqlite::params![one.id, now_ms() - ago])).unwrap();
        one.id
    };
    let state = |sid: &str| t.linked.db.with(|c| c.query_row("SELECT state FROM linked_scheduled WHERE id = ?1", [sid], |r| r.get::<_, String>(0))).unwrap();
    let sent = || s.sent.lock().unwrap().iter().map(|(_, text)| text.clone()).collect::<Vec<_>>();

    // Its time, looked at twice at once, and "Send now" pressed in the same moment: one message.
    let one = due("Happy birthday!", 1000).await;
    let (a, b, _) = tokio::join!(t.linked.look_at_schedules(), t.linked.look_at_schedules(), t.linked.unschedule(&id, CHARLES, &one, true));
    a.and(b).unwrap();
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((sent(), state(&one).as_str()), (vec!["Happy birthday!".to_string()], "sent"));
    assert!(t.linked.unschedule(&id, CHARLES, &one, false).await.is_err(), "it cannot be taken back any more");

    // The computer was off at its time: it is not sent hours late; the person says what becomes of it.
    let late = due("Good morning.", 2 * hour).await;
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((sent().len(), state(&late).as_str()), (1, "late"));
    t.linked.unschedule(&id, CHARLES, &late, true).await.unwrap();
    assert_eq!((sent().len(), state(&late).as_str()), (2, "sent"));

    // WhatsApp says no: said so, and not tried every 20 seconds.
    s.fates.lock().unwrap().extend([Fate::No("not a contact"), Fate::No("not a contact")]);
    let refused = due("Hello.", 1000).await;
    t.linked.look_at_schedules().await.unwrap();
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((state(&refused).as_str(), s.fates.lock().unwrap().len()), ("failed", 1));
    s.fates.lock().unwrap().clear();

    // Not connected at its time: it waits, and goes when it is, if that is not too late.
    s.says.lock().unwrap().push(json!({ "event": "disconnected", "why": "No network." }));
    s.news.notify_one();
    t.stands(&id, State::Waiting).await;
    let waits = due("Soon.", 1000).await;
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((sent().len(), state(&waits).as_str()), (2, "waiting"));
    s.says.lock().unwrap().push(json!({ "event": "connected" }));
    s.news.notify_one();
    t.stands(&id, State::Connected).await;
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((sent().len(), state(&waits).as_str()), (3, "sent"));

    // The helper stops while it goes: nobody knows, so it is not sent again by itself, and by hand it arrives once.
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    let unknown = due("Once.", 1000).await;
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((sent().len(), state(&unknown).as_str()), (4, "unknown"));
    t.stands(&id, State::Connected).await;
    t.linked.look_at_schedules().await.unwrap();
    t.linked.unschedule(&id, CHARLES, &unknown, true).await.unwrap();
    assert_eq!((sent().len(), state(&unknown).as_str()), (4, "sent"));

    // Demido stopped in the middle of one: when it starts, that one is not sent on its own.
    let halfway = due("Halfway.", 1000).await;
    t.linked.db.with(|c| c.execute("UPDATE linked_scheduled SET state = 'sending' WHERE id = ?1", [&halfway])).unwrap();
    t.linked.schedules_left_halfway();
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!((sent().len(), state(&halfway).as_str()), (4, "unknown"));
}

/* ───────── what was said ───────── */

#[tokio::test(start_paused = true)]
async fn a_burst_of_messages_is_kept_whole_and_in_order() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-burst", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let id = t.whatsapp().await;
    let before = t.chat(&id, MARY).unwrap().unread;
    let line = |i: i64| json!({ "event": "message", "chat": MARY, "chat_name": "", "kind": "direct", "id": format!("B{i:05}"), "from_id": MARY, "from_name": "Mary", "mine": false, "text": format!("Line {i}"), "at": 10_000 + i });
    // A receipt and a reaction in the middle of them, and orders from the window meanwhile.
    s.says.lock().unwrap().extend((0..3000).map(line));
    s.says.lock().unwrap().push(json!({ "event": "reaction", "chat": MARY, "id": "B02999", "from_id": MARY, "from_name": "Mary", "mine": false, "emoji": "👍" }));
    s.news.notify_one();
    let sent = t.linked.send(&id, MARY, "One at a time!").await.unwrap();
    until(|| t.linked.one(&id, MARY, "B02999").ok().filter(|l| l.reactions.len() == 1)).await;
    let all: Vec<String> = t.linked.db.with(|c| c.prepare("SELECT text FROM linked_messages WHERE chat = ?1 AND id LIKE 'B0%' ORDER BY rowid")?.query_map([MARY], |r| r.get(0))?.collect()).unwrap();
    assert_eq!(all, (0..3000).map(|i| format!("Line {i}")).collect::<Vec<_>>());
    assert_eq!(t.chat(&id, MARY).unwrap().unread, before + 3000);
    assert!(t.linked.one(&id, MARY, &sent.id).is_ok());
}

#[tokio::test(start_paused = true)]
async fn what_is_said_of_a_message_before_it_comes_is_done_when_it_comes() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-early", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let id = t.whatsapp().await;
    let hear = |heard: Heard| t.linked.heard(&id, heard).unwrap();
    let (chat, them) = (CHARLES.to_string(), CHARLES.to_string());
    let say = |id: &str, mine: bool, media: Option<Value>| {
        let line = Line {
            chat: chat.clone(),
            id: id.into(),
            from_id: if mine { "15550001@s.whatsapp.net".into() } else { them.clone() },
            mine,
            text: "First words".into(),
            at: 5_000,
            media,
            state: mine.then(|| "sent".into()),
            ..Line::default()
        };
        hear(Heard::Said { chat: NewChat { id: chat.clone(), ..NewChat::default() }, line: Box::new(line), count: true });
    };
    let one = |msg: &str| t.linked.one(&id, CHARLES, msg).unwrap();

    hear(Heard::Edit { chat: chat.clone(), id: "e".into(), text: "Better words".into(), extra: None });
    hear(Heard::Reaction { chat: chat.clone(), id: "e".into(), from_id: them.clone(), from_name: "Charles".into(), mine: false, emoji: "👍".into() });
    say("e", false, None);
    let e = one("e");
    assert_eq!((e.text.as_str(), e.edited, e.reactions.len()), ("Better words", true, 1));

    hear(Heard::Deleted { chat: chat.clone(), id: "d".into() });
    say("d", false, None);
    assert!(one("d").deleted && one("d").text.is_empty(), "one taken back before it came is not shown");

    // The phone's receipt is here before the answer to the sending; and one that is older changes nothing.
    hear(Heard::Receipt { chat: chat.clone(), ids: vec!["r".into()], state: "read".into(), who: None, at: None });
    say("r", true, None);
    assert_eq!(one("r").state.as_deref(), Some("read"));
    hear(Heard::Receipt { chat: chat.clone(), ids: vec!["r".into()], state: "delivered".into(), who: None, at: None });
    assert_eq!(one("r").state.as_deref(), Some("read"), "it never goes back");

    hear(Heard::PollVote { chat: chat.clone(), poll: "p".into(), vote: json!({ "voter": them, "mine": false, "payload": "AA==", "iv": "AA==", "at": 5_100 }) });
    say("p", false, Some(json!({ "kind": "poll", "question": "Tea?", "answers": [{ "text": "Tea" }, { "text": "Coffee" }] })));
    assert!(one("p").media.unwrap()["votes"][CHARLES].is_object(), "a vote before its poll is counted");
}

#[tokio::test(start_paused = true)]
async fn what_is_deleted_cleared_or_read_elsewhere_is_so_in_its_own_chat_and_no_further() {
    let (_, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-whose", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.chat(&id, "100")).await;
    let hear = |heard: Heard| t.linked.heard(&id, heard).unwrap();
    let say = |chat: &str, msg: &str, at: i64| {
        let line = Line { chat: chat.into(), id: msg.into(), from_id: "300".into(), from_name: "Grace".into(), text: format!("{chat} {msg}"), at, ..Line::default() };
        hear(Heard::Said { chat: NewChat { id: chat.into(), kind: "group".into(), ..NewChat::default() }, line: Box::new(line), count: true });
    };
    // Telegram says which messages went, and not from which chat, unless it is a channel: a channel's ids are its own. A
    // small group's id may begin as a channel's does.
    for chat in ["300", "-1001234", CHANNEL] {
        say(chat, "50", 5_000);
    }
    say("-1001234", "51", 5_100);
    hear(Heard::DeletedAnywhere { ids: vec!["50".into(), "51".into()] });
    let deleted = |chat: &str, msg: &str| t.linked.one(&id, chat, msg).unwrap().deleted;
    assert!(deleted("300", "50") && deleted("-1001234", "50") && deleted("-1001234", "51"));
    assert!(!deleted(CHANNEL, "50"), "another message, which only has the same number");

    // Cleared on the phone up to a moment: what came after stays, and so do starred ones where the service keeps them.
    for (msg, at) in [("61", 6_100), ("62", 6_200), ("63", 6_300)] {
        say("400", msg, at);
    }
    hear(Heard::Starred { chat: "400".into(), id: "61".into(), starred: true });
    hear(Heard::Cleared { chat: "400".into(), delete: false, upto: Some(6_200), keep_starred: true });
    assert_eq!(t.texts(&id, "400"), ["400 61", "400 63"]);
    assert_eq!(t.chat(&id, "400").unwrap().unread, 1, "what came after was not read");
    hear(Heard::Cleared { chat: "400".into(), delete: true, upto: Some(6_200), keep_starred: false });
    assert_eq!(t.texts(&id, "400"), ["400 63"], "an old deletion does not take a chat that goes on");

    // Read on the phone up to one message: those after it are still unread. (99 is before 100.)
    for (msg, at) in [("99", 7_000), ("100", 7_100), ("101", 7_200)] {
        say("500", msg, at);
    }
    hear(Heard::ReadElsewhere { chat: "500".into(), upto: ReadTo::Message("99".into()) });
    assert_eq!(t.chat(&id, "500").unwrap().unread, 2);
    hear(Heard::ReadElsewhere { chat: "500".into(), upto: ReadTo::Time(7_100) });
    assert_eq!(t.chat(&id, "500").unwrap().unread, 1);
    hear(Heard::ReadElsewhere { chat: "500".into(), upto: ReadTo::These(vec!["101".into()]) });
    assert_eq!(t.chat(&id, "500").unwrap().unread, 0);
}

#[tokio::test(start_paused = true)]
async fn two_chats_messages_with_one_number_have_each_their_own_file() {
    let photo = |chat: &str| vec![Line { media: Some(json!({ "kind": "image", "mime": "image/jpeg" })), ..posts(chat, 9..=9).remove(0) }];
    let history = Mutex::new(HashMap::from([(CHANNEL.to_string(), photo(CHANNEL)), (OTHER.to_string(), photo(OTHER))]));
    let (_, way) = telegram_stand_in(telegram::StandIn { history, ..telegram::StandIn::default() });
    let t = there("demido-faults-files", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "9").ok().and(t.linked.one(&id, OTHER, "9").ok())).await;
    // Each asked for twice, the one after the other's.
    for chat in [CHANNEL, OTHER, CHANNEL, OTHER] {
        let (path, _, _) = t.linked.file(&id, chat, "9").await.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), chat, "the stand-in's file says whose it is");
    }
}

#[tokio::test(start_paused = true)]
async fn nobody_puts_something_into_another_ones_message_or_back_into_a_deleted_one() {
    let (_, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-one-id", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.chat(&id, "100")).await;
    let hear = |heard: Heard| t.linked.heard(&id, heard).unwrap();
    let say = |from: &str, mine: bool, name: &str| {
        let line = Line {
            chat: "300".into(),
            id: "ABC".into(),
            from_id: from.into(),
            mine,
            text: "Look".into(),
            at: 5_000,
            media: Some(json!({ "kind": "image", "name": name })),
            extra: Some(json!({ "link": { "url": name } })),
            raw: Some(name.into()),
            ..Line::default()
        };
        hear(Heard::Said { chat: NewChat { id: "300".into(), kind: "group".into(), ..NewChat::default() }, line: Box::new(line), count: true });
    };
    let name = |l: &Line| l.media.as_ref().and_then(|m| m["name"].as_str()).unwrap_or_default().to_string();
    // On WhatsApp whoever writes gives the message its id: somebody may take one of the person's own.
    say("200", true, "the pond");
    say("300", false, "something else");
    let kept = t.linked.one(&id, "300", "ABC").unwrap();
    assert_eq!((name(&kept).as_str(), kept.extra.as_ref().unwrap()["link"]["url"].as_str(), kept.mine), ("the pond", Some("the pond"), true));
    // The same message again, with what its service says now, is taken.
    say("200", true, "the pond, sharper");
    assert_eq!(name(&t.linked.one(&id, "300", "ABC").unwrap()), "the pond, sharper");

    // A preview that comes after the message was deleted for everyone puts nothing back.
    hear(Heard::Deleted { chat: "300".into(), id: "ABC".into() });
    hear(Heard::Changed { chat: "300".into(), id: "ABC".into(), media: None, extra: Some(json!({ "link": { "url": "https://example.org", "title": "What it was about" } })) });
    let kept = t.linked.one(&id, "300", "ABC").unwrap();
    assert!(kept.deleted && kept.extra.as_ref().is_none_or(|e| e["link"].is_null()), "{:?}", kept.extra);
}

/* ───────── what was missed ───────── */

#[tokio::test(start_paused = true)]
async fn a_chat_is_scrolled_back_to_its_beginning_and_then_again_from_what_is_kept() {
    let (s, way) = telegram_stand_in(telegram::StandIn { history: Mutex::new(HashMap::from([(CHANNEL.to_string(), posts(CHANNEL, 1..=1000))])), ..telegram::StandIn::default() });
    let t = there("demido-faults-scroll", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "1000").ok()).await;
    let pages = || s.asked.lock().unwrap().iter().filter(|a| a["do"] == "older" || a["do"] == "history").count();
    let mut first = 0;
    for turn in 0..2 {
        let mut seen = ids(&t.linked.lines(&id, CHANNEL, turn == 0).await.unwrap());
        for _ in 0..40 {
            let before = t.linked.one(&id, CHANNEL, &seen[0].to_string()).unwrap().at;
            let older = t.linked.older(&id, CHANNEL, before).await.unwrap();
            if older.is_empty() {
                break;
            }
            seen.splice(0..0, ids(&older));
        }
        assert_eq!(seen, (1..=1000).collect::<Vec<_>>(), "each once, in its order, to the first");
        if turn == 0 {
            first = pages();
        }
    }
    assert!(first <= 22 && pages() <= first + 1, "asked for once: {first}, then {}", pages());
}

#[tokio::test(start_paused = true)]
async fn what_was_missed_while_away_is_marked_and_then_fetched() {
    let (s, way) = telegram_stand_in(telegram::StandIn { history: Mutex::new(HashMap::from([(CHANNEL.to_string(), posts(CHANNEL, 1..=100))])), ..telegram::StandIn::default() });
    let t = there("demido-faults-missed", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "100").ok()).await;
    assert_eq!(ids(&t.linked.lines(&id, CHANNEL, true).await.unwrap()), (51..=100).collect::<Vec<_>>());

    // Away: 130 more come, one kept here is changed, and one is deleted.
    s.breaks.notify_one();
    t.stands(&id, State::Waiting).await;
    {
        let mut history = s.history.lock().unwrap();
        let all = history.get_mut(CHANNEL).unwrap();
        all.extend(posts(CHANNEL, 101..=230));
        all.retain(|l| l.id != "98");
        let changed = all.iter_mut().find(|l| l.id == "99").unwrap();
        (changed.text, changed.edited) = ("Post 99, better".into(), true);
    }
    t.linked.connect(&id).unwrap();
    until(|| t.linked.one(&id, CHANNEL, "230").ok()).await;
    // What is kept says that something is missing after the hundredth.
    let kept = t.linked.lines(&id, CHANNEL, false).await.unwrap();
    assert_eq!(kept.iter().filter(|l| l.gap).map(|l| l.id.as_str()).collect::<Vec<_>>(), ["100"]);
    // Read: the newest at once, and the rest behind.
    let now = t.linked.lines(&id, CHANNEL, true).await.unwrap();
    assert_eq!(ids(&now), (181..=230).collect::<Vec<_>>(), "no hole in what is shown");
    let whole = until(|| t.linked.kept(&id, CHANNEL, None).ok().filter(|l| l.len() == 180)).await;
    assert_eq!(ids(&whole), (51..=230).collect::<Vec<_>>());
    let gaps = || t.linked.db.with(|c| c.query_row("SELECT COUNT(*) FROM linked_gaps WHERE chat = ?1", [CHANNEL], |r| r.get::<_, i64>(0))).unwrap();
    until(|| (gaps() == 0).then_some(())).await;
    let line = |msg: &str| t.linked.one(&id, CHANNEL, msg).unwrap();
    assert!(line("99").edited && line("99").text == "Post 99, better", "changed while Demido was away");
    assert!(line("98").deleted, "deleted while Demido was away");

    // The service cannot be asked: what is kept is given, and the hole said.
    s.breaks.notify_one();
    t.stands(&id, State::Waiting).await;
    s.history.lock().unwrap().get_mut(CHANNEL).unwrap().extend(posts(CHANNEL, 231..=400));
    t.linked.connect(&id).unwrap();
    until(|| t.linked.one(&id, CHANNEL, "400").ok()).await;
    s.down.store(1000, std::sync::atomic::Ordering::SeqCst);
    s.breaks.notify_one();
    t.stands(&id, State::Waiting).await;
    let older = t.linked.older(&id, CHANNEL, line("400").at).await.unwrap();
    assert_eq!((older.last().map(|l| (l.id.as_str(), l.gap))), Some(("230", true)));
}

/* ───────── Discord ───────── */

/// Discord with faults: a chat's messages, for which a nonce is one message, and a Gateway that says what the test says.
#[derive(Default)]
struct Rough {
    /// The chat's messages, the oldest first.
    all: Vec<Value>,
    nonces: HashMap<String, Value>,
    /// How many of the next answers to a sending are lost: the message arrives all the same.
    lose: usize,
    /// How many of the next messages sent do not arrive, and nobody can tell.
    refuse: usize,
    /// For how long (seconds) each of the next messages sent is too fast.
    too_fast: VecDeque<f64>,
    posts: usize,
    /// How many times messages were asked for.
    gets: usize,
    /// How each connection to the Gateway began: signed in (op 2), or gone on with (op 6).
    began: VecDeque<Value>,
}

/// An id Discord gives now.
fn snowflake(n: usize) -> String {
    (((now_ms() - 1_420_070_400_000) << 22) + n as i64).to_string()
}

fn message(id: &str, author: &str, content: &str) -> Value {
    let at = jiff::Timestamp::now().to_string();
    json!({ "id": id, "channel_id": "dm-1", "content": content, "timestamp": at, "author": { "id": author, "username": if author == "7" { "ada" } else { "charles" } } })
}

/// Its API, its Gateway, what it has, and what the Gateway is to say next (an op, or `{ close }`).
async fn rough_discord() -> (String, String, Arc<Mutex<Rough>>, tokio::sync::mpsc::UnboundedSender<Value>) {
    let d: Arc<Mutex<Rough>> = Arc::default();
    let (say, saying) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let saying = Arc::new(tokio::sync::Mutex::new(saying));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let door = listener.local_addr().unwrap();
    let (gd, pd, ld) = (d.clone(), d.clone(), d.clone());
    let gateway = get(move |ws: WebSocketUpgrade| {
        let (d, saying) = (gd.clone(), saying.clone());
        async move {
            ws.on_upgrade(move |mut socket| async move {
                let text = |v: Value| WsMessage::Text(v.to_string().into());
                let _ = socket.send(text(json!({ "op": 10, "d": { "heartbeat_interval": 45_000 } }))).await;
                let Some(Ok(WsMessage::Text(first))) = socket.recv().await else { return };
                let first: Value = serde_json::from_str(&first).unwrap_or_default();
                let anew = first["op"] == 2;
                d.lock().unwrap().began.push_back(first);
                let ready = json!({ "session_id": "s-1", "resume_gateway_url": format!("ws://{door}/resume"), "user": { "id": "7", "username": "ada" }, "guilds": [],
                    "private_channels": [{ "id": "dm-1", "type": 1, "recipients": [{ "id": "9", "username": "charles" }] }] });
                let hello = if anew { json!({ "op": 0, "s": 1, "t": "READY", "d": ready }) } else { json!({ "op": 0, "s": 50, "t": "RESUMED", "d": {} }) };
                let _ = socket.send(text(hello)).await;
                let mut saying = saying.lock().await;
                while let Some(v) = saying.recv().await {
                    if let Some(code) = v["close"].as_u64() {
                        let _ = socket.send(WsMessage::Close(Some(axum::extract::ws::CloseFrame { code: code as u16, reason: "".into() }))).await;
                        return;
                    }
                    let routine = v["op"] == 7;
                    if socket.send(text(v)).await.is_err() || routine {
                        return;
                    }
                }
            })
        }
    });
    let app = axum::Router::new()
        .route("/api/users/@me", get(|| async { axum::Json(json!({ "id": "7", "username": "ada", "bot": false })) }))
        .route(
            "/api/channels/{channel}/messages",
            get(move |axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>| {
                let d = ld.clone();
                async move {
                    let n = |k: &str| q.get(k).and_then(|v| v.parse::<i64>().ok());
                    let id = |m: &Value| m["id"].as_str().and_then(|i| i.parse::<i64>().ok()).unwrap_or(0);
                    d.lock().unwrap().gets += 1;
                    let mut all: Vec<Value> = d.lock().unwrap().all.iter().filter(|m| n("before").is_none_or(|b| id(m) < b) && n("after").is_none_or(|a| id(m) > a)).cloned().collect();
                    all.sort_by_key(|m| id(m));
                    // Of those after a message the ones nearest to it, else the newest; the newest first.
                    let most = n("limit").unwrap_or(50) as usize;
                    if n("after").is_some() {
                        all.truncate(most)
                    } else {
                        all.drain(..all.len().saturating_sub(most));
                    }
                    all.reverse();
                    axum::Json(all)
                }
            })
            .post(move |body: axum::Json<Value>| {
                let d = pd.clone();
                async move {
                    let mut d = d.lock().unwrap();
                    d.posts += 1;
                    if let Some(wait) = d.too_fast.pop_front() {
                        return (
                            axum::http::StatusCode::TOO_MANY_REQUESTS,
                            [("retry-after", wait.ceil().to_string())],
                            axum::Json(json!({ "message": "You are being rate limited.", "retry_after": wait, "global": false })),
                        )
                            .into_response();
                    }
                    if d.refuse > 0 {
                        d.refuse -= 1;
                        return axum::http::StatusCode::BAD_GATEWAY.into_response();
                    }
                    let nonce = body["nonce"].as_str().unwrap_or_default().to_string();
                    let known = d.nonces.get(&nonce).cloned();
                    let m = known.unwrap_or_else(|| {
                        let m = message(&snowflake(d.posts), "7", body["content"].as_str().unwrap_or_default());
                        d.all.push(m.clone());
                        d.nonces.insert(nonce, m.clone());
                        m
                    });
                    if d.lose > 0 {
                        d.lose -= 1;
                        return axum::http::StatusCode::BAD_GATEWAY.into_response();
                    }
                    axum::Json(m).into_response()
                }
            }),
        )
        .route("/gateway", gateway.clone())
        .route("/resume/", gateway);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{door}/api"), format!("ws://{door}/gateway"), d, say)
}

#[tokio::test]
async fn a_discord_account_goes_on_where_its_connection_broke_and_stops_where_it_is_refused() {
    let (api, gateway, d, say) = rough_discord().await;
    let t = there("demido-faults-discord", |l| (l.discord_at, l.discord_gateway) = (api, gateway));
    let id = t.discord().await;
    t.stands(&id, State::Connected).await;
    // Discord asks to connect again, as it does several times a day; a message comes meanwhile.
    say.send(json!({ "op": 7, "d": null })).unwrap();
    say.send(json!({ "op": 0, "s": 51, "t": "MESSAGE_CREATE", "d": message(&snowflake(0), "9", "While you were away") })).unwrap();
    until(|| t.texts(&id, "dm-1").contains(&"While you were away".to_string()).then_some(())).await;
    let gone_on = d.lock().unwrap().began[1].clone();
    assert_eq!((gone_on["op"].as_u64(), gone_on["d"]["session_id"].as_str(), gone_on["d"]["seq"].as_u64()), (Some(6), Some("s-1"), Some(1)));
    assert_eq!(t.standing(&id).state, State::Connected);
    assert_eq!(t.chat(&id, "dm-1").unwrap().unread, 1);

    // The password was changed: the token is refused, and it is not tried again.
    say.send(json!({ "close": 4004 })).unwrap();
    let refused = t.stands(&id, State::Refused).await;
    assert!(refused.why.is_some_and(|w| w.contains("token is not valid")) && refused.again_at.is_none());
    until(|| (!t.linked.get(&id).unwrap().running).then_some(())).await;
    assert_eq!(d.lock().unwrap().began.len(), 2);
    // Tried by the person: signed in anew.
    t.linked.connect(&id).unwrap();
    t.stands(&id, State::Connected).await;
    assert_eq!(d.lock().unwrap().began[2]["op"], 2);
}

#[tokio::test]
async fn a_discord_message_whose_answers_are_lost_arrives_once() {
    let (api, gateway, d, say) = rough_discord().await;
    let t = there("demido-faults-discord-send", |l| (l.discord_at, l.discord_gateway) = (api, gateway));
    let id = t.discord().await;
    t.stands(&id, State::Connected).await;
    // How many messages Discord has, and how many times it was given one.
    let has = || {
        let d = d.lock().unwrap();
        (d.all.len(), d.posts)
    };
    // One answer is lost: asked again with the same id, Discord gives the message it has.
    d.lock().unwrap().lose = 1;
    t.linked.send_full(&id, "dm-1", words("At the bridge.", "k1")).await.unwrap();
    assert_eq!(has(), (1, 2));
    // All of them are lost: nobody knows, until the message is seen in the chat.
    d.lock().unwrap().lose = 3;
    assert!(matches!(t.linked.send_full(&id, "dm-1", words("Now.", "k2")).await.unwrap_err(), Error::Unsure(_)));
    d.lock().unwrap().nonces.clear(); // Discord knows an id for a few minutes only.
    let sent = t.linked.send_full(&id, "dm-1", words("Now.", "k2")).await.unwrap();
    assert_eq!(has(), (2, 5), "found, not sent again");
    assert_eq!(sent.text, "Now.");
    // Lost, and then heard from the Gateway with its id: it is known to be sent.
    d.lock().unwrap().lose = 3;
    let mut events = t.linked.events.listen();
    assert!(matches!(t.linked.send_full(&id, "dm-1", words("Hurry.", "k3")).await.unwrap_err(), Error::Unsure(_)));
    let echo = {
        let d = d.lock().unwrap();
        let (nonce, m) = d.nonces.iter().find(|(_, m)| m["content"] == "Hurry.").unwrap();
        let mut m = m.clone();
        m["nonce"] = json!(nonce);
        m
    };
    say.send(json!({ "op": 0, "s": 2, "t": "MESSAGE_CREATE", "d": echo })).unwrap();
    assert_eq!(told(&mut events, "linked.message", |d| d["key"] == "k3").await["id"], echo["id"]);
    // The Gateway is not connected: a message goes all the same, by Discord's API.
    say.send(json!({ "op": 7, "d": null })).unwrap();
    t.stands(&id, State::Waiting).await;
    t.linked.send(&id, "dm-1", "Still here.").await.unwrap();
    assert_eq!(d.lock().unwrap().all.len(), 4);
}

/* ───────── what was found by trying to break it ───────── */

/// How a send stands, by its key.
fn send_state(t: &There, key: &str) -> Option<String> {
    t.linked.db.with(|c| Ok(c.query_row("SELECT state FROM linked_sends WHERE key = ?1", [key], |r| r.get(0)).ok())).unwrap()
}

/// What Telegram's stand-in was asked to do, of one kind.
fn asked_of(s: &telegram::StandIn, what: &str) -> Vec<Value> {
    s.asked.lock().unwrap().iter().filter(|v| v["do"] == what).cloned().collect()
}

async fn document(t: &There, id: &str, bytes: &[u8], key: Option<&str>) -> more::Outgoing {
    let file =
        more::OutFile { upload: t.linked.upload(id, bytes).await.unwrap(), kind: "document".into(), name: Some("notes.txt".into()), mime: Some("text/plain".into()), ..more::OutFile::default() };
    more::Outgoing { file: Some(file), key: key.map(str::to_string), ..more::Outgoing::default() }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_that_breaks_while_the_accounts_are_looked_at_stops_nothing() {
    let (_, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-locks", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    let (done, all) = std::sync::mpsc::channel();
    for looks in [true, false] {
        let (linked, id, done) = (t.linked.clone(), id.clone(), done.clone());
        std::thread::spawn(move || {
            for _ in 0..3000 {
                if looks {
                    linked.all().unwrap();
                } else {
                    linked.heard(&id, Heard::Broke("The network went away.".into())).unwrap();
                    linked.heard(&id, Heard::Connected).unwrap();
                }
            }
            done.send(()).unwrap();
        });
    }
    for _ in 0..2 {
        all.recv_timeout(Duration::from_secs(60)).expect("each waited for what the other held");
    }
}

#[tokio::test(start_paused = true)]
async fn a_message_that_comes_before_the_missed_ones_hides_none_of_them() {
    let (s, way) = telegram_stand_in(telegram::StandIn { history: Mutex::new(HashMap::from([(CHANNEL.to_string(), posts(CHANNEL, 1..=100))])), ..telegram::StandIn::default() });
    let t = there("demido-faults-hidden", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "100").ok()).await;
    t.linked.lines(&id, CHANNEL, true).await.unwrap();
    s.breaks.notify_one();
    t.stands(&id, State::Waiting).await;
    s.history.lock().unwrap().get_mut(CHANNEL).unwrap().extend(posts(CHANNEL, 101..=230));
    // The newest is heard first, and what is before it is asked for only after.
    let newest = posts(CHANNEL, 230..=230).remove(0);
    t.linked.heard(&id, Heard::Said { chat: NewChat { id: CHANNEL.into(), ..NewChat::default() }, line: Box::new(newest), count: true }).unwrap();
    t.linked.connect(&id).unwrap();
    t.stands(&id, State::Connected).await;
    assert_eq!(ids(&t.linked.lines(&id, CHANNEL, true).await.unwrap()), (181..=230).collect::<Vec<_>>(), "no hole in what is shown");
    let whole = until(|| t.linked.kept(&id, CHANNEL, None).ok().filter(|l| l.len() == 180)).await;
    assert_eq!(ids(&whole), (51..=230).collect::<Vec<_>>());
}

#[tokio::test(start_paused = true)]
async fn many_messages_are_forwarded_at_once_with_a_key_and_once() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-forward", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.chat(&id, "-200")).await;
    let msgs: Vec<String> = (0..100).map(|i| (1_000_000_000 + i).to_string()).collect();
    let key = Some("7b0c9d3e-5a51-4d2c-9c1e-2f7d3b6f0a11");
    for _ in 0..2 {
        assert_eq!(t.linked.forward(&id, "100", &msgs, &["-200".into()], key).await.unwrap(), 100);
    }
    assert_eq!(asked_of(&s, "forward").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_send_is_known_again_an_hour_after_it_failed_and_a_month_after_nobody_knew() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-remembered", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, "100", "1").ok()).await;
    let later = |key: &str, by: i64| t.linked.db.with(|c| c.execute("UPDATE linked_sends SET at = at - ?2, tried = tried - ?2 WHERE key = ?1", rusqlite::params![key, by])).unwrap();
    // It failed, and an hour later it is tried again, and nobody knows; then the message itself comes.
    s.fates.lock().unwrap().push_back(Fate::No("SLOWMODE_WAIT"));
    t.linked.send_full(&id, "100", words("At noon, then.", "k1")).await.unwrap_err();
    later("k1", 60 * 60 * 1000);
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    assert!(matches!(t.linked.send_full(&id, "100", words("At noon, then.", "k1")).await.unwrap_err(), Error::Unsure(_)));
    let came = Line { chat: "100".into(), id: "900".into(), from_id: "42".into(), mine: true, text: "At noon, then.".into(), at: now_ms(), ..Line::default() };
    t.linked.heard(&id, Heard::Said { chat: NewChat { id: "100".into(), ..NewChat::default() }, line: Box::new(came), count: false }).unwrap();
    assert_eq!(send_state(&t, "k1").as_deref(), Some("sent"));
    // Nobody knows of this one, for a month: tried again, it is still the second try.
    t.stands(&id, State::Connected).await;
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    assert!(matches!(t.linked.send_full(&id, "100", words("Or at one.", "k2")).await.unwrap_err(), Error::Unsure(_)));
    later("k2", 30 * 24 * 60 * 60 * 1000);
    t.linked.send(&id, "-200", "Something else.").await.unwrap();
    t.linked.send_full(&id, "100", words("Or at one.", "k2")).await.unwrap();
    assert!(asked_of(&s, "send").last().unwrap()["again"].is_i64(), "the first try is looked for before it goes again");
}

#[tokio::test(start_paused = true)]
async fn a_sending_that_stops_in_the_middle_is_not_said_to_be_going_for_ever() {
    let (_, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-stopped", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    let mut sending = sends::Sending::new("100", Some("k1".into()), Duration::from_secs(60), json!({ "do": "send" }), |_, _, _| Ok(("100".into(), "1".into())));
    sending.what = Box::new(|_, _| panic!("a fault of Demido's own"));
    assert!(matches!(t.linked.send_once(&id, sending).await.unwrap_err(), Error::Unsure(_)));
    assert_eq!(send_state(&t, "k1").as_deref(), Some("unknown"));
}

#[tokio::test(start_paused = true)]
async fn two_files_of_one_name_and_size_are_two_messages() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-same-name", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    let (one, two) = (document(&t, &id, b"one", None).await, document(&t, &id, b"two", None).await);
    assert!(matches!(t.linked.send_full(&id, "100", one.clone()).await.unwrap_err(), Error::Unsure(_)));
    t.linked.send_full(&id, "100", two).await.unwrap();
    // And the first, uploaded again by the window, is the first.
    let again = document(&t, &id, b"one", None).await;
    t.linked.send_full(&id, "100", again).await.unwrap();
    let sids: Vec<String> = asked_of(&s, "send").iter().map(|v| v["sid"].as_str().unwrap().to_string()).collect();
    assert!(sids.len() == 3 && sids[0] != sids[1] && sids[0] == sids[2], "{sids:?}");
}

#[tokio::test(start_paused = true)]
async fn a_file_that_arrived_after_all_is_not_asked_for_again() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-file-late", |l| l.telegram = way);
    let id = t.telegram().await;
    t.stands(&id, State::Connected).await;
    let mut events = t.linked.events.listen();
    // Its answer comes after everyone gave up: the file is the message's then, and no longer the upload.
    s.fates.lock().unwrap().push_back(Fate::Late(Duration::from_secs(400)));
    let out = document(&t, &id, b"minutes", Some("k1")).await;
    assert!(matches!(t.linked.send_full(&id, "100", out.clone()).await.unwrap_err(), Error::Unsure(_)));
    let came = told(&mut events, "linked.message", |d| d["key"] == "k1").await;
    let line = t.linked.send_full(&id, "100", out).await.expect("the person is not told to add the file again, and send it twice");
    assert_eq!((Some(line.id.as_str()), asked_of(&s, "send").len()), (came["id"].as_str(), 1));
}

#[tokio::test(start_paused = true)]
async fn one_accounts_slow_message_holds_up_no_other_accounts_schedule() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-schedules", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let first = t.whatsapp().await;
    s.another.store(true, std::sync::atomic::Ordering::SeqCst);
    let second = t.whatsapp().await;
    let due = async |id: &str, text: &str| {
        let one = t.linked.schedule(id, CHARLES, now_ms() + 3_600_000, more::Outgoing { text: text.into(), ..more::Outgoing::default() }).await.unwrap();
        t.linked.db.with(|c| c.execute("UPDATE linked_scheduled SET at = ?2 WHERE id = ?1", rusqlite::params![one.id, now_ms() - 1000])).unwrap();
        one.id
    };
    let state = |sid: &str| t.linked.db.with(|c| c.query_row("SELECT state FROM linked_scheduled WHERE id = ?1", [sid], |r| r.get::<_, String>(0))).unwrap();
    s.fates.lock().unwrap().push_back(Fate::Late(Duration::from_secs(3000)));
    let slow = due(&first, "Slowly.").await;
    t.linked.run_schedules();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(state(&slow), "sending");
    let quick = due(&second, "At its time.").await;
    tokio::time::sleep(Duration::from_secs(25)).await;
    assert_eq!((state(&slow).as_str(), state(&quick).as_str()), ("sending", "sent"));
}

#[tokio::test(start_paused = true)]
async fn a_message_that_goes_takes_its_files_with_it() {
    let photo = |ids: std::ops::RangeInclusive<i64>| posts(CHANNEL, ids).into_iter().map(|l| Line { media: Some(json!({ "kind": "image", "mime": "image/jpeg" })), ..l }).collect::<Vec<_>>();
    let (_, way) = telegram_stand_in(telegram::StandIn { history: Mutex::new(HashMap::from([(CHANNEL.to_string(), photo(1..=8))])), ..telegram::StandIn::default() });
    let t = there("demido-faults-files-go", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "8").ok()).await;
    t.linked.lines(&id, CHANNEL, true).await.unwrap();
    let folder = t.linked.folder(&id);
    std::fs::create_dir_all(folder.join("thumbs")).unwrap();
    let mut files = HashMap::new();
    for msg in 1..=8 {
        let thumb = folder.join("thumbs").join(format!("{CHANNEL}-{msg}.jpg"));
        std::fs::write(&thumb, b"small").unwrap();
        files.insert(msg, (t.linked.file(&id, CHANNEL, &msg.to_string()).await.unwrap().0, thumb));
    }
    let here = |msg: i32| (files[&msg].0.exists(), files[&msg].1.exists());
    let hear = |heard: Heard| t.linked.heard(&id, heard).unwrap();
    // Deleted for everyone, deleted for the person, and a chat cleared up to a moment.
    hear(Heard::Deleted { chat: CHANNEL.into(), id: "7".into() });
    hear(Heard::Gone4Me { chat: CHANNEL.into(), id: "6".into() });
    hear(Heard::Starred { chat: CHANNEL.into(), id: "2".into(), starred: true });
    hear(Heard::Cleared { chat: CHANNEL.into(), delete: false, upto: Some(1_003_000), keep_starred: true });
    for (msg, stays) in [(1, false), (2, true), (3, false), (4, true), (5, true), (6, false), (7, false), (8, true)] {
        assert_eq!(here(msg), (stays, stays), "message {msg}");
    }
    // Deleted while its file is on its way: the file does not stay either.
    std::fs::remove_file(&files[&8].0).unwrap();
    let (came, _) = tokio::join!(t.linked.file(&id, CHANNEL, "8"), async { hear(Heard::Deleted { chat: CHANNEL.into(), id: "8".into() }) });
    assert!(came.is_err() && here(8) == (false, false), "{came:?}");

    // What was left before this, or by a stop halfway, goes when Demido starts; what a message has, or waits for its time,
    // stays.
    let old = |name: &str| {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = std::fs::File::create(&path).unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(40 * 24 * 3600)).unwrap();
        path
    };
    let gone = [old("media/7.jpg"), old("media/half.mp4.part"), old("thumbs/-1000000000077-7.jpg"), old("outbox/forgotten"), old("stories/100-3.jpg")];
    let waits = old("outbox/waits");
    let body = json!({ "text": "", "file": { "upload": "waits", "kind": "document" } }).to_string();
    t.linked
        .db
        .with(|c| c.execute("INSERT INTO linked_scheduled (account, chat, id, at, body, created_at) VALUES (?1, '100', 's1', ?2, ?3, 1)", rusqlite::params![id, now_ms() + 3_600_000, body]))
        .unwrap();
    let new = folder.join("outbox").join(t.linked.upload(&id, b"just added").await.unwrap());
    t.linked.start_all();
    assert!(gone.iter().all(|p| !p.exists()), "{:?}", gone.iter().filter(|p| p.exists()).collect::<Vec<_>>());
    assert!(waits.exists() && new.exists() && here(4) == (true, true) && here(2) == (true, true));
}

/// A secret chat with Charles that has started: its id, its key, and his side's numbers.
async fn secret_with_charles(t: &There, s: &telegram::StandIn, id: &str) -> (String, secret::Key, secret::Seq) {
    use base64::Engine;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    until(|| t.chat(id, "100")).await;
    let chat = t.linked.secret_start(id, "100").await.unwrap();
    let group = secret::stand_in_group();
    let g_a = base64::engine::general_purpose::STANDARD.decode(asked_of(s, "secret_request")[0]["g_a"].as_str().unwrap()).unwrap();
    let (b, g_b) = group.half(&[]);
    let key = group.key(&b, &g_a).unwrap();
    t.linked.secret_queued(id, json!({ "chat": { "kind": "ready", "id": 900, "access_hash": "77", "admin": "42", "participant": "100", "g_a_or_b": b64(&g_b), "fingerprint": key.id.to_string() } }));
    until(|| asked_of(s, "secret_send").last().cloned()).await;
    let mut his = secret::Seq::default();
    his.took(0, 1);
    (chat, key, his)
}

/// What Charles writes in it, as Telegram gives it.
fn secret_words(his: &mut secret::Seq, key: &secret::Key, random_id: i64, text: &str, ttl: i32) -> Value {
    use base64::Engine;
    let (in_seq, out_seq) = his.next_out();
    let message = secret::Secret::Message(Box::new(secret::Message { random_id, text: text.into(), ttl, ..secret::Message::default() }));
    let bytes = secret::encrypt(key, false, &secret::Layered { layer: secret::LAYER, in_seq, out_seq, message }.to_bytes());
    json!({ "message": { "service": false, "random_id": random_id.to_string(), "chat": 900, "date": now_ms() / 1000, "bytes": base64::engine::general_purpose::STANDARD.encode(bytes) }, "qts": random_id })
}

#[tokio::test(start_paused = true)]
async fn a_secret_message_that_could_not_be_kept_is_taken_again() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-secret-kept", |l| l.telegram = way);
    let id = t.telegram().await;
    let (chat, key, mut his) = secret_with_charles(&t, &s, &id).await;
    // The disk is full for a moment.
    t.linked.db.with(|c| c.execute_batch("CREATE TRIGGER full BEFORE INSERT ON linked_messages BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;")).unwrap();
    t.linked.secret_queued(&id, secret_words(&mut his, &key, 555, "Only once.", 0));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(asked_of(&s, "secret_ack").is_empty(), "Telegram still has it");
    t.linked.db.with(|c| c.execute_batch("DROP TRIGGER full;")).unwrap();
    let line = until(|| t.linked.one(&id, &chat, "555").ok()).await;
    assert_eq!((line.text.as_str(), t.chat(&id, &chat).unwrap().unread >= 1), ("Only once.", true));
    assert_eq!(asked_of(&s, "secret_ack").len(), 1);
    // And those after it come in their turn.
    t.linked.secret_queued(&id, secret_words(&mut his, &key, 556, "And this.", 0));
    until(|| t.linked.one(&id, &chat, "556").ok()).await;
}

#[tokio::test(start_paused = true)]
async fn a_secret_chat_says_nothing_was_read_when_the_person_does_not_want_it_said_and_goes_with_its_account() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-secret-read", |l| l.telegram = way);
    let id = t.telegram().await;
    let (chat, key, mut his) = secret_with_charles(&t, &s, &id).await;
    t.linked.set_send_read(&id, false).unwrap();
    t.linked.secret_queued(&id, secret_words(&mut his, &key, 555, "Seen?", 30));
    until(|| t.linked.one(&id, &chat, "555").ok()).await;
    let sent = asked_of(&s, "secret_send").len();
    t.linked.read(&id, &chat).await.unwrap();
    assert_eq!((asked_of(&s, "secret_read").len(), asked_of(&s, "secret_send").len()), (0, sent), "nobody is told");
    assert!(t.linked.one(&id, &chat, "555").unwrap().extra.is_some_and(|e| e["expires"].is_i64()), "it disappears all the same");
    t.linked.set_send_read(&id, true).unwrap();
    t.linked.secret_queued(&id, secret_words(&mut his, &key, 556, "And now?", 0));
    until(|| t.linked.one(&id, &chat, "556").ok()).await;
    t.linked.read(&id, &chat).await.unwrap();
    assert_eq!(asked_of(&s, "secret_read").len(), 1);

    // Its account is removed: nothing of it stays, the messages that waited for their turn least of all.
    his.next_out();
    t.linked.secret_queued(&id, secret_words(&mut his, &key, 558, "Too early", 0));
    let rows = |table: &str| t.linked.db.with(|c| c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get::<_, i64>(0))).unwrap();
    until(|| (rows("linked_secret_waiting") == 1).then_some(())).await;
    t.linked.unlink(&id).await.unwrap();
    assert_eq!(["linked_secret", "linked_secret_out", "linked_secret_waiting", "linked_messages", "linked_chats", "linked_sends"].map(rows), [0; 6]);
}

#[tokio::test]
async fn reactions_on_discord_are_kept_as_they_are_told_and_nothing_is_asked_for_them() {
    let (api, gateway, d, say) = rough_discord().await;
    let t = there("demido-faults-discord-reactions", |l| (l.discord_at, l.discord_gateway) = (api, gateway));
    let id = t.discord().await;
    t.stands(&id, State::Connected).await;
    let msg = snowflake(0);
    let mut m = message(&msg, "9", "Herons at the bridge");
    m["reactions"] = json!([{ "emoji": { "id": null, "name": "👍" }, "count": 1, "me": false }]);
    let tell = |t: &str, d: Value| say.send(json!({ "op": 0, "s": 9, "t": t, "d": d })).unwrap();
    let react = |who: &str, emoji: &str| json!({ "user_id": who, "channel_id": "dm-1", "message_id": msg, "emoji": { "id": null, "name": emoji } });
    tell("MESSAGE_CREATE", m);
    // Someone's, twice said; the person's own from the phone, two of them; one counted before, taken back.
    for (what, who, emoji) in [("ADD", "9", "🐦"), ("ADD", "9", "🐦"), ("ADD", "7", "🐦"), ("ADD", "7", "🌿"), ("REMOVE", "9", "👍")] {
        tell(&format!("MESSAGE_REACTION_{what}"), react(who, emoji));
    }
    // On a message Demido does not have: nothing to do.
    tell("MESSAGE_REACTION_ADD", json!({ "user_id": "9", "channel_id": "c-9", "message_id": "5", "emoji": { "id": null, "name": "👍" } }));
    tell("TYPING_START", json!({ "user_id": "9", "channel_id": "dm-1" }));
    tell("MESSAGE_CREATE", message(&snowflake(1), "9", "Last"));
    until(|| t.texts(&id, "dm-1").contains(&"Last".to_string()).then_some(())).await;
    let now = |mine: bool| {
        let mut all: Vec<String> = t.linked.one(&id, "dm-1", &msg).unwrap().reactions.iter().filter(|r| (r["mine"] == true) == mine).map(|r| r["emoji"].as_str().unwrap().to_string()).collect();
        all.sort();
        all
    };
    assert_eq!((now(false), now(true)), (vec!["🐦".to_string()], vec!["🌿".to_string(), "🐦".to_string()]));
    tell("MESSAGE_REACTION_REMOVE_EMOJI", json!({ "channel_id": "dm-1", "message_id": msg, "emoji": { "id": null, "name": "🐦" } }));
    until(|| (now(true) == ["🌿"] && now(false).is_empty()).then_some(())).await;
    tell("MESSAGE_REACTION_REMOVE_ALL", json!({ "channel_id": "dm-1", "message_id": msg }));
    until(|| now(true).is_empty().then_some(())).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(d.lock().unwrap().gets, 0, "a busy server has thousands of them");
}

#[tokio::test]
async fn a_discord_channel_is_never_named_after_who_wrote_in_it() {
    let (api, gateway, _, say) = rough_discord().await;
    let t = there("demido-faults-discord-names", |l| (l.discord_at, l.discord_gateway) = (api, gateway));
    let id = t.discord().await;
    t.stands(&id, State::Connected).await;
    let tell = |t: &str, d: Value| say.send(json!({ "op": 0, "s": 9, "t": t, "d": d })).unwrap();
    let wrote = |n: usize, channel: &str, server: Option<&str>| {
        let mut m = message(&snowflake(n), "9", "Hello");
        (m["channel_id"], m["guild_id"]) = (json!(channel), json!(server));
        m
    };
    // A server joined on the phone, a channel made in it, and a thread; one nothing was said of; someone new, in person.
    tell("GUILD_CREATE", json!({ "id": "g-1", "name": "Marsh", "channels": [{ "id": "c-1", "type": 0, "name": "herons", "position": 0 }] }));
    tell("CHANNEL_CREATE", json!({ "id": "c-2", "guild_id": "g-1", "type": 0, "name": "egrets" }));
    tell("THREAD_CREATE", json!({ "id": "c-3", "guild_id": "g-1", "parent_id": "c-1", "type": 11, "name": "At the bridge" }));
    for (n, (channel, server)) in [("c-1", Some("g-1")), ("c-2", Some("g-1")), ("c-3", Some("g-1")), ("4444", Some("g-1")), ("dm-9", None)].into_iter().enumerate() {
        tell("MESSAGE_CREATE", wrote(n, channel, server));
    }
    until(|| t.chat(&id, "dm-9")).await;
    let named = |chat: &str| t.chat(&id, chat).map(|c| (c.name, c.kind, c.place)).unwrap();
    let own = |name: &str, kind: &str, place: Option<&str>| (name.to_string(), kind.to_string(), place.map(str::to_string));
    assert_eq!(named("c-1"), own("#herons", "channel", Some("Marsh")));
    assert_eq!(named("c-2"), own("#egrets", "channel", Some("Marsh")));
    assert_eq!(named("c-3"), own("At the bridge", "channel", Some("Marsh")));
    assert!(!named("4444").0.contains("charles"), "{:?}", named("4444"));
    assert_eq!(named("dm-9").0, "charles");
    // Named anew on the phone.
    tell("CHANNEL_UPDATE", json!({ "id": "c-2", "guild_id": "g-1", "type": 0, "name": "little-egrets" }));
    until(|| (named("c-2").0 == "#little-egrets").then_some(())).await;
}

#[tokio::test]
async fn a_first_try_on_discord_is_found_by_its_place_in_the_chat_and_not_by_this_computers_clock() {
    let (api, gateway, d, _say) = rough_discord().await;
    let t = there("demido-faults-discord-clock", |l| (l.discord_at, l.discord_gateway) = (api, gateway));
    let id = t.discord().await;
    t.stands(&id, State::Connected).await;
    let clock = |key: &str, by: i64| t.linked.db.with(|c| c.execute("UPDATE linked_sends SET at = at + ?2, tried = tried + ?2 WHERE key = ?1", rusqlite::params![key, by])).unwrap();
    let mine = |text: &str| d.lock().unwrap().all.iter().filter(|m| m["content"] == text).count();
    // Written on the phone before: the same words, and Demido has them.
    let phone = message(&snowflake(0), "7", "ok");
    d.lock().unwrap().all.push(phone.clone());
    t.linked.lines(&id, "dm-1", true).await.unwrap();
    // The first try never arrived; this computer's clock was behind Discord's: the phone's is not taken for it.
    d.lock().unwrap().refuse = 3;
    assert!(matches!(t.linked.send_full(&id, "dm-1", words("ok", "k1")).await.unwrap_err(), Error::Unsure(_)));
    clock("k1", -3_600_000);
    let sent = t.linked.send_full(&id, "dm-1", words("ok", "k1")).await.unwrap();
    assert!(sent.id != phone["id"] && mine("ok") == 2, "one lost, and said to have arrived");
    // The first try arrived; the clock was ahead, and more than a page was written since.
    d.lock().unwrap().lose = 3;
    assert!(matches!(t.linked.send_full(&id, "dm-1", words("At nine.", "k2")).await.unwrap_err(), Error::Unsure(_)));
    clock("k2", 3_600_000);
    {
        let mut d = d.lock().unwrap();
        d.nonces.clear();
        for n in 0..250 {
            let id = snowflake(1000 + n);
            d.all.push(message(&id, "9", &format!("Line {n}")));
        }
    }
    t.linked.send_full(&id, "dm-1", words("At nine.", "k2")).await.unwrap();
    assert_eq!(mine("At nine."), 1, "found, not sent again");
}

#[tokio::test]
async fn discord_is_not_asked_again_before_the_time_it_says() {
    let (api, gateway, d, _say) = rough_discord().await;
    let t = there("demido-faults-discord-pace", |l| (l.discord_at, l.discord_gateway) = (api, gateway));
    let id = t.discord().await;
    t.stands(&id, State::Connected).await;
    // A short wait is waited, and the message goes by itself.
    d.lock().unwrap().too_fast = VecDeque::from([0.2]);
    t.linked.send_full(&id, "dm-1", words("Soon.", "k1")).await.unwrap();
    assert_eq!(d.lock().unwrap().posts, 2);
    // A long one is said, with how long, and nothing is asked meanwhile.
    d.lock().unwrap().too_fast = VecDeque::from([600.0, 600.0, 600.0, 600.0]);
    let no = tokio::time::timeout(Duration::from_secs(20), t.linked.send_full(&id, "dm-1", words("Later.", "k2"))).await.expect("said at once").unwrap_err();
    assert!(!matches!(no, Error::Unsure(_)) && no.to_string().contains("10 minutes"), "{no}");
    assert_eq!(d.lock().unwrap().posts, 3, "asked once");
}

#[tokio::test]
async fn a_chat_read_in_demido_alone_is_not_unread_again_when_its_account_connects_anew() {
    let (_, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-unread", |l| l.telegram = way);
    let id = t.telegram().await;
    t.linked.set_send_read(&id, false).unwrap();
    let dialog =
        |unread: i64, newest: i64| Heard::Chats(vec![NewChat { id: "300".into(), name: "Mary".into(), kind: "direct".into(), unread: Some(unread), newest: Some(newest), ..NewChat::default() }]);
    let line = |n: i64| Line { chat: "300".into(), id: n.to_string(), from_id: "300".into(), from_name: "Mary".into(), text: format!("Tea {n}?"), at: n * 1_000, ..Line::default() };
    let said = |n: i64, unread: i64| Heard::Said { chat: NewChat { id: "300".into(), unread: Some(unread), newest: Some(n * 1_000), ..NewChat::default() }, line: Box::new(line(n)), count: false };
    let unread = || t.chat(&id, "300").unwrap().unread;
    t.linked.heard(&id, dialog(4, 7_000)).unwrap();
    t.linked.heard(&id, said(7, 4)).unwrap();
    assert_eq!(unread(), 4);
    t.linked.read(&id, "300").await.unwrap();
    assert_eq!(unread(), 0);
    // Telegram was not told, and counts them still.
    t.linked.heard(&id, dialog(4, 7_000)).unwrap();
    t.linked.heard(&id, said(7, 4)).unwrap();
    assert_eq!(unread(), 0, "nothing new came");
    // Something did, while Demido was away: its count is what there is to go by.
    t.linked.heard(&id, dialog(5, 8_000)).unwrap();
    t.linked.heard(&id, said(8, 5)).unwrap();
    assert_eq!(unread(), 5);
}

#[tokio::test(start_paused = true)]
async fn the_newest_message_deleted_while_away_is_marked_and_one_that_is_still_there_comes_back() {
    let (s, way) = telegram_stand_in(telegram::StandIn { history: Mutex::new(HashMap::from([(CHANNEL.to_string(), posts(CHANNEL, 1..=60))])), ..telegram::StandIn::default() });
    let t = there("demido-faults-newest-gone", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "60").ok()).await;
    t.linked.lines(&id, CHANNEL, true).await.unwrap();
    s.breaks.notify_one();
    t.stands(&id, State::Waiting).await;
    s.history.lock().unwrap().get_mut(CHANNEL).unwrap().retain(|l| l.id != "59" && l.id != "60");
    // One taken for deleted, by a fault, is at Telegram all the same.
    t.linked.heard(&id, Heard::Deleted { chat: CHANNEL.into(), id: "40".into() }).unwrap();
    // One written a moment ago may not be in the page yet.
    let new = Line { at: now_ms(), ..posts(CHANNEL, 61..=61).remove(0) };
    t.linked.heard(&id, Heard::Said { chat: NewChat { id: CHANNEL.into(), weak: true, ..NewChat::default() }, line: Box::new(new), count: false }).unwrap();
    t.linked.connect(&id).unwrap();
    t.stands(&id, State::Connected).await;
    t.linked.lines(&id, CHANNEL, true).await.unwrap();
    let line = |msg: &str| t.linked.one(&id, CHANNEL, msg).unwrap();
    assert!(line("59").deleted && line("60").deleted, "deleted while Demido was away");
    assert_eq!((line("40").deleted, line("40").text.as_str()), (false, "Post 40"));
    assert!(!line("58").deleted && !line("61").deleted);
}

#[tokio::test(start_paused = true)]
async fn a_chat_is_scrolled_back_past_a_call() {
    let (_, way) = telegram_stand_in(telegram::StandIn { history: Mutex::new(HashMap::from([(CHANNEL.to_string(), posts(CHANNEL, 1..=120))])), ..telegram::StandIn::default() });
    let t = there("demido-faults-past-a-call", |l| l.telegram = way);
    let id = t.telegram().await;
    until(|| t.linked.one(&id, CHANNEL, "120").ok()).await;
    let first = t.linked.lines(&id, CHANNEL, true).await.unwrap()[0].clone();
    // A call Demido took part in: a line of its own, which Telegram does not know, just before the oldest.
    let call = Line { chat: CHANNEL.into(), id: "call-77".into(), from_id: CHANNEL.into(), text: "A call".into(), at: first.at - 1, ..Line::default() };
    t.linked.keep_line(&id, &call).unwrap();
    let older = t.linked.older(&id, CHANNEL, call.at).await.unwrap();
    assert_eq!(ids(&older), (21..=70).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_telegram_sign_in_the_keyring_would_not_take_is_not_lost() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let mut w = world("demido-faults-signed-in");
    w.linked.telegram = way;
    let linked = Arc::new(w.linked);
    w.vault.put("bot.b1", "123456:telegram-bot-token").unwrap();
    w.vault.set_passphrase("grey herons wade at dawn", None).unwrap();
    let new = NewLink { service: "telegram".into(), understood: true, api_id: Some(1), api_hash: Some("h".into()), phone: Some("+15550001".into()), ..NewLink::default() };
    let id = linked.link(new).await.unwrap().id;
    w.vault.lock();
    let code = || Answer { code: Some("12345".into()), password: None };
    assert!(matches!(linked.answer(&id, code()).await, Err(Error::Locked(_))));
    assert_eq!(linked.get(&id).unwrap().state, "linking");
    // The code is used; asked again, what it gave is kept now.
    w.vault.unlock("grey herons wade at dawn").unwrap();
    assert_eq!(linked.answer(&id, code()).await.unwrap().state, "linked");
    assert!(w.vault.get(&format!("linked.{id}")).unwrap().is_some());
    until(|| Some(linked.connected(&id)).filter(|c| *c)).await;
    assert!(!s.signed_out.load(std::sync::atomic::Ordering::Relaxed));
}

#[tokio::test(start_paused = true)]
async fn a_message_scheduled_twice_with_one_key_is_scheduled_once() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-scheduled-once", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let id = t.whatsapp().await;
    let at = now_ms() + 3_600_000;
    let out = |text: &str| more::Outgoing { text: text.into(), key: Some("k-1".into()), ..more::Outgoing::default() };
    let all = || t.linked.all_scheduled(&id).unwrap();

    // Asked for twice in the same moment, and again when the first answer was lost.
    let (a, b) = tokio::join!(t.linked.schedule(&id, CHARLES, at, out("Tea at four?")), t.linked.schedule(&id, CHARLES, at, out("Tea at four?")));
    let one = a.unwrap();
    assert_eq!((b.unwrap(), t.linked.schedule(&id, CHARLES, at, out("Tea at four?")).await.unwrap()), (one.clone(), one.clone()));
    assert_eq!(all(), std::slice::from_ref(&one));
    // The key is this message's: not another's, another time's or another chat's.
    for (chat, at, text) in [(CHARLES, at, "Tea at five?"), (CHARLES, at + 60_000, "Tea at four?"), ("15550003@s.whatsapp.net", at, "Tea at four?")] {
        assert!(matches!(t.linked.schedule(&id, chat, at, out(text)).await, Err(Error::Invalid(_))), "{chat} {at} {text}");
    }
    assert_eq!(all(), std::slice::from_ref(&one));
    // With no key, the same words are another message.
    let free = more::Outgoing { text: "Tea at four?".into(), ..more::Outgoing::default() };
    let two = [t.linked.schedule(&id, CHARLES, at, free.clone()).await.unwrap(), t.linked.schedule(&id, CHARLES, at, free).await.unwrap()];
    assert_eq!(all().len(), 3);
    for other in two {
        t.linked.unschedule(&id, CHARLES, &other.id, false).await.unwrap();
    }

    // A file given again, as a window that was read again does: one message, and one file waiting for it.
    let photo = async |bytes: &[u8]| {
        let upload = t.linked.upload(&id, bytes).await.unwrap();
        more::Outgoing {
            text: "The nest".into(),
            key: Some("k-2".into()),
            file: Some(more::OutFile { upload, kind: "image".into(), name: Some("nest.jpg".into()), ..more::OutFile::default() }),
            ..more::Outgoing::default()
        }
    };
    let given = photo(b"a heron").await;
    let first = t.linked.schedule(&id, CHARLES, at + 1, given.clone()).await.unwrap();
    assert_eq!(t.linked.schedule(&id, CHARLES, at + 1, photo(b"a heron").await).await.unwrap(), first);
    assert_eq!(std::fs::read_dir(t.linked.folder(&id).join("outbox")).unwrap().count(), 1);
    assert!(t.linked.schedule(&id, CHARLES, at + 1, photo(b"a stork").await).await.is_err(), "another picture");
    // The first one, made ready to be sent since (a voice message is put in Ogg), is still the same.
    std::fs::write(t.linked.folder(&id).join("outbox").join(&given.file.as_ref().unwrap().upload), b"made ready").unwrap();
    assert_eq!(t.linked.schedule(&id, CHARLES, at + 1, given).await.unwrap(), first);
    let long = more::Outgoing { text: "a".repeat(70_000), ..more::Outgoing::default() };
    assert!(t.linked.schedule(&id, CHARLES, at, long).await.is_err(), "said now, and not at its time");

    // It went meanwhile: asked for again, it is the one that was sent, though its time is past.
    let past = now_ms() - 1000;
    t.linked.db.with(|c| c.execute("UPDATE linked_scheduled SET at = ?2 WHERE id = ?1", rusqlite::params![one.id, past])).unwrap();
    t.linked.look_at_schedules().await.unwrap();
    let again = t.linked.schedule(&id, CHARLES, past, out("Tea at four?")).await.unwrap();
    assert_eq!((again.id, again.state.as_str()), (one.id, "sent"));
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!(s.sent.lock().unwrap().iter().filter(|(_, text)| text == "Tea at four?").count(), 1);
}

/// One that went on ringing would keep the person from calling anybody, and answer their Telegram calls as busy.
#[tokio::test(start_paused = true)]
async fn a_call_is_over_when_whatsapps_helper_stops_and_when_its_account_is_removed() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-call-over", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let id = t.whatsapp().await;
    let ring = async |call: &str| {
        t.linked.ask(&id, json!({ "do": "stand_in_ring", "call": call }), Duration::from_secs(5)).await.unwrap();
        until(|| t.linked.calls_now().into_iter().find(|c| c.id == call)).await;
    };
    ring("c-1").await;
    s.fates.lock().unwrap().push_back(Fate::Breaks);
    t.linked.send_full(&id, CHARLES, words("Bring bread.", "k1")).await.unwrap_err();
    until(|| t.linked.calls_now().is_empty().then_some(())).await;
    assert_eq!(t.linked.one(&id, CHARLES, "call-c-1").unwrap().text, "Missed voice call");
    t.stands(&id, State::Connected).await;
    ring("c-2").await;
    t.linked.unlink(&id).await.unwrap();
    assert!(t.linked.calls_now().is_empty());
}

/// Who is not in the person's address book is no contact, whatever they call themselves: a status is not theirs to see.
#[tokio::test(start_paused = true)]
async fn a_status_goes_to_the_contacts_and_not_to_a_stranger_who_wrote_or_somebody_blocked() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-status", |l| l.whatsapp = whatsapp::Way::StandIn(s.clone()));
    let id = t.whatsapp().await;
    until(|| t.chat(&id, MARY).filter(|c| c.name == "Mary")).await;
    let stranger = "15550009@s.whatsapp.net";
    let line =
        Line { chat: stranger.into(), id: "S1".into(), from_id: stranger.into(), from_name: "Cheap Parcels".into(), text: "Hello, is this still your number?".into(), at: 5_000, ..Line::default() };
    let chat = NewChat { id: stranger.into(), name: "Cheap Parcels".into(), kind: "direct".into(), weak: true, ..NewChat::default() };
    t.linked.heard(&id, Heard::Said { chat, line: Box::new(line), count: true }).unwrap();
    t.linked.heard(&id, Heard::Name { ids: vec![stranger.into()], name: "Cheap Parcels".into(), weak: true }).unwrap();
    assert_eq!(t.chat(&id, stranger).unwrap().name, "Cheap Parcels");
    let to = || s.asked.lock().unwrap().iter().rev().find(|v| v["do"] == "status_post").map(|v| v["to"].clone()).unwrap();
    t.linked.post_story(&id, social::StoryPost { text: "The first heron.".into(), ..social::StoryPost::default() }).await.unwrap();
    assert_eq!(to(), json!([CHARLES, MARY]));
    t.linked.block(&id, CHARLES, true).await.unwrap();
    t.linked.post_story(&id, social::StoryPost { text: "The second.".into(), ..social::StoryPost::default() }).await.unwrap();
    assert_eq!(to(), json!([MARY]));
}

/// WhatsApp and Telegram's secret chats carry a photo as it is given: nobody on the way takes out where it was taken.
#[tokio::test(start_paused = true)]
async fn a_photo_goes_without_the_place_it_was_taken_at_and_a_file_as_it_is() {
    let t = there("demido-faults-photo-place", |l| l.whatsapp = whatsapp::Way::StandIn(Arc::new(whatsapp::StandIn::default())));
    let id = t.whatsapp().await;
    let part = |kind: u8, of: &[u8]| [&[0xff, kind], (u16::try_from(of.len()).unwrap() + 2).to_be_bytes().as_slice(), of].concat();
    // Exif: which way up (6: on its side), then where the place is said, and the place.
    let exif = [b"Exif\0\0MM\0*\0\0\0\x08\0\x02".as_slice(), b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0", b"\x88\x25\0\x04\0\0\0\x01\0\0\0\x26", b"\0\0\0\0", b"40.73 N 17.57 E"].concat();
    let picture = [part(0xdb, b"tables"), part(0xda, b"scan"), b"the pond\xff\xd9".to_vec()].concat();
    let photo = [vec![0xff, 0xd8], part(0xe1, &exif), part(0xe2, b"ICC_PROFILE"), part(0xe1, b"http://ns.adobe.com/xap/1.0/\0<GPS>40.73</GPS>"), picture.clone()].concat();
    for kind in ["image", "document"] {
        let upload = t.linked.upload(&id, &photo).await.unwrap();
        let file = more::OutFile { upload, kind: kind.into(), name: Some("pond.jpg".into()), mime: Some("image/jpeg".into()), ..more::OutFile::default() };
        let line = t.linked.send_full(&id, CHARLES, more::Outgoing { file: Some(file), ..more::Outgoing::default() }).await.unwrap();
        let went = std::fs::read(t.linked.file(&id, CHARLES, &line.id).await.unwrap().0).unwrap();
        if kind == "document" {
            assert!(went == photo, "a file is sent as it is");
            continue;
        }
        let holds = |what: &[u8]| went.windows(what.len()).any(|w| w == what);
        assert!(!holds(b"40.73"), "where it was taken went with it");
        assert!(holds(b"\x01\x12\0\x03\0\0\0\x01\0\x06") && holds(b"ICC_PROFILE"), "it still stands the right way up, in its colours");
        assert!(went.starts_with(&[0xff, 0xd8]) && went.ends_with(&picture));
    }
}

#[tokio::test(start_paused = true)]
async fn a_photo_scheduled_twice_at_telegram_with_one_key_is_scheduled_once() {
    let (s, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-scheduled-telegram", |l| l.telegram = way);
    let id = t.telegram().await;
    let at = now_ms() + 3_600_000;
    let photo = async || {
        let upload = t.linked.upload(&id, b"a heron").await.unwrap();
        more::Outgoing { key: Some("k-1".into()), file: Some(more::OutFile { upload, kind: "image".into(), name: Some("nest.jpg".into()), ..more::OutFile::default() }), ..more::Outgoing::default() }
    };
    let out = photo().await;
    let one = t.linked.schedule(&id, "100", at, out.clone()).await.unwrap();
    // The answer was lost: asked for with the file that Telegram has by now, and with the file given again.
    assert_eq!(t.linked.schedule(&id, "100", at, out.clone()).await.unwrap().id, one.id);
    assert_eq!(t.linked.schedule(&id, "100", at, photo().await).await.unwrap().id, one.id);
    assert!(t.linked.schedule(&id, "100", at + 60_000, out).await.is_err(), "it is not scheduled for then");
    assert_eq!(s.asked.lock().unwrap().iter().filter(|a| a["schedule"].is_u64()).count(), 1);
    assert_eq!(std::fs::read_dir(t.linked.folder(&id).join("outbox")).unwrap().count(), 0);
    // Of another nobody knows whether Telegram has it, and its time went by: that is what is said.
    s.fates.lock().unwrap().push_back(telegram::Fate::Breaks);
    assert!(matches!(t.linked.schedule(&id, "100", at, words("Later, then.", "k-2")).await, Err(Error::Unsure(_))));
    assert!(matches!(t.linked.schedule(&id, "100", now_ms() - 1000, words("Later, then.", "k-2")).await, Err(Error::Unsure(_))));
}

#[tokio::test(start_paused = true)]
async fn a_scheduled_message_that_is_late_says_its_chat_and_an_account_lists_all_of_its_own() {
    let s = Arc::new(whatsapp::StandIn::default());
    let t = there("demido-faults-schedules-of-all", |l| l.whatsapp = whatsapp::Way::StandIn(s));
    let id = t.whatsapp().await;
    let grace = "15550003@s.whatsapp.net";
    let later = |chat: &'static str, hours: i64, text: &str| t.linked.schedule(&id, chat, now_ms() + hours * 3_600_000, more::Outgoing { text: text.into(), ..more::Outgoing::default() });
    later(CHARLES, 3, "Third").await.unwrap();
    later(grace, 2, "Second").await.unwrap();
    let late = later(grace, 1, "First").await.unwrap();
    t.linked.db.with(|c| c.execute("UPDATE linked_scheduled SET at = ?2 WHERE id = ?1", rusqlite::params![late.id, now_ms() - 2 * 3_600_000])).unwrap();
    let mut events = t.linked.events.listen();
    t.linked.look_at_schedules().await.unwrap();
    assert_eq!(told(&mut events, "linked.schedule_late", |_| true).await, json!({ "chat": grace, "id": late.id }));
    let all: Vec<_> = t.linked.all_scheduled(&id).unwrap().into_iter().map(|s| (s.chat, s.text, s.state)).collect();
    let row = |chat: &str, text: &str, state: &str| (chat.to_string(), text.to_string(), state.to_string());
    assert_eq!(all, [row(grace, "First", "late"), row(grace, "Second", "waiting"), row(CHARLES, "Third", "waiting")]);
    assert_eq!(t.linked.scheduled(&id, CHARLES).await.unwrap().len(), 1, "a chat's are still its own");
}

#[tokio::test(start_paused = true)]
async fn telegrams_scheduled_messages_are_not_listed_by_half() {
    let (_, way) = telegram_stand_in(telegram::StandIn::default());
    let t = there("demido-faults-schedules-telegram-all", |l| l.telegram = way);
    let id = t.telegram().await;
    assert!(matches!(t.linked.all_scheduled(&id), Err(Error::Invalid(_))));
}
