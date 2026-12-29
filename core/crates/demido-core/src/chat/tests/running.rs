//! Answers while they are being written: what is kept of one that breaks off, how it is stopped wherever it waits, and
//! what a window that opens in the middle of it is given.

use super::*;
use crate::chat::live::Phase;
use crate::engine::stand_in::Goes;
use crate::permissions::Said;

/// Every answer in these tests, unless a test says otherwise: eleven words.
const ANSWER: &str = "Red, blue and yellow are the three primary colours of paint.";

/// Waits until something is so, for a few seconds.
async fn until(what: &str, so: impl Fn() -> bool) {
    for _ in 0..500 {
        if so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

fn phase(w: &World, session_id: &str) -> Option<Phase> {
    w.chat.unfinished(session_id).map(|now| now.phase)
}

/// Waits until some of the answer is written.
async fn words(w: &World, session_id: &str) {
    until("some words are written", || w.chat.unfinished(session_id).is_some_and(|now| !now.text.is_empty())).await;
}

/// Stops the answer in a session, which must be over within a second; gives back its message.
async fn stopped_at_once(w: &World, session_id: &str) -> Message {
    let from = std::time::Instant::now();
    assert!(w.chat.stop(session_id));
    let answer = w.answered(session_id).await;
    assert!(from.elapsed() < Duration::from_secs(1), "the stop took {:?}", from.elapsed());
    answer
}

fn last_asked(w: &World) -> Value {
    w.stand.asked.lock().unwrap().last().cloned().unwrap()
}

#[tokio::test]
async fn what_was_written_of_an_answer_that_breaks_off_is_kept() {
    let w = world("breaks-off");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    for goes in [Goes::EndsAfter(4), Goes::BreaksAfter(4), Goes::ErrorAfter(4)] {
        w.stand.word_every_ms.store(20, Ordering::Relaxed);
        w.stand.goes.lock().unwrap().push_back(goes);
        let answer = turn(&w, &session.id, "Name three primary colours.").await;
        assert_eq!((answer.state.as_str(), answer.content.trim_end()), ("failed", "Red, blue and yellow"), "{goes:?}");
        assert!(answer.problem.is_some_and(|why| !why.is_empty()), "{goes:?}");
        // The session goes on, and the model is given what there was of it.
        w.stand.word_every_ms.store(1, Ordering::Relaxed);
        assert_eq!(turn(&w, &session.id, "Go on.").await.state, "done");
        assert!(last_asked(&w)["messages"].as_array().unwrap().iter().any(|m| m["role"] == "assistant" && m["content"].as_str().unwrap().trim_end() == "Red, blue and yellow"));
    }
    assert_eq!(kinds(&w.events).iter().filter(|k| *k == "message.failed").count(), 3);
    w.end().await;
}

/// A model that stops writing in the middle, and says nothing of it: the person's stop is heard, and what there was stays.
#[tokio::test]
async fn an_answer_that_hangs_is_stopped_and_what_was_written_is_kept() {
    let w = world("hangs");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.stand.goes.lock().unwrap().push_back(Goes::HangsAfter(4));
    let turn = w.chat.say(&session.id, "Name three primary colours.").unwrap();
    until("four words are written", || w.chat.unfinished(&session.id).is_some_and(|now| now.text.trim_end() == "Red, blue and yellow")).await;
    // As a window that opens now is given it, name for name: the window is built on these.
    let now = serde_json::to_value(w.chat.unfinished(&session.id).unwrap()).unwrap();
    let text = "Red, blue and yellow ";
    assert_eq!(now, json!({ "message": turn.answer.id, "text": text, "text_length": text.len(), "thought": "", "thought_length": 0, "phase": "writing", "note": null }));
    let answer = stopped_at_once(&w, &session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.trim_end()), ("stopped", "Red, blue and yellow"));
    w.end().await;
}

#[tokio::test]
async fn an_answer_the_model_had_no_room_for_is_not_said_to_be_whole() {
    let w = world("no-room");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.stand.goes.lock().unwrap().extend([Goes::NoRoomAfter(4), Goes::NoRoomAfter(0)]);
    // Half of it: kept, with a word on how to get the rest.
    let half = turn(&w, &session.id, "Name three primary colours.").await;
    assert_eq!((half.state.as_str(), half.content.trim_end()), ("done", "Red, blue and yellow"));
    assert!(half.problem.is_some_and(|why| why.contains("Go on")));
    // Nothing of it is no answer.
    let none = turn(&w, &session.id, "Again?").await;
    assert_eq!((none.state.as_str(), none.content.as_str()), ("failed", ""));
    assert!(none.problem.is_some());
    // And one that says nothing at all, and ends well, is no answer either.
    w.stand.replies.lock().unwrap().push_back(String::new());
    let silent = turn(&w, &session.id, "Again?").await;
    assert_eq!(silent.state, "failed");
    assert!(silent.problem.is_some());
    assert!(turn(&w, &session.id, "Again?").await.problem.is_none());
    w.end().await;
}

#[tokio::test]
async fn a_window_that_opens_in_the_middle_can_follow_an_answer_that_comes_a_byte_at_a_time() {
    let w = world("bytes");
    let whole = "Città, perché no? 👋🏽 Così: 中文, ελληνικά and a plain end.";
    *w.stand.reply.lock().unwrap() = whole.into();
    w.stand.a_byte_at_a_time.store(true, Ordering::Relaxed);
    w.stand.word_every_ms.store(60, Ordering::Relaxed);
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&session.id, "Say something.").unwrap();
    words(&w, &session.id).await;
    // It opens now: it is given what there is, and hears what follows.
    let mut ear = w.events.listen();
    let now = w.chat.unfinished(&session.id).unwrap();
    assert_eq!((now.phase, now.text_length), (Phase::Writing, now.text.encode_utf16().count()));
    assert!(whole.starts_with(&now.text) && now.text.len() < whole.len());
    let answer = w.answered(&session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", whole), "no letter was broken where the bytes were cut");
    let mut have: Vec<u16> = now.text.encode_utf16().collect();
    while let Ok(e) = ear.try_recv() {
        if e.kind == "message.delta" {
            assert_eq!(e.data["message"], now.message.as_str());
            let at = e.data["text_at"].as_u64().unwrap() as usize;
            assert!(at <= have.len(), "nothing is missing before it");
            have.truncate(at);
            have.extend(e.data["text"].as_str().unwrap().encode_utf16());
        }
    }
    assert_eq!(String::from_utf16(&have).unwrap(), whole);
    assert!(w.chat.unfinished(&session.id).is_none());
    w.end().await;
}

#[tokio::test]
async fn an_answer_let_go_of_in_any_way_is_stored_and_its_session_is_free() {
    let w = world("let-go");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let place = w.chat.take_place(&session.id).unwrap();
    let (_, answer, _) = w.sessions.begin(&session.id, None, "A question", &[], "small").unwrap();
    place.live.writes(&answer.id);
    place.live.think("Let me see.", |_| ());
    place.live.write("Half an ans", |_| true, |_| ());
    assert!(matches!(w.chat.say(&session.id, "Another"), Err(Error::Busy(_))));
    // The task that wrote it panics.
    let died = tokio::spawn(async move {
        let _place = place;
        panic!("a fault of Demido's own, made for this test");
    })
    .await;
    assert!(died.is_err());
    let kept = w.sessions.message(&answer.id).unwrap();
    assert_eq!((kept.state.as_str(), kept.content.as_str(), kept.thought.as_deref()), ("failed", "Half an ans", Some("Let me see.")));
    assert!(kinds(&w.events).contains(&"message.failed".to_string()), "and the windows are told");
    assert!(!w.chat.answering(&session.id));
    assert_eq!(turn(&w, &session.id, "Another").await.state, "done");
    w.end().await;
}

#[tokio::test]
async fn closing_demido_stores_what_was_written() {
    let w = world("closing");
    w.stand.word_every_ms.store(40, Ordering::Relaxed);
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&session.id, "Name three primary colours.").unwrap();
    words(&w, &session.id).await;
    w.chat.close(Duration::from_secs(3)).await;
    let kept = w.sessions.messages(&session.id).unwrap().pop().unwrap();
    assert_eq!((kept.state.as_str(), kept.problem.as_deref()), ("stopped", Some("Demido was stopped while this was being written.")));
    assert!(!kept.content.is_empty() && ANSWER.starts_with(&kept.content), "{:?}", kept.content);
    assert!(matches!(w.chat.say(&session.id, "And more?"), Err(Error::Busy(_))), "nothing new is begun");
    w.end().await;
}

#[tokio::test]
async fn the_door_is_shut_for_an_update_only_when_nobody_is_answered_and_opens_again() {
    let w = world("door");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let place = w.chat.take_place(&session.id).unwrap();
    assert!(!w.chat.shut_when_idle(), "it is being answered");
    drop(place);
    // A look that found somebody shut nothing.
    assert_eq!(turn(&w, &session.id, "A question").await.state, "done");
    assert!(w.chat.shut_when_idle());
    assert!(matches!(w.chat.say(&session.id, "Another"), Err(Error::Busy(_))), "nothing begins any more");
    // The server could not be started again: it goes on.
    w.chat.open_again();
    assert_eq!(turn(&w, &session.id, "Another").await.state, "done");
    w.end().await;
}

#[tokio::test]
async fn what_was_written_so_far_is_stored_now_and_then() {
    let w = world("so-far");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let place = w.chat.take_place(&session.id).unwrap();
    let (_, answer, _) = w.sessions.begin(&session.id, None, "A question", &[], "small").unwrap();
    place.live.writes(&answer.id);
    place.live.write("Half an ans", |_| true, |_| ());
    w.chat.save_so_far(&place.live);
    // A power cut now: the next start finds it, and says that it was cut.
    assert_eq!(w.sessions.message(&answer.id).unwrap().content, "Half an ans");
    // One that has ended is never written over by what was so far.
    w.sessions.finish(&answer.id, "The whole answer.", None, "done", None, None).unwrap();
    w.chat.save_so_far(&place.live);
    assert_eq!(w.sessions.message(&answer.id).unwrap().content, "The whole answer.");
    place.live.is_stored();
    drop(place);
    assert_eq!(w.sessions.message(&answer.id).unwrap().state, "done");
    w.end().await;
}

#[tokio::test]
async fn asking_again_takes_nothing_away_before_it_can_be_asked() {
    let w = world("again-safe");
    w.stand.sees.store(true, Ordering::Relaxed);
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let png = [&[0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &[7u8; 64]].concat();
    let picture = w.chat.keep_picture(&session.id, &png).unwrap();
    w.chat.say_watched(&session.id, "What is this?", false, true, std::slice::from_ref(&picture.id)).unwrap();
    w.answered(&session.id).await;
    turn(&w, &session.id, "And in short?").await;
    let before = w.sessions.messages(&session.id).unwrap();
    let same = |w: &World| {
        let now = w.sessions.messages(&session.id).unwrap();
        assert_eq!(now.iter().map(|m| (&m.id, &m.content)).collect::<Vec<_>>(), before.iter().map(|m| (&m.id, &m.content)).collect::<Vec<_>>());
    };
    // Its picture is gone.
    w.chat.forget_pictures(&session.id);
    assert!(w.chat.again(&session.id, &before[0].id, None, false).is_err());
    same(&w);
    assert!(!w.chat.answering(&session.id), "and the session is free");
    // Its model is gone.
    std::fs::remove_file(w.home.join("models/small.gguf")).unwrap();
    assert!(w.chat.again(&session.id, &before[2].id, None, false).is_err());
    same(&w);
    w.end().await;
}

#[tokio::test]
async fn a_stop_is_heard_while_the_model_loads_and_while_the_question_waits() {
    let w = world("stop-waiting");
    w.stand.load_ms.store(4_000, Ordering::Relaxed);
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&session.id, "Name three primary colours.").unwrap();
    until("the model is loading", || phase(&w, &session.id) == Some(Phase::Loading)).await;
    let answer = stopped_at_once(&w, &session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str(), answer.problem), ("stopped", "", None));
    assert!(w.stand.asked.lock().unwrap().is_empty(), "the model was asked nothing");
    // Nor does it load on for nobody: the card is free again.
    until("the model is unloaded", || w.stand.state("small") == "unloaded").await;

    // The question waits behind another: the runtime has not begun, and says nothing.
    w.stand.load_ms.store(10, Ordering::Relaxed);
    let other = w.chat.start(None, Some("big")).await.unwrap();
    w.stand.goes.lock().unwrap().push_back(Goes::NeverBegins);
    w.chat.say(&other.id, "Name three primary colours.").unwrap();
    until("the question is with the model", || !w.stand.asked.lock().unwrap().is_empty()).await;
    assert_eq!(phase(&w, &other.id), Some(Phase::Waiting));
    assert_eq!(stopped_at_once(&w, &other.id).await.state, "stopped");
    // What is said next is answered as ever.
    assert_eq!(turn(&w, &other.id, "Name them now.").await.state, "done");
    w.end().await;
}

/// Someone else waits for the same model: a stop in one session is no stop in the other. Unloaded on the Models screen,
/// it is ended for both, and each says why there is no answer.
#[tokio::test]
async fn two_sessions_wait_for_one_model_and_each_is_told_what_became_of_it() {
    let w = world("two-wait");
    w.stand.load_ms.store(1_500, Ordering::Relaxed);
    let (one, two) = (w.chat.start(None, Some("small")).await.unwrap(), w.chat.start(None, Some("small")).await.unwrap());
    for session in [&one, &two] {
        w.chat.say(&session.id, "Name three primary colours.").unwrap();
        until("the model is loading", || phase(&w, &session.id) == Some(Phase::Loading)).await;
    }
    assert_eq!(stopped_at_once(&w, &one.id).await.state, "stopped");
    assert_eq!(w.stand.state("small"), "loading");
    let answer = w.answered(&two.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", ANSWER));
    assert_eq!(w.stand.loads_asked.load(Ordering::Relaxed), 1);

    w.engine.unload("small", "asked").await.unwrap();
    for session in [&one, &two] {
        w.chat.say(&session.id, "And three more?").unwrap();
        until("the model is loading", || phase(&w, &session.id) == Some(Phase::Loading)).await;
    }
    w.engine.unload("small", "asked").await.unwrap();
    for session in [&one, &two] {
        let answer = w.answered(&session.id).await;
        assert_eq!((answer.state.as_str(), answer.content.as_str()), ("failed", ""));
        assert!(answer.problem.as_deref().is_some_and(|why| why.contains("was unloaded while it was being loaded")), "{:?}", answer.problem);
    }
    assert_eq!((w.stand.state("small").as_str(), w.stand.loads_asked.load(Ordering::Relaxed)), ("unloaded", 2), "and it is not loaded again by itself");
    w.end().await;
}

#[tokio::test]
async fn making_a_conversation_shorter_can_be_stopped_and_what_is_sent_meanwhile_waits() {
    let w = world("stop-shorter");
    let session = w.chat.start(None, Some("small")).await.unwrap();
    for text in ["My name is Ada.", "I live in Turin.", "What do I like?"] {
        turn(&w, &session.id, text).await;
    }
    let mut ear = w.events.listen();
    let shorten = || {
        let (chat, id) = (w.chat.clone(), session.id.clone());
        tokio::spawn(async move { chat.compact(&id, "asked").await })
    };
    w.stand.goes.lock().unwrap().push_back(Goes::NeverBegins);
    let asked_before = w.stand.asked.lock().unwrap().len();
    let going = shorten();
    until("the account is asked for", || w.stand.asked.lock().unwrap().len() > asked_before).await;
    assert!(w.chat.answering(&session.id));
    assert!(matches!(w.chat.say(&session.id, "Hello?"), Err(Error::Busy(_))), "it would be in neither the account nor what follows it");
    assert!(w.chat.stop(&session.id));
    let ended = tokio::time::timeout(Duration::from_secs(1), going).await.expect("the stop was heard").unwrap();
    assert!(matches!(ended, Err(Error::Stopped(_))), "{ended:?}");
    assert!(w.sessions.summaries(&session.id).unwrap().is_empty());
    assert!(!w.chat.answering(&session.id));
    // The windows were told that it began, and that it is over.
    let mut told = Vec::new();
    while let Ok(e) = ear.try_recv() {
        if e.kind.starts_with("session.compact") {
            told.push((e.kind, e.data["problem"].is_string()));
        }
    }
    assert_eq!(told, [("session.compacting".to_string(), false), ("session.compacted".to_string(), true)]);

    // Sent while it is made shorter, a message waits, and is said once that is done.
    w.stand.word_every_ms.store(30, Ordering::Relaxed);
    w.stand.replies.lock().unwrap().push_back("Ada lives in Turin and asked what she likes.".into());
    let going = shorten();
    until("it is being made shorter", || w.chat.answering(&session.id)).await;
    w.chat.queue(&session.id, "And where do I live?", false, &[]).unwrap();
    going.await.unwrap().unwrap();
    let all = settled(&w, &session.id, 8).await;
    assert_eq!((all[6].content.as_str(), all[7].state.as_str()), ("And where do I live?", "done"));
    assert!(last_asked(&w)["messages"][0]["content"].as_str().unwrap().ends_with("Ada lives in Turin and asked what she likes."));

    // An account that was cut short stands for nothing: the conversation stays as it is.
    w.stand.goes.lock().unwrap().push_back(Goes::NoRoomAfter(3));
    assert!(w.chat.compact(&session.id, "asked").await.is_err());
    assert_eq!(w.sessions.summaries(&session.id).unwrap().len(), 1);
    w.end().await;
}

#[tokio::test]
async fn a_stop_is_heard_while_an_answer_makes_room_for_itself() {
    let w = world("stop-auto");
    w.settings.set("context.compactAt", json!("1000")).unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    // Long answers, no word twice: it is an answer that takes the conversation past the size, so that the next question
    // finds it there.
    let long: String = (0..600).map(|n| format!("w{n} ")).collect();
    let mut n = 0;
    while w.chat.context_use(&session.id).unwrap().used <= 1000 {
        n += 1;
        assert!(n < 9, "the conversation never grew past the size");
        w.stand.replies.lock().unwrap().push_back(long.clone());
        turn(&w, &session.id, "Go on.").await;
    }
    let before = w.sessions.summaries(&session.id).unwrap().len();
    w.stand.goes.lock().unwrap().push_back(Goes::NeverBegins);
    let asked_before = w.stand.asked.lock().unwrap().len();
    w.chat.say(&session.id, "And now?").unwrap();
    until("the account is asked for", || w.stand.asked.lock().unwrap().len() > asked_before).await;
    assert_eq!(phase(&w, &session.id), Some(Phase::Shortening));
    let answer = stopped_at_once(&w, &session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("stopped", ""));
    assert_eq!(w.sessions.summaries(&session.id).unwrap().len(), before);
    assert_eq!(w.stand.asked.lock().unwrap().len(), asked_before + 1, "nothing more was asked after the stop");
    w.end().await;
}

#[tokio::test]
async fn a_thought_that_goes_round_is_ended_and_the_model_answers() {
    let w = world("round");
    let round = "I should look at the numbers again. ".repeat(200);
    *w.stand.thought.lock().unwrap() = round.clone();
    w.stand.word_every_ms.store(1, Ordering::Relaxed);
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.change(&session.id, None, None, Some("on")).await.unwrap();
    let answer = turn(&w, &session.id, "Name three primary colours.").await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", ANSWER));
    assert!(answer.problem.is_some_and(|why| why.contains("circles")), "and the person is told");
    assert!(answer.thought.is_some_and(|t| t.len() < round.len()));

    // A model that goes on all the same is stopped.
    w.stand.ends_thoughts.store(false, Ordering::Relaxed);
    let answer = turn(&w, &session.id, "Name three primary colours.").await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("stopped", ""));
    assert!(answer.problem.is_some_and(|why| why.contains("circles")));
    assert_eq!(answer.thought.as_deref().map(str::trim_end), Some("I should look at the numbers again."), "kept up to the first of the repeats");
    w.end().await;
}

#[tokio::test]
async fn a_thought_that_leaves_no_room_for_the_answer_is_ended() {
    let w = world("no-room-to-think");
    // Longer than all the room the model has, and never the same twice.
    let long: String = (0..9_000).map(|n| format!("w{n} ")).collect();
    *w.stand.thought.lock().unwrap() = long.clone();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let session = w.chat.change(&session.id, None, None, Some("on")).await.unwrap();
    // It hurries until the room is nearly full, and then writes slowly enough to hear that it is to end.
    let room = w.chat.room_to_think(&session).unwrap().unwrap() as usize;
    w.stand.hurries_for.store(room - 100, Ordering::Relaxed);
    w.stand.word_every_ms.store(20, Ordering::Relaxed);
    let answer = turn(&w, &session.id, "Name three primary colours.").await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", ANSWER));
    assert!(answer.problem.is_some_and(|why| why.contains("room")));
    assert!(answer.thought.is_some_and(|t| t.len() < long.len()));
    w.end().await;
}

/// A world whose model counts as unused after a tenth of a second, with a session that will ask before it reads a page.
async fn asks_first(name: &str) -> (World, Session) {
    let w = world_where(name, Some(Duration::from_millis(100)));
    w.settings.set("tools.use", json!(true)).unwrap();
    let folder = w.home.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("todo.txt"), "Buy stamps.\n").unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.set_folder(&session.id, Some(folder.to_str().unwrap())).unwrap();
    // At this level a change to a file is asked about first.
    w.chat.set_permission(&session.id, "cautious").unwrap();
    w.stand.decisions.lock().unwrap().push_back(r#"{"tool": "write_file", "args": {"path": "done.md", "content": "Stamps bought.\n"}}"#.into());
    (w, session)
}

async fn state_of(w: &World, model: &str) -> String {
    w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == model).unwrap().state
}

#[tokio::test]
async fn a_yes_that_comes_late_finds_its_model_unloaded_and_loads_it_again() {
    let (w, session) = asks_first("yes-late").await;
    w.chat.say(&session.id, "Note that the stamps are bought.").unwrap();
    until("the person is asked", || w.chat.waiting_for(&session.id).is_some()).await;
    assert_eq!(phase(&w, &session.id), Some(Phase::Asking));
    assert!(w.chat.models_in_use().is_empty(), "an answer that waits for the person uses no model");
    // The person is away for longer than an unused model stays.
    tokio::time::sleep(Duration::from_millis(250)).await;
    w.chat.keep_models_in_use().await;
    w.engine.look_after().await;
    assert_eq!(state_of(&w, "small").await, "unloaded");
    let request = w.chat.waiting_for(&session.id).unwrap();
    w.chat.answer_request(&session.id, &request.id, Said::Once).unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str(), answer.problem), ("done", ANSWER, None));
    assert!(w.home.join("work/done.md").is_file());
    w.end().await;
}

#[tokio::test]
async fn the_model_of_an_answer_at_work_stays_loaded_between_two_questions() {
    let w = world_where("at-work", Some(Duration::from_millis(100)));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    turn(&w, &session.id, "Hello.").await;
    // An answer whose tool takes its time: nothing is asked of the model meanwhile.
    let place = w.chat.take_place(&session.id).unwrap();
    place.live.asks("small");
    assert_eq!(w.chat.models_in_use(), ["small"]);
    tokio::time::sleep(Duration::from_millis(250)).await;
    w.chat.keep_models_in_use().await;
    w.engine.look_after().await;
    assert_eq!(state_of(&w, "small").await, "loaded");
    // Its model is elsewhere: it uses none here.
    place.live.asks("anthropic/claude-opus-5-5");
    assert!(w.chat.models_in_use().is_empty());
    drop(place);
    tokio::time::sleep(Duration::from_millis(250)).await;
    w.chat.keep_models_in_use().await;
    w.engine.look_after().await;
    assert_eq!(state_of(&w, "small").await, "unloaded");
    w.end().await;
}

#[tokio::test]
async fn what_the_tools_gave_counts_when_a_conversation_is_made_shorter() {
    let w = world("tools-count");
    w.settings.set("tools.use", json!(true)).unwrap();
    w.settings.set("context.compactAt", json!("1000")).unwrap();
    let folder = w.home.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    // About 1,500 tokens of it: more than the size by itself.
    let long: String = (0..220).map(|n| format!("Line {n} of the report, as it is.\n")).collect();
    std::fs::write(folder.join("report.txt"), &long).unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.set_folder(&session.id, Some(folder.to_str().unwrap())).unwrap();
    w.stand.decisions.lock().unwrap().push_back(r#"{"tool": "read_file", "args": {"path": "report.txt"}}"#.into());
    turn(&w, &session.id, "Read the report.").await;
    assert!(w.chat.context_use(&session.id).unwrap().used > 1000, "what the tool gave is most of the conversation");
    // The next question finds it too long. The answer that read the report is short, and what it read is not: it is
    // not one of the messages that stay word for word.
    w.stand.replies.lock().unwrap().push_back("The report has 220 lines.".into());
    turn(&w, &session.id, "Thanks.").await;
    let accounts = w.sessions.summaries(&session.id).unwrap();
    assert_eq!((accounts.len(), accounts[0].why.as_str()), (1, "auto"));
    let account = w.stand.asked.lock().unwrap().iter().find(|a| a["messages"][0]["content"] == ACCOUNT_ROLE).cloned().unwrap();
    assert!(account["messages"][1]["content"].as_str().unwrap().contains("read_file"), "the account is written knowing of it");
    assert!(!last_asked(&w)["messages"].to_string().contains("Line 200 of the report"), "it is no longer given word for word");
    assert!(w.chat.context_use(&session.id).unwrap().used < 1000);
    // And the conversation is not made shorter again and again for what is still in it.
    turn(&w, &session.id, "Good.").await;
    assert_eq!(w.sessions.summaries(&session.id).unwrap().len(), 1);
    w.end().await;
}
