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
