//! The lists: the line of text and the signs, searches, messages put off, conversations, moves undone, and mailboxes numbered
//! again (DECISIONS Y24 to Y27).

use super::*;

fn with(head: &str, body: &str) -> Vec<u8> {
    format!("From: Ada <ada@example.org>\r\nTo: me@example.org\r\nDate: Wed, 25 Nov 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\n{head}\r\n\r\n{}", body.replace('\n', "\r\n")).into_bytes()
}

#[tokio::test]
async fn a_list_shows_the_first_words_and_what_came_with_them() {
    let plain = with("Subject: Plain\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64", "R3LDvMOfZSBhdXMgS8O2bG4sCndpciBzZWhlbiB1bnMh");
    let both = with(
        "Subject: Both\r\nContent-Type: multipart/alternative; boundary=a",
        "--a\nContent-Type: text/plain\n\nThe plain words.\n--a\nContent-Type: text/html\n\n<p>The <b>other</b> words.</p>\n--a--\n",
    );
    let html = with("Subject: Html\r\nContent-Type: text/html; charset=utf-8", "<html><head><style>p { color: red }</style></head><body><!-- no --><p>Only&nbsp;in <i>HTML</i></p></body></html>");
    let file = with(
        "Subject: File\r\nContent-Type: multipart/mixed; boundary=m",
        "--m\nContent-Type: multipart/alternative; boundary=a\n\n--a\nContent-Type: text/plain\n\nIt is attached.\n--a--\n--m\nContent-Type: application/pdf; name=\"plan.pdf\"\nContent-Disposition: attachment; filename=\"plan.pdf\"\nContent-Transfer-Encoding: base64\n\nJVBERi0=\n--m--\n",
    );
    let shown = with(
        "Subject: Shown\r\nContent-Type: multipart/related; boundary=r",
        "--r\nContent-Type: text/html\n\n<p>A logo <img src=\"cid:logo\"></p>\n--r\nContent-Type: image/png; name=\"logo.png\"\nContent-ID: <logo>\nContent-Disposition: inline; filename=\"logo.png\"\nContent-Transfer-Encoding: base64\n\niVBORw0KGgo=\n--r--\n",
    );
    let inbox = [plain, both, html, file, shown].into_iter().enumerate().map(|(i, raw)| Held { uid: i as u32 + 1, raw, answered: i == 0, forwarded: i == 1, ..Held::default() }).collect();
    let (w, account) = with_inbox(inbox).await;
    let mut list = w.mail.refresh(&account.id, "INBOX").await.unwrap();
    list.sort_by_key(|m| m.uid);
    let rows: Vec<(&str, Option<&str>, bool)> = list.iter().map(|m| (m.subject.as_str(), m.preview.as_deref(), m.has_files)).collect();
    assert_eq!(
        rows,
        [
            ("Plain", Some("Grüße aus Köln, wir sehen uns!"), false),
            ("Both", Some("The plain words."), false),
            ("Html", Some("Only in HTML"), false),
            ("File", Some("It is attached."), true),
            ("Shown", Some("A logo"), false),
        ]
    );
    assert!(list[0].answered && !list[0].forwarded && list[1].forwarded && !list[1].answered);
    assert!(w.box_.lock().unwrap().inbox.iter().all(|h| !h.seen), "nothing was read for it");
    // Asked once: the next look asks for none of it again.
    let before = w.box_.lock().unwrap().commands.len();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let after = w.box_.lock().unwrap().commands[before..].to_vec();
    assert!(!after.iter().any(|c| c.contains("BODY")), "{after:?}");
}

#[tokio::test]
async fn a_search_goes_by_its_words_and_through_every_folder() {
    let (w, account) = with_inbox((1..=20).map(|n| held(n, n)).collect()).await;
    {
        let mut b = w.box_.lock().unwrap();
        b.inbox[13].flagged = true;
        b.place("Archive").unwrap().push(held(500, 28));
        b.place("Trash").unwrap().push(held(501, 35));
    }
    w.mail.folders(&account.id).await.unwrap();
    let find = async |words: &str, everywhere: bool| subjects(&w.mail.search_far(&account.id, "INBOX", words, everywhere).await.unwrap().mail);
    assert_eq!(find("heron", false).await, ["Number 14", "Number 7"]);
    assert_eq!(find("heron", true).await, ["Number 28", "Number 14", "Number 7"], "the archive too, not the trash");
    assert_eq!(find("heron is:starred", true).await, ["Number 14"]);
    assert_eq!(find("heron -is:starred", true).await, ["Number 28", "Number 7"]);
    assert_eq!(find("from:bob subject:\"number 7\"", false).await, ["Number 7"]);
    assert!(find("from:ada", true).await.is_empty());
    assert!(find("before:2026-11-24", true).await.is_empty());
    assert_eq!(find("after:2026-11-24 heron", false).await.len(), 2);
    assert!(w.mail.search(&account.id, "INBOX", "before:yesterday").await.unwrap_err().to_string().contains("is not a day"));
}

/// A POP3 server has no search: its mail is read through, further back than the list, and once.
#[tokio::test]
async fn a_pop3_search_looks_further_back_than_the_list() {
    let w = world().await;
    w.box_.lock().unwrap().inbox = (1..=130).map(|n| held(n, n)).collect();
    let pop = stand_in::start_pop(w.box_.clone()).await.unwrap();
    let account = w.mail.add(NewAccount { incoming: Some("pop3".into()), imap_port: Some(pop), ..mine(&w) }).await.unwrap();
    assert_eq!(w.mail.refresh(&account.id, "INBOX").await.unwrap().len(), MOST_LISTED);
    let found = w.mail.search_far(&account.id, "INBOX", "heron", false).await.unwrap();
    assert_eq!(subjects(&found.mail), (1..=18).rev().map(|n| format!("Number {}", n * 7)).collect::<Vec<_>>());
    assert!(found.whole);
    // The list is as it was: what was found is not put into it.
    assert_eq!(subjects(&w.mail.kept(&account.id, "INBOX").unwrap()), down(130, 81));
    let before = w.box_.lock().unwrap().pop_commands.len();
    assert_eq!(w.mail.search(&account.id, "INBOX", "heron").await.unwrap().len(), 18);
    let again = w.box_.lock().unwrap().pop_commands[before..].to_vec();
    assert!(!again.iter().any(|c| c.starts_with("RETR") || c.starts_with("TOP")), "read once, and known: {again:?}");
    assert_eq!(subjects(&w.mail.search(&account.id, "INBOX", "subject:\"number 3\" before:2026-11-25").await.unwrap()).len(), 11);
}

/// A POP3 server deletes only as the connection ends. One that could not says so, and so does Demido.
#[tokio::test]
async fn pop3_mail_that_was_not_deleted_is_not_said_to_be() {
    let w = world().await;
    w.box_.lock().unwrap().inbox = (1..=3).map(|n| held(n, n)).collect();
    w.box_.lock().unwrap().lacks.push("QUIT".into());
    let pop = stand_in::start_pop(w.box_.clone()).await.unwrap();
    let account = w.mail.add(NewAccount { incoming: Some("pop3".into()), imap_port: Some(pop), ..mine(&w) }).await.unwrap();
    let uid = w.mail.refresh(&account.id, "INBOX").await.unwrap()[0].uid;
    assert!(w.mail.delete_message(&account.id, "INBOX", &[uid]).await.is_err());
    assert_eq!(subjects(&w.mail.kept(&account.id, "INBOX").unwrap()), ["Number 3", "Number 2", "Number 1"]);
    w.box_.lock().unwrap().lacks.clear();
    w.mail.delete_message(&account.id, "INBOX", &[uid]).await.unwrap();
    assert_eq!(subjects(&w.mail.refresh(&account.id, "INBOX").await.unwrap()), ["Number 2", "Number 1"]);
}

#[tokio::test]
async fn put_off_until_later_and_back_at_the_top() {
    let (w, account) = with_inbox((1..=5).map(|n| held(n, n)).collect()).await;
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert!(w.mail.snooze(&account.id, "INBOX", &[2], None, Some(now_ms() - 5)).is_err());
    w.mail.snooze(&account.id, "INBOX", &[2, 3], None, Some(now_ms() + 3_600_000)).unwrap();
    assert_eq!(subjects(&w.mail.refresh(&account.id, "INBOX").await.unwrap()), ["Number 5", "Number 4", "Number 1"], "out of the list, also when it is asked again");
    assert_eq!(subjects(&w.mail.snoozed(&account.id).unwrap()), ["Number 3", "Number 2"], "those of one time, the newest first");
    // Its time comes, with nobody looking.
    let keeper = tokio::spawn(w.mail.clone().keep_time());
    w.mail.snooze(&account.id, "INBOX", &[2], None, Some(now_ms() + 300)).unwrap();
    until("it comes back", || said(&w, "email.back").len() == 1).await;
    keeper.abort();
    assert_eq!(said(&w, "email.back")[0]["subject"], "Number 2");
    assert_eq!(subjects(&w.mail.refresh(&account.id, "INBOX").await.unwrap()), ["Number 2", "Number 5", "Number 4", "Number 1"], "at the top, as it came now");
    assert_eq!(newest(&w.mail.unseen().unwrap()[0]).subject, "Number 2");
    // Back now, on the person's word: where it was.
    w.mail.snooze(&account.id, "INBOX", &[3], None, None).unwrap();
    assert_eq!(subjects(&w.mail.kept(&account.id, "INBOX").unwrap()), ["Number 2", "Number 5", "Number 4", "Number 3", "Number 1"]);
    // Deleted by another program while it was put off: it does not come back.
    w.mail.snooze(&account.id, "INBOX", &[4], None, Some(now_ms() + 3_600_000)).unwrap();
    w.box_.lock().unwrap().inbox.retain(|h| h.uid != 4);
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert!(w.mail.snoozed(&account.id).unwrap().is_empty());
}

fn in_thread(id: &str, refs: &str, subject: &str, minute: u32) -> Vec<u8> {
    let refs = if refs.is_empty() { String::new() } else { format!("References: {refs}\r\n") };
    format!("From: ada@example.org\r\nTo: me@example.org\r\nSubject: {subject}\r\nDate: Tue, 24 Nov 2026 12:{minute:02}:00 +0000\r\nMessage-ID: <{id}>\r\n{refs}\r\nHello.\r\n").into_bytes()
}

#[tokio::test]
async fn a_conversation_is_whole_and_an_answer_wakes_it() {
    let (w, account) =
        with_inbox(vec![Held { uid: 1, raw: in_thread("one@x", "", "Plans", 1), ..Held::default() }, Held { uid: 2, raw: in_thread("other@x", "", "Else", 2), ..Held::default() }]).await;
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let first = w.mail.open_message(&account.id, "INBOX", 1).await.unwrap();
    w.mail
        .send(
            &account.id,
            &Outgoing {
                to: "ada@example.org".into(),
                subject: "Re: Plans".into(),
                text: "Yes.".into(),
                in_reply_to: first.message_id.clone(),
                references: first.references.clone(),
                ..Outgoing::default()
            },
        )
        .await
        .unwrap();
    w.mail.refresh(&account.id, "Sent").await.unwrap();
    w.mail.snooze(&account.id, "INBOX", &[1], None, Some(now_ms() + 3_600_000)).unwrap();
    let mine = id_in(&w.box_.lock().unwrap().held_in("Sent").unwrap()[0].raw);
    w.box_.lock().unwrap().comes("INBOX", in_thread("three@x", &format!("<one@x> {mine}"), "Re: Plans", 9));
    let list = w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert_eq!(list.iter().filter(|m| m.subject.contains("Plans")).count(), 2, "what was put off is back with its answer: {:?}", subjects(&list));
    let thread = list.iter().find(|m| m.subject == "Re: Plans").unwrap().thread.clone().unwrap();
    let whole = w.mail.conversation(&account.id, &thread).unwrap();
    let mut where_: Vec<(&str, &str)> = whole.iter().map(|m| (m.folder.as_str(), m.subject.as_str())).collect();
    where_.sort_unstable();
    assert_eq!(where_, [("INBOX", "Plans"), ("INBOX", "Re: Plans"), ("Sent", "Re: Plans")], "what the person wrote is in it");
}

fn id_in(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).lines().find_map(|l| l.strip_prefix("Message-ID: ").map(|i| i.trim().to_string())).unwrap()
}

/// Archived, called spam, deleted, moved: put back where they were, on a server that says where they went and on one that
/// does not.
#[tokio::test]
async fn moves_and_deletes_are_undone() {
    for lacks in [vec![], vec!["UIDPLUS".to_string()], vec!["MOVE".to_string()]] {
        let w = world().await;
        w.box_.lock().unwrap().inbox = (1..=6).map(|n| held(n, n)).collect();
        w.box_.lock().unwrap().lacks = lacks.clone();
        let account = w.mail.add(mine(&w)).await.unwrap();
        w.mail.refresh(&account.id, "INBOX").await.unwrap();
        let moved = w.mail.move_message(&account.id, "INBOX", &[3, 4], "Archive").await.unwrap();
        assert_eq!((moved.from.as_str(), moved.to.as_str(), moved.count), ("INBOX", "Archive", 2));
        w.mail.move_back(&account.id, &moved).await.unwrap();
        assert_eq!(subjects(&w.mail.kept(&account.id, "INBOX").unwrap()), down(6, 1), "in the list again without another look: {lacks:?}");
        assert_eq!(subjects(&w.mail.refresh(&account.id, "INBOX").await.unwrap()), down(6, 1), "{lacks:?}");
        let deleted = w.mail.delete_message(&account.id, "INBOX", &[6]).await.unwrap();
        assert_eq!(w.mail.refresh(&account.id, "INBOX").await.unwrap().len(), 5);
        w.mail.move_back(&account.id, &deleted.moved.unwrap()).await.unwrap();
        assert_eq!(subjects(&w.mail.refresh(&account.id, "INBOX").await.unwrap()), down(6, 1));
        {
            let b = w.box_.lock().unwrap();
            assert!(b.held_in("Archive").unwrap().is_empty() && b.held_in("Trash").unwrap().is_empty());
        }
        // Gone from there meanwhile: said, and nothing else is taken for it.
        let moved = w.mail.move_message(&account.id, "INBOX", &[1], "Archive").await.unwrap();
        w.box_.lock().unwrap().place("Archive").unwrap().clear();
        assert!(w.mail.move_back(&account.id, &moved).await.is_err());
    }
}

/// A message that is open while its mailbox is numbered again: what is asked with the numbering it was listed under is never
/// done to another, even when the list was asked for again meanwhile and the same number is somebody else's now.
#[tokio::test]
async fn an_open_message_is_not_taken_for_another_after_a_renumbering() {
    let (w, account) = with_inbox((1..=5).map(|n| held(n, n)).collect()).await;
    let listed = w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let open = listed.iter().find(|m| m.uid == 3).unwrap().clone();
    {
        let mut b = w.box_.lock().unwrap();
        b.uid_validity = 8;
        b.inbox = (1..=5).map(|n| held(n, 20 + n)).collect();
    }
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let at = || In::of(&open);
    assert!(w.mail.open_message(&account.id, at(), 3).await.is_err(), "number 23 is not shown for number 3");
    assert!(w.mail.set_flags(&account.id, at(), &[3], Some(true), None).await.is_err());
    assert!(w.mail.move_message(&account.id, at(), &[3], "Archive").await.is_err());
    assert!(w.mail.delete_message(&account.id, at(), &[3]).await.is_err());
    assert!(w.mail.snooze(&account.id, "INBOX", &[3], Some(open.validity), Some(now_ms() + 60_000)).is_err());
    assert!(w.mail.layout(&account.id, at(), 3, false).await.is_err());
    let b = w.box_.lock().unwrap();
    assert!(b.inbox.len() == 5 && b.inbox.iter().all(|h| !h.seen));
}

#[tokio::test]
async fn the_trash_is_emptied_for_good_and_nothing_else_is() {
    let (w, account) = with_inbox((1..=3).map(|n| held(n, n)).collect()).await;
    w.box_.lock().unwrap().folders.iter_mut().find(|f| f.name == "Trash").unwrap().held = (1..=70).map(|n| held(500 + n, n)).collect();
    assert_eq!(w.mail.empty(&account.id, "Trash").await.unwrap(), 70);
    assert!(w.box_.lock().unwrap().held_in("Trash").unwrap().is_empty());
    assert!(w.mail.empty(&account.id, "INBOX").await.is_err());
    assert_eq!(w.box_.lock().unwrap().inbox.len(), 3);
}
