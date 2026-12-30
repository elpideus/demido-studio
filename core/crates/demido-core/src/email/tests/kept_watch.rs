//! New mail noticed with nobody looking, what of it is told, rules, and trouble with an account (DECISIONS Y30, Y31).

use super::*;

fn from(who: &str, subject: &str) -> Vec<u8> {
    stand_in::message(who, "me@example.org", subject, "Wed, 25 Nov 2026 10:00:00 +0000", "Hello.")
}

#[tokio::test]
async fn new_mail_is_noticed_as_it_comes_and_told_as_the_person_wants() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let keeper = tokio::spawn(w.mail.clone().keep_looking());
    until("the server is listened to", || w.box_.lock().unwrap().commands.iter().any(|c| c.ends_with("IDLE"))).await;
    assert!(said(&w, "email.came").is_empty(), "what was there before is not new");
    w.box_.lock().unwrap().comes("INBOX", from("Ada <ada@example.org>", "Told at once"));
    until("it is noticed", || said(&w, "email.came").len() == 1).await;
    let came = &said(&w, "email.came")[0];
    assert_eq!((came["told"].as_bool(), came["count"].as_u64(), came["newest"][0]["subject"].as_str()), (Some(true), Some(1), Some("Told at once")));
    assert_eq!(w.mail.unseen().unwrap()[0].count, 2);
    assert!(w.box_.lock().unwrap().inbox.iter().filter(|h| h.seen).count() == 1, "looking marks nothing");

    // Only from people they know: those they wrote to, and their own list.
    w.mail.settings.as_ref().unwrap().set("email.tell", serde_json::json!("people")).unwrap();
    w.mail.keep_person(&Person { address: "Bob@Example.org".into(), name: "Bob".into(), ..Person::default() }, None).unwrap();
    w.box_.lock().unwrap().comes("INBOX", from("Shop <news@shop.example>", "Not told"));
    until("it is noticed", || said(&w, "email.came").len() == 2).await;
    assert_eq!(said(&w, "email.came")[1]["told"], false);
    w.box_.lock().unwrap().comes("INBOX", from("Bob <bob@example.org>", "Told"));
    until("it is noticed", || said(&w, "email.came").len() == 3).await;
    assert_eq!(said(&w, "email.came")[2]["told"], true);
    assert_eq!(w.mail.account(&account.id).unwrap().problem, None);
    keeper.abort();
}

#[tokio::test]
async fn a_count_that_is_another_without_new_mail_is_said_too() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let counted = || said(&w, "email.counted").iter().map(|e| e["unseen"].as_i64()).collect::<Vec<_>>();
    assert_eq!(counted(), [Some(1)], "the first look at a new account");
    // Read on another device.
    w.box_.lock().unwrap().inbox.iter_mut().for_each(|h| h.seen = true);
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert_eq!(counted(), [Some(1), Some(0)], "and nothing is said while it stays so");
    w.box_.lock().unwrap().comes("INBOX", from("Ada <ada@example.org>", "New"));
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert_eq!((counted().len(), said(&w, "email.came").len()), (2, 1), "new mail says so itself");
}

#[tokio::test]
async fn rules_and_blocked_people_go_before_the_list_and_the_notice() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    w.mail.make_folder(&account.id, "Shops", None).await.unwrap();
    let rule = w.mail.keep_rule(&Rule { from: "@shop.example".into(), move_to: Some("Shops".into()), read: true, on: true, ..Rule::default() }).unwrap();
    w.mail.keep_rule(&Rule { subject: "urgent".into(), star: true, on: true, ..Rule::default() }).unwrap();
    w.mail.treat_person("thief@example.com", None, Some(true)).unwrap();
    {
        let mut b = w.box_.lock().unwrap();
        b.comes("INBOX", from("Shop <news@shop.example>", "Sale"));
        b.comes("INBOX", from("Ada <ada@example.org>", "Urgent: the engine"));
        b.comes("INBOX", from("Thief <Thief@example.com>", "Your account"));
        b.comes("INBOX", from("Bob <bob@example.org>", "Lunch"));
    }
    let list = w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert_eq!(list.iter().take(2).map(|m| (m.subject.as_str(), m.flagged)).collect::<std::collections::BTreeSet<_>>(), [("Lunch", false), ("Urgent: the engine", true)].into());
    assert_eq!(list.len(), 4);
    let b = w.box_.lock().unwrap().folders.iter().map(|f| (f.name.clone(), f.held.iter().map(|h| h.seen).collect::<Vec<_>>())).collect::<Vec<_>>();
    assert!(b.contains(&("Shops".into(), vec![true])) && b.contains(&("Junk".into(), vec![false])), "{b:?}");
    let told = said(&w, "email.came");
    assert_eq!(told.last().unwrap()["count"], 2, "what went elsewhere is not said to be there: {told:?}");
    assert_eq!(w.mail.rules().unwrap()[0].used, 1);
    // With what is there already, on the person's word.
    w.mail.keep_rule(&Rule { id: rule.id.clone(), from: "heron".into(), ..rule }).unwrap();
    assert_eq!(w.mail.use_rule_now(&w.mail.rules().unwrap()[0].id).await.unwrap(), 1);
    assert_eq!(w.box_.lock().unwrap().held_in("Shops").unwrap().len(), 2);
}

/// A password that is refused is said once and not tried again and again, which locks accounts; a new one mends it.
#[tokio::test]
async fn a_refused_password_is_said_once_and_a_new_one_mends_it() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.drop_lines(Some(&account.id)).await;
    w.box_.lock().unwrap().password = "another".into();
    for _ in 0..3 {
        let _ = w.mail.noted(&account, w.mail.refresh(&account.id, "INBOX").await);
    }
    let states = said(&w, "email.account.state");
    assert_eq!(states.len(), 1, "{states:?}");
    assert_eq!(states[0]["refused"], true);
    assert!(w.mail.account(&account.id).unwrap().problem.is_some());
    assert!(w.mail.change_account(&account.id, &AccountChange { password: Some("wrong".into()), ..AccountChange::default() }).await.is_err(), "not kept unless it signs in");
    let now = w.mail.change_account(&account.id, &AccountChange { password: Some("another".into()), ..AccountChange::default() }).await.unwrap();
    assert_eq!(now.problem, None);
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    // Whatever the provider takes for a password: short, with spaces, with letters of any language.
    w.box_.lock().unwrap().password = "un mot été".into();
    w.mail.change_account(&account.id, &AccountChange { password: Some("un mot été".into()), ..AccountChange::default() }).await.unwrap();
}

/// Renamed, signed, and kept from models or the first they use.
#[tokio::test]
async fn an_account_is_renamed_and_models_use_the_one_chosen() {
    let w = world().await;
    let one = w.mail.add(mine(&w)).await.unwrap();
    let two = w.mail.add(NewAccount { address: "two@example.org".into(), username: Some("me@example.org".into()), label: Some("Work".into()), ..mine(&w) }).await.unwrap();
    let for_models = || w.mail.accounts_for_models().unwrap().into_iter().map(|a| a.label).collect::<Vec<_>>();
    assert_eq!(for_models(), ["Home", "Work"]);
    let changed = w
        .mail
        .change_account(&two.id, &AccountChange { label: Some("  Office ".into()), signature: Some("Grace\nNavy".into()), models: Some("first".into()), ..AccountChange::default() })
        .await
        .unwrap();
    assert_eq!((changed.label.as_str(), changed.signature.as_str(), changed.models.as_str()), ("Office", "Grace\nNavy", "first"));
    assert_eq!(for_models(), ["Office", "Home"]);
    assert_eq!(w.mail.accounts().unwrap().iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Home", "Office"], "the person's own order stays");
    w.mail.change_account(&one.id, &AccountChange { models: Some("never".into()), ..AccountChange::default() }).await.unwrap();
    assert_eq!(for_models(), ["Office"]);
    w.mail.change_account(&one.id, &AccountChange { models: Some("first".into()), ..AccountChange::default() }).await.unwrap();
    assert_eq!(w.mail.account(&two.id).unwrap().models, "named", "one is first");
    let blank = w.mail.change_account(&one.id, &AccountChange { label: Some(" ".into()), ..AccountChange::default() }).await.unwrap();
    assert_eq!(blank.label, "me@example.org", "with no name it is called by its address, as when it was added");
}

/// The answer while the person is away, given to a server that offers it, with their own filters still in use.
#[tokio::test]
async fn an_away_answer_is_the_servers_and_leaves_the_persons_filters() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let none = w.mail.away(&account.id).await.unwrap();
    assert!(!none.offered && none.why.is_some(), "a server with no filters says so");
    let port = stand_in::start_sieve(w.box_.clone()).await.unwrap();
    w.mail.sieve_port.store(port, std::sync::atomic::Ordering::Relaxed);
    {
        let mut b = w.box_.lock().unwrap();
        b.scripts.insert("sorting".into(), "keep;".into());
        b.script_in_use = "sorting".into();
    }
    let now = w.mail.away(&account.id).await.unwrap();
    assert!(now.offered && !now.away.on, "{now:?}");
    let on = w.mail.set_away(&account.id, &Away { on: true, text: "Back on Monday.".into(), ..Away::default() }).await.unwrap();
    assert!(on.away.on && on.away.text == "Back on Monday.");
    {
        let b = w.box_.lock().unwrap();
        assert_eq!(b.script_in_use, "demido-away");
        assert!(b.scripts["demido-away"].contains("include :personal \"sorting\"") && b.scripts["sorting"] == "keep;", "{:?}", b.scripts);
    }
    assert_eq!(w.mail.away(&account.id).await.unwrap().away.text, "Back on Monday.");
    let off = w.mail.set_away(&account.id, &Away { on: false, ..on.away }).await.unwrap();
    assert!(!off.away.on && off.away.text == "Back on Monday.", "its words are kept for the next time");
    assert_eq!(w.box_.lock().unwrap().script_in_use, "sorting");
}

/// What the person takes out of the spam folder, or puts back into the inbox, is where they want it: no rule and no block
/// moves it away again, and it is not told as new.
#[tokio::test]
async fn what_the_person_puts_into_the_inbox_stays_there() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    w.mail.treat_person("thief@example.com", None, Some(true)).unwrap();
    w.mail.keep_rule(&Rule { from: "@shop.example".into(), move_to: Some("role:archive".into()), on: true, ..Rule::default() }).unwrap();
    {
        let mut b = w.box_.lock().unwrap();
        b.comes("INBOX", from("Thief <thief@example.com>", "Not spam at all"));
        b.comes("INBOX", from("Shop <news@shop.example>", "The bill"));
    }
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let told = said(&w, "email.came").len();
    for (folder, subject) in [("Junk", "Not spam at all"), ("Archive", "The bill")] {
        let there = w.mail.refresh(&account.id, folder).await.unwrap().into_iter().find(|m| m.subject == subject).unwrap_or_else(|| panic!("{subject} is not in {folder}"));
        w.mail.move_message(&account.id, folder, &[there.uid], "INBOX").await.unwrap();
        for _ in 0..2 {
            let list = w.mail.refresh(&account.id, "INBOX").await.unwrap();
            assert!(list.iter().any(|m| m.subject == subject), "{subject} was taken away again: {:?}", list.iter().map(|m| &m.subject).collect::<Vec<_>>());
        }
    }
    assert_eq!(said(&w, "email.came").len(), told, "none of it is new mail");
}

/// A spam folder that cannot be had hides no other mail, and holds up no rule.
#[tokio::test]
async fn a_blocked_sender_that_cannot_be_moved_hides_nobody_elses_mail() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    w.mail.treat_person("thief@example.com", None, Some(true)).unwrap();
    w.mail.keep_rule(&Rule { subject: "urgent".into(), star: true, on: true, ..Rule::default() }).unwrap();
    {
        let mut b = w.box_.lock().unwrap();
        // It has none, and makes none.
        b.lacks.push("CREATE".into());
        b.comes("INBOX", from("Thief <thief@example.com>", "Your account"));
        b.comes("INBOX", from("Ada <ada@example.org>", "Urgent: the engine"));
    }
    let list = w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert!(list.iter().any(|m| m.subject == "Urgent: the engine" && m.flagged), "{list:?}");
    assert_eq!(said(&w, "email.came").last().unwrap()["count"], 1, "the mail that is not blocked is told");
}
