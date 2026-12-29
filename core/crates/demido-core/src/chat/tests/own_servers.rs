//! A session on a model server of the person's own (`providers::own`), from the question to the stored answer.

use super::*;
use crate::providers::own::tests::{Says, Stand as Server, text};
use crate::providers::own::{NewOwnServer, OwnKind, OwnModelChange, OwnSaid};

const MODEL: &str = "own/vllm/Qwen/Qwen3-8B";

/// The world with a vLLM of the person's own added to it.
async fn with_server(name: &str) -> (World, Arc<Server>) {
    let w = world(name);
    let server = Server::new(OwnKind::Vllm).await;
    w.chat.providers().unwrap().own().add(NewOwnServer { address: server.address.clone(), ..NewOwnServer::default() }).await.unwrap();
    (w, server)
}

fn says(words: &str) -> Says {
    Says::Pieces(vec![text(words)])
}

#[tokio::test]
async fn a_session_is_answered_by_a_model_on_a_server_of_ones_own() {
    let (w, server) = with_server("own-server").await;
    w.settings.set("tools.use", json!(true)).unwrap();
    w.settings.set("sessions.name", json!("local")).unwrap();
    let session = w.chat.start(None, Some(MODEL)).await.unwrap();
    let mut ear = w.events.listen();
    // It works a sum out with a tool, thinks though nobody told that it does, and names the session.
    server.will([
        says(r#"{"tool": "calculate", "args": {"expression": "6*7"}}"#),
        says(r#"{"tool": "none", "args": {}}"#),
        Says::Pieces(vec![text("Six sevens,\n"), text("so 42.\n"), text("</think>"), text("\n\nIt is 42.")]),
        says(r#"{"title": "Six times seven", "tags": ["sums"]}"#),
    ]);
    w.chat.say(&session.id, "What is six times seven?").unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str(), answer.thought.as_deref()), ("done", "It is 42.", Some("Six sevens,\nso 42.")));
    assert_eq!(answer.steps.iter().map(|s| (s.tool.as_str(), s.result.as_str())).collect::<Vec<_>>(), [("calculate", "42")]);
    let timings = answer.timings.unwrap();
    assert_eq!((timings.written, timings.cost_usd), (30, None), "it costs nothing");
    // A window that put the pieces together where each says it goes has the same: the text it was shown first is gone.
    let (mut shown, mut thought) = (String::new(), String::new());
    while let Ok(e) = ear.try_recv() {
        if e.kind == "message.delta" {
            let put = |have: &mut String, piece: &str, at: &str| {
                let (piece, at) = (e.data[piece].as_str().unwrap(), e.data[at].as_u64().unwrap() as usize);
                have.truncate(at);
                have.push_str(piece);
            };
            put(&mut shown, "text", "text_at");
            put(&mut thought, "thought", "thought_at");
        }
    }
    assert_eq!((shown.as_str(), thought.trim_end()), ("It is 42.", "Six sevens,\nso 42."));
    // Named by the same model: it is at home. Nothing on this computer was loaded for any of it.
    for _ in 0..500 {
        if w.sessions.get(&session.id).unwrap().title == "Six times seven" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(w.sessions.get(&session.id).unwrap().title, "Six times seven");
    assert!(w.stand.asked.lock().unwrap().is_empty() && w.chat.models_in_use().is_empty());

    // How it thinks is not known: on or off. It has no account.
    assert!(w.chat.change(&session.id, None, None, Some("high")).await.unwrap_err().to_string().contains("only be off or on"));
    w.chat.change(&session.id, None, None, Some("on")).await.unwrap();
    assert!(w.chat.set_account(&session.id, Some("a")).unwrap_err().to_string().contains("no account"));
    // One that is not there cannot be begun with, nor changed to.
    assert!(w.chat.start(None, Some("own/vllm/other")).await.unwrap_err().to_string().contains("had no model called other"));
    assert!(w.chat.change(&session.id, None, Some("own/gone/x"), None).await.unwrap_err().to_string().contains("not in Demido any more"));
    w.end().await;
}

#[tokio::test]
async fn a_conversation_is_kept_to_what_the_server_gives_the_model() {
    let (w, server) = with_server("own-server-room").await;
    let session = w.chat.start(None, Some(MODEL)).await.unwrap();
    assert_eq!(w.chat.context_use(&session.id).unwrap().limit, 40960, "as the server says");
    let own = w.chat.providers().unwrap().own().clone();
    let said = |context| OwnModelChange { model: "Qwen/Qwen3-8B".into(), chosen: None, said: Some(OwnSaid { context_length: context, ..OwnSaid::default() }) };
    own.change_model("vllm", said(Some(16384))).unwrap();
    assert_eq!(w.chat.context_use(&session.id).unwrap().limit, 16384, "as the person says");
    own.change_model("vllm", said(None)).unwrap();
    // A server that says nothing of it is taken to give little.
    let house = Server::new(OwnKind::Other).await;
    own.add(NewOwnServer { name: Some("House".into()), address: house.address.clone(), ..NewOwnServer::default() }).await.unwrap();
    let other = w.chat.start(None, Some("own/house/house-model")).await.unwrap();
    assert_eq!(w.chat.context_use(&other.id).unwrap().limit, 4096);

    // Too long all the same: made shorter once and answered, with what the refusal said it holds kept.
    for n in 0..6 {
        w.sessions.add(&session.id, "user", &format!("Tell me about river {n}."), "done", None).unwrap();
        w.sessions.add(&session.id, "assistant", &format!("River {n} is long."), "done", Some(MODEL)).unwrap();
    }
    server.will([
        Says::Refuses(
            400,
            json!({ "error": { "message": "This model's maximum context length is 8192 tokens. However, your request has 9000 input tokens.", "type": "BadRequestError", "code": 400 } }),
        ),
        says("The person asked about six rivers."),
        says("The longest is river 5."),
    ]);
    w.chat.say(&session.id, "Which is the longest?").unwrap();
    let answer = w.answered(&session.id).await;
    assert_eq!((answer.state.as_str(), answer.content.as_str()), ("done", "The longest is river 5."), "{:?}", answer.problem);
    assert_eq!(w.sessions.summaries(&session.id).unwrap().len(), 1);
    assert_eq!(w.chat.context_use(&session.id).unwrap().limit, 8192);
    w.end().await;
}

#[tokio::test]
async fn agents_use_a_server_of_ones_own_only_when_the_person_names_it() {
    let (w, _server) = with_server("own-server-agents").await;
    let ids = async || w.chat.roster().await.unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids().await, ["small", "big"]);
    // By its name, or with all of the person's servers: no limit for the month is needed, as it costs nothing.
    w.settings.set("agents.models", json!(format!("small, {MODEL}"))).unwrap();
    assert_eq!(ids().await, ["small", MODEL]);
    w.settings.set("agents.models", json!("")).unwrap();
    w.settings.set("agents.providers", json!("own, openrouter")).unwrap();
    let roster = w.chat.roster().await.unwrap();
    assert_eq!(roster.len(), 3);
    assert!(roster[2].elsewhere && roster[2].label.contains("costs nothing"), "{}", roster[2].label);
    let session = w.chat.start(None, Some("small")).await.unwrap();
    let agent = crate::chat::agents::Agent { model: Some(MODEL.into()), chosen_by: "model", fresh: true, note: None };
    assert_eq!(w.chat.make_room(&session, agent.clone()).await, agent, "asked as it is: there is no money to run out of");
    // It is not tried, so copying work goes to it only when the person says so.
    let stop = std::sync::atomic::AtomicBool::new(false);
    assert!(w.chat.copies_as_well(MODEL, "small", &stop).await.unwrap_err().contains("is not tried"));
    w.end().await;
}

#[tokio::test]
async fn a_schedule_leaves_a_run_out_while_its_server_is_off() {
    use crate::schedules::{New, Scheduler, Schedules, When};
    let (w, server) = with_server("own-server-schedule").await;
    let schedules = Arc::new(Schedules::new(w.db.clone()).in_zone(jiff::tz::TimeZone::get("Europe/Rome").unwrap()));
    let s = Scheduler::new(schedules, w.sessions.clone(), w.chat.clone(), w.events.clone()).quicker(Duration::from_secs(10), Duration::from_secs(2));
    // A limit in money says nothing about one that costs none.
    let new = New { said: "news at 7".into(), what: "Give me the news".into(), when: When::Daily { at: "07:00".into() }, model: Some(MODEL.into()), limit_month_usd: Some(0.0), ..New::default() };
    let made = s.make(&new).await.unwrap();
    server.will([says("Nothing new.")]);
    let run = s.run(&made.id, true).await.unwrap();
    assert_eq!((run.state.as_str(), run.note.as_str()), ("done", "Nothing new."));

    // Its computer is off: left out, and no failure, so the schedule goes on.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    w.db.with(|c| c.execute("UPDATE own_servers SET address = ?1", [format!("http://{free}/v1")])).unwrap();
    let run = s.run(&made.id, false).await.unwrap();
    assert_eq!((run.state.as_str(), json!(run.why)), ("skipped", json!("server")));
    assert!(run.note.contains("did not answer, so this run was left out") && run.note.contains("Nothing answers at"), "{}", run.note);
    let after = s.schedules().get(&made.id).unwrap();
    assert_eq!((after.state.as_str(), after.failures), ("on", 0));
    assert_eq!(w.sessions.messages(&made.session_id).unwrap().len(), 2, "nothing was said in its session");
    w.end().await;
}

#[tokio::test]
async fn one_that_runs_once_waits_for_its_server_and_never_runs_twice() {
    use super::schedules::due_since_an_hour;
    use crate::schedules::{Change, New, Scheduler, Schedules, When};
    let (w, server) = with_server("own-server-once").await;
    let schedules = Arc::new(Schedules::new(w.db.clone()));
    let s = Scheduler::new(schedules, w.sessions.clone(), w.chat.clone(), w.events.clone()).quicker(Duration::from_secs(10), Duration::from_secs(2));
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let is_at = |address: String| w.db.with(|c| c.execute("UPDATE own_servers SET address = ?1", [format!("{address}/v1")])).unwrap();
    let make = async |what: &str| {
        let when = When::Once { at_ms: crate::now_ms() + 3_600_000 };
        let made = s.make(&New { said: what.into(), what: what.into(), when, model: Some(MODEL.into()), ..New::default() }).await.unwrap();
        due_since_an_hour(&w, &made.id);
        made.id
    };
    let now = |id: &str| s.schedules().get(id).unwrap();
    let ran = |id: &str| s.schedules().runs(id, 10).unwrap().into_iter().map(|r| (r.state, r.note)).collect::<Vec<_>>();
    let told = |kind: &str| w.events.after(0, 500).unwrap().into_iter().filter(|e| e.kind == kind).count();

    // Its computer is off at its time: it stays due, and says since when it waits, once.
    let news = make("Give me the news").await;
    is_at(format!("http://{free}"));
    for _ in 0..3 {
        s.look(crate::now_ms()).await;
    }
    let waits = now(&news);
    assert_eq!((waits.state.as_str(), waits.waits_for.as_deref(), ran(&news).len()), ("on", Some("The server its model is on does not answer."), 0));
    assert!(waits.waits_since.is_some_and(|at| crate::now_ms() - at < 60_000));
    assert_eq!(waits.waits_kind, Some(crate::schedules::Why::Server));
    assert_eq!((told("schedule.waiting"), told("schedule.started")), (1, 0));
    // Paused and turned on, or told in other words, it goes on waiting.
    for state in ["paused", "on"] {
        s.schedules().change(&news, &Change { state: Some(state.into()), ..Change::default() }).unwrap();
    }
    s.schedules().change(&news, &Change { what: Some("Give me the news of today".into()), when: Some(waits.when.clone()), ..Change::default() }).unwrap();
    assert_eq!((now(&news).state.as_str(), now(&news).waits_since), ("on", waits.waits_since));

    // The computer is on again: it runs, late, and only once.
    is_at(server.address.clone());
    server.will([says("Nothing new.")]);
    s.look(crate::now_ms()).await;
    s.look(crate::now_ms()).await;
    assert_eq!(ran(&news), [("done".to_string(), "Nothing new.".to_string())]);
    assert_eq!((now(&news).state.as_str(), now(&news).waits_since, now(&news).waits_for), ("done", None, None));

    // One the person ran by hand while it waited has run.
    let poem = make("Write a poem").await;
    is_at(format!("http://{free}"));
    s.look(crate::now_ms()).await;
    assert_eq!(s.run(&poem, true).await.unwrap().state, "skipped", "the server is still off");
    assert_eq!(now(&poem).state, "on", "so it still waits");
    is_at(server.address.clone());
    server.will([says("Roses.")]);
    assert_eq!(s.run(&poem, true).await.unwrap().state, "done");
    s.look(crate::now_ms()).await;
    assert_eq!((now(&poem).state.as_str(), ran(&poem).len()), ("done", 2));

    // It does not wait for ever.
    let late = make("Water the plants").await;
    is_at(format!("http://{free}"));
    s.look(crate::now_ms()).await;
    w.db.with(|c| c.execute("UPDATE schedules SET waits_since = ?2 WHERE id = ?1", rusqlite::params![late, crate::now_ms() - 8 * 24 * 3_600_000])).unwrap();
    s.look(crate::now_ms()).await;
    let runs = ran(&late);
    let [(state, note)] = &runs[..] else { panic!("one run") };
    assert!(state == "skipped" && note.starts_with("It waited for seven days. The server its model is on did not answer"), "{note}");
    assert_eq!(now(&late).state, "done");
    w.end().await;
}
