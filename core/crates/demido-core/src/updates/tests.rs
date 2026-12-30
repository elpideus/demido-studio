//! Demido updating itself (DECISIONS F21 to F23), against a stand-in of the project's releases on this computer, with
//! packages made and signed here as the release workflow makes and signs them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::*;

/// What the stand-in serves: the announcement of the newest release, the list of every release, and the files.
#[derive(Default)]
struct Releases {
    latest: serde_json::Value,
    listed: serde_json::Value,
    files: std::collections::HashMap<String, Vec<u8>>,
}

type Shared = Arc<Mutex<Releases>>;

async fn latest(State(r): State<Shared>) -> Response {
    match r.lock().unwrap().latest.clone() {
        serde_json::Value::Null => StatusCode::NOT_FOUND.into_response(),
        latest => axum::Json(latest).into_response(),
    }
}
async fn listed(State(r): State<Shared>) -> Response {
    axum::Json(r.lock().unwrap().listed.clone()).into_response()
}
async fn file(State(r): State<Shared>, UrlPath(name): UrlPath<String>) -> Response {
    match r.lock().unwrap().files.get(&name) {
        Some(bytes) => bytes.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A package as the release makes one: a folder holding the program, the helper and the window.
fn package(version: &str, said: &str) -> (String, Vec<u8>) {
    let (name, _) = platform().unwrap();
    let folder = format!("demido-studio-{version}-{name}");
    let program = if cfg!(windows) { "demido.exe" } else { "demido" };
    let helper = if cfg!(windows) { "demido-whatsapp.exe" } else { "demido-whatsapp" };
    let files = [
        (program.to_string(), format!("the program, {said}")),
        (helper.to_string(), "the helper".to_string()),
        ("ui/index.html".to_string(), format!("<p>the window, {said}</p>")),
        ("README.txt".into(), "read me".into()),
    ];
    if cfg!(windows) {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        for (path, text) in files {
            zip.start_file(format!("{folder}/{path}"), zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        (format!("{folder}.zip"), out.into_inner())
    } else {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (path, text) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, format!("{folder}/{path}"), text.as_bytes()).unwrap();
        }
        (format!("{folder}.tar.gz"), tar.into_inner().unwrap().finish().unwrap())
    }
}

/// A signature as Tauri's signer writes it: minisign, its trusted comment naming the version, all in base64.
pub(super) fn signature(pair: &minisign::KeyPair, bytes: &[u8], version: &str) -> String {
    use base64::Engine as _;
    let comment = format!("timestamp:1796927015\tfile:package\tversion:{version}");
    let sig = minisign::sign(Some(&pair.pk), &pair.sk, std::io::Cursor::new(bytes), Some(&comment), Some("signature from tauri secret key")).unwrap().to_string();
    base64::engine::general_purpose::STANDARD.encode(sig)
}

pub(super) fn key_of(pair: &minisign::KeyPair) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(pair.pk.to_box().unwrap().to_string())
}

fn announcement(at: &str, version: &str, file: &str, signature: &str) -> serde_json::Value {
    let (_, target) = platform().unwrap();
    json!({ "version": version, "notes": format!("What is new in {version}."), "pub_date": "2026-12-10T00:00:00Z",
        "platforms": { target: { "signature": "for the desktop app", "url": "unused" }, format!("server-{target}"): { "signature": signature, "url": format!("{at}/files/{file}") } } })
}

#[test]
fn versions_are_ordered_as_semantic_versioning_orders_them() {
    assert!(newer("0.2.0", "0.1.0") && newer("1.0.0", "0.9.9") && newer("v0.10.0", "0.9.0"));
    assert!(newer("0.2.0", "0.2.0-beta.1"), "a release is newer than its pre-releases");
    assert!(newer("0.2.0-beta.2", "0.2.0-beta.1") && newer("0.2.0-beta.10", "0.2.0-beta.2") && newer("0.2.0-rc.1", "0.2.0-beta.9"));
    assert!(!newer("0.1.0", "0.1.0") && !newer("0.1.0", "0.2.0") && !newer("0.2.0-beta.1", "0.2.0") && !newer("nonsense", "0.1.0"));
}

/// A server in its own folder, as a release unpacks it, and the stand-in of the releases it asks.
struct Installed {
    shared: Shared,
    at: String,
    pair: minisign::KeyPair,
    events: Arc<EventLog>,
    settings: Arc<Settings>,
    program: PathBuf,
    home: crate::testing::TempDir,
}

impl Installed {
    async fn new(name: &str) -> Self {
        let shared: Shared = Arc::default();
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", door.local_addr().unwrap());
        let app = Router::new()
            .route("/releases/latest/download/latest.json", axum::routing::get(latest))
            .route("/api/releases", axum::routing::get(listed))
            .route("/files/{name}", axum::routing::get(file))
            .with_state(shared.clone());
        tokio::spawn(async move { axum::serve(door, app).await.unwrap() });
        let home = crate::testing::TempDir::new(name);
        let folder = home.join("demido-studio");
        std::fs::create_dir_all(folder.join("ui")).unwrap();
        let program = folder.join(if cfg!(windows) { "demido.exe" } else { "demido" });
        std::fs::write(&program, "the program, as it was").unwrap();
        std::fs::write(folder.join("ui/index.html"), "<p>the window, as it was</p>").unwrap();
        let db = Arc::new(crate::db::Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        let settings = Arc::new(Settings::load(db, events.clone()).unwrap());
        Self { shared, at, pair: minisign::KeyPair::generate_unencrypted_keypair().unwrap(), events, settings, program, home }
    }

    /// Demido's updates as the server has them, from one start to the next. A new version tried says it is 9.9.9.
    fn updates(&self) -> Updates {
        Updates::new(&self.home.join("data"), self.settings.clone(), self.events.clone())
            .for_a_test(self.program.clone(), &key_of(&self.pair), &self.at)
            .trying(|_, _| Ok(Tried { version: "9.9.9".into(), database: crate::db::known() }))
    }

    /// Has the newest release be this version, well signed.
    fn announces(&self, version: &str) {
        let (name, bytes) = package(version, "new");
        let mut r = self.shared.lock().unwrap();
        r.latest = announcement(&self.at, version, &name, &signature(&self.pair, &bytes, version));
        r.files.insert(name, bytes);
    }

    fn there(&self) -> (String, String) {
        let read = |name: &Path| std::fs::read_to_string(name).unwrap_or_default();
        (read(&self.program), read(&self.program.with_file_name("ui").join("index.html")))
    }
}

fn as_it_was() -> (String, String) {
    ("the program, as it was".into(), "<p>the window, as it was</p>".into())
}

/// The server an update runs in: whether it is answering, whether its door is shut, and what it was asked.
#[derive(Default)]
struct Here {
    answering: AtomicBool,
    shut: AtomicBool,
    refuses: AtomicBool,
    asked: Mutex<Vec<Why>>,
}

impl Server for Here {
    fn shut_when_idle(&self) -> bool {
        let idle = !self.answering.load(Ordering::SeqCst);
        self.shut.fetch_or(idle, Ordering::SeqCst);
        idle
    }
    fn open_again(&self) {
        self.shut.store(false, Ordering::SeqCst);
    }
    fn start_again(&self, why: Why) -> Result<()> {
        self.asked.lock().unwrap().push(why);
        if self.refuses.load(Ordering::SeqCst) { Err(Error::Other("systemctl could not have Demido started again (no such unit).".into())) } else { Ok(()) }
    }
    fn stopping(&self) -> bool {
        true
    }
}

async fn until_it_waits(updates: &Updates) {
    while updates.now().installing.is_none_or(|i| i.step != "waiting") {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_server_finds_a_newer_version_checks_it_against_the_key_and_puts_it_in_place_of_its_own_files() {
    let installed = Installed::new("demido-updates").await;
    let Installed { shared, at, pair, settings, program, .. } = &installed;
    let folder = program.parent().unwrap();
    let updates = installed.updates();
    assert_eq!(updates.how(), ("itself", None));

    // No release announces anything yet: nothing is offered, and nothing went wrong.
    shared.lock().unwrap().latest = serde_json::Value::Null;
    let now = updates.check().await.unwrap();
    assert!(now.offered.is_none() && now.problem.is_none() && now.checked_at.is_some(), "{:?}", now.problem);

    // A newer version, announced.
    let (name, bytes) = package("9.9.9", "new");
    installed.announces("9.9.9");
    let now = updates.check().await.unwrap();
    let offered = now.offered.clone().expect("offered");
    assert_eq!((offered.version.as_str(), offered.installable, offered.prerelease, offered.notes.as_str()), ("9.9.9", true, false, "What is new in 9.9.9."));
    assert!(now.problem.is_none() && now.checked_at.is_some());

    // Changed after it was signed, signed for another version, signed with another key: refused, nothing replaced.
    let another = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let mut changed = bytes.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    for (served, sig, said) in [
        (changed, signature(pair, &bytes, "9.9.9"), "does not match"),
        (bytes.clone(), signature(pair, &bytes, "9.9.8"), "signed for version 9.9.8 but announced as 9.9.9"),
        (bytes.clone(), signature(&another, &bytes, "9.9.9"), "does not match"),
    ] {
        {
            let mut r = shared.lock().unwrap();
            r.latest = announcement(at, "9.9.9", &name, &sig);
            r.files.insert(name.clone(), served);
        }
        updates.check().await.unwrap();
        let refused = updates.install(&NoServer, false).await.unwrap_err().to_string();
        assert!(refused.contains(said), "{refused}");
        assert_eq!(installed.there(), as_it_was());
        assert!(updates.now().problem.is_some_and(|p| p.contains("Nothing was replaced")));
    }

    // Well signed: in place of the old files, which are kept beside, with the version they were.
    installed.announces("9.9.9");
    updates.check().await.unwrap();
    assert_eq!(updates.install(&NoServer, false).await.unwrap(), "9.9.9");
    assert_eq!(installed.there(), ("the program, new".into(), "<p>the window, new</p>".into()));
    assert_eq!(std::fs::read_to_string(folder.join(".demido-before").join(program.file_name().unwrap())).unwrap(), "the program, as it was");
    assert_eq!(updates.now().before, Some(Before { version: VERSION.into(), loses_since: None }));
    assert!(updates.now().offered.is_none() && !folder.join(".demido-update").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(program).unwrap().permissions().mode() & 0o111, 0o111, "the program may be run");
    }

    // The Beta channel: the newest of every release, pre-releases too. Asked by the server that was started since.
    let updates = installed.updates();
    let (beta_name, beta_bytes) = package("10.0.0-beta.1", "beta");
    {
        let mut r = shared.lock().unwrap();
        r.files.insert("beta.json".into(), serde_json::to_vec(&announcement(at, "10.0.0-beta.1", &beta_name, &signature(pair, &beta_bytes, "10.0.0-beta.1"))).unwrap());
        r.listed = json!([
            { "tag_name": "v9.9.9", "prerelease": false, "draft": false, "html_url": format!("{at}/tag/v9.9.9"), "assets": [{ "name": "latest.json", "browser_download_url": format!("{at}/releases/latest/download/latest.json") }] },
            { "tag_name": "v10.0.0-beta.1", "prerelease": true, "draft": false, "html_url": format!("{at}/tag/v10.0.0-beta.1"), "assets": [{ "name": "latest.json", "browser_download_url": format!("{at}/files/beta.json") }] },
            { "tag_name": "v11.0.0", "prerelease": false, "draft": true, "html_url": "", "assets": [{ "name": "latest.json", "browser_download_url": "nowhere" }] },
        ]);
    }
    settings.set("updates.channel", json!("beta")).unwrap();
    let offered = updates.check().await.unwrap().offered.expect("a beta offered");
    assert_eq!((offered.version.as_str(), offered.prerelease, offered.page.as_str()), ("10.0.0-beta.1", true, format!("{at}/tag/v10.0.0-beta.1").as_str()));
    assert_eq!(updates.announcement_address().await.unwrap(), format!("{at}/files/beta.json"));
    settings.set("updates.channel", json!("stable")).unwrap();
    assert_eq!(updates.announcement_address().await.unwrap(), format!("{at}/releases/latest/download/latest.json"));
}

#[test]
fn only_a_server_of_its_own_folder_with_the_key_updates_itself() {
    let home = crate::testing::TempDir::new("demido-updates-how");
    let db = Arc::new(crate::db::Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db, events.clone()).unwrap());
    let updates = |program: PathBuf, key: Option<&str>| {
        let u = Updates::new(&home.join("data"), settings.clone(), events.clone()).for_a_test(program, key.unwrap_or_default(), "http://127.0.0.1:9");
        if key.is_none() { Updates { key: None, ..u } } else { u }
    };
    // Built from the source.
    assert_eq!(updates(home.join("core/target/debug/demido"), Some("k")).how().0, "development");
    // The desktop app's core: no window's files beside it.
    std::fs::create_dir_all(home.join("app")).unwrap();
    assert_eq!(updates(home.join("app/demido"), Some("k")).how().0, "desktop");
    // On Windows the window's files are beside it, and the app's own program; out of an AppImage, a mark says whose it is.
    for (place, beside) in [("windows", if cfg!(windows) { "demido-desktop.exe" } else { "demido-desktop" }), ("kept", OF_THE_APP)] {
        std::fs::create_dir_all(home.join(place).join("ui")).unwrap();
        std::fs::write(home.join(place).join("ui/index.html"), "").unwrap();
        assert_eq!(updates(home.join(place).join("demido"), Some("k")).how().0, "itself");
        std::fs::write(home.join(place).join(beside), "").unwrap();
        assert_eq!(updates(home.join(place).join("demido"), Some("k")).how().0, "desktop", "{place}");
    }
    // Without the key.
    assert_eq!(updates(home.join("app/demido"), None).how().0, "unsigned");
}

#[tokio::test]
async fn an_update_waits_for_what_is_being_answered_unless_the_person_says_now() {
    let installed = Installed::new("demido-updates-wait").await;
    installed.announces("9.9.9");
    let (updates, here) = (installed.updates(), Here::default());
    updates.check().await.unwrap();
    // An answer begun while it downloads: nothing is replaced under it.
    here.answering.store(true, Ordering::SeqCst);
    let (done, ()) = tokio::join!(updates.install(&here, false), async {
        until_it_waits(&updates).await;
        assert_eq!((installed.there(), here.shut.load(Ordering::SeqCst)), (as_it_was(), false));
        here.answering.store(false, Ordering::SeqCst);
    });
    assert_eq!(done.unwrap(), "9.9.9");
    assert_eq!(installed.there().0, "the program, new");
    assert!(here.shut.load(Ordering::SeqCst), "nothing begins between the last look and the stop");
    assert_eq!(*here.asked.lock().unwrap(), [Why::Update]);

    // The person does not want to wait: at once, whatever is being answered.
    let installed = Installed::new("demido-updates-now").await;
    installed.announces("9.9.9");
    let (updates, here) = (installed.updates(), Here { answering: true.into(), ..Here::default() });
    updates.check().await.unwrap();
    assert!(!updates.hurry(), "nothing is under way");
    let (done, ()) = tokio::join!(updates.install(&here, false), async {
        until_it_waits(&updates).await;
        assert!(updates.hurry());
    });
    assert_eq!(done.unwrap(), "9.9.9");
    assert_eq!(installed.there().0, "the program, new");
}

#[tokio::test]
async fn a_new_version_that_does_not_work_here_is_not_put_in_place_and_not_tried_again_by_itself() {
    let installed = Installed::new("demido-updates-trial").await;
    installed.announces("9.9.9");
    installed.settings.set("updates.auto", json!(true)).unwrap();
    let here = Here::default();
    let updates = installed.updates().trying(|program, copy| {
        assert!(program.is_file() && copy.parent().unwrap().is_dir());
        Err(Error::Other("a library it needs is not on this computer (exit status: 127).".into()))
    });
    updates.check().await.unwrap();
    assert!(updates.would_install_by_itself());
    updates.install(&here, false).await.unwrap_err();
    assert_eq!(installed.there(), as_it_was());
    assert!(here.asked.lock().unwrap().is_empty() && !here.shut.load(Ordering::SeqCst), "the server never noticed");
    // It is still said after the server was started again, and after another look.
    let updates = installed.updates();
    updates.check().await.unwrap();
    let problem = updates.now().problem.unwrap();
    assert!(problem.starts_with("Version 9.9.9 was not installed: ") && problem.contains("a library it needs") && problem.ends_with("Nothing was replaced."), "{problem}");
    assert!(!updates.would_install_by_itself());
    installed.announces("9.9.10");
    updates.check().await.unwrap();
    assert!(updates.would_install_by_itself(), "the next version may work");
    // A package whose program is another version than it was signed for.
    let refused = updates.install(&here, false).await.unwrap_err().to_string();
    assert!(refused.contains("says it is version 9.9.9"), "{refused}");
    assert_eq!(installed.there(), as_it_was());
}

#[tokio::test]
async fn a_server_that_cannot_be_started_again_goes_on_as_it_was_and_says_so() {
    let installed = Installed::new("demido-updates-restart").await;
    installed.announces("9.9.9");
    let (updates, here) = (installed.updates(), Here { refuses: true.into(), ..Here::default() });
    updates.check().await.unwrap();
    updates.install(&here, false).await.unwrap_err();
    assert_eq!(installed.there(), as_it_was());
    assert!(!here.shut.load(Ordering::SeqCst), "answers may begin again");
    let now = installed.updates().now();
    assert!(now.problem.as_ref().is_some_and(|p| p.contains("no such unit") && p.ends_with("goes on, in its place.")), "{:?}", now.problem);
    assert!(now.before.is_none() && installed.updates().place().unwrap().note().is_none());
}

#[tokio::test]
async fn the_version_before_comes_back_when_the_person_asks_and_what_that_loses_is_said_first() {
    let installed = Installed::new("demido-updates-back").await;
    let (updates, here) = (installed.updates(), Here::default());
    assert!(updates.go_back(&here, false).await.is_err(), "there is none");
    // This version was put in the place of another, and came up.
    let place = updates.place().unwrap();
    let new = place.folder.join(STAGED).join("new");
    std::fs::create_dir_all(new.join("ui")).unwrap();
    std::fs::write(new.join(&place.program), "this program").unwrap();
    std::fs::write(new.join("ui/index.html"), "this window").unwrap();
    place.put(&new, "0.0.1", VERSION, 90).unwrap();
    let updates = installed.updates();
    updates.came_up();
    assert!(installed.events.latest(5).unwrap().iter().any(|e| e.kind == "updates.installed" && e.data["from"] == "0.0.1"));
    assert_eq!(updates.now().before, Some(Before { version: "0.0.1".into(), loses_since: None }));

    // It cannot be started again: this version stays, and nothing waits for the next start.
    here.refuses.store(true, Ordering::SeqCst);
    updates.go_back(&here, false).await.unwrap_err();
    assert!(place.note().is_none() && !here.shut.load(Ordering::SeqCst));
    assert!(updates.now().problem.is_some_and(|p| p.starts_with("Demido did not go back to version 0.0.1")));
    here.refuses.store(false, Ordering::SeqCst);
    assert_eq!(updates.go_back(&here, false).await.unwrap(), "0.0.1");
    assert_eq!(*here.asked.lock().unwrap(), [Why::Back, Why::Back]);
    assert!(place.note().is_some_and(|n| n.back), "the next start does it");
    assert_eq!(installed.there().0, "this program");

    // The version before knew fewer changes to the database: it gets the copy of then, or there is no way back.
    let how = place.folder.join(".demido-before/back.json");
    let mut before: serde_json::Value = serde_json::from_slice(&std::fs::read(&how).unwrap()).unwrap();
    before["database"] = json!(crate::db::known() - 1);
    std::fs::write(&how, before.to_string()).unwrap();
    assert!(updates.now().before.is_none());
    std::fs::write(format!("{}.v{}", place.database.display(), crate::db::known() - 1), "a copy").unwrap();
    let loses_since = updates.now().before.unwrap().loses_since.expect("since the copy");
    assert!((crate::now_ms() - loses_since).abs() < 60_000);
}

#[tokio::test]
async fn how_an_update_ended_while_no_server_ran_is_said_once() {
    let installed = Installed::new("demido-updates-told").await;
    let updates = installed.updates();
    let last = Last {
        version: "9.9.9".into(),
        folder: updates.place().unwrap().folder,
        problem: Some("Version 9.9.9 did not come up, so version 0.1.0 is back.".into()),
        kept: None,
        at: 1,
        went_back: true,
        told: false,
    };
    updates.place().unwrap().keep_last(Some(&last));
    for _ in 0..2 {
        updates.tidy();
        updates.say_how_it_ended();
    }
    assert_eq!(installed.events.latest(10).unwrap().iter().filter(|e| e.kind == "updates.went_back").count(), 1);
    assert_eq!(updates.now().problem, last.problem);
}

/// Two servers may run from one folder, each with its own data. One that starts takes nothing away from the one that is
/// installing, and neither puts a version in place over the other's.
#[tokio::test]
async fn two_servers_of_one_folder_do_not_get_in_each_others_way() {
    let installed = Installed::new("demido-updates-two").await;
    installed.announces("9.9.9");
    let another = || {
        Arc::new(
            Updates::new(&installed.home.join("data of another"), installed.settings.clone(), installed.events.clone())
                .for_a_test(installed.program.clone(), &key_of(&installed.pair), &installed.at)
                .trying(|_, _| Ok(Tried { version: "9.9.9".into(), database: crate::db::known() })),
        )
    };
    let (second, starts) = (another(), another());
    second.check().await.unwrap();
    let here = Here { answering: true.into(), ..Here::default() };
    let first = installed.updates();
    first.check().await.unwrap();
    let staged = installed.program.with_file_name(".demido-update");
    let (done, ()) = tokio::join!(first.install(&here, false), async {
        until_it_waits(&first).await;
        starts.tidy();
        assert!(staged.exists(), "what is being installed is not what an install left behind");
        let refused = second.install(&NoServer, true).await.unwrap_err().to_string();
        assert!(refused.contains("the same folder") && staged.exists(), "{refused}");
        here.answering.store(false, Ordering::SeqCst);
    });
    assert_eq!(done.unwrap(), "9.9.9");
    assert_eq!(installed.there().0, "the program, new");
    // The first was started again since. What the second would keep as the version before is the new one.
    drop(first);
    let refused = second.install(&NoServer, true).await.unwrap_err().to_string();
    assert!(refused.contains("start Demido again") && second.now().why_not.is_some_and(|why| why == refused), "{refused}");
    let before = std::fs::read_to_string(installed.program.with_file_name(".demido-before").join(installed.program.file_name().unwrap())).unwrap();
    assert_eq!(before, "the program, as it was");
    // What an install that was cut short left behind is still taken away.
    std::fs::create_dir_all(&staged).unwrap();
    starts.tidy();
    assert!(!staged.exists());
}

/// How an update ended is said by the Demido it was for, and one in another folder with the same data neither says it nor
/// takes it away.
#[tokio::test]
async fn how_an_update_ended_is_the_affair_of_the_folder_it_was_for() {
    let installed = Installed::new("demido-updates-whose").await;
    installed.announces("9.9.9");
    let updates = installed.updates().trying(|_, _| Err(Error::Other("a library it needs is not here.".into())));
    updates.check().await.unwrap();
    updates.install(&NoServer, false).await.unwrap_err();
    assert!(installed.updates().now().problem.is_some());
    let program = installed.home.join("another").join(installed.program.file_name().unwrap());
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "another program").unwrap();
    let other = Place::new(&program, &installed.home.join("data")).unwrap();
    assert_eq!(other.last(), None);
    other.came_up();
    assert!(installed.updates().now().problem.is_some_and(|p| p.contains("a library it needs")));
}

#[cfg(unix)]
#[tokio::test]
async fn a_program_is_asked_to_try_itself_and_its_own_words_are_passed_on() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::testing::TempDir::new("demido-updates-asks");
    let program = dir.join("demido");
    let is = |does: &str| {
        std::fs::write(&program, format!("#!/bin/sh\n{does}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    is(r#"[ "$1 $2" = "update --trial" ] && echo "{\"version\":\"$(basename "$3")\",\"database\":7}""#);
    assert_eq!(ask_to_try(program.clone(), dir.join("1.2.3")).await.unwrap(), Tried { version: "1.2.3".into(), database: 7 });
    is("echo 'first words' >&2; echo 'demido: The database is damaged' >&2; exit 1");
    let refused = ask_to_try(program.clone(), dir.join("1.2.3")).await.unwrap_err().to_string();
    assert!(refused.starts_with("The database is damaged (exit status: 1)"), "{refused}");
    is("echo hello");
    assert!(ask_to_try(program, dir.join("1.2.3")).await.is_err());
}
