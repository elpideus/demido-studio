//! Schedules over the API, beside making and changing them (DECISIONS J18 to J23): their runs further back, leaving the
//! next one out, and bringing a deleted one back.

use super::*;
use crate::schedules::{Run, Schedule};

/// How many runs are given at once.
pub(super) const RUNS: usize = 50;

#[derive(Deserialize, utoipa::IntoParams)]
pub struct Back {
    /// The id of a run: those before it. Left out: the last ones.
    #[serde(default)]
    pub before: Option<String>,
    /// How many at most. Left out: 50; at most 200.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Some of a schedule's runs, the last first.
#[derive(Serialize, ToSchema)]
pub struct ScheduleRuns {
    pub runs: Vec<Run>,
    /// There are more before these.
    pub more: bool,
}

/// A schedule's runs, further back in steps: every run it ever had is kept.
#[utoipa::path(get, path = "/api/v1/schedules/{id}/runs", tag = "schedules", params(("id" = String, Path, description = "The schedule's id"), Back), responses((status = 200, body = ScheduleRuns), (status = 404, body = Problem)))]
pub(super) async fn schedule_runs(State(app): State<App>, Path(id): Path<String>, Query(q): Query<Back>) -> Result<Json<ScheduleRuns>> {
    let schedules = app.scheduler.schedules();
    schedules.get(&id)?;
    let (runs, more) = schedules.runs_before(&id, q.before.as_deref(), q.limit.unwrap_or(RUNS).clamp(1, 200))?;
    Ok(Json(ScheduleRuns { runs, more }))
}

/// Leaves the next run out. It is said among the runs, and the one after it comes at its own time.
#[utoipa::path(post, path = "/api/v1/schedules/{id}/skip", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), responses((status = 200, body = Schedule), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn schedule_skip(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Schedule>> {
    let changed = app.scheduler.schedules().skip_next(&id)?;
    app.events.append("schedule.skipped", Some(&id), json!({ "what": changed.what, "left_out": changed.skipped_at, "next_at": changed.next_at }))?;
    Ok(Json(changed))
}

/// Takes back in the run that was left out, while its time is still to come.
#[utoipa::path(delete, path = "/api/v1/schedules/{id}/skip", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), responses((status = 200, body = Schedule), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn schedule_unskip(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Schedule>> {
    let changed = app.scheduler.schedules().unskip(&id)?;
    app.events.append("schedule.unskipped", Some(&id), json!({ "what": changed.what, "next_at": changed.next_at }))?;
    Ok(Json(changed))
}

/// The deleted schedules that can still be brought back, the last deleted first: for 30 days.
#[utoipa::path(get, path = "/api/v1/schedules/deleted", tag = "schedules", responses((status = 200, body = Vec<Schedule>)))]
pub(super) async fn schedules_deleted(State(app): State<App>) -> Result<Json<Vec<Schedule>>> {
    Ok(Json(app.scheduler.schedules().deleted()?))
}

/// Brings a deleted schedule back, with its runs. One that was on is due at the next moment its rule gives from now.
#[utoipa::path(post, path = "/api/v1/schedules/{id}/restore", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), responses((status = 200, body = Schedule), (status = 404, body = Problem)))]
pub(super) async fn schedule_restore(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Schedule>> {
    let back = app.scheduler.schedules().bring_back(&id)?;
    app.events.append("schedule.restored", Some(&id), json!({ "what": back.what, "session": back.session_id }))?;
    Ok(Json(back))
}
