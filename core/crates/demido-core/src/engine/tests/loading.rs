//! A model that loads, and what goes on meanwhile (`engine/loading.rs`).

use super::*;

/// How long the models of these tests take to load, when that is to be noticed.
const SLOW: usize = 3_000;
/// At once, on a slow and busy build machine too, and far from `SLOW`.
const AT_ONCE: Duration = Duration::from_millis(1_500);

type Loading = tokio::task::JoinHandle<Result<LocalModel>>;

fn load(w: &World, id: &'static str) -> Loading {
    let engine = w.engine.clone();
    tokio::spawn(async move { engine.load(id).await })
}

/// Waits until the runtime has a model in this state.
async fn until_state(w: &World, id: &str, state: &str) {
    for _ in 0..500 {
        if w.stand.state(id) == state {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{id} never was {state}: it is {}", w.stand.state(id));
}

async fn listed(w: &World, id: &str) -> String {
    w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == id).unwrap().state
}

/// How many models the runtime was asked to load.
fn asked(w: &World) -> usize {
    w.stand.loads_asked.load(Ordering::Relaxed)
}

#[tokio::test]
async fn nothing_waits_for_a_model_that_loads() {
    let w = world("meanwhile", false);
    w.engine.load("small").await.unwrap();
    w.engine.load("vision").await.unwrap();
    w.stand.load_ms.store(SLOW, Ordering::Relaxed);
    let big = load(&w, "Big");
    until_state(&w, "Big", "loading").await;
    let from = Instant::now();
    assert_eq!((listed(&w, "Big").await.as_str(), listed(&w, "small").await.as_str()), ("loading", "loaded"));
    let answer = w.engine.answer("small", json!({ "model": "small", "messages": [] }), &AtomicBool::new(false), &mut |_| {}).await.unwrap();
    assert!(answer.content.ends_with("paint."), "{}", answer.content);
    assert_eq!(w.engine.load("small").await.unwrap().state, "loaded", "one that is loaded waits for no turn");
    w.engine.unload("vision", "asked").await.unwrap();
    w.engine.look_after().await;
    assert!(w.engine.is_loaded("small").await);
    assert_eq!(w.stand.state("vision"), "unloaded");
    assert!(from.elapsed() < AT_ONCE, "{:?}", from.elapsed());
    assert_eq!(w.stand.state("Big"), "loading", "all that while it loaded");
    assert_eq!(big.await.unwrap().unwrap().state, "loaded");
    assert_eq!(asked(&w), 3);
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_load_that_nobody_waits_for_is_given_up() {
    let w = world("given-up", false);
    w.stand.load_ms.store(700, Ordering::Relaxed);
    let small = load(&w, "small");
    until_state(&w, "small", "loading").await;
    small.abort();
    until_state(&w, "small", "unloaded").await;
    // Not later either, and it is said to have been unloaded, not to have died.
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(listed(&w, "small").await, "unloaded");
    until_logged(&w.events, "model.unloaded").await;
    assert_eq!(w.events.after(0, 100).unwrap().iter().find(|e| e.kind == "model.unloaded").unwrap().data["crashed"], false);
    // The turn is free again, for this model and for another.
    w.stand.load_ms.store(20, Ordering::Relaxed);
    assert_eq!(w.engine.load("Big").await.unwrap().state, "loaded");
    assert_eq!(w.engine.load("small").await.unwrap().state, "loaded");
    assert_eq!(asked(&w), 3);
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

/// The runtime makes room before it begins to load, and cannot be told to stop before that: it is told right after.
#[tokio::test]
async fn a_load_ended_while_the_runtime_makes_room_does_not_go_on() {
    let w = world("room", false);
    w.stand.room_ms.store(300, Ordering::Relaxed);
    w.stand.load_ms.store(300, Ordering::Relaxed);
    let small = load(&w, "small");
    until_asked(&w, 1).await;
    small.abort();
    let big = load(&w, "Big");
    until_asked(&w, 2).await;
    w.engine.unload("Big", "asked").await.unwrap();
    assert!(matches!(big.await.unwrap(), Err(Error::Stopped(_))));
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!((w.stand.state("small").as_str(), w.stand.state("Big").as_str()), ("unloaded", "unloaded"));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

async fn until_asked(w: &World, times: usize) {
    for _ in 0..500 {
        if asked(w) == times {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the runtime was asked {} times, not {times}", asked(w));
}

#[tokio::test]
async fn one_of_two_who_wait_for_a_model_may_leave() {
    let w = world("two-wait", false);
    w.stand.load_ms.store(900, Ordering::Relaxed);
    // The one who asked first leaves: the other goes on with it, before a third who wants another model.
    let first = load(&w, "small");
    until_state(&w, "small", "loading").await;
    let other_model = load(&w, "Big");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let second = load(&w, "small");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(listed(&w, "Big").await, "loading", "it waits for its turn, and is shown so");
    first.abort();
    assert_eq!(second.await.unwrap().unwrap().state, "loaded");
    assert_eq!(asked(&w), 1, "it was asked for once");
    // The one who came later leaves: nothing changes for the first.
    until_state(&w, "Big", "loading").await;
    let late = load(&w, "Big");
    tokio::time::sleep(Duration::from_millis(50)).await;
    late.abort();
    assert_eq!(other_model.await.unwrap().unwrap().state, "loaded");
    assert_eq!(asked(&w), 2);
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn unloading_a_model_that_loads_ends_it_for_everyone_who_waits() {
    let w = world("unload-loading", false);
    w.stand.load_ms.store(SLOW, Ordering::Relaxed);
    let (one, two) = (load(&w, "small"), load(&w, "small"));
    until_state(&w, "small", "loading").await;
    // Another waits for its turn, and is ended there: the runtime knows nothing of it yet.
    let waits = load(&w, "Big");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let from = Instant::now();
    w.engine.unload("Big", "asked").await.unwrap();
    assert!(matches!(waits.await.unwrap(), Err(Error::Stopped(_))));
    w.engine.unload("small", "asked").await.unwrap();
    assert_eq!(w.stand.state("small"), "unloaded");
    for waited in [one, two] {
        let why = waited.await.unwrap().unwrap_err();
        assert!(matches!(&why, Error::Stopped(said) if said.contains("was unloaded while it was being loaded")), "{why}");
    }
    assert!(matches!(w.engine.unload("small", "asked").await, Err(Error::Invalid(_))), "it is not loaded any more");
    // Whoever asks from now on has it loaded anew, and the turn is theirs at once.
    w.stand.load_ms.store(20, Ordering::Relaxed);
    assert_eq!(w.engine.load("small").await.unwrap().state, "loaded");
    assert!(from.elapsed() < AT_ONCE, "{:?}", from.elapsed());
    assert_eq!((asked(&w), w.stand.launches.load(Ordering::Relaxed)), (2, 1));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn demido_stops_without_waiting_for_a_load() {
    let w = world("stop-loading", false);
    w.stand.load_ms.store(SLOW, Ordering::Relaxed);
    let (loads, waits) = (load(&w, "small"), load(&w, "Big"));
    until_state(&w, "small", "loading").await;
    let from = Instant::now();
    w.engine.shutdown().await;
    assert!(from.elapsed() < AT_ONCE, "{:?}", from.elapsed());
    for waited in [loads, waits] {
        let why = waited.await.unwrap().unwrap_err();
        assert!(matches!(&why, Error::Stopped(said) if said.contains("Demido is being stopped")), "{why}");
    }
    assert!(!w.stand.is_alive());
    // Nothing is started again by whoever comes late.
    assert!(matches!(w.engine.load("small").await, Err(Error::Stopped(_))));
    assert!(matches!(w.engine.fits_beside("small").await, Err(Error::Stopped(_))));
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 1);
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_that_took_long_to_load_is_not_unloaded_the_moment_it_is_there() {
    let mut w = world("idle-loading", false);
    Arc::get_mut(&mut w.engine).unwrap().idle_for_tests = Some(Duration::from_millis(400));
    // It is measured first, for as long as an empty runtime is kept and longer; then it loads for longer than an unused
    // model stays.
    experts_model(&w);
    w.stand.measures_for_ms.store(300, Ordering::Relaxed);
    w.stand.load_ms.store(900, Ordering::Relaxed);
    let loading = load(&w, "Moe");
    while !loading.is_finished() {
        w.engine.look_after().await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    w.engine.look_after().await;
    assert_eq!(loading.await.unwrap().unwrap().state, "loaded");
    assert_eq!((w.stand.state("Moe").as_str(), w.stand.launches.load(Ordering::Relaxed)), ("loaded", 1));
    // From then on it counts as any other.
    tokio::time::sleep(Duration::from_millis(500)).await;
    w.engine.look_after().await;
    assert_eq!(w.stand.state("Moe"), "unloaded");
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

/// A change that would start the runtime again waits while a model loads, and holds from that model's next load; and no
/// model that is loaded is unloaded because another one's settings are written (the runtime unloads one whose settings
/// it finds changed).
#[tokio::test]
async fn what_is_set_while_a_model_loads_unloads_nothing_and_holds_from_the_next_load() {
    let w = world("set-loading", false);
    w.engine.load("vision").await.unwrap();
    w.stand.load_ms.store(600, Ordering::Relaxed);
    let big = load(&w, "Big");
    until_state(&w, "Big", "loading").await;
    for id in ["Big", "small", "vision"] {
        assert_eq!(w.engine.set_context(id, Some(4096)).await.unwrap().context, 4096);
    }
    w.settings.set("models.context", json!("16384")).unwrap();
    // A folder that is added now, with a model the runtime was not told of when it started.
    let other = w.home.join("other disk");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("Theirs.gguf"), vec![0u8; 200]).unwrap();
    w.settings.set("models.folders", json!(other.to_string_lossy())).unwrap();
    assert!(!w.engine.folders_changed().await);
    assert_eq!(big.await.unwrap().unwrap().state, "loaded");
    w.stand.load_ms.store(20, Ordering::Relaxed);
    assert_eq!(w.engine.load("small").await.unwrap().state, "loaded");
    assert_eq!(section(&w.home, "small"), "c = 4096\n");
    assert_eq!((w.stand.state("Big").as_str(), w.stand.state("vision").as_str()), ("loaded", "loaded"));
    // Each of the others once it loads again.
    assert_eq!((section(&w.home, "Big").as_str(), section(&w.home, "vision").as_str()), ("", ""));
    w.engine.unload("Big", "asked").await.unwrap();
    w.engine.load("Big").await.unwrap();
    assert_eq!((section(&w.home, "Big").trim_end(), section(&w.home, "vision").as_str()), ("c = 4096", ""));
    assert_eq!((w.stand.launches.load(Ordering::Relaxed), w.stand.state("vision").as_str()), (1, "loaded"));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_runtime_that_dies_while_a_model_loads_is_noticed_and_started_again() {
    let w = world("dies-loading", false);
    w.stand.load_ms.store(SLOW, Ordering::Relaxed);
    let loading = load(&w, "small");
    until_state(&w, "small", "loading").await;
    w.stand.die();
    let why = loading.await.unwrap().unwrap_err().to_string();
    assert!(why.contains("stopped while loading \"small\""), "{why}");
    w.stand.load_ms.store(20, Ordering::Relaxed);
    assert_eq!(w.engine.load("small").await.unwrap().state, "loaded");
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 2);
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}
