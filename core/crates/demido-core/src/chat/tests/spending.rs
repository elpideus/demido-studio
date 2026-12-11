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
