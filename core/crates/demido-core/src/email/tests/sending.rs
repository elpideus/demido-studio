//! Sending: undone, later, tried again, not known, and never twice (DECISIONS Y22, Y28).

use super::*;

fn to_ada(text: &str) -> Outgoing {
    Outgoing { to: "Ada Lovelace <ada@example.org>".into(), subject: "Saturday".into(), text: text.into(), ..Outgoing::default() }
}

fn file(name: &str, text: &str) -> OutFile {
    use base64::Engine as _;
    OutFile { name: name.into(), content_type: None, base64: base64::engine::general_purpose::STANDARD.encode(text) }
}

fn sent(w: &World) -> Vec<stand_in::Sent> {
    w.box_.lock().unwrap().sent.clone()
}

/// The `Message-ID` of what was sent.
fn id_of(data: &str) -> String {
    data.lines().find_map(|l| l.strip_prefix("Message-ID: ")).expect("it has one").trim().to_string()
}

#[tokio::test]
async fn a_mail_waits_can_be_taken_back_with_its_files_and_goes_once() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let draft = w.mail.keep_draft(&account.id, &Draft { to: "ada@example.org".into(), files: Some(vec![file("notes.txt", "One.")]), ..Draft::default() }).await.unwrap();
    assert_eq!(draft.kept_files.iter().map(|f| (f.name.as_str(), f.size)).collect::<Vec<_>>(), [("notes.txt", 4)]);
    let out = Outgoing { key: Some("a-key-of-its-own".into()), draft: Some(draft.id.clone()), files: vec![file("notes.txt", "One.")], ..to_ada("See you at six.") };
    let waits = w.mail.put_out(&account.id, &out, Duration::from_secs(60)).unwrap();
    assert_eq!((waits.state.as_str(), waits.later, waits.files.as_slice()), ("waiting", false, ["notes.txt".to_string()].as_slice()));
    // Said again with the same key (the window did not hear the answer): the same mail.
    assert_eq!(w.mail.put_out(&account.id, &out, Duration::from_secs(60)).unwrap().id, waits.id);
    assert_eq!(w.mail.outbox().unwrap().len(), 1);
    assert!(w.mail.drafts(&account.id).unwrap().is_empty(), "it is no draft while it waits");
    w.mail.send_what_is_due().await.unwrap();
    assert!(sent(&w).is_empty(), "its time has not come");

    let back = w.mail.take_back(&waits.id).unwrap();
    assert_eq!((back.id.as_str(), back.text.as_str(), back.kept_files.len()), (draft.id.as_str(), "See you at six.", 1), "the draft it was, as it was");
    assert_eq!(w.mail.draft_files(&account.id, &back.id).unwrap(), [file("notes.txt", "One.")].map(|f| OutFile { content_type: Some("text/plain".into()), ..f }));
    assert!(w.mail.outbox().unwrap().is_empty());
    assert!(w.mail.take_back(&waits.id).is_err(), "once");

    // Sent now, and once: the same key after it went is still the same mail.
    w.mail.put_out(&account.id, &out, Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    w.mail.put_out(&account.id, &out, Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let all = sent(&w);
    assert_eq!(all.len(), 1);
    assert_eq!(id_of(&all[0].data), "<a-key-of-its-own@example.org>");
    assert!(all[0].data.contains("filename=\"notes.txt\""), "{}", all[0].data);
    assert!(w.mail.drafts(&account.id).unwrap().is_empty() && w.mail.outbox().unwrap().is_empty());
    let kept: i64 = w.mail.db.with(|c| c.query_row("SELECT count(*) FROM email_files", [], |r| r.get(0))).unwrap();
    assert_eq!(kept, 0, "what went leaves no files behind");
    assert!(w.mail.take_back(&waits.id).unwrap_err().to_string().contains("gone already"));
}

#[tokio::test]
async fn wrong_addresses_and_times_are_said_before_anything_waits() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let put = |out: Outgoing| w.mail.put_out(&account.id, &out, Duration::ZERO).map(|_| ()).map_err(|e| e.to_string());
    assert!(put(Outgoing { to: "ada".into(), ..to_ada("x") }).unwrap_err().contains("is not an email address"));
    assert!(put(Outgoing { to: String::new(), ..to_ada("x") }).is_err());
    assert!(put(Outgoing { at: Some(now_ms() - 1000), ..to_ada("x") }).unwrap_err().contains("has passed"));
    assert!(put(Outgoing { at: Some(now_ms() + 400 * 86_400_000), ..to_ada("x") }).is_err());
    assert!(put(Outgoing { key: Some("../../x".into()), ..to_ada("x") }).is_err());
    assert!(w.mail.outbox().unwrap().is_empty());
}

/// Set for later, it goes when its time comes, by the core alone; one whose time passed while nothing ran says so, and one
/// from long ago is not sent unasked.
#[tokio::test]
async fn sent_later_by_the_core_and_late_when_it_was_off() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let keeper = tokio::spawn(w.mail.clone().keep_time());
    w.mail.put_out(&account.id, &Outgoing { at: Some(now_ms() + 600), ..to_ada("On time.") }, Duration::ZERO).unwrap();
    assert!(sent(&w).is_empty());
    until("the mail goes at its time", || sent(&w).len() == 1).await;
    until("it is said to have gone", || said(&w, "email.sent").len() == 1).await;
    assert_eq!(said(&w, "email.sent")[0]["late"], false);
    keeper.abort();

    let past = |id: &str, by: i64| w.mail.db.with(|c| c.execute("UPDATE email_outbox SET due_at = ?2 WHERE id = ?1", rusqlite::params![id, now_ms() - by])).unwrap();
    let hour = w.mail.put_out(&account.id, &Outgoing { at: Some(now_ms() + 60_000), ..to_ada("An hour late.") }, Duration::ZERO).unwrap();
    let days = w.mail.put_out(&account.id, &Outgoing { at: Some(now_ms() + 60_000), ..to_ada("Two days late.") }, Duration::ZERO).unwrap();
    past(&hour.id, 3_600_000);
    past(&days.id, 2 * 86_400_000);
    w.mail.send_what_is_due().await.unwrap();
    assert_eq!(sent(&w).len(), 2);
    assert_eq!(said(&w, "email.sent")[1]["late"], true);
    let held = w.mail.outbox().unwrap();
    assert_eq!(held.iter().map(|m| (m.id.as_str(), m.state.as_str())).collect::<Vec<_>>(), [(days.id.as_str(), "held")]);
    // The person says it may go all the same.
    w.mail.send_at(&days.id, None).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    assert_eq!(sent(&w).len(), 3);
}

/// The connection breaks after the server took the mail: it is not said to be unsent, not sent again, looked for in Sent, and
/// the person has the last word.
#[tokio::test]
async fn a_lost_answer_is_not_known_and_nothing_goes_twice() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.folders(&account.id).await.unwrap();
    w.box_.lock().unwrap().trouble = Trouble::BreaksAfterData;
    let out = w.mail.put_out(&account.id, &to_ada("Once."), Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let now = w.mail.out(&out.id).unwrap();
    assert_eq!(now.state, "unknown", "{now:?}");
    assert!(now.problem.unwrap().contains("broke off after the message was handed over"));
    w.box_.lock().unwrap().trouble = Trouble::None;
    w.mail.send_what_is_due().await.unwrap();
    assert_eq!(sent(&w).len(), 1, "not again by itself");

    // Its server keeps a copy itself, late: found by its key, and then it is known.
    let raw = sent(&w)[0].data.replace('\n', "\r\n").into_bytes();
    w.box_.lock().unwrap().comes("Sent", raw);
    let ago = |id: &str| w.mail.db.with(|c| c.execute("UPDATE email_outbox SET tried_at = tried_at - 20000 WHERE id = ?1", [id])).unwrap();
    ago(&out.id);
    w.mail.send_what_is_due().await.unwrap();
    assert_eq!(w.mail.out(&out.id).unwrap().state, "sent");
    assert_eq!(w.box_.lock().unwrap().held_in("Sent").unwrap().len(), 1, "and no second copy is put there");

    // Never found: it stays not known, until the person says. Sent again on their word, it has the same key.
    w.box_.lock().unwrap().trouble = Trouble::BreaksAfterData;
    let out = w.mail.put_out(&account.id, &to_ada("Twice?"), Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    ago(&out.id);
    w.mail.send_what_is_due().await.unwrap();
    assert_eq!(w.mail.out(&out.id).unwrap().state, "unknown");
    w.box_.lock().unwrap().trouble = Trouble::None;
    w.mail.send_at(&out.id, None).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let all = sent(&w);
    assert_eq!(all.len(), 3);
    assert_eq!(id_of(&all[1].data), id_of(&all[2].data), "a server that has it already can see that it is the same");

    // Demido ends while one goes out: the same.
    let out = w.mail.put_out(&account.id, &to_ada("Cut off."), Duration::from_secs(60)).unwrap();
    w.mail.db.with(|c| c.execute("UPDATE email_outbox SET state = 'sending' WHERE id = ?1", [&out.id])).unwrap();
    assert!(w.mail.take_back(&out.id).unwrap_err().to_string().contains("this moment"));
    w.mail.after_a_start().unwrap();
    assert_eq!(w.mail.out(&out.id).unwrap().state, "unknown");
    w.mail.it_went(&out.id).await.unwrap();
    assert!(w.mail.outbox().unwrap().is_empty());
}

/// A server that cannot now is tried again; one that says no is not, and nobody got the mail.
#[tokio::test]
async fn trouble_before_the_text_is_not_sent_and_says_which() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.box_.lock().unwrap().trouble = Trouble::Busy;
    let out = w.mail.put_out(&account.id, &to_ada("Later then."), Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let now = w.mail.out(&out.id).unwrap();
    assert_eq!((now.state.as_str(), now.tries), ("waiting", 1));
    assert!(now.due_at > now_ms() + 30_000 && now.problem.unwrap().contains("Try again later"));
    w.box_.lock().unwrap().trouble = Trouble::KnowsNobody;
    let gone = w.mail.put_out(&account.id, &Outgoing { cc: "nobody@example.org".into(), ..to_ada("To two.") }, Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let now = w.mail.out(&gone.id).unwrap();
    assert_eq!(now.state, "failed");
    assert!(now.problem.unwrap().contains("nobody@example.org"));
    assert!(sent(&w).is_empty(), "nobody got it");
    // A server that stops answering is given up, and what it stopped at says whether the mail went.
    {
        let mut b = w.box_.lock().unwrap();
        b.trouble = Trouble::None;
        b.stops_at = Some("RCPT".into());
    }
    let stuck = w.mail.put_out(&account.id, &to_ada("Hello?"), Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let now = w.mail.out(&stuck.id).unwrap();
    assert_eq!(now.state, "waiting");
    assert!(now.problem.as_deref().unwrap().contains("stopped answering"), "{now:?}");
    // A model's mail is not tried again behind anybody's back: it hears that it did not go.
    let said = w.mail.send(&account.id, &to_ada("By a model.")).await.unwrap_err().to_string();
    assert!(said.starts_with("The message was not sent"), "{said}");
    assert_eq!(w.mail.outbox().unwrap().len(), 3);
}

/// The message that is answered is marked so, on the server too; one passed on, by the word other mail programs use.
#[tokio::test]
async fn an_answer_marks_what_it_answers_and_is_signed_and_named() {
    let w = world().await;
    let account = w.mail.add(NewAccount { name: Some("Grace Hopper".into()), ..mine(&w) }).await.unwrap();
    assert_eq!(account.name, "Grace Hopper");
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let opened = w.mail.open_message(&account.id, "INBOX", 102).await.unwrap();
    w.mail.send(&account.id, &Outgoing { answers: Some(Answers::to(&opened, "reply")), ..to_ada("Yes.") }).await.unwrap();
    w.mail.send(&account.id, &Outgoing { answers: Some(Answers::to(&opened, "forward")), ..to_ada("Look.") }).await.unwrap();
    let held = w.box_.lock().unwrap().inbox.iter().find(|h| h.uid == 102).cloned().unwrap();
    assert!(held.answered && held.forwarded && !held.seen, "{held:?}");
    let list = w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let m = list.iter().find(|m| m.uid == 102).unwrap();
    assert!(m.answered && m.forwarded);
    assert!(sent(&w)[0].data.contains("From: \"Grace Hopper\" <me@example.org>") || sent(&w)[0].data.contains("From: Grace Hopper <me@example.org>"), "{}", sent(&w)[0].data);
}

/// Mail to another of the person's addresses is answered from that one, so that the main one is not given away; and
/// nothing goes from an address that is not theirs (Y36).
#[tokio::test]
async fn mail_goes_from_another_address_of_the_account_and_from_no_other() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let also = |all: &[&str]| AccountChange { also: Some(all.iter().map(|a| a.to_string()).collect()), ..AccountChange::default() };
    let account = w.mail.change_account(&account.id, &also(&[" Shop@Example.org ", "me@example.org", "", "shop@example.org"])).await.unwrap();
    assert_eq!(account.also, ["shop@example.org"]);
    assert!(w.mail.change_account(&account.id, &also(&["not an address"])).await.is_err());
    assert_eq!(w.mail.account(&account.id).unwrap().also, ["shop@example.org"], "as it was");

    let from = |who: &str| Outgoing { from: Some(who.into()), ..to_ada("From the shop.") };
    w.mail.send(&account.id, &from("Shop@example.org")).await.unwrap();
    let went = sent(&w).pop().unwrap();
    assert!(went.from.eq_ignore_ascii_case("shop@example.org") && went.data.to_lowercase().contains("from: shop@example.org"), "{went:?}");
    let said = w.mail.send(&account.id, &from("boss@example.org")).await.unwrap_err().to_string();
    assert!(said.contains("not an address of"), "{said}");
    let draft = w.mail.keep_draft(&account.id, &Draft { from: "shop@example.org".into(), to: "ada@example.org".into(), ..Draft::default() }).await.unwrap();
    assert_eq!((draft.from.as_str(), w.mail.drafts(&account.id).unwrap()[0].from.as_str()), ("shop@example.org", "shop@example.org"));

    let to = |to: &str| Opened { summary: Summary { from: "Ada <ada@example.org>".into(), to: to.into(), ..Summary::default() }, ..Opened::default() };
    assert_eq!(account.written_to(&to("Shop <SHOP@example.org>, bo@example.org")).as_deref(), Some("shop@example.org"));
    assert_eq!(account.written_to(&to("shop@example.org, me@example.org")), None, "its own is not hidden from who knows it");
    assert_eq!(account.written_to(&to("list@example.org")), None);
    assert_eq!(answer_to(&to("shop@example.org, bo@example.org"), &account.own(), true), (vec!["ada@example.org".into()], vec!["bo@example.org".into()]), "never to oneself");
}

/// Its server was busy, it was to be tried again in a minute, and Demido was closed then for days: it is asked about, as one
/// whose first time passed is.
#[tokio::test]
async fn one_to_be_tried_again_is_not_sent_unasked_days_later() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.box_.lock().unwrap().trouble = Trouble::Busy;
    let out = w.mail.put_out(&account.id, &to_ada("Are you coming tonight?"), Duration::ZERO).unwrap();
    w.mail.send_what_is_due().await.unwrap();
    let waits = w.mail.out(&out.id).unwrap();
    assert_eq!((waits.state.as_str(), waits.tries), ("waiting", 1), "{waits:?}");
    w.box_.lock().unwrap().trouble = Trouble::None;
    let past = |by: i64| w.mail.db.with(|c| c.execute("UPDATE email_outbox SET due_at = ?2 WHERE id = ?1", rusqlite::params![out.id, now_ms() - by])).unwrap();
    past(3 * 86_400_000);
    w.mail.send_what_is_due().await.unwrap();
    assert!(sent(&w).is_empty(), "three days later nobody was asked");
    assert_eq!(w.mail.out(&out.id).unwrap().state, "held");
    // On the person's word it goes; and one that is hours late goes by itself, as before.
    w.mail.send_at(&out.id, None).unwrap();
    past(3_600_000);
    w.mail.send_what_is_due().await.unwrap();
    assert_eq!(sent(&w).len(), 1);
}
