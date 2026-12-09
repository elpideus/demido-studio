//! A model tried on its use of tools, and asked in the words it did best in from then on (DECISIONS L30).

use super::*;
use crate::chat::trial::{CASES, first_args};

/// A decision as the stand-in "model" gives it: the tool, with what it must be given.
fn decided(tool: &str) -> String {
    match tool {
        "time" => r#"{"tool": "time", "args": {}}"#.into(),
        "calculate" => r#"{"tool": "calculate", "args": {"expression": "2 + 2"}}"#.into(),
        "search_web" => r#"{"tool": "search_web", "args": {"query": "firefox version"}}"#.into(),
        _ => r#"{"tool": "none", "args": {}}"#.into(),
    }
}

#[tokio::test]
async fn a_model_is_tried_in_every_wording_and_asked_in_the_best_from_then_on() {
    let w = world("trial");
    w.settings.set("tools.use", json!(true)).unwrap();
    // A model right in one wording of each question, and never using a tool in the others.
    let singles: Vec<_> = CASES.iter().filter(|c| c.needs.len() == 1 && c.needs[0] != "search_web").take(6).collect();
    let chains: Vec<_> = CASES.iter().filter(|c| c.needs.len() == 2).collect();
    {
        let mut d = w.stand.decisions.lock().unwrap();
        for right in [false, true, false] {
            for c in &CASES {
                d.push_back(decided(if right { c.needs.first().copied().unwrap_or("none") } else { "none" }));
            }
        }
        for (i, right) in [false, true, false].into_iter().enumerate() {
            for c in singles.iter().chain(chains.iter()) {
                // In the first wording it asks for the same tool again, as small models do: a turn stops there, so it
                // counts as no more tools; in the third, plainly none.
                let again = json!({ "tool": c.needs[0], "args": first_args(c) }).to_string();
                d.push_back(if right {
                    decided(c.needs.get(1).copied().unwrap_or("none"))
                } else if i == 0 {
                    again
                } else {
                    decided("none")
                });
            }
        }
    }
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut told = 0;
    let tried = w.chat.try_tools("small", false, &stop, |_| told += 1).await.unwrap();
    assert_eq!(told, 26 * 3 + 12 * 3);
    assert_eq!((tried.ask.as_str(), tried.ask_next.as_str()), ("which", "still"));
    assert_eq!(tried.asks["whether"], (10, 26), "right only where no tool is needed");
    assert_eq!(tried.asks["which"], (26, 26));
    assert_eq!((tried.asks_next["whether"], tried.asks_next["still"], tried.asks_next["before"]), ((6, 12), (12, 12), (6, 12)), "the same call again is a stop");
    // Kept with the model, and shown in its list.
    let listed = w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == "small").unwrap();
    assert_eq!(listed.tried.as_ref().map(|t| t.ask.as_str()), Some("which"));

    // Its next turn is asked in those words.
    let session = w.chat.sessions.create(None, "small").unwrap();
    w.stand.decisions.lock().unwrap().push_back(r#"{"tool": "none", "args": {}}"#.into());
    w.chat.say(&session.id, "Hello there").unwrap();
    w.answered(&session.id).await;
    let asked = w.stand.asked.lock().unwrap().iter().find(|b| b.get("response_format").is_some() && b.to_string().contains("Hello there")).cloned().unwrap();
    let last = asked["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_string();
    assert!(last.contains("Which tool does the request need?"), "{last}");
    // Another model on this computer, never tried, is asked as every model is.
    assert!(w.chat.engine.tried("big").is_none());
    w.end().await;
}

#[tokio::test]
async fn a_model_that_answered_and_was_never_tried_is_tried_by_itself_and_gives_way() {
    let w = world("trial-by-itself");
    w.settings.set("tools.use", json!(true)).unwrap();
    w.settings.set("models.tryTools", json!(true)).unwrap();
    let session = w.chat.sessions.create(None, "small").unwrap();
    w.chat.say(&session.id, "Hello").unwrap();
    w.answered(&session.id).await;
    // It starts after the answer; asking the model again makes it give way, and it is not kept as tried.
    for _ in 0..200 {
        if !w.chat.trying().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(w.chat.trying(), vec!["small".to_string()]);
    // (After the next answer it would start again; here it is watched giving way.)
    w.settings.set("models.tryTools", json!(false)).unwrap();
    w.stand.word_every_ms.store(5, std::sync::atomic::Ordering::Relaxed);
    w.chat.say(&session.id, "And again").unwrap();
    w.answered(&session.id).await;
    for _ in 0..400 {
        if w.chat.trying().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(w.chat.trying().is_empty(), "it gave way");
    assert!(w.engine.tried("small").is_none(), "a trial that gave way keeps nothing: it is tried another time");
    w.end().await;
}
