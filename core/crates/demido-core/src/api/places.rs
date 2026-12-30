//! Files and vaults over the API (DECISIONS I8 to I10): the places, what is in them, and a vault's notes.
//!
//! Every path is checked as a session folder's are (`folder.rs`), and none reaches into Demido's own folder (its
//! database and keys) through a place that holds it, the person's home folder among them.

use super::*;
use crate::folder::site::Site;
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
            in_step: None,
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

/// The same with where what is deleted from it is kept: what the work on its files needs.
pub(super) fn site_of(app: &App, id: &str) -> Result<Site> {
    let (place, root) = place_root(app, id)?;
    let kept_in = app.vaults.kept_in(&place.id);
    Ok(Site { place, root, kept_in })
}

/// A path inside a place, refused if it leads into Demido's own folder.
pub(super) fn guarded(app: &App, root: &std::path::Path, path: &str) -> Result<()> {
    crate::folder::site::not_demidos(app.vaults.places(), &crate::folder::real(root, path)?)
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
    let mut bytes = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut tokio::fs::File::from_std(opened.file), &mut bytes).await?;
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
pub(super) fn changed(app: &App, place: &Place, paths: &[String]) {
    app.vaults.refresh(&place.id, paths);
    app.events.tell("place.changed", Some(&place.id), json!({ "paths": paths }));
    if let Some(session) = place.id.strip_prefix("session:") {
        let _ = app.events.append("session.file_saved", Some(session), json!({ "paths": paths, "from": "files" }));
    }
}

pub(super) use crate::aside::aside as blocking;

/* ───────── the places ───────── */

#[derive(Serialize, ToSchema)]
pub struct PlacesListed {
    /// Demido's vault first, then the vaults and the folders the person added, then each session's folder.
    pub places: Vec<Place>,
    /// The person's home folder on the computer Demido runs on, offered as a place until it is one.
    pub home: Option<String>,
    /// This window is on that computer: a file can be opened with another program of it, and shown in its file manager.
    pub here: bool,
}

/// The places of Files.
#[utoipa::path(get, path = "/api/v1/places", tag = "files", responses((status = 200, body = PlacesListed)))]
pub(super) async fn places_list(State(app): State<App>, connected: Connected, headers: HeaderMap, uri: axum::http::Uri) -> Result<Json<PlacesListed>> {
    let mut places: Vec<Place> = app.vaults.places().list()?.into_iter().map(|p| app.vaults.with_step(p)).collect();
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
                in_step: None,
            });
        }
    }
    Ok(Json(PlacesListed { places, home, here: on_this_computer(&connected, &headers, &uri) }))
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
#[schema(as = VaultImport)]
pub struct Imported {
    pub place: Place,
    /// How many files were copied.
    pub files: usize,
    /// What could not be read there, and so was not copied.
    pub left: Vec<crate::vaults::sync::Left>,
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
    let copied = blocking(move || crate::vaults::sync::copy_vault(&source, &to)).await;
    let crate::vaults::sync::Copied { files, left } = match copied {
        Ok(copied) => copied,
        Err(why) => {
            // Half a vault is not left behind: the folder was made for this import, a moment ago.
            app.vaults.places().forget(&place.id)?;
            crate::aside::remove(vec![PathBuf::from(&place.path)]).await;
            return Err(why);
        }
    };
    let place = if body.keep_in_step {
        let (vaults, id, with) = (app.vaults.clone(), place.id.clone(), from.display().to_string());
        blocking(move || {
            let place = vaults.keep_in_step(&id, Some(&with))?;
            vaults.stepped_already(&place)?;
            Ok(place)
        })
        .await?
    } else {
        place
    };
    app.vaults.watch(&place);
    app.events.append("place.added", Some(&place.id), json!({ "kind": "vault", "name": place.name, "imported": files, "keep_in_step": body.keep_in_step }))?;
    Ok(Json(Imported { place, files, left }))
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
/// Kept in step anew, a first pass is made at once: what is on one side only is copied, what differs kept as both. When
/// it stops before it is done, `in_step.held` says why.
#[utoipa::path(patch, path = "/api/v1/places/{id}", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = PlaceChanged, responses((status = 200, body = Place), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<PlaceChanged>) -> Result<Json<Place>> {
    let mut place = app.vaults.places().get(&id)?;
    if let Some(name) = &body.name {
        place = app.vaults.places().rename(&id, name)?;
    }
    if let Some(with) = &body.keep_in_step {
        let (vaults, with) = (app.vaults.clone(), with.trim().to_string());
        place = blocking(move || {
            let place = vaults.keep_in_step(&id, (!with.is_empty()).then_some(with.as_str()))?;
            vaults.watch(&place);
            vaults.step(&place, None, None)?;
            Ok(place)
        })
        .await?;
    }
    Ok(Json(app.vaults.with_step(place)))
}

/// Forgets a place: Files no longer shows it. Nothing in it is touched.
#[utoipa::path(delete, path = "/api/v1/places/{id}", tag = "files", params(("id" = String, Path, description = "The place's id")), responses((status = 200, body = Place), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_forget(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Place>> {
    let place = app.vaults.places().forget(&id)?;
    app.vaults.unwatch(&id);
    app.events.append("place.forgotten", Some(&id), json!({ "name": place.name }))?;
    Ok(Json(place))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct StepQuery {
    /// The person's yes to what keeping in step is held for: `in_step.held.go_on` of the place, as they were shown it.
    #[serde(default)]
    pub go_on: Option<String>,
}

/// Keeps a vault in step now, every file: for when changes were made while Demido was not running, or (`go_on`) with the
/// person's yes to what it is held for. A pass that is held is a 409 with the reason in words; the place's
/// `in_step.held` has it in parts. When more would be deleted by now than the person was shown, it is held again.
#[utoipa::path(post, path = "/api/v1/places/{id}/step", tag = "files", params(("id" = String, Path, description = "The vault's id"), StepQuery), responses((status = 200, body = crate::vaults::sync::Stepped), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn place_step(State(app): State<App>, Path(id): Path<String>, Query(q): Query<StepQuery>) -> Result<Json<crate::vaults::sync::Stepped>> {
    let place = app.vaults.places().get(&id)?;
    let vaults = app.vaults.clone();
    let done = blocking(move || vaults.step(&place, None, q.go_on.as_deref())).await?;
    match done.held {
        Some(held) => Err(Error::Busy(held.message)),
        None => Ok(Json(done)),
    }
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
