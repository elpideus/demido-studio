//! The models' part of the interface that came after the first (`api.rs` has the list, loading and the hub's search):
//! addresses, the order of downloads, newer versions, moving models, and saved sets of their settings.

use super::*;
use crate::engine::moving::{MovePlan, Moving};
use crate::engine::sampling::Sampling;
use crate::engine::sets::{ModelSet, ModelSets, SessionSet};
use crate::hub::{Download, Looked, To};

#[derive(OpenApi)]
#[openapi(paths(
    hub_look,
    hub_download_change,
    models_newer,
    models_newer_look,
    model_newer_take,
    model_newer_pass,
    models_move_now,
    models_move_plan,
    models_move,
    models_move_stop,
    model_sets,
    model_set_new,
    model_set_change,
    model_set_delete,
    model_set_use,
    models_first,
    session_set,
    session_set_choose
))]
pub(super) struct Doc;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/hub/look", post(hub_look))
        .route("/models/newer", get(models_newer).post(models_newer_look))
        .route("/models/{id}/newer", post(model_newer_take).delete(model_newer_pass))
        .route("/models/move", get(models_move_now).post(models_move).delete(models_move_stop))
        .route("/models/move/plan", post(models_move_plan))
        .route("/models/first", get(models_first))
        .route("/models/{id}/sets", get(model_sets).post(model_set_new))
        .route("/models/{id}/sets/{set}", axum::routing::patch(model_set_change).delete(model_set_delete))
        .route("/models/{id}/set", axum::routing::put(model_set_use))
        .route("/sessions/{id}/model-set", get(session_set).put(session_set_choose))
}

#[derive(Deserialize, ToSchema)]
pub struct AddressToLook {
    /// What the person wrote: a model's name (`owner/name`), its page on Hugging Face or ModelScope, or the address of a
    /// GGUF file.
    address: String,
    /// The person said yes to an address on this computer or its own network.
    #[serde(default)]
    own_network: bool,
}

/// Looks at an address of a model before anything is taken from it: what it is, how large, from where, and whether there
/// is a checksum to compare the download with. Reads a megabyte of the file at most.
#[utoipa::path(post, path = "/api/v1/hub/look", tag = "models", request_body = AddressToLook, responses((status = 200, body = Looked), (status = 404, body = Problem), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn hub_look(State(app): State<App>, Json(body): Json<AddressToLook>) -> Result<Json<Looked>> {
    let machine = app.machine().await;
    Ok(Json(app.hub.look(&body.address, body.own_network, machine).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct DownloadChange {
    /// `true` pauses it (what came is kept), `false` goes on with one that is paused or failed.
    #[serde(default)]
    paused: Option<bool>,
    /// Its place in the order: `now` (what goes now waits for it), `first` (next), `up`, `down` or `last`.
    #[serde(default)]
    to: Option<To>,
}

/// Pauses a download, goes on with it, or changes its place in the order. Gives the whole list, in its order.
#[utoipa::path(put, path = "/api/v1/hub/downloads/{id}", tag = "models", params(("id" = String, Path, description = "The download's id")), request_body = DownloadChange, responses((status = 200, body = Vec<Download>), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn hub_download_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<DownloadChange>) -> Result<Json<Vec<Download>>> {
    if let Some(to) = body.to {
        app.hub.put_in_order(&id, to).await?;
    }
    match body.paused {
        Some(true) => drop(app.hub.pause(&id).await?),
        Some(false) => drop(app.hub.resume(&id).await?),
        None => {}
    }
    Ok(Json(app.hub.downloads()))
}

/// The newer versions found of the models downloaded through Demido, as they were last found. Asks nobody.
#[utoipa::path(get, path = "/api/v1/models/newer", tag = "models", responses((status = 200, body = crate::hub::newer::NewerModels)))]
async fn models_newer(State(app): State<App>) -> Json<crate::hub::newer::NewerModels> {
    Json(app.hub.newer(&app.engine.downloaded()))
}

/// Asks the places the models came from, now. Each at most once an hour.
#[utoipa::path(post, path = "/api/v1/models/newer", tag = "models", responses((status = 200, body = crate::hub::newer::NewerModels), (status = 409, body = Problem), (status = 502, body = Problem)))]
async fn models_newer_look(State(app): State<App>) -> Result<Json<crate::hub::newer::NewerModels>> {
    let (models, machine) = (app.engine.downloaded(), app.machine().await);
    app.hub.look_for_newer(&models, true, machine).await?;
    Ok(Json(app.hub.newer(&models)))
}

/// Downloads the newer version of a model. When it is complete and checked, it takes the model's place; until then, and if
/// anything goes wrong, the model stays as it is.
#[utoipa::path(post, path = "/api/v1/models/{id}/newer", tag = "models", params(("id" = String, Path, description = "The model's name")), responses((status = 202, body = Download), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_newer_take(State(app): State<App>, Path(id): Path<String>) -> Result<(StatusCode, Json<Download>)> {
    let machine = app.machine().await;
    Ok((StatusCode::ACCEPTED, Json(app.hub.take_newer(&app.engine.downloaded_one(&id)?, machine).await?)))
}

/// Passes a newer version over: it is said again only when there is another.
#[utoipa::path(delete, path = "/api/v1/models/{id}/newer", tag = "models", params(("id" = String, Path, description = "The model's name")), responses((status = 200, body = crate::hub::newer::NewerModels), (status = 404, body = Problem)))]
async fn model_newer_pass(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::hub::newer::NewerModels>> {
    app.hub.pass_over(&app.engine.downloaded_one(&id)?);
    Ok(Json(app.hub.newer(&app.engine.downloaded())))
}

// ───────── moving ─────────

#[derive(Deserialize, ToSchema)]
pub struct MoveModels {
    models: Vec<String>,
    /// The folder they go into, whole (absolute): one of the folders of models, or another, which becomes one. Empty:
    /// Demido's own.
    #[serde(default)]
    to: String,
}

/// A download that is for a model that is to be moved would not find it any more.
fn not_downloading(app: &App, models: &[String]) -> Result<()> {
    let awaited = |d: &&Download| d.is_going() && [&d.part_for, &d.replaces].into_iter().flatten().any(|m| models.contains(m));
    match app.hub.downloads().iter().find(awaited) {
        Some(d) => Err(Error::Busy(format!("Something is being downloaded for {}. Wait until it is there, or pause it.", d.part_for.as_ref().or(d.replaces.as_ref()).unwrap_or(&d.local_id)))),
        None => Ok(()),
    }
}

/// What moving models to a folder would mean: how large they are, the room there, what is unloaded for it, and why it
/// cannot be done, if it cannot. Changes nothing.
#[utoipa::path(post, path = "/api/v1/models/move/plan", tag = "models", request_body = MoveModels, responses((status = 200, body = MovePlan), (status = 404, body = Problem)))]
async fn models_move_plan(State(app): State<App>, Json(body): Json<MoveModels>) -> Result<Json<MovePlan>> {
    let mut plan = app.engine.move_plan(&body.models, &body.to).await?;
    if let Err(e) = not_downloading(&app, &body.models) {
        plan.problem.get_or_insert(e.to_string());
    }
    Ok(Json(plan))
}

/// Moves models to a folder. Each is moved whole or stays where it is; one that is loaded is unloaded first. Answers at
/// once; it goes on in the background, told as `model.move`.
#[utoipa::path(post, path = "/api/v1/models/move", tag = "models", request_body = MoveModels, responses((status = 202, body = Moving), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn models_move(State(app): State<App>, Json(body): Json<MoveModels>) -> Result<(StatusCode, Json<Moving>)> {
    not_downloading(&app, &body.models)?;
    Ok((StatusCode::ACCEPTED, Json(app.engine.start_move(&body.models, &body.to).await?)))
}

/// The move that goes, or the last one since the server started.
#[utoipa::path(get, path = "/api/v1/models/move", tag = "models", responses((status = 200, body = Option<Moving>)))]
async fn models_move_now(State(app): State<App>) -> Json<Option<Moving>> {
    Json(app.engine.moving())
}

/// Stops the move that goes. The model it is at stays where it was.
#[utoipa::path(delete, path = "/api/v1/models/move", tag = "models", responses((status = 200, body = Option<Moving>)))]
async fn models_move_stop(State(app): State<App>) -> Json<Option<Moving>> {
    Json(app.engine.stop_move())
}

// ───────── saved sets of settings ─────────

/// A model's saved sets of settings, and which one it uses.
#[utoipa::path(get, path = "/api/v1/models/{id}/sets", tag = "models", params(("id" = String, Path, description = "The model's name")), responses((status = 200, body = ModelSets), (status = 404, body = Problem)))]
async fn model_sets(State(app): State<App>, Path(id): Path<String>) -> Result<Json<ModelSets>> {
    Ok(Json(app.engine.model_sets(&id)?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewSet {
    name: String,
    /// What it says, for when the model thinks first and when it does not. Both left out: as `like` says.
    #[serde(default)]
    thinking: Option<Sampling>,
    #[serde(default)]
    plain: Option<Sampling>,
    /// Begin as this set of the model is. Left out: as its usual settings are.
    #[serde(default)]
    like: Option<String>,
}

/// Saves a new set of settings for a model.
#[utoipa::path(post, path = "/api/v1/models/{id}/sets", tag = "models", params(("id" = String, Path, description = "The model's name")), request_body = NewSet, responses((status = 201, body = ModelSet), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_set_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewSet>) -> Result<(StatusCode, Json<ModelSet>)> {
    let values = (body.thinking.is_some() || body.plain.is_some()).then(|| (body.thinking.unwrap_or_default(), body.plain.unwrap_or_default()));
    Ok((StatusCode::CREATED, Json(app.engine.add_set(&id, &body.name, values, body.like.as_deref())?)))
}

#[derive(Deserialize, ToSchema)]
pub struct SetChange {
    name: String,
}

/// Gives a set another name. What it says is changed at `/models/{id}/settings?set=…`.
#[utoipa::path(patch, path = "/api/v1/models/{id}/sets/{set}", tag = "models", params(("id" = String, Path, description = "The model's name"), ("set" = String, Path, description = "The set's id")), request_body = SetChange, responses((status = 200, body = ModelSet), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_set_change(State(app): State<App>, Path((id, set)): Path<(String, String)>, Json(body): Json<SetChange>) -> Result<Json<ModelSet>> {
    Ok(Json(app.engine.rename_set(&id, &set, &body.name)?))
}

/// Deletes a set. Whatever used it goes on with what it would use without it.
#[utoipa::path(delete, path = "/api/v1/models/{id}/sets/{set}", tag = "models", params(("id" = String, Path, description = "The model's name"), ("set" = String, Path, description = "The set's id")), responses((status = 200, body = ModelSets), (status = 404, body = Problem)))]
async fn model_set_delete(State(app): State<App>, Path((id, set)): Path<(String, String)>) -> Result<Json<ModelSets>> {
    Ok(Json(app.engine.delete_set(&id, &set)?))
}

#[derive(Deserialize, ToSchema)]
pub struct SetChoice {
    /// A set's id. For a model, `null` is its usual settings; for a session, `null` follows the model and `usual` is the
    /// model's usual settings.
    #[serde(default)]
    set: Option<String>,
}

/// Which set a model uses, where a session chose nothing.
#[utoipa::path(put, path = "/api/v1/models/{id}/set", tag = "models", params(("id" = String, Path, description = "The model's name")), request_body = SetChoice, responses((status = 200, body = ModelSets), (status = 404, body = Problem)))]
async fn model_set_use(State(app): State<App>, Path(id): Path<String>, Json(body): Json<SetChoice>) -> Result<Json<ModelSets>> {
    Ok(Json(app.engine.use_set(&id, body.set.as_deref())?))
}

/// The model a new session begins with.
#[derive(Serialize, ToSchema)]
pub struct NewSessionModel {
    /// `null`: there is none that could answer.
    model: Option<String>,
    /// It is the one the person chose (`sessions.model`). `false`: they chose none, or theirs is not there now, and Demido
    /// picks one on this computer.
    chosen: bool,
}

/// Which model a new session would begin with now.
#[utoipa::path(get, path = "/api/v1/models/first", tag = "models", responses((status = 200, body = NewSessionModel)))]
async fn models_first(State(app): State<App>) -> Result<Json<NewSessionModel>> {
    let (model, chosen) = app.chat.begins_with().await?;
    Ok(Json(NewSessionModel { model, chosen }))
}

/// Which of its model's sets a session uses. A model elsewhere has none: its provider decides.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/model-set", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = SessionSet), (status = 404, body = Problem)))]
async fn session_set(State(app): State<App>, Path(id): Path<String>) -> Result<Json<SessionSet>> {
    let session = app.sessions.get(&id)?;
    Ok(Json(app.engine.session_set(&id, &session.model)?))
}

/// Chooses it, from the session's next answer on.
#[utoipa::path(put, path = "/api/v1/sessions/{id}/model-set", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = SetChoice, responses((status = 200, body = SessionSet), (status = 404, body = Problem)))]
async fn session_set_choose(State(app): State<App>, Path(id): Path<String>, Json(body): Json<SetChoice>) -> Result<Json<SessionSet>> {
    let session = app.sessions.get(&id)?;
    Ok(Json(app.engine.set_session_set(&id, &session.model, body.set.as_deref())?))
}

/// What the server does for the models by itself, for as long as it runs.
pub(super) async fn looked_after(app: App) {
    app.engine.finish_moves().await;
    app.hub.go_on();
    tokio::time::sleep(crate::hub::newer::FIRST_LOOK_AFTER).await;
    let round = || async {
        if app.settings.value::<bool>("models.newer").unwrap_or(true) {
            app.hub.look_for_newer(&app.engine.downloaded(), false, app.machine().await).await?;
        }
        Ok(())
    };
    kept_running("newer models", "The look for newer versions of your models", crate::hub::newer::LOOK_EVERY, app.events.clone(), round).await;
}
