//! Demido updating itself (DECISIONS F21 to F23), against a stand-in of the project's releases on this computer, with
//! packages made and signed here as the release workflow makes and signs them.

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
fn signature(pair: &minisign::KeyPair, bytes: &[u8], version: &str) -> String {
    use base64::Engine as _;
    let comment = format!("timestamp:1796927015\tfile:package\tversion:{version}");
    let sig = minisign::sign(Some(&pair.pk), &pair.sk, std::io::Cursor::new(bytes), Some(&comment), Some("signature from tauri secret key")).unwrap().to_string();
    base64::engine::general_purpose::STANDARD.encode(sig)
}

fn key_of(pair: &minisign::KeyPair) -> String {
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

#[tokio::test]
async fn a_server_finds_a_newer_version_checks_it_against_the_key_and_puts_it_in_place_of_its_own_files() {
    let shared: Shared = Arc::default();
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", door.local_addr().unwrap());
    let app = Router::new()
        .route("/releases/latest/download/latest.json", axum::routing::get(latest))
        .route("/api/releases", axum::routing::get(listed))
        .route("/files/{name}", axum::routing::get(file))
        .with_state(shared.clone());
    tokio::spawn(async move { axum::serve(door, app).await.unwrap() });

    // A server's own folder, as a release unpacks it.
    let home = crate::testing::TempDir::new("demido-updates");
    let folder = home.join("demido-studio");
    std::fs::create_dir_all(folder.join("ui")).unwrap();
    let program = folder.join(if cfg!(windows) { "demido.exe" } else { "demido" });
    std::fs::write(&program, "the program, as it was").unwrap();
    std::fs::write(folder.join("ui/index.html"), "<p>the window, as it was</p>").unwrap();
    let db = Arc::new(crate::db::Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db, events.clone()).unwrap());
    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let updates = Updates::new(&home.join("data"), settings.clone(), events).for_a_test(program.clone(), &key_of(&pair), &at);
    assert_eq!(updates.how(), ("itself", None));

    // No release announces anything yet: nothing is offered, and nothing went wrong.
    shared.lock().unwrap().latest = serde_json::Value::Null;
    let now = updates.check().await.unwrap();
    assert!(now.offered.is_none() && now.problem.is_none() && now.checked_at.is_some(), "{:?}", now.problem);

    // A newer version, announced.
    let (name, bytes) = package("9.9.9", "new");
    {
        let mut r = shared.lock().unwrap();
        r.latest = announcement(&at, "9.9.9", &name, &signature(&pair, &bytes, "9.9.9"));
        r.files.insert(name.clone(), bytes.clone());
    }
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
        (changed, signature(&pair, &bytes, "9.9.9"), "does not match"),
        (bytes.clone(), signature(&pair, &bytes, "9.9.8"), "signed for version 9.9.8 but announced as 9.9.9"),
        (bytes.clone(), signature(&another, &bytes, "9.9.9"), "does not match"),
    ] {
        {
            let mut r = shared.lock().unwrap();
            r.latest = announcement(&at, "9.9.9", &name, &sig);
            r.files.insert(name.clone(), served);
        }
        updates.check().await.unwrap();
        let refused = updates.install().await.unwrap_err().to_string();
        assert!(refused.contains(said), "{refused}");
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "the program, as it was");
        assert!(updates.now().problem.is_some_and(|p| p.contains("Nothing was replaced")));
    }

    // Well signed: in place of the old files, which are kept beside, with the version they were.
    {
        let mut r = shared.lock().unwrap();
        r.latest = announcement(&at, "9.9.9", &name, &signature(&pair, &bytes, "9.9.9"));
        r.files.insert(name.clone(), bytes.clone());
    }
    updates.check().await.unwrap();
    assert_eq!(updates.install().await.unwrap(), "9.9.9");
    assert_eq!(std::fs::read_to_string(&program).unwrap(), "the program, new");
    assert_eq!(std::fs::read_to_string(folder.join("ui/index.html")).unwrap(), "<p>the window, new</p>");
    assert_eq!(std::fs::read_to_string(folder.join(".demido-before").join(program.file_name().unwrap())).unwrap(), "the program, as it was");
    assert_eq!(updates.now().before.as_deref(), Some(VERSION));
    assert!(updates.now().offered.is_none() && !folder.join(".demido-update").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o111, 0o111, "the program may be run");
    }

    // The Beta channel: the newest of every release, pre-releases too.
    let (beta_name, beta_bytes) = package("10.0.0-beta.1", "beta");
    {
        let mut r = shared.lock().unwrap();
        r.files.insert("beta.json".into(), serde_json::to_vec(&announcement(&at, "10.0.0-beta.1", &beta_name, &signature(&pair, &beta_bytes, "10.0.0-beta.1"))).unwrap());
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
    // Without the key.
    assert_eq!(updates(home.join("app/demido"), None).how().0, "unsigned");
}
