//! Sessions named and tagged by a model (DECISIONS S13).

use super::*;
use crate::chat::naming::{Naming, QUESTION};

fn named(title: &str, tags: &[&str]) -> String {
    json!({ "title": title, "tags": tags }).to_string()
}

/// Waits until `true`, or fails.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

fn told(w: &World) -> Vec<Value> {
    w.stand.asked.lock().unwrap().iter().filter(|b| b["response_format"]["schema"]["properties"]["title"].is_object()).cloned().collect()
}

#[tokio::test]
async fn a_session_is_named_once_after_its_first_answer_and_the_persons_words_stand() {
    let w = world("naming");
    w.settings.set("sessions.name", json!("local")).unwrap();
    *w.stand.reply.lock().unwrap() = "Bleed the radiator.".into();
    w.stand.decisions.lock().unwrap().push_back(named("\"cold radiator fix\"", &["Home", "repairs", "home"]));
    let s = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&s.id, "Why is my radiator cold at the top?").unwrap();
    w.answered(&s.id).await;
    until("named", || w.sessions.get(&s.id).unwrap().title_by.as_deref() == Some("model")).await;
    let now = w.sessions.get(&s.id).unwrap();
    assert_eq!((now.title.as_str(), now.tags.as_slice()), ("Cold radiator fix", &["home".to_string(), "repairs".into()][..]));
    // The beginning of the conversation, fenced, on a context of its own: nothing else of the session.
    let asked = told(&w).pop().unwrap();
    assert_eq!(asked["messages"].as_array().unwrap().len(), 2);
    let shown = asked["messages"][1]["content"].as_str().unwrap();
    assert!(shown.starts_with("<conversation>\nPerson: Why is my radiator cold at the top?\n\nModel: Bleed the radiator.\n</conversation>") && shown.ends_with(QUESTION));
    let told_of = w.events.after(0, 200).unwrap().into_iter().rfind(|e| e.kind == "session.changed").unwrap();
    assert_eq!((told_of.data["title"].as_str(), told_of.data["named_by"].as_str()), (Some("Cold radiator fix"), Some("small")));
    // Once: the next answer asks nothing more.
    w.chat.say(&s.id, "And at the bottom?").unwrap();
    w.answered(&s.id).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(told(&w).len(), 1);

    // The person's title and tags are never a model's to change; a tag in use is written as it is.
    let s = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.change(&s.id, Some("Mine"), None, None).await.unwrap();
    w.stand.decisions.lock().unwrap().push_back(named("Another name", &["repair"]));
    w.chat.say(&s.id, "The tap drips all night").unwrap();
    w.answered(&s.id).await;
    until("tagged", || !w.sessions.get(&s.id).unwrap().tags.is_empty()).await;
    let now = w.sessions.get(&s.id).unwrap();
    assert_eq!((now.title.as_str(), now.tags.as_slice(), now.title_by.as_deref()), ("Mine", &["repairs".to_string()][..], Some("person")));
    // Asked by the person, it is named whoever named it before.
    w.stand.decisions.lock().unwrap().push_back(named("Dripping tap", &["plumbing"]));
    let again = w.chat.name_now(&s.id).await.unwrap();
    assert_eq!((again.title.as_str(), again.tags.as_slice()), ("Dripping tap", &["plumbing".to_string()][..]));
    w.end().await;
}

#[tokio::test]
async fn naming_waits_for_something_to_name_and_for_a_free_model() {
    let w = world("naming-waits");
    w.settings.set("sessions.name", json!("local")).unwrap();
    let s = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&s.id, "hi").unwrap();
    w.answered(&s.id).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(told(&w).is_empty(), "\"hi\" says nothing of what it is about");
    assert_eq!(w.sessions.get(&s.id).unwrap().title, "hi");
    w.stand.decisions.lock().unwrap().push_back(named("Cheap flights", &["travel"]));
    w.chat.say(&s.id, "find cheap flights to Oslo").unwrap();
    w.answered(&s.id).await;
    until("named", || w.sessions.get(&s.id).unwrap().title == "Cheap flights").await;
    assert!(told(&w)[0]["messages"][1]["content"].as_str().unwrap().contains("Person: hi\nfind cheap flights to Oslo\n"));

    // It gives way to whatever is said anywhere, and is done after the next answer.
    let (a, b) = (w.chat.start(None, Some("small")).await.unwrap(), w.chat.start(None, Some("small")).await.unwrap());
    *w.stand.reply.lock().unwrap() = "Yes.".into();
    w.stand.word_every_ms.store(40, Ordering::Relaxed);
    w.stand.decisions.lock().unwrap().extend([named("A name that takes rather long to write out", &["late"]), named("Other things", &["other"]), named("Old maps", &["history"])]);
    w.chat.say(&a.id, "Tell me about old maps").unwrap();
    w.answered(&a.id).await;
    until("being named", || told(&w).len() == 2).await;
    w.chat.say(&b.id, "Something else entirely").unwrap();
    w.stand.word_every_ms.store(1, Ordering::Relaxed);
    w.answered(&b.id).await;
    until("the other named", || w.sessions.get(&b.id).unwrap().title == "Other things").await;
    assert_eq!(w.sessions.get(&a.id).unwrap().title, "Tell me about old maps", "it gave way");
    w.chat.say(&a.id, "And newer ones?").unwrap();
    w.answered(&a.id).await;
    until("named after the next", || w.sessions.get(&a.id).unwrap().title == "Old maps").await;
    w.settings.set("sessions.name", json!("never")).unwrap();
    let c = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&c.id, "A third thing to say").unwrap();
    w.answered(&c.id).await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!w.sessions.named(&c.id).unwrap().0, "never is never");

    // A session whose model is elsewhere is not sent back there for a name unless the person lets it.
    w.settings.set("sessions.name", json!("local")).unwrap();
    let there = w.sessions.create(None, "openrouter/some/model").unwrap();
    w.sessions.add(&there.id, "user", "Plan a week of dinners", "done", None).unwrap();
    w.sessions.add(&there.id, "assistant", "Monday: soup.", "done", Some("openrouter/some/model")).unwrap();
    w.stand.decisions.lock().unwrap().clear();
    w.stand.decisions.lock().unwrap().push_back(named("Week of dinners", &["cooking"]));
    assert!(w.chat.name_after(&there.id).await);
    assert_eq!(told(&w).last().unwrap()["model"], "small", "the one that is loaded here");
    w.end().await;
}

#[tokio::test]
async fn the_older_sessions_are_named_when_asked_and_their_own_titles_kept() {
    let w = world("naming-older");
    let old = |title: Option<&str>, said: &str| {
        let s = w.sessions.create(title, "small").unwrap();
        w.sessions.add(&s.id, "user", said, "done", None).unwrap();
        w.sessions.add(&s.id, "assistant", "Yes.", "done", Some("small")).unwrap();
        // As a session from before Demido kept who named it.
        w.db.with(|c| c.execute("UPDATE sessions SET title_by = NULL WHERE id = ?1", [&s.id])).unwrap();
        s.id
    };
    let mine = old(Some("My own words"), "Is a tomato a fruit?");
    let first = old(Some("Can bees see red light"), "Can bees see red light");
    let short = old(Some("ok"), "ok");
    assert_eq!(w.chat.naming_older().unwrap(), Naming { running: false, done: 0, of: 3 });
    // Newest first: "ok" is not asked about.
    w.stand.decisions.lock().unwrap().extend([named("What bees see", &["nature"]), named("Tomatoes", &["food"])]);
    assert!(w.chat.name_older().await.unwrap());
    assert!(!w.chat.name_older().await.unwrap(), "once at a time");
    until("all done", || !w.chat.naming_older().unwrap().running).await;
    let now = |id: &str| w.sessions.get(id).map(|s| (s.title, s.tags)).unwrap();
    assert_eq!(now(&first), ("What bees see".into(), vec!["nature".into()]));
    assert_eq!(now(&mine), ("My own words".into(), vec!["food".into()]), "a title the person gave is kept");
    assert_eq!(now(&short), ("ok".into(), vec![]));
    assert_eq!(w.chat.naming_older().unwrap().of, 0, "and none is asked about twice");
    assert_eq!(told(&w).last().unwrap()["model"], "small", "the model they talked to, not the first on the disk");
    w.end().await;
}
