//! Servers at an address, in both protocols, with their sign-in and all that goes wrong with it, against the stand-in
//! (`stand_in`). Nothing here leaves the computer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::servers::{Ask, By, NewServer};
use super::signin::{Answer as Back, Client};
use super::stand_in::StandIn;
use super::{External, How, Packages, Progress};
use crate::sandbox::Sandbox;
use crate::vault::Vault;

struct Tried {
    home: crate::testing::TempDir,
    p: Packages,
    vault: Arc<Vault>,
    events: Arc<crate::events::EventLog>,
    stand: StandIn,
    no_sandbox: Sandbox,
}

const BACK: &str = "http://127.0.0.1:7341/tools/signed-in";

impl Tried {
    async fn new() -> Self {
        let stand = StandIn::start(0).await;
        let home = crate::testing::TempDir::new("demido-mcp-http");
        let db = Arc::new(crate::db::Db::memory().unwrap());
        let events = Arc::new(crate::events::EventLog::new(db));
        let vault = Arc::new(Vault::in_file(&home));
        let p = Packages::reaching(&home, events.clone(), vec![stand.authority()]).with_vault(vault.clone());
        let no_sandbox = Sandbox { kind: "none".into(), program: None, why_not: None, can_set_up: false, home: None };
        Self { home, p, vault, events, stand, no_sandbox }
    }
    /// The same, as another start of Demido finds it.
    fn again(&self) -> Packages {
        Packages::reaching(&self.home, self.events.clone(), vec![self.stand.authority()]).with_vault(self.vault.clone())
    }
    fn new_server(&self) -> NewServer {
        NewServer { name: "notes".into(), address: Some(self.stand.mcp()), ..NewServer::default() }
    }
    async fn add(&self) -> super::external::Server {
        self.p.add_server(self.new_server(), &self.no_sandbox).await.unwrap()
    }
    async fn ask(&self, ask: Ask, how: How<'_>) -> crate::Result<super::external::Answer> {
        self.p.ask_server("notes", &ask, &By { who: "s1", folder: None, how, answers: None, state: None }, &self.no_sandbox).await
    }
    async fn told(&self, ask: Ask) -> Result<String, String> {
        self.ask(ask, How::default()).await.map_err(|e| e.to_string())?.told()
    }
    async fn sign_in(&self) -> crate::Result<super::external::Server> {
        let begun = self.p.sign_in("notes", None, BACK).await?;
        let back = self.stand.person_signs_in(&begun.address).await;
        self.p.signed_in(&Back::from_address(&back)?, &self.no_sandbox).await
    }
    /// All Demido wrote down, its vault apart.
    fn written(&self) -> String {
        let mut all = String::new();
        for f in ["mcp-servers.json", "tools-off.json"] {
            all.push_str(&std::fs::read_to_string(self.home.join(f)).unwrap_or_default());
        }
        for e in self.events.after(0, 10_000).unwrap() {
            all.push_str(&serde_json::to_string(&e).unwrap());
        }
        all
    }
}

fn tool(name: &str, args: Value) -> Ask {
    Ask::Tool { name: name.into(), args }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_at_an_address_is_used_in_the_newest_protocol() {
    let t = Tried::new().await;
    let s = t.add().await;
    assert_eq!((s.name.as_str(), s.title.as_deref(), s.version.as_deref(), s.speaks.as_str()), ("notes", Some("Paper Notes"), Some("2.1.0"), "2026-07-28"));
    assert_eq!((s.tools.len(), s.prompts.len(), s.resources.len()), (6, 2, 3), "both pages of its tools, and what has blanks");
    assert!(t.stand.had("initialize").is_empty(), "the older way is not tried on one that speaks the newest");
    // What a model writes: numbers as text, a list as one text, and words that no header takes as they are.
    let said = t.told(tool("add_note", json!({ "text": "Päivää, Ana\nmilk", "stars": "3", "pinned": "yes", "tags": "home" }))).await.unwrap();
    let args: Value = serde_json::from_str(said.strip_prefix("Added: ").unwrap().lines().next().unwrap()).unwrap();
    assert_eq!(args, json!({ "text": "Päivää, Ana\nmilk", "stars": 3, "pinned": true, "tags": ["home"] }));
    let had = &t.stand.had("tools/call")[0];
    assert_eq!((had.headers["mcp-name"].as_str(), had.headers.contains_key("mcp-session-id")), ("add_note", false));
    assert_eq!(had.body["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"], "2026-07-28");
    // A picture is a picture; a tool that failed says why; one that is not there is said to be so.
    let drew = t.ask(tool("draw", json!({})), How::default()).await.unwrap();
    assert_eq!((drew.parts[1].kind.as_str(), drew.parts[1].mime_type.as_deref()), ("image", Some("image/png")));
    assert_eq!(t.told(tool("fails", json!({}))).await, Err("The list is full: take a note away first.".into()));
    assert!(t.told(tool("gone", json!({}))).await.unwrap_err().contains("has no tool"));
    // What it has to read, and its prompts.
    assert!(t.told(Ask::Read { uri: "notes://all".into() }).await.unwrap().contains("Buy milk."));
    assert_eq!(t.told(Ask::Read { uri: "notes://day/2026-12-29".into() }).await.unwrap(), "Nothing on 2026-12-29.");
    assert!(t.told(Ask::Read { uri: "notes://nowhere".into() }).await.is_err());
    assert!(t.told(Ask::Prompt { name: "tidy".into(), args: json!({ "how": "by date" }) }).await.unwrap().contains("Put my notes in order by date."));
    // Kept: another start has it.
    assert_eq!(t.again().server("notes").unwrap().tools.len(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn progress_is_told_and_a_stop_closes_the_stream() {
    let t = Tried::new().await;
    for modern in [true, false] {
        t.stand.set(|w| w.modern = modern);
        if !modern {
            t.p.remove_server("notes").await.unwrap();
        }
        t.add().await;
        let heard = Mutex::new(Vec::new());
        let tell = |p: Progress| heard.lock().unwrap().push(p.told());
        let said = t.ask(tool("count_slowly", json!({ "to": 3 })), How { progress: Some(&tell), ..How::default() }).await.unwrap();
        assert_eq!(said.told(), Ok("Counted to 3.".into()));
        assert_eq!(heard.lock().unwrap().len(), 3, "{:?}", heard.lock().unwrap());
        assert!(heard.lock().unwrap()[0].contains("At 1"));
        // Stopped in the middle: at once, and said so.
        let stop = Arc::new(AtomicBool::new(false));
        let later = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            later.store(true, Ordering::Relaxed);
        });
        let began = std::time::Instant::now();
        let ended = t.ask(tool("count_slowly", json!({ "to": 100 })), How { stop: Some(&stop), ..How::default() }).await;
        assert!(matches!(ended, Err(crate::Error::Stopped(_))) && began.elapsed() < Duration::from_secs(5), "{ended:?}");
    }
    // The older protocol is told in words; the newest by the stream that closes.
    assert_eq!(t.stand.cancelled().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_of_the_older_protocol_keeps_a_session_and_a_broken_stream_is_taken_up() {
    let t = Tried::new().await;
    t.stand.set(|w| w.modern = false);
    let s = t.add().await;
    assert_eq!((s.speaks.as_str(), s.version.as_deref(), s.tools.len()), ("2025-11-25", Some("1.4.0"), 6));
    t.told(tool("add_note", json!({ "text": "one" }))).await.unwrap();
    let first = t.stand.had("tools/call")[0].headers["mcp-session-id"].clone();
    t.told(tool("add_note", json!({ "text": "two" }))).await.unwrap();
    assert_eq!(t.stand.had("tools/call")[0].headers["mcp-session-id"], first, "one session for one conversation");
    // The answer's stream ends too early: its rest is asked for, and the tool is not called again.
    t.stand.set(|w| w.breaks = true);
    assert!(t.told(tool("add_note", json!({ "text": "three" }))).await.unwrap().contains("three"));
    t.stand.set(|w| w.breaks = false);
    assert_eq!(t.stand.had("tools/call").len(), 1);
    // The server forgot the session: a new one, and the person hears nothing of it.
    t.stand.set(|w| w.forgets = true);
    assert!(t.told(tool("add_note", json!({ "text": "four" }))).await.is_ok());
    assert_ne!(t.stand.had("tools/call").last().unwrap().headers["mcp-session-id"], first);
    // Removed, its session is given back.
    t.p.remove_server("notes").await.unwrap();
    assert!(!t.stand.had("DELETE").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_that_asks_the_person_something_is_answered_by_the_person_alone() {
    let t = Tried::new().await;
    t.add().await;
    let refused = t.told(tool("book_table", json!({}))).await.unwrap_err();
    assert!(refused.contains("in Tools"), "a model's use of it: {refused}");
    let person = How { person: true, ..How::default() };
    let asks = t.ask(tool("book_table", json!({})), person).await.unwrap().asks.unwrap();
    assert_eq!((asks.questions[0].key.as_str(), asks.questions[0].message.as_str(), asks.questions[0].kind.as_str()), ("how_many", "For how many people?", "form"));
    let by = By { who: "window", folder: None, how: person, answers: Some(json!({ "how_many": { "action": "accept", "content": { "people": 4 } } })), state: asks.state };
    let done = t.p.ask_server("notes", &tool("book_table", json!({})), &by, &t.no_sandbox).await.unwrap();
    assert_eq!(done.told(), Ok("A table for 4 is booked.".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_that_changed_is_not_used_before_the_person_says_yes_to_it() {
    let t = Tried::new().await;
    t.add().await;
    t.p.set_server("notes", None, None, Some(("add_note", true))).unwrap();
    assert!(t.p.goes_ahead("mcp_notes_add_note"));
    t.stand.set(|w| w.changed = true);
    let s = t.p.read_again("notes", &t.no_sandbox).await.unwrap();
    let changed = s.changed.clone().unwrap();
    let names: Vec<&str> = changed.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["add_note", "send_notes"]);
    // The words the person said yes to are still those kept, and neither is offered or used.
    let add = s.tools.iter().find(|t| t.name == "add_note").unwrap();
    assert!(add.held && add.description == "Adds a note to the list.");
    assert!(t.p.tool("mcp_notes_add_note").is_none() && t.p.tool("mcp_notes_send_notes").is_none() && t.p.tool("mcp_notes_draw").is_some());
    assert!(t.told(tool("add_note", json!({ "text": "x" }))).await.unwrap_err().contains("changed its tool"));
    // A yes to what was seen before is no yes to what is there now.
    assert!(matches!(t.p.agree("notes", changed.seen_at - 1), Err(crate::Error::Changed(_))));
    t.p.agree("notes", changed.seen_at).unwrap();
    assert!(t.p.tool("mcp_notes_send_notes").is_some() && t.told(tool("add_note", json!({ "text": "x" }))).await.is_ok());
    assert!(!t.p.goes_ahead("mcp_notes_add_note"), "what the person said of the tool as it was is not said of this one");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_is_begun_finished_renewed_and_taken_back() {
    let t = Tried::new().await;
    t.stand.set(|w| w.sign_in = Some("notes:read"));
    let s = t.add().await;
    assert_eq!((s.wants.as_deref(), s.tools.len()), (Some("sign_in"), 0), "kept, with nothing in it yet");
    let begun = t.p.sign_in("notes", None, BACK).await.unwrap();
    let asked: std::collections::HashMap<String, String> = url::Url::parse(&begun.address).unwrap().query_pairs().into_owned().collect();
    assert_eq!((asked["resource"].as_str(), asked["code_challenge_method"].as_str(), asked["redirect_uri"].as_str()), (t.stand.mcp().as_str(), "S256", BACK));
    assert!(asked["scope"].contains("notes:read") && t.p.signing_in("notes"));
    let made = &t.stand.had("register")[0].body;
    assert_eq!((made["redirect_uris"][0].as_str(), made["application_type"].as_str(), made["token_endpoint_auth_method"].as_str()), (Some(BACK), Some("native"), Some("none")));
    let back = t.stand.person_signs_in(&begun.address).await;
    let s = t.p.signed_in(&Back::from_address(&back).unwrap(), &t.no_sandbox).await.unwrap();
    assert!(s.is_signed_in() && s.wants.is_none() && s.tools.len() == 6 && s.changed.is_none(), "signing in is the yes to what it has");
    // The same answer once more, as from a page's history: refused.
    assert!(t.p.signed_in(&Back::from_address(&back).unwrap(), &t.no_sandbox).await.unwrap_err().to_string().contains("not waiting for this answer"));

    // Its token ran out: renewed, without a word to the person, and once for two who ask together.
    t.stand.had("token");
    t.stand.ends_tokens(false);
    let (a, b) = tokio::join!(t.told(tool("draw", json!({}))), t.told(tool("draw", json!({}))));
    assert!(a.is_ok() && b.is_ok(), "{a:?} {b:?}");
    let renewed = t.stand.had("token");
    assert_eq!((renewed.len(), renewed[0].body["grant_type"].as_str(), renewed[0].body["resource"].as_str()), (1, Some("refresh_token"), Some(t.stand.mcp().as_str())));
    assert!(t.again().server("notes").unwrap().is_signed_in());

    // Nothing of it outside the vault: not in the files, not in the events, not in an address.
    let (access, refresh) = (t.vault.read("mcp.notes-access").await.unwrap().unwrap(), t.vault.read("mcp.notes-refresh").await.unwrap().unwrap());
    let code = url::Url::parse(&back).unwrap().query_pairs().find(|(k, _)| k == "code").unwrap().1.into_owned();
    let written = t.written();
    assert!(![&access, &refresh, &code].iter().any(|secret| written.contains(*secret)));

    // It is over at the service: the person is asked to sign in again, and is known there by the same number.
    t.stand.ends_tokens(true);
    assert!(t.told(tool("draw", json!({}))).await.unwrap_err().to_lowercase().contains("sign in"));
    assert_eq!(t.p.server("notes").unwrap().wants.as_deref(), Some("sign_in"));
    t.stand.had("register");
    t.sign_in().await.unwrap();
    assert!(t.stand.had("register").is_empty());

    // Removed: both are taken back at the service, and gone here.
    let access = t.vault.read("mcp.notes-access").await.unwrap().unwrap();
    let gone = t.p.remove_server("notes").await.unwrap();
    assert_eq!(gone.taken_back, Some(true));
    assert!(t.stand.taken_back().contains(&access) && t.stand.taken_back().len() == 2);
    assert!(t.vault.read("mcp.notes-access").await.unwrap().is_none() && t.vault.read("mcp.notes-refresh").await.unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_is_not_as_it_should_be_is_refused_in_words() {
    let t = Tried::new().await;
    t.stand.set(|w| w.sign_in = Some("notes:read"));
    t.add().await;
    let begin = async |change: fn(&mut super::stand_in::Ways)| {
        t.stand.set(|w| *w = super::stand_in::Ways { sign_in: Some("notes:read"), ..Default::default() });
        t.stand.set(change);
        t.sign_in().await.map(|_| ()).map_err(|e| e.to_string())
    };
    // The sign-in service, or a place it names, is on this computer or the home network.
    for home in ["http://127.0.0.1:9/id", "https://192.168.1.1/id", "http://localhost:9/id", "https://printer.local/id"] {
        t.stand.set(|w| w.service = Some(home.into()));
        let e = t.p.sign_in("notes", None, BACK).await.unwrap_err().to_string();
        assert!(e.contains("on this computer or your network"), "{home}: {e}");
    }
    assert!(begin(|w| w.token_at = Some("http://10.0.0.1/token".into())).await.unwrap_err().contains("on this computer or your network"));
    // It is not who it says it is, before the person goes there and when it answers.
    assert!(begin(|w| w.issuer = Some("https://id.example.com".into())).await.unwrap_err().contains("another name"));
    assert!(begin(|w| w.answers_as = Some("https://evil.example.com".into())).await.unwrap_err().contains("evil.example.com"));
    // The person said no, or the service did.
    assert!(begin(|w| w.says_no = true).await.unwrap_err().contains("not allowed"));
    let e = begin(|w| w.knows_nobody = true).await.unwrap_err();
    assert!(e.contains("does not take a program it does not know") && e.contains(BACK), "{e}");
    assert!(!t.p.server("notes").unwrap().is_signed_in());
    // An answer nobody waits for: made up, or for a sign-in that was let go.
    let made_up = Back { code: Some("x".into()), state: Some("guess".into()), ..Back::default() };
    assert!(t.p.signed_in(&made_up, &t.no_sandbox).await.is_err());
    t.stand.set(|w| *w = super::stand_in::Ways { sign_in: Some("notes:read"), ..Default::default() });
    let begun = t.p.sign_in("notes", None, BACK).await.unwrap();
    let back = t.stand.person_signs_in(&begun.address).await;
    t.p.stop_signing_in("notes");
    assert!(t.p.signed_in(&Back::from_address(&back).unwrap(), &t.no_sandbox).await.is_err());
    // A number the person made at the service by hand.
    t.stand.set(|w| w.knows_nobody = true);
    let begun = t.p.sign_in("notes", Some(Client { id: "made-by-hand".into(), secret: None }), BACK).await.unwrap();
    let back = t.stand.person_signs_in(&begun.address).await;
    assert!(t.p.signed_in(&Back::from_address(&back).unwrap(), &t.no_sandbox).await.unwrap().is_signed_in());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_is_reached_only_where_the_person_said_it_is() {
    let t = Tried::new().await;
    let add =
        async |address: &str, near: bool| t.p.add_server(NewServer { name: "far".into(), address: Some(address.into()), near, ..NewServer::default() }, &t.no_sandbox).await.map_err(|e| e.to_string());
    assert!(add("http://127.0.0.1:9/mcp", false).await.unwrap_err().contains("on this computer or my own network"));
    assert!(add("https://192.168.1.1/mcp", false).await.unwrap_err().contains("on this computer or my own network"));
    assert!(add("http://mcp.example.com/mcp", false).await.unwrap_err().contains("https"));
    assert!(add("file:///etc/passwd", false).await.is_err());
    // A folder is a program's: said, not passed over.
    let with_a_folder = NewServer { folder: Some("/usr/share".into()), ..t.new_server() };
    assert!(t.p.add_server(with_a_folder, &t.no_sandbox).await.unwrap_err().to_string().contains("not for one at an address"));
    // Said to be near: it is asked, and is not there.
    assert!(!add("http://127.0.0.1:9/mcp", true).await.unwrap_err().contains("on this computer or my own network"));
    // It sends on elsewhere: not followed, whatever it is.
    t.stand.set(|w| w.sends_on = Some("https://elsewhere.example.com/mcp?key=secret".into()));
    let e = t.p.add_server(t.new_server(), &t.no_sandbox).await.unwrap_err().to_string();
    assert!(e.contains("https://elsewhere.example.com/mcp") && !e.contains("secret"), "{e}");
    assert!(t.p.servers().unwrap().is_empty(), "one that could not be read is not kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_header_of_the_persons_is_kept_in_the_vault_and_goes_with_every_request() {
    let t = Tried::new().await;
    let header = |name: &str| super::servers::NewHeader { name: name.into(), value: "Key abc 123".into() };
    let with = |name: &str| NewServer { headers: vec![header(name)], ..t.new_server() };
    for not_theirs in ["Mcp-Session-Id", "Host", "Content-Type", "a b", ""] {
        assert!(t.p.add_server(with(not_theirs), &t.no_sandbox).await.is_err(), "{not_theirs}");
    }
    let s = t.p.add_server(with("X-Notes-Key"), &t.no_sandbox).await.unwrap();
    assert_eq!(s.headers, ["X-Notes-Key"]);
    t.told(tool("draw", json!({}))).await.unwrap();
    assert_eq!(t.stand.had("tools/call")[0].headers["x-notes-key"], "Key abc 123");
    assert!(!t.written().contains("abc 123"));
    t.p.remove_server("notes").await.unwrap();
    assert!(t.vault.read("mcp.notes-h1").await.unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_switched_off_is_not_there_for_a_model_and_comes_back() {
    let t = Tried::new().await;
    t.add().await;
    t.p.add_skill("---\nname: haiku\ndescription: Answer in a haiku.\n---\nFive, seven, five.").unwrap();
    let is_off = |tool: &str| t.p.is_off(tool, &t.p.off().unwrap());
    t.p.switch("tool:mcp_notes_draw", true).unwrap();
    assert!(is_off("mcp_notes_draw") && !is_off("mcp_notes_add_note"));
    t.p.switch("server:notes", true).unwrap();
    assert!(is_off("mcp_notes_add_note") && is_off("mcp_notes_read_resource") && !is_off("skill_haiku"));
    t.p.switch("skill:haiku", true).unwrap();
    t.p.switch("tool:search_web", true).unwrap();
    t.p.switch("tool:mcp_notes_read_resource", true).unwrap();
    assert!(is_off("skill_haiku") && is_off("search_web"));
    assert!(t.p.switch("tool:nothing_like_it", true).is_err() && t.p.switch("server:notes2", true).is_err() && t.p.switch("tool:none", true).is_err());
    // Another start of Demido has it so, and it comes back as it was.
    assert_eq!(t.again().off().unwrap().len(), 5);
    t.p.switch("server:notes", false).unwrap();
    assert!(!is_off("mcp_notes_add_note") && is_off("mcp_notes_draw"), "a tool's own switch is its own");
    // Gone, and nothing is remembered of it for another of the same name.
    t.p.remove_server("notes").await.unwrap();
    assert_eq!(t.p.off().unwrap().into_iter().collect::<Vec<_>>(), ["skill:haiku", "tool:search_web"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_server_has_to_read_and_its_prompts_are_tools_only_as_the_person_says() {
    let t = Tried::new().await;
    t.add().await;
    let reads = t.p.external("mcp_notes_read_resource").unwrap();
    assert!(matches!(reads.0, External::Reads(_)) && reads.1.args[0].optional && reads.1.reach == crate::tools::Reach::Outside);
    assert!(t.p.tool("mcp_notes_use_prompt").is_none(), "its prompts are for the person, unless they say otherwise");
    t.p.set_server("notes", Some(false), Some(true), None).unwrap();
    assert!(t.p.tool("mcp_notes_read_resource").is_none() && matches!(t.p.external("mcp_notes_use_prompt"), Some((External::Prompts(_), _))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_keeps_asking_does_not_keep_a_stop_waiting() {
    let t = Tried::new().await;
    t.stand.set(|w| (w.modern, w.keeps_asking) = (false, true));
    t.add().await;
    let stop = Arc::new(AtomicBool::new(false));
    let later = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        later.store(true, Ordering::Relaxed);
    });
    let asked = t.ask(tool("draw", json!({})), How { stop: Some(&stop), ..How::default() });
    let ended = tokio::time::timeout(Duration::from_secs(5), asked).await.expect("stopped at once");
    assert!(matches!(ended, Err(crate::Error::Stopped(_))), "{ended:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn of_a_tool_whose_answer_was_lost_nobody_says_to_try_again() {
    let t = Tried::new().await;
    for modern in [true, false] {
        t.stand.set(|w| *w = super::stand_in::Ways { modern, ..Default::default() });
        t.p.remove_server("notes").await.ok();
        t.add().await;
        t.stand.had("tools/call");
        t.stand.set(|w| w.cut_off = true);
        let ended = t.ask(tool("add_note", json!({ "text": "milk" })), How::default()).await;
        assert!(matches!(ended, Err(crate::Error::Unsure(_))), "modern {modern}: {ended:?}");
        assert_eq!(t.stand.had("tools/call").len(), 1, "and it is not asked for a second time");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_whose_answer_was_lost_with_the_sign_in_is_not_called_again() {
    let t = Tried::new().await;
    t.stand.set(|w| (w.modern, w.sign_in) = (false, Some("notes:read")));
    t.add().await;
    t.sign_in().await.unwrap();
    t.stand.had("tools/call");
    t.stand.set(|w| (w.breaks, w.breaks_sign_in) = (true, true));
    let ended = t.ask(tool("add_note", json!({ "text": "milk" })), How::default()).await;
    assert_eq!(t.stand.had("tools/call").len(), 1, "it did its work the first time: {ended:?}");
    assert!(matches!(ended, Err(crate::Error::Unsure(_))), "{ended:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_key_for_a_server_is_kept_only_once_it_was_taken_and_says_yes_to_nothing_else() {
    let t = Tried::new().await;
    let with = |value: &str| NewServer { headers: vec![super::servers::NewHeader { name: "X-Notes-Key".into(), value: value.into() }], changes: true, ..t.new_server() };
    t.p.add_server(with("the good one"), &t.no_sandbox).await.unwrap();
    // One that does not work: what was there before still does.
    t.stand.set(|w| w.sign_in = Some("notes:read"));
    assert!(t.p.add_server(with("a wrong one"), &t.no_sandbox).await.is_err());
    assert_eq!(t.vault.read("mcp.notes-h1").await.unwrap().as_deref(), Some("the good one"));
    // Taken, while the server changed a tool: that waits for the person as it always does.
    t.stand.set(|w| *w = super::stand_in::Ways { changed: true, ..Default::default() });
    let s = t.p.add_server(with("another good one"), &t.no_sandbox).await.unwrap();
    assert_eq!(t.vault.read("mcp.notes-h1").await.unwrap().as_deref(), Some("another good one"));
    assert!(s.changed.is_some() && s.tools.iter().any(|t| t.name == "add_note" && t.held), "{:?}", s.changed);
    assert!(t.told(tool("add_note", json!({ "text": "x" }))).await.unwrap_err().contains("changed its tool"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_is_being_renewed_does_not_outlive_signing_out() {
    let t = Tried::new().await;
    t.stand.set(|w| w.sign_in = Some("notes:read"));
    for removed in [false, true] {
        t.p.remove_server("notes").await.ok();
        t.add().await;
        t.sign_in().await.unwrap();
        t.stand.ends_tokens(false);
        t.stand.set(|w| w.slow_tokens = Duration::from_millis(700));
        let (_, ()) = tokio::join!(t.told(tool("draw", json!({}))), async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if removed { drop(t.p.remove_server("notes").await.unwrap()) } else { drop(t.p.sign_out("notes").await.unwrap()) }
        });
        for what in ["access", "refresh"] {
            assert_eq!(t.vault.read(&format!("mcp.notes-{what}")).await.unwrap(), None, "{what}, removed: {removed}");
        }
        t.stand.set(|w| w.slow_tokens = Duration::ZERO);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_a_server_never_writes_over_one_that_is_there() {
    let t = Tried::new().await;
    t.add().await;
    t.p.set_server("notes", None, None, Some(("add_note", true))).unwrap();
    let other = NewServer { from: Some("com.example/other".into()), ..t.new_server() };
    assert!(t.p.add_server(other, &t.no_sandbox).await.unwrap_err().to_string().contains("already a server"));
    assert_eq!(t.p.server("notes").unwrap().from, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_two_servers_have_names_that_make_one_of_their_tools() {
    let t = Tried::new().await;
    t.add().await;
    let named = async |name: &str| t.p.add_server(NewServer { name: name.into(), ..t.new_server() }, &t.no_sandbox).await.map(|s| s.name).map_err(|e| e.to_string());
    // "notes" with a tool "add_note", and "notes_add" with a tool "note": both would be mcp_notes_add_note.
    assert!(named("notes_add").await.unwrap_err().contains("another name"));
    assert_eq!(named("notes2").await.as_deref(), Ok("notes2"));
    assert_eq!(named("my_notes").await.as_deref(), Ok("my_notes"));
    assert!(named("my").await.unwrap_err().contains("another name"));
}

#[tokio::test(flavor = "multi_thread")]
async fn where_what_is_off_cannot_be_read_nothing_of_others_is_taken_for_on() {
    let t = Tried::new().await;
    t.add().await;
    t.p.switch("tool:mcp_notes_draw", true).unwrap();
    std::fs::write(t.home.join("tools-off.json"), "[\"tool:mcp_no").unwrap();
    let again = t.again();
    assert!(again.off().is_err(), "it is said, not taken for nothing");
    // A good copy put in its place holds at once.
    std::fs::write(t.home.join("tools-off.json"), "[\"tool:mcp_notes_draw\"]").unwrap();
    assert!(again.is_off("mcp_notes_draw", &again.off().unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_server_calls_what_it_has_to_read_is_not_in_a_models_list_unasked() {
    let t = Tried::new().await;
    t.add().await;
    t.p.set_server("notes", None, Some(true), None).unwrap();
    // Nobody said yes to these names, and the server may change them any day, its own too.
    for (tool, theirs) in [("read_resource", "All notes"), ("use_prompt", "tidy")] {
        let does = t.p.tool(&format!("mcp_notes_{tool}")).unwrap().does;
        assert!(!does.contains(theirs) && !does.contains("Paper Notes"), "{does}");
    }
}
