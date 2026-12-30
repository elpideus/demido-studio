//! What a person expects of a chat beside its newest messages (DECISIONS G63 to G69): who wrote last and how far it got,
//! any old message with those around it, who has read one, what disappears and what is kept, favourites, a mute that ends,
//! formatting and names that are sent, and all the photos a chat ever held.

use super::*;
use crate::linked::stand_in::{CREW, SURVEY};

struct There {
    linked: Arc<Linked>,
    id: String,
    _home: crate::testing::TempDir,
}

/// Telegram with its long group of 420 messages, of which the newest page is kept.
async fn telegram(name: &str) -> (There, Arc<telegram::StandIn>) {
    let mut w = world(name);
    let since = crate::now_ms();
    let history = std::collections::HashMap::from([(SURVEY.to_string(), stand_in::survey(since))]);
    let s = Arc::new(telegram::StandIn { code: "12345".into(), since, history: Mutex::new(history), ..telegram::StandIn::default() });
    w.linked.telegram = telegram::Way::StandIn(s.clone());
    let linked = Arc::new(w.linked);
    let ask = NewLink { service: "telegram".into(), understood: true, api_id: Some(1), api_hash: Some("h".into()), phone: Some("+15550001".into()), ..NewLink::default() };
    let id = linked.link(ask).await.unwrap().id;
    linked.answer(&id, Answer { code: Some("12345".into()), password: None }).await.unwrap();
    until(|| linked.chats(&id).ok().filter(|c| c.iter().any(|c| c.id == SURVEY))).await;
    linked.lines(&id, SURVEY, true).await.unwrap();
    (There { linked, id, _home: w._home }, s)
}

/// WhatsApp with its group whose messages disappear.
async fn whatsapp(name: &str) -> (There, Arc<whatsapp::StandIn>) {
    let mut w = world(name);
    let s = Arc::new(whatsapp::StandIn { since: crate::now_ms(), ..whatsapp::StandIn::default() });
    w.linked.whatsapp = whatsapp::Way::StandIn(s.clone());
    let linked = Arc::new(w.linked);
    let id = linked.link(NewLink { service: "whatsapp".into(), understood: true, ..NewLink::default() }).await.unwrap().id;
    until(|| linked.chats(&id).ok().filter(|c| c.iter().any(|c| c.id == CREW && c.last_text.contains("north gate")) && c.iter().any(|c| c.favourite.is_some()))).await;
    (There { linked, id, _home: w._home }, s)
}

impl There {
    fn chat(&self, chat: &str) -> Chat {
        self.linked.chats(&self.id).unwrap().into_iter().find(|c| c.id == chat).unwrap()
    }
    fn line(&self, chat: &str, msg: &str) -> Line {
        self.linked.kept(&self.id, chat, None).unwrap().into_iter().find(|l| l.id == msg).unwrap()
    }
}
fn ids(lines: &[Line]) -> Vec<i64> {
    lines.iter().map(|l| l.id.parse().unwrap()).collect()
}

#[tokio::test]
async fn photos_sent_together_are_one_album_once_and_only_where_a_service_has_such() {
    let (t, s) = telegram("demido-linked-album").await;
    let photo = async |t: &There, kind: &str, bytes: &[u8]| more::OutFile {
        upload: t.linked.upload(&t.id, bytes).await.unwrap(),
        kind: kind.into(),
        mime: Some("image/jpeg".into()),
        ..more::OutFile::default()
    };
    let out = more::Outgoing {
        text: "From the hide".into(),
        file: Some(photo(&t, "image", b"a").await),
        more: vec![photo(&t, "video", b"b").await, photo(&t, "image", b"c").await],
        key: Some("al-1".into()),
        ..more::Outgoing::default()
    };
    let first = t.linked.send_full(&t.id, SURVEY, out.clone()).await.unwrap();
    let album = first.extra.as_ref().unwrap()["album"].clone();
    let kept: Vec<Line> = t.linked.kept(&t.id, SURVEY, None).unwrap().into_iter().filter(|l| l.extra.as_ref().is_some_and(|e| e["album"] == album)).collect();
    assert_eq!(kept.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["From the hide", "", ""]);
    assert!(kept.iter().all(|l| l.file), "what was sent is kept as their files");
    // Asked again with its key, it is the same album; its files are gone from where they waited, and that is no matter.
    assert_eq!(t.linked.send_full(&t.id, SURVEY, out).await.unwrap().id, first.id);
    assert_eq!(s.asked.lock().unwrap().iter().filter(|a| a["do"] == "send").count(), 1);
    // Files that do not go together, and a service where each is a message of its own.
    let mixed = more::Outgoing { file: Some(photo(&t, "image", b"d").await), more: vec![photo(&t, "document", b"e").await], ..more::Outgoing::default() };
    assert!(matches!(t.linked.send_full(&t.id, SURVEY, mixed).await, Err(Error::Invalid(_))));
    let (w, _) = whatsapp("demido-linked-album-w").await;
    let two = more::Outgoing { file: Some(photo(&w, "image", b"a").await), more: vec![photo(&w, "image", b"b").await], ..more::Outgoing::default() };
    assert!(matches!(w.linked.send_full(&w.id, CREW, two).await, Err(Error::Invalid(_))));
}

#[tokio::test]
async fn somebodys_number_is_sent_as_a_card_of_its_own() {
    let card = |name: &str, phone: &str| more::Outgoing { contact: Some(more::ContactCard { name: name.into(), phone: phone.into() }), ..more::Outgoing::default() };
    let (t, _) = telegram("demido-linked-card").await;
    let sent = t.linked.send_full(&t.id, "100", card(" Mary\n Anning ", "+44 7700 900-123")).await.unwrap();
    let media = sent.media.unwrap();
    assert_eq!((media["kind"].as_str(), media["name"].as_str(), media["vcard"].as_str()), (Some("contact"), Some("Mary Anning"), Some("TEL:+447700900123")));
    let (w, s) = whatsapp("demido-linked-card-w").await;
    let sent = w.linked.send_full(&w.id, CREW, card("Mary", "+447700900123")).await.unwrap();
    assert_eq!(sent.media.unwrap()["name"], "Mary");
    assert_eq!(s.files.lock().unwrap()[0]["phone"], "+447700900123");
    // Without a number that can be called, or with words that would be lost, it does not go.
    for wrong in [card("Mary", "12"), card(" ", "+447700900123"), more::Outgoing { text: "Call her".into(), ..card("Mary", "+447700900123") }] {
        assert!(matches!(w.linked.send_full(&w.id, CREW, wrong).await, Err(Error::Invalid(_))));
    }
    assert_eq!(s.files.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_group_or_channel_of_telegrams_is_looked_at_before_it_is_joined() {
    let (t, s) = telegram("demido-linked-join").await;
    let about = t.linked.invited(&t.id, "https://t.me/tide_tables").await.unwrap();
    assert_eq!((about["name"].as_str(), about["members"].as_i64(), about["inside"].as_bool()), (Some("Tide tables"), Some(1240), Some(false)));
    assert!(!s.asked.lock().unwrap().iter().any(|a| a["do"] == "group_join"), "looking is not joining");
    let joined = t.linked.join_group(&t.id, "@tide_tables").await.unwrap();
    let chat = t.chat(joined["chat"].as_str().unwrap());
    assert_eq!((chat.name.as_str(), chat.kind.as_str(), joined["waits"].as_bool()), ("Tide tables", "channel", Some(false)));
    // One that was only looked at, joined from the chat itself.
    t.linked.heard(&t.id, Heard::Chats(vec![NewChat { id: "-1000000000701".into(), name: "Reeds".into(), kind: "group".into(), extra: Some(json!({ "left": true })), ..NewChat::default() }])).unwrap();
    t.linked.join_thread(&t.id, "-1000000000701", true).await.unwrap();
    assert_eq!(t.chat("-1000000000701").extra.unwrap()["left"], false);
    // One whose admins let people in: asked, and not in the list as if the person were in it.
    let before = t.linked.chats(&t.id).unwrap().len();
    assert_eq!(t.linked.join_group(&t.id, "https://t.me/+nightwatch").await.unwrap()["waits"], true);
    assert_eq!(t.linked.chats(&t.id).unwrap().len(), before);
}

#[tokio::test]
async fn an_old_message_comes_with_those_around_it_and_what_is_between_is_known_to_be_missing() {
    let (t, s) = telegram("demido-linked-around").await;
    let kept = ids(&t.linked.kept(&t.id, SURVEY, None).unwrap());
    assert!(kept.contains(&420) && !kept.contains(&3), "only the newest page is here: {kept:?}");

    // The quoted message, far above it: itself, what is around it, and after them a gap.
    let got = t.linked.around(&t.id, SURVEY, None, "3").await.unwrap();
    assert_eq!(ids(&got)[..5], [1, 2, 3, 4, 5]);
    assert!(got.last().unwrap().gap, "it does not reach the newest");
    let asked = |what: &str| s.asked.lock().unwrap().iter().filter(|v| v["do"] == what).count();
    assert_eq!(asked("around"), 1);
    t.linked.around(&t.id, SURVEY, None, "3").await.unwrap();
    assert_eq!(asked("around"), 1, "kept now: Telegram is not asked again");

    // Coming down from there, page by page, until it meets the newest: each once, in order, none left out.
    let mut all = ids(&got);
    for _ in 0..20 {
        let next = t.linked.newer(&t.id, SURVEY, None, &all.last().unwrap().to_string()).await.unwrap();
        if next.is_empty() {
            break;
        }
        all.extend(ids(&next));
    }
    assert_eq!(all, (1..=420).collect::<Vec<i64>>());
    assert!(!t.linked.kept(&t.id, SURVEY, None).unwrap().iter().any(|l| l.gap), "nothing is missing any more");

    // One that is not there is said so, in words.
    let gone = t.linked.around(&t.id, SURVEY, None, "9999").await.unwrap_err().to_string();
    assert!(gone.contains("no longer at Telegram"), "{gone}");
}

#[tokio::test]
async fn a_chat_opens_at_a_day_and_all_its_photos_are_found_also_those_that_are_not_here() {
    let (t, _) = telegram("demido-linked-day").await;
    let since = crate::now_ms();
    let got = t.linked.from_time(&t.id, SURVEY, None, since - 30 * 86_400_000).await.unwrap();
    let first = got.iter().position(|l| l.at >= since - 30 * 86_400_000).unwrap();
    assert!(first > 0 && got.len() > first + 10, "with some before it, and those after it");

    let photos = t.linked.find(&t.id, SURVEY, look::Look { kind: Some("photos".into()), ..look::Look::default() }).await.unwrap();
    assert_eq!((ids(&photos.lines), photos.total, photos.whole), (vec![405, 330, 260, 120, 41, 40], Some(6), true));
    // Each of them is a message of its chat like any other now, and nothing pretends that those between them are here.
    assert!(t.linked.around(&t.id, SURVEY, None, "120").await.unwrap().iter().any(|l| l.id == "119"));
    let said = t.linked.find(&t.id, SURVEY, look::Look { q: Some("tide tables".into()), ..look::Look::default() }).await.unwrap();
    assert_eq!(ids(&said.lines), [150]);
}

#[tokio::test]
async fn the_list_says_who_wrote_last_how_far_it_got_and_how_often_the_person_is_named() {
    let (t, _) = telegram("demido-linked-last").await;
    let c = t.chat(SURVEY);
    assert_eq!((c.last_from.as_deref(), c.last_mine, c.unread, c.mentions), (Some("Mary"), false, 6, 1));
    t.linked.read(&t.id, SURVEY).await.unwrap();
    assert_eq!((t.chat(SURVEY).unread, t.chat(SURVEY).mentions), (0, 0));

    let (w, _) = whatsapp("demido-linked-last-wa").await;
    let sent = w.linked.send(&w.id, CREW, "Rope is packed.").await.unwrap();
    let c = w.chat(CREW);
    assert!(c.last_mine && c.last_text == "Rope is packed.");
    assert_eq!(c.last_state, w.line(CREW, &sent.id).state, "its ticks are those of the message");
}

#[tokio::test]
async fn a_groups_ticks_wait_for_everyone_and_who_has_read_is_told_by_name() {
    let (t, _) = whatsapp("demido-linked-readers").await;
    // Both have it, one of the two has read it.
    until(|| Some(t.line(CREW, "c3").state).filter(|s| s.as_deref() == Some("delivered"))).await;
    let who = t.linked.read_by(&t.id, CREW, "c3").await.unwrap();
    let named = |k: &str| who[k].as_array().unwrap().iter().map(|w| w["name"].as_str().unwrap_or("?").to_string()).collect::<Vec<_>>();
    assert_eq!((named("read"), named("delivered"), named("waiting").len()), (vec!["Charles".to_string()], vec!["Mary".to_string()], 0));
    // The last of them reads it: read by all.
    t.linked.heard(&t.id, Heard::Receipt { chat: CREW.into(), ids: vec!["c3".into()], state: "read".into(), who: Some("15550003@s.whatsapp.net".into()), at: Some(crate::now_ms()) }).unwrap();
    assert_eq!(t.line(CREW, "c3").state.as_deref(), Some("read"));
    // One that comes late does not take it back.
    t.linked.heard(&t.id, Heard::Receipt { chat: CREW.into(), ids: vec!["c3".into()], state: "delivered".into(), who: Some("15550003@s.whatsapp.net".into()), at: Some(crate::now_ms()) }).unwrap();
    assert_eq!(t.line(CREW, "c3").state.as_deref(), Some("read"));
}

#[tokio::test]
async fn messages_that_disappear_are_gone_here_too_but_not_one_that_is_kept() {
    let (t, s) = whatsapp("demido-linked-lasting").await;
    assert_eq!(t.chat(CREW).lasting, 604_800);
    let (kept, lasting) = (t.line(CREW, "c1"), t.line(CREW, "c2"));
    assert_eq!((kept.expires, lasting.expires), (None, Some(lasting.at + 604_800_000)));
    // One is kept for everyone, another one is not.
    t.linked.stay(&t.id, CREW, "c5", true).await.unwrap();
    assert_eq!(t.line(CREW, "c5").expires, None);
    assert!(s.asked.lock().unwrap().iter().any(|v| v["do"] == "keep" && v["id"] == "c5" && v["stays"] == true));
    // Their time comes.
    t.linked.db.with(|c| c.execute("UPDATE linked_messages SET expires = 5 WHERE expires IS NOT NULL AND id IN ('c2', 'c5')", [])).unwrap();
    assert_eq!(t.linked.expire().unwrap(), 1);
    let left: Vec<String> = t.linked.kept(&t.id, CREW, None).unwrap().into_iter().map(|l| l.id).collect();
    assert!(!left.contains(&"c2".to_string()) && left.contains(&"c1".to_string()) && left.contains(&"c5".to_string()), "{left:?}");
    // What the person sends there disappears as the others do, and WhatsApp is told so.
    let sent = t.linked.send(&t.id, CREW, "On my way.").await.unwrap();
    assert_eq!(t.line(CREW, &sent.id).expires.map(|e| (e - sent.at) / 1_000), Some(604_800));
    // For good again.
    t.linked.set_chat(&t.id, CREW, more::ChatChange { lasting: Some(0), ..more::ChatChange::default() }).await.unwrap();
    assert_eq!(t.chat(CREW).lasting, 0);
    let sent = t.linked.send(&t.id, CREW, "And this one stays.").await.unwrap();
    assert_eq!(t.line(CREW, &sent.id).expires, None);
}

#[tokio::test]
async fn favourites_keep_their_order_and_a_mute_has_an_end() {
    let (t, s) = whatsapp("demido-linked-favourites").await;
    let order = || {
        let mut all: Vec<(i64, String)> = t.linked.chats(&t.id).unwrap().into_iter().filter_map(|c| Some((c.favourite?, c.id))).collect();
        all.sort();
        all.into_iter().map(|(_, id)| id).collect::<Vec<_>>()
    };
    let (charles, mary) = ("15550002@s.whatsapp.net", "15550003@s.whatsapp.net");
    assert_eq!(order(), [charles, CREW]);
    let favourite = |on: bool| more::ChatChange { favourite: Some(on), ..more::ChatChange::default() };
    t.linked.set_chat(&t.id, mary, favourite(true)).await.unwrap();
    t.linked.set_chat(&t.id, charles, favourite(false)).await.unwrap();
    assert_eq!(order(), [CREW, mary]);
    let told = s.asked.lock().unwrap().iter().rev().find(|v| v["do"] == "favourites").cloned().unwrap();
    assert_eq!(told["chats"], json!([CREW, mary]), "WhatsApp keeps them as one list");

    let until = crate::now_ms() + 3_600_000;
    t.linked.set_chat(&t.id, mary, more::ChatChange { muted_until: Some(until), ..more::ChatChange::default() }).await.unwrap();
    assert_eq!(t.chat(mary).muted_until, until);
    let told = s.asked.lock().unwrap().iter().rev().find(|v| v["do"] == "chat_set").cloned().unwrap();
    assert_eq!(told["muted_until"], json!(until), "in the same milliseconds");
    let past = more::ChatChange { muted_until: Some(5), ..more::ChatChange::default() };
    assert!(t.linked.set_chat(&t.id, mary, past).await.unwrap_err().to_string().contains("still to come"));
}

#[tokio::test]
async fn formatting_goes_beside_telegrams_words_and_whom_a_message_may_name_is_found_by_name() {
    let (t, s) = telegram("demido-linked-formatting").await;
    let marks: Vec<more::Mark> = serde_json::from_value(json!([{ "kind": "bold", "offset": 0, "length": 5 }, { "kind": "mention", "offset": 7, "length": 4, "id": "302" }])).unwrap();
    let out = more::Outgoing { text: "Seven, Alan.".into(), entities: marks, ..more::Outgoing::default() };
    let sent = t.linked.send_full(&t.id, SURVEY, out).await.unwrap();
    let told = s.asked.lock().unwrap().iter().rev().find(|v| v["do"] == "send").cloned();
    if let Some(told) = told {
        assert_eq!(told["entities"][0]["kind"], "bold");
    }
    let kinds = |l: &Line| l.extra.as_ref().and_then(|e| e["entities"].as_array()).map(|a| a.iter().filter_map(|e| e["kind"].as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(kinds(&t.line(SURVEY, &sent.id)), ["bold", "mention"]);

    // Changed, its old formatting goes with the old words.
    t.linked.edit(&t.id, SURVEY, &sent.id, "Eight.", &[], &[]).await.unwrap();
    let now = t.line(SURVEY, &sent.id);
    assert_eq!((now.text.as_str(), kinds(&now).len()), ("Eight.", 0));

    let people = t.linked.people_to_name(&t.id, SURVEY, "gr", None).await.unwrap();
    assert_eq!((people[0]["name"].as_str(), people.as_array().unwrap().len()), (Some("Grace"), 1));
    let (w, _) = whatsapp("demido-linked-names").await;
    let people = w.linked.people_to_name(&w.id, CREW, "", None).await.unwrap();
    let names: Vec<&str> = people.as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(names, ["Charles", "Mary"], "everyone but the person themselves");
}
