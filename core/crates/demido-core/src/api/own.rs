//! Your own Demido over the API (DECISIONS I17 to I20): the person's copy of the window, built, tried, used, given up,
//! and carried onto a new Demido. Only the person uses a build: a model builds, and is told the person decides.

use super::*;
use crate::own::{Candidate, Status};
use crate::themes::audit::Audit;

async fn status_of(app: &App) -> Result<Status> {
    let own = app.own.clone();
    tokio::task::spawn_blocking(move || own.status()).await.map_err(|e| Error::Other(e.to_string()))
}

#[utoipa::path(get, path = "/api/v1/own", tag = "own", responses((status = 200, body = Status)))]
pub(super) async fn own_status(State(app): State<App>) -> Result<Json<Status>> {
    Ok(Json(status_of(&app).await?))
}

/// Makes the person's copy of the window from Demido's own source.
#[utoipa::path(post, path = "/api/v1/own/make", tag = "own", responses((status = 200, body = Status), (status = 400, body = Problem)))]
pub(super) async fn own_make(State(app): State<App>) -> Result<Json<Status>> {
    Ok(Json(app.own.make().await?))
}

/// Builds the copy as it is now, in Demido's sandbox. Returns at once; what it gives is told (`own.built`,
/// `own.failed`) and kept in the status.
#[utoipa::path(post, path = "/api/v1/own/build", tag = "own", responses((status = 202, body = Status)))]
pub(super) async fn own_build(State(app): State<App>) -> Result<(StatusCode, Json<Status>)> {
    let (own, sandbox) = (app.own.clone(), app.chat.sandbox());
    tokio::spawn(async move {
        let stop = std::sync::atomic::AtomicBool::new(false);
        let _ = own.build(&sandbox, &stop).await;
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    Ok((StatusCode::ACCEPTED, Json(status_of(&app).await?)))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct OwnReview {
    /// One of the person's models: on this computer, or `provider/model`.
    model: String,
    account: Option<String>,
}

/// The build waiting to be used, looked at by one of the person's models (I19).
#[utoipa::path(post, path = "/api/v1/own/review", tag = "own", request_body = OwnReview, responses((status = 200, body = Candidate), (status = 404, body = Problem)))]
pub(super) async fn own_review(State(app): State<App>, Json(body): Json<OwnReview>) -> Result<Json<Candidate>> {
    let candidate = status_of(&app).await?.candidate.ok_or_else(|| Error::NotFound("There is no build waiting to be used.".into()))?;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let looked: Audit = app.chat.review_change(&body.model, body.account.as_deref(), &candidate.diff, &candidate.review.demido, &stop).await?;
    Ok(Json(app.own.set_review(looked)?))
}

/// Uses the build waiting: the person's window from now on.
#[utoipa::path(post, path = "/api/v1/own/use", tag = "own", responses((status = 200, body = Status), (status = 404, body = Problem)))]
pub(super) async fn own_use(State(app): State<App>) -> Result<Json<Status>> {
    Ok(Json(app.own.use_candidate()?))
}

/// Goes back (or forward) to a version the person used.
#[utoipa::path(post, path = "/api/v1/own/versions/{n}", tag = "own", params(("n" = u32, Path, description = "The version")), responses((status = 200, body = Status), (status = 400, body = Problem)))]
pub(super) async fn own_version(State(app): State<App>, Path(n): Path<u32>) -> Result<Json<Status>> {
    Ok(Json(app.own.use_version(n)?))
}

/// Demido's own window again.
#[utoipa::path(post, path = "/api/v1/own/off", tag = "own", responses((status = 200, body = Status)))]
pub(super) async fn own_off(State(app): State<App>) -> Result<Json<Status>> {
    Ok(Json(app.own.off()?))
}

/// Throws away what changed in the copy since the version in use, and the build waiting.
#[utoipa::path(post, path = "/api/v1/own/throw-away", tag = "own", responses((status = 200, body = Status)))]
pub(super) async fn own_throw_away(State(app): State<App>) -> Result<Json<Status>> {
    Ok(Json(app.own.throw_away()?))
}

#[derive(Serialize, ToSchema)]
pub(super) struct Carried {
    status: Status,
    /// Files with both sides of a change to settle.
    unsettled: Vec<String>,
}

/// Carries the person's changes onto Demido's own source as it is now.
#[utoipa::path(post, path = "/api/v1/own/carry", tag = "own", responses((status = 200, body = Carried), (status = 400, body = Problem)))]
pub(super) async fn own_carry(State(app): State<App>) -> Result<Json<Carried>> {
    let (status, unsettled) = app.own.carry().await?;
    Ok(Json(Carried { status, unsettled }))
}
