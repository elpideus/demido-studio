//! The ceiling for one answer (DECISIONS U47): before a request to a paid model would take an answer past it, the
//! person is asked; a no stops it, a yes holds for the rest of that answer.

use super::*;
use crate::permissions::Said;

#[tokio::test]
async fn an_answer_going_past_its_ceiling_waits_for_the_persons_yes() {
    let w = world("ceiling");
    let (base, _seen) = crate::providers::tests::stand_ins().await;
    let providers = Arc::new(crate::providers::Providers::new(w.db.clone(), w.vault.clone(), w.settings.clone(), w.events.clone()).at(&base));
    providers.add_account("openrouter", None, Some(crate::providers::tests::OPENROUTER_KEY)).unwrap();
    providers.choose("openrouter", "google/gemini-3.5-flash", true).await.unwrap();
    let chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_providers(providers.clone()));
    let session = chat.start(None, Some("openrouter/google/gemini-3.5-flash")).await.unwrap();
    let body = json!({ "messages": [{ "role": "user", "content": "Where is Rome? ".repeat(50) }] });
    let stop = AtomicBool::new(false);
    // Never asks by default.
    chat.within_ceiling(&session, "a1", &body, &stop).await.unwrap();
    assert!(chat.waiting_for(&session.id).is_none());

    // An answer that has cost $0.12 already, with a ceiling of $0.10: asked, and a no stops it.
    w.settings.set("providers.answerLimit", json!("0.1")).unwrap();
    w.db.with(|c| {
        c.execute(
            "INSERT INTO usage (at, provider, model, message_id, input, cached, cache_written, output, cost_usd, exact) VALUES (?1, 'openrouter', 'x', 'a1', 0, 0, 0, 0, 0.12, 1)",
            [crate::now_ms()],
        )
    })
    .unwrap();
    let asked = |answer: &'static str| {
        let (chat, session, body) = (chat.clone(), session.clone(), body.clone());
        tokio::spawn(async move { chat.within_ceiling(&session, answer, &body, &AtomicBool::new(false)).await })
    };
    let waiting = async |chat: &Chat| {
        for _ in 0..500 {
            if let Some(r) = chat.waiting_for(&session.id) {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("nobody was asked");
    };
    let going = asked("a1");
    let request = waiting(&chat).await;
    assert_eq!((request.tool.as_str(), request.once_only), ("spend_more", true));
    assert!(request.what.starts_with("Go on with this answer past $0.10: it has cost $0.12 so far"), "{}", request.what);
    chat.answer_request(&session.id, &request.id, Said::No).unwrap();
    let said = going.await.unwrap().unwrap_err().to_string();
    assert!(said.contains("the most you set for one answer"), "{said}");

    // A yes holds for the rest of that answer: not asked again.
    let going = asked("a1");
    let request = waiting(&chat).await;
    chat.answer_request(&session.id, &request.id, Said::Once).unwrap();
    going.await.unwrap().unwrap();
    chat.within_ceiling(&session, "a1", &body, &stop).await.unwrap();
    assert!(chat.waiting_for(&session.id).is_none());
    // Another answer, under the ceiling, goes on unasked.
    chat.within_ceiling(&session, "a2", &body, &stop).await.unwrap();
    w.end().await;
}

/// A session on a paid model at the stand-in of OpenRouter, asked again quickly when that is busy.
async fn paid(w: &World) -> (Arc<Chat>, crate::providers::tests::Shared, Session) {
    let (base, seen) = crate::providers::tests::stand_ins().await;
    let providers = Arc::new(crate::providers::Providers::new(w.db.clone(), w.vault.clone(), w.settings.clone(), w.events.clone()).at(&base).trying_again_after(Duration::from_millis(200)));
    providers.add_account("openrouter", None, Some(crate::providers::tests::OPENROUTER_KEY)).unwrap();
    providers.choose("openrouter", "google/gemini-3.5-flash", true).await.unwrap();
    let chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_providers(providers));
    let session = chat.start(None, Some("openrouter/google/gemini-3.5-flash")).await.unwrap();
    (chat, seen, session)
}

#[tokio::test]
async fn a_busy_provider_is_waited_for_and_the_window_can_say_so() {
    use crate::chat::live::Phase;
    use crate::providers::tests::Goes;
    let mut w = world("busy-provider");
    let (chat, seen, session) = paid(&w).await;
    w.chat = chat;
    let mut ear = w.events.listen();
    seen.lock().unwrap().goes.push_back(Goes::Refused(429, None));
    w.chat.say(&session.id, "Where is Rome?").unwrap();
    let note = loop {
        let e = tokio::time::timeout(Duration::from_secs(5), ear.recv()).await.expect("the windows are told").unwrap();
        if e.kind == "message.phase" && e.data["phase"] == "retrying" {
            break e.data["note"].as_str().unwrap().to_string();
        }
    };
    assert!(note.contains("OpenRouter is too busy"), "{note}");
    assert_eq!(w.chat.unfinished(&session.id).map(|now| (now.phase, now.note)), Some((Phase::Retrying, Some(note))));
    let answer = w.answered(&session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", "Rome is in Italy."));

    // Stopped while it waits: over at once.
    seen.lock().unwrap().goes.push_back(Goes::Refused(429, Some("40")));
    w.chat.say(&session.id, "And Milan?").unwrap();
    for _ in 0..500 {
        if w.chat.unfinished(&session.id).is_some_and(|now| now.phase == Phase::Retrying) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let from = std::time::Instant::now();
    assert!(w.chat.stop(&session.id));
    assert_eq!(w.answered(&session.id).await.state, "stopped");
    assert!(from.elapsed() < Duration::from_secs(1), "{:?}", from.elapsed());
    w.end().await;
}

#[tokio::test]
async fn what_an_answer_that_broke_off_cost_is_shown_on_it() {
    use crate::providers::tests::Goes;
    let mut w = world("broke-off-cost");
    let (chat, seen, session) = paid(&w).await;
    w.chat = chat;
    seen.lock().unwrap().goes.push_back(Goes::BreaksAfter(2));
    w.chat.say(&session.id, "Where is Rome?").unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.trim_end()), ("failed", "Rome is"));
    let timings = answer.timings.expect("what it cost is on it");
    assert!(timings.cost_usd.is_some_and(|cost| cost > 0.0) && timings.written > 0, "{timings:?}");
    w.end().await;
}

/// OpenRouter says what an answer that was stopped really cost a moment after it: the answer shows that then, and the
/// window is told.
#[tokio::test]
async fn an_answer_shows_what_it_really_cost_once_its_provider_says_it() {
    use crate::providers::tests::Goes;
    let mut w = world("cost-put-right");
    let (chat, seen, session) = paid(&w).await;
    w.chat = chat;
    let mut events = w.events.listen();
    seen.lock().unwrap().goes.push_back(Goes::BreaksAfter(2));
    w.chat.say(&session.id, "Where is Rome?").unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!(answer.timings.and_then(|t| t.cost_exact), Some(false), "counted here at first");
    let told = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let e = events.recv().await.unwrap();
            if e.kind == "message.cost" {
                return e;
            }
        }
    })
    .await
    .expect("the window is told");
    assert_eq!((told.subject.as_deref(), &told.data), (Some(session.id.as_str()), &json!({ "message": answer.id, "cost_usd": 0.0042, "cost_exact": true })));
    let timings = w.sessions.message(&answer.id).unwrap().timings.unwrap();
    assert_eq!((timings.cost_usd, timings.cost_exact), (Some(0.0042), Some(true)));
    w.end().await;
}
