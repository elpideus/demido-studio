//! What is in the places of Files (DECISIONS I8, I53 to I60): listed, opened, written, moved, looked for, packed.
//!
//! Every path is one inside a place, as a listing gives it, and is checked as a session's folder's are (`folder.rs`); none
//! reaches into Demido's own folder (`folder/site.rs`).

use std::time::{Duration, SystemTime};

use super::places::{blocking, changed, place_root, site_of};
use super::*;
use crate::folder::bring::{self, Rule};
use crate::folder::site::{At, Site, Sites};
use crate::folder::undo::{Step, Touched};
use crate::folder::work::{Going, Held};
use crate::folder::{lists, order, outside, pack, search, small, undo};
use crate::places::Place;

/// The places a piece of work is about.
fn sites_of<'a>(app: &App, ids: impl IntoIterator<Item = &'a str>) -> Result<Sites> {
    let mut all = Sites::new();
    for id in ids {
        if !all.contains_key(id) {
            all.insert(id.to_string(), site_of(app, id)?);
        }
    }
    Ok(all)
}

fn told(app: &App, sites: &Sites, touched: &Touched) {
    for (id, paths) in touched {
        if let Some(site) = sites.get(id) {
            changed(app, &site.place, paths);
        }
    }
}

fn guarded(app: &App, root: &std::path::Path, path: &str) -> Result<()> {
    super::places::guarded(app, root, path)
}

/* ───────── a folder, and one thing in it ───────── */

#[derive(Deserialize, utoipa::IntoParams)]
pub struct FolderAsked {
    /// A path inside the place, with `/`. Left out: the place itself.
    #[serde(default)]
    pub path: String,
    /// Files and folders whose names start with a dot too. Left out: a place hides them, a session's folder does not.
    #[serde(default)]
    pub hidden: Option<bool>,
    /// `name`, `changed`, `size` or `kind`. Folders come first either way.
    #[serde(default)]
    pub by: order::By,
    /// The last first.
    #[serde(default)]
    pub down: bool,
    /// The first of those that are given: for the next part of a large folder, with `mark`.
    #[serde(default)]
    pub from: usize,
    /// How many are given: 2,000 when left out, 20,000 at most.
    #[serde(default)]
    pub most: Option<usize>,
    /// The `mark` of the listing the window has. Unchanged, the answer is `same`, without entries.
    #[serde(default)]
    pub mark: Option<String>,
}

/// What is in a folder of a place, in the order asked for: folders first, then files. All of a folder of thousands comes
/// in parts, each of the same reading of it (`from` and `mark`). Watched for a minute after, so that the window hears of
/// what changes in it.
#[utoipa::path(get, path = "/api/v1/places/{id}/files", tag = "files", params(("id" = String, Path, description = "The place's id"), FolderAsked), responses((status = 200, body = crate::folder::Listing), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_files(State(app): State<App>, Path(id): Path<String>, Query(q): Query<FolderAsked>) -> Result<Json<crate::folder::Listing>> {
    let (_, root) = place_root(&app, &id)?;
    let hidden = q.hidden.unwrap_or(false);
    Ok(Json(blocking(move || listed(&app, root, q, hidden)).await?))
}

/// A folder of a place, or of a session.
pub(super) fn listed(app: &App, root: PathBuf, q: FolderAsked, hidden: bool) -> Result<crate::folder::Listing> {
    // A session may have been given a folder that lies in Demido's own: it is looked at as any other. From everywhere else
    // nothing leads in there.
    if app.vaults.places().outside_demido(&root) {
        guarded(app, &root, &q.path)?;
    }
    let real = crate::folder::real(&root, &q.path)?;
    let key = lists::Key { root: root.clone(), path: q.path.clone(), hidden, order: order::Order { by: q.by, down: q.down } };
    let most = q.most.unwrap_or(lists::PART).clamp(1, lists::MOST);
    if let Some(kept) = q.mark.as_deref().filter(|_| q.from > 0).and_then(|mark| app.vaults.lists().get(&key, mark)) {
        return Ok(kept.part(q.from, most));
    }
    // Only a folder that Demido's own lies in is looked through for it: each look costs a question to the disk.
    let careful = app.vaults.places().holds_demido(&real);
    let listing = crate::folder::list_as(&root, &q.path, hidden, key.order, |p| !careful || app.vaults.places().outside_demido(p))?;
    app.vaults.looked_at(&real);
    if q.from == 0 && q.mark.as_deref() == Some(listing.mark.as_str()) {
        return Ok(listing.unchanged());
    }
    let part = listing.part(q.from, most);
    if listing.entries.len() > most {
        app.vaults.lists().keep(key, Arc::new(listing));
    }
    Ok(part)
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PlaceQuery {
    /// A path inside the place, with `/`.
    #[serde(default)]
    pub path: String,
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

/// Something made, and the id it is undone by.
#[derive(Serialize, ToSchema)]
pub struct FileMade {
    #[serde(flatten)]
    pub entry: crate::folder::Entry,
    pub undo: Option<String>,
}

fn made(app: &App, place: &Place, entry: crate::folder::Entry) -> Json<FileMade> {
    changed(app, place, std::slice::from_ref(&entry.path));
    let undo = app.vaults.journal().note(vec![Step::Came { at: At::new(&place.id, &entry.path) }]);
    Json(FileMade { entry, undo })
}

/// Makes a file in a place, never over one that is there (409); the folders on the way are made.
#[utoipa::path(post, path = "/api/v1/places/{id}/files", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = NewFile, responses((status = 200, body = FileMade), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewFile>) -> Result<Json<FileMade>> {
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &body.path)?;
    let entry = blocking(move || crate::folder::put(&root, &body.path, body.text.as_bytes(), false)).await?;
    Ok(made(&app, &place, entry))
}

#[derive(Deserialize, ToSchema)]
pub struct NewFolder {
    pub path: String,
}

/// Makes a folder in a place, and the folders on the way.
#[utoipa::path(post, path = "/api/v1/places/{id}/folders", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = NewFolder, responses((status = 200, body = FileMade), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_folder_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewFolder>) -> Result<Json<FileMade>> {
    let (place, root) = place_root(&app, &id)?;
    guarded(&app, &root, &body.path)?;
    let entry = blocking(move || crate::folder::make_folder(&root, body.path.trim_matches('/'))).await?;
    Ok(made(&app, &place, entry))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct AboutAsked {
    #[serde(default)]
    pub path: String,
    /// All that is in a folder counted too, and what it comes to: it may take a while.
    #[serde(default)]
    pub whole: bool,
    /// A name for the counting, to stop it by.
    #[serde(default)]
    pub work: Option<String>,
}

/// One thing of a place, and what there is to say about it.
#[derive(Serialize, ToSchema)]
pub struct FileAbout {
    pub entry: crate::folder::Entry,
    /// Its whole path on the computer Demido runs on.
    pub full: String,
    /// When it was made, in milliseconds since 1970, where the disk keeps that.
    pub made: Option<i64>,
    /// For a picture.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// For a folder that was counted.
    pub counted: Option<crate::folder::Counted>,
}

/// About one file or folder of a place: a picture's size, and all that is in a folder, on asking.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/about", tag = "files", params(("id" = String, Path, description = "The place's id"), AboutAsked), responses((status = 200, body = FileAbout), (status = 404, body = Problem)))]
pub async fn place_file_about(State(app): State<App>, Path(id): Path<String>, Query(q): Query<AboutAsked>) -> Result<Json<FileAbout>> {
    let site = site_of(&app, &id)?;
    let held = begun(&app, q.work.as_deref(), "count", q.whole)?;
    let about = blocking(move || {
        site.reach(app.vaults.places(), &q.path)?;
        let entry = crate::folder::entry(&site.root, &q.path)?;
        let real = crate::folder::real_itself(&site.root, &q.path)?;
        let picture = entry.shown_as.as_deref() == Some("image");
        let size = if picture { crate::folder::open(&site.root, &q.path).ok().and_then(|o| small::dimensions(o.file)) } else { None };
        let counted = if entry.is_folder() && q.whole { Some(crate::folder::count(&site.root, &q.path, held.going())?) } else { None };
        let made = std::fs::symlink_metadata(&real).ok().and_then(|m| m.created().ok()).and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
        Ok(FileAbout { entry, full: crate::folder::as_written(&real), made, width: size.map(|s| s.0), height: size.map(|s| s.1), counted })
    });
    Ok(Json(about.await?))
}

/* ───────── small pictures ───────── */

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SmallAsked {
    pub path: String,
    /// How long its longer side should be, in points: it is made in the next of 160, 320, 640 and 1,280.
    #[serde(default)]
    pub size: Option<u32>,
}

/// A picture of a place, made small for a tile: stood as it was taken, and kept in Demido's own folder. 422 when none can be
/// made of it.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/small", tag = "files", params(("id" = String, Path, description = "The place's id"), SmallAsked), responses((status = 200, description = "A JPEG or a PNG"), (status = 304, description = "The one the browser has"), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_small(State(app): State<App>, Path(id): Path<String>, Query(q): Query<SmallAsked>, headers: HeaderMap) -> Result<Response> {
    let (_, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    let kept_in = app.vaults.places().small_pictures();
    let (which, kept) = blocking({
        let kept_in = kept_in.clone();
        move || {
            let which = small::which(&kept_in, &root, &q.path, q.size.unwrap_or(320))?;
            let kept = small::kept(&which);
            Ok((which, kept))
        }
    })
    .await?;
    let mark = which.mark.clone();
    if headers.get(header::IF_NONE_MATCH).is_some_and(|m| m.as_bytes() == mark.as_bytes()) {
        return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, mark)]).into_response());
    }
    let small = match kept {
        Some(kept) => kept?,
        None => {
            let _turn = small::TURNS.acquire().await.map_err(|e| Error::Other(e.to_string()))?;
            // Whoever waited for the same one finds it made.
            blocking(move || small::kept(&which).unwrap_or_else(|| small::made(&kept_in, &which))).await?
        }
    };
    let head = [
        (header::CONTENT_TYPE, small.content_type.to_string()),
        (header::ETAG, mark),
        // Asked again each time, and answered without the picture: whose browser it is nobody knows.
        (header::CACHE_CONTROL, "private, no-cache".to_string()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'".to_string()),
    ];
    Ok((head, small.bytes).into_response())
}

/* ───────── opened outside ───────── */

#[derive(Deserialize, ToSchema)]
pub struct OpenOutside {
    pub path: String,
    /// `open` with the program its kind opens with, `choose` which, or `show` it in the file manager.
    pub how: String,
}

/// Opens a file with another program of the computer Demido runs on, or shows it in its file manager. Only for a window on
/// that computer (403): it opens on that screen. A program or a script is shown, never started (422).
#[utoipa::path(post, path = "/api/v1/places/{id}/files/open", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = OpenOutside, responses((status = 204, description = "Opened"), (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn place_file_open(State(app): State<App>, Path(id): Path<String>, connected: Connected, headers: HeaderMap, uri: axum::http::Uri, Json(body): Json<OpenOutside>) -> Result<Response> {
    if !on_this_computer(&connected, &headers, &uri) {
        return Ok(problem(StatusCode::FORBIDDEN, "not_here", "Other programs open on the computer Demido runs on, so this works only in a window there."));
    }
    let how = match body.how.as_str() {
        "open" => outside::How::Open,
        "choose" => outside::How::Choose,
        "show" => outside::How::Show,
        _ => return Err(Error::Invalid("Say how: open, choose or show.".into())),
    };
    let (_, root) = place_root(&app, &id)?;
    guarded(&app, &root, &body.path)?;
    outside::open(&root, &body.path, how).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/* ───────── what is brought, moved and deleted ───────── */

/// Work the windows hear of, or not: something small is not worth a line.
enum Begun {
    Seen(Held),
    Unseen(Going),
}

impl Begun {
    fn going(&self) -> &Going {
        match self {
            Begun::Seen(held) => held,
            Begun::Unseen(going) => going,
        }
    }
}

fn begun(app: &App, id: Option<&str>, what: &'static str, seen: bool) -> Result<Begun> {
    if !seen && id.is_none() {
        return Ok(Begun::Unseen(Going::unseen()));
    }
    app.vaults.works().begin(id, what, &app.events).map(Begun::Seen)
}

/// What is under way with files: large copies, uploads, archives.
#[utoipa::path(get, path = "/api/v1/files/work", tag = "files", responses((status = 200, body = Vec<crate::folder::work::Now>)))]
pub async fn files_work(State(app): State<App>) -> Json<Vec<crate::folder::work::Now>> {
    Json(app.vaults.works().list())
}

/// Stops one of them: what it had done before stays, and what it was at is left as it was.
#[utoipa::path(delete, path = "/api/v1/files/work/{work}", tag = "files", params(("work" = String, Path, description = "The work's id")), responses((status = 204, description = "Told to stop"), (status = 404, body = Problem)))]
pub async fn files_work_stop(State(app): State<App>, Path(work): Path<String>) -> Result<StatusCode> {
    if app.vaults.works().stop(&work) { Ok(StatusCode::NO_CONTENT) } else { Err(Error::NotFound("That is over already.".into())) }
}

/// Moves or copies files and folders, one or many, from any places into a folder of one. When something of their names is
/// there already and the request does not say what to do with it, nothing is done and the answer lists it (`there`).
#[utoipa::path(post, path = "/api/v1/files/bring", tag = "files", request_body = bring::Wanted, responses((status = 200, body = bring::Brought), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn files_bring(State(app): State<App>, Json(body): Json<bring::Wanted>) -> Result<Json<bring::Brought>> {
    let sites = sites_of(&app, body.things.iter().map(|t| t.place.as_str()).chain([body.to_place.as_str()]))?;
    let held = begun(&app, body.work.as_deref(), if body.copy { "copy" } else { "move" }, true)?;
    blocking(move || {
        let done = bring::bring(&app.vaults, &sites, &body, held.going())?;
        told(&app, &sites, &done.touched);
        Ok(Json(done))
    })
    .await
}

/// Deletes files and folders, one or many, of any places: kept for 30 days to be put back, or, `for_good`, with nothing
/// kept.
#[utoipa::path(post, path = "/api/v1/files/delete", tag = "files", request_body = bring::ToDelete, responses((status = 200, body = bring::Gone), (status = 404, body = Problem)))]
pub async fn files_delete(State(app): State<App>, Json(body): Json<bring::ToDelete>) -> Result<Json<bring::Gone>> {
    let sites = sites_of(&app, body.things.iter().map(|t| t.place.as_str()))?;
    let held = begun(&app, body.work.as_deref(), "delete", true)?;
    blocking(move || {
        let done = bring::delete(&app.vaults, &sites, &body, held.going());
        told(&app, &sites, &done.touched);
        Ok(Json(done))
    })
    .await
}

#[derive(Deserialize, ToSchema)]
pub struct ToUndo {
    /// The `undo` ids of what was done, in the order it was done.
    pub ids: Vec<String>,
    #[serde(default)]
    pub work: Option<String>,
}

/// Undoes what was done with files: what moved goes back, what was deleted or replaced comes back, and what was new goes
/// into the bin. The answer's own `undo` does it again.
#[utoipa::path(post, path = "/api/v1/files/undo", tag = "files", request_body = ToUndo, responses((status = 200, body = undo::Undone), (status = 404, body = Problem)))]
pub async fn files_undo(State(app): State<App>, Json(body): Json<ToUndo>) -> Result<Json<undo::Undone>> {
    let held = begun(&app, body.work.as_deref(), "undo", true)?;
    blocking(move || {
        let steps = app.vaults.journal().take(&body.ids)?;
        // A place that is away takes only its own steps with it.
        let sites: Sites = undo::places_of(&steps).iter().filter_map(|id| site_of(&app, id).ok().map(|s| (id.clone(), s))).collect();
        let done = undo::undo(&app.vaults, &sites, steps, held.going());
        told(&app, &sites, &done.touched);
        Ok(Json(done))
    })
    .await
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
    #[serde(flatten)]
    pub links: undo::Links,
    /// The id it is undone by.
    pub undo: Option<String>,
}

/// Renames or moves a file or a folder within a place, or moves or copies it to another. In a vault, the links to
/// what moves are updated, as Obsidian's settings say.
#[utoipa::path(post, path = "/api/v1/places/{id}/files/move", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = Moved, responses((status = 200, body = MovedTo), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_move(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Moved>) -> Result<Json<MovedTo>> {
    let to_place = body.to_place.clone().unwrap_or_else(|| id.clone());
    let sites = sites_of(&app, [id.as_str(), to_place.as_str()])?;
    let (from, to) = (At::new(&id, &body.from), At::new(&to_place, &body.to));
    if from.path.is_empty() || to.path.is_empty() {
        return Err(Error::Invalid("Name what moves, and where to.".into()));
    }
    blocking(move || {
        let (source, target) = (crate::folder::site::site(&sites, &from.place)?, crate::folder::site::site(&sites, &to.place)?);
        source.whole(app.vaults.places(), &from.path)?;
        target.reach(app.vaults.places(), &to.path)?;
        let (going, mut links) = (Going::unseen(), undo::Links::default());
        let (entry, step) = if body.copy {
            (crate::folder::across(&source.root, &from.path, &target.root, &to.path, true, &going)?, Step::Came { at: to.clone() })
        } else {
            (undo::moved(&app.vaults, &sites, &from, &to, body.update_links, &mut links, &going)?, Step::Moved { from: from.clone(), to: to.clone(), links: body.update_links })
        };
        let mut touched = Touched::new();
        undo::touch(&mut touched, &from);
        undo::touch(&mut touched, &to);
        told(&app, &sites, &touched);
        Ok(Json(MovedTo { entry, links, undo: app.vaults.journal().note(vec![step]) }))
    })
    .await
}

#[derive(Serialize, ToSchema)]
pub struct FileGone {
    #[serde(flatten)]
    pub deleted: crate::folder::Deleted,
    /// The id it is undone by; none when nothing is kept.
    pub undo: Option<String>,
}

/// Deletes a file or a folder of a place: kept for 30 days to be put back, or, `for_good`, with nothing kept.
#[utoipa::path(delete, path = "/api/v1/places/{id}/files", tag = "files", params(("id" = String, Path, description = "The place's id"), DeleteQuery), responses((status = 200, body = FileGone), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_delete(State(app): State<App>, Path(id): Path<String>, Query(q): Query<DeleteQuery>) -> Result<Json<FileGone>> {
    let site = site_of(&app, &id)?;
    blocking(move || {
        site.whole(app.vaults.places(), &q.path)?;
        let deleted = crate::folder::delete(&site.root, &q.path, &site.kept_in, q.for_good)?;
        changed(&app, &site.place, std::slice::from_ref(&deleted.path));
        let step = deleted.kept.then(|| Step::Went { at: At::new(&site.place.id, &deleted.path), id: deleted.id.clone() });
        Ok(Json(FileGone { deleted, undo: app.vaults.journal().note(step.into_iter().collect()) }))
    })
    .await
}

/// What was deleted from a place and is still kept, the most recent first.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/deleted", tag = "files", params(("id" = String, Path, description = "The place's id")), responses((status = 200, body = Vec<crate::folder::Deleted>)))]
pub async fn place_files_deleted(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::folder::Deleted>>> {
    let site = site_of(&app, &id)?;
    Ok(Json(blocking(move || crate::folder::deleted(&site.kept_in)).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PutBackQuery {
    /// Beside what has its name now, under a name of its own.
    #[serde(default)]
    pub beside: bool,
}

/// Puts a deleted file or folder back where it was; never over one that is there now (409, or `beside` it).
#[utoipa::path(post, path = "/api/v1/places/{id}/files/deleted/{deleted}/put-back", tag = "files", params(("id" = String, Path, description = "The place's id"), ("deleted" = String, Path, description = "The deleted file's id"), PutBackQuery), responses((status = 200, body = FileMade), (status = 409, body = Problem)))]
pub async fn place_file_put_back(State(app): State<App>, Path((id, deleted)): Path<(String, String)>, Query(q): Query<PutBackQuery>) -> Result<Json<FileMade>> {
    let site = site_of(&app, &id)?;
    let place = site.place.clone();
    let back = blocking(move || crate::folder::put_back(&site.root, &site.kept_in, &deleted, q.beside)).await?;
    Ok(made(&app, &place, back))
}

/// Lets one deleted thing go for good, before its 30 days are over.
#[utoipa::path(delete, path = "/api/v1/places/{id}/files/deleted/{deleted}", tag = "files", params(("id" = String, Path, description = "The place's id"), ("deleted" = String, Path, description = "The deleted file's id")), responses((status = 204, description = "Gone"), (status = 404, body = Problem)))]
pub async fn place_file_let_go(State(app): State<App>, Path((id, deleted)): Path<(String, String)>) -> Result<StatusCode> {
    let site = site_of(&app, &id)?;
    blocking(move || crate::folder::let_go(&site.kept_in, Some(&deleted))).await?;
    changed(&app, &site_of(&app, &id)?.place, &[]);
    Ok(StatusCode::NO_CONTENT)
}

/// Empties a place's bin: all that was deleted from it goes for good.
#[utoipa::path(delete, path = "/api/v1/places/{id}/files/deleted", tag = "files", params(("id" = String, Path, description = "The place's id")), responses((status = 204, description = "Empty"), (status = 404, body = Problem)))]
pub async fn place_files_let_go(State(app): State<App>, Path(id): Path<String>) -> Result<StatusCode> {
    let site = site_of(&app, &id)?;
    let place = site.place.clone();
    blocking(move || crate::folder::let_go(&site.kept_in, None)).await?;
    changed(&app, &place, &[]);
    Ok(StatusCode::NO_CONTENT)
}

/* ───────── uploads ───────── */

#[derive(Deserialize, ToSchema)]
pub struct AreThere {
    pub paths: Vec<String>,
}

/// Which of these paths something has already: asked before files are uploaded to them.
#[utoipa::path(post, path = "/api/v1/places/{id}/files/there", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = AreThere, responses((status = 200, body = Vec<crate::folder::Entry>), (status = 404, body = Problem)))]
pub async fn place_files_there(State(app): State<App>, Path(id): Path<String>, Json(body): Json<AreThere>) -> Result<Json<Vec<crate::folder::Entry>>> {
    let site = site_of(&app, &id)?;
    let there = blocking(move || {
        let mut out = Vec::new();
        for path in body.paths.iter().take(20_000) {
            site.reach(app.vaults.places(), path)?;
            out.extend(crate::folder::there(&site.root, path)?);
        }
        Ok(out)
    });
    Ok(Json(there.await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct UploadAsked {
    /// Where the file goes in the place, with its name.
    pub path: String,
    /// What to do when something has that name: `replace` (the old one goes into the bin), `both`, `skip`. Left out: nothing
    /// is written (409).
    #[serde(default)]
    pub there: Rule,
    /// The same as `there=replace`.
    #[serde(default)]
    pub replace: bool,
    /// When it last changed where it comes from, in milliseconds since 1970: it keeps that.
    #[serde(default)]
    pub changed: Option<u64>,
    /// A name for this upload, to stop it by.
    #[serde(default)]
    pub work: Option<String>,
    /// An id to undo it by: what is uploaded under the same one is undone together.
    #[serde(default)]
    pub undo: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = PlaceUploaded)]
pub struct Uploaded {
    /// None when it was skipped.
    pub entry: Option<crate::folder::Entry>,
    pub undo: Option<String>,
}

/// Puts a file into a place as it is sent, of any kind and any size: written beside its place as it comes, and there under
/// its name only once it is whole. Stopped, or broken off, nothing of it is left.
#[utoipa::path(put, path = "/api/v1/places/{id}/files/upload", tag = "files", params(("id" = String, Path, description = "The place's id"), UploadAsked), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = Uploaded), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_file_upload(State(app): State<App>, Path(id): Path<String>, Query(q): Query<UploadAsked>, headers: HeaderMap, body: axum::body::Body) -> Result<Json<Uploaded>> {
    use tokio::io::AsyncWriteExt;
    let site = site_of(&app, &id)?;
    let rule = if q.replace { Rule::Replace } else { q.there };
    let held = begun(&app, q.work.as_deref(), "upload", true)?;
    let going = held.going();
    let (mut arriving, site) = {
        let (app, path) = (app.clone(), q.path.clone());
        blocking(move || {
            site.reach(app.vaults.places(), &path)?;
            if rule == Rule::Ask && crate::folder::is_there(&site.root, &path)? {
                return Err(Error::Busy(format!("There is a \"{}\" there already.", crate::folder::named::for_the_eye(&path))));
            }
            Ok((crate::folder::Arriving::at(&site.root, &path)?, site))
        })
        .await?
    };
    going.at(q.path.rsplit('/').next().unwrap_or(&q.path));
    going.of_things(1);
    let all: Option<u64> = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    going.expect(all.unwrap_or(0));
    if let (Some(all), Some(free)) = (all, crate::system::free_bytes(&site.root))
        && all > free
    {
        return Err(Error::Invalid(format!("There is not enough room on the disk: it holds {}, and {} are free.", crate::tools::files::sized(all), crate::tools::files::sized(free))));
    }
    let mut file = tokio::fs::File::from_std(arriving.file().ok_or_else(|| Error::Other("the upload has no file".into()))?);
    let mut parts = body.into_data_stream();
    let mut arrived = 0;
    while let Some(part) = parts.next().await {
        let part = part.map_err(|e| Error::Net(crate::refused::logged("The upload broke off, so nothing of it was kept. Try again.", &e)))?;
        file.write_all(&part).await?;
        arrived += part.len() as u64;
        going.step(part.len() as u64).map_err(|_| Error::Stopped("The upload was stopped, and nothing of it was kept.".into()))?;
    }
    if all.is_some_and(|all| all != arrived) {
        return Err(Error::Net("The upload broke off, so nothing of it was kept. Try again.".into()));
    }
    file.flush().await?;
    drop(file.into_std().await);
    let changed_at = q.changed.map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
    let vaults = app.vaults.clone();
    let (entry, undo, place) = blocking(move || {
        let (entry, undo) = bring::arrived(&vaults, &site, arriving, rule, changed_at, q.undo.as_deref().filter(|id| !id.is_empty() && id.len() <= 64))?;
        Ok((entry, undo, site.place))
    })
    .await?;
    if let Some(entry) = &entry {
        changed(&app, &place, std::slice::from_ref(&entry.path));
    }
    Ok(Json(Uploaded { entry, undo }))
}

/* ───────── looked for ───────── */

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SearchAsked {
    /// The folder it is looked for in, and all below it.
    #[serde(default)]
    pub path: String,
    /// Words, `"a phrase"`, and `-word` for one it must not have.
    pub q: String,
    /// What is written in files too, not only their names.
    #[serde(default)]
    pub inside: bool,
    #[serde(default)]
    pub hidden: bool,
    /// Up to a quarter of an hour, and not a minute.
    #[serde(default)]
    pub longer: bool,
}

/// Looks for files by their names, and by what is written in them. The answer comes as it is found, one JSON to a line
/// (`application/x-ndjson`), and ends with `over`. Closing the connection stops the search.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/search", tag = "files", params(("id" = String, Path, description = "The place's id"), SearchAsked), responses((status = 200, body = search::Says, content_type = "application/x-ndjson"), (status = 404, body = Problem)))]
pub async fn place_files_search(State(app): State<App>, Path(id): Path<String>, Query(q): Query<SearchAsked>) -> Result<Response> {
    let site = site_of(&app, &id)?;
    site.reach(app.vaults.places(), &q.path)?;
    let (told, heard) = tokio::sync::mpsc::channel::<std::result::Result<axum::body::Bytes, Infallible>>(64);
    tokio::task::spawn_blocking(move || {
        let (web, now) = (app.chat.web(), tokio::runtime::Handle::current());
        // Each PDF is read by a program of its own, and one that is long at it is not worth the wait.
        let pdf = |bytes: Vec<u8>| now.block_on(async { tokio::time::timeout(Duration::from_secs(10), web.pdf_text(bytes)).await.ok().and_then(|t| t.ok()) });
        let asked = search::Asked { query: &q.q, inside: q.inside, hidden: q.hidden, most: if q.longer { search::LONGER } else { search::FOR }, pdf: &pdf };
        let places = app.vaults.places();
        let careful = crate::folder::real(&site.root, &q.path).is_ok_and(|real| places.holds_demido(&real));
        let say = |says: search::Says| {
            serde_json::to_vec(&says).is_ok_and(|mut line| {
                line.push(b'\n');
                told.blocking_send(Ok(line.into())).is_ok()
            })
        };
        if let Err(e) = search::search(&site.root, &q.path, &asked, |p| !careful || places.outside_demido(p), say) {
            tracing::info!("A search in a folder ended: {e}");
        }
    });
    let body = axum::body::Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(heard));
    Ok(([(header::CONTENT_TYPE, "application/x-ndjson"), (header::CACHE_CONTROL, "no-store")], body).into_response())
}

/* ───────── archives ───────── */

#[derive(Serialize, ToSchema)]
pub struct FilesPacked {
    pub entry: crate::folder::Entry,
    /// What is not in it: links, and what could not be read.
    pub left_out: Vec<String>,
    pub undo: Option<String>,
}

/// Packs files and folders into a new .zip in a folder.
#[utoipa::path(post, path = "/api/v1/files/pack", tag = "files", request_body = pack::ToPack, responses((status = 200, body = FilesPacked), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn files_pack(State(app): State<App>, Json(body): Json<pack::ToPack>) -> Result<Json<FilesPacked>> {
    let sites = sites_of(&app, body.things.iter().map(|t| t.place.as_str()).chain([body.to_place.as_str()]))?;
    let held = begun(&app, body.work.as_deref(), "pack", true)?;
    blocking(move || {
        let (entry, left_out) = pack::pack_into(app.vaults.places(), &sites, &body, held.going())?;
        let made = made(&app, &crate::folder::site::site(&sites, &body.to_place)?.place, entry).0;
        Ok(Json(FilesPacked { entry: made.entry, left_out, undo: made.undo }))
    })
    .await
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PackedAsked {
    /// What is packed: a JSON list of `{ "place", "path" }`.
    pub things: String,
}

/// Files and folders as one .zip, sent as it is made: a folder downloaded.
#[utoipa::path(get, path = "/api/v1/files/packed", tag = "files", params(PackedAsked), responses((status = 200, description = "The archive"), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn files_packed(State(app): State<App>, Query(q): Query<PackedAsked>) -> Result<Response> {
    let things: Vec<At> = serde_json::from_str(&q.things).map_err(|_| Error::Invalid("Say what to pack.".into()))?;
    let sites = sites_of(&app, things.iter().map(|t| t.place.as_str()))?;
    // Said before the first byte: after it, an answer can only break off.
    for thing in &things {
        let site = crate::folder::site::site(&sites, &thing.place)?;
        site.whole(app.vaults.places(), &thing.path)?;
        crate::folder::entry(&site.root, &thing.path)?;
    }
    let name = pack::name_for(&sites, &things);
    let (told, heard) = tokio::sync::mpsc::channel::<std::io::Result<axum::body::Bytes>>(8);
    tokio::task::spawn_blocking(move || {
        let out = Sent(told.clone());
        if let Err(e) = pack::pack_out(app.vaults.places(), &sites, &things, out, &Going::unseen()) {
            // The browser must not take what came for the whole.
            tracing::info!("A folder was not downloaded to its end: {e}");
            let _ = told.blocking_send(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
    });
    let body = axum::body::Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(heard));
    Ok(([(header::CONTENT_TYPE, "application/zip".to_string()), (header::CONTENT_DISPOSITION, attached(&name)), (header::CACHE_CONTROL, "no-store".to_string())], body).into_response())
}

/// "Save this as", with a name of any letters (RFC 6266).
fn attached(name: &str) -> String {
    format!("attachment; {}", file_called(name))
}

/// A file's name, of any letters, as what is sent of it says it.
pub(super) fn file_called(name: &str) -> String {
    let name = crate::folder::named::for_the_eye(name);
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | '%' | ';') || c == ' ' { c } else { '_' }).collect();
    format!("filename=\"{plain}\"; filename*=UTF-8''{}", percent_encoding::utf8_percent_encode(&name, percent_encoding::NON_ALPHANUMERIC))
}

/// What is written goes to whoever downloads it, as fast as they take it.
struct Sent(tokio::sync::mpsc::Sender<std::io::Result<axum::body::Bytes>>);

impl std::io::Write for Sent {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.blocking_send(Ok(axum::body::Bytes::copy_from_slice(bytes))).map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What is in an archive of a place.
#[utoipa::path(get, path = "/api/v1/places/{id}/files/archive", tag = "files", params(("id" = String, Path, description = "The place's id"), PlaceQuery), responses((status = 200, body = pack::Listed), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn place_archive(State(app): State<App>, Path(id): Path<String>, Query(q): Query<PlaceQuery>) -> Result<Json<pack::Listed>> {
    let (_, root) = place_root(&app, &id)?;
    guarded(&app, &root, &q.path)?;
    Ok(Json(blocking(move || pack::contents(&root, &q.path)).await?))
}

#[derive(Serialize, ToSchema)]
pub struct ArchiveUnpacked {
    /// The folder it was unpacked in, or the one file it held. None when it waits for its password.
    pub entry: Option<crate::folder::Entry>,
    /// What was not made: links, and names that lead out of the archive.
    pub left_out: Vec<String>,
    /// It opens with a password: `needed`, or `wrong`.
    pub password: Option<String>,
    pub undo: Option<String>,
}

/// Unpacks an archive (.zip, .tar, and .tar or one file as .gz, .bz2, .xz, .zst) in a new folder beside it. Never over
/// anything, and nothing outside that folder.
#[utoipa::path(post, path = "/api/v1/places/{id}/files/unpack", tag = "files", params(("id" = String, Path, description = "The place's id")), request_body = pack::ToUnpack, responses((status = 200, body = ArchiveUnpacked), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn place_archive_unpack(State(app): State<App>, Path(id): Path<String>, Json(body): Json<pack::ToUnpack>) -> Result<Json<ArchiveUnpacked>> {
    let site: Site = site_of(&app, &id)?;
    let held = begun(&app, body.work.as_deref(), "unpack", true)?;
    blocking(move || {
        let done = match pack::unpack(app.vaults.places(), &site, &body, held.going()) {
            Err(Error::Locked(_)) => {
                let password = if body.password.is_some() { "wrong" } else { "needed" };
                return Ok(Json(ArchiveUnpacked { entry: None, left_out: Vec::new(), password: Some(password.into()), undo: None }));
            }
            done => done?,
        };
        let made = done.entry.map(|e| made(&app, &site.place, e).0);
        let (entry, undo) = made.map_or((None, None), |m| (Some(m.entry), m.undo));
        Ok(Json(ArchiveUnpacked { entry, left_out: done.left_out, password: None, undo }))
    })
    .await
}
