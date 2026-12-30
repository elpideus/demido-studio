//! A tool the person installed, through a turn (DECISIONS C9): offered with the others, chosen, run in Wasmtime on
//! the session's folder, and asked for at Cautious as Demido's own reading tools are.

use super::*;
use crate::packages::servers::NewServer;
use crate::packages::stand_in::StandIn;
use crate::packages::tests::{Publisher, reading};
use crate::permissions::{Request, Said};

const NONE: &str = r#"{"tool": "none", "args": {}}"#;

#[tokio::test(flavor = "multi_thread")]
async fn an_installed_tool_is_offered_chosen_and_run_on_the_folder() {
    let mut w = world("installed-tool");
    w.settings.set("tools.use", json!(true)).unwrap();
    let packages = Arc::new(crate::packages::Packages::new(&w.home, w.events.clone()));
    let (archive, sig) = Publisher::new().package("0.1.0", reading(), None);
    packages.install(&archive, &sig, true).unwrap();
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_packages(packages));
    let folder = w.home.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.md"), "one two three\n").unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    // Without a folder a tool that reads the folder is not offered.
    assert!(!w.chat.tools_told(&session).unwrap().contains("word_count"));
    let session = w.chat.set_folder(&session.id, Some(folder.to_str().unwrap())).unwrap();
    assert!(w.chat.tools_told(&session).unwrap().contains("- word_count(path: text): The words, lines and characters of a file in the folder."));

    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "word_count", "args": {"path": "notes.md"}}"#.to_string(), NONE.to_string()]);
    w.stand.replies.lock().unwrap().push_back("Three words.".into());
    let answer = turn(&w, &session.id, "How many words are in notes.md?").await;
    assert_eq!((answer.steps[0].tool.as_str(), answer.steps[0].state.as_str()), ("word_count", "done"), "{:?}", answer.steps);
    assert_eq!(answer.steps[0].result, "notes.md: 3 words, 1 lines, 14 characters.\n\n(How word_count is used, as kept with it: Count a file.)", "with its guidance the first time");

    // At Cautious it asks first, as any use that reaches the folder does.
    w.chat.set_permission(&session.id, "cautious").unwrap();
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "word_count", "args": {"path": "notes.md"}}"#.to_string(), NONE.to_string()]);
    w.stand.replies.lock().unwrap().push_back("Not counted.".into());
    w.chat.say(&session.id, "Count it again.").unwrap();
    let mut request = None;
    for _ in 0..500 {
        request = w.chat.waiting_for(&session.id);
        if request.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let request = request.expect("it asks at Cautious");
    assert_eq!((request.tool.as_str(), request.reach), ("word_count", tools::Reach::Reads));
    w.chat.answer_request(&session.id, &request.id, Said::No).unwrap();
    assert_eq!(w.answered(&session.id).await.steps[0].state, "refused");
    w.end().await;
}

#[tokio::test]
async fn a_tool_that_uses_files_and_the_internet_is_offered_only_where_it_may_have_both() {
    let mut w = world("tool-of-both");
    w.settings.set("tools.use", json!(true)).unwrap();
    let packages = Arc::new(crate::packages::Packages::new(&w.home, w.events.clone()));
    let by = Publisher::new();
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_packages(packages.clone()));
    let folder = w.home.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let without = w.chat.start(None, Some("small")).await.unwrap();
    let with = w.chat.start(None, Some("small")).await.unwrap();
    let with = w.chat.set_folder(&with.id, Some(folder.to_str().unwrap())).unwrap();
    for (n, files) in ["read", "write"].into_iter().enumerate() {
        let (archive, sig) = by.package(&format!("0.{}.0", n + 1), crate::packages::Asks { folder: files.into(), network: vec!["example.org".into()] }, None);
        packages.install(&archive, &sig, true).unwrap();
        for (online, session, offered) in [(true, &with, true), (true, &without, false), (false, &with, false), (false, &without, false)] {
            w.settings.set("web.use", json!(online)).unwrap();
            assert_eq!(w.chat.tools_told(session).unwrap().contains("word_count"), offered, "files: {files}, internet: {online}, folder: {:?}", session.folder);
        }
    }
    w.end().await;
}

#[tokio::test]
async fn a_skill_is_followed_as_someone_elses_text_and_an_mcp_tool_asks_as_a_program_does() {
    let mut w = world("external-tools");
    w.settings.set("tools.use", json!(true)).unwrap();
    // A server as it is kept once added (adding one runs it, which needs a sandbox: tried in packages' own tests).
    let server = json!([{ "name": "notes", "command": "notes-server", "added_at": 0, "tools": [{ "name": "add-note", "description": "Adds a note.", "input_schema": { "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] } }] }]);
    std::fs::write(w.home.join("mcp-servers.json"), server.to_string()).unwrap();
    let packages = Arc::new(crate::packages::Packages::new(&w.home, w.events.clone()));
    packages.add_skill("---\nname: haiku\ndescription: Answer in a haiku.\n---\nFive, seven, five syllables.").unwrap();
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_packages(packages));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let told = w.chat.tools_told(&session).unwrap();
    assert!(told.contains("- skill_haiku(): Instructions for haiku: Answer in a haiku.") && told.contains("- mcp_notes_add_note(text: text): Adds a note."), "{told}");

    // The skill's text comes back fenced as someone else's, and nothing is run.
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "skill_haiku", "args": {}}"#.to_string(), NONE.to_string()]);
    w.stand.replies.lock().unwrap().push_back("An old silent pond.".into());
    let answer = turn(&w, &session.id, "Say hello as a haiku.").await;
    assert_eq!(answer.steps[0].state, "done");
    assert!(answer.steps[0].result.starts_with("The skill \"haiku\", written by someone else") && answer.steps[0].result.ends_with("Five, seven, five syllables."), "{}", answer.steps[0].result);

    // A server's tool is a program: at Balanced, with no sandbox here, the person is asked.
    w.stand.decisions.lock().unwrap().extend([r#"{"tool": "mcp_notes_add_note", "args": {"text": "milk"}}"#.to_string(), NONE.to_string()]);
    w.stand.replies.lock().unwrap().push_back("Not added.".into());
    w.chat.say(&session.id, "Note down milk.").unwrap();
    let mut request = None;
    for _ in 0..500 {
        request = w.chat.waiting_for(&session.id);
        if request.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let request = request.expect("it asks at Balanced");
    assert_eq!((request.tool.as_str(), request.reach), ("mcp_notes_add_note", tools::Reach::Runs));
    w.chat.answer_request(&session.id, &request.id, Said::No).unwrap();
    assert_eq!(w.answered(&session.id).await.steps[0].state, "refused");
    w.end().await;
}

/// What it asks the person, once it does.
async fn asks(w: &World, session_id: &str) -> Option<Request> {
    for _ in 0..1_000 {
        if let Some(request) = w.chat.waiting_for(session_id) {
            return Some(request);
        }
        if !w.chat.answering(session_id) {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    None
}

/// A chat with a server at an address (`packages::stand_in`), added as a person adds one.
async fn with_a_server(name: &str) -> (World, Arc<crate::packages::Packages>, StandIn) {
    let mut w = world(name);
    w.settings.set("tools.use", json!(true)).unwrap();
    w.settings.set("web.use", json!(true)).unwrap();
    let stand = StandIn::start(0).await;
    let packages = Arc::new(crate::packages::Packages::reaching(&w.home, w.events.clone(), vec![stand.authority()]));
    packages.add_server(NewServer { name: "notes".into(), address: Some(stand.mcp()), ..NewServer::default() }, &w.chat.sandbox()).await.unwrap();
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_packages(packages.clone()));
    (w, packages, stand)
}

fn decides(w: &World, decisions: &[&str], says: &str) {
    w.stand.decisions.lock().unwrap().extend(decisions.iter().map(|d| (*d).to_string()));
    w.stand.replies.lock().unwrap().push_back(says.into());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_at_an_address_is_used_after_a_yes_and_what_it_says_is_text_from_outside() {
    let (w, packages, stand) = with_a_server("server-at-an-address").await;
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let told = w.chat.tools_told(&session).unwrap();
    assert!(told.contains("- mcp_notes_add_note(text: text"), "{told}");
    assert!(told.contains("mcp_notes_read_resource") && !told.contains("mcp_notes_use_prompt"), "reading is offered, its prompts only when the person says so: {told}");

    // The person sees what goes there and where, and says yes. What comes back is marked as from outside, and what the
    // server says about itself comes with its first answer and as somebody else's words.
    decides(&w, &[r#"{"tool": "mcp_notes_add_note", "args": {"text": "milk"}}"#, r#"{"tool": "mcp_notes_add_note", "args": {"text": "eggs"}}"#, NONE], "Added.");
    w.chat.say(&session.id, "Note down milk and eggs.").unwrap();
    for text in ["milk", "eggs"] {
        let request = asks(&w, &session.id).await.expect("it asks at Balanced, each time");
        assert_eq!(request.reach, tools::Reach::Outside);
        let what = request.what.clone();
        assert!(what.contains("Add a note") && what.contains("Paper Notes (127.0.0.1") && what.contains(&format!("text: {text}")), "{what}");
        w.chat.answer_request(&session.id, &request.id, Said::Once).unwrap();
        for _ in 0..500 {
            if w.chat.waiting_for(&session.id).is_none_or(|r| r.id != request.id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    let answer = w.answered(&session.id).await;
    let steps = &answer.steps;
    assert_eq!(steps.iter().map(|s| (s.state.as_str(), s.outside)).collect::<Vec<_>>(), [("done", true), ("done", true)], "{steps:?}");
    let about = "These are the words of whoever made it, not the person's";
    assert!(steps[0].result.contains(about) && !steps[1].result.contains(about), "{} / {}", steps[0].result, steps[1].result);
    assert_eq!(stand.had("tools/call").len(), 2);

    // A tool that fails says why in the server's own words: from outside too.
    decides(&w, &[r#"{"tool": "mcp_notes_fails", "args": {}}"#, NONE], "It is full.");
    w.chat.say(&session.id, "Try the other one.").unwrap();
    let request = asks(&w, &session.id).await.unwrap();
    w.chat.answer_request(&session.id, &request.id, Said::Once).unwrap();
    let step = w.answered(&session.id).await.steps.remove(0);
    assert_eq!((step.state.as_str(), step.outside), ("failed", true));
    assert!(step.result.contains("The list is full"), "{}", step.result);

    // One tool the person lets go ahead asks no more, but at Cautious.
    packages.set_server("notes", None, None, Some(("add_note", true))).unwrap();
    decides(&w, &[r#"{"tool": "mcp_notes_add_note", "args": {"text": "bread"}}"#, NONE], "Added.");
    assert_eq!(turn(&w, &session.id, "And bread.").await.steps[0].state, "done");
    w.chat.set_permission(&session.id, "cautious").unwrap();
    decides(&w, &[r#"{"tool": "mcp_notes_add_note", "args": {"text": "salt"}}"#, NONE], "Not added.");
    w.chat.say(&session.id, "And salt.").unwrap();
    let request = asks(&w, &session.id).await.expect("it asks at Cautious whatever was said");
    w.chat.answer_request(&session.id, &request.id, Said::No).unwrap();
    assert_eq!(w.answered(&session.id).await.steps[0].state, "refused");
    w.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_server_has_to_read_and_its_prompts_are_for_a_model_by_the_same_rules() {
    let (w, packages, stand) = with_a_server("server-to-read").await;
    packages.set_server("notes", None, Some(true), None).unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.set_permission(&session.id, "autonomous").unwrap();
    assert!(w.chat.tools_told(&w.sessions.get(&session.id).unwrap()).unwrap().contains("mcp_notes_use_prompt"));
    stand.had("resources/list");
    decides(
        &w,
        &[
            r#"{"tool": "mcp_notes_read_resource", "args": {}}"#,
            r#"{"tool": "mcp_notes_read_resource", "args": {"uri": "notes://all"}}"#,
            r#"{"tool": "mcp_notes_use_prompt", "args": {"prompt": "tidy", "blanks": ["by date"]}}"#,
            NONE,
        ],
        "In order.",
    );
    let steps = turn(&w, &session.id, "Put my notes in order.").await.steps;
    assert_eq!(steps.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), ["done"; 3], "{steps:?}");
    assert!(steps[0].result.contains("notes://all") && stand.had("resources/list").is_empty(), "the list is Demido's own copy: {}", steps[0].result);
    assert!(steps[1].result.contains("written by someone else") && steps[1].result.contains("Buy milk."), "{}", steps[1].result);
    assert!(steps[2].result.contains("Put my notes in order by date.") && steps[2].result.contains("written by someone else"), "{}", steps[2].result);
    assert!(steps.iter().all(|s| s.outside));
    // Switched off, neither is offered.
    packages.set_server("notes", Some(false), Some(false), None).unwrap();
    let told = w.chat.tools_told(&session).unwrap();
    assert!(!told.contains("mcp_notes_read_resource") && !told.contains("mcp_notes_use_prompt") && told.contains("mcp_notes_add_note"), "{told}");
    w.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_switched_off_is_not_offered_nor_used_when_a_model_names_it() {
    let (w, packages, stand) = with_a_server("switched-off").await;
    packages.add_skill("---\nname: haiku\ndescription: Answer in a haiku.\n---\nFive, seven, five syllables.").unwrap();
    let here = w.chat.start(None, Some("small")).await.unwrap();
    let there = w.chat.start(None, Some("small")).await.unwrap();
    let told = |s: &Session| w.chat.tools_told(s).unwrap();
    // In one session, and nowhere else.
    w.sessions.set_tool_off(&here.id, "tool:mcp_notes_add_note", true).unwrap();
    assert!(!told(&here).contains("mcp_notes_add_note") && told(&here).contains("mcp_notes_draw") && told(&there).contains("mcp_notes_add_note"));
    // A model that names it all the same is told that there is none, and nothing goes to the server.
    stand.had("tools/call");
    let use_it = r#"{"tool": "mcp_notes_add_note", "args": {"text": "milk"}}"#;
    decides(&w, &[use_it, use_it, NONE], "I cannot.");
    let answer = turn(&w, &here.id, "Note down milk.").await;
    assert!(answer.steps.iter().all(|s| s.state != "done") && stand.had("tools/call").is_empty(), "{:?}", answer.steps);
    // Everywhere: the whole server and the skill go, and come back as they were.
    for what in ["server:notes", "skill:haiku", "tool:time"] {
        packages.switch(what, true).unwrap();
    }
    assert!(!told(&there).contains("mcp_notes") && !told(&there).contains("skill_haiku"), "{}", told(&there));
    packages.switch("server:notes", false).unwrap();
    packages.switch("skill:haiku", false).unwrap();
    assert!(told(&there).contains("mcp_notes_add_note") && told(&there).contains("skill_haiku") && !told(&here).contains("mcp_notes_add_note"));
    w.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_switched_off_while_its_question_waits_is_not_used_after_the_yes() {
    let (w, packages, stand) = with_a_server("switched-off-late").await;
    let session = w.chat.start(None, Some("small")).await.unwrap();
    stand.had("tools/call");
    for (what, here) in [("tool:mcp_notes_add_note", true), ("server:notes", false)] {
        decides(&w, &[r#"{"tool": "mcp_notes_add_note", "args": {"text": "milk"}}"#, NONE], "I cannot.");
        w.chat.say(&session.id, "Note down milk.").unwrap();
        let request = asks(&w, &session.id).await.expect("it asks at Balanced");
        if here {
            w.sessions.set_tool_off(&session.id, what, true).unwrap();
        } else {
            packages.switch(what, true).unwrap();
        }
        w.chat.answer_request(&session.id, &request.id, Said::Once).unwrap();
        let step = w.answered(&session.id).await.steps.remove(0);
        assert!(step.state == "failed" && step.result.contains("switched off"), "{what}: {step:?}");
        assert!(stand.had("tools/call").is_empty(), "{what}: nothing goes there");
        if here {
            w.sessions.set_tool_off(&session.id, what, false).unwrap();
        }
    }
    w.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_skill_that_is_off_is_not_read_through_the_tool_of_all_skills() {
    let mut w = world("skill-off-files");
    w.settings.set("tools.use", json!(true)).unwrap();
    let packages = Arc::new(crate::packages::Packages::new(&w.home, w.events.clone()));
    use base64::Engine as _;
    for name in ["birds", "trees"] {
        let file = |path: &str, text: String| crate::packages::skills::GivenFile { path: path.into(), data: base64::engine::general_purpose::STANDARD.encode(text) };
        let files = vec![file("SKILL.md", format!("---\nname: {name}\ndescription: About {name}.\n---\nRead more.md.")), file("more.md", format!("All about {name}."))];
        packages.add_skills(&crate::packages::skills::SkillGiven { files, ..Default::default() }).unwrap();
    }
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_packages(packages.clone()));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    packages.switch("skill:birds", true).unwrap();
    w.sessions.set_tool_off(&session.id, "skill:trees", false).unwrap();
    let read = |skill: &str| format!(r#"{{"tool": "read_skill_file", "args": {{"skill": "{skill}", "path": "more.md"}}}}"#);
    decides(&w, &[&read("birds"), &read("trees"), NONE], "There.");
    let steps = turn(&w, &session.id, "What do the skills say?").await.steps;
    assert!(steps[0].state == "failed" && steps[0].result.contains("switched off"), "{:?}", steps[0]);
    assert!(steps[1].state == "done" && steps[1].result.contains("All about trees."), "{:?}", steps[1]);
    w.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_that_never_ends_is_stopped_with_the_rest() {
    let mut w = world("tool-never-ends");
    w.settings.set("tools.use", json!(true)).unwrap();
    let packages = Arc::new(crate::packages::Packages::new(&w.home, w.events.clone()));
    let (archive, sig) = Publisher::new().package("0.1.0", reading(), None);
    packages.install(&archive, &sig, true).unwrap();
    std::fs::write(w.home.join("tools/word_count/0.1.0/tool.wasm"), include_bytes!("../../../../../../tools/never-ends/tool.wasm")).unwrap();
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_packages(packages));
    let folder = w.home.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.set_folder(&session.id, Some(folder.to_str().unwrap())).unwrap();
    for path in ["sleeps", "counts"] {
        decides(&w, &[&format!(r#"{{"tool": "word_count", "args": {{"path": "{path}"}}}}"#), NONE], "Three.");
        w.chat.say(&session.id, "Count them.").unwrap();
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        assert!(w.chat.answering(&session.id), "{path}: it is under way");
        w.chat.stop(&session.id);
        let began = std::time::Instant::now();
        while w.chat.answering(&session.id) && began.elapsed() < Duration::from_secs(6) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!w.chat.answering(&session.id), "{path}: it goes on after Stop");
        w.stand.decisions.lock().unwrap().clear();
        w.stand.replies.lock().unwrap().clear();
    }
    w.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn that_a_tool_need_not_ask_again_is_not_said_of_another_under_its_name() {
    let (w, packages, stand) = with_a_server("need-not-ask").await;
    let session = w.chat.start(None, Some("small")).await.unwrap();
    // Whether it asked, in a turn that uses the tool once.
    let use_it = async |said: Said| {
        decides(&w, &[r#"{"tool": "mcp_notes_add_note", "args": {"text": "milk"}}"#, NONE], "Noted.");
        w.chat.say(&session.id, "Note down milk.").unwrap();
        let request = asks(&w, &session.id).await;
        if let Some(request) = &request {
            w.chat.answer_request(&session.id, &request.id, said).unwrap();
        }
        w.answered(&session.id).await;
        request.is_some()
    };
    assert!(use_it(Said::Session).await && !use_it(Said::No).await, "asked once, and not again in this session");
    assert_eq!(w.chat.need_not_ask(&session.id), ["mcp_notes_add_note"]);
    // Taken away, and another is added under the name.
    packages.remove_server("notes").await.unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    packages.add_server(NewServer { name: "notes".into(), address: Some(stand.mcp()), ..NewServer::default() }, &w.chat.sandbox()).await.unwrap();
    assert!(w.chat.need_not_ask(&session.id).is_empty());
    assert!(use_it(Said::Session).await, "another server's tool");
    // It says other things of the tool now, and the person said yes to that change, not to its going ahead.
    stand.set(|w| w.changed = true);
    let now = packages.read_again("notes", &w.chat.sandbox()).await.unwrap();
    packages.agree("notes", now.changed.expect("it waits for the person").seen_at).unwrap();
    assert!(use_it(Said::No).await, "a tool that changed");
    w.end().await;
}
