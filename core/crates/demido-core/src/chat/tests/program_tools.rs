//! Demido's own tools in a program's session (DECISIONS U40): offered on the per-turn server, and run under Demido's
//! rules, with no question asked twice.

use super::*;
use crate::apps::Apps;
use crate::wallpaper::Pictures;

#[tokio::test]
async fn a_program_is_given_demidos_tools_and_an_app_it_makes_is_in_the_dock() {
    let mut w = world("program-tools");
    let apps = Arc::new(Apps::new(&w.home));
    w.chat =
        Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_apps(apps.clone()).with_wallpapers(Arc::new(Pictures::new(&w.home))));
    let offered: Vec<String> = w.chat.program_tools(None).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(offered, ["make_app", "read_app", "change_app", "set_wallpaper"], "the notes only with a vault for models");
    let make = w.chat.program_tools(None).into_iter().find(|t| t["name"] == "make_app").unwrap();
    assert!(make["inputSchema"]["properties"]["page"]["description"].as_str().unwrap().contains("demido.use('storage')"), "the program is told how a page asks Demido");
    assert_eq!(make["inputSchema"]["required"], json!(["name", "page"]));

    let session = w.chat.start(None, Some("small")).await.unwrap();
    let live = super::program::Live { session, answer: "a1".into(), steps: Arc::default(), stop: Arc::default() };
    w.chat.programs_live.lock().unwrap().insert("tok".into(), live);
    // Claude Code asks Demido's approval tool about Demido's own tools: they ask by their own rules, not twice.
    assert!(w.chat.program_approval("tok", "mcp__demido__make_app", json!({})).await.0);

    // At Balanced an app that asks for nothing is made without a question, and is in the dock.
    let (said, failed) = w.chat.program_tool("tok", "make_app", json!({ "name": "Todo list", "icon": "list-todo", "page": "<ul id=todo></ul>" })).await;
    assert!(!failed && said.contains("Made the app \"Todo list\""), "{said}");
    let made = apps.list();
    assert_eq!((made.len(), made[0].id.as_str(), made[0].in_dock), (1, "todo-list", true));
    let (read, _) = w.chat.program_tool("tok", "read_app", json!({ "app": "Todo list" })).await;
    assert!(read.contains("<ul id=todo></ul>"), "{read}");
    let (said, failed) = w.chat.program_tool("tok", "set_wallpaper", json!({ "wallpaper": "Moss" })).await;
    assert!(!failed && said.contains("Moss"), "{said}");
    assert_eq!(w.settings.value::<String>(crate::wallpaper::SETTING).unwrap(), "preset:moss");
    assert!(kinds(&w.events).contains(&"app.added".to_string()));
    // What is not Demido's, or a turn that ended, is said plainly.
    assert!(w.chat.program_tool("tok", "run_command", json!({})).await.1);
    assert!(w.chat.program_tool("gone", "read_app", json!({ "app": "Todo list" })).await.0.contains("no turn"));
}

#[tokio::test]
async fn undoing_an_app_takes_back_what_was_done_and_nothing_that_came_of_it_since() {
    let mut w = world("undo-an-app");
    let apps = Arc::new(Apps::new(&w.home));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_apps(apps.clone()));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say_from(&session.id, "Hello", false, true, &[], None).unwrap();
    let answer = w.answered(&session.id).await;
    let page = |text: &str| json!({ "format": crate::apps::FORMAT, "name": "Tally", "page": format!("<p>{text}</p>"), "asks": [] });
    let step = |tool: &str, version: u32| crate::tools::Step {
        tool: tool.into(),
        args: json!({ "name": "Tally", "app": "Tally" }),
        state: "done".into(),
        undo: Some(json!({ "app": "tally", "made": version == 1, "version": version })),
        ..Default::default()
    };
    let begin = || {
        w.sessions.set_steps(&answer.id, &[step("make_app", 1), step("change_app", 2)]).unwrap();
        apps.add(&page("one"), &[], "a session").unwrap();
        apps.change("tally", &page("two"), &[]).unwrap();
    };
    let undo = |n: usize| w.chat.undo_made(&session.id, &answer.id, n);
    let version = || apps.summary("tally").map(|a| a.version).ok();

    // The making is not undone over the change that came after it; from the last on, each is.
    begin();
    let said = undo(0).await.unwrap_err().to_string();
    assert!(said.contains("Tally was changed again since"), "{said}");
    assert!(undo(1).await.unwrap()[1].undone && version() == Some(1));
    // Nor when the app keeps something of the person's by now: that would go for good.
    apps.data_set("tally", "days", Some(json!([1]))).unwrap();
    let said = undo(0).await.unwrap_err().to_string();
    assert!(said.contains("keeps things of yours"), "{said}");
    apps.data_set("tally", "days", None).unwrap();
    assert!(undo(0).await.unwrap()[0].undone && version().is_none());

    // At the earlier version already, or deleted: nothing is left to do, and it counts as undone.
    begin();
    apps.use_version("tally", 1).unwrap();
    assert!(undo(1).await.unwrap()[1].undone && version() == Some(1));
    apps.remove("tally").unwrap();
    assert!(undo(0).await.unwrap()[0].undone);
    w.end().await;
}

#[tokio::test]
async fn undoing_a_models_change_of_an_app_brings_back_the_version_it_was_at_and_what_that_may_use() {
    let mut w = world("undo-an-app-gone-back");
    let apps = Arc::new(Apps::new(&w.home));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_apps(apps.clone()));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say_from(&session.id, "Hello", false, true, &[], None).unwrap();
    let answer = w.answered(&session.id).await;
    let page = |text: &str, asks: Value| json!({ "format": crate::apps::FORMAT, "name": "Tally", "page": format!("<p>{text}</p>"), "asks": asks });
    apps.add(&page("one", json!(["storage"])), &["storage".into()], "a file").unwrap();
    apps.change("tally", &page("two", json!(["storage"])), &[]).unwrap();
    apps.change("tally", &page("three", json!(["storage"])), &[]).unwrap();
    // The person liked the first best; then a model changed that one, to an app that needs nothing.
    apps.use_version("tally", 1).unwrap();
    let now = apps.change("tally", &page("four", json!([])), &[]).unwrap();
    assert!(now.version == 4 && now.granted.is_empty(), "{now:?}");
    let undo = json!({ "app": "tally", "made": false, "version": 4, "before": 1, "dropped": ["storage"] });
    let step = crate::tools::Step { tool: "change_app".into(), args: json!({ "app": "Tally" }), state: "done".into(), undo: Some(undo), ..Default::default() };
    w.sessions.set_steps(&answer.id, &[step]).unwrap();
    w.chat.undo_made(&session.id, &answer.id, 0).await.unwrap();
    let now = apps.summary("tally").unwrap();
    assert_eq!((now.version, now.granted), (1, vec!["storage".to_string()]), "as it was before the change");
    w.end().await;
}

#[tokio::test]
async fn what_is_switched_off_is_not_a_programs_either() {
    let mut w = world("program-tools-off");
    let packages = Arc::new(crate::packages::Packages::new(&w.home, w.events.clone()));
    w.chat = Arc::new(Chat::new(w.sessions.clone(), w.engine.clone(), w.events.clone(), w.settings.clone()).with_clock(CLOCK).with_apps(Arc::new(Apps::new(&w.home))).with_packages(packages.clone()));
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let live = super::program::Live { session: session.clone(), answer: "a1".into(), steps: Arc::default(), stop: Arc::default() };
    w.chat.programs_live.lock().unwrap().insert("tok".into(), live);
    let offered = || w.chat.program_tools(Some("tok")).iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(offered(), ["make_app", "read_app", "change_app"]);
    packages.switch("tool:make_app", true).unwrap();
    w.sessions.set_tool_off(&session.id, "tool:read_app", true).unwrap();
    assert_eq!(offered(), ["change_app"], "everywhere, and in this session");
    let (said, failed) = w.chat.program_tool("tok", "make_app", json!({ "name": "Todo", "page": "<p>x</p>" })).await;
    assert!(failed, "named all the same, it is not used: {said}");
}
