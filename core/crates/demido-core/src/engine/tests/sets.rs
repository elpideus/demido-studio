//! Several saved sets of settings for one model, and which one a session uses.

use super::*;
use crate::engine::sampling::Sampling;

fn at(temperature: f64) -> Sampling {
    Sampling { temperature: Some(temperature), ..Sampling::default() }
}

#[tokio::test]
async fn a_model_has_several_sets_and_a_session_uses_the_one_chosen_for_it() {
    let w = world("sets", true);
    let e = &w.engine;
    let session = crate::sessions::Sessions::new(w.db.clone()).create(None, "small").unwrap().id;
    e.set_model_settings("small", at(0.7), at(0.7)).unwrap();
    let exact = e.add_set("small", " Exact ", Some((at(0.1), at(0.2))), None).unwrap();
    let free = e.add_set("small", "Free", None, Some(&exact.id)).unwrap();
    assert_eq!((exact.name.as_str(), free.plain), ("Exact", at(0.2)), "made like another");
    assert_eq!(e.add_set("small", "As usual", None, None).unwrap().plain, at(0.7), "or like the usual settings");
    e.change_set("small", &free.id, at(1.2), at(1.1)).unwrap();
    assert!(e.add_set("small", "EXACT", None, None).unwrap_err().to_string().contains("already"));
    assert!(e.add_set("small", "  ", None, None).is_err() && e.change_set("small", &free.id, at(9.0), at(1.0)).is_err());

    // Nothing chosen: the usual. The model's choice, then the session's own over it.
    let now = || e.sampling_in(&session, "small", false).temperature;
    assert_eq!(now(), Some(0.7));
    e.use_set("small", Some(&exact.id)).unwrap();
    assert_eq!((now(), e.sampling_for("small", true).temperature), (Some(0.2), Some(0.1)));
    let said = e.session_set(&session, "small").unwrap();
    assert_eq!((said.chosen, said.in_use, said.sets.len()), (None, Some(exact.id.clone()), 3));
    let said = e.set_session_set(&session, "small", Some(&free.id)).unwrap();
    assert_eq!((said.chosen.as_deref(), said.of_model.as_deref()), (Some(free.id.as_str()), Some(exact.id.as_str())));
    assert_eq!((now(), e.sampling_for("small", false).temperature), (Some(1.1), Some(0.2)));
    assert_eq!(e.set_session_set(&session, "small", Some(crate::engine::sets::USUAL)).unwrap().chosen.as_deref(), Some("usual"));
    assert_eq!(now(), Some(0.7));
    // Another model in the session: what was chosen for the first says nothing of it.
    assert_eq!(e.sampling_in(&session, "Big", false).temperature, None);

    // Deleted, whatever used it goes on without it.
    e.set_session_set(&session, "small", Some(&free.id)).unwrap();
    e.delete_set("small", &free.id).unwrap();
    assert_eq!(now(), Some(0.2));
    e.rename_set("small", &exact.id, "Precise").unwrap();
    assert_eq!(e.model_sets("small").unwrap().sets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), ["As usual", "Precise"]);
    assert_eq!(e.settings_of_set("small", &exact.id).unwrap().plain.from, "yours");
    assert!(e.settings_of_set("Big", &exact.id).is_err(), "a set is one model's");
    e.set_session_set(&session, "small", None).unwrap();
    assert_eq!(e.session_set(&session, "small").unwrap().chosen, None);
    std::fs::remove_dir_all(&w.home).ok();
}

#[tokio::test]
async fn with_a_model_its_sets_go_and_new_sessions_begin_with_it_no_more() {
    let w = world("sets-gone", true);
    w.engine.add_set("small", "Exact", None, None).unwrap();
    w.settings.set("sessions.model", json!("small")).unwrap();
    w.engine.delete("Big").await.unwrap();
    assert_eq!(w.settings.value::<String>("sessions.model").unwrap(), "small");
    w.engine.delete("small").await.unwrap();
    assert_eq!(w.settings.value::<String>("sessions.model").unwrap(), "");
    std::fs::write(w.home.join("models/small.gguf"), b"another").unwrap();
    assert!(w.engine.model_sets("small").unwrap().sets.is_empty());
    std::fs::remove_dir_all(&w.home).ok();
}
