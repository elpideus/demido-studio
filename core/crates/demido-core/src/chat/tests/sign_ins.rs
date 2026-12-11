//! The person's sets of sign-ins in a model's hands (DECISIONS Z19, Z20): a set the model names that does not exist is
//! refused at once, with the names there are, and the person is not asked about it; one that exists is asked for; the
//! one the session already uses changes nothing and asks nothing.

use super::*;

const NONE: &str = r#"{"tool": "none", "args": {}}"#;

#[tokio::test]
async fn a_set_of_sign_ins_that_does_not_exist_is_not_asked_about_and_one_that_does_is() {
    let w = world("sign-ins");
    w.settings.set("tools.use", json!(true)).unwrap();
    w.settings.set("web.use", json!(true)).unwrap();
    // A browser whose sets of sign-ins are real and whose program is never run here.
    let program = w.home.join("shell");
    std::fs::write(&program, "").unwrap();
    let browser =
        Arc::new(crate::browser::Browser::new(&w.home, Arc::new(crate::web::Web::new(None)), w.events.clone()).with_profiles(w.db.clone(), w.settings.clone()).for_a_test(program, Vec::new()));
    let chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_browser(browser.clone()));
    let session = chat.start(None, Some("small")).await.unwrap();
    // Private first, so that moving to Mine is a change.
    browser.use_profile(&session.id, crate::browser::profiles::PRIVATE).await.unwrap();
    let answered = async |chat: &Chat| {
        for _ in 0..500 {
            if !chat.answering(&session.id) {
                return w.sessions.messages(&session.id).unwrap().pop().unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the answer never ended");
    };

    // Named wrongly (seen: Qwen3 4B gave the tool's own name): refused, nobody asked.
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "use_sign_ins", "args": {"name": "use_sign_ins"}}"#, NONE].map(String::from));
    w.stand.replies.lock().unwrap().push_back("There is no such set.".into());
    chat.say(&session.id, "Use my sign-ins.").unwrap();
    let answer = answered(&chat).await;
    assert_eq!(answer.steps[0].state, "failed", "{:?}", answer.steps[0]);
    assert_eq!(answer.steps[0].result, "there is no set of sign-ins named \"use_sign_ins\"; there are: \"Mine\", \"Private\"");
    assert!(chat.waiting_for(&session.id).is_none());
    assert_eq!(browser.profile_of(&session.id), crate::browser::profiles::PRIVATE);

    // Named rightly: the person is asked (at Balanced), and says yes.
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "use_sign_ins", "args": {"name": "Mine"}}"#, NONE].map(String::from));
    w.stand.replies.lock().unwrap().push_back("Your sign-ins are in use.".into());
    chat.say(&session.id, "Use my sign-ins.").unwrap();
    let mut asked = None;
    for _ in 0..500 {
        asked = chat.waiting_for(&session.id);
        if asked.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let asked = asked.expect("the person is asked");
    assert_eq!(asked.tool, "use_sign_ins");
    chat.answer_request(&session.id, &asked.id, crate::permissions::Said::Once).unwrap();
    let answer = answered(&chat).await;
    assert_eq!(answer.steps[0].state, "done", "{:?}", answer.steps[0]);
    assert_eq!(browser.profile_of(&session.id), crate::browser::profiles::MINE);

    // The set it already uses (seen: Qwen3 4B, on a page that asked to sign in): nothing to change, nobody asked.
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "use_sign_ins", "args": {"name": "Mine"}}"#, NONE].map(String::from));
    w.stand.replies.lock().unwrap().push_back("Please sign in.".into());
    chat.say(&session.id, "Use my sign-ins.").unwrap();
    let answer = answered(&chat).await;
    assert_eq!(answer.steps[0].state, "done", "{:?}", answer.steps[0]);
    assert!(answer.steps[0].result.starts_with("This session's browser already uses the person's sign-ins in \"Mine\""), "{}", answer.steps[0].result);
    assert!(chat.waiting_for(&session.id).is_none());
    w.end().await;
}
