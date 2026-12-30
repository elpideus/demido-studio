//! The search across all of Demido, over a made-up home: every kind, the order, a part that is slow, what must not turn
//! up, and a very large home.

use super::*;
use crate::db::Db;
use crate::events::EventLog;
use crate::vault::Vault;

const DAY: i64 = 24 * 60 * 60 * 1000;

struct World {
    all: Everything,
    db: Arc<Db>,
    home: crate::testing::TempDir,
    /// The person's own files, beside Demido's.
    files: crate::testing::TempDir,
}

/// A Demido with nothing in it, on a database in a file, as the real one is.
fn empty() -> World {
    let (home, files) = (crate::testing::TempDir::new("demido-search-home"), crate::testing::TempDir::new("demido-search-files"));
    let db = Arc::new(Db::open(&home.join("demido.db")).unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(crate::settings::Settings::load(db.clone(), events.clone()).unwrap());
    let vault = Arc::new(Vault::in_file(&home));
    let sessions = Arc::new(crate::sessions::Sessions::new(db.clone()));
    let runtimes = Arc::new(crate::runtime::Runtimes::new(&home, events.clone(), crate::runtime::Source::default()).unwrap());
    let engine = Arc::new(crate::engine::Engine::new(&home, runtimes, settings.clone(), events.clone(), Arc::new(crate::engine::ProcessLauncher)));
    let chat = Arc::new(crate::chat::Chat::new(sessions.clone(), engine.clone(), events.clone(), settings));
    let schedules = Arc::new(crate::schedules::Schedules::new(db.clone()));
    let places = Arc::new(crate::places::Places::new(db.clone(), &home));
    let all = Everything {
        sessions: sessions.clone(),
        linked: Arc::new(crate::linked::Linked::new(db.clone(), vault.clone(), events.clone(), home.to_path_buf())),
        mail: Arc::new(crate::email::Mail::new(db.clone(), vault, events.clone())),
        vaults: Arc::new(crate::vaults::Vaults::new(places, events.clone(), home.join("deleted"))),
        engine,
        characters: Arc::new(crate::characters::Characters::new(db.clone())),
        schedules: Arc::new(crate::schedules::Scheduler::new(schedules, sessions, chat, events.clone())),
        packages: Arc::new(crate::packages::Packages::new(&home, events.clone())),
        apps: Arc::new(crate::apps::Apps::new(&home)),
        pages: Some(Arc::new(crate::browser::kept::Kept::new(db.clone(), events))),
    };
    World { all, db, home, files }
}

impl World {
    fn sql(&self, sql: &str, params: impl rusqlite::Params) {
        self.db.with(|c| c.execute(sql, params)).unwrap();
    }

    fn account(&self, id: &str, service: &str) {
        self.sql("INSERT INTO linked_accounts (id, service, name, handle, me, state, created_at) VALUES (?1, ?2, 'Sam', '', '7', 'linked', 1)", [id, service]);
    }

    fn chat(&self, account: &str, id: &str, name: &str, kind: &str) {
        self.sql("INSERT INTO linked_chats (account, id, name, kind, last_at) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![account, id, name, kind, now_ms()]);
    }

    fn line(&self, account: &str, chat: &str, id: &str, from: &str, text: &str, days_ago: i64) {
        self.sql(
            "INSERT INTO linked_messages (account, chat, id, from_id, from_name, mine, text, at) VALUES (?1, ?2, ?3, '9', ?4, 0, ?5, ?6)",
            rusqlite::params![account, chat, id, from, text, now_ms() - days_ago * DAY],
        );
    }

    fn mailbox(&self, id: &str, incoming: &str) {
        self.sql(
            "INSERT INTO email_accounts (id, address, label, preset, imap_host, imap_port, smtp_host, smtp_port, username, created_at, incoming) VALUES (?1, ?1 || '@mail.example', '', 'other', 'h', 1, 'h', 1, 'a', 1, ?2)",
            [id, incoming],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn mail(&self, account: &str, folder: &str, uid: i64, from: &str, subject: &str, text: Option<&str>, days_ago: i64, message_id: &str) {
        self.sql(
            "INSERT INTO email_messages (account, folder, uid_validity, uid, from_who, to_who, subject, date, seen, size, kept_at, text, message_id) VALUES (?1, ?2, 1, ?3, ?4, 'me', ?5, ?6, 1, 1, 1, ?7, ?8)",
            rusqlite::params![account, folder, uid, from, subject, now_ms() - days_ago * DAY, text, message_id],
        );
    }

    fn note(&self, path: &str, text: &str) {
        let vault = self.all.vaults.places().own_vault().unwrap();
        let at = PathBuf::from(&vault.path).join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn file(&self, path: &str) {
        let at = self.files.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, "x").unwrap();
    }

    fn session(&self, title: &str, said: &[&str]) -> String {
        let s = self.all.sessions.create(Some(title), "small").unwrap();
        for (i, words) in said.iter().enumerate() {
            self.all.sessions.add(&s.id, if i % 2 == 0 { "user" } else { "assistant" }, words, "done", None).unwrap();
        }
        s.id
    }

    async fn names(&self, words: &str) -> Answer {
        self.all.search(words, None, false, 5).await.unwrap()
    }

    async fn deep(&self, words: &str) -> Answer {
        self.all.search(words, None, true, 5).await.unwrap()
    }
}

/// A trip to Lisbon, in every part of Demido.
fn lisbon() -> World {
    let w = empty();
    w.session("Trip to Lisbon", &["Where do we stay?", "Near the river."]);
    w.session("Bread at home", &["How long does it rise? My train to Lisbon goes at six.", "An hour."]);
    w.account("wa", "whatsapp");
    w.account("tg", "telegram");
    w.chat("wa", "1", "Mara", "direct");
    w.chat("wa", "2", "Lisbon in May", "group");
    w.chat("tg", "3", "Nico", "direct");
    w.line("wa", "1", "m1", "Mara", "The flat in LISBON has two rooms", 2);
    w.line("wa", "2", "m2", "Ada", "Who books the ferry?", 1);
    w.line("tg", "3", "m3", "Nico", "lisbon was lovely", 400);
    w.mailbox("home", "imap");
    w.mail("home", "INBOX", 1, "TAP <tap@air.example>", "Your flight to Lisbon", None, 3, "<a>");
    w.mail("home", "INBOX", 2, "Ada Keller <ada@mail.example>", "Saturday", Some("Shall we meet in Lisbon, by the river?"), 1, "<b>");
    w.note("Travel/Plans.md", "# May\nPack light.\nThree nights in Lisbon, then Porto.");
    w.note("Lisbon.md", "The tram is slow.");
    w.file("travel/Lisbon tickets.pdf");
    w.file("travel/map.png");
    w.all.vaults.places().add(&w.files.display().to_string(), Some("Papers"), "folder").unwrap();
    w.all.characters.create(&crate::characters::NewCharacter { name: "Guide".into(), about: "Knows Lisbon street by street".into(), ..Default::default() }).unwrap();
    w.all.packages.add_skill("---\nname: lisbon-weather\ndescription: What to wear there\n---\nAsk for the month first.").unwrap();
    w
}

fn of<'a>(answer: &'a Answer, kind: &str) -> Vec<&'a Hit> {
    answer.hits.iter().filter(|h| h.kind == kind).collect()
}
fn titles(hits: &[&Hit]) -> Vec<String> {
    hits.iter().map(|h| h.title.clone()).collect()
}

#[tokio::test]
async fn what_things_are_called_is_there_first_and_what_is_in_them_after() {
    let w = lisbon();
    let names = w.names("lisbon").await;
    assert_eq!(names.missed, []);
    assert_eq!(titles(&of(&names, "session")), ["Trip to Lisbon"]);
    assert_eq!(titles(&of(&names, "chat")), ["Lisbon in May"]);
    assert_eq!(titles(&of(&names, "note")), ["Lisbon"]);
    assert_eq!(titles(&of(&names, "character")), ["Guide"]);
    assert_eq!(titles(&of(&names, "tool")).len(), 1);
    assert!(["message", "mail", "file"].iter().all(|k| of(&names, k).is_empty()), "what is in them is not read yet");

    let all = w.deep("lisbon").await;
    assert_eq!(all.missed, []);
    // Every hit of the names is in the deep answer too, under the same key: it takes their place.
    for h in &names.hits {
        assert!(all.hits.iter().any(|d| d.key == h.key), "{} is lost", h.key);
    }
    assert_eq!(titles(&of(&all, "session")), ["Trip to Lisbon", "Bread at home"], "by its name before by what was said");
    let said = of(&all, "session")[1];
    assert_eq!((said.text.as_deref(), said.mine, said.open.hit.as_deref()), (Some("How long does it rise? My train to Lisbon goes at six."), true, Some("Lisbon")));
    assert!(said.open.id.is_some(), "it opens at the message");
    assert!(of(&all, "session")[0].open.id.is_none(), "one found by its name is opened as it is");
    assert_eq!(titles(&of(&all, "message")), ["Mara", "Nico"], "the newest first");
    let mara = of(&all, "message")[0];
    assert_eq!(mara.text.as_deref(), Some("The flat in LISBON has two rooms"));
    assert_eq!((mara.open.of.as_deref(), mara.open.among.as_deref(), mara.open.chat.as_deref(), mara.open.id.as_deref()), (Some("wa"), Some("whatsapp"), Some("1"), Some("m1")));
    assert_eq!(titles(&of(&all, "mail")), ["Your flight to Lisbon", "Saturday"], "a subject before a text");
    assert_eq!((of(&all, "mail")[1].who.as_deref(), of(&all, "mail")[1].text.as_deref()), (Some("Ada Keller"), Some("Shall we meet in Lisbon, by the river?")));
    assert_eq!(titles(&of(&all, "note")), ["Lisbon", "Plans"]);
    let plans = of(&all, "note")[1];
    assert_eq!((plans.open.line, plans.text.as_deref(), plans.within.as_deref()), (Some(3), Some("Three nights in Lisbon, then Porto."), Some("Demido's vault · Travel")));
    let ticket = of(&all, "file")[0];
    assert_eq!((ticket.title.as_str(), ticket.within.as_deref(), ticket.open.id.as_deref()), ("Lisbon tickets.pdf", Some("Papers · travel"), Some("travel/Lisbon tickets.pdf")));
    assert!(ticket.at.is_some(), "when it was changed");
    assert_eq!(all.elsewhere, [Elsewhere { part: "mail".into(), of: "home".into(), name: "home@mail.example".into() }], "more may be on the server, which is not asked");
    // The best first, whatever their kind.
    assert!(all.hits.windows(2).all(|w| w[0].score >= w[1].score));
    assert_eq!(all.hits[0].title, "Lisbon");
}

#[tokio::test]
async fn every_word_must_be_there_wherever_it_is_and_capitals_and_accents_do_not_matter() {
    let w = lisbon();
    // Before the first search: a vault is read once, and followed from then on.
    w.note("Città.md", "Com'è la città?");
    // One word is the chat's name, the other in the message; one the sender's name; one a folder a file is in.
    assert_eq!(titles(&of(&w.deep("mara lisbon").await, "message")), ["Mara"]);
    assert_eq!(titles(&of(&w.deep("ada ferry").await, "message")), ["Lisbon in May"]);
    assert_eq!(titles(&of(&w.deep("travel tickets").await, "file")), ["Lisbon tickets.pdf"]);
    assert_eq!(titles(&of(&w.deep("ada river").await, "mail")), ["Saturday"]);
    assert!(of(&w.deep("mara").await, "message").is_empty(), "the chat's name alone does not find every message in it");
    assert!(w.deep("lisbon tomorrow").await.hits.is_empty());

    w.line("wa", "1", "m9", "Mara", "Sai perché PIOVE?", 1);
    w.mail("home", "INBOX", 3, "Zoë <zoe@mail.example>", "Il caffè", None, 1, "<c>");
    assert_eq!(titles(&of(&w.deep("Perche piovè").await, "message")), ["Mara"]);
    assert_eq!(titles(&of(&w.deep("CITTA").await, "note")), ["Città"]);
    assert_eq!(titles(&of(&w.deep("zoe caffe").await, "mail")), ["Il caffè"]);
    // One that was never opened is found by its first words, which the list knows.
    w.db.with(|c| c.execute("UPDATE email_messages SET preview = 'The grinder is mended.' WHERE uid = 3", [])).unwrap();
    w.mail("home", "INBOX", 4, "Zoë <zoe@mail.example>", "Re: ", Some("The kettle too."), 1, "<d>");
    assert_eq!(titles(&of(&w.deep("kettle").await, "mail")), ["Re: (no subject)"]);
    let deep = w.deep("grinder").await;
    let mended = of(&deep, "mail");
    assert_eq!((titles(&mended), mended[0].text.as_deref()), (vec!["Il caffè".into()], Some("The grinder is mended.")));
    // A phrase, and a word that must not be there.
    assert_eq!(titles(&of(&w.deep("\"two rooms\"").await, "message")), ["Mara"]);
    assert!(of(&w.deep("\"rooms two\"").await, "message").is_empty());
    assert_eq!(titles(&of(&w.deep("lisbon -flat").await, "message")), ["Nico"]);
    // What only a session has asks for sessions alone.
    assert!(w.deep("model:small lisbon").await.hits.iter().all(|h| h.kind == "session"));
    for nothing in ["", "   ", "\"\""] {
        assert_eq!(w.deep(nothing).await, Answer::default());
    }
}

#[tokio::test]
async fn one_letter_wrong_still_finds_a_name_but_never_beside_a_right_one() {
    let w = lisbon();
    for typed in ["lisbom", "lizbon", "lisbn", "lisbbon", "lsibon"] {
        let found = w.names(typed).await;
        assert_eq!(titles(&of(&found, "session")), ["Trip to Lisbon"], "{typed}");
        assert_eq!(of(&found, "session")[0].near, ["Lisbon"], "{typed}: what to mark");
    }
    for typed in ["lizbom", "xisbon", "lsbo", "tripp to parma"] {
        assert!(of(&w.names(typed).await, "session").is_empty(), "{typed}");
    }
    w.session("Lisbom, a brand of shoes", &[]);
    assert_eq!(titles(&of(&w.names("lisbom").await, "session")), ["Lisbom, a brand of shoes"]);
}

#[tokio::test]
async fn what_is_a_letter_off_is_not_shown_nor_counted_beside_what_is_right_elsewhere() {
    let w = empty();
    w.account("tg", "telegram");
    w.chat("tg", "1", "Trail conditions", "group");
    let alone = w.names("train").await;
    assert_eq!((titles(&of(&alone, "chat")), alone.found[0].found), (vec!["Trail conditions".to_string()], 1));
    w.session("Train or ferry", &[]);
    let both = w.names("train").await;
    assert_eq!(titles(&both.hits.iter().collect::<Vec<_>>()), ["Train or ferry"]);
    assert_eq!(both.found.iter().map(|f| f.part.as_str()).collect::<Vec<_>>(), ["sessions"]);
}

#[tokio::test]
async fn the_same_chat_in_two_accounts_of_a_service_says_which() {
    let w = empty();
    for (id, name) in [("a", "Ada"), ("b", "Choir")] {
        w.account(id, "telegram");
        w.sql("UPDATE linked_accounts SET name = ?2 WHERE id = ?1", [id, name]);
        w.chat(id, "1", "Lisbon trip", "group");
        w.line(id, "1", id, "Mara", "Who has the tickets?", 1);
    }
    w.account("c", "whatsapp");
    w.chat("c", "1", "Lisbon trip", "group");
    let all = w.deep("lisbon tickets").await;
    let mut accounts: Vec<_> = of(&all, "message").iter().map(|h| h.within.clone().unwrap_or_default()).collect();
    accounts.sort();
    assert_eq!(accounts, ["Ada", "Choir"]);
    let names = w.names("lisbon").await;
    let one = of(&names, "chat").into_iter().find(|h| h.open.of.as_deref() == Some("c")).unwrap().within.clone();
    assert_eq!(one, None, "the only account of its service is not named");

    // How many there are is said of each account: the window opens one of them at a time.
    w.line("b", "1", "b2", "Mara", "Lisbon it is", 1);
    let mut counts: Vec<_> = w.deep("lisbon").await.found.into_iter().map(|c| (c.of.unwrap_or_default(), c.name, c.found)).collect();
    counts.sort();
    assert_eq!(counts, [("a".to_string(), Some("Ada".to_string()), 1), ("b".into(), Some("Choir".into()), 2), ("c".into(), None, 1)]);
    // Two that are called the same are told apart by their numbers.
    w.sql("UPDATE linked_accounts SET name = 'Ada', handle = '+' || id WHERE service = 'telegram'", []);
    let mut called: Vec<_> = w.names("lisbon").await.found.into_iter().filter_map(|c| c.name).collect();
    called.sort();
    assert_eq!(called, ["Ada +a", "Ada +b"]);
}

#[tokio::test]
async fn the_notes_of_each_vault_are_counted_by_themselves() {
    let w = empty();
    w.note("Lisbon.md", "The tram is slow.");
    w.note("Plans.md", "Three nights in Lisbon.");
    let notes = |a: Answer| -> Vec<(Option<String>, usize)> { a.found.into_iter().filter(|c| c.part == "notes").map(|c| (c.name, c.found)).collect() };
    assert_eq!(notes(w.deep("lisbon").await), [(None, 2)], "the only vault is not named");
    w.file("Lisbon beds.md");
    let garden = w.all.vaults.places().add(&w.files.display().to_string(), Some("Garden"), "vault").unwrap();
    let mut both = notes(w.deep("lisbon").await);
    both.sort();
    assert_eq!(both, [(Some("Demido's vault".to_string()), 2), (Some("Garden".into()), 1)]);
    assert!(w.names("lisbon").await.found.iter().any(|c| c.of.as_deref() == Some(garden.id.as_str()) && c.found == 1), "the names alone are counted in each too");
}

#[tokio::test]
async fn a_session_found_by_its_tag_or_group_says_so() {
    let w = empty();
    let id = w.session("Spring plan", &[]);
    w.all.sessions.set_tags(&id, &["garden".into(), "money".into()], "person").unwrap();
    let home = w.all.sessions.new_group("The garden club").unwrap();
    w.all.sessions.set_group(&id, Some(&home.id)).unwrap();
    for (typed, why) in [("garden", Some("The garden club · garden")), ("spring money", Some("money")), ("plan", None)] {
        let found = w.names(typed).await;
        assert_eq!(found.hits[0].within.as_deref(), why, "{typed}");
    }
}

#[test]
fn a_name_answers_better_the_more_of_it_was_typed() {
    let score = |typed: &str, name: &str, about: &str| by_name(&Query::from(typed), name, about);
    let order = [
        score("mail", "Mail", ""),
        score("mail", "Mail rules", ""),
        score("rul ma", "Mail rules", ""),
        score("ail", "Mail", ""),
        score("post", "Mail", "letters and post"),
        score("etters", "Mail", "letters"),
    ];
    assert!(order.windows(2).all(|w| w[0] > w[1]), "{order:?}");
    assert_eq!(order[5], 0, "a word about it counts from its start");
}

#[tokio::test]
async fn it_says_how_many_there_are_and_only_what_was_asked_for() {
    let w = lisbon();
    for i in 0..30 {
        w.line("tg", "3", &format!("n{i}"), "Nico", "Lisbon again", i);
        w.mail("home", "INBOX", 100 + i, "Ada <ada@mail.example>", &format!("Lisbon {i}"), None, i, &format!("<n{i}>"));
    }
    let all = w.deep("lisbon").await;
    assert_eq!((of(&all, "message").len(), of(&all, "mail").len()), (5, 5));
    let count = |part: &str, among: Option<&str>| all.found.iter().find(|c| c.part == part && c.among.as_deref() == among).map(|c| c.found);
    assert_eq!((count("chats", Some("telegram")), count("chats", Some("whatsapp")), count("mail", None)), (Some(31), Some(2), Some(32)), "the group's name among WhatsApp's");
    let mail = w.all.search("lisbon", Some(&["mail"]), true, 50).await.unwrap();
    assert!(mail.hits.len() == 32 && mail.hits.iter().all(|h| h.kind == "mail"));
    assert!(w.all.search("lisbon", Some(&["keys"]), true, 5).await.unwrap_err().to_string().contains("no \"keys\" to search"));
}

#[tokio::test]
async fn what_is_gone_or_is_not_the_persons_to_see_here_does_not_turn_up() {
    let w = lisbon();
    // Demido's own key and its vault's file, and a hidden file, a program's folder and a link in a place.
    std::fs::write(w.home.join("lisbon-key"), "secret").unwrap();
    w.file(".lisbon-hidden");
    w.file("node_modules/lisbon/index.js");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&*w.home, w.files.join("lisbon-link")).unwrap();
    std::fs::create_dir_all(w.files.join("share/demido")).unwrap();
    std::fs::write(w.files.join("share/demido/demido.db"), "").unwrap();
    std::fs::write(w.files.join("share/demido/lisbon-keys.json"), "").unwrap();
    let all = w.deep("lisbon").await;
    assert_eq!(titles(&all.hits.iter().filter(|h| ["file", "folder"].contains(&h.kind.as_str())).collect::<Vec<_>>()), ["Lisbon tickets.pdf"]);
    // A setting's value is not searched: a key typed into one would be shown.
    w.sql("INSERT INTO settings (key, value, updated_at) VALUES ('x', '\"lisbon-token\"', 1)", []);
    assert!(w.deep("lisbon-token").await.hits.is_empty());

    // A message taken back, a session deleted, a place forgotten, an account removed.
    w.sql("UPDATE linked_messages SET deleted = 1 WHERE id = 'm1'", []);
    let trip = of(&all, "session")[0].open.of.clone().unwrap();
    w.all.sessions.delete(&trip).unwrap();
    let papers = w.all.vaults.places().list().unwrap().into_iter().find(|p| p.name == "Papers").unwrap();
    w.all.vaults.places().forget(&papers.id).unwrap();
    w.sql("DELETE FROM linked_accounts WHERE id = 'tg'", []);
    w.sql("DELETE FROM email_accounts WHERE id = 'home'", []);
    let left = w.deep("lisbon").await;
    assert_eq!((titles(&of(&left, "session")), of(&left, "message").len(), of(&left, "mail").len(), of(&left, "file").len()), (vec!["Bread at home".to_string()], 0, 0, 0));
    assert_eq!(left.elsewhere, []);
}

#[tokio::test]
async fn a_mail_in_two_folders_is_found_once_and_pop3_has_nothing_elsewhere() {
    let w = empty();
    w.mailbox("g", "imap");
    w.mailbox("p", "pop3");
    w.mail("g", "[Gmail]/All Mail", 7, "Ada <ada@mail.example>", "Heron count", None, 1, "<same>");
    w.mail("g", "INBOX", 9, "Ada <ada@mail.example>", "Heron count", None, 1, "<same>");
    w.mail("g", "Sent", 4, "me", "Re: Heron count", None, 0, "<other>");
    let found = w.deep("heron").await;
    let folders: Vec<_> = of(&found, "mail").iter().map(|h| (h.open.folder.clone().unwrap(), h.within.clone().unwrap())).collect();
    assert_eq!(folders, [("Sent".to_string(), "g@mail.example · Sent".to_string()), ("INBOX".to_string(), "g@mail.example".to_string())]);
    assert_eq!(found.elsewhere.iter().map(|e| e.of.as_str()).collect::<Vec<_>>(), ["g"]);
}

#[tokio::test]
async fn a_folder_two_places_reach_is_looked_at_once() {
    let w = empty();
    w.file("work/plan.txt");
    w.all.vaults.places().add(&w.files.display().to_string(), Some("Everything"), "folder").unwrap();
    w.all.vaults.places().add(&w.files.join("work").display().to_string(), Some("Work"), "folder").unwrap();
    let s = w.session("Planning", &[]);
    w.all.sessions.set_folder(&s, Some(&w.files.join("work").display().to_string())).unwrap();
    let found = w.deep("plan.txt").await;
    assert_eq!(of(&found, "file").iter().map(|h| h.within.clone().unwrap()).collect::<Vec<_>>(), ["Work"]);
}

fn answers(title: &'static str) -> Doing {
    apart(move || Ok(Part::of(vec![Hit { title: title.into(), ..Hit::default() }], 5)))
}

#[tokio::test]
async fn a_slow_part_and_a_broken_one_hold_nobody_up_and_are_named() {
    let slow = apart(|| {
        std::thread::sleep(Duration::from_millis(900));
        Ok(Part::default())
    });
    let broken = apart(|| Err(Error::Other("The disk is gone.".into())));
    let fell = apart(|| panic!("made for this test"));
    let from = Instant::now();
    let answer = together(vec![("sessions", answers("Here")), ("mail", slow), ("notes", broken), ("files", fell), ("apps", answers("There"))], Duration::from_millis(150)).await;
    assert!(from.elapsed() < Duration::from_millis(700), "{:?}", from.elapsed());
    assert_eq!(answer.hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Here", "There"]);
    let missed: Vec<_> = answer.missed.iter().map(|m| (m.part.as_str(), m.slow)).collect();
    assert_eq!(missed, [("mail", true), ("notes", false), ("files", false)]);
    assert!(answer.missed[1].why.contains("The disk is gone."));
}

#[tokio::test]
async fn a_search_nobody_waits_for_is_stopped() {
    let w = lisbon();
    let gone = Arc::new(AtomicBool::new(false));
    let wanted = Wanted { gone: gone.clone(), until: Instant::now() + Duration::from_secs(60) };
    let waiting = Waiting(gone);
    assert!(!wanted.no_more());
    drop(waiting);
    assert!(wanted.no_more(), "a request that is given up drops this");
    // Each long search looks, and gives what it had.
    for i in 0..1200 {
        w.line("wa", "1", &format!("x{i}"), "Mara", "lisbon", 1);
    }
    let q = Query::from("lisbon");
    let said = w.all.linked.find_said(None, None, &q, 5, &|| wanted.no_more()).unwrap();
    assert!(!said.whole && said.count.values().sum::<usize>() < 1200);
    let sessions = w.all.sessions.list().unwrap();
    let found = w.all.sessions.find_among(sessions.iter(), "lisbon", true, &|| wanted.no_more()).unwrap();
    assert_eq!(found.iter().map(|f| (f.by_name, f.messages)).collect::<Vec<_>>(), [(true, 0)], "the names it had, and nothing read of what was said");
    let part = w.all.in_chats(&q, true, 5, &wanted).unwrap();
    assert!(part.missed.iter().any(|(slow, _)| *slow), "and it says that it is not all");
}

/// A very large home: 200,000 messages, 5,000 mails, 300 sessions. The numbers are printed (`--nocapture`); the limits
/// here are wide, for a build without optimisation on a busy computer.
#[tokio::test]
async fn a_very_large_home_is_searched_in_a_moment() {
    let w = lisbon();
    w.db.with(|c| {
        c.execute_batch(
            "BEGIN;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200000)
             INSERT INTO linked_messages (account, chat, id, from_id, from_name, mine, text, at, raw)
                SELECT 'tg', 'c' || (i % 500), 'l' || i, '9', 'Nico', 0, 'Così diciamo che domani ' || i || ' we meet at the station and then we go on by train', i, hex(zeroblob(150)) FROM n;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 500)
             INSERT INTO linked_chats (account, id, name, kind) SELECT 'tg', 'c' || i, 'Chat ' || i, 'direct' FROM n;
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
             INSERT INTO email_messages (account, folder, uid_validity, uid, from_who, to_who, subject, date, seen, size, kept_at, text)
                SELECT 'home', 'INBOX', 1, 1000 + i, 'Ada <ada@mail.example>', 'me', 'Letter ' || i, i, 1, 1, 1, replace(hex(zeroblob(40)), '00', 'some words of a letter ') FROM n;
             COMMIT;",
        )
    })
    .unwrap();
    for i in 0..300 {
        w.session(&format!("Talk {i}"), &["What is the plan for the garden?", "Dig first, then plant, and water it in the evening."]);
    }
    w.names("lisbon").await; // The vault is read once.
    let from = Instant::now();
    let names = w.names("lisbon").await;
    let first = from.elapsed();
    let from = Instant::now();
    let all = w.deep("lisbon").await;
    println!("names {first:?}, all {:?}", from.elapsed());
    assert_eq!((names.missed, all.missed.clone()), (vec![], vec![]));
    assert_eq!(titles(&of(&all, "message")), ["Mara", "Nico"], "the two among 200,000");
    assert!(first < Duration::from_millis(400) && from.elapsed() < Duration::from_secs(6));
}

#[tokio::test]
async fn bookmarks_and_the_pages_the_person_was_on_are_found_by_name_and_address() {
    let w = empty();
    let kept = w.all.pages.clone().unwrap();
    let add = |address: &str, title: &str| kept.add(&crate::browser::kept::NewBookmark { address: Some(address.into()), title: title.into(), folder: None }).unwrap();
    add("https://www.herons.example/nests", "Where herons nest");
    kept.visit("mine", "https://www.herons.example/nests", "Where herons nest", now_ms()).unwrap();
    kept.visit("mine", "https://egrets.example/herons", "", now_ms()).unwrap();
    kept.visit("mine", "https://other.example/", "Trains", now_ms()).unwrap();
    let found = w.all.search("herons", None, false, 5).await.unwrap();
    let hits: Vec<(&str, &str, Option<&str>)> = found.hits.iter().map(|h| (h.kind.as_str(), h.title.as_str(), h.open.id.as_deref())).collect();
    assert_eq!(hits.len(), 2, "a page that is a bookmark is there once: {hits:?}");
    assert!(hits.contains(&("bookmark", "Where herons nest", Some("https://www.herons.example/nests"))), "{hits:?}");
    assert!(hits.contains(&("page", "egrets.example/herons", Some("https://egrets.example/herons"))), "one without a title goes by its address: {hits:?}");
    assert!(w.all.search("herons", Some(&["apps"]), false, 5).await.unwrap().hits.is_empty());
}
