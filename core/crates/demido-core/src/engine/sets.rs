//! Several saved sets of settings for one model (DECISIONS K44): "Exact" for code, "Free" for stories.
//!
//! A set is a whole of its own: the values the person gave it, for thinking and not, and where it says nothing, what the
//! model's maker recommends, as with the model's usual settings (K26). A model uses one of its sets or its usual
//! settings; a session may use another. A session that chose nothing follows its model; one whose set is deleted, too.
//! Words for a model (a system prompt) are not in a set: those are a character's (E).

use std::sync::Arc;

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;

use super::Engine;
use super::sampling::{ModelSettings, Sampling};
use crate::db::Db;
use crate::{Error, Result, now_ms};

const LONGEST_NAME: usize = 60;
const MOST: usize = 50;
/// What a session says when it uses its model's usual settings, whatever set the model uses.
pub const USUAL: &str = "usual";

/// A saved set of a model's settings.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct ModelSet {
    pub id: String,
    pub model: String,
    pub name: String,
    pub thinking: Sampling,
    pub plain: Sampling,
    pub created_at: i64,
    pub changed_at: i64,
}

/// A model's sets, and which one it uses.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct ModelSets {
    pub model: String,
    /// The set it uses, where a session chose nothing. `null`: its usual settings.
    pub chosen: Option<String>,
    pub sets: Vec<ModelSet>,
}

/// Which of its model's sets a session uses.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct SessionSet {
    pub model: String,
    /// What the session chose: a set's id, `usual`, or `null`, which follows the model.
    pub chosen: Option<String>,
    /// The set its answers are written with now. `null`: the model's usual settings.
    pub in_use: Option<String>,
    /// The set the model uses.
    pub of_model: Option<String>,
    pub sets: Vec<ModelSet>,
}

fn set_from(r: &Row) -> rusqlite::Result<ModelSet> {
    let sampling = |text: String| serde_json::from_str(&text).unwrap_or_default();
    Ok(ModelSet { id: r.get(0)?, model: r.get(1)?, name: r.get(2)?, thinking: sampling(r.get(3)?), plain: sampling(r.get(4)?), created_at: r.get(5)?, changed_at: r.get(6)? })
}

const COLUMNS: &str = "id, model, name, thinking, plain, created_at, changed_at";

fn named(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.chars().count() {
        0 => Err(Error::Invalid("Give the set a name.".into())),
        n if n > LONGEST_NAME => Err(Error::Invalid(format!("A set's name has {LONGEST_NAME} characters at most."))),
        _ => Ok(name),
    }
}

impl Engine {
    /// Where the sets are kept.
    pub fn with_db(mut self, db: Arc<Db>) -> Self {
        self.db = Some(db);
        self
    }

    fn sets_db(&self) -> Result<&Db> {
        self.db.as_deref().ok_or_else(|| Error::Other("There is no database here.".into()))
    }

    fn set_of(&self, model: &str, id: &str) -> Result<ModelSet> {
        let found = self.sets_db()?.with(|c| c.query_row(&format!("SELECT {COLUMNS} FROM model_sets WHERE id = ?1 AND model = ?2"), params![id, model], set_from).optional())?;
        found.ok_or_else(|| Error::NotFound(format!("{model} has no such set of settings.")))
    }

    fn sets_of(&self, model: &str) -> Result<ModelSets> {
        let (sets, chosen) = self.sets_db()?.with(|c| {
            let sets = c.prepare(&format!("SELECT {COLUMNS} FROM model_sets WHERE model = ?1 ORDER BY name"))?.query_map([model], set_from)?.collect::<rusqlite::Result<Vec<_>>>()?;
            let chosen = c.query_row("SELECT id FROM model_sets WHERE model = ?1 AND is_chosen = 1", [model], |r| r.get(0)).optional()?;
            Ok((sets, chosen))
        })?;
        Ok(ModelSets { model: model.into(), chosen, sets })
    }

    /// A model's saved sets.
    pub fn model_sets(&self, model: &str) -> Result<ModelSets> {
        self.on_disk_named(model)?;
        self.sets_of(model)
    }

    fn sets_changed(&self, model: &str) -> Result<ModelSets> {
        self.events.tell("model.sets", Some(model), json!({}));
        self.sets_of(model)
    }

    /// Saves a new set, with these values, or else as `like` (another set, or the model's usual settings) has them.
    pub fn add_set(&self, model: &str, name: &str, values: Option<(Sampling, Sampling)>, like: Option<&str>) -> Result<ModelSet> {
        self.on_disk_named(model)?;
        let name = named(name)?;
        let there = self.sets_of(model)?.sets;
        if there.len() >= MOST {
            return Err(Error::Invalid(format!("{model} has {MOST} sets, the most it can have. Delete one first.")));
        }
        self.free_name(&there, &name, None)?;
        let (thinking, plain) = match (values, like) {
            (Some(values), _) => values,
            (None, Some(id)) => self.set_of(model, id).map(|s| (s.thinking, s.plain))?,
            (None, None) => {
                let usual = self.yours.of(model);
                (usual.thinking, usual.plain)
            }
        };
        thinking.checked()?;
        plain.checked()?;
        let set = ModelSet { id: uuid::Uuid::now_v7().to_string(), model: model.into(), name, thinking, plain, created_at: now_ms(), changed_at: now_ms() };
        let (t, p) = (serde_json::to_string(&thinking)?, serde_json::to_string(&plain)?);
        self.sets_db()?.with(|c| {
            c.execute(
                "INSERT INTO model_sets (id, model, name, thinking, plain, created_at, changed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![set.id, set.model, set.name, t, p, set.created_at, set.changed_at],
            )
        })?;
        self.events.append("model.set.added", Some(model), json!({ "name": set.name }))?;
        self.sets_changed(model)?;
        Ok(set)
    }

    fn free_name(&self, sets: &[ModelSet], name: &str, but: Option<&str>) -> Result<()> {
        if sets.iter().any(|s| Some(s.id.as_str()) != but && s.name.to_lowercase() == name.to_lowercase()) {
            return Err(Error::Invalid(format!("There is a set called \"{name}\" already.")));
        }
        Ok(())
    }

    /// Gives a set another name.
    pub fn rename_set(&self, model: &str, id: &str, name: &str) -> Result<ModelSet> {
        let name = named(name)?;
        self.set_of(model, id)?;
        self.free_name(&self.sets_of(model)?.sets, &name, Some(id))?;
        self.sets_db()?.with(|c| c.execute("UPDATE model_sets SET name = ?2, changed_at = ?3 WHERE id = ?1", params![id, name, now_ms()]))?;
        self.sets_changed(model)?;
        self.set_of(model, id)
    }

    /// Changes what a set says.
    pub fn change_set(&self, model: &str, id: &str, thinking: Sampling, plain: Sampling) -> Result<ModelSettings> {
        self.set_of(model, id)?;
        thinking.checked()?;
        plain.checked()?;
        let (t, p) = (serde_json::to_string(&thinking)?, serde_json::to_string(&plain)?);
        self.sets_db()?.with(|c| c.execute("UPDATE model_sets SET thinking = ?2, plain = ?3, changed_at = ?4 WHERE id = ?1", params![id, t, p, now_ms()]))?;
        self.sets_changed(model)?;
        self.settings_of_set(model, id)
    }

    /// Deletes a set. Sessions and the model that used it go on with what they would use without it.
    pub fn delete_set(&self, model: &str, id: &str) -> Result<ModelSets> {
        let set = self.set_of(model, id)?;
        self.sets_db()?.with(|c| c.execute("DELETE FROM model_sets WHERE id = ?1", [id]))?;
        self.events.append("model.set.deleted", Some(model), json!({ "name": set.name }))?;
        self.sets_changed(model)
    }

    /// Which set a model uses where a session says nothing. `None`: its usual settings.
    pub fn use_set(&self, model: &str, id: Option<&str>) -> Result<ModelSets> {
        self.on_disk_named(model)?;
        if let Some(id) = id {
            self.set_of(model, id)?;
        }
        self.sets_db()?.with(|c| c.execute("UPDATE model_sets SET is_chosen = (id IS ?2) WHERE model = ?1", params![model, id]))?;
        self.sets_changed(model)
    }

    /// Forgets the sets of a model that was deleted.
    pub(super) fn forget_sets(&self, model: &str) {
        if let Some(db) = &self.db
            && let Err(e) = db.with(|c| c.execute("DELETE FROM model_sets WHERE model = ?1", [model]))
        {
            tracing::warn!("The saved settings of a deleted model could not be forgotten: {e}");
        }
    }

    /// A model's settings as a set has them.
    pub fn settings_of_set(&self, model: &str, id: &str) -> Result<ModelSettings> {
        let set = self.set_of(model, id)?;
        self.settings_with(model, Some(set))
    }

    // ----- a session's -----------------------------------------------------------------------------------

    /// What a session chose for this model: `Some(None)`, its usual settings. `None`: nothing.
    fn chosen_in(&self, session: &str, model: &str) -> Option<Option<String>> {
        self.sets_db().ok()?.with(|c| c.query_row("SELECT set_id FROM session_sets WHERE session = ?1 AND model = ?2", [session, model], |r| r.get(0)).optional()).ok()?
    }

    /// Which of its model's sets a session uses.
    pub fn session_set(&self, session: &str, model: &str) -> Result<SessionSet> {
        let all = self.sets_of(model)?;
        let chosen = self.chosen_in(session, model);
        let in_use = chosen.clone().unwrap_or_else(|| all.chosen.clone());
        Ok(SessionSet { model: model.into(), chosen: chosen.map(|c| c.unwrap_or_else(|| USUAL.into())), in_use, of_model: all.chosen, sets: all.sets })
    }

    /// Sets it: a set's id, `usual`, or `None` to follow the model. From its next answer on.
    pub fn set_session_set(&self, session: &str, model: &str, choice: Option<&str>) -> Result<SessionSet> {
        self.on_disk_named(model)?;
        let set = match choice {
            None | Some(USUAL) => None,
            Some(id) => Some(self.set_of(model, id)?.id),
        };
        self.sets_db()?.with(|c| match choice {
            None => c.execute("DELETE FROM session_sets WHERE session = ?1", [session]),
            Some(_) => c.execute(
                "INSERT INTO session_sets (session, model, set_id) VALUES (?1, ?2, ?3) ON CONFLICT (session) DO UPDATE SET model = excluded.model, set_id = excluded.set_id",
                params![session, model, set],
            ),
        })?;
        self.events.tell("session.model_set", Some(session), json!({ "model": model }));
        self.session_set(session, model)
    }

    /// What a model's answers are written with where nobody says otherwise: the set it uses, or its usual settings.
    pub(super) fn set_in_use(&self, model: &str) -> Option<ModelSet> {
        let id = self.sets_of(model).ok()?.chosen?;
        self.set_of(model, &id).ok()
    }

    /// What an answer of a session is sent with (`sampling_for`), by the set the session uses.
    pub fn sampling_in(&self, session: &str, model: &str, thinks: bool) -> Sampling {
        match self.chosen_in(session, model) {
            None => self.sampling_for(model, thinks),
            Some(None) => self.sampling_with(model, None, thinks),
            Some(Some(id)) => self.sampling_with(model, self.set_of(model, &id).ok(), thinks),
        }
    }
}
