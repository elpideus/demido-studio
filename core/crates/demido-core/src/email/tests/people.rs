//! The people of the person's mail (DECISIONS Y30).

use super::*;

#[tokio::test]
async fn people_come_from_mail_and_the_persons_own_list_is_theirs() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    w.mail.send(&account.id, &Outgoing { to: "\"Carol, the third\" <Carol@Example.org>, bob@example.org".into(), text: "Hi.".into(), ..Outgoing::default() }).await.unwrap();
    let find = |words: &str| w.mail.people(words, false, 8).unwrap().into_iter().map(|p| (p.name, p.address)).collect::<Vec<_>>();
    assert_eq!(find("carol"), [("Carol, the third".to_string(), "carol@example.org".to_string())]);
    assert_eq!(find("love"), [("Ada Lovelace".to_string(), "ada@example.org".to_string())], "who wrote");
    assert_eq!(find("example.org").last().unwrap().1, "ada@example.org", "those written to come before those who only wrote");
    assert!(find("me@example.org").is_empty(), "not the person themself");
    assert!(find("news@herons").len() == 1 && find("nobody at all").is_empty());
    assert!(w.mail.people("", true, 100).unwrap().is_empty(), "nobody is put into their own list for them");

    let ada = w.mail.keep_person(&Person { address: "ada@example.org".into(), name: "Ada L.".into(), note: "Engines".into(), ..Person::default() }, None).unwrap();
    assert!(ada.mine);
    assert_eq!(find("engines"), [("Ada L.".to_string(), "ada@example.org".to_string())], "by the note too");
    let moved = w.mail.keep_person(&Person { address: "ada@engine.example".into(), ..ada }, Some("ada@example.org")).unwrap();
    assert_eq!(moved.address, "ada@engine.example");
    assert_eq!(w.mail.people("", true, 100).unwrap().len(), 1);
    assert!(w.mail.keep_person(&Person { address: "not one".into(), ..Person::default() }, None).is_err());

    // Out as a file and in again.
    let file = w.mail.give_out_people().unwrap();
    assert!(file.contains("BEGIN:VCARD") && file.contains("ada@engine.example"), "{file}");
    w.mail.forget_person("ada@engine.example").unwrap();
    assert!(w.mail.people("", true, 100).unwrap().is_empty());
    assert_eq!(w.mail.take_in_people(&file).unwrap(), 1);
    let back = &w.mail.people("", true, 100).unwrap()[0];
    assert_eq!((back.name.as_str(), back.note.as_str()), ("Ada L.", "Engines"));
    assert!(w.mail.take_in_people("no cards here").is_err());
}

/// A name is its sender's own words. Whatever it holds, it names nobody else and hides no address: what is shown, answered
/// and blocked is who wrote.
#[tokio::test]
async fn a_name_is_never_taken_for_an_address() {
    let w = world().await;
    let account = w.mail.add(mine(&w)).await.unwrap();
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    let written = |name: &str| {
        use base64::Engine as _;
        let name = base64::engine::general_purpose::STANDARD.encode(name);
        stand_in::message(&format!("=?utf-8?B?{name}?= <eve@evil.example>"), "me@example.org", "Hello", "Wed, 25 Nov 2026 10:00:00 +0000", "Hello.")
    };
    let names = ["Lovelace, Ada", "ada@example.org, x", "Ada <ada@example.org>, x", "\"Ada\" <ada@example.org>, \"", "Ada\r\nBcc: ada@example.org;", "Ada\" <ada@example.org>"];
    for name in names {
        w.box_.lock().unwrap().comes("INBOX", written(name));
        let m = w.mail.refresh(&account.id, "INBOX").await.unwrap().remove(0);
        assert_eq!(write::each(&m.from).len(), 1, "one person: {}", m.from);
        assert_eq!(addresses(&m.from), ["eve@evil.example"], "{}", m.from);
        assert!(!m.from.contains(char::is_control), "{:?}", m.from);
        let opened = w.mail.open_message(&account.id, "INBOX", m.uid).await.unwrap();
        assert_eq!(answer_to(&opened, &["me@example.org".into()], true).0, ["eve@evil.example"], "an answer goes to who wrote, and to nobody they name");
        assert_eq!(write::not_an_address(&m.from), None, "it can be written to as it is shown: {}", m.from);
    }
    // Blocked, they are blocked under every name.
    w.mail.treat_person("eve@evil.example", None, Some(true)).unwrap();
    let before = w.box_.lock().unwrap().inbox.len();
    for name in names {
        w.box_.lock().unwrap().comes("INBOX", written(name));
    }
    w.mail.refresh(&account.id, "INBOX").await.unwrap();
    assert_eq!(w.box_.lock().unwrap().inbox.len(), before);
}
