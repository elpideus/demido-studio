//! The engine, against a stand-in for the runtime's router that runs inside the test (`stand_in.rs`).

use std::sync::atomic::Ordering;

use super::stand_in::{Stand, StandLauncher};
use super::*;
use crate::db::Db;
use crate::runtime::Source;

mod loading;
mod moving;
mod sets;

struct World {
    engine: Arc<Engine>,
    stand: Arc<Stand>,
    events: Arc<EventLog>,
    settings: Arc<Settings>,
    db: Arc<Db>,
    home: PathBuf,
}

impl World {
    /// Demido is stopped, and started again with what it knew.
    async fn stopped_and_started(&self) {
        self.engine.shutdown().await;
        self.engine.closing.store(false, Ordering::Relaxed);
    }
}

/// The same data folder, opened as a Demido that was started again would open it.
fn world_at(home: &Path) -> World {
    let db = Arc::new(Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
    let runtimes = Arc::new(Runtimes::new(home, events.clone(), Source::default()).unwrap());
    let stand = Stand::new(home.join("models"));
    let engine = Engine::new(home, runtimes, settings.clone(), events.clone(), Arc::new(StandLauncher(stand.clone())))
        .stop_empty_router_after(Duration::from_millis(40))
        .on_computer(test_computer)
        .with_db(db.clone());
    World { engine: Arc::new(engine), stand, events, settings, db, home: home.to_path_buf() }
}

/// A data folder with three models (one of them a folder of two files) and, unless `bare`, an installed runtime.
fn world(name: &str, bare: bool) -> World {
    let home = std::env::temp_dir().join(format!("demido-engine-{name}-{}", uuid::Uuid::new_v4()));
    let models = home.join("models");
    std::fs::create_dir_all(models.join("vision")).unwrap();
    std::fs::write(models.join("small.gguf"), vec![0u8; 100]).unwrap();
    std::fs::write(models.join("Big.gguf"), vec![0u8; 3000]).unwrap();
    std::fs::write(models.join("vision/vision.gguf"), vec![0u8; 500]).unwrap();
    std::fs::write(models.join("vision/mmproj-f16.gguf"), vec![0u8; 50]).unwrap();
    std::fs::write(models.join("notes.txt"), "not a model").unwrap();
    if !bare {
        let folder = home.join("runtimes/llama.cpp/llama.cpp-test-cpu");
        std::fs::create_dir_all(&folder).unwrap();
        let note = json!({ "id": "llama.cpp-test-cpu", "runtime": "llama.cpp", "build": "test", "backend": "cpu", "name": "llama.cpp · CPU", "files": [], "checked": true,
            "server": "llama-server", "lib_dirs": [], "version": "version: test", "problem": null, "installed_at": 1, "size": 1 });
        std::fs::write(folder.join("demido-runtime.json"), note.to_string()).unwrap();
    }
    let db = Arc::new(Db::memory().unwrap());
    let events = Arc::new(EventLog::new(db.clone()));
    let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
    let runtimes = Arc::new(Runtimes::new(&home, events.clone(), Source::default()).unwrap());
    let stand = Stand::new(models);
    let engine = Engine::new(&home, runtimes, settings.clone(), events.clone(), Arc::new(StandLauncher(stand.clone())))
        .stop_empty_router_after(Duration::from_millis(40))
        .on_computer(test_computer)
        .with_db(db.clone());
    World { engine: Arc::new(engine), stand, events, settings, db, home }
}

/// The computer the tests run on, as Demido sees it: a card of 12,000 MiB with 11,000 free, 8 cores of 16 threads.
fn test_computer() -> crate::system::ForModels {
    crate::system::ForModels { card_free_mb: Some(11_000), card_total_mb: Some(12_000), cores: Some(8), threads: 16, memory_mb: 32_768 }
}

/// A model made of experts, as its file says, in the folder; the stand-in's card is too small for all of it (20 GB),
/// and with its experts in the computer's memory (30 GB there) the rest takes 3,000 MiB, and a token 1 KiB.
fn experts_model(w: &World) {
    super::gguf::write_for_test(&w.home.join("models/Moe.gguf"), &[("general.architecture", "qwen3moe")], &[("qwen3moe.expert_count", 128.0)]);
    w.stand.needs_mb.lock().unwrap().insert("Moe".into(), 20_000);
    w.stand.experts_needs_mb.lock().unwrap().insert("Moe".into(), 3_000);
    w.stand.host_mb.lock().unwrap().insert("Moe".into(), 30_000);
    *w.stand.kv_per_token.lock().unwrap() = 1_024;
}

fn section(home: &Path, model: &str) -> String {
    let presets = std::fs::read_to_string(home.join("engine/presets.ini")).unwrap();
    presets.split(&format!("[{model}]\n")).nth(1).map(|rest| rest.split("\n[").next().unwrap_or_default().to_string()).unwrap_or_default()
}

fn kinds(events: &EventLog) -> Vec<String> {
    events.after(0, 100).unwrap().into_iter().map(|e| e.kind).collect()
}

/// The router's news reaches the log a moment after the fact.
async fn until_logged(events: &EventLog, kind: &str) {
    // Generous: a shared build machine can be slow, and this only waits as long as it has to.
    for _ in 0..500 {
        if kinds(events).iter().any(|k| k == kind) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("\"{kind}\" never reached the log; it holds {:?}", kinds(events));
}

#[tokio::test]
async fn looking_at_the_models_starts_nothing() {
    let w = world("look", false);
    let list = w.engine.list().await.unwrap();
    assert_eq!(list.models.iter().map(|m| (m.id.as_str(), m.size, m.state.as_str())).collect::<Vec<_>>(), [("Big", 3000, "unloaded"), ("small", 100, "unloaded"), ("vision", 550, "unloaded")]);
    assert_eq!((list.engine.running, list.engine.runtime.as_deref()), (false, Some("llama.cpp · CPU (test)")));
    assert_eq!((list.engine.context, list.engine.margin_mb, list.engine.idle_unload_min), (8192, 922, Some(5)));
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 0);
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_is_deleted_from_the_folder_loaded_or_not_with_what_was_kept_about_it() {
    let w = world("delete", false);
    let models = w.home.join("models");
    std::fs::write(models.join(".sources.json"), r#"{"small": {"repo": "test/small-GGUF"}, "Big": {"repo": "test/big-GGUF"}}"#).unwrap();
    w.engine.set_model_settings("small", crate::engine::sampling::Sampling { temperature: Some(0.3), ..Default::default() }, Default::default()).unwrap();
    // Loaded: it is unloaded, then deleted.
    w.engine.load("small").await.unwrap();
    let gone = w.engine.delete("small").await.unwrap();
    assert_eq!((gone.id.as_str(), gone.size), ("small", 100));
    assert!(!models.join("small.gguf").exists());
    let ids: Vec<String> = w.engine.list().await.unwrap().models.into_iter().map(|m| m.id).collect();
    assert_eq!(ids, ["Big", "vision"]);
    let sources: Value = serde_json::from_slice(&std::fs::read(models.join(".sources.json")).unwrap()).unwrap();
    assert!(sources.get("small").is_none() && sources.get("Big").is_some(), "{sources}");
    assert!(kinds(&w.events).contains(&"model.deleted".to_string()));
    // A model of several files goes as a folder; one that is not there is said to be not there.
    w.engine.delete("vision").await.unwrap();
    assert!(!models.join("vision").exists());
    assert!(matches!(w.engine.delete("nothing-here").await, Err(Error::NotFound(_))));
    // What was not a model stays.
    assert!(models.join("notes.txt").exists());
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

/// Folders of the person's (DECISIONS K38): their models listed with the folder, a name already taken named with its
/// folder too, each named by its file in the runtime's presets (with its vision part), and never deleted by Demido.
#[tokio::test]
async fn models_in_the_persons_own_folders_are_found_named_by_their_files_and_never_deleted() {
    let w = world("folders", false);
    let other = w.home.join("other disk");
    std::fs::create_dir_all(other.join("eyes")).unwrap();
    std::fs::write(other.join("small.gguf"), vec![0u8; 120]).unwrap();
    std::fs::write(other.join("Shared.gguf"), vec![0u8; 200]).unwrap();
    std::fs::write(other.join("eyes/eyes.gguf"), vec![0u8; 300]).unwrap();
    std::fs::write(other.join("eyes/mmproj-eyes.gguf"), vec![0u8; 30]).unwrap();
    let missing = w.home.join("not attached");
    let list = std::env::join_paths([other.clone(), missing]).unwrap();
    w.settings.set("models.folders", json!(list.to_string_lossy())).unwrap();
    assert_eq!(w.engine.folders().len(), 2, "Demido's own, and the one that is there");

    let found: Vec<(String, Option<String>)> = w.engine.list().await.unwrap().models.into_iter().map(|m| (m.id, m.folder)).collect();
    let theirs = Some(other.display().to_string());
    assert_eq!(
        found,
        [
            ("Big".to_string(), None),
            ("eyes".to_string(), theirs.clone()),
            ("Shared".to_string(), theirs.clone()),
            ("small".to_string(), None),
            ("small (other disk)".to_string(), theirs.clone()),
            ("vision".to_string(), None),
        ]
    );
    // The runtime reads Demido's own folder: the others are named by their files.
    w.engine.load("small").await.unwrap();
    let presets = std::fs::read_to_string(w.home.join("engine/presets.ini")).unwrap();
    assert!(presets.contains(&format!("[Shared]\nmodel = {}\n", other.join("Shared.gguf").display())), "{presets}");
    assert!(presets.contains(&format!("[small (other disk)]\nmodel = {}\n", other.join("small.gguf").display())), "{presets}");
    assert!(presets.contains(&format!("[eyes]\nmodel = {}\nmmproj = {}\n", other.join("eyes").join("eyes.gguf").display(), other.join("eyes").join("mmproj-eyes.gguf").display())), "{presets}");
    assert!(!presets.contains("[small]\nmodel"), "Demido's own are the runtime's to find");
    // A model of the person's folder is theirs: never deleted here.
    assert!(matches!(w.engine.delete("Shared").await, Err(Error::Invalid(_))));
    assert!(other.join("Shared.gguf").exists());
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_can_have_a_context_of_its_own_and_the_runtime_starts_again_for_it() {
    let w = world("context", false);
    w.engine.load("small").await.unwrap();
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 1);
    let m = w.engine.set_context("small", Some(4096)).await.unwrap();
    assert_eq!((m.context, m.own_context), (4096, true));
    // Nothing was being answered: the runtime was stopped, to start again with it when a model is next used.
    assert!(!w.engine.list().await.unwrap().engine.running);
    w.engine.load("small").await.unwrap();
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 2);
    assert_eq!(std::fs::read_to_string(w.home.join("engine/presets.ini")).unwrap(), "version = 1\n\n[*]\nc = 8192\n\n[small]\nc = 4096\n");
    let others: Vec<(String, u64, bool)> = w.engine.list().await.unwrap().models.into_iter().map(|m| (m.id, m.context, m.own_context)).collect();
    assert_eq!(others, [("Big".to_string(), 8192, false), ("small".to_string(), 4096, true), ("vision".to_string(), 8192, false)]);
    // Too small, or beyond what the model can hold, is refused; `None` is the context for every model again.
    assert!(matches!(w.engine.set_context("small", Some(100)).await, Err(Error::Invalid(_))));
    assert!(matches!(w.engine.set_context("small", Some(10_000_000)).await, Err(Error::Invalid(_))));
    assert_eq!(w.engine.set_context("small", None).await.unwrap().context, 8192);
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn each_models_context_is_worked_out_from_what_it_takes_and_held_while_the_runtime_runs() {
    let w = world("auto-context", false);
    // Qwen3 4B's figures: 2.4 GB besides its context, 144 KiB a token, on a 12 GB card.
    w.stand.needs_mb.lock().unwrap().insert("small".into(), 2_400);
    *w.stand.kv_per_token.lock().unwrap() = 147_456;
    assert_eq!(w.engine.context_of("small"), 8192, "not measured yet");
    w.engine.load("small").await.unwrap();
    w.engine.list().await.unwrap();
    assert_eq!(w.engine.context_of("small"), 8192, "the running runtime was started with 8k: it keeps it");
    // Started again, it is given its own: half of what is left of 12,000 MiB after 922 kept free and its
    // 2,400, at 144 KiB a token, down to a step of 4096.
    w.engine.unload("small", "asked").await.unwrap();
    w.stopped_and_started().await;
    let worked = ((12_000 - 922 - 2_400) / 2) * 1024 * 1024 / 147_456 / 4096 * 4096;
    assert_eq!(worked, 28_672);
    assert_eq!(w.engine.context_of("small"), worked, "as the next start will give it");
    w.engine.load("small").await.unwrap();
    assert_eq!(std::fs::read_to_string(w.home.join("engine/presets.ini")).unwrap(), format!("version = 1\n\n[*]\nc = 8192\n\n[small]\nc = {worked}\n"));
    assert_eq!(w.engine.context_of("Big"), 8192, "another not measured keeps 8k");
    // Never past 32k, nor past what the model can hold; one size for all when the person chooses one.
    *w.stand.kv_per_token.lock().unwrap() = 1_024;
    w.engine.list().await.unwrap();
    w.stopped_and_started().await;
    assert_eq!(w.engine.context_of("small"), 32_768);
    w.settings.set("models.context", json!("16384")).unwrap();
    assert_eq!(w.engine.context_of("small"), 16_384);
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_is_loaded_and_unloaded_and_the_runtime_is_started_once() {
    let w = world("load", false);
    let loaded = w.engine.load("small").await.unwrap();
    assert_eq!((loaded.state.as_str(), loaded.context_length), ("loaded", Some(40960)));
    assert!(loaded.unloads_in_s.is_some_and(|s| s > 290), "five minutes of idleness lie ahead: {:?}", loaded.unloads_in_s);

    // The runtime was started the way K22 says: nothing loads by itself, no second web UI, this computer only,
    // the context pinned and a margin set.
    let args = w.stand.args.lock().unwrap().join(" ");
    for wanted in ["--no-models-autoload", "--no-webui", "--host 127.0.0.1", "--models-preset", "--models-memory-margin 922", "--models-max 0", "--api-key-file"] {
        assert!(args.contains(wanted), "{wanted} is missing from: {args}");
    }
    // The context is pinned in the presets, for every model: not on the command line, which would win over a
    // model's own.
    assert!(!args.contains(" -c "), "{args}");
    assert_eq!(std::fs::read_to_string(w.home.join("engine/presets.ini")).unwrap(), "version = 1\n\n[*]\nc = 8192\n");

    w.engine.load("Big").await.unwrap();
    w.engine.load("small").await.unwrap();
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 1, "one runtime serves every model");
    assert_eq!(w.stand.loads_asked.load(Ordering::Relaxed), 2, "a model that is loaded is not asked for again");
    until_logged(&w.events, "model.loaded").await;

    w.engine.unload("small", "asked").await.unwrap();
    until_logged(&w.events, "model.unloaded").await;
    let list = w.engine.list().await.unwrap();
    assert_eq!(list.models.iter().map(|m| m.state.as_str()).collect::<Vec<_>>(), ["loaded", "unloaded", "unloaded"]);
    assert!(list.engine.running);
    assert!(matches!(w.engine.unload("small", "asked").await, Err(Error::Invalid(_))), "it is not loaded any more");
    assert!(kinds(&w.events).starts_with(&["engine.started".to_string()]));

    w.engine.shutdown().await;
    assert!(!w.stand.is_alive(), "stopping the server stops the runtime");
    let after = w.engine.list().await.unwrap();
    assert!(!after.engine.running);
    // What was learned while it ran is still shown, though nothing is running to ask.
    assert_eq!(after.models[1].context_length, Some(40960));
    assert!(after.models[1].loads_in_ms.is_some(), "how long the last load took is kept");
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_nobody_uses_is_unloaded_and_an_empty_runtime_is_stopped() {
    let mut w = world("idle", false);
    // The waits leave wide gaps on both sides, so a slow, busy build machine does not change the outcome.
    Arc::get_mut(&mut w.engine).unwrap().idle_for_tests = Some(Duration::from_millis(600));
    w.engine.load("small").await.unwrap();
    w.engine.look_after().await;
    assert_eq!(w.engine.list().await.unwrap().models[1].state, "loaded", "it was used a moment ago");

    // Using it starts the wait again: 400 ms and then 100 ms is more than 600 in all, but neither is since the last use.
    tokio::time::sleep(Duration::from_millis(400)).await;
    w.engine.used("small").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    w.engine.look_after().await;
    assert_eq!(w.engine.list().await.unwrap().models[1].state, "loaded");

    tokio::time::sleep(Duration::from_millis(700)).await;
    w.engine.look_after().await;
    assert_eq!(w.engine.list().await.unwrap().models[1].state, "unloaded", "idle for longer than allowed");
    assert!(w.engine.list().await.unwrap().engine.running, "the runtime stays a while, in case another model is wanted");

    w.engine.look_after().await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    w.engine.look_after().await;
    assert!(!w.engine.list().await.unwrap().engine.running, "with nothing loaded for a while, the runtime is stopped");
    until_logged(&w.events, "engine.stopped").await;
    assert_eq!(w.events.after(0, 100).unwrap().iter().find(|e| e.kind == "engine.stopped").unwrap().data["unexpected"], false);
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn never_means_never() {
    let w = world("never", false);
    w.settings.set("models.idleUnload", json!("never")).unwrap();
    w.engine.load("small").await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    w.engine.look_after().await;
    let small = &w.engine.list().await.unwrap().models[1];
    assert_eq!((small.state.as_str(), small.unloads_in_s), ("loaded", None));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_runtime_that_dies_is_noticed_and_started_again_when_needed() {
    let w = world("dies", false);
    w.engine.load("small").await.unwrap();
    w.stand.die();
    w.engine.look_after().await;
    assert!(!w.engine.list().await.unwrap().engine.running);
    assert_eq!(w.events.after(0, 100).unwrap().iter().find(|e| e.kind == "engine.stopped").unwrap().data["unexpected"], true);

    assert_eq!(w.engine.load("small").await.unwrap().state, "loaded");
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 2);
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

/// What a load leaves free on the card beyond the margin is learned (DECISIONS K39): the runtime's measure overstated
/// what the model takes, and its next cache fills that room. Nothing is learned when the load took nothing.
#[tokio::test]
async fn what_a_load_leaves_free_is_learned_and_the_next_cache_fills_it() {
    let w = world("experts-spare", false);
    experts_model(&w);
    w.stand.measures_for_ms.store(300, Ordering::Relaxed);
    let m = w.engine.load("Moe").await.unwrap();
    assert_eq!(m.setup.cache_mib, Some(7_424));
    // The stand-in's card reads the same before and after: nothing was learned.
    let file = w.engine.identity(&w.engine.on_disk_named("Moe").unwrap());
    assert_eq!(w.engine.known.about("Moe", file).unwrap().experts_spare_mb, None);
    // Had the card had 3,000 free after it (of 11,000 before): 2,078 beyond the 922 kept free was overstated.
    w.engine.fit_spare_with("Moe", Some(11_000), Some(3_000));
    assert_eq!(w.engine.known.about("Moe", file).unwrap().experts_spare_mb, Some(2_078));
    assert!(kinds(&w.events).iter().any(|k| k == "model.experts.spare"));
    // Loaded again, its cache is fitted with that taken off the measure: 2,048 more, by steps of 256.
    w.engine.unload("Moe", "test").await.unwrap();
    let again = w.engine.load("Moe").await.unwrap();
    assert_eq!(again.setup.cache_mib, Some(7_424 + 2_048));
    // Too little to tell from the card's own coming and going, or nothing taken: nothing more learned.
    w.engine.fit_spare_with("Moe", Some(11_000), Some(1_100));
    w.engine.fit_spare_with("Moe", Some(3_000), Some(5_000));
    assert_eq!(w.engine.known.about("Moe", file).unwrap().experts_spare_mb, Some(2_078));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_of_experts_too_big_for_the_card_keeps_them_in_memory_and_their_cache_is_fitted_as_it_loads() {
    let w = world("experts", false);
    experts_model(&w);
    // As the real runtime, it is still measuring for a moment after it starts or reads its settings again.
    w.stand.measures_for_ms.store(300, Ordering::Relaxed);
    // Not measured yet, and its file small: Demido thinks it fits, as a model that is not made of experts would.
    let before = w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == "Moe").unwrap();
    assert_eq!((before.setup.chosen, before.setup.experts, before.setup.experts_in_memory), (Way::Auto, Some(128), false));
    let m = w.engine.load("Moe").await.unwrap();
    // Measured all on the card it would take 20 GB: its experts went to the computer's memory, and their cache was
    // fitted to what is free: 12,000, less 922 kept free, 3,008 for the rest and 512 for its process, by 256.
    assert_eq!((m.state.as_str(), m.setup.experts_in_memory, m.setup.cache_mib, m.setup.experts_mb), ("loaded", true, Some(7_424), Some(30_000)));
    assert!(m.setup.why.contains("would not fit"), "{}", m.setup.why);
    assert_eq!(m.needs_mb, Some(3_000 + 8 + 7_424));
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 1, "the runtime read its settings again; it was not started again");
    let moe = section(&w.home, "Moe");
    for line in
        ["c = 32768", "n-gpu-layers = all", "cpu-moe = true", "moe-cache-mib = 7424", "moe-cache-cpu-share = 0.9", "flash-attn = on", "cache-type-k = q8_0", "threads = 8", "threads-batch = 16"]
    {
        assert!(moe.lines().any(|l| l == line), "{line} is not in\n{moe}");
    }
    assert!(kinds(&w.events).iter().any(|k| k == "model.setup.fitted"));
    // The other models run as before, on the card.
    assert_eq!(section(&w.home, "small"), "");
    w.stopped_and_started().await;

    // Started again, it starts with what was learned: the experts' cache from what is free now (11,000 here), less
    // the rest at the context worked out for it (32k at 1 KiB a token: 3,032), then fitted again as it loads.
    w.engine.write_presets().unwrap();
    assert!(section(&w.home, "Moe").contains("moe-cache-mib = 6400"), "{}", section(&w.home, "Moe"));
    w.engine.load("Moe").await.unwrap();
    assert_eq!(w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == "Moe").unwrap().setup.cache_mib, Some(7_424), "fitted again as it loaded");
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

/// A dense model of 10 layers whose feed-forward weights take 1,000 MiB each (as F32 in its file's table), 20 GB all on
/// the card and 3,000 MiB with all of them in the computer's memory.
fn dense_model(w: &World) {
    let each: u64 = 1_000 * router::MIB / 4;
    let names: Vec<String> = (0..10).map(|i| format!("blk.{i}.ffn_up.weight")).collect();
    let tensors: Vec<(&str, &[u64], u32)> = names.iter().map(|n| (n.as_str(), std::slice::from_ref(&each), 0)).collect();
    super::gguf::write_tensors_for_test(&w.home.join("models/Dense.gguf"), &tensors);
    w.stand.needs_mb.lock().unwrap().insert("Dense".into(), 20_000);
    w.stand.ffn_shape.lock().unwrap().insert("Dense".into(), (3_000, 1_000, 10));
    *w.stand.kv_per_token.lock().unwrap() = 1_024;
}

#[tokio::test]
async fn a_dense_model_too_big_for_the_card_keeps_its_first_layers_feed_forward_weights_in_memory() {
    let w = world("dense", false);
    dense_model(&w);
    let before = w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == "Dense").unwrap();
    assert_eq!((before.setup.chosen, before.setup.experts, before.setup.layers, before.setup.ffn_layers), (Way::Auto, None, Some(10), None));
    let m = w.engine.load("Dense").await.unwrap();
    // Measured all on the card it would take 20 GB: with all its feed-forward weights in memory 3,008 at the measure's
    // context, so 12,000 less 922 kept free, 3,008 and 512 for its process leave 7,558: 7 layers' on the card, the first
    // 3 in memory.
    assert_eq!((m.state.as_str(), m.setup.ffn_layers, m.setup.experts_in_memory), ("loaded", Some(3), false));
    assert!(m.setup.why.contains("would not fit"), "{}", m.setup.why);
    let dense = section(&w.home, "Dense");
    for line in ["n-gpu-layers = all", "n-cpu-ffn = 3", "flash-attn = on", "cache-type-k = q8_0", "cache-type-v = q8_0", "threads = 8"] {
        assert!(dense.lines().any(|l| l == line), "{line} is not in\n{dense}");
    }
    let file = w.engine.identity(&w.engine.on_disk_named("Dense").unwrap());
    let facts = w.engine.known.about("Dense", file).unwrap();
    assert_eq!((facts.ffn_fixed_mb, facts.ffn_kv_per_token), (Some(3_000), Some(1_024.0)), "learned with all of them in memory, whatever K was");
    assert!(kinds(&w.events).iter().any(|k| k == "model.setup.fitted"));
    w.stopped_and_started().await;
    // Started again it starts from what was learned: what is free now (11,000 here), less the rest at its context worked
    // out (32k at 1 KiB a token: 3,032), leaves 6 layers' on the card; fitted again as it loads, to what the runtime sees.
    w.engine.write_presets().unwrap();
    assert!(section(&w.home, "Dense").contains("n-cpu-ffn = 4"), "{}", section(&w.home, "Dense"));
    assert_eq!(w.engine.load("Dense").await.unwrap().setup.ffn_layers, Some(3), "fitted again as it loaded");
    w.stopped_and_started().await;
    // All on the card, chosen: no such settings; a model of experts cannot be run this way, nor this one with experts.
    w.engine.set_setup("Dense", Way::Card, None).await.unwrap();
    w.engine.write_presets().unwrap();
    assert!(!section(&w.home, "Dense").contains("n-cpu-ffn"));
    experts_model(&w);
    assert!(matches!(w.engine.set_setup("Moe", Way::Ffn, None).await, Err(Error::Invalid(_))));
    assert!(matches!(w.engine.set_setup("Dense", Way::Experts, None).await, Err(Error::Invalid(_))));
    w.engine.set_setup("Dense", Way::Ffn, None).await.unwrap();
    assert!(w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == "Dense").unwrap().setup.why.contains("You chose"));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn how_a_model_of_experts_runs_is_the_persons_to_choose() {
    let w = world("experts-chosen", false);
    experts_model(&w);
    w.engine.load("Moe").await.unwrap();
    // All on the card: unloaded for it, and refused as it loads, since it cannot fit; the refusal says what would.
    let m = w.engine.set_setup("Moe", Way::Card, None).await.unwrap();
    assert_eq!((m.state.as_str(), m.setup.chosen, m.setup.experts_in_memory), ("unloaded", Way::Card, false));
    let err = w.engine.load("Moe").await.unwrap_err().to_string();
    assert!(err.contains("cannot fit") && err.contains("made of experts"), "{err}");
    assert!(!section(&w.home, "Moe").contains("cpu-moe"));
    // Its experts in memory, with the person's own cache.
    let m = w.engine.set_setup("Moe", Way::Experts, Some(2_048)).await.unwrap();
    assert_eq!((m.setup.experts_in_memory, m.setup.cache_mib, m.setup.own_cache), (true, Some(2_048), true));
    let m = w.engine.load("Moe").await.unwrap();
    assert_eq!(m.setup.cache_mib, Some(2_048));
    assert!(section(&w.home, "Moe").contains("moe-cache-mib = 2048"));
    // A model not made of experts runs one way; a cache beyond the card is refused.
    assert!(matches!(w.engine.set_setup("small", Way::Experts, None).await, Err(Error::Invalid(_))));
    assert!(matches!(w.engine.set_setup("Moe", Way::Experts, Some(50_000)).await, Err(Error::Invalid(_))));
    assert_eq!(w.engine.list().await.unwrap().models.into_iter().find(|m| m.id == "small").unwrap().setup.experts, None);
    // Back to Demido's choice: what the person set is gone from its settings.
    w.engine.set_setup("Moe", Way::Auto, None).await.unwrap();
    assert!(!std::fs::read_to_string(w.home.join("engine/model-settings.json")).is_ok_and(|t| t.contains("setup")));
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_runtime_that_reads_its_settings_only_when_it_starts_is_started_again_for_a_model_of_experts() {
    let w = world("experts-older", false);
    experts_model(&w);
    w.stand.rereads_presets.store(false, Ordering::Relaxed);
    let m = w.engine.load("Moe").await.unwrap();
    assert_eq!((m.state.as_str(), m.setup.experts_in_memory), ("loaded", true));
    assert!(w.stand.launches.load(Ordering::Relaxed) >= 2, "started again to read them");
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_model_that_cannot_fit_is_refused_before_the_runtime_is_asked() {
    let w = world("fit", false);
    w.stand.needs_mb.lock().unwrap().insert("Big".into(), 11_500); // the card has 12,000 and 922 are kept free
    w.stand.needs_mb.lock().unwrap().insert("small".into(), 1_400);
    let err = w.engine.load("Big").await.unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err}");
    assert!(err.to_string().contains("needs 11500 MiB") && err.to_string().contains("cannot fit"), "{err}");
    assert_eq!(w.stand.loads_asked.load(Ordering::Relaxed), 0);
    // One that fits is loaded, and says what it needs.
    assert_eq!(w.engine.load("small").await.unwrap().needs_mb, Some(1_400));
    w.engine.shutdown().await;

    // What each model needs was written down: it is known without the runtime, and after a restart of Demido.
    let needs = |list: ModelList| list.models.iter().map(|m| (m.id.clone(), m.needs_mb)).collect::<Vec<_>>();
    assert_eq!(needs(w.engine.list().await.unwrap()), [("Big".to_string(), Some(11_500)), ("small".to_string(), Some(1_400)), ("vision".to_string(), None)]);
    let again = world_at(&w.home);
    assert_eq!(needs(again.engine.list().await.unwrap())[1], ("small".to_string(), Some(1_400)));
    assert_eq!(again.stand.launches.load(Ordering::Relaxed), 0, "nothing was started to know it");
    // It was measured at a context of 8192. At another context it is not known.
    again.settings.set("models.context", json!("4096")).unwrap();
    assert_eq!(needs(again.engine.list().await.unwrap())[1].1, None);
    again.settings.reset("models.context").unwrap();
    // Another file under the same name: what was known was about the old one.
    std::fs::write(w.home.join("models/small.gguf"), vec![0u8; 777]).unwrap();
    let replaced = again.engine.list().await.unwrap();
    assert_eq!((replaced.models[1].needs_mb, replaced.models[1].loads_in_ms, replaced.models[1].size), (None, None, 777));
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn without_a_runtime_or_without_the_model_it_says_what_is_missing() {
    let w = world("bare", true);
    let err = w.engine.load("small").await.unwrap_err();
    assert!(err.to_string().contains("No model runtime is installed"), "{err}");
    assert!(matches!(w.engine.load("no-such-model").await, Err(Error::NotFound(_))));
    assert!(matches!(w.engine.unload("small", "asked").await, Err(Error::Invalid(_))));
    assert_eq!(w.stand.launches.load(Ordering::Relaxed), 0);
    assert_eq!(w.engine.list().await.unwrap().engine.runtime, None);
    std::fs::remove_dir_all(&w.home).ok();
}

#[test]
fn the_routers_news_becomes_demidos() {
    let events = EventLog::new(Arc::new(Db::memory().unwrap()));
    let mut ear = events.listen();
    let none = std::sync::Mutex::default();
    news_from(&events, &none, &json!({ "model": "m", "event": "status_change", "data": { "status": "loading", "progress": { "current": "text_model", "value": 0.5 } } }));
    news_from(&events, &none, &json!({ "model": "m", "event": "status_change", "data": { "status": "loaded", "info": {} } }));
    news_from(&events, &none, &json!({ "model": "m", "event": "status_change", "data": { "status": "unloaded", "exit_code": 0 } }));
    news_from(&events, &none, &json!({ "model": "m", "event": "status_change", "data": { "status": "unloaded", "exit_code": 137 } }));
    news_from(&events, &none, &json!({ "event": "status_change" }));
    let told = ear.try_recv().unwrap();
    assert_eq!((told.kind.as_str(), told.seq, told.data["progress"].as_f64()), ("model.loading", 0, Some(0.5)), "progress is told, not kept");
    let kept = events.after(0, 10).unwrap();
    assert_eq!(kept.iter().map(|e| (e.kind.as_str(), e.data["crashed"].as_bool())).collect::<Vec<_>>(), [("model.loaded", None), ("model.unloaded", Some(false)), ("model.unloaded", Some(true))]);
    // One that was still loading is killed when it is asked to unload: that is no crash, once.
    let asked = std::sync::Mutex::new(HashSet::from(["m".to_string()]));
    for _ in 0..2 {
        news_from(&events, &asked, &json!({ "model": "m", "event": "status_change", "data": { "status": "unloaded", "exit_code": 1 } }));
    }
    assert_eq!(events.after(3, 10).unwrap().iter().map(|e| e.data["crashed"].as_bool()).collect::<Vec<_>>(), [Some(false), Some(true)]);
}

/// Folders of models are often called the same ("models"), and hold the same model: each has a name of its own, so that what
/// is asked of one is done to that one.
#[tokio::test]
async fn one_model_in_several_folders_of_the_same_name_has_a_name_in_each() {
    let w = world("same-names", false);
    let folders: Vec<PathBuf> = ["one", "two", "three"].iter().map(|d| w.home.join(d).join("models")).collect();
    for (i, dir) in folders.iter().enumerate() {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("small.gguf"), vec![0u8; 200 + i]).unwrap();
    }
    w.settings.set("models.folders", json!(std::env::join_paths(&folders).unwrap().to_string_lossy())).unwrap();
    let mine: Vec<LocalModel> = w.engine.list().await.unwrap().models.into_iter().filter(|m| m.id.starts_with("small")).collect();
    let mut names: Vec<&str> = mine.iter().map(|m| m.id.as_str()).collect();
    names.sort();
    assert_eq!(names, ["small", "small (models)", "small (models, 2)", "small (models, 3)"]);
    for m in &mine {
        assert_eq!(w.engine.downloaded_one(&m.id).unwrap().folder, m.folder.as_ref().map_or(w.home.join("models"), PathBuf::from), "{}", m.id);
    }
    std::fs::remove_dir_all(&w.home).ok();
}

/// A model whose name another folder has too is still known by its file: the part lent to it can be taken away again.
#[tokio::test]
async fn a_vision_part_lent_to_a_model_named_with_its_folder_can_be_taken_away_again() {
    let w = world("lend-twin", false);
    let folder = w.home.join("more");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("small.gguf"), vec![0u8; 200]).unwrap();
    std::fs::write(folder.join(".sources.json"), r#"{"small": {"repo": "test/small-GGUF", "files": [{"path": "small.gguf", "size": 200}]}}"#).unwrap();
    w.settings.set("models.folders", json!(folder.display().to_string())).unwrap();
    let part = w.home.join("downloaded/mmproj-test-f16.gguf");
    std::fs::create_dir_all(part.parent().unwrap()).unwrap();
    std::fs::write(&part, vec![1u8; 40]).unwrap();
    let given = w.engine.add_vision_part("small (more)", &part, json!({ "repo": "test/base-GGUF" })).await.unwrap();
    assert_eq!((given.id.as_str(), given.file.as_str(), given.deletable), ("small (more)", "small", true));
    let back = w.engine.take_vision_part("small (more)").await.unwrap();
    assert_eq!((back.file.as_str(), back.size, back.vision_part), ("small.gguf", 200, None));
    assert!(folder.join("small.gguf").is_file() && w.home.join("models/small.gguf").is_file());
    std::fs::remove_dir_all(&w.home).ok();
}

/// A folder of the person's may be another program's too (K38): a model only found there stays the file it is.
#[tokio::test]
async fn a_model_found_in_a_folder_of_the_persons_is_not_made_a_folder() {
    let w = world("lend-theirs", false);
    let folder = w.home.join("theirs");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("other.gguf"), vec![0u8; 200]).unwrap();
    w.settings.set("models.folders", json!(folder.display().to_string())).unwrap();
    let part = w.home.join("mmproj-test-f16.gguf");
    std::fs::write(&part, vec![1u8; 40]).unwrap();
    let said = w.engine.add_vision_part("other", &part, json!({ "repo": "test/base-GGUF" })).await.unwrap_err().to_string();
    assert!(said.contains("Move it"), "{said}");
    // And known before a part is downloaded for it.
    assert!(w.engine.may_have_a_part("other").is_err() && w.engine.may_have_a_part("small").is_ok());
    assert_eq!(std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>(), ["other.gguf"]);
    std::fs::remove_dir_all(&w.home).ok();
}

/// A vision part lent to a model made without it (L37): the model of one file becomes a folder of its name holding it
/// and the part, keeps its name and what was tried of its words, is said to see, and is that file again when the part is
/// taken away. A part the model came with is never taken.
#[tokio::test]
async fn a_lent_vision_part_makes_a_model_a_folder_that_sees_and_can_be_taken_away_again() {
    let w = world("lend", false);
    let models = w.home.join("models");
    std::fs::write(models.join(".sources.json"), r#"{"small": {"repo": "test/small-GGUF", "base_model": "test/small"}}"#).unwrap();
    assert_eq!((w.engine.sees("small"), w.engine.sees("vision"), w.engine.sees("nothing")), (Some(false), Some(true), None), "by its files, before any load");
    w.engine.keep_copies("small", 7, 10).unwrap();
    w.engine.load("small").await.unwrap();
    let part = w.home.join("downloaded/mmproj-test-f16.gguf");
    std::fs::create_dir_all(part.parent().unwrap()).unwrap();
    std::fs::write(&part, vec![1u8; 40]).unwrap();
    let given = w.engine.add_vision_part("small", &part, json!({ "repo": "test/base-GGUF", "file": "mmproj-test-f16.gguf" })).await.unwrap();
    assert_eq!((given.id.as_str(), given.file.as_str(), given.size, given.vision_part.as_deref()), ("small", "small", 140, Some("mmproj-test-f16.gguf")));
    assert!(models.join("small/small.gguf").is_file() && models.join("small/mmproj-test-f16.gguf").is_file() && !models.join("small.gguf").exists());
    assert_eq!(w.engine.sees("small"), Some(true));
    assert_eq!(w.engine.copies("small"), Some((7, 10)), "what was tried of its words is carried over");
    let origins = w.engine.origins("small").unwrap();
    assert_eq!((origins.in_card.as_deref(), origins.vision_part.as_ref().map(|v| v["repo"].clone())), (Some("test/small"), Some(json!("test/base-GGUF"))));
    assert!(w.engine.add_vision_part("small", &part, json!({})).await.is_err(), "it has one already");
    assert!(kinds(&w.events).contains(&"model.vision_part.added".to_string()));
    // Taken away: the file it was, its note as before.
    let back = w.engine.take_vision_part("small").await.unwrap();
    assert_eq!((back.file.as_str(), back.size, back.vision_part), ("small.gguf", 100, None));
    assert!(models.join("small.gguf").is_file() && !models.join("small").exists());
    assert_eq!((w.engine.sees("small"), w.engine.copies("small")), (Some(false), Some((7, 10))));
    let sources: Value = serde_json::from_slice(&std::fs::read(models.join(".sources.json")).unwrap()).unwrap();
    assert_eq!(sources["small"], json!({ "repo": "test/small-GGUF", "base_model": "test/small" }));
    // A model that came with its vision part keeps it.
    assert!(w.engine.take_vision_part("vision").await.is_err());
    assert!(models.join("vision/mmproj-f16.gguf").exists());
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_session_begins_with_a_model_that_fits_or_the_one_last_talked_to() {
    let w = world("first", false);
    let mut models = w.engine.list().await.unwrap().models;
    let first = |models: &[LocalModel], last: &[&str]| w.engine.first_of(models, &last.iter().map(|l| l.to_string()).collect::<Vec<_>>()).map(|m| m.id.clone());
    assert_eq!(first(&models, &[]).as_deref(), Some("Big"), "all fit: the largest");
    // The card has 12,000 MiB: a model that needs more is not begun with, however much larger it is.
    models.iter_mut().find(|m| m.id == "Big").unwrap().needs_mb = Some(20_000);
    assert_eq!(first(&models, &[]).as_deref(), Some("vision"));
    assert_eq!(first(&models, &["gone", "Big", "small"]).as_deref(), Some("Big"), "the person talked to it last, so it is what they want");
    models.iter_mut().find(|m| m.id == "small").unwrap().state = "loaded".into();
    assert_eq!(first(&models, &["Big"]).as_deref(), Some("small"), "it answers at once");
    for m in &mut models {
        (m.state, m.needs_mb) = ("unloaded".into(), Some(20_000));
    }
    assert_eq!(first(&models, &[]).as_deref(), Some("small"), "none fits: the smallest");
    assert_eq!(first(&[], &["Big"]), None);
}
