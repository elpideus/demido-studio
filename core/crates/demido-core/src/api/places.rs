//! Files and vaults over the API (DECISIONS I8 to I10): the places, what is in them, and a vault's notes.
//!
//! Every path is checked as a session folder's are (`folder.rs`), and none reaches into Demido's own folder (its
//! database and keys) through a place that holds it, the person's home folder among them.

use super::*;
use crate::places::Place;
use crate::vaults::index;

/// A place, with where it is on disk. A session's folder is a place too (`session:` and its id).
pub(super) fn place_root(app: &App, id: &str) -> Result<(Place, PathBuf)> {
    let place = if let Some(session) = id.strip_prefix("session:") {
        let s = app.sessions.get(session)?;
        let folder = s.folder.ok_or_else(|| Error::NotFound("This session has no folder.".into()))?;
        let p = PathBuf::from(&folder);
        Place {
            id: id.to_string(),
            kind: "session".into(),
            name: s.title,
            missing: !p.is_dir(),
            path: folder,
            own: false,
            keep_in_step: None,
            obsidian: p.join(".obsidian").is_dir(),
            created_at: s.created_at,
        }
    } else {
        app.vaults.places().get(id)?
    };
    if place.missing {
        return Err(Error::NotFound(format!("\"{}\" is not there now ({}): a disk not attached, or a folder moved.", place.name, place.path)));
    }
    let root = PathBuf::from(&place.path);
    Ok((place, root))
}

/// A path inside a place, refused if it leads into Demido's own folder.
pub(super) fn guarded(app: &App, root: &std::path::Path, path: &str) -> Result<()> {
    let p = path.trim().trim_start_matches('/');
    let full = if p.is_empty() { root.to_path_buf() } else { crate::tools::files::inside(root, p).map_err(|why| Error::Invalid(format!("{why}.")))? };
    if !app.vaults.places().outside_demido(&full) {
        return Err(Error::Invalid("That is Demido's own folder: its database and keys are there, and Files does not reach into it.".into()));
    }
    Ok(())
}

/// A file of a place as a model is shown it (I26): a text file's text, or a PDF's; nothing else.
pub(crate) async fn file_shown(app: &App, place_id: &str, path: &str) -> Result<crate::chat::Thing> {
    const MOST: u64 = 20_000_000;
    let (place, root) = place_root(app, place_id)?;
    guarded(app, &root, path)?;
    let (folder, at) = (root.clone(), path.to_string());
    let opened = blocking(move || crate::folder::open(&folder, &at)).await?;
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string();
    if opened.size > MOST {
        return Err(Error::Invalid(format!("{name} is larger than 20 MB: too much to show a model.")));
    }
    let bytes = tokio::fs::read(&opened.path).await?;
    let text = if opened.content_type.starts_with("application/pdf") {
        app.chat.web().pdf_text(bytes).await.map_err(|why| Error::Invalid(format!("{name} could not be read: {why}.")))?
    } else if opened.kind.is_text() {
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        return Err(Error::Invalid(format!("{name} is neither text nor a PDF: a model is shown a file's text.")));
    };
    Ok(crate::chat::Thing { kind: "file", title: name, address: Some(format!("{} · {}", place.name, path.trim_start_matches('/'))), text })
}

/// After Demido changed files of a place: a vault's index read again where it changed, the windows told, and a
/// session's own panel too.
fn changed(app: &App, place: &Place, paths: &[String]) {
    app.vaults.refresh(&place.id, paths);
    app.events.tell("place.changed", Some(&place.id), json!({ "paths": paths }));
    if let Some(session) = place.id.strip_prefix("session:") {
        let _ = app.events.append("session.file_saved", Some(session), json!({ "paths": paths, "from": "files" }));
    }
}

pub(super) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Other(e.to_string()))?
}

/* ───────── the places ───────── */

#[derive(Serialize, ToSchema)]
pub struct PlacesListed {
    /// Demido's vault first, then the vaults and the folders the person added, then each session's folder.
    pub places: Vec<Place>,
    /// The person's home folder on the computer Demido runs on, offered as a place until it is one.
    pub home: Option<String>,
}

/// The places of Files.
#[utoipa::path(get, path = "/api/v1/places", tag = "files", responses((status = 200, body = PlacesListed)))]
pub async fn places_list(State(app): State<App>) -> Result<Json<PlacesListed>> {
    let mut places = app.vaults.places().list()?;
    let home = directories::BaseDirs::new().map(|d| d.home_dir().display().to_string()).filter(|h| !places.iter().any(|p| &p.path == h));
    for s in app.sessions.list()? {
        if let Some(folder) = s.folder {
            let p = PathBuf::from(&folder);
            places.push(Place {
                id: format!("session:{}", s.id),
                kind: "session".into(),
                name: s.title,
                missing: !p.is_dir(),
                obsidian: p.join(".obsidian").is_dir(),
                path: folder,
                own: false,
                keep_in_step: None,
                created_at: s.created_at,
            });
        }
    }
    Ok(Json(PlacesListed { places, home }))
}

#[derive(Deserialize, ToSchema)]
pub struct PlaceAdded {
    /// The folder's whole path on the computer Demido runs on.
    pub path: String,
    /// What Files calls it. Left out: the folder's own name.
    #[serde(default)]
    pub name: Option<String>,
    /// `folder`, or `vault` (an Obsidian vault opened where it is). Left out: `folder`.
    #[serde(default)]
    pub kind: Option<String>,
}

/// Adds a folder the person chose as a place of Files, or opens a vault where it is.
#[utoipa::path(post, path = "/api/v1/places", tag = "files", request_body = PlaceAdded, responses((status = 200, body = Place), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_add(State(app): State<App>, Json(body): Json<PlaceAdded>) -> Result<Json<Place>> {
    let place = app.vaults.places().add(&body.path, body.name.as_deref(), body.kind.as_deref().unwrap_or("folder"))?;
    app.vaults.watch(&place);
    app.events.append("place.added", Some(&place.id), json!({ "kind": place.kind, "name": place.name }))?;
    Ok(Json(place))
}

#[derive(Deserialize, ToSchema)]
pub struct VaultMade {
    pub name: String,
}

/// A new, empty vault in Demido's folder.
#[utoipa::path(post, path = "/api/v1/places/vaults", tag = "files", request_body = VaultMade, responses((status = 200, body = Place), (status = 422, body = Problem)))]
pub async fn vault_new(State(app): State<App>, Json(body): Json<VaultMade>) -> Result<Json<Place>> {
    let place = app.vaults.places().new_vault(&body.name)?;
    app.vaults.watch(&place);
    app.events.append("place.added", Some(&place.id), json!({ "kind": "vault", "name": place.name }))?;
    Ok(Json(place))
}

#[derive(Deserialize, ToSchema)]
pub struct VaultImported {
    /// The Obsidian vault's whole path.
    pub from: String,
    /// The new vault's name. Left out: the vault's own folder's name.
    #[serde(default)]
    pub name: Option<String>,
    /// Kept in step with it afterwards, both ways.
    #[serde(default)]
    pub keep_in_step: bool,
}

#[derive(Serialize, ToSchema)]
pub struct Imported {
    pub place: Place,
    /// How many files were copied.
    pub files: usize,
}

/// Imports an Obsidian vault: copied into a new vault in Demido's folder, without its settings and trash; and, when
/// asked, kept in step with it from then on.
#[utoipa::path(post, path = "/api/v1/places/import", tag = "files", request_body = VaultImported, responses((status = 200, body = Imported), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn vault_import(State(app): State<App>, Json(body): Json<VaultImported>) -> Result<Json<Imported>> {
    let from = PathBuf::from(body.from.trim()).canonicalize().map_err(|_| Error::NotFound(format!("There is no folder \"{}\".", body.from.trim())))?;
    if !from.is_dir() {
        return Err(Error::Invalid(format!("\"{}\" is not a folder.", from.display())));
    }
    if !app.vaults.places().outside_demido(&from) {
        return Err(Error::Invalid("That is in Demido's own folder.".into()));
    }
    let name = body.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into()));
    let place = app.vaults.places().new_vault(&name)?;
    let (to, source) = (PathBuf::from(&place.path), from.clone());
    let files = blocking(move || crate::vaults::sync::copy_vault(&source, &to)).await?;
    let place = if body.keep_in_step {
        let place = app.vaults.places().keep_in_step(&place.id, Some(&from.display().to_string()))?;
        let (vaults, p) = (app.vaults.clone(), place.clone());
        blocking(move || vaults.stepped_already(&p)).await?;
        place
    } else {
        place
    };
    app.vaults.watch(&place);
    app.events.append("place.added", Some(&place.id), json!({ "kind": "vault", "name": place.name, "imported": files, "keep_in_step": body.keep_in_step }))?;
    Ok(Json(Imported { place, files }))
}

#[derive(Deserialize, ToSchema)]
pub struct PlaceChanged {
    #[serde(default)]
    pub name: Option<String>,
    /// An Obsidian vault to keep this vault in step with, both ways; empty to stop. Left out: as it is.
    #[serde(default)]
    pub keep_in_step: Option<String>,
}

/// Renames a place (what Files calls it), or keeps a vault in step with an Obsidian vault elsewhere, or stops.
/// Kept in step anew, a first pass is made at once: what is on one side only is copied, what differs kept as both.
#[utoipa::path(patch, path = "/api/v1/places/{id}", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = PlaceChanged, responses((status = 200, body = Place), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<PlaceChanged>) -> Result<Json<Place>> {
    let mut place = app.vaults.places().get(&id)?;
    if let Some(name) = &body.name {
        place = app.vaults.places().rename(&id, name)?;
    }
    if let Some(with) = &body.keep_in_step {
        let with = with.trim();
        place = app.vaults.places().keep_in_step(&id, (!with.is_empty()).then_some(with))?;
        app.vaults.watch(&place);
        if place.keep_in_step.is_some() {
            let (vaults, p) = (app.vaults.clone(), place.clone());
            blocking(move || vaults.step(&p, None).map(|_| ())).await?;
        }
    }
    Ok(Json(place))
}

/// Forgets a place: Files no longer shows it. Nothing in it is touched.
#[utoipa::path(delete, path = "/api/v1/places/{id}", tag = "files", params(("id" = String, Path, description = "The place's id")), responses((status = 200, body = Place), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_forget(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Place>> {
    let place = app.vaults.places().forget(&id)?;
    app.vaults.unwatch(&id);
    app.events.append("place.forgotten", Some(&id), json!({ "name": place.name }))?;
    Ok(Json(place))
}

/// Keeps a vault in step now, every file: for when changes were made while Demido was not running.
#[utoipa::path(post, path = "/api/v1/places/{id}/step", tag = "files", params(("id" = String, Path, description = "The vault's id")), responses((status = 200, body = crate::vaults::sync::Stepped), (status = 404, body = Problem)))]
pub async fn place_step(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::vaults::sync::Stepped>> {
    let place = app.vaults.places().get(&id)?;
    let vaults = app.vaults.clone();
    Ok(Json(blocking(move || vaults.step(&place, None)).await?))
}

/* ───────── what is in a place ───────── */

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PlaceQuery {
    /// A path inside the place, with `/`. Left out: the place itself.
    #[serde(default)]
    pub path: String,
    /// Files and folders whose names start with a dot too.
    #[serde(default)]
    pub hidden: bool,
}

/// What is in a folder of a place: folders first, then files. Watched for a minute after, so that the window hears
/// of what changes in it.
#[utoipa::path(get, path = "/api/v1/places/{id}/files", tag = "files", params(("id" = String, Path, description = "The place's id"), PlaceQuery), responses((status = 200, body = crate::folder::Listing), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_files(State(app): State<App>, Path(id): Path<String>, Query(q): Query<PlaceQuery>) -> Result<Json<crate::folder::Listing>> {
    let (_, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    let (app2, root2) = (app.clone(), root.clone());
    let mut listing = blocking(move || crate::folder::list(&root2, &q.path)).await?;
    let base = PathBuf::from(&listing.folder);
    listing.entries.retain(|e| (q.hidden || !e.name.starts_with('.')) && app2.vaults.places().outside_demido(&base.join(&e.path)));
    app.vaults.looked_at(&base.join(&listing.path));
    Ok(Json(listing))
}

/// A file of a place, to look at: as a session's folder's are sent.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/content", tag = "files", params(("id" = String, Path, description = "The place's id"), PlaceQuery), responses((status = 200, description = "The file"), (status = 206, description = "Part of the file"), (status = 404, body = Problem)))]
pub async fn place_file(State(app): State<App>, Path(id): Path<String>, Query(q): Query<PlaceQuery>, headers: HeaderMap) -> Result<Response> {
    let (_, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    file_sent(root, q.path, &headers).await
}

/// Saves a text file of a place, over the version that was opened (`If-Match`), as a session's folder's are.
#[utoipa::path(put, path = "/api/v1/places/{id}/files/content", tag = "files", params(("id" = String, Path, description = "The place's id"), PlaceQuery, ("If-Match" = String, Header, description = "The version this replaces, or `*`")), request_body(content = String, content_type = "text/plain"), responses((status = 200, body = crate::folder::Saved), (status = 412, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_save(State(app): State<App>, Path(id): Path<String>, Query(q): Query<PlaceQuery>, headers: HeaderMap, text: axum::body::Bytes) -> Result<Response> {
    let Some(replaces) = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()).map(str::to_string) else {
        return Err(Error::Invalid("Say which version of the file this replaces, with If-Match.".into()));
    };
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    let saved = blocking(move || crate::folder::save(&root, &q.path, &text, &replaces)).await?;
    changed(&app, &place, std::slice::from_ref(&saved.path));
    Ok(([(header::ETAG, saved.version.clone())], Json(saved)).into_response())
}

/// What is different between a text file of a place and the person's edit of it, before they choose which to keep.
#[utoipa::path(post, path = "/api/v1/places/{id}/files/compare", tag = "files", params(("id" = String, Path, description = "The place's id"), PlaceQuery), request_body(content = String, content_type = "text/plain"), responses((status = 200, body = crate::folder::Compared)))]
pub async fn place_file_compare(State(app): State<App>, Path(id): Path<String>, Query(q): Query<PlaceQuery>, mine: axum::body::Bytes) -> Result<Json<crate::folder::Compared>> {
    let (_, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    Ok(Json(blocking(move || crate::folder::compare(&root, &q.path, &mine)).await?))
}

/// Makes a file in a place, never over one that is there (409); the folders on the way are made.
#[utoipa::path(post, path = "/api/v1/places/{id}/files", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = NewFile, responses((status = 200, body = crate::folder::Entry), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewFile>) -> Result<Json<crate::folder::Entry>> {
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &body.path)?;
    let made = blocking(move || crate::folder::put(&root, &body.path, body.text.as_bytes(), false)).await?;
    changed(&app, &place, std::slice::from_ref(&made.path));
    Ok(Json(made))
}

#[derive(Deserialize, ToSchema)]
pub struct NewFolder {
    pub path: String,
}

/// Makes a folder in a place, and the folders on the way.
#[utoipa::path(post, path = "/api/v1/places/{id}/folders", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = NewFolder, responses((status = 200, body = crate::folder::Entry), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_folder_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewFolder>) -> Result<Json<crate::folder::Entry>> {
    let (place, root) = place_root(&app, &id)?;
    let path = body.path.trim().trim_matches('/').to_string();
    if path.is_empty() {
        return Err(Error::Invalid("Name the folder.".into()));
    }
    guarded(&app, &root, &path)?;
    let dir = crate::tools::files::inside(&root, &path).map_err(|why| Error::Invalid(format!("{why}.")))?;
    if dir.exists() {
        return Err(Error::Busy(format!("There is a \"{path}\" there already.")));
    }
    std::fs::create_dir_all(&dir)?;
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    changed(&app, &place, std::slice::from_ref(&path));
    Ok(Json(crate::folder::Entry { name, path, kind: "folder".into(), shown_as: None, size: 0, modified: Some(now_ms()) }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct UploadQuery {
    /// Where the file goes in the place, with its name.
    pub path: String,
    /// Over a file of that name, if there is one. Left out: never (409).
    #[serde(default)]
    pub replace: bool,
}

/// Puts a file into a place, as given (a file dropped into the window): any kind, up to 512 MB.
#[utoipa::path(put, path = "/api/v1/places/{id}/files/upload", tag = "files", params(("id" = String, Path, description = "The place's id"), UploadQuery), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = crate::folder::Entry), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_upload(State(app): State<App>, Path(id): Path<String>, Query(q): Query<UploadQuery>, bytes: axum::body::Bytes) -> Result<Json<crate::folder::Entry>> {
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    let made = blocking(move || crate::folder::put(&root, &q.path, &bytes, q.replace)).await?;
    changed(&app, &place, std::slice::from_ref(&made.path));
    Ok(Json(made))
}

/// Deletes a file or a folder of a place: kept for 30 days to be put back, or, `for_good`, with nothing kept.
#[utoipa::path(delete, path = "/api/v1/places/{id}/files", tag = "files", params(("id" = String, Path, description = "The place's id"), DeleteQuery), responses((status = 200, body = crate::folder::Deleted), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_delete(State(app): State<App>, Path(id): Path<String>, Query(q): Query<DeleteQuery>) -> Result<Json<crate::folder::Deleted>> {
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    let kept_in = app.vaults.kept_in(&place.id);
    let gone = blocking(move || crate::folder::delete(&root, &q.path, &kept_in, q.for_good)).await?;
    changed(&app, &place, std::slice::from_ref(&gone.path));
    Ok(Json(gone))
}

/// What was deleted from a place and is still kept, the most recent first.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/deleted", tag = "files", params(("id" = String, Path, description = "The place's id")), responses((status = 200, body = Vec<crate::folder::Deleted>)))]
pub async fn place_files_deleted(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::folder::Deleted>>> {
    let (place, _) = place_root(&app, &id)?;
    let kept_in = app.vaults.kept_in(&place.id);
    Ok(Json(blocking(move || crate::folder::deleted(&kept_in)).await?))
}

/// Puts a deleted file or folder back where it was; never over one that is there now (409).
#[utoipa::path(post, path = "/api/v1/places/{id}/files/deleted/{deleted}/put-back", tag = "files", params(("id" = String, Path, description = "The place's id"), ("deleted" = String, Path, description = "The deleted file's id")), responses((status = 200, body = crate::folder::Entry), (status = 409, body = Problem)))]
pub async fn place_file_put_back(State(app): State<App>, Path((id, deleted)): Path<(String, String)>) -> Result<Json<crate::folder::Entry>> {
    let (place, root) = place_root(&app, &id)?;
    let kept_in = app.vaults.kept_in(&place.id);
    let back = blocking(move || crate::folder::put_back(&root, &kept_in, &deleted)).await?;
    changed(&app, &place, std::slice::from_ref(&back.path));
    Ok(Json(back))
}

#[derive(Deserialize, ToSchema)]
pub struct Moved {
    /// What is moved, from its place.
    pub from: String,
    /// The place it goes to: this one when left out.
    #[serde(default)]
    pub to_place: Option<String>,
    /// Its new path there.
    pub to: String,
    /// Copied: it stays where it was too.
    #[serde(default)]
    pub copy: bool,
    /// In a vault: the links to what moves are made to lead to its new place. Left out: as Obsidian's settings say
    /// (they are, by default).
    #[serde(default)]
    pub update_links: Option<bool>,
}

#[derive(Serialize, ToSchema)]
pub struct MovedTo {
    pub entry: crate::folder::Entry,
    /// In a vault, the links that were made to lead to its new place.
    pub links_updated: usize,
    /// The links that still lead to its old place, not updated as asked.
    pub links_left: usize,
}

/// What moving files of a vault needs: each file's old path and new one (a folder's every file).
fn moves_of(index: &index::Index, from: &str, to: &str) -> Vec<(String, String)> {
    let (from, to) = (from.trim_matches('/'), to.trim_matches('/'));
    if index.files.contains(from) {
        return vec![(from.to_string(), to.to_string())];
    }
    index.files.iter().filter_map(|f| f.strip_prefix(&format!("{from}/")).map(|rest| (f.clone(), format!("{to}/{rest}")))).collect()
}

/// Renames or moves a file or a folder within a place, or moves or copies it to another. In a vault, the links to
/// what moves are updated, as Obsidian's settings say.
#[utoipa::path(post, path = "/api/v1/places/{id}/files/move", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = Moved, responses((status = 200, body = MovedTo), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_move(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Moved>) -> Result<Json<MovedTo>> {
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &body.from)?;
    let to_place_id = body.to_place.clone().unwrap_or_else(|| id.clone());
    let (to_place, to_root) = if to_place_id == id { (place.clone(), root.clone()) } else { place_root(&app, &to_place_id)? };
    guarded(&app, &to_root, &body.to)?;
    let (from, to) = (body.from.trim().trim_matches('/').to_string(), body.to.trim().trim_matches('/').to_string());
    if from.is_empty() || to.is_empty() {
        return Err(Error::Invalid("Name what moves, and where to.".into()));
    }
    let (copy, update_links, went_from) = (body.copy, body.update_links, from.clone());
    let app2 = app.clone();
    let (place2, to_place2) = (place.clone(), to_place.clone());
    let done = blocking(move || {
        // Within one place, a rename; between two, a copy, and the first one taken away unless it is a copy.
        if to_place2.id == place2.id && !copy {
            let index = if place2.kind == "vault" { Some(app2.vaults.index(&place2)?) } else { None };
            let plan = index.as_ref().map(|i| {
                let i = i.read().unwrap_or_else(|e| e.into_inner());
                i.plan_moves(&moves_of(&i, &from, &to))
            });
            let entry = crate::folder::rename(&root, &from, &to)?;
            app2.vaults.refresh(&place2.id, &[from.clone(), to.clone()]);
            let (mut links_updated, mut links_left) = (0, 0);
            if let (Some(index), Some(plan)) = (index, plan) {
                let (edits, update) = {
                    let i = index.read().unwrap_or_else(|e| e.into_inner());
                    (i.edits_for(&plan), update_links.unwrap_or(i.settings.update_links))
                };
                for (note, edits) in edits {
                    if !update {
                        links_left += edits.len();
                        continue;
                    }
                    let text = std::fs::read_to_string(root.join(&note))?;
                    crate::folder::save(&root, &note, index::with_edits(&text, &edits).as_bytes(), "*")?;
                    app2.vaults.refresh(&place2.id, std::slice::from_ref(&note));
                    links_updated += edits.len();
                }
            }
            return Ok(MovedTo { entry, links_updated, links_left });
        }
        let source = crate::tools::files::inside(&root, &from).map_err(|why| Error::Invalid(format!("{why}.")))?;
        let target = crate::tools::files::inside(&to_root, &to).map_err(|why| Error::Invalid(format!("{why}.")))?;
        if !source.exists() {
            return Err(Error::NotFound(format!("There is no \"{from}\" in \"{}\".", place2.name)));
        }
        if target.exists() {
            return Err(Error::Busy(format!("There is a \"{to}\" in \"{}\" already.", to_place2.name)));
        }
        if target.starts_with(&source) {
            return Err(Error::Invalid(format!("\"{from}\" cannot go inside itself.")));
        }
        if source.is_dir() {
            let files = crate::vaults::sync::files_under(&source);
            std::fs::create_dir_all(&target)?;
            for f in files {
                let (a, b) = (source.join(&f), target.join(&f));
                if let Some(parent) = b.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(&a, &b)?;
            }
            if !copy {
                std::fs::remove_dir_all(&source)?;
            }
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&source, &target)?;
            if !copy {
                std::fs::remove_file(&source)?;
            }
        }
        let meta = std::fs::metadata(&target)?;
        let entry = crate::folder::Entry {
            name: target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: to.clone(),
            kind: if meta.is_dir() { "folder" } else { "file" }.into(),
            shown_as: (!meta.is_dir()).then(|| crate::folder::kind_of(&target).word().to_string()),
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64),
        };
        Ok(MovedTo { entry, links_updated: 0, links_left: 0 })
    })
    .await?;
    if to_place.id == place.id {
        changed(&app, &place, &[went_from, done.entry.path.clone()]);
    } else {
        changed(&app, &place, &[went_from]);
        changed(&app, &to_place, std::slice::from_ref(&done.entry.path));
    }
    Ok(Json(done))
}

/* ───────── a vault's notes ───────── */

#[derive(Serialize, ToSchema)]
pub struct NotesListed {
    pub notes: Vec<index::Summary>,
    /// Obsidian's settings for the vault, as Demido follows them.
    pub settings: index::Settings,
    /// Every file that is not a note, by path: what a note may link to or embed.
    pub files: Vec<String>,
}

fn vault_of(app: &App, id: &str) -> Result<(Place, std::sync::Arc<std::sync::RwLock<index::Index>>)> {
    let place = app.vaults.places().get(id)?;
    let index = app.vaults.index(&place)?;
    Ok((place, index))
}

/// A vault's notes.
#[utoipa::path(get, path = "/api/v1/places/{id}/notes", tag = "files", params(("id" = String, Path, description = "The vault's id")), responses((status = 200, body = NotesListed), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn notes_list(State(app): State<App>, Path(id): Path<String>) -> Result<Json<NotesListed>> {
    Ok(Json(
        blocking(move || {
            let (_, index) = vault_of(&app, &id)?;
            let i = index.read().unwrap_or_else(|e| e.into_inner());
            Ok(NotesListed { notes: i.summaries(), settings: i.settings.clone(), files: i.files.iter().filter(|f| !f.to_lowercase().ends_with(".md")).cloned().collect() })
        })
        .await?,
    ))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct NoteQuery {
    /// The note's path in the vault.
    pub path: String,
}

/// A note, whole: its properties, headings, links (each with where it leads), the notes that link to it, and those
/// that name it without linking.
#[utoipa::path(get, path = "/api/v1/places/{id}/notes/note", tag = "files", params(("id" = String, Path, description = "The vault's id"), NoteQuery), responses((status = 200, body = index::Shown), (status = 404, body = Problem)))]
pub async fn note_shown(State(app): State<App>, Path(id): Path<String>, Query(q): Query<NoteQuery>) -> Result<Json<index::Shown>> {
    Ok(Json(
        blocking(move || {
            let (_, index) = vault_of(&app, &id)?;
            let i = index.read().unwrap_or_else(|e| e.into_inner());
            i.shown(q.path.trim_matches('/')).ok_or_else(|| Error::NotFound(format!("There is no note \"{}\" in the vault.", q.path)))
        })
        .await?,
    ))
}

/// The vault as a graph: its notes, the files they link to, and the notes linked to that are not there yet.
#[utoipa::path(get, path = "/api/v1/places/{id}/notes/graph", tag = "files", params(("id" = String, Path, description = "The vault's id")), responses((status = 200, body = index::Graph)))]
pub async fn notes_graph(State(app): State<App>, Path(id): Path<String>) -> Result<Json<index::Graph>> {
    Ok(Json(
        blocking(move || {
            let (_, index) = vault_of(&app, &id)?;
            let graph = index.read().unwrap_or_else(|e| e.into_inner()).graph();
            Ok(graph)
        })
        .await?,
    ))
}

/// Every tag of the vault, with how many notes have it.
#[utoipa::path(get, path = "/api/v1/places/{id}/notes/tags", tag = "files", params(("id" = String, Path, description = "The vault's id")), responses((status = 200, body = Vec<index::TagCount>)))]
pub async fn notes_tags(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<index::TagCount>>> {
    Ok(Json(
        blocking(move || {
            let (_, index) = vault_of(&app, &id)?;
            let tags = index.read().unwrap_or_else(|e| e.into_inner()).tags();
            Ok(tags)
        })
        .await?,
    ))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct NotesSearch {
    /// Words, `"a phrase"`, `-word`, `tag:a`, `path:a`, `file:a`.
    pub q: String,
    /// At most this many notes. Left out: 50.
    #[serde(default)]
    pub most: Option<usize>,
}

/// The notes that match a search, the best first, each with its matching lines.
#[utoipa::path(get, path = "/api/v1/places/{id}/notes/search", tag = "files", params(("id" = String, Path, description = "The vault's id"), NotesSearch), responses((status = 200, body = Vec<index::Found>)))]
pub async fn notes_search(State(app): State<App>, Path(id): Path<String>, Query(q): Query<NotesSearch>) -> Result<Json<Vec<index::Found>>> {
    Ok(Json(
        blocking(move || {
            let (_, index) = vault_of(&app, &id)?;
            let found = index.read().unwrap_or_else(|e| e.into_inner()).search(&q.q, q.most.unwrap_or(50).min(500));
            Ok(found)
        })
        .await?,
    ))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkQuery {
    /// The link as written: `Name`, `Folder/Name`, `Name.md`, `a.png`.
    pub link: String,
    /// The note it is written in.
    #[serde(default)]
    pub from: String,
}

#[derive(Serialize, ToSchema)]
pub struct Resolved {
    /// The file it leads to; none when there is none yet.
    pub to: Option<String>,
    /// Where the note would be made if it is followed now.
    pub would_be: String,
}

/// Where a link leads, from a note.
#[utoipa::path(get, path = "/api/v1/places/{id}/notes/resolve", tag = "files", params(("id" = String, Path, description = "The vault's id"), LinkQuery), responses((status = 200, body = Resolved)))]
pub async fn note_resolve(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkQuery>) -> Result<Json<Resolved>> {
    Ok(Json(
        blocking(move || {
            let (_, index) = vault_of(&app, &id)?;
            let i = index.read().unwrap_or_else(|e| e.into_inner());
            let (target, _, _) = crate::vaults::markdown::split_target(&q.link);
            Ok(Resolved { to: i.resolve(&target, &q.from), would_be: i.would_be(&target, &q.from) })
        })
        .await?,
    ))
}
