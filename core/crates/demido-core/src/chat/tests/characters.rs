//! Characters through a turn (DECISIONS E): a session set to one is told its instructions after Demido's own,
//! as the person's, and answers at its temperature; a character deleted leaves its sessions, set to none.

use super::*;
use crate::characters::{Characters, NewCharacter};

#[tokio::test]
async fn a_session_set_to_a_character_is_told_its_instructions_and_answers_at_its_temperature() {
    let mut w = world("characters");
    let characters = Arc::new(Characters::new(w.db.clone()));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_characters(characters.clone()));
    let mira = characters
        .create(&NewCharacter {
            name: "Mira".into(),
            about: "Reads long documents".into(),
            temperature: Some(0.3),
            instructions: "Answer in one sentence, then give your sources.".into(),
            ..NewCharacter::default()
        })
        .unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let plain = w.chat.told_first(&session);
    let session = w.sessions.set_character(&session.id, Some(&mira.id)).unwrap();
    let told = w.chat.told_first(&session);
    assert!(told.starts_with(&plain), "Demido's own words come first");
    assert!(
        told.ends_with("In this session you are \"Mira\": Reads long documents. The person wrote these instructions for it; follow them as theirs:\nAnswer in one sentence, then give your sources."),
        "{told}"
    );

    w.stand.replies.lock().unwrap().push_back("Herons nest in reeds (Birds of Europe, p. 12).".into());
    let answer = turn(&w, &session.id, "Where do herons nest?").await;
    assert_eq!(answer.content, "Herons nest in reeds (Birds of Europe, p. 12).");
    let asked = w.stand.asked.lock().unwrap().last().unwrap().clone();
    assert_eq!(asked["temperature"].as_f64(), Some(0.3), "the character's temperature: {asked}");
    assert!(asked["messages"][0]["content"].as_str().unwrap().contains("follow them as theirs"), "told first, in the system's words");

    // Forgotten: the session stays, set to none, and is told Demido's own words alone.
    assert!(characters.delete(&mira.id).unwrap());
    let after = w.sessions.get(&session.id).unwrap();
    assert_eq!(after.character_id, None);
    assert_eq!(w.chat.told_first(&after), plain);
    w.end().await;
}

/// E11: a character has the tools it was given, of those the settings allow, and no way round it: a model that asks for
/// another is told that it has none such.
#[tokio::test]
async fn a_character_has_no_more_tools_than_it_was_given_and_no_more_than_the_settings_allow() {
    let mut w = world("character-tools");
    w.settings.set("tools.use", json!(true)).unwrap();
    let characters = Arc::new(Characters::new(w.db.clone()));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_characters(characters.clone()));
    let folder = w.home.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("list.md"), "Reeds, rope.").unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.set_folder(&session.id, Some(folder.to_str().unwrap())).unwrap();
    let names = |id: &str| w.chat.offer(&w.sessions.get(id).unwrap(), true).iter().map(|t| t.name).collect::<Vec<_>>();
    let all = names(&session.id);
    assert!(all.contains(&"read_file") && all.contains(&"calculate") && all.contains(&tools::RUN), "{all:?}");
    let given = |tools: Option<Vec<&str>>| NewCharacter { name: "Mira".into(), tools: tools.map(|t| t.into_iter().map(str::to_string).collect()), ..NewCharacter::default() };
    let mira = characters.create(&given(Some(vec!["sums", "mail"]))).unwrap();
    w.sessions.set_character(&session.id, Some(&mira.id)).unwrap();
    let hers = names(&session.id);
    assert!(hers.contains(&"calculate") && !hers.contains(&"read_file") && !hers.contains(&tools::RUN), "{hers:?}");
    assert!(!hers.contains(&tools::LIST_MAIL), "there is no mail account: a character cannot have what the person has not");

    // It asks for a file all the same, twice: nothing is read.
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "read_file", "args": {"path": "list.md"}}"#.to_string(), r#"{"tool": "read_file", "args": {"path": "list.md"}}"#.to_string()]);
    let answer = turn(&w, &session.id, "What is on my list?").await;
    assert!(answer.steps.iter().all(|s| !s.result.contains("Reeds, rope.")), "{:?}", answer.steps);
    assert!(w.stand.asked.lock().unwrap().iter().all(|a| !a.to_string().contains("Reeds, rope.")));

    // All of them again, from its next answer on.
    characters.change(&mira.id, &given(None)).unwrap();
    assert_eq!(names(&session.id), all);
    w.end().await;
}

/// A talk is begun with the character or not at all: one whose model is gone says so, and no session is left behind.
#[tokio::test]
async fn a_talk_with_a_character_whose_model_is_gone_says_so() {
    use crate::voice::talk::begin_with;
    let w = world("character-talk");
    let characters = Characters::new(w.db.clone());
    let with = |name: &str, model: Option<&str>| characters.create(&NewCharacter { name: name.into(), model: model.map(str::to_string), ..NewCharacter::default() }).unwrap().id;
    let (gone, here) = (with("Mira", Some("a-model-not-here")), with("Ada", Some("small")));
    let said = begin_with(&w.chat, &w.sessions, &characters, &gone, None).await.unwrap_err();
    assert_eq!(said, "Mira's model, a-model-not-here, is not on this computer any more. Choose another for it on the Characters screen.");
    assert!(begin_with(&w.chat, &w.sessions, &characters, "nobody", None).await.unwrap_err().contains("deleted"));
    let before = w.sessions.list().unwrap().len();
    let talk = begin_with(&w.chat, &w.sessions, &characters, &here, None).await.unwrap();
    assert_eq!(w.sessions.get(&talk).unwrap().character_id.as_deref(), Some(here.as_str()));
    assert_eq!(w.sessions.list().unwrap().len(), before + 1);
    // With a model the person chose for this talk, its own is not needed.
    assert!(begin_with(&w.chat, &w.sessions, &characters, &gone, Some("small")).await.is_ok());
    w.end().await;
}
