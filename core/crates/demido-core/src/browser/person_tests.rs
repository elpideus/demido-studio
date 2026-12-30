//! The person's side of the browser, for real, against a stand-in site on this computer (DECISIONS Z28 to Z33). Like
//! `tests.rs`, these need the headless shell, and pass without it.

use std::net::SocketAddr;

use axum::Router;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use super::kept::NewBookmark;
use super::*;

const MINE: &str = "person:mine";
const SECRET: &str = "person:private";

async fn site(request: Request) -> Response {
    let html = |body: String| ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response();
    let path = request.uri().path().to_string();
    match path.as_str() {
        "/i.png" => ([(header::CONTENT_TYPE, "text/plain")], icons::tests::a_png(16, 16)).into_response(),
        "/slow" => {
            tokio::time::sleep(Duration::from_millis(700)).await;
            html("<title>Slow</title><p>It came.</p>".into())
        }
        "/links" => html("<link rel=icon href=/i.png><title>Links</title><a id=slow href=/slow>slow</a><button id=title onclick=\"document.title = 'Renamed'\">x</button>".into()),
        // One window at once, by itself, and one for a press; with two in one press.
        "/pop" => html("<title>Pop</title><script>window.open('/ad')</script><button id=one onclick=\"window.open('/one'); window.open('/two')\">open</button>".into()),
        "/ask" => html("<title>Ask</title><button id=ask onclick=\"const a = confirm('Delete it?'); (window.all ||= []).push(a); document.title = 'said ' + a\">ask</button><button id=pester onclick=\"alert(1); alert(2); alert(3); document.title = 'done'\">p</button>".into()),
        "/leave" => html("<title>Leave</title><input id=in><script>addEventListener('beforeunload', (e) => { e.preventDefault(); e.returnValue = 'x' })</script>".into()),
        "/keeps" => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::SET_COOKIE, "signed=yes; Max-Age=86400; Path=/")],
            "<title>Keeps</title><script>localStorage.setItem('a', 'x'.repeat(5000)); fetch('/missing')</script>",
        )
            .into_response(),
        "/long" => html("<title>Long: a/page</title><body style='margin:0'><div style='height:30000px;background:linear-gradient(red,blue)'>top</div>".into()),
        "/wants" => html(
            "<title>Wants</title><button id=go onclick=\"(async () => {
               const place = await new Promise((r) => navigator.geolocation.getCurrentPosition(() => r('given'), (e) => r(e.code)));
               const notices = typeof Notification === 'undefined' ? 'none' : await Notification.requestPermission();
               const hears = navigator.mediaDevices ? await navigator.mediaDevices.getUserMedia({ audio: true, video: true }).then(() => 'given', (e) => e.name) : 'none';
               document.title = 'said ' + [place, notices, hears].join(' ');
             })()\">go</button>"
                .into(),
        ),
        // A minute of silence: what can be heard is told by what is decoded, and nothing is to be heard of a test.
        "/silence.wav" => {
            let n: u32 = 8000 * 60 * 2;
            let mut b = b"RIFF".to_vec();
            b.extend((36 + n).to_le_bytes());
            b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            b.extend(8000u32.to_le_bytes());
            b.extend(16_000u32.to_le_bytes());
            b.extend(b"\x02\0\x10\0data");
            b.extend(n.to_le_bytes());
            b.resize(b.len() + n as usize, 0);
            ([(header::CONTENT_TYPE, "audio/wav")], b).into_response()
        }
        "/plays" => html("<title>Plays</title><audio id=a loop src=/silence.wav></audio><button id=go onclick=\"a.play()\">x</button><button id=loose onclick=\"window.b = new Audio('/silence.wav'); b.loop = true; b.play()\">y</button>".into()),
        // Pressed, it computes without end.
        "/stuck" => html("<title>Stuck</title><button id=go onclick=\"for (;;);\">x</button>".into()),
        // Links to a tab of its own, which do not say who opened it.
        "/opens" => html("<title>Opens</title><a id=link target=_blank rel=noopener href=/one>one</a><button id=many onclick=\"for (let i = 0; i < 20; i++) window.open('/many?' + i, '_blank', 'noopener')\">x</button>".into()),
        "/gives" => html("<title>Gives</title><a id=file href=/file.bin>file</a><a id=beside target=_blank href=/file.bin>file</a><a id=endless href=/endless.bin>file</a>".into()),
        // Fourteen files for one press, as fast as a page may begin them. Asked for as downloads: a plain link followed
        // before the one before it was answered takes its place.
        "/gives-many" => html(
            "<title>Gives many</title><button id=go onclick=\"for (let i = 0; i < 14; i++) setTimeout(() => { const a = document.createElement('a'); a.href = '/slow.bin?' + i; a.download = ''; a.click() }, i * 120)\">x</button>"
                .into(),
        ),
        // It never ends, and does not say so.
        "/endless.bin" => {
            let pieces = futures_util::stream::unfold((), |()| async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                Some((Ok::<_, std::io::Error>(vec![0u8; 64 * 1024]), ()))
            });
            ([(header::CONTENT_TYPE, "application/octet-stream")], axum::body::Body::from_stream(pieces)).into_response()
        }
        "/file.bin" => ([(header::CONTENT_TYPE, "application/octet-stream"), (header::CONTENT_DISPOSITION, "attachment; filename=\"what-nobody-may-know.bin\"")], "12345").into_response(),
        "/slow.bin" => {
            tokio::time::sleep(Duration::from_millis(300)).await;
            ([(header::CONTENT_TYPE, "application/octet-stream"), (header::CONTENT_DISPOSITION, "attachment; filename=\"what-nobody-may-know.bin\"")], "12345").into_response()
        }
        "/missing" => StatusCode::NOT_FOUND.into_response(),
        _ => html(format!("<title>{path}</title><p>This is {path}.</p>")),
    }
}

struct World {
    browser: Arc<Browser>,
    at: SocketAddr,
    /// Where every connection is ended at once.
    broken: SocketAddr,
    db: Arc<crate::db::Db>,
    events: Arc<EventLog>,
    program: PathBuf,
    home: crate::testing::TempDir,
}

impl World {
    async fn new() -> Option<World> {
        let program = PathBuf::from(std::env::var("DEMIDO_TRY_BROWSER").ok()?);
        if !program.is_file() {
            return None;
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, Router::new().fallback(site)).await.unwrap() });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let broken = listener.local_addr().unwrap();
        tokio::spawn(async move { while listener.accept().await.is_ok() {} });
        let home = crate::testing::TempDir::new("demido-browser-person");
        let db = Arc::new(crate::db::Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        let browser = Self::made(&home, &db, &events, &program, [at, broken]);
        Some(World { browser, at, broken, db, events, program, home })
    }

    fn made(home: &std::path::Path, db: &Arc<crate::db::Db>, events: &Arc<EventLog>, program: &std::path::Path, stand_ins: [SocketAddr; 2]) -> Arc<Browser> {
        let settings = Arc::new(crate::settings::Settings::load(db.clone(), events.clone()).unwrap());
        let stand_ins: Vec<String> = stand_ins.iter().map(SocketAddr::to_string).collect();
        let web = Arc::new(Web::with(None, crate::web::Sources::default(), stand_ins.clone()));
        Browser::new(home, web, events.clone()).with_profiles(db.clone(), settings).for_a_test(program.to_path_buf(), stand_ins).shared()
    }

    /// Demido is stopped and started again.
    async fn again(&mut self) {
        self.browser.end().await;
        self.browser = Self::made(&self.home, &self.db, &self.events, &self.program, [self.at, self.broken]);
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.at)
    }

    async fn goes(&self, owner: &str, path: &str) -> TabFacts {
        self.browser.go_to(owner, &self.url(path)).await.unwrap();
        self.until(owner, path, |t| !t.loading && t.address.ends_with(path) && (t.failed.is_some() || !t.title.is_empty())).await
    }

    /// The tab in front, once something is so of it.
    async fn until(&self, owner: &str, what: &str, so: impl Fn(&TabFacts) -> bool) -> TabFacts {
        for _ in 0..200 {
            let (tabs, front) = self.browser.tabs(owner).await;
            if let Some(t) = tabs.into_iter().find(|t| Some(&t.id) == front.as_ref()).filter(&so) {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} never came: {:?}", self.browser.tabs(owner).await);
    }

    async fn page(&self, owner: &str) -> Page {
        self.browser.page_of(owner).await.unwrap()
    }

    /// The person presses something on the page in front, as the live view has it pressed.
    async fn press(&self, owner: &str, what: &str) {
        let page = self.page(owner).await;
        let at =
            Browser::in_our_world(&page.cdp, &page.id, &format!("(() => {{ const r = document.getElementById('{what}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] }})()"))
                .await
                .unwrap();
        for kind in ["mousePressed", "mouseReleased"] {
            page.record.with(&page.id, |j| j.touch());
            let asked = page.cdp.call("Input.dispatchMouseEvent", json!({ "type": kind, "x": at[0], "y": at[1], "button": "left", "clickCount": 1 }), Some(&page.id));
            // A box that comes up holds the press back.
            let _ = tokio::time::timeout(Duration::from_millis(400), asked).await;
        }
    }

    async fn asks(&self, owner: &str) -> boxes::PageBox {
        let page = self.page(owner).await;
        for _ in 0..100 {
            if let Some(b) = page.record.with(&page.id, |j| j.boxes.open().cloned()) {
                return b;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        panic!("no box came up");
    }

    async fn answers(&self, owner: &str, yes: bool, no_more: bool) {
        let b = self.asks(owner).await;
        let page = self.page(owner).await;
        assert!(page.record.tell(&page.id, |j| j.boxes.answer(b.id, no_more)).is_some());
        follow::answer_box(&page.cdp, &page.id, yes, None).await;
    }

    async fn titles(&self, owner: &str) -> Vec<String> {
        self.browser.tabs(owner).await.0.into_iter().map(|t| t.title).collect()
    }
}

/// The world, or the end of a test that has no browser to run in.
macro_rules! world {
    () => {
        match World::new().await {
            Some(w) => w,
            None => {
                eprintln!("Skipped: DEMIDO_TRY_BROWSER does not name a headless shell.");
                return;
            }
        }
    };
}

#[tokio::test]
async fn a_tab_is_followed_without_a_window_that_looks_at_it() {
    let w = world!();
    let t = w.goes(MINE, "/links").await;
    assert_eq!((t.title.as_str(), t.loading, t.failed), ("Links", false, None));
    // Its site's picture came with it, whatever the site says that it is.
    let icon = w.until(MINE, "the picture", |t| t.icon.is_some()).await.icon.unwrap();
    assert_eq!(w.browser.icon(&icon).unwrap().kind, "image/png");
    w.press(MINE, "title").await;
    w.until(MINE, "the new title", |t| t.title == "Renamed").await;
    // A link pressed in the page: it loads, and where it goes is not said before it is there.
    w.press(MINE, "slow").await;
    let on_its_way = w.until(MINE, "the load", |t| t.loading).await;
    assert_eq!((on_its_way.address.ends_with("/links"), on_its_way.to), (true, None));
    w.until(MINE, "the slow page", |t| t.title == "Slow" && !t.loading).await;
    // An address that is refused leaves the page where it is.
    w.browser.go_to(MINE, "http://127.0.0.1:1/").await.unwrap_err();
    assert_eq!(w.until(MINE, "the same page", |_| true).await.title, "Slow", "a refused address leaves the page");
    // A page that fails is said to, by where it was going: also when it is gone back and forward to.
    let gone = format!("http://{}/gone", w.broken);
    w.browser.go_to(MINE, &gone).await.unwrap();
    let t = w.until(MINE, "the failure", |t| !t.loading && t.failed.is_some()).await;
    let failed = t.failed.unwrap();
    assert!(failed.address == gone && failed.said.contains("net::ERR_"), "{failed:?}");
    let page = w.page(MINE).await;
    let history = page.cdp.call("Page.getNavigationHistory", json!({}), Some(&page.id)).await.unwrap();
    let entries = history["entries"].as_array().unwrap();
    let to = |at: usize| page.cdp.call("Page.navigateToHistoryEntry", json!({ "entryId": entries[at]["id"] }), Some(&page.id));
    to(entries.len() - 2).await.unwrap();
    w.until(MINE, "the page before", |t| t.title == "Slow" && !t.loading && t.failed.is_none()).await;
    to(entries.len() - 1).await.unwrap();
    assert_eq!(w.until(MINE, "the failure again", |t| !t.loading && t.failed.is_some()).await.failed.unwrap().address, gone);
    w.goes(MINE, "/slow").await;
    // A tab the browser itself closed is gone from the list.
    w.browser.open_tab(MINE, Some(&w.url("/other"))).await.unwrap();
    let other = w.until(MINE, "the other", |t| t.title == "/other").await;
    let page = w.page(MINE).await;
    page.cdp.call("Target.closeTarget", json!({ "targetId": other.id }), None).await.unwrap();
    w.until(MINE, "one tab", |t| t.title == "Slow").await;
    assert_eq!(w.titles(MINE).await, ["Slow"]);
    // Pages the person stayed on are kept, by the core, each once.
    w.goes(MINE, "/links#part").await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let kept = w.browser.kept().unwrap().clone();
    let were: Vec<String> = kept.visited(None, 10).unwrap().into_iter().map(|v| v.address).collect();
    assert_eq!(were[0], w.url("/links"));
    assert_eq!(were.iter().filter(|a| a.ends_with("/links")).count(), 1);
    // Nothing of Private, nor of a session.
    w.goes(SECRET, "/secret").await;
    w.goes("s1", "/of-a-session").await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    assert!(kept.visited(None, 100).unwrap().iter().all(|v| !v.address.contains("secret") && !v.address.contains("session")));
    w.browser.end().await;
}

#[tokio::test]
async fn a_page_opens_a_window_only_for_something_done_on_it() {
    let w = world!();
    w.goes(MINE, "/pop").await;
    let page = w.page(MINE).await;
    let mut refused = None;
    for _ in 0..60 {
        refused = page.record.with(&page.id, |j| j.not_opened.clone());
        if refused.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(refused, Some(w.url("/ad")), "it opened one by itself, and the person is told");
    assert_eq!(w.titles(MINE).await, ["Pop"]);
    w.press(MINE, "one").await;
    w.until(MINE, "the window", |t| t.title == "/one").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(w.titles(MINE).await, ["Pop", "/one"], "one press, one window");
    let there = page.cdp.call("Target.getTargets", json!({}), None).await.unwrap();
    let pages = there["targetInfos"].as_array().unwrap().iter().filter(|t| t["type"] == "page" && t["url"].as_str().is_some_and(|u| u.contains("/two") || u.contains("/ad"))).count();
    assert_eq!(pages, 0, "the others are not left open where nobody sees them");
    w.browser.end().await;
}

/// Also those that do not say who opened them, as most links to another site: a press opens one, and no page opens many.
#[tokio::test]
async fn a_window_that_does_not_say_who_opened_it_is_a_tab_too() {
    let w = world!();
    w.goes(MINE, "/opens").await;
    w.press(MINE, "link").await;
    w.until(MINE, "the link's own tab", |t| t.title == "/one" && !t.loading).await;
    assert_eq!(w.titles(MINE).await, ["Opens", "/one"]);
    let opens = w.browser.tabs(MINE).await.0[0].id.clone();
    w.browser.activate(MINE, &opens).await;
    w.press(MINE, "many").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let page = w.page(MINE).await;
    let there = page.cdp.call("Target.getTargets", json!({}), None).await.unwrap();
    let there: Vec<&str> = there["targetInfos"].as_array().unwrap().iter().filter(|t| t["type"] == "page").filter_map(|t| t["url"].as_str()).filter(|u| *u != "about:blank").collect();
    let tabs = w.browser.tabs(MINE).await.0;
    assert_eq!(tabs.len(), 3, "{tabs:?}");
    assert!(there.len() <= tabs.len(), "windows nobody sees: {there:?}");
    w.browser.end().await;
}

#[tokio::test]
async fn a_box_waits_for_the_person_and_no_model_answers_it() {
    let w = world!();
    w.goes(MINE, "/ask").await;
    w.press(MINE, "ask").await;
    let b = w.asks(MINE).await;
    assert_eq!((b.kind.as_str(), b.site.as_str(), b.said.as_str(), b.inside), ("confirm", "127.0.0.1", "Delete it?", false));
    assert!(w.until(MINE, "the question", |t| t.asks).await.asks);
    // Another tab of the same browser is not held up by it.
    w.browser.open_tab(MINE, Some(&w.url("/beside"))).await.unwrap();
    w.until(MINE, "the tab beside", |t| t.title == "/beside").await;
    let asking = w.browser.tabs(MINE).await.0[0].id.clone();
    w.browser.activate(MINE, &asking).await;
    w.answers(MINE, true, false).await;
    w.until(MINE, "the answer", |t| t.title == "said true").await;
    // A page that goes on and on: refused at the second, it asks nothing more.
    w.press(MINE, "pester").await;
    w.answers(MINE, true, false).await;
    assert!(w.asks(MINE).await.again);
    w.answers(MINE, true, true).await;
    w.until(MINE, "the end of it", |t| t.title == "done").await;

    // A model presses the same button: it is told, and nothing was said for the person.
    let stop = AtomicBool::new(false);
    let seen = w.browser.open("s1", &w.url("/ask"), "", &stop).await.unwrap();
    assert!(seen.gave.contains("1. button \"ask\""), "{}", seen.gave);
    let pressed = w.browser.press("s1", 1, "", &stop).await.unwrap();
    assert!(pressed.gave.contains("Delete it?") && pressed.gave.contains("Nobody answered for the person"), "{}", pressed.gave);
    assert_eq!(w.until("s1", "the page as it is", |t| !t.asks).await.title, "said false");
    // One that waits for the person there as the model comes back is closed the same way, and never as a yes.
    w.press("s1", "ask").await;
    assert_eq!(w.asks("s1").await.said, "Delete it?");
    let pressed = w.browser.press("s1", 1, "", &stop).await.unwrap();
    assert!(pressed.gave.contains("Nobody answered for the person"), "{}", pressed.gave);
    let page = w.page("s1").await;
    let all = page.cdp.call("Runtime.evaluate", json!({ "expression": "all.join()" }), Some(&page.id)).await.unwrap();
    assert_eq!(all["result"]["value"], "false,false,false", "the model's, the one that waited, the model's again");
    w.browser.end().await;
}

#[tokio::test]
async fn a_page_with_words_in_it_asks_before_it_is_closed_and_is_closed_on_a_yes() {
    let w = world!();
    let t = w.goes(MINE, "/leave").await;
    // Nothing was done on it: it has nothing to lose, and closes.
    w.browser.open_tab(MINE, Some(&w.url("/stays"))).await.unwrap();
    w.until(MINE, "the other", |t| t.title == "/stays").await;
    assert!(w.browser.person_closes(MINE, &t.id).await);
    let t = w.goes(MINE, "/leave").await;
    w.press(MINE, "in").await;
    w.browser.open_tab(MINE, None).await.unwrap();
    assert!(!w.browser.person_closes(MINE, &t.id).await, "it asks first");
    let (tabs, front) = w.browser.tabs(MINE).await;
    assert_eq!((tabs.len(), front.as_deref()), (2, Some(t.id.as_str())), "and is in front, with its question");
    assert_eq!(w.asks(MINE).await.kind, "beforeunload");
    w.answers(MINE, false, false).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.browser.tabs(MINE).await.0.len(), 2, "stayed");
    assert!(!w.browser.person_closes(MINE, &t.id).await);
    w.answers(MINE, true, false).await;
    for _ in 0..60 {
        if w.browser.tabs(MINE).await.0.len() == 1 {
            return w.browser.end().await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("it was left, and is still there: {:?}", w.browser.tabs(MINE).await);
}

#[tokio::test]
async fn tabs_are_back_in_their_order_and_load_once_they_are_looked_at() {
    let mut w = world!();
    for path in ["/a", "/b", "/c"] {
        if path == "/a" {
            w.goes(MINE, path).await;
        } else {
            w.browser.open_tab(MINE, Some(&w.url(path))).await.unwrap();
            w.until(MINE, path, |t| t.title == path && !t.loading).await;
        }
    }
    w.goes(SECRET, "/secret").await;
    let id = |tabs: &[TabFacts], title: &str| tabs.iter().find(|t| t.title == title).unwrap().id.clone();
    let tabs = w.browser.tabs(MINE).await.0;
    assert!(w.browser.pin(MINE, &id(&tabs, "/c"), true).await);
    assert!(w.browser.move_tab(MINE, &id(&tabs, "/b"), Some(&id(&tabs, "/a"))).await);
    w.browser.activate(MINE, &id(&tabs, "/a")).await;
    assert_eq!(w.titles(MINE).await, ["/c", "/b", "/a"]);
    w.again().await;
    let written = std::fs::read_to_string(w.browser.copy().profiles_dir().join("your-tabs.json")).unwrap();
    assert!(written.contains("/b") && !written.contains("secret"), "nothing of Private is written down: {written}");
    let _ = w.browser.front(MINE).await.unwrap();
    let (tabs, front) = w.browser.tabs(MINE).await;
    assert_eq!(tabs.iter().map(|t| (t.title.as_str(), t.pinned)).collect::<Vec<_>>(), [("/c", true), ("/b", false), ("/a", false)]);
    assert_eq!(front, Some(tabs[2].id.clone()));
    assert_eq!(tabs.iter().map(|t| t.waiting).collect::<Vec<_>>(), [true, true, false], "only the one in front loads");
    let c = tabs[0].id.clone();
    w.browser.activate(MINE, &c).await;
    assert!(w.until(MINE, "the pinned one", |t| t.id == c && !t.loading && !t.waiting).await.address.ends_with("/c"));
    assert!(w.browser.tabs(SECRET).await.0.iter().all(|t| !t.address.contains("secret")));
    w.browser.end().await;
}

/// A browser that ends while the tabs are brought back (it had no memory left for so many) takes none of them with it.
#[cfg(unix)]
#[tokio::test]
async fn a_browser_that_ends_as_the_tabs_come_back_loses_none_of_them() {
    use std::os::unix::fs::PermissionsExt as _;
    let mut w = world!();
    let addresses: Vec<String> = (0..230).map(|n| w.url(&format!("/tab-{n}"))).collect();
    let file = w.browser.copy().profiles_dir().join("your-tabs.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let tabs: Vec<Value> = addresses.iter().map(|a| json!({ "address": a, "title": a, "pinned": false })).collect();
    std::fs::write(&file, json!({ MINE: { "front": 3, "tabs": tabs } }).to_string()).unwrap();
    let kept = || addresses.iter().filter(|a| std::fs::read_to_string(&file).unwrap().contains(&format!("{a}\""))).count();
    assert_eq!(kept(), 230);
    // The shell, ended by hand as soon as it has a few tabs.
    let short = w.home.join("short-lived");
    std::fs::write(&short, format!("#!/bin/bash\nif [ \"$1\" = --version ]; then exec '{0}' \"$@\"; fi\n( sleep 0.9; kill -9 $$ ) 3>&- 4>&- &\nexec '{0}' \"$@\"\n", w.program.display())).unwrap();
    std::fs::set_permissions(&short, std::fs::Permissions::from_mode(0o755)).unwrap();
    let whole = std::mem::replace(&mut w.program, short);
    w.again().await;
    let _ = w.browser.front(MINE).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(kept(), 230, "they are kept as they were");
    w.program = whole;
    w.again().await;
    w.browser.front(MINE).await.map(|_| ()).unwrap();
    assert_eq!(w.browser.tabs(MINE).await.0.len(), 230, "and come back with the next");
    w.browser.end().await;
}

/// What is downloaded once so many are, or have ended.
async fn downloaded(w: &World, owner: &str, what: &str, so: impl Fn(&[Download]) -> bool) -> Vec<Download> {
    for _ in 0..200 {
        let all = w.browser.downloads(Some(owner));
        if so(&all) {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}: {:?}", w.browser.downloads(Some(owner)).iter().map(|d| (&d.name, &d.state, &d.why)).collect::<Vec<_>>());
}

/// A page begins ten downloads by itself, and the rest when the person lets it.
#[tokio::test]
async fn a_page_that_begins_many_downloads_is_asked_about() {
    let w = world!();
    let files = || std::fs::read_dir(w.home.join("browser-downloads")).unwrap().count();
    let done = |all: &[Download]| all.iter().filter(|d| d.state == "done").count();
    w.goes(MINE, "/gives-many").await;
    w.press(MINE, "go").await;
    let all = downloaded(&w, MINE, "fourteen", |all| all.len() == 14 && done(all) == 10).await;
    assert_eq!(all.iter().filter(|d| d.many && d.state == "stopped" && d.why.is_some()).count(), 4);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(files(), 10, "nothing is left of those that were stopped");
    // Let: they begin again, in their own places.
    assert_eq!(w.browser.let_downloads(MINE, true).await, Ok(4));
    let all = downloaded(&w, MINE, "all of them", |all| all.len() == 14 && done(all) == 14).await;
    assert!(all.iter().all(|d| !d.many));
    assert_eq!(files(), 14);
    // Another page in the tab is asked about anew; no takes them off the list.
    w.goes(MINE, "/gives-many").await;
    w.press(MINE, "go").await;
    downloaded(&w, MINE, "fourteen more", |all| all.len() == 28 && done(all) == 24).await;
    assert_eq!(w.browser.let_downloads(MINE, false).await, Ok(4));
    assert_eq!(w.browser.downloads(Some(MINE)).len(), 24);
    assert_eq!(w.browser.let_downloads(MINE, true).await, Ok(0));
    w.browser.end().await;
}

/// A download stops before the disk is full; one in a window the page opened for it is the place's too.
#[tokio::test]
async fn a_download_does_not_fill_the_disk() {
    let w = world!();
    w.goes(MINE, "/gives").await;
    w.press(MINE, "beside").await;
    downloaded(&w, MINE, "one in a window of its own", |all| all.len() == 1 && all[0].state == "done").await;
    w.press(MINE, "endless").await;
    downloaded(&w, MINE, "one that comes", |all| all.len() == 2 && all[0].state == "downloading" && all[0].received > 0).await;
    w.browser.has_free(500_000_000);
    let all = downloaded(&w, MINE, "stopped", |all| all[0].state == "stopped").await;
    assert_eq!(all[0].why.as_deref(), Some("the disk is nearly full: 500.0 MB is free"));
    assert_eq!(all[1].state, "done");
    w.browser.end().await;
}

/// A tab that was opened for a file leaves nothing empty behind; one with a page in it stays, whatever it gives.
#[tokio::test]
async fn a_tab_that_only_gave_a_file_is_closed_again() {
    let w = world!();
    w.goes(MINE, "/long").await;
    w.browser.open_tab(MINE, Some(&w.url("/gives"))).await.unwrap();
    w.until(MINE, "the page with the links", |t| t.title == "Gives").await;
    w.browser.open_tab(MINE, Some(&w.url("/keeps"))).await.unwrap();
    let all = w.browser.tabs(MINE).await.0;
    let gives = all.iter().find(|t| t.title == "Gives").unwrap().id.clone();
    w.browser.activate(MINE, &gives).await;
    let stays = async |what: &str| {
        for _ in 0..100 {
            let (all, front) = w.browser.tabs(MINE).await;
            if all.len() == 3 && front.as_deref() == Some(gives.as_str()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (all, front) = w.browser.tabs(MINE).await;
        panic!("{what}: {:?}, {front:?} in front", all.iter().map(|t| (&t.id, &t.title, &t.address)).collect::<Vec<_>>());
    };
    // Its page opens the window; then the person opens the link in a new tab. A large file still comes after it.
    w.press(MINE, "beside").await;
    downloaded(&w, MINE, "from a window", |all| all.len() == 1 && all[0].state == "done").await;
    stays("a window").await;
    w.browser.open_tab(MINE, Some(&w.url("/endless.bin"))).await.unwrap();
    downloaded(&w, MINE, "from a new tab", |all| all.len() == 2 && all[0].received > 0).await;
    stays("a new tab").await;
    let had = w.browser.downloads(Some(MINE))[0].received;
    downloaded(&w, MINE, "it still comes", |all| all[0].state == "downloading" && all[0].received > had).await;
    // A tab that shows its page gives a file and stays.
    w.press(MINE, "file").await;
    downloaded(&w, MINE, "from the page", |all| all.len() == 3).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    stays("the page itself").await;
    w.browser.end().await;
}

/// Private keeps nothing of what was downloaded in it, once it is closed.
#[tokio::test]
async fn private_forgets_its_downloads_when_it_is_closed() {
    let w = world!();
    for owner in [MINE, SECRET] {
        w.goes(owner, "/gives").await;
        w.press(owner, "file").await;
        downloaded(&w, owner, "one", |all| all.len() == 1 && all[0].state == "done").await;
    }
    w.press(SECRET, "endless").await;
    downloaded(&w, SECRET, "one that comes", |all| all.len() == 2).await;
    let id = w.browser.downloads(Some(SECRET))[1].id.clone();
    assert!(!w.browser.download(&id).unwrap().0.saved);
    w.browser.download_is_saved(&id);
    assert!(w.browser.download(&id).unwrap().0.saved);
    let tab = w.browser.tabs(SECRET).await.0[0].id.clone();
    w.browser.close_tab(SECRET, &tab).await;
    assert!(w.browser.downloads(Some(SECRET)).is_empty());
    assert_eq!(w.browser.downloads(Some(MINE)).len(), 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(std::fs::read_dir(w.home.join("browser-downloads")).unwrap().count(), 1, "only the person's own is left");
    w.browser.end().await;
}

/// What is downloaded in Private is written down nowhere, nor which site was cleared there.
#[tokio::test]
async fn what_is_done_in_private_is_not_written_down() {
    let w = world!();
    for owner in [MINE, SECRET] {
        w.goes(owner, "/gives").await;
        w.press(owner, "file").await;
        downloaded(&w, owner, "one", |all| all.len() == 1 && all[0].state == "done").await;
        w.press(owner, "beside").await;
        downloaded(&w, owner, "one in a window of its own", |all| all.len() == 2 && all[0].state == "done").await;
        // The empty tab may be in front for a moment still, on a slow computer.
        w.until(owner, "the page with the links again", |t| t.title == "Gives").await;
        w.browser.clear_site(owner).await.unwrap();
    }
    let written: Vec<_> = w.events.after(0, 10_000).unwrap().into_iter().filter(|e| e.kind == "browser.page_downloaded" || e.kind == "browser.site_cleared").map(|e| (e.kind, e.subject)).collect();
    let mine = || ("browser.page_downloaded".to_string(), Some(MINE.to_string()));
    assert_eq!(written, [mine(), mine(), ("browser.site_cleared".to_string(), None)]);
    w.browser.end().await;
}

#[tokio::test]
async fn a_page_is_taken_along_and_a_site_is_cleared() {
    let w = world!();
    w.goes(MINE, "/long").await;
    let paper = w.browser.pdf(MINE, false, false).await.unwrap();
    assert!(paper.bytes.starts_with(b"%PDF-") && paper.name == "Long a page.pdf", "{}", paper.name);
    let picture = w.browser.whole_picture(MINE).await.unwrap();
    assert!(picture.bytes.starts_with(b"\x89PNG") && picture.cut, "a page of 30,000 pixels ends where a picture does");
    let high = u32::from_be_bytes(picture.bytes[20..24].try_into().unwrap());
    assert!((15_000..=16_000).contains(&high), "{high}");
    // Its size holds for its site, after a restart too.
    let larger = w.browser.zoom(MINE, 1).await;
    assert!(larger > 1.0);
    assert!((w.browser.kept().unwrap().zoom("mine", "127.0.0.1") - larger).abs() < 0.001);
    w.browser.zoom(MINE, 0).await;

    w.goes(MINE, "/keeps").await;
    let mut site = w.browser.site(MINE).await.unwrap();
    for _ in 0..40 {
        if site.stored > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        site = w.browser.site(MINE).await.unwrap();
    }
    assert_eq!((site.site.as_str(), site.private, site.cookies), ("127.0.0.1", false, 1));
    let log = w.browser.log_for_the_person(MINE, false).await.unwrap();
    assert!(!log.console, "it is not heard unless the person asks");
    assert!(serde_json::to_value(&log).unwrap()["requests"].as_array().unwrap().iter().any(|r| r["address"].as_str().unwrap().ends_with("/missing") && r["status"] == 404), "{log:?}");
    // The page sets its cookie anew as it is loaded again: what was there is what is looked at.
    w.goes(MINE, "/plain").await;
    assert_eq!(w.browser.site(MINE).await.unwrap().cookies, 1);
    let left = w.browser.clear_site(MINE).await.unwrap();
    assert_eq!((left.cookies, left.stored), (0, 0));
    w.browser.end().await;
}

#[tokio::test]
async fn no_site_is_given_the_persons_place_notices_or_microphone() {
    let w = world!();
    w.goes(MINE, "/wants").await;
    w.press(MINE, "go").await;
    let said = w.until(MINE, "what the page was told", |t| t.title.starts_with("said")).await.title;
    assert!(!said.contains("given") && !said.contains("granted"), "{said}");
    w.browser.end().await;
}

#[tokio::test]
async fn a_bookmark_has_the_picture_of_its_site() {
    let w = world!();
    let kept = w.browser.kept().unwrap().clone();
    kept.add(&NewBookmark { address: Some(w.url("/links")), title: "Links".into(), folder: None }).unwrap();
    w.goes(MINE, "/links").await;
    w.until(MINE, "the picture", |t| t.icon.is_some()).await;
    for _ in 0..40 {
        if kept.bookmarks().unwrap()[0].icon.is_some() {
            return w.browser.end().await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no picture was kept");
}

#[tokio::test]
async fn a_tab_is_heard_here_where_no_session_is_and_can_be_muted() {
    let w = world!();
    // Mine is the sessions' too: it has no sound, for the person neither, and the window says why.
    w.browser.looks(MINE, true, true).await;
    w.goes(MINE, "/plays").await;
    assert_eq!(w.browser.sound_of(MINE, true).await, "shared");
    w.press(MINE, "go").await;
    let t = w.until(MINE, "that it plays", |t| t.plays).await;
    assert!(!w.browser.mute(MINE, &t.id, true).await, "there is nothing to mute");
    w.goes("s1", "/plays").await;
    assert_eq!(w.browser.sound_of("s1", true).await, "none");

    // The person's alone: its tabs are back, a session's are not, and none comes in.
    w.browser.set_alone("mine", true).await.unwrap();
    assert!(w.browser.tabs("s1").await.0.is_empty());
    assert_ne!(w.browser.profile_of("s1"), "mine");
    assert!(w.browser.use_profile("s1", "mine").await.is_err());
    w.goes("s1", "/of-a-session").await;
    let _ = w.browser.front(MINE).await.unwrap();
    assert_eq!(w.browser.sound_of(MINE, true).await, "on");
    assert_eq!(w.browser.sound_of(MINE, false).await, "elsewhere", "for a window on another computer");
    {
        let all = w.browser.running.lock().await;
        let loud: Vec<&String> = all.iter().filter(|(_, r)| r.as_ref().is_some_and(|r| r.record.loud)).map(|(k, _)| k).collect();
        assert_eq!(loud, ["mine"], "no browser a session is in was started with sound");
    }
    w.goes(MINE, "/plays").await;
    w.press(MINE, "go").await;
    let t = w.until(MINE, "that it plays", |t| t.plays).await;
    let page = w.page(MINE).await;
    let muted =
        async || page.cdp.call("Runtime.evaluate", json!({ "expression": "[a.muted, window.b ? b.muted : null]", "returnByValue": true }), Some(&page.id)).await.unwrap()["result"]["value"].clone();
    let becomes = async |wanted: Value| {
        for _ in 0..100 {
            if muted().await == wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{} never became {wanted}", muted().await);
    };
    assert_eq!(muted().await, json!([false, null]));
    assert!(w.browser.mute(MINE, &t.id, true).await);
    becomes(json!([true, null])).await;
    // The page turns it up again, and plays another that is nowhere in it: muted, both.
    page.cdp.call("Runtime.evaluate", json!({ "expression": "a.muted = false" }), Some(&page.id)).await.unwrap();
    w.press(MINE, "loose").await;
    becomes(json!([true, true])).await;
    assert!(w.until(MINE, "that it is muted", |t| t.muted).await.muted);
    assert!(w.browser.mute(MINE, &t.id, false).await);
    becomes(json!([false, false])).await;
    // The person looks from another computer now: quiet here, whatever is played from there.
    w.browser.looks(MINE, false, true).await;
    w.browser.looks(MINE, true, false).await;
    becomes(json!([true, true])).await;
    w.browser.looks(MINE, true, true).await;
    becomes(json!([false, false])).await;
    w.browser.end().await;
}

#[tokio::test]
async fn a_browser_started_from_another_computer_has_no_sound_until_it_is_opened_anew_here() {
    let w = world!();
    w.browser.set_alone("mine", true).await.unwrap();
    w.browser.looks(MINE, false, true).await;
    w.goes(MINE, "/plays").await;
    assert!(!w.browser.running.lock().await["mine"].as_ref().unwrap().record.loud);
    w.browser.looks(MINE, true, true).await;
    assert_eq!(w.browser.sound_of(MINE, true).await, "again");
    w.browser.open_with_sound(MINE).await;
    assert_eq!(w.browser.front(MINE).await.map(|f| f.record.loud), Ok(true));
    assert!(w.browser.tabs(MINE).await.0[0].address.ends_with("/plays"), "its tabs are back");
    w.browser.end().await;
}

/// Over the connection a window has: however the page is laid out, what the window shows and presses on is that.
#[tokio::test]
async fn a_window_is_shown_the_page_as_it_is_laid_out_and_nothing_else() {
    use axum::extract::ws::WebSocketUpgrade;
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message as Said;

    let w = world!();
    w.goes(MINE, "/long").await;
    let browser = w.browser.clone();
    let live = Router::new().route("/live", axum::routing::get(async move |upgrade: WebSocketUpgrade| upgrade.on_upgrade(async move |socket| live::serve(socket, browser, MINE.into(), true).await)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, live).await });
    let (mut window, _) = tokio_tungstenite::client_async(format!("ws://{at}/live"), tokio::net::TcpStream::connect(at).await.unwrap()).await.unwrap();
    let says = |v: Value| Said::text(v.to_string());
    // What the window hears next, within so long.
    let mut hears = async |sends: Option<Value>, within: Duration| -> Option<Value> {
        if let Some(v) = sends {
            window.send(says(v)).await.unwrap();
        }
        match tokio::time::timeout(within, window.next()).await {
            Ok(Some(Ok(Said::Text(text)))) => Some(serde_json::from_str(&text).unwrap()),
            _ => None,
        }
    };
    let size_of = |v: &Value| (v["type"] == "frame").then(|| (v["meta"]["deviceWidth"].as_f64().unwrap() as u32, v["meta"]["deviceHeight"].as_f64().unwrap() as u32));
    let soon = Duration::from_secs(4);

    let mut heard = hears(Some(json!({ "type": "size", "width": 700, "height": 600, "scale": 1 })), soon).await;
    while heard.as_ref().and_then(size_of) != Some((700, 600)) {
        heard = Some(hears(None, soon).await.expect("a first picture"));
    }
    for by in [1, 1, -1, 0, 1, 0, 1, 1, 0] {
        let mut heard = hears(Some(json!({ "type": "zoom", "by": by })), soon).await;
        let mut zoom = None;
        loop {
            let said = heard.unwrap_or_else(|| panic!("no picture of it drawn {zoom:?} times as large"));
            if said["type"] == "zoomed" {
                zoom = said["zoom"].as_f64();
            }
            if let (Some(zoom), Some(size)) = (zoom, size_of(&said)) {
                assert_eq!(size, laid_out((700, 600), zoom), "drawn as it was before");
                break;
            }
            heard = hears(None, soon).await;
        }
    }
    // All of it, for a picture: none of that is for the window.
    let whole = tokio::spawn({
        let browser = w.browser.clone();
        async move { browser.whole_picture(MINE).await.map(|p| p.bytes.len()) }
    });
    while let Some(said) = hears(None, Duration::from_millis(1500)).await {
        assert!(size_of(&said).is_none_or(|size| size == (700, 600)), "{:?}", size_of(&said));
    }
    assert!(whole.await.unwrap().unwrap() > 0);
    w.browser.end().await;
}

/// A page that computes without end takes nothing any more. What the person does about it is not to wait for what they did on
/// it before: the mouse moved over it is told sixty times a second.
#[tokio::test]
async fn a_page_that_never_ends_is_left_at_once() {
    use axum::extract::ws::WebSocketUpgrade;
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::Message as Said;

    let w = world!();
    w.goes(MINE, "/other").await;
    let other = w.browser.tabs(MINE).await.0[0].id.clone();
    w.browser.open_tab(MINE, Some(&w.url("/stuck"))).await.unwrap();
    w.until(MINE, "the page", |t| t.title == "Stuck" && !t.loading).await;
    let browser = w.browser.clone();
    let live = Router::new().route("/live", axum::routing::get(async move |upgrade: WebSocketUpgrade| upgrade.on_upgrade(async move |socket| live::serve(socket, browser, MINE.into(), true).await)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, live).await });
    let (window, _) = tokio_tungstenite::client_async(format!("ws://{at}/live"), tokio::net::TcpStream::connect(at).await.unwrap()).await.unwrap();
    let (mut sends, mut hears) = window.split();
    w.press(MINE, "go").await;
    for n in 0..120 {
        sends.send(Said::text(json!({ "type": "mouse", "event": "mouseMoved", "x": 10 + n, "y": 20 }).to_string())).await.unwrap();
    }
    for event in ["mousePressed", "mouseReleased"] {
        sends.send(Said::text(json!({ "type": "mouse", "event": event, "x": 100, "y": 200, "button": "left", "clickCount": 1 }).to_string())).await.unwrap();
    }
    let began = Instant::now();
    sends.send(Said::text(json!({ "type": "activate", "id": other }).to_string())).await.unwrap();
    let left = tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(Ok(said)) = hears.next().await {
            let Said::Text(text) = said else { continue };
            let said: Value = serde_json::from_str(&text).unwrap();
            if said["type"] == "tabs" && said["front"] == json!(other) {
                return;
            }
        }
    })
    .await;
    assert!(left.is_ok() && began.elapsed() < Duration::from_secs(8), "it took {:?}", began.elapsed());
    w.browser.end().await;
}
