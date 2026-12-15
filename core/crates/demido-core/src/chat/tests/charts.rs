//! A chart asked for in a conversation (DECISIONS L35, L36).

use super::*;

fn last_asked(w: &World) -> Value {
    w.stand.asked.lock().unwrap().last().unwrap().clone()
}

#[tokio::test]
async fn a_request_for_a_chart_carries_its_form_in_every_turn_and_shows_only_the_persons_words() {
    let w = world("charts");
    *w.stand.reply.lock().unwrap() = "Here:\n\n```mermaid\npie title Days\n    \"Work\" : 5\n    \"Rest\" : 2\n```".into();
    let s = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&s.id, "Draw a pie chart of my week: 5 days of work, 2 of rest").unwrap();
    let answer = w.answered(&s.id).await;
    assert_eq!((answer.state.as_str(), answer.problem.as_deref()), ("done", None));
    let first = last_asked(&w)["messages"].clone();
    let said = first[1]["content"].as_str().unwrap();
    assert!(said.starts_with("Draw a pie chart of my week: 5 days of work, 2 of rest\n\n(Write the chart in Mermaid") && said.contains("\"Apples\" : 40"));
    assert_eq!(w.sessions.messages(&s.id).unwrap()[0].content, "Draw a pie chart of my week: 5 days of work, 2 of rest");
    // The next turn begins with the same words, so the runtime does not read them again; its own has no form.
    w.chat.say(&s.id, "Thanks").unwrap();
    w.answered(&s.id).await;
    let second = last_asked(&w)["messages"].clone();
    assert_eq!((&second[1], second[3]["content"].as_str()), (&first[1], Some("Thanks")));
    // Turned off, nothing is added.
    w.settings.set("tools.charts", json!(false)).unwrap();
    w.chat.say(&s.id, "Draw a flowchart of it").unwrap();
    w.answered(&s.id).await;
    assert_eq!(last_asked(&w)["messages"][5]["content"], "Draw a flowchart of it");
    w.end().await;
}

#[tokio::test]
async fn a_chart_that_cannot_be_drawn_is_written_again_once() {
    let w = world("charts-again");
    let wrong = "Look:\n```mermaid\nbar chart\n  data [5, 8]\n```\nThat is it.";
    let right = "```mermaid\nxychart-beta\n    x-axis [\"a\", \"b\"]\n    bar [5, 8]\n```";
    w.stand.replies.lock().unwrap().extend([wrong.to_string(), right.to_string()]);
    let s = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&s.id, "Show me a bar chart of 5 and 8").unwrap();
    let answer = w.answered(&s.id).await;
    assert_eq!(answer.content, "Look:\n```mermaid\nxychart-beta\n    x-axis [\"a\", \"b\"]\n    bar [5, 8]\n```\nThat is it.");
    assert!(answer.state == "done" && answer.problem.unwrap().contains("wrote it again"));
    let asked = last_asked(&w)["messages"][0]["content"].as_str().unwrap().to_string();
    assert!(asked.contains("cannot be drawn") && asked.contains("data [5, 8]") && asked.contains("xychart-beta"), "{asked}");

    // Still wrong the second time: the answer stays as it was written. One that can be mended is not asked about.
    w.stand.replies.lock().unwrap().extend([wrong.to_string(), wrong.to_string(), "```mermaid\npie\n  rent 900\n  food 400\n```".to_string()]);
    w.chat.say(&s.id, "Show me another bar chart of 5 and 8").unwrap();
    let answer = w.answered(&s.id).await;
    assert_eq!((answer.content.as_str(), answer.problem), (wrong, None));
    let before = w.stand.asked.lock().unwrap().len();
    w.chat.say(&s.id, "Give me a pie chart of it").unwrap();
    assert!(w.answered(&s.id).await.content.contains("rent 900"), "kept as it was written: it is mended when it is drawn");
    assert_eq!(w.stand.asked.lock().unwrap().len(), before + 1);
    w.end().await;
}

#[tokio::test]
async fn a_chart_is_written_not_done_with_a_tool_unless_there_is_something_to_find() {
    let w = world("charts-tools");
    w.settings.set("tools.use", json!(true)).unwrap();
    let decisions = |w: &World| w.stand.asked.lock().unwrap().iter().filter(|b| b.get("response_format").is_some()).count();
    let s = w.chat.start(None, Some("small")).await.unwrap();
    w.chat.say(&s.id, "Give me a pie chart of my spending: rent 900, food 400").unwrap();
    w.answered(&s.id).await;
    assert_eq!(decisions(&w), 0, "no tool is asked about");
    w.chat.say(&s.id, "What is 900 plus 400?").unwrap();
    w.answered(&s.id).await;
    assert_eq!(decisions(&w), 1, "the next request is as any other");

    let offered = |request: &str, folder: bool| {
        let session = Session { folder: folder.then(|| "/somewhere".to_string()), ..s.clone() };
        w.chat.tools_for_chart(&session, request, w.chat.offer(&session, true)).iter().map(|t| t.name).collect::<Vec<_>>()
    };
    let plain = offered("Draw a flowchart of this folder", true);
    assert!(plain.contains(&"read_file") && plain.contains(&"write_file") && !plain.contains(&"calculate") && !plain.contains(&tools::PLAN), "{plain:?}");
    assert!(offered("Draw a flowchart of making tea", false).is_empty());
    assert!(offered("How much is 3 times 4?", false).contains(&"calculate"));
    w.end().await;
}
