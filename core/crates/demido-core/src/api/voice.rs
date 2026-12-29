//! Voice mode's files over the API, beside its status and its download (DECISIONS V18): stopping that, and taking the
//! files away.

use super::*;

/// Ends the download of voice's files. What came is kept: the next one goes on from there.
#[utoipa::path(post, path = "/api/v1/voice/download/stop", tag = "voice", responses((status = 200, body = crate::voice::Status)))]
pub(super) async fn voice_download_stop(State(app): State<App>) -> Json<crate::voice::Status> {
    app.voice.stop_download();
    Json(app.voice.status())
}

/// Takes one part of voice's files off this computer (`hearing`, `speaking`, `voices`, `whisper`), or `all` of them. They
/// can be downloaded again. Not while they are downloaded or in use.
#[utoipa::path(delete, path = "/api/v1/voice/files/{part}", tag = "voice", params(("part" = String, Path, description = "hearing, speaking, voices, whisper, or all")), responses((status = 200, body = crate::voice::Status), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub(super) async fn voice_remove(State(app): State<App>, Path(part): Path<String>) -> Result<Json<crate::voice::Status>> {
    app.voice.remove(&part).await?;
    Ok(Json(app.voice.status()))
}
