//! The person's notes as a model's memory (DECISIONS I11), against the stand-in model: written, searched, read,
//! added to, never replaced unread, and every change undone as a file's is.

use super::*;
use crate::places::Places;
use crate::vaults::Vaults;

#[tokio::test]
async fn a_model_keeps_notes_in_the_persons_vault_and_each_change_can_be_undone() {
    let mut w = world("notes-memory");
    w.settings.set("tools.use", json!(true)).unwrap();
    let vaults = Arc::new(Vaults::new(Arc::new(Places::new(w.db.clone(), &w.home)), w.events.clone(), w.home.join("deleted")));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_vaults(vaults.clone()));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let told = w.chat.tools_told(&session).unwrap();
    assert!(told.contains("- search_notes(words: text)") && told.contains("- write_note(note: text"), "{told}");
    let vault = w.home.join("vault");

    w.stand.decisions.lock().unwrap().extend([
        r##"{"tool": "write_note", "args": {"note": "Ideas", "text": "# Ideas\nA garden by the [[House]]. #plans"}}"##.to_string(),
        r#"{"tool": "search_notes", "args": {"words": "garden"}}"#.to_string(),
        // Replaced unread: refused, with what to do instead.
        r#"{"tool": "write_note", "args": {"note": "Ideas", "text": "Gone."}}"#.to_string(),
        r#"{"tool": "add_to_note", "args": {"note": "[[Ideas]]", "text": "Plant roses in spring."}}"#.to_string(),
        r#"{"tool": "read_note", "args": {"note": "ideas.md"}}"#.to_string(),
        r#"{"tool": "none", "args": {}}"#.to_string(),
    ]);
    w.stand.replies.lock().unwrap().push_back("Noted.".into());
    w.chat.say(&session.id, "Remember my idea for a garden by the house, and that roses go in in spring.").unwrap();
    let answer = w.answered(&session.id).await;
    let steps: Vec<(&str, &str)> = answer.steps.iter().map(|s| (s.tool.as_str(), s.state.as_str())).collect();
    assert_eq!(steps, [("write_note", "done"), ("search_notes", "done"), ("write_note", "failed"), ("add_to_note", "done"), ("read_note", "done")], "{:?}", answer.steps);
    assert!(answer.steps[0].result.starts_with("Made the note \"Ideas.md\""), "{}", answer.steps[0].result);
    assert!(answer.steps[1].result.contains("- Ideas (Ideas.md)") && answer.steps[1].result.contains("A garden by the [[House]]"), "{}", answer.steps[1].result);
    assert!(answer.steps[2].result.contains("read it first with read_note"), "{}", answer.steps[2].result);
    assert_eq!(std::fs::read_to_string(vault.join("Ideas.md")).unwrap(), "# Ideas\nA garden by the [[House]]. #plans\n\nPlant roses in spring.\n");
    assert!(answer.steps[4].result.contains("Plant roses in spring."), "{}", answer.steps[4].result);
    // The vault's index knows the note, its link and its tag.
    let place = vaults.places().own_vault().unwrap();
    let index = vaults.index(&place).unwrap();
    assert_eq!(index.read().unwrap().notes["Ideas.md"].read.tags, ["plans"]);

    // Each change is the session's, and can be undone: the addition first, then the note itself.
    let changes = w.sessions.changes(&session.id).unwrap();
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert!(changes.iter().all(|c| c.path == format!("vault:{}/Ideas.md", place.id)), "{changes:?}");
    let added = changes.iter().find(|c| !c.created).unwrap();
    w.chat.undo(&session.id, &added.id).await.unwrap();
    assert_eq!(std::fs::read_to_string(vault.join("Ideas.md")).unwrap(), "# Ideas\nA garden by the [[House]]. #plans\n");
    let made = changes.iter().find(|c| c.created).unwrap();
    w.chat.undo(&session.id, &made.id).await.unwrap();
    assert!(!vault.join("Ideas.md").exists(), "undoing what made it takes it away");

    // No vault for models: no note tools.
    w.settings.set("notes.vault", json!("")).unwrap();
    assert!(!w.chat.tools_told(&session).unwrap().contains("search_notes"));
    w.end().await;
}

#[tokio::test]
async fn a_note_in_other_letters_is_not_written_over_and_one_of_windows_keeps_its_line_ends() {
    let mut w = world("notes-letters");
    w.settings.set("tools.use", json!(true)).unwrap();
    let vaults = Arc::new(Vaults::new(Arc::new(Places::new(w.db.clone(), &w.home)), w.events.clone(), w.home.join("deleted")));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_vaults(vaults.clone()));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let vault = w.home.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("Old.md"), b"Caff\xe8 e citt\xe0\r\n").unwrap();
    std::fs::write(vault.join("Windows.md"), "\u{feff}One\r\n\r\nTwo\r\n").unwrap();
    w.stand.decisions.lock().unwrap().extend([
        r#"{"tool": "add_to_note", "args": {"note": "Old", "text": "Buy milk."}}"#.to_string(),
        r#"{"tool": "add_to_note", "args": {"note": "Windows", "text": "Three"}}"#.to_string(),
        r#"{"tool": "none", "args": {}}"#.to_string(),
    ]);
    w.stand.replies.lock().unwrap().push_back("Noted.".into());
    w.chat.say(&session.id, "Add these to my notes.").unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!(std::fs::read(vault.join("Old.md")).unwrap(), b"Caff\xe8 e citt\xe0\r\n", "{:?}", answer.steps);
    assert_eq!(answer.steps.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), ["failed", "done"], "{:?}", answer.steps);
    assert_eq!(std::fs::read_to_string(vault.join("Windows.md")).unwrap(), "\u{feff}One\r\n\r\nTwo\r\n\r\nThree\r\n");
    w.end().await;
}

/// Read, it was: but only its start, and the rest would be gone.
#[tokio::test]
async fn a_note_longer_than_a_model_is_shown_is_not_replaced_whole() {
    let mut w = world("notes-long");
    w.settings.set("tools.use", json!(true)).unwrap();
    let vaults = Arc::new(Vaults::new(Arc::new(Places::new(w.db.clone(), &w.home)), w.events.clone(), w.home.join("deleted")));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_vaults(vaults));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let vault = w.home.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let long = "A day in the garden.\n".repeat(1_500);
    std::fs::write(vault.join("Diary.md"), &long).unwrap();
    w.stand.decisions.lock().unwrap().extend([
        r#"{"tool": "read_note", "args": {"note": "Diary"}}"#.to_string(),
        r#"{"tool": "write_note", "args": {"note": "Diary", "text": "Its start, put right."}}"#.to_string(),
        r#"{"tool": "none", "args": {}}"#.to_string(),
    ]);
    w.stand.replies.lock().unwrap().push_back("Done.".into());
    w.chat.say(&session.id, "Put my diary right.").unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!(answer.steps.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), ["done", "failed"], "{:?}", answer.steps);
    assert!(answer.steps[1].result.contains("add_to_note"), "{}", answer.steps[1].result);
    assert_eq!(std::fs::read_to_string(vault.join("Diary.md")).unwrap(), long);
    w.end().await;
}
