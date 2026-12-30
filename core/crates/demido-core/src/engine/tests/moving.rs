//! Models moved to another folder.

use super::*;

async fn moved(w: &World, models: &[&str], to: &Path) -> crate::engine::moving::Moving {
    let models: Vec<String> = models.iter().map(|m| m.to_string()).collect();
    w.engine.start_move(&models, &to.display().to_string()).await.unwrap();
    w.engine.wait_for_move(Duration::from_secs(20)).await.unwrap()
}

fn note(folder: &Path) -> String {
    std::fs::read_to_string(folder.join(".sources.json")).unwrap_or_default()
}

async fn why_not(w: &World, models: &[&str], to: &str) -> String {
    let models: Vec<String> = models.iter().map(|m| m.to_string()).collect();
    let plan = w.engine.move_plan(&models, to).await.unwrap();
    let said = plan.problem.clone().unwrap_or_default();
    assert_eq!(w.engine.start_move(&models, to).await.is_err(), plan.problem.is_some(), "the plan and the move say the same: {plan:?}");
    said
}

#[tokio::test]
async fn models_are_moved_whole_with_what_is_known_of_them_and_what_runs_is_unloaded_first() {
    let w = world("move", false);
    let models = w.home.join("models");
    std::fs::write(models.join(".sources.json"), r#"{"small": {"repo": "test/small-GGUF", "downloaded_at": 5, "files": [{"path": "small.gguf", "size": 100}]}, "Big": {"repo": "test/big-GGUF"}}"#)
        .unwrap();
    let tried = known::Tried { ask: "which".into(), ..Default::default() };
    w.engine.keep_tried("small", tried.clone()).unwrap();
    w.engine.load("small").await.unwrap();
    let disk = w.home.join("other disk");
    std::fs::create_dir(&disk).unwrap();

    let plan = w.engine.move_plan(&["small".into(), "vision".into()], &disk.display().to_string()).await.unwrap();
    assert_eq!((plan.size, plan.new_folder, plan.same_disk, plan.problem.clone()), (650, true, true, None));
    assert_eq!(plan.unloads, ["small"]);
    let done = moved(&w, &["small", "vision"], &disk).await;
    assert_eq!((done.state.as_str(), done.moved.clone(), done.unloaded.clone(), done.problem.clone()), ("done", vec!["small".to_string(), "vision".to_string()], vec!["small".to_string()], None));
    assert!(disk.join("small.gguf").exists() && disk.join("vision/mmproj-f16.gguf").exists() && !models.join("small.gguf").exists() && !models.join("vision").exists());

    // The folder is one of the person's now; the names stay, and so does what is known.
    let list = w.engine.list().await.unwrap().models;
    let small = list.iter().find(|m| m.id == "small").unwrap();
    assert_eq!((small.folder.as_deref(), small.tried.as_ref()), (Some(disk.display().to_string().as_str()), Some(&tried)));
    assert_eq!(w.engine.repos().get("small").map(String::as_str), Some("test/small-GGUF"));
    let left: Value = serde_json::from_slice(&std::fs::read(models.join(".sources.json")).unwrap()).unwrap();
    assert!(left.get("small").is_none() && left.get("Big").is_some());
    // It loads from where it is.
    w.engine.load("small").await.unwrap();
    // And back into Demido's own.
    let done = moved(&w, &["small"], Path::new("")).await;
    assert_eq!(done.state, "done", "{:?}", done.problem);
    assert!(models.join("small.gguf").exists() && !note(&disk).contains("small") && !note(&models).contains("moved_at") && !disk.join(".incoming").exists());
    assert!(kinds(&w.events).iter().filter(|k| *k == "model.moved").count() == 3);
    // What Demido put into a folder of the person's it may delete there; what it only found there stays theirs.
    std::fs::copy(models.join("small.gguf"), disk.join("theirs.gguf")).unwrap();
    moved(&w, &["small"], &disk).await;
    let may = |list: &[LocalModel], id: &str| list.iter().find(|m| m.id == id).unwrap().deletable;
    let list = w.engine.list().await.unwrap().models;
    assert_eq!((may(&list, "small"), may(&list, "vision"), may(&list, "Big"), may(&list, "theirs")), (true, true, true, false));
    assert!(w.engine.delete("theirs").await.unwrap_err().to_string().contains("did not put it there"));
    w.engine.delete("small").await.unwrap();
    assert!(!disk.join("small.gguf").exists() && disk.join("vision").exists() && !note(&disk).contains("small"));
    w.engine.delete("vision").await.unwrap();
    assert!(!disk.join("vision").exists() && !disk.join(".sources.json").exists() && disk.join("theirs.gguf").exists());
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn what_cannot_be_moved_is_said_before_anything_is_touched() {
    let w = world("move-not", false);
    let models = w.home.join("models");
    let disk = w.home.join("other");
    std::fs::create_dir_all(disk.join("inner")).unwrap();
    let to = disk.display().to_string();
    assert!(why_not(&w, &["small"], "").await.contains("in that folder already"));
    assert!(why_not(&w, &["small"], "not/whole").await.contains("not a whole path"));
    assert!(why_not(&w, &["small"], &w.home.join("none").display().to_string()).await.contains("There is no folder"));
    assert!(why_not(&w, &["small"], &models.join("vision").display().to_string()).await.contains("is inside a folder of models"));
    assert!(why_not(&w, &["small"], &w.home.display().to_string()).await.contains("holds a folder of models"));
    #[cfg(unix)]
    assert!(why_not(&w, &["small"], "/usr").await.contains("belongs to the system"));
    // One of its name is there: neither is overwritten.
    std::fs::write(disk.join("small.gguf"), b"another").unwrap();
    assert!(why_not(&w, &["small"], &to).await.contains("There is a small.gguf in that folder already"));
    assert_eq!(std::fs::read(disk.join("small.gguf")).unwrap(), b"another");
    // The same name in a folder of the person's: a move would give one the other's name.
    w.settings.set("models.folders", json!(to)).unwrap();
    let third = w.home.join("third");
    std::fs::create_dir(&third).unwrap();
    assert!(why_not(&w, &["small"], &third.display().to_string()).await.contains("Another model has the same name"));
    assert!(matches!(w.engine.start_move(&["nothing".into()], &to).await, Err(Error::NotFound(_))));
    // Being moved, it is not loaded or deleted.
    w.engine.hold("Big", Some("is being moved to another folder"));
    assert!(w.engine.load("Big").await.unwrap_err().to_string().contains("is being moved"));
    assert!(w.engine.delete("Big").await.unwrap_err().to_string().contains("is being moved"));
    w.engine.hold("Big", None);
    w.engine.load("Big").await.unwrap();
    w.engine.shutdown().await;
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn a_move_demido_ended_in_the_middle_of_is_put_right_when_it_starts() {
    let w = world("move-after", true);
    let models = w.home.join("models");
    let disk = w.home.join("disk");
    std::fs::create_dir_all(disk.join(".incoming")).unwrap();
    std::fs::create_dir_all(models.join(".incoming")).unwrap();
    w.settings.set("models.folders", json!(disk.display().to_string())).unwrap();
    // Half a copy; an original on its way out whose copy is there; one whose copy got no name yet.
    std::fs::write(disk.join(".incoming/half.gguf.moving"), b"ha").unwrap();
    std::fs::write(models.join(".incoming/there.gguf.moved"), b"there").unwrap();
    std::fs::write(disk.join("there.gguf"), b"there").unwrap();
    std::fs::write(models.join(".incoming/back.gguf.moved"), b"back").unwrap();
    // Another model of the same name is no copy of it; and where it was there is another one now.
    std::fs::write(models.join(".incoming/twin.gguf.moved"), b"the first").unwrap();
    std::fs::write(disk.join("twin.gguf"), b"another").unwrap();
    std::fs::write(models.join(".incoming/taken.gguf.moved"), b"the first").unwrap();
    std::fs::write(models.join("taken.gguf"), b"another").unwrap();
    // A download that is under way is none of this.
    std::fs::create_dir(models.join(".incoming/other")).unwrap();
    w.engine.finish_moves().await;
    let read = |path: std::path::PathBuf| String::from_utf8(std::fs::read(path).unwrap()).unwrap();
    assert_eq!((read(models.join("twin.gguf")), read(disk.join("twin.gguf"))), ("the first".to_string(), "another".to_string()));
    assert_eq!((read(models.join(".incoming/taken.gguf.moved")), read(models.join("taken.gguf"))), ("the first".to_string(), "another".to_string()));
    assert!(!disk.join(".incoming").exists() && !models.join(".incoming/there.gguf.moved").exists());
    assert_eq!(std::fs::read(models.join("back.gguf")).unwrap(), b"back");
    assert!(models.join(".incoming/other").exists() && !models.join("there.gguf").exists());
    std::fs::remove_dir_all(&w.home).ok();
}
