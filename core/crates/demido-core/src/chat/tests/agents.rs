//! Agents (DECISIONS O16 to O24), against the stand-in runtime: a copying task done on a fresh context, the person's
//! own model for a task loaded beside the session's, and who chose said on each task.

use super::*;
use crate::engine::Chooses;

const NONE: &str = r#"{"tool": "none", "args": {}}"#;

/// Waits a little for something, or fails: never for ever.
async fn until(what: &str, test: &dyn Fn() -> bool) {
    for _ in 0..500 {
        if test() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not come");
}

/// The request a task was done with: the last one whose last words ask for that task.
fn asked_for(w: &World, task: &str) -> Value {
    w.stand.asked.lock().unwrap().iter().rev().find(|r| r["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["content"].as_str()).is_some_and(|c| c.contains(task))).cloned().expect("asked")
}

fn holds(request: &Value, words: &str) -> bool {
    request["messages"].as_array().unwrap().iter().any(|m| m["content"].as_str().is_some_and(|c| c.contains(words)))
}

#[tokio::test]
async fn copying_work_is_done_on_a_fresh_context_and_the_persons_model_for_a_task_is_loaded_beside() {
    let w = world("agents");
    w.settings.set("tools.use", json!(true)).unwrap();
    // No trials here: they have tests of their own. The session's model does what nobody chose.
    w.settings.set("agents.choose", json!("never")).unwrap();
    w.settings.set("agents.fastForCopying", json!("off")).unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.engine.load("small").await.unwrap();
    w.stand.replies.lock().unwrap().push_back("Herons stand still to fish.".into());
    w.chat.say(&session.id, "Tell me something about herons.").unwrap();
    w.answered(&session.id).await;

    // A plan of three: the second is copying work, the others thinking.
    w.stand.decisions.lock().unwrap().extend([r#"{"steps": ["Pick the birds to count", "Sort the counts by size", "Say which is largest"]}"#, NONE, NONE, NONE].map(String::from));
    w.stand.kinds.lock().unwrap().extend(["thinking", "copying", "thinking"].map(String::from));
    w.stand.replies.lock().unwrap().extend(["Herons and egrets.", "12, 7, 3", "Herons.", "Herons are the most."].map(String::from));
    w.chat.say_with(&session.id, "Count the birds by the lake: herons 12, egrets 7, ducks 3. Sort them and say which is largest.", true).unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!(answer.state, "done");
    let tasks = w.sessions.tasks_of(&answer.id).unwrap();
    type How<'a> = (Option<&'a str>, Option<&'a str>, bool, Option<&'a str>);
    let how: Vec<How> = tasks.iter().map(|t| (t.kind.as_deref(), t.chosen_by.as_deref(), t.fresh, t.model.as_deref())).collect();
    assert_eq!(how, [(Some("thinking"), Some("session"), false, None), (Some("copying"), Some("session"), true, None), (Some("thinking"), Some("session"), false, None)]);
    // The copying task was asked without the conversation before it; the others with it.
    let fresh = asked_for(&w, "Do task 2 only");
    assert!(!holds(&fresh, "Herons stand still to fish."), "{fresh}");
    assert!(holds(&fresh, "Count the birds by the lake") && holds(&fresh, "Herons and egrets."), "the request, the plan and the results so far");
    assert!(holds(&asked_for(&w, "Do task 3 only"), "Herons stand still to fish."));
    // With freshness off, it keeps the conversation too.
    w.settings.set("agents.freshContext", json!(false)).unwrap();

    // The person's own model for one task, in the plan they say yes to: loaded beside the session's, where it fits.
    w.stand.needs_mb.lock().unwrap().extend([("small".to_string(), 2_000), ("big".to_string(), 3_000)]);
    w.stand.decisions.lock().unwrap().extend([r#"{"steps": ["Write the numbers out", "Read them back"]}"#, NONE, NONE].map(String::from));
    w.stand.kinds.lock().unwrap().extend(["copying", "thinking"].map(String::from));
    w.stand.replies.lock().unwrap().extend(["twelve, seven, three", "Read.", "Done."].map(String::from));
    let turn = w.chat.say_watched(&session.id, "Write the counts out in words.", true, true, &[]).unwrap();
    until("the plan", &|| w.chat.plan_waiting(&session.id).is_some()).await;
    assert!(w.chat.answer_plan(&session.id, Some(vec!["Write the numbers out".into(), "Read them back".into()]), Some(vec![Some("big".into()), None])).is_ok());
    let answer = w.answered(&session.id).await;
    assert_eq!(answer.id, turn.answer.id);
    let tasks = w.sessions.tasks_of(&answer.id).unwrap();
    assert_eq!((tasks[0].model.as_deref(), tasks[0].chosen_by.as_deref(), tasks[0].fresh), (Some("big"), Some("person"), false), "{:?}", tasks[0].note);
    assert_eq!(tasks[0].note.as_deref(), Some("big was loaded beside small."));
    assert_eq!(asked_for(&w, "Do task 1 only")["model"], "big", "the task was asked of the person's model");
    assert_eq!((tasks[1].model.as_deref(), tasks[1].chosen_by.as_deref()), (None, Some("session")));
    assert_eq!(asked_for(&w, "Do task 2 only")["model"], "small");

    // Where it does not fit beside: swapped when both loads are quick, then the session's made ready again; given
    // back to the session's model when a swap would take longer than the person allows.
    w.engine.unload("big", "test").await.unwrap();
    w.stand.needs_mb.lock().unwrap().insert("big".into(), 11_000);
    for (at_most, swapped) in [(30, true), (0, false)] {
        // The stand-in does not make room as the real runtime does: it is made here.
        let _ = w.engine.unload("big", "test").await;
        w.settings.set("agents.swapAtMost", json!(at_most)).unwrap();
        w.stand.decisions.lock().unwrap().extend([r#"{"steps": ["Write it out", "Read it back"]}"#, NONE, NONE].map(String::from));
        w.stand.kinds.lock().unwrap().extend(["copying", "thinking"].map(String::from));
        w.stand.replies.lock().unwrap().extend(["twelve", "Read.", "Done."].map(String::from));
        w.chat.say_watched(&session.id, "Write twelve out.", true, true, &[]).unwrap();
        until("the plan", &|| w.chat.plan_waiting(&session.id).is_some()).await;
        w.chat.answer_plan(&session.id, Some(vec!["Write it out".into(), "Read it back".into()]), Some(vec![Some("big".into()), None])).unwrap();
        let answer = w.answered(&session.id).await;
        assert_eq!(answer.state, "done");
        let task = &w.sessions.tasks_of(&answer.id).unwrap()[0];
        let note = task.note.clone().unwrap_or_default();
        if swapped {
            assert_eq!(task.model.as_deref(), Some("big"), "{note}");
            assert!(note.starts_with("big did not fit beside small: they were swapped"), "{note}");
        } else {
            assert_eq!(task.model, None);
            assert!(note.contains("swapping them would take about") && note.ends_with("small did it."), "{note}");
        }
        assert_eq!(asked_for(&w, "Do task 2 only")["model"], "small", "the session's model is ready again for what follows");
    }
    w.end().await;
}

#[tokio::test]
async fn the_roster_tells_each_model_in_plain_words_and_a_model_tried_at_choosing_is_kept_with_its_score() {
    let w = world("agents-roster");
    let roster = w.chat.roster().await.unwrap();
    assert_eq!(roster.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["small", "big"], "quickest first: by size, before speeds are known");
    assert!(roster[0].label.starts_with("the fastest") && roster[1].label.starts_with("the most careful"));
    // The person's list holds them to it.
    w.settings.set("agents.models", json!("big")).unwrap();
    assert_eq!(w.chat.roster().await.unwrap().len(), 1);
    // A trial at choosing: here the stand-in answers every question with no model, so it chooses nothing right.
    let tried = w.chat.try_choosing("small", &std::sync::atomic::AtomicBool::new(false)).await.unwrap();
    assert_eq!((tried.listed, tried.moved, tried.of, tried.passed()), (0, 0, 18, false));
    assert_eq!(w.engine.chooses("small"), Some(tried));
    // At copying: it answers "the answer" to everything, which is right for none of the ten.
    w.stand.reply.lock().unwrap().clone_from(&"the answer".to_string());
    assert_eq!(w.chat.try_copying("small", &std::sync::atomic::AtomicBool::new(false)).await.unwrap(), (0, 10));
    assert_eq!(w.engine.copies("small"), Some((0, 10)));
    w.end().await;
}

#[tokio::test]
async fn a_models_choice_of_another_for_copying_work_is_held_to_the_copying_trial() {
    let w = world("agents-choice");
    w.settings.set("tools.use", json!(true)).unwrap();
    // The session's model passed its trial at choosing; both were tried at copying, the fast one doing worse.
    w.engine.keep_chooses("big", Chooses { listed: 17, moved: 17, of: 18, tried_at: 0 }).unwrap();
    w.engine.keep_copies("big", 9, 10).unwrap();
    w.engine.keep_copies("small", 5, 10).unwrap();
    w.stand.needs_mb.lock().unwrap().extend([("small".to_string(), 2_000), ("big".to_string(), 3_000)]);
    let session = w.chat.start(None, Some("big")).await.unwrap();
    w.engine.load("big").await.unwrap();
    for (small_copies, given) in [(5, false), (9, true)] {
        w.engine.keep_copies("small", small_copies, 10).unwrap();
        w.stand.decisions.lock().unwrap().extend([r#"{"steps": ["Sort the words", "Say which is first"]}"#, r#"{"model": "small"}"#, NONE, NONE].map(String::from));
        w.stand.kinds.lock().unwrap().extend(["copying", "thinking"].map(String::from));
        w.stand.replies.lock().unwrap().extend(["ant\nbee", "ant.", "Ant comes first."].map(String::from));
        w.chat.say_with(&session.id, "Sort bee, ant and say which is first.", true).unwrap();
        let answer = w.answered(&session.id).await;
        assert_eq!(answer.state, "done");
        let task = &w.sessions.tasks_of(&answer.id).unwrap()[0];
        let note = task.note.clone().unwrap_or_default();
        if given {
            assert_eq!((task.model.as_deref(), task.chosen_by.as_deref()), (Some("small"), Some("model")), "{note}");
            assert_eq!(asked_for(&w, "Do task 1 only")["model"], "small");
        } else {
            assert_eq!((task.model.as_deref(), task.chosen_by.as_deref()), (None, Some("session")));
            assert_eq!(note, "big chose small, but on its trial it got 5 of 10 copying tasks right, big 9: big did it.");
            assert_eq!(asked_for(&w, "Do task 1 only")["model"], "big");
        }
        let _ = w.engine.unload("small", "test").await;
    }
    w.end().await;
}

/// A task done again (DECISIONS L33): only it, with the person's word about what was wrong; the answer written anew.
#[tokio::test]
async fn a_task_is_done_again_by_itself_with_the_persons_word_and_the_answer_is_written_anew() {
    let w = world("task-again");
    w.settings.set("tools.use", json!(true)).unwrap();
    w.settings.set("agents.choose", json!("never")).unwrap();
    w.settings.set("agents.fastForCopying", json!("off")).unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.stand.decisions.lock().unwrap().extend([r#"{"steps": ["Count the herons", "Count the egrets"]}"#, NONE, NONE].map(String::from));
    w.stand.replies.lock().unwrap().extend(["12 herons.", "3 egrets.", "12 herons and 3 egrets."].map(String::from));
    w.chat.say_with(&session.id, "Count the herons and the egrets in my notes: herons 12, egrets 7.", true).unwrap();
    let answer = w.answered(&session.id).await;
    let tasks = w.sessions.tasks_of(&answer.id).unwrap();
    let asked_before = w.stand.asked.lock().unwrap().len();

    // The second gave the wrong count: done again, by itself, with the person's word.
    w.stand.decisions.lock().unwrap().push_back(NONE.into());
    w.stand.replies.lock().unwrap().extend(["7 egrets.", "12 herons and 7 egrets."].map(String::from));
    let again = w.chat.task_again(&session.id, &tasks[1].id, "The notes say 7 egrets, not 3.").unwrap();
    // The words it had stay in the store until there are others: nothing is lost if none come.
    assert_eq!((again.id.as_str(), again.state.as_str(), again.content.as_str()), (answer.id.as_str(), "answering", "12 herons and 3 egrets."));
    assert!(matches!(w.chat.task_again(&session.id, &tasks[1].id, ""), Err(Error::Busy(_))), "one at a time");
    let rewritten = w.answered(&session.id).await;
    assert_eq!((rewritten.id.as_str(), rewritten.content.as_str(), rewritten.state.as_str()), (answer.id.as_str(), "12 herons and 7 egrets.", "done"));
    let after = w.sessions.tasks_of(&answer.id).unwrap();
    assert_eq!((after[0].result.as_deref(), after[1].result.as_deref()), (Some("12 herons."), Some("7 egrets.")));
    // Only the task in question was asked of the model again, with the person's word; the first was not done again.
    let asked = w.stand.asked.lock().unwrap()[asked_before..].to_vec();
    let redo = asked.iter().find(|r| holds(r, "Do task 2 only")).expect("task 2 asked again");
    assert!(holds(redo, "The notes say 7 egrets, not 3."), "{redo}");
    assert!(!asked.iter().any(|r| holds(r, "Do task 1 only")), "task 1 is not done again");
    assert_eq!(w.sessions.messages(&session.id).unwrap().len(), 2, "no new message: the same answer, written anew");

    // Only a task of the last answer.
    w.stand.replies.lock().unwrap().push_back("Fine.".into());
    w.chat.say(&session.id, "Thanks.").unwrap();
    w.answered(&session.id).await;
    assert!(matches!(w.chat.task_again(&session.id, &tasks[0].id, ""), Err(Error::Invalid(_))));
    w.end().await;
}
