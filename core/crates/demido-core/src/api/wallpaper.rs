//! The wallpaper over the API (DECISIONS I12, I13): Demido's own, the system's, and the person's pictures.
//!
//! Every picture is served as a file of no origin of its own (`sandbox`), as a session's files are: one opened by
//! itself can run nothing as Demido.

use super::places::blocking;
use super::*;
use crate::wallpaper::system::SystemWallpaper;
use crate::wallpaper::{self, Catalogue, Picture};

/// What there is to choose from: Demido's own, the person's pictures, and the system's, as it is now.
#[derive(Serialize, ToSchema)]
pub(super) struct Wallpapers {
    #[serde(flatten)]
    catalogue: Catalogue,
    pictures: Vec<Picture>,
    system: SystemWallpaper,
}

#[utoipa::path(get, path = "/api/v1/wallpaper", tag = "settings", responses((status = 200, body = Wallpapers)))]
pub(super) async fn wallpaper_list(State(app): State<App>) -> Result<Json<Wallpapers>> {
    let system = blocking(|| Ok(wallpaper::system::facts())).await?;
    Ok(Json(Wallpapers { catalogue: wallpaper::catalogue().clone(), pictures: app.wallpapers.list(), system }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct Dark {
    /// The picture for a dark desktop, when the system has one apart.
    dark: Option<bool>,
}

fn picture_response(bytes: Vec<u8>, kind: &str) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "sandbox; default-src 'none'; style-src 'unsafe-inline'")
        // The address carries the wallpaper's version: a new one is a new address.
        .header(header::CACHE_CONTROL, "private, max-age=86400")
        .body(axum::body::Body::from(bytes))
        .expect("a response can be made")
}

/// The system's wallpaper, as a picture.
#[utoipa::path(get, path = "/api/v1/wallpaper/system/picture", tag = "settings", params(Dark), responses((status = 200, description = "The picture"), (status = 404, body = Problem)))]
pub(super) async fn wallpaper_system_picture(Query(q): Query<Dark>) -> Result<Response> {
    let dark = q.dark.unwrap_or(false);
    let (bytes, kind) = blocking(move || {
        let path = wallpaper::system::picture(dark).map_err(Error::NotFound)?;
        let size = std::fs::metadata(&path)?.len();
        if size > 3 * wallpaper::LARGEST_PICTURE as u64 {
            return Err(Error::Invalid("The system's wallpaper is too large to be shown here.".into()));
        }
        let bytes = std::fs::read(&path)?;
        let (kind, _, _) = wallpaper::sniff(&bytes).ok_or_else(|| Error::Invalid("The system's wallpaper is not a picture Demido knows.".into()))?;
        Ok((bytes, kind.to_string()))
    })
    .await?;
    Ok(picture_response(bytes, &kind))
}

#[utoipa::path(get, path = "/api/v1/wallpaper/pictures/{id}", tag = "settings", params(("id" = String, Path, description = "The picture's id")), responses((status = 200, description = "The picture"), (status = 404, body = Problem)))]
pub(super) async fn wallpaper_picture(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    let (bytes, kind) = blocking(move || app.wallpapers.bytes(&id)).await?;
    Ok(picture_response(bytes, &kind))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct Named {
    /// The picture's name, as its file was called.
    name: Option<String>,
}

/// Adds a picture of the person's: its bytes, as they are.
#[utoipa::path(post, path = "/api/v1/wallpaper/pictures", tag = "settings", params(Named), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 201, body = Picture), (status = 400, body = Problem)))]
pub(super) async fn wallpaper_picture_add(State(app): State<App>, Query(q): Query<Named>, body: axum::body::Bytes) -> Result<(StatusCode, Json<Picture>)> {
    let events = app.events.clone();
    let picture = blocking(move || app.wallpapers.add(&body, q.name.as_deref().unwrap_or("A picture"), "a file added in Settings")).await?;
    events.tell("wallpaper.pictures", None, json!({ "added": picture.id }));
    Ok((StatusCode::CREATED, Json(picture)))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct FromPlace {
    /// A place's id (`session:` and a session's id for a session's folder).
    place: String,
    path: String,
}

/// Adds a picture from a place of Files, copied: the wallpaper stays when the file is moved or deleted.
#[utoipa::path(post, path = "/api/v1/wallpaper/pictures/from-place", tag = "settings", request_body = FromPlace, responses((status = 201, body = Picture), (status = 400, body = Problem)))]
pub(super) async fn wallpaper_picture_from_place(State(app): State<App>, Json(body): Json<FromPlace>) -> Result<(StatusCode, Json<Picture>)> {
    let events = app.events.clone();
    let picture = blocking(move || {
        let (place, root) = super::places::place_root(&app, &body.place)?;
        super::places::guarded(&app, &root, &body.path)?;
        let file = crate::tools::files::placed(&root, body.path.trim().trim_start_matches('/')).map_err(|why| Error::Invalid(format!("{why}.")))?;
        let size = file.folder.look(&file.at).map_err(|_| Error::NotFound("There is no such file.".into()))?.len();
        if size > wallpaper::LARGEST_PICTURE as u64 {
            return Err(Error::Invalid(format!("That picture is larger than a wallpaper may be ({} MB).", wallpaper::LARGEST_PICTURE / 1_000_000)));
        }
        let name = file.at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        app.wallpapers.add(&file.folder.read(&file.at)?, &name, &format!("{} in {}", body.path.trim_start_matches('/'), place.name))
    })
    .await?;
    events.tell("wallpaper.pictures", None, json!({ "added": picture.id }));
    Ok((StatusCode::CREATED, Json(picture)))
}

/// Deletes a picture. The wallpaper goes back to the theme's when it was in use.
#[utoipa::path(delete, path = "/api/v1/wallpaper/pictures/{id}", tag = "settings", params(("id" = String, Path, description = "The picture's id")), responses((status = 200, body = Picture), (status = 404, body = Problem)))]
pub(super) async fn wallpaper_picture_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Picture>> {
    let (settings, events) = (app.settings.clone(), app.events.clone());
    let gone = blocking(move || app.wallpapers.remove(&id)).await?;
    if settings.value::<String>(wallpaper::SETTING).is_ok_and(|w| w == format!("picture:{}", gone.id)) {
        settings.reset(wallpaper::SETTING)?;
    }
    events.tell("wallpaper.pictures", None, json!({ "removed": gone.id }));
    Ok(Json(gone))
}
