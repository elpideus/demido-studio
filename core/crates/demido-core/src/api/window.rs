//! Changes to Demido's window over the API (DECISIONS I21 to I24): what the window uses, the list the person sees, undoing
//! a change and using it again, a model's look at one, and what the window tells: a change that broke as it was drawn,
//! and the windows open on the desktop. A change itself is made by a model, when the person asks (the tool
//! `change_window`), never through here.

use super::*;
use crate::adapt::{Change, Listed, Open, WindowNow};
use crate::themes::audit::Audit;

async fn blocking<T: Send + 'static>(app: &App, f: impl FnOnce(&crate::adapt::Adapt) -> T + Send + 'static) -> Result<T> {
    let adapt = app.adapt.clone();
    tokio::task::spawn_blocking(move || f(&adapt)).await.map_err(|e| Error::Other(e.to_string()))
}

/// What the window uses: the changed files, compiled, and the styles the changes added.
#[utoipa::path(get, path = "/api/v1/window", tag = "window", responses((status = 200, body = WindowNow)))]
pub(super) async fn window_now(State(app): State<App>) -> Result<Json<WindowNow>> {
    Ok(Json(blocking(&app, |a| a.window()).await?))
}

/// A changed file, compiled: a module the window imports. Its name is a mark of what is in it, so it never changes.
#[utoipa::path(get, path = "/api/v1/window/files/{file}", tag = "window", params(("file" = String, Path, description = "`<mark>.js`")), responses((status = 200, content_type = "text/javascript"), (status = 404, body = Problem)))]
pub(super) async fn window_file(State(app): State<App>, Path(file): Path<String>) -> Response {
    let mark = file.trim_end_matches(".js").to_string();
    if mark.is_empty() || !mark.chars().all(|c| c.is_ascii_hexdigit()) {
        return problem(StatusCode::NOT_FOUND, "not_found", "There is no such file of the window.");
    }
    match blocking(&app, move |a| a.module(&mark)).await {
        Ok(Some(js)) => (
            [(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "private, max-age=31536000, immutable"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
            js.as_str().to_string(),
        )
            .into_response(),
        _ => problem(StatusCode::NOT_FOUND, "not_found", "There is no such file of the window."),
    }
}

/// The changes, newest first, with whether they are used at all.
#[utoipa::path(get, path = "/api/v1/window/changes", tag = "window", responses((status = 200, body = Listed)))]
pub(super) async fn window_changes(State(app): State<App>) -> Result<Json<Listed>> {
    Ok(Json(blocking(&app, |a| a.list()).await?))
}

#[derive(Serialize, ToSchema)]
pub(super) struct Diff {
    /// Each file the change touches, as a unified diff from before it to after.
    diff: String,
}

/// What a change does, line by line.
#[utoipa::path(get, path = "/api/v1/window/changes/{n}/diff", tag = "window", params(("n" = u32, Path, description = "The change")), responses((status = 200, body = Diff), (status = 404, body = Problem)))]
pub(super) async fn window_change_diff(State(app): State<App>, Path(n): Path<u32>) -> Result<Json<Diff>> {
    Ok(Json(Diff { diff: blocking(&app, move |a| a.diff(n)).await?? }))
}

/// Undoes a change: the window as it was without it. A change made on top of it is undone first.
#[utoipa::path(post, path = "/api/v1/window/changes/{n}/undo", tag = "window", params(("n" = u32, Path, description = "The change")), responses((status = 200, body = Change), (status = 400, body = Problem)))]
pub(super) async fn window_change_undo(State(app): State<App>, Path(n): Path<u32>) -> Result<Json<Change>> {
    Ok(Json(blocking(&app, move |a| a.undo(n)).await??))
}

/// Uses an undone change again, if it still fits the window.
#[utoipa::path(post, path = "/api/v1/window/changes/{n}/again", tag = "window", params(("n" = u32, Path, description = "The change")), responses((status = 200, body = Change), (status = 400, body = Problem)))]
pub(super) async fn window_change_again(State(app): State<App>, Path(n): Path<u32>) -> Result<Json<Change>> {
    Ok(Json(blocking(&app, move |a| a.again(n)).await??))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct Broke {
    /// The part that broke: a file, or `file#Component`.
    #[serde(rename = "where")]
    at: String,
    error: String,
}

/// The window says a change broke as it was drawn: it put Demido's own part back, and the change is turned off.
#[utoipa::path(post, path = "/api/v1/window/changes/{n}/failed", tag = "window", params(("n" = u32, Path, description = "The change")), request_body = Broke, responses((status = 200, body = Change), (status = 404, body = Problem)))]
pub(super) async fn window_change_failed(State(app): State<App>, Path(n): Path<u32>, Json(body): Json<Broke>) -> Result<Json<Change>> {
    Ok(Json(blocking(&app, move |a| a.failed(n, &body.at, &body.error)).await??))
}

/// Forgets a change that is not in use.
#[utoipa::path(delete, path = "/api/v1/window/changes/{n}", tag = "window", params(("n" = u32, Path, description = "The change")), responses((status = 204), (status = 400, body = Problem)))]
pub(super) async fn window_change_forget(State(app): State<App>, Path(n): Path<u32>) -> Result<StatusCode> {
    blocking(&app, move |a| a.forget(n)).await??;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(super) struct WindowReview {
    /// One of the person's models: on this computer, or `provider/model`.
    model: String,
    account: Option<String>,
}

/// A change looked at by one of the person's models (I23), as an app is: kept with the change.
#[utoipa::path(post, path = "/api/v1/window/changes/{n}/review", tag = "window", params(("n" = u32, Path, description = "The change")), request_body = WindowReview, responses((status = 200, body = Change), (status = 404, body = Problem)))]
pub(super) async fn window_change_review(State(app): State<App>, Path(n): Path<u32>, Json(body): Json<WindowReview>) -> Result<Json<Change>> {
    let (diff, review) = blocking(&app, move |a| a.diff(n).map(|d| (d, a.review_of(n)))).await??;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let looked: Audit = app.chat.review_change(&body.model, body.account.as_deref(), &diff, &review.map(|r| r.demido).unwrap_or_default(), &stop).await?;
    Ok(Json(blocking(&app, move |a| a.set_review(n, looked)).await??))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct UseChanges {
    on: bool,
}

/// Uses the changes, or Demido's own window without any.
#[utoipa::path(put, path = "/api/v1/window/use", tag = "window", request_body = UseChanges, responses((status = 200, body = Listed)))]
pub(super) async fn window_use(State(app): State<App>, Json(body): Json<UseChanges>) -> Result<Json<Listed>> {
    Ok(Json(blocking(&app, move |a| a.set_on(body.on)).await??))
}

/// The windows open on the desktop now, as the window tells them: for a model, what "this window" is.
#[utoipa::path(put, path = "/api/v1/window/open", tag = "window", request_body = Vec<Open>, responses((status = 204)))]
pub(super) async fn window_open(State(app): State<App>, Json(body): Json<Vec<Open>>) -> StatusCode {
    app.adapt.set_open(body);
    StatusCode::NO_CONTENT
}
