//! Folders: their names in any letters, their counts, made, renamed and deleted; and a server that stops answering
//! (DECISIONS Y21 to Y23).

use super::*;

fn folder(name: &str, held: Vec<Held>) -> stand_in::Folder {
    stand_in::Folder { name: name.into(), role: None, held }
}

/// Said by the server as `Entw&APw-rfe` and `&ZeVnLIqe-`: shown, counted, opened and moved to by the name people know.
#[tokio::test]
async fn names_in_any_letters_are_shown_as_they_are() {
    for utf8 in [false, true] {
        let w = world().await;
        {
            let mut b = w.box_.lock().unwrap();
            b.utf8_only = utf8;
            b.folders.retain(|f| f.name != "Drafts");
            b.folders.extend([folder("Entwürfe", vec![]), folder("日本語/受信", vec![held(1, 1), held(2, 2)]), folder("Black & White", vec![])]);
        }
        let account = w.mail.add(mine(&w)).await.unwrap();
        let folders = w.mail.folders(&account.id).await.unwrap();
        let named: Vec<(&str, Option<&str>, Option<i64>)> = folders.iter().map(|f| (f.name.as_str(), f.role.as_deref(), f.unseen)).collect();
        assert!(named.contains(&("Entwürfe", Some("drafts"), Some(0))), "known by its name in German too: {named:?}");
        assert!(named.contains(&("日本語/受信", None, Some(2))) && named.contains(&("Black & White", None, Some(0))), "{named:?}");
        let list = w.mail.refresh(&account.id, "日本語/受信").await.unwrap();
        assert_eq!(subjects(&list), ["Number 2", "Number 1"]);
        w.mail.refresh(&account.id, "INBOX").await.unwrap();
        w.mail.move_message(&account.id, "INBOX", &[101], "Entwürfe").await.unwrap();
        assert_eq!(w.box_.lock().unwrap().held_in("Entwürfe").unwrap().len(), 1);
        let commands = w.box_.lock().unwrap().commands.clone();
        assert_eq!(commands.iter().any(|c| c.contains("Entw&APw-rfe")), !utf8, "{commands:?}");
    }
}

/// The count is the server's, of all there is, and follows what is done here before the server is asked again.
#[tokio::test]
async fn every_folder_counts_all_that_is_not_read() {
    for lacks in [Vec::new(), vec!["LIST-STATUS".to_string()]] {
        let w = world().await;
        {
            let mut b = w.box_.lock().unwrap();
            b.lacks = lacks;
            b.inbox = (1..=80).map(|n| held(n, n)).collect();
            b.folders.push(folder("Lists", (1..=60).map(|n| held(1000 + n, n)).collect()));
        }
        let account = w.mail.add(mine(&w)).await.unwrap();
        w.mail.refresh(&account.id, "INBOX").await.unwrap();
        let count = |name: &str| w.mail.folders_kept(&account.id).unwrap().into_iter().find(|f| f.name == name).and_then(|f| f.unseen);
        assert_eq!(w.mail.unseen().unwrap()[0].count, 80, "not only the fifty listed");
        w.mail.folders(&account.id).await.unwrap();
        assert_eq!((count("INBOX"), count("Lists")), (Some(80), Some(60)));
        w.mail.set_flags(&account.id, "INBOX", &[80, 79], Some(true), None).await.unwrap();
        w.mail.set_flags(&account.id, "INBOX", &[80], Some(true), None).await.unwrap();
        assert_eq!((count("INBOX"), w.mail.unseen().unwrap()[0].count), (Some(78), 78), "one read twice is one");
        w.mail.move_message(&account.id, "INBOX", &[78], "Lists").await.unwrap();
        assert_eq!((count("INBOX"), count("Lists")), (Some(77), Some(61)));
        w.mail.delete_message(&account.id, "INBOX", &[77]).await.unwrap();
        assert_eq!((count("INBOX"), count("Trash")), (Some(76), Some(1)));
        // Put off: not among what waits to be read, until it is back.
        w.mail.snooze(&account.id, "INBOX", &[76], None, Some(now_ms() + 60_000)).unwrap();
        assert_eq!((count("INBOX"), w.mail.unseen().unwrap()[0].count), (Some(75), 75), "the dock and the list say the same");
        w.mail.read_all(&account.id, "INBOX").await.unwrap();
        assert_eq!(count("INBOX"), Some(0));
        assert!(w.box_.lock().unwrap().inbox.iter().all(|h| h.seen), "further back than the list too");
        // As the server says it itself.
        let kept = w.mail.folders_kept(&account.id).unwrap();
        assert_eq!(w.mail.folders(&account.id).await.unwrap(), kept);
    }
}

#[tokio::test]
async fn folders_are_made_renamed_and_deleted_and_no_mail_is_lost() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert_eq!(w.mail.make_folder(&account.id, " Reisen & Züge ", None).await.unwrap(), "Reisen & Züge");
    assert_eq!(w.mail.make_folder(&account.id, "2026", Some("Reisen & Züge")).await.unwrap(), "Reisen & Züge/2026");
    for wrong in ["", "a/b", "a\nb", "a*", "reisen & züge"] {
        assert!(w.mail.make_folder(&account.id, wrong, None).await.is_err(), "{wrong:?}");
    }
    w.mail.move_message(&account.id, "INBOX", &[101], "Reisen & Züge/2026").await.unwrap();
    let there = w.mail.refresh(&account.id, "Reisen & Züge/2026").await.unwrap();
    // Renamed: those in it go along, and what is known of them.
    assert_eq!(w.mail.rename_folder(&account.id, "Reisen & Züge", "Trips").await.unwrap(), "Trips");
    assert_eq!(w.mail.kept(&account.id, "Trips/2026").unwrap().iter().map(|m| m.uid).collect::<Vec<_>>(), [there[0].uid]);
    assert!(w.mail.folders_kept(&account.id).unwrap().iter().all(|f| !f.name.contains("Reisen")));
    // Those the server and other programs count on are left alone, and one with another in it.
    for (name, why) in [("INBOX", "count on"), ("Sent", "count on"), ("Trips", "is in this folder"), ("Nowhere", "no folder")] {
        let said = w.mail.delete_folder(&account.id, name).await.unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    }
    w.mail.delete_folder(&account.id, "Trips/2026").await.unwrap();
    w.mail.delete_folder(&account.id, "Trips").await.unwrap();
    let b = w.box_.lock().unwrap();
    assert!(b.held_in("Trips").is_none());
    assert_eq!(b.held_in("Trash").unwrap().len(), 1, "its mail is in the trash");
}

/// Archived and called spam where the server has no folder for it: it is made, and not asked about.
#[tokio::test]
async fn a_folder_that_is_missing_is_made_for_what_needs_it() {
    let w = world().await;
    w.box_.lock().unwrap().folders.retain(|f| f.name != "Archive");
    let account = w.mail.add(mine(&w)).await.unwrap();
    assert_eq!(w.mail.folder_for_or_new(&account.id, "archive").await.unwrap(), "Archive");
    assert_eq!(w.mail.folder_for_or_new(&account.id, "junk").await.unwrap(), "Junk");
    assert_eq!(w.mail.folder_for_or_new(&account.id, "junk").await.unwrap(), "Junk");
    assert_eq!(w.box_.lock().unwrap().folders.iter().filter(|f| f.name == "Junk").map(|f| f.role).collect::<Vec<_>>(), [Some("\\Junk")], "once, and other programs know what it is for");
}

/// A server that stops answering, at any step, is given up; and the next question goes over a new connection.
#[tokio::test]
async fn a_server_that_stops_answering_is_given_up_everywhere() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    for at in ["LOGIN", "EXAMINE", "FETCH", "STATUS", "LIST", "SEARCH", "STORE", "UID MOVE", "NOOP"] {
        w.box_.lock().unwrap().stops_at = Some(at.into());
        w.mail.drop_lines(None).await;
        let began = std::time::Instant::now();
        let went = match at {
            "SEARCH" => w.mail.search(&account.id, "INBOX", "heron").await.map(|_| ()),
            "STORE" => w.mail.set_flags(&account.id, "INBOX", &[101], Some(true), None).await,
            "UID MOVE" => w.mail.move_message(&account.id, "INBOX", &[101], "Archive").await.map(|_| ()),
            "LIST" => w.mail.folders(&account.id).await.map(|_| ()),
            "LOGIN" => {
                w.mail.drop_lines(Some(&account.id)).await;
                w.mail.refresh(&account.id, "INBOX").await.map(|_| ())
            }
            _ => w.mail.refresh(&account.id, "INBOX").await.map(|_| ()),
        };
        assert!(began.elapsed() < Duration::from_secs(6), "{at}: {:?}", began.elapsed());
        // One that does not answer a NOOP is an old connection that died: a new one is made, and all is well.
        match went {
            Ok(()) => assert_eq!(at, "NOOP", "{at} was not given up"),
            Err(e) => assert!(at != "NOOP" && e.to_string().contains("stopped answering"), "{at}: {e}"),
        }
    }
    w.box_.lock().unwrap().stops_at = None;
    assert_eq!(w.mail.refresh(&account.id, "INBOX").await.unwrap().len(), 2);
    // POP3 the same.
    let pop = stand_in::start_pop(w.box_.clone()).await.unwrap();
    let other = w.mail.add(NewAccount { incoming: Some("pop3".into()), imap_port: Some(pop), address: "two@example.org".into(), username: Some("me@example.org".into()), ..mine(&w) }).await.unwrap();
    for at in ["UIDL", "TOP", "USER"] {
        w.box_.lock().unwrap().stops_at = Some(at.into());
        assert!(w.mail.refresh(&other.id, "INBOX").await.unwrap_err().to_string().contains("stopped answering"), "{at}");
    }
}

/// A rule goes on after the folder it moves mail to is called something else, or one that folder is in.
#[tokio::test]
async fn a_rule_follows_the_folder_it_names() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    let shops = w.mail.make_folder(&account.id, "Shops", None).await.unwrap();
    let bills = w.mail.make_folder(&account.id, "Bills", Some(&shops)).await.unwrap();
    for (from, to) in [("@shop.example", &shops), ("@bill.example", &bills)] {
        w.mail.keep_rule(&Rule { from: from.into(), move_to: Some(to.clone()), on: true, ..Rule::default() }).unwrap();
    }
    let two = w.mail.add(NewAccount { address: "two@example.org".into(), username: Some("me@example.org".into()), label: Some("Work".into()), ..mine(&w) }).await.unwrap();
    w.mail.keep_rule(&Rule { from: "@other.example".into(), account: Some(two.id), move_to: Some(shops.clone()), on: true, ..Rule::default() }).unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    w.mail.rename_folder(&account.id, &shops, "Bought").await.unwrap();
    assert_eq!(w.mail.rules().unwrap().into_iter().map(|r| r.move_to.unwrap()).collect::<Vec<_>>(), ["Bought", "Bought/Bills", "Shops"], "one of another account names a folder of its own");
    for who in ["news@shop.example", "pay@bill.example"] {
        w.box_.lock().unwrap().comes("INBOX", stand_in::message(who, "me@example.org", "Yours", "Wed, 25 Nov 2026 10:00:00 +0000", "Hello."));
    }
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let b = w.box_.lock().unwrap();
    assert_eq!((b.held_in("Bought").unwrap().len(), b.held_in("Bought/Bills").unwrap().len()), (1, 1));
}
