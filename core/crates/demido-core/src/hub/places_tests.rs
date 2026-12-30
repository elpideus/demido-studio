//! Models from ModelScope and from an address, the order of downloads, and newer versions: against a stand-in of each on
//! this computer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::newer::Downloaded;
use super::*;
use crate::db::Db;
use crate::testing::TempDir;

const MACHINE: Machine = Machine { card_mb: 12 * 1024, ram_mb: 32 * 1024, margin_mb: 922, context: 8192 };
const SOON: Duration = Duration::from_secs(20);

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A small made-up model file, with this much behind its names.
fn gguf(names: &[(&str, &str)], filler: usize) -> Vec<u8> {
    let dir = TempDir::new("demido-hub-gguf");
    let path = dir.join("m.gguf");
    crate::engine::gguf::write_for_test(&path, names, &[]);
    let mut bytes = std::fs::read(path).unwrap();
    bytes.extend((0..filler).map(|i| (i % 251) as u8));
    bytes
}

fn a_model(name: &str, filler: usize) -> Vec<u8> {
    gguf(
        &[("general.architecture", "qwen3"), ("general.type", "model"), ("general.name", name), ("general.size_label", "1.7B"), ("general.base_model.0.repo_url", "https://huggingface.co/test/tiny")],
        filler,
    )
}

/// What the stand-in has, and how it behaves.
#[derive(Default)]
struct Stage {
    files: HashMap<String, Vec<u8>>,
    /// Sent on to another address.
    sent_on: HashMap<String, String>,
    /// The connection breaks after so many bytes, once.
    breaks: HashMap<String, usize>,
    /// Given a little at a time.
    slow: HashSet<String>,
    /// Answered with this in place of anything else.
    instead: HashMap<String, Value>,
    /// Without a size, a stamp or ranges, as a page that makes its files as it goes.
    bare: HashSet<String>,
    checksums: bool,
    /// It answers everything with an error of its own.
    broken: bool,
    asked: Vec<(String, Option<String>)>,
}

type Shared = Arc<Mutex<Stage>>;

async fn stand_in(State(stage): State<Shared>, headers: HeaderMap, request: Request) -> Response {
    let path = request.uri().path().to_string();
    let range = headers.get(header::RANGE).and_then(|r| r.to_str().ok()).map(str::to_string);
    let mut stage = stage.lock().unwrap();
    stage.asked.push((path.clone(), range.clone()));
    if stage.broken {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    if let Some(value) = stage.instead.get(&path) {
        return ([(header::CONTENT_TYPE, "application/json")], value.to_string()).into_response();
    }
    if let Some(to) = stage.sent_on.get(&path) {
        let mut answer = (StatusCode::FOUND, [(header::LOCATION, to.clone())]).into_response();
        if stage.checksums
            && let Some(bytes) = stage.files.get(to)
        {
            answer.headers_mut().insert("x-linked-etag", format!("\"{}\"", sha(bytes)).parse().unwrap());
        }
        return answer;
    }
    let Some(bytes) = stage.files.get(&path).cloned() else { return StatusCode::NOT_FOUND.into_response() };
    let bare = stage.bare.contains(&path);
    let (from, to) = match range.as_deref().and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')).filter(|_| !bare) {
        Some((from, to)) => (from.parse::<usize>().unwrap(), to.parse::<usize>().map_or(bytes.len(), |t| (t + 1).min(bytes.len()))),
        None => (0, bytes.len()),
    };
    let mut answer = Response::builder();
    if !bare {
        answer = answer.header(header::ETAG, format!("\"{}\"", &sha(&bytes)[..12])).header(header::CONTENT_LENGTH, to - from);
    }
    if range.is_some() && !bare {
        answer = answer.status(206).header(header::CONTENT_RANGE, format!("bytes {from}-{}/{}", to - 1, bytes.len()));
    }
    let slow = stage.slow.contains(&path);
    // A look at the beginning is not where a download breaks.
    let breaks = if range.as_deref().is_some_and(|r| !r.ends_with('-')) { None } else { stage.breaks.remove(&path) };
    let end = breaks.map_or(to, |n| (from + n).min(to));
    let pieces: Vec<Vec<u8>> = bytes[from..end].chunks(2048).map(<[u8]>::to_vec).collect();
    let broke = breaks.is_some();
    let body = futures_util::stream::unfold((pieces.into_iter(), broke), move |(mut left, broke)| async move {
        if slow {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        match left.next() {
            Some(piece) => Some((Ok(axum::body::Bytes::from(piece)), (left, broke))),
            None if broke => {
                // What was written before it is on its way by then: a break in the same moment takes it along.
                tokio::time::sleep(Duration::from_millis(50)).await;
                Some((Err(std::io::Error::other("broke")), (left, false)))
            }
            None => None,
        }
    });
    answer.body(Body::from_stream(body)).unwrap()
}

struct World {
    hub: Arc<Hub>,
    stage: Shared,
    models: PathBuf,
    events: Arc<EventLog>,
    base: String,
    home: TempDir,
}

impl World {
    /// The same Demido, started again: what is kept is on disk.
    fn again(&self) -> Arc<Hub> {
        Arc::new(hub_at(&self.base, &self.models, &self.events, vec![Duration::from_millis(30); 2]))
    }

    fn put(&self, path: &str, bytes: Vec<u8>) -> String {
        self.stage.lock().unwrap().files.insert(path.into(), bytes);
        format!("{}{path}", self.base)
    }

    fn slow(&self, path: &str) {
        self.stage.lock().unwrap().slow.insert(path.into());
    }

    fn ranges(&self, path: &str) -> Vec<Option<String>> {
        self.stage.lock().unwrap().asked.iter().filter(|(p, _)| p == path).map(|(_, r)| r.clone()).collect()
    }

    fn note(&self, id: &str) -> Value {
        let all: Value = serde_json::from_slice(&std::fs::read(self.models.join(SOURCES)).unwrap()).unwrap();
        all[id].clone()
    }

    async fn state_is(&self, id: &str, state: &str) {
        let since = Instant::now();
        while since.elapsed() < SOON {
            if self.hub.downloads().iter().any(|d| d.id == id && d.state == state) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{id} is never {state}: {:#?}", self.hub.downloads());
    }
}

fn hub_at(base: &str, models: &std::path::Path, events: &Arc<EventLog>, waits: Vec<Duration>) -> Hub {
    Hub::at(base.into(), models.to_path_buf(), events.clone()).on_stand_ins(base.into(), vec![base.trim_start_matches("http://").into()], waits)
}

async fn a_stand_in() -> (Shared, String) {
    let stage: Shared = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(stand_in).with_state(stage.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (stage, base)
}

async fn world() -> World {
    let (stage, base) = a_stand_in().await;
    let home = TempDir::new("demido-hub-places");
    let models = home.join("models");
    std::fs::create_dir_all(&models).unwrap();
    let events = Arc::new(EventLog::new(Arc::new(Db::memory().unwrap())));
    World { hub: Arc::new(hub_at(&base, &models, &events, Vec::new())), stage, models, events, base, home }
}

/// ModelScope's answers for one model, as the real ones are shaped (asked on 2026-12-30), and its file behind another
/// address.
fn on_modelscope(w: &World, bytes: &[u8]) {
    let mut stage = w.stage.lock().unwrap();
    let files = json!({ "Code": 200, "Data": { "Files": [
        { "Path": "README.md", "Name": "README.md", "Size": 20, "Sha256": sha(b"x"), "Type": "blob" },
        { "Path": "sub", "Name": "sub", "Size": 0, "Sha256": "", "Type": "tree" },
        { "Path": "tiny-Q8_0.gguf", "Name": "tiny-Q8_0.gguf", "Size": bytes.len(), "Sha256": sha(bytes), "Type": "blob" },
    ] } });
    let facts = json!({ "Code": 200, "Data": { "Name": "tiny-GGUF", "Path": "qwen", "License": "apache-2.0", "Downloads": 10, "Stars": 3, "BaseModel": ["test/tiny"], "LastUpdatedTime": 1_760_000_000, "Tasks": [{ "Name": "text-generation" }], "ReadMeContent": "---\nlicense: apache-2.0\n---\n# Tiny", "ModelInfos": { "gguf": { "architecture": "qwen3", "chat_template": "{% if tools %}" } } } });
    let search = json!({ "data": { "total_count": 45, "models": [
        { "id": "qwen/tiny-GGUF", "downloads": 10, "likes": 3, "license": "apache-2.0", "tasks": ["text-generation"], "last_modified": "2026-10-01T00:00:00Z", "params": 1_700_000_000u64, "tags": ["library:gguf"], "gated": false },
        { "id": "someone/not-gguf", "tasks": ["text-generation"], "tags": ["library:transformers"] },
        { "id": "someone/pictures", "tasks": ["text-to-image-synthesis"], "tags": ["library:gguf"] },
    ] } });
    stage.instead.insert("/api/v1/models/qwen/tiny-GGUF".into(), facts);
    stage.instead.insert("/api/v1/models/qwen/tiny-GGUF/repo/files".into(), files);
    stage.instead.insert("/openapi/v1/models".into(), search);
    stage.instead.insert("/models/test/tiny/resolve/master/generation_config.json".into(), json!({ "temperature": 0.4 }));
    stage.sent_on.insert("/models/qwen/tiny-GGUF/resolve/master/tiny-Q8_0.gguf".into(), "/cdn/tiny".into());
    stage.files.insert("/cdn/tiny".into(), bytes.to_vec());
}

#[tokio::test]
async fn a_model_on_modelscope_is_found_shown_and_downloaded_as_one_on_hugging_face_is() {
    let w = world().await;
    let bytes = a_model("Tiny", 5000);
    on_modelscope(&w, &bytes);
    let page = w.hub.search_at(Place::ModelScope, "tiny", "downloads", &[], &[], false, None, MACHINE).await.unwrap();
    assert_eq!(page.models.iter().map(|m| (m.id.as_str(), m.licence.as_deref(), m.fits.as_deref())).collect::<Vec<_>>(), [("qwen/tiny-GGUF", Some("apache-2.0"), Some("fits"))]);
    assert_eq!((page.next.as_deref(), page.place), (Some("2"), Place::ModelScope));

    let looked = w.hub.look("https://modelscope.cn/models/qwen/tiny-GGUF/resolve/master/tiny-Q8_0.gguf", false, MACHINE).await.unwrap();
    assert_eq!((looked.what.as_str(), looked.repo.as_deref(), looked.quant.as_deref()), ("model", Some("qwen/tiny-GGUF"), Some("Q8_0")));
    let detail = w.hub.detail_at(Place::ModelScope, "qwen/tiny-GGUF", MACHINE).await.unwrap();
    assert_eq!((detail.card.as_deref(), detail.page.as_str(), detail.model.does.clone()), (Some("# Tiny"), "https://modelscope.cn/models/qwen/tiny-GGUF", vec!["tools".to_string()]));
    assert_eq!(detail.quants[0].files[0].sha256.as_deref(), Some(sha(&bytes).as_str()));

    let started = w.hub.start_from(Place::ModelScope, "qwen/tiny-GGUF", "Q8_0", None, MACHINE).await.unwrap();
    assert!(started.checksum && started.place == Place::ModelScope);
    let done = w.hub.wait_for(&started.id, SOON).await.unwrap();
    assert_eq!(done.state, "done", "{:?}", done.problem);
    assert_eq!(std::fs::read(w.models.join("tiny-Q8_0.gguf")).unwrap(), bytes);
    let note = w.note("tiny-Q8_0");
    assert_eq!((note["place"].as_str(), note["repo"].as_str(), note["maker_sampling"]["temperature"].as_f64()), (Some("modelscope"), Some("qwen/tiny-GGUF"), Some(0.4)));
}

#[tokio::test]
async fn a_file_at_an_address_is_looked_at_before_it_is_taken_and_what_has_no_checksum_is_said() {
    let w = world().await;
    let bytes = a_model("Tiny 1.7B", 9000);
    let address = w.put("/files/tiny-Q4_K_M.gguf", bytes.clone());
    let looked = w.hub.look(&format!("{address}?key=secret"), false, MACHINE).await.unwrap();
    let file = looked.file.unwrap();
    assert_eq!((looked.what.as_str(), file.address.as_str(), file.name.as_str(), file.size), ("file", address.as_str(), "tiny-Q4_K_M.gguf", bytes.len() as u64));
    assert_eq!((file.title.as_deref(), file.quant.as_deref(), file.size_label.as_deref(), file.base_model.as_deref()), (Some("Tiny 1.7B"), Some("Q4_K_M"), Some("1.7B"), Some("test/tiny")));
    assert!(!file.checksum && file.resumes && !file.encrypted && !file.on_disk && file.fits == "fits");

    let started = w.hub.start_address(&address, false, MACHINE).await.unwrap();
    assert!(!started.checksum && started.repo.is_empty() && started.from == address);
    let done = w.hub.wait_for(&started.id, SOON).await.unwrap();
    assert_eq!(done.state, "done", "{:?}", done.problem);
    let note = w.note("tiny-Q4_K_M");
    assert_eq!(
        (note["place"].as_str(), note["address"].as_str(), note["files"][0]["sha256"].as_str()),
        (Some("link"), Some(address.as_str()), Some(sha(&bytes).as_str())),
        "it is known again by its own checksum"
    );
    assert!(w.hub.look(&address, false, MACHINE).await.unwrap().file.unwrap().on_disk);
    assert!(w.hub.start_address(&address, false, MACHINE).await.unwrap_err().to_string().contains("already"));

    // Sent on, with the checksum said on the way.
    w.stage.lock().unwrap().checksums = true;
    w.stage.lock().unwrap().sent_on.insert("/get".into(), "/files/other-Q8_0.gguf".into());
    w.put("/files/other-Q8_0.gguf", a_model("Other", 10));
    let file = w.hub.look(&format!("{}/get", w.base), false, MACHINE).await.unwrap().file.unwrap();
    assert!(file.checksum);
    assert_eq!(file.name, "Other.gguf", "an address without a name: the file's own");
}

#[tokio::test]
async fn what_is_no_model_is_said_to_be_none_and_why() {
    let w = world().await;
    let page = w.put("/page", b"<!doctype html><title>Models</title>".to_vec());
    let part = w.put("/mmproj.gguf", gguf(&[("general.architecture", "clip"), ("general.type", "mmproj")], 10));
    let adapter = w.put("/lora.gguf", gguf(&[("general.architecture", "llama"), ("general.type", "adapter")], 10));
    let bare = w.put("/made/m.gguf", a_model("Made", 10));
    w.stage.lock().unwrap().bare.insert("/made/m.gguf".into());
    let split = w.put("/big-Q4_K_M-00001-of-00002.gguf", a_model("Big", 10));
    for (address, why) in [
        (page, "not a GGUF file"),
        (part, "lets one see pictures"),
        (adapter, "is an adapter"),
        (bare, "does not say how large"),
        (split, "does not give number 2"),
        (format!("{}/none.gguf", w.base), "has nothing at that address"),
    ] {
        let said = w.hub.look(&address, false, MACHINE).await.unwrap_err().to_string();
        assert!(said.contains(why), "{address}: {said}");
    }
    // With its other half beside it, it is one model.
    w.put("/big-Q4_K_M-00002-of-00002.gguf", a_model("Big", 30));
    let address = format!("{}/big-Q4_K_M-00001-of-00002.gguf", w.base);
    let file = w.hub.look(&address, false, MACHINE).await.unwrap().file.unwrap();
    assert_eq!((file.parts, file.local_id.as_str()), (2, "big-Q4_K_M"));
    let started = w.hub.start_address(&address, false, MACHINE).await.unwrap();
    assert_eq!(w.hub.wait_for(&started.id, SOON).await.unwrap().state, "done");
    assert!(w.models.join("big-Q4_K_M/big-Q4_K_M-00002-of-00002.gguf").exists());
}

#[tokio::test]
async fn an_address_on_this_computers_own_network_waits_for_the_persons_yes_however_it_is_reached() {
    let w = world().await;
    let (home, at_home) = a_stand_in().await;
    home.lock().unwrap().files.insert("/m.gguf".into(), a_model("Mine", 10));
    let mine = format!("{at_home}/m.gguf");
    let looked = w.hub.look(&mine, false, MACHINE).await.unwrap();
    assert_eq!((looked.what.as_str(), looked.file), ("own_network", None));
    assert!(looked.says.unwrap().contains("not on the internet"));
    // An address that sends on to it; and a download of it without a yes.
    w.stage.lock().unwrap().sent_on.insert("/away.gguf".into(), mine.clone());
    assert_eq!(w.hub.look(&format!("{}/away.gguf", w.base), false, MACHINE).await.unwrap().what, "own_network");
    assert!(w.hub.start_address(&mine, false, MACHINE).await.unwrap_err().to_string().contains("say yes to that first"));
    assert!(home.lock().unwrap().asked.is_empty(), "nothing was asked there");
    // With it.
    let file = w.hub.look(&mine, true, MACHINE).await.unwrap().file.unwrap();
    assert!(file.own_network && !file.encrypted);
    assert_eq!(w.hub.look(&mine, false, MACHINE).await.unwrap().what, "own_network", "a yes is for once");
    let started = w.hub.start_address(&mine, true, MACHINE).await.unwrap();
    assert_eq!(w.hub.wait_for(&started.id, SOON).await.unwrap().state, "done");
}

#[tokio::test]
async fn downloads_go_in_their_order_and_are_paused_and_gone_on_with() {
    let w = world().await;
    let mut ids = Vec::new();
    for name in ["a", "b", "c"] {
        let path = format!("/{name}.gguf");
        let address = w.put(&path, a_model(name, 60_000));
        // Looked at in a moment; it is the download that takes long.
        w.hub.look(&address, false, MACHINE).await.unwrap();
        w.slow(&path);
        ids.push(w.hub.start_address(&address, false, MACHINE).await.unwrap().id);
    }
    let names = |hub: &Hub| hub.downloads().iter().map(|d| format!("{} {}", d.local_id, d.state)).collect::<Vec<_>>();
    assert_eq!(names(&w.hub), ["a downloading", "b waiting", "c waiting"]);
    // Paused, the next begins; the last is put before it; then at once.
    tokio::time::sleep(Duration::from_millis(80)).await;
    let paused = w.hub.pause(&ids[0]).await.unwrap();
    assert_eq!(paused.state, "paused");
    w.state_is(&ids[1], "downloading").await;
    w.hub.put_in_order(&ids[2], To::First).await.unwrap();
    assert_eq!(names(&w.hub), ["c waiting", "a paused", "b downloading"]);
    w.hub.put_in_order(&ids[2], To::Now).await.unwrap();
    w.state_is(&ids[2], "downloading").await;
    assert_eq!(names(&w.hub), ["c downloading", "b waiting", "a paused"], "what went gives way, and is next");
    // Up, down and last.
    w.hub.put_in_order(&ids[0], To::Up).await.unwrap();
    assert_eq!(names(&w.hub), ["c downloading", "a paused", "b waiting"]);
    w.hub.put_in_order(&ids[0], To::Down).await.unwrap();
    w.hub.put_in_order(&ids[1], To::Last).await.unwrap();
    assert_eq!(names(&w.hub), ["c downloading", "a paused", "b waiting"]);
    // Gone on with, from where it was; all of them end.
    w.stage.lock().unwrap().slow.clear();
    w.hub.resume(&ids[0]).await.unwrap();
    for id in &ids {
        assert_eq!(w.hub.wait_for(id, SOON).await.unwrap().state, "done");
    }
    assert_eq!(std::fs::read(w.models.join("a.gguf")).unwrap(), a_model("a", 60_000));
    assert!(w.ranges("/a.gguf").iter().flatten().any(|r| r.ends_with('-') && r != "bytes=0-"), "the rest was asked for: {:?}", w.ranges("/a.gguf"));
    assert!(!w.models.join(".downloads.json").exists(), "nothing is left to go on with");
}

#[tokio::test]
async fn what_was_going_when_demido_stopped_goes_on_and_what_was_paused_stays_so() {
    let w = world().await;
    let mut ids = Vec::new();
    for name in ["going", "paused"] {
        let path = format!("/{name}.gguf");
        let address = w.put(&path, a_model(name, 80_000));
        w.hub.look(&address, false, MACHINE).await.unwrap();
        w.slow(&path);
        ids.push(w.hub.start_address(&address, false, MACHINE).await.unwrap().id);
    }
    w.hub.pause(&ids[1]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Demido ends in the middle of it, saying nothing: what it wrote down is all there is.
    let list = std::fs::read(w.models.join(".downloads.json")).unwrap();
    let later = w.again();
    let states = |hub: &Hub| hub.downloads().iter().map(|d| format!("{} {}", d.local_id, d.state)).collect::<Vec<_>>();
    assert_eq!(states(&later), ["going paused", "paused paused"], "a command that looks at the list begins nothing");
    assert!(later.downloads()[0].done > 0);
    w.hub.stop(&ids[0], false).await.unwrap();
    std::fs::write(w.models.join(".downloads.json"), list).unwrap();
    let later = w.again();
    w.stage.lock().unwrap().slow.clear();
    later.go_on();
    assert_eq!(later.wait_for(&ids[0], SOON).await.unwrap().state, "done");
    assert_eq!(states(&later), ["going done", "paused paused"]);
    // Taken off the list with what came of it.
    let left = w.models.join(INCOMING).join("paused");
    std::fs::create_dir_all(&left).unwrap();
    later.stop(&ids[1], true).await.unwrap();
    assert!(!left.exists() && states(&later) == ["going done"]);
}

#[tokio::test]
async fn a_connection_that_breaks_is_tried_again_and_another_file_in_its_place_is_not_taken_unasked() {
    let w = world().await;
    let bytes = a_model("Breaks", 50_000);
    let address = w.put("/breaks.gguf", bytes.clone());
    w.stage.lock().unwrap().breaks.insert("/breaks.gguf".into(), 20_000);
    let hub = w.again();
    let started = hub.start_address(&address, false, MACHINE).await.unwrap();
    let done = hub.wait_for(&started.id, SOON).await.unwrap();
    assert_eq!(done.state, "done", "{:?}", done.problem);
    assert_eq!(std::fs::read(w.models.join("breaks.gguf")).unwrap(), bytes);
    assert!(w.ranges("/breaks.gguf").iter().flatten().any(|r| r == "bytes=20000-"), "{:?}", w.ranges("/breaks.gguf"));

    // Without trying again: it says so, and keeps what came. Then the file is another.
    let address = w.put("/other.gguf", a_model("Other", 50_000));
    w.stage.lock().unwrap().breaks.insert("/other.gguf".into(), 20_000);
    let started = w.hub.start_address(&address, false, MACHINE).await.unwrap();
    let ended = w.hub.wait_for(&started.id, SOON).await.unwrap();
    assert!(ended.state == "failed" && ended.problem.as_deref().unwrap().contains("broke off"), "{ended:?}");
    let new = a_model("Other", 60_000);
    w.put("/other.gguf", new.clone());
    w.hub.resume(&started.id).await.unwrap();
    let ended = w.hub.wait_for(&started.id, SOON).await.unwrap();
    assert!(ended.state == "failed" && ended.problem.as_deref().unwrap().contains("another one than it was"), "{ended:?}");
    assert!(!w.models.join("other.gguf").exists());
    // Told, the person goes on: the new one, whole.
    w.hub.resume(&started.id).await.unwrap();
    let ended = w.hub.wait_for(&started.id, SOON).await.unwrap();
    assert_eq!((ended.state.as_str(), ended.total), ("done", new.len() as u64), "{:?}", ended.problem);
    assert_eq!(std::fs::read(w.models.join("other.gguf")).unwrap(), new);
}

#[derive(Default)]
struct Loaded(Mutex<Vec<String>>);

impl Uses for Loaded {
    fn let_go<'a>(&'a self, model: &'a str) -> BoxFuture<'a, Result<()>> {
        self.0.lock().unwrap().push(format!("{model} let go"));
        Box::pin(async { Ok(()) })
    }
    fn changed<'a>(&'a self, model: &'a str) -> BoxFuture<'a, ()> {
        self.0.lock().unwrap().push(format!("{model} changed"));
        Box::pin(async {})
    }
}

/// As if it had been downloaded long ago, and other things written down beside it.
fn long_ago(w: &World, id: &str) {
    let path = w.models.join(SOURCES);
    let mut all: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    all[id]["downloaded_at"] = json!(1_000);
    all[id]["vision_part"] = json!({ "repo": "ggml-org/tiny-GGUF" });
    all["by hand"] = json!({ "vision_part": { "repo": "x/y" } });
    std::fs::write(path, all.to_string()).unwrap();
}

#[tokio::test]
async fn a_newer_version_is_said_and_takes_the_models_place_only_when_it_is_whole() {
    let w = world().await;
    let old = a_model("Tiny", 5000);
    on_modelscope(&w, &old);
    let uses = Arc::new(Loaded::default());
    w.hub.used_by(uses.clone());
    let started = w.hub.start_from(Place::ModelScope, "qwen/tiny-GGUF", "Q8_0", None, MACHINE).await.unwrap();
    w.hub.wait_for(&started.id, SOON).await.unwrap();
    let mine = [Downloaded { model: "tiny-Q8_0".into(), folder: w.models.clone(), noted_as: "tiny-Q8_0".into() }];
    // Just downloaded: nobody is asked.
    assert!(!w.hub.look_for_newer(&mine, true, MACHINE).await.unwrap());
    long_ago(&w, "tiny-Q8_0");
    let hub = w.again();
    hub.used_by(uses.clone());
    assert!(!hub.look_for_newer(&mine, false, MACHINE).await.unwrap(), "the same files are no newer version");
    assert_eq!((hub.newer(&mine).models.len(), hub.newer(&mine).of, hub.newer(&mine).looked_at.is_some()), (0, 1, true));

    // The maker puts a corrected file there. Within the week nobody is asked by itself, nor within the hour when asked.
    let new = a_model("Tiny", 7000);
    on_modelscope(&w, &new);
    let hub = w.again();
    hub.used_by(uses.clone());
    assert!(!hub.look_for_newer(&mine, true, MACHINE).await.unwrap());
    let kept = w.models.join(".newer.json");
    let aged = std::fs::read_to_string(&kept).unwrap();
    let mut aged: Value = serde_json::from_str(&aged).unwrap();
    aged.as_object_mut().unwrap().values_mut().for_each(|l| l["looked_at"] = json!(5));
    std::fs::write(&kept, aged.to_string()).unwrap();
    assert!(hub.look_for_newer(&mine, false, MACHINE).await.unwrap());
    let found = hub.newer(&mine).models;
    assert_eq!((found.len(), found[0].size, found[0].files.clone()), (1, new.len() as u64, vec!["tiny-Q8_0.gguf".to_string()]));
    // Passed over, it is not said again; taken all the same, it is downloaded and changes places.
    hub.pass_over(&mine[0]);
    assert!(hub.newer(&mine).models.is_empty());
    assert_eq!(std::fs::read(w.models.join("tiny-Q8_0.gguf")).unwrap(), old);
    let started = hub.take_newer(&mine[0], MACHINE).await.unwrap();
    assert_eq!(started.replaces.as_deref(), Some("tiny-Q8_0"));
    let done = hub.wait_for(&started.id, SOON).await.unwrap();
    assert_eq!(done.state, "done", "{:?}", done.problem);
    assert_eq!(std::fs::read(w.models.join("tiny-Q8_0.gguf")).unwrap(), new);
    assert_eq!(*uses.0.lock().unwrap(), ["tiny-Q8_0 let go", "tiny-Q8_0 changed"]);
    assert!(hub.newer(&mine).models.is_empty());
    assert!(hub.take_newer(&mine[0], MACHINE).await.unwrap_err().to_string().contains("no newer version"));
    // What else was written down there stayed.
    assert_eq!((w.note("tiny-Q8_0")["vision_part"]["repo"].as_str(), w.note("by hand")["vision_part"]["repo"].as_str()), (Some("ggml-org/tiny-GGUF"), Some("x/y")));
    assert_eq!(std::fs::read_dir(w.models.join(INCOMING)).unwrap().count(), 0, "nothing of the old one is left");
    drop(w.home);
}

#[tokio::test]
async fn a_newer_version_leaves_what_the_person_added_to_the_models_folder() {
    // The second time Demido ended before, when the old one had left and the new one was not in its place yet.
    for ended in [false, true] {
        let w = world().await;
        let address = w.put("/m.gguf", a_model("M", 100));
        let started = w.hub.start_address(&address, false, MACHINE).await.unwrap();
        w.hub.wait_for(&started.id, SOON).await.unwrap();
        // A vision part was lent to it: it is a folder of both.
        std::fs::create_dir(w.models.join("lent")).unwrap();
        std::fs::rename(w.models.join("m.gguf"), w.models.join("lent/m.gguf")).unwrap();
        std::fs::rename(w.models.join("lent"), w.models.join("m")).unwrap();
        std::fs::write(w.models.join("m/mmproj-m.gguf"), b"sees").unwrap();
        long_ago(&w, "m");
        let new = a_model("M", 300);
        w.put("/m.gguf", new.clone());
        let mine = [Downloaded { model: "m".into(), folder: w.models.clone(), noted_as: "m".into() }];
        let hub = w.again();
        assert!(hub.look_for_newer(&mine, true, MACHINE).await.unwrap());
        if ended {
            std::fs::create_dir_all(w.models.join(".incoming/m.before")).unwrap();
            std::fs::rename(w.models.join("m"), w.models.join(".incoming/m.before/m")).unwrap();
        }
        let started = hub.take_newer(&mine[0], MACHINE).await.unwrap();
        let done = hub.wait_for(&started.id, SOON).await.unwrap();
        assert_eq!(done.state, "done", "{:?}", done.problem);
        assert_eq!(std::fs::read(w.models.join("m/m.gguf")).unwrap(), new);
        assert_eq!(std::fs::read(w.models.join("m/mmproj-m.gguf")).unwrap(), b"sees");
        assert!(!w.models.join(".incoming/m.before").exists());
    }
}

/// Hugging Face's answer for a repository with these files, and the files.
fn on_hugging_face(w: &World, repo: &str, files: &[(&str, Vec<u8>)]) {
    let mut stage = w.stage.lock().unwrap();
    let siblings: Vec<Value> = files.iter().map(|(name, bytes)| json!({ "rfilename": name, "size": bytes.len(), "lfs": { "size": bytes.len(), "sha256": sha(bytes) } })).collect();
    stage.instead.insert(format!("/api/models/{repo}"), json!({ "id": repo, "sha": "abc", "gated": false, "siblings": siblings }));
    for (name, bytes) in files {
        stage.files.insert(format!("/{repo}/resolve/abc/{name}"), bytes.clone());
    }
}

#[tokio::test]
async fn no_name_from_elsewhere_leads_out_of_the_folder_of_downloads() {
    let w = world().await;
    std::fs::write(w.models.join("mine.gguf"), b"the person's own").unwrap();
    std::fs::create_dir_all(w.models.join(INCOMING).join("another")).unwrap();
    // A file whose name without its ending is the folder above, and one that has no name before its ending.
    for name in ["...gguf", ".gguf"] {
        on_hugging_face(&w, "test/odd", &[(name, a_model("Odd", 80_000))]);
        w.slow(&format!("/test/odd/resolve/abc/{name}"));
        let hub = w.again();
        for quant in ["..", ""] {
            if let Ok(started) = hub.start("test/odd", quant, MACHINE).await {
                hub.stop(&started.id, true).await.unwrap();
            }
        }
        assert!(w.models.join("mine.gguf").exists(), "a download of {name:?} taken off the list took every model with it");
        assert!(w.models.join(INCOMING).join("another").exists(), "a download of {name:?} taken off the list took the others' files with it");
        // However a download comes to be named so, it is not begun.
        let one = HubFile { path: name.into(), size: 10, sha256: None };
        let new = super::downloads::New {
            pieces: hub.pieces_of(Place::HuggingFace, "test/odd", "abc", &[one]),
            shape: super::downloads::Shape::File,
            source: Default::default(),
            local_id: name.trim_end_matches(".gguf").into(),
            folder: w.models.clone(),
            from: String::new(),
            gated: false,
            part_for: None,
            replaces: None,
        };
        assert!(hub.add(new).is_err(), "{name}");
    }
}

#[tokio::test]
async fn of_two_sizes_with_one_quantization_the_one_asked_for_is_downloaded() {
    let w = world().await;
    let (plain, dynamic) = (a_model("Plain", 100), a_model("Dynamic", 300));
    on_hugging_face(&w, "test/two", &[("Q5_K_M/two-Q5_K_M.gguf", plain), ("UD-Q5_K_M/two-UD-Q5_K_M.gguf", dynamic.clone())]);
    let detail = w.hub.detail_at(Place::HuggingFace, "test/two", MACHINE).await.unwrap();
    let wanted = detail.quants.iter().find(|q| q.local_id == "two-UD-Q5_K_M").unwrap();
    // As the window asks for it: by the name it shows.
    let started = w.hub.start("test/two", &wanted.name, MACHINE).await.unwrap();
    assert_eq!(w.hub.wait_for(&started.id, SOON).await.unwrap().state, "done");
    assert_eq!(std::fs::read(w.models.join("two-UD-Q5_K_M.gguf")).unwrap(), dynamic);
    assert!(!w.models.join("two-Q5_K_M.gguf").exists());
}

#[tokio::test]
async fn a_place_that_does_not_answer_keeps_no_other_model_from_being_looked_at() {
    let w = world().await;
    // One from an address whose server is gone since, and one from a hub.
    let (gone, base) = a_stand_in().await;
    gone.lock().unwrap().files.insert("/lost.gguf".into(), a_model("Lost", 100));
    let old = a_model("Tiny", 5000);
    on_modelscope(&w, &old);
    let hub_with = |stand_ins: Vec<String>| {
        let hub = Hub::at(w.base.clone(), w.models.clone(), w.events.clone());
        Arc::new(hub.on_stand_ins(w.base.clone(), stand_ins, Vec::new()))
    };
    let both = vec![w.base.trim_start_matches("http://").to_string(), base.trim_start_matches("http://").to_string()];
    let hub = hub_with(both.clone());
    let lost = hub.start_address(&format!("{base}/lost.gguf"), false, MACHINE).await.unwrap();
    assert_eq!(hub.wait_for(&lost.id, SOON).await.unwrap().state, "done");
    let tiny = hub.start_from(Place::ModelScope, "qwen/tiny-GGUF", "Q8_0", None, MACHINE).await.unwrap();
    assert_eq!(hub.wait_for(&tiny.id, SOON).await.unwrap().state, "done");
    long_ago(&w, "lost");
    long_ago(&w, "tiny-Q8_0");
    on_modelscope(&w, &a_model("Tiny", 7000));
    // Its server is still there and answers that it cannot, as a tunnel does whose other end is gone.
    gone.lock().unwrap().broken = true;
    let mine = ["lost", "tiny-Q8_0"].map(|name| Downloaded { model: name.into(), folder: w.models.clone(), noted_as: name.into() });
    let hub = hub_with(both);
    let looked = hub.look_for_newer(&mine, false, MACHINE).await;
    assert_eq!(hub.newer(&mine).models.iter().map(|m| m.model.as_str()).collect::<Vec<_>>(), ["tiny-Q8_0"], "{looked:?}");
    assert!(looked.unwrap(), "a newer one was found");
    // With nothing else to look at, it is said that the place does not answer.
    assert!(hub.look_for_newer(&mine[..1], true, MACHINE).await.is_err());
}

#[tokio::test]
async fn what_came_of_a_paused_download_is_not_lost_to_one_there_is_no_room_for() {
    let w = world().await;
    let address = w.put("/same.gguf", a_model("Same", 80_000));
    w.slow("/same.gguf");
    let paused = w.hub.start_address(&address, false, MACHINE).await.unwrap();
    let part = w.models.join(INCOMING).join("same");
    let since = Instant::now();
    while w.hub.downloads()[0].done == 0 && since.elapsed() < SOON {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    w.hub.pause(&paused.id).await.unwrap();
    // The same name from elsewhere, larger than any disk.
    let siblings = json!([{ "rfilename": "same.gguf", "size": u64::MAX / 4, "lfs": { "size": u64::MAX / 4, "sha256": "00" } }]);
    w.stage.lock().unwrap().instead.insert("/api/models/test/same".into(), json!({ "id": "test/same", "sha": "abc", "gated": false, "siblings": siblings }));
    let said = w.hub.start("test/same", "same", MACHINE).await.unwrap_err().to_string();
    assert!(said.contains("not room"), "{said}");
    assert_eq!(w.hub.downloads().iter().map(|d| d.state.as_str()).collect::<Vec<_>>(), ["paused"]);
    assert!(std::fs::read_dir(&part).unwrap().count() > 0, "what came of it is there to go on from");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_asked_for_many_times_at_once_is_one() {
    let w = world().await;
    let address = w.put("/once.gguf", a_model("Once", 80_000));
    w.slow("/once.gguf");
    w.hub.look(&address, false, MACHINE).await.unwrap();
    let asked = (0..16).map(|_| {
        let (hub, address) = (w.hub.clone(), address.clone());
        tokio::spawn(async move { hub.start_address(&address, false, MACHINE).await.map(|d| d.id) })
    });
    let ids: HashSet<String> = futures_util::future::join_all(asked).await.into_iter().map(|r| r.unwrap().unwrap()).collect();
    assert_eq!((ids.len(), w.hub.downloads().len()), (1, 1));
}
