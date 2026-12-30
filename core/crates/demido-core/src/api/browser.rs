//! What a browser keeps and does for the person, over the API (DECISIONS Z28 to Z33): bookmarks, the pages they were on,
//! the sites' pictures, a page as a PDF or a picture, and what a site has kept. The browser itself, its sets of sign-ins
//! and its tabs are in `api.rs`.

use super::places::blocking;
use super::*;
use crate::browser::kept::{Bookmark, BookmarkChange, Forget, Kept, NewBookmark, Visited, WindowKept};
use crate::browser::paper::Paper;
use crate::browser::site::Site;
use crate::browser::{bookmark_file, journal::PageLog};

fn kept(app: &App) -> Result<Arc<Kept>> {
    app.browser.kept().cloned().ok_or_else(|| Error::NotFound("Nothing is kept of the browser here.".into()))
}

/// A file to save under its name, whatever it is: nothing in it runs as a page of Demido's.
fn to_save(name: &str, kind: &str, bytes: Vec<u8>) -> axum::http::response::Builder {
    let encoded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_LENGTH, bytes.len())
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}"))
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "sandbox; default-src 'none'")
        .header(header::CACHE_CONTROL, "no-store")
}

fn sent(response: axum::http::response::Builder, bytes: Vec<u8>) -> Result<Response> {
    response.body(axum::body::Body::from(bytes)).map_err(|e| Error::Other(e.to_string()))
}

/// The person's bookmarks and their folders, each folder's own in their order.
#[utoipa::path(get, path = "/api/v1/browser/bookmarks", tag = "browser", responses((status = 200, body = Vec<Bookmark>)))]
pub(super) async fn bookmarks_list(State(app): State<App>) -> Result<Json<Vec<Bookmark>>> {
    let kept = kept(&app)?;
    Ok(Json(blocking(move || kept.bookmarks()).await?))
}

/// Keeps a page as a bookmark, or makes a folder for them. A page that is one already stays as it is.
#[utoipa::path(post, path = "/api/v1/browser/bookmarks", tag = "browser", request_body = NewBookmark, responses((status = 200, body = Bookmark), (status = 422, body = Problem)))]
pub(super) async fn bookmark_add(State(app): State<App>, Json(body): Json<NewBookmark>) -> Result<Json<Bookmark>> {
    let kept = kept(&app)?;
    Ok(Json(blocking(move || kept.add(&body)).await?))
}

/// Renames a bookmark or a folder, gives it another address, or moves it: into a folder, or before another.
#[utoipa::path(patch, path = "/api/v1/browser/bookmarks/{id}", tag = "browser", params(("id" = String, Path, description = "The bookmark's id")), request_body = BookmarkChange, responses((status = 200, body = Bookmark), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn bookmark_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<BookmarkChange>) -> Result<Json<Bookmark>> {
    let kept = kept(&app)?;
    Ok(Json(blocking(move || kept.change(&id, &body)).await?))
}

/// Takes a bookmark off, or a folder with all that is in it.
#[utoipa::path(delete, path = "/api/v1/browser/bookmarks/{id}", tag = "browser", params(("id" = String, Path, description = "The bookmark's id")), responses((status = 200, body = bool), (status = 404, body = Problem)))]
pub(super) async fn bookmark_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    let kept = kept(&app)?;
    blocking(move || kept.remove(&id)).await?;
    Ok(Json(true))
}

/// Every bookmark as the file other browsers take in (HTML, as they all write it).
#[utoipa::path(get, path = "/api/v1/browser/bookmarks/file", tag = "browser", responses((status = 200, description = "The file", content_type = "text/html")))]
pub(super) async fn bookmarks_file(State(app): State<App>) -> Result<Response> {
    let kept = kept(&app)?;
    let bytes = blocking(move || Ok(bookmark_file::write(&kept.bookmarks()?).into_bytes())).await?;
    sent(to_save("Bookmarks.html", "text/html; charset=utf-8", bytes.clone()), bytes)
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct BookmarkFile {
    /// What the file is called: the folder its bookmarks come in is named after it.
    #[serde(default)]
    name: Option<String>,
}

/// What came of a bookmark file.
#[derive(Serialize, ToSchema)]
pub(super) struct BroughtIn {
    bookmarks: usize,
    folders: usize,
    /// Lines of it that are no page of the web: a script, or a search of the browser it is from.
    left_out: usize,
}

/// Takes in a bookmark file of another browser, into a folder of its own. The body is the file. Nothing in it is run or
/// fetched, and only addresses of the web are taken.
#[utoipa::path(post, path = "/api/v1/browser/bookmarks/file", tag = "browser", params(BookmarkFile), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = BroughtIn), (status = 422, body = Problem)))]
pub(super) async fn bookmarks_bring_in(State(app): State<App>, Query(q): Query<BookmarkFile>, body: axum::body::Bytes) -> Result<Json<BroughtIn>> {
    let kept = kept(&app)?;
    let name = q.name.as_deref().map(|n| n.trim().trim_end_matches(".html").trim_end_matches(".htm").trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Bookmarks from a file".into());
    let came = blocking(move || {
        let (lines, left_out) = bookmark_file::read(&String::from_utf8_lossy(&body))
            .ok_or_else(|| Error::Invalid("That is no bookmark file. A browser writes one when you export its bookmarks: a page that ends in .html.".into()))?;
        let (bookmarks, folders) = kept.bring_in(&name, &lines)?;
        Ok(BroughtIn { bookmarks, folders, left_out })
    })
    .await?;
    app.events.append("browser.bookmarks_brought_in", None, json!({ "bookmarks": came.bookmarks, "folders": came.folders }))?;
    Ok(Json(came))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct HistoryQuery {
    /// Only pages they were on last before this moment, in milliseconds since 1970: for the next ones of a long list.
    #[serde(default)]
    before: Option<i64>,
    /// At most so many. Left out: 200; at most 2000.
    #[serde(default)]
    most: Option<usize>,
}

/// The pages the person was on in their own tabs, each once, the last first. None of Private, and none of a session's.
#[utoipa::path(get, path = "/api/v1/browser/history", tag = "browser", params(HistoryQuery), responses((status = 200, body = Vec<Visited>)))]
pub(super) async fn history_list(State(app): State<App>, Query(q): Query<HistoryQuery>) -> Result<Json<Vec<Visited>>> {
    let kept = kept(&app)?;
    Ok(Json(blocking(move || kept.visited(q.before, q.most.unwrap_or(200).clamp(1, 2000))).await?))
}

/// Forgets pages the person was on, for good: those of a time, of a site, one, or all of them (`all=true`). How many
/// visits that were.
#[utoipa::path(delete, path = "/api/v1/browser/history", tag = "browser", params(Forget), responses((status = 200, body = usize), (status = 422, body = Problem)))]
pub(super) async fn history_forget(State(app): State<App>, Query(q): Query<Forget>) -> Result<Json<usize>> {
    let kept = kept(&app)?;
    let gone = blocking(move || kept.forget(&q)).await?;
    // The pictures of their sites are known apart from them.
    app.browser.forget_pictures_of_sites();
    Ok(Json(gone))
}

#[derive(Serialize, ToSchema)]
pub(super) struct TakenOver {
    bookmarks: usize,
    visits: usize,
}

/// Takes over the bookmarks and the pages a window kept by itself before Demido did. Handed over twice, they come once.
#[utoipa::path(post, path = "/api/v1/browser/taken-over", tag = "browser", request_body = WindowKept, responses((status = 200, body = TakenOver)))]
pub(super) async fn taken_over(State(app): State<App>, Json(body): Json<WindowKept>) -> Result<Json<TakenOver>> {
    let kept = kept(&app)?;
    let (bookmarks, visits) = blocking(move || kept.take_over(&body)).await?;
    Ok(Json(TakenOver { bookmarks, visits }))
}

/// A site's own little picture, by its name: checked to be one, and sent as what its bytes are.
#[utoipa::path(get, path = "/api/v1/browser/icons/{id}", tag = "browser", params(("id" = String, Path, description = "The picture's name")), responses((status = 200, description = "The picture"), (status = 404, body = Problem)))]
pub(super) async fn icon(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    let icon = app.browser.icon(&id).ok_or_else(|| Error::NotFound("There is no such picture.".into()))?;
    let response = Response::builder()
        .header(header::CONTENT_TYPE, icon.kind)
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "sandbox; default-src 'none'")
        // Its name is of its bytes: another picture has another.
        .header(header::CACHE_CONTROL, "private, max-age=604800, immutable");
    sent(response, icon.bytes.to_vec())
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct PaperQuery {
    /// On North America's paper (Letter), rather than A4.
    #[serde(default)]
    letter: bool,
    #[serde(default)]
    landscape: bool,
    /// To be looked at and printed in place, rather than saved.
    #[serde(default)]
    shown: bool,
}

/// The page in front of a place as a PDF, as it prints itself.
#[utoipa::path(get, path = "/api/v1/browser/places/{owner}/pdf", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile"), PaperQuery), responses((status = 200, description = "The PDF", content_type = "application/pdf"), (status = 422, body = Problem)))]
pub(super) async fn page_pdf(State(app): State<App>, Path(owner): Path<String>, Query(q): Query<PaperQuery>) -> Result<Response> {
    place_owner(&app, &owner)?;
    let Paper { name, bytes, .. } = app.browser.pdf(&owner, q.letter, q.landscape).await.map_err(Error::Invalid)?;
    if !q.shown {
        return sent(to_save(&name, "application/pdf", bytes.clone()), bytes);
    }
    // A browser draws no PDF that is sandboxed. This one was written by Demido's browser, is sent as nothing but a PDF,
    // and is shown inside Demido's own window only.
    let response = Response::builder()
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(header::CONTENT_DISPOSITION, "inline")
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "frame-ancestors 'self'")
        .header(header::CACHE_CONTROL, "no-store");
    sent(response, bytes)
}

/// A picture of the whole page in front of a place. `x-demido-cut: 1` when the page goes on below it.
#[utoipa::path(get, path = "/api/v1/browser/places/{owner}/picture", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), responses((status = 200, description = "The picture", content_type = "image/png"), (status = 422, body = Problem)))]
pub(super) async fn page_picture(State(app): State<App>, Path(owner): Path<String>) -> Result<Response> {
    place_owner(&app, &owner)?;
    let Paper { name, bytes, cut } = app.browser.whole_picture(&owner).await.map_err(Error::Invalid)?;
    sent(to_save(&name, "image/png", bytes.clone()).header("x-demido-cut", if cut { "1" } else { "0" }), bytes)
}

/// What the site in front of a place has kept in the set of sign-ins it is in.
#[utoipa::path(get, path = "/api/v1/browser/places/{owner}/site", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), responses((status = 200, body = Site), (status = 422, body = Problem)))]
pub(super) async fn site(State(app): State<App>, Path(owner): Path<String>) -> Result<Json<Site>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.site(&owner).await.map_err(Error::Invalid)?))
}

/// Clears what the site in front of a place has kept there, its sign-in with it, and loads the page again.
#[utoipa::path(delete, path = "/api/v1/browser/places/{owner}/site", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), responses((status = 200, body = Site), (status = 422, body = Problem)))]
pub(super) async fn site_clear(State(app): State<App>, Path(owner): Path<String>) -> Result<Json<Site>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.clear_site(&owner).await.map_err(Error::Invalid)?))
}

/// What the tab in front of a place did: its requests, and what the browser said of it.
#[utoipa::path(get, path = "/api/v1/browser/places/{owner}/log", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), responses((status = 200, body = PageLog), (status = 422, body = Problem)))]
pub(super) async fn page_log(State(app): State<App>, Path(owner): Path<String>) -> Result<Json<PageLog>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.log_for_the_person(&owner, false).await.map_err(Error::Invalid)?))
}

/// The same, with its console from now on. Some sites' scripts can tell that it is heard, so it is only when asked for.
#[utoipa::path(post, path = "/api/v1/browser/places/{owner}/log", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), responses((status = 200, body = PageLog), (status = 422, body = Problem)))]
pub(super) async fn page_log_console(State(app): State<App>, Path(owner): Path<String>) -> Result<Json<PageLog>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.log_for_the_person(&owner, true).await.map_err(Error::Invalid)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_is_called_cannot_write_into_the_answer() {
        let response = sent(to_save("a\"; filename=\"x.exe\r\nset-cookie: a=b\\é.pdf", "application/pdf", vec![1]), vec![1]).unwrap();
        let said = response.headers().get(header::CONTENT_DISPOSITION).unwrap().to_str().unwrap();
        assert!(said.starts_with("attachment; filename=\"a_; filename=_x.exe__set-cookie: a=b__.pdf\"; filename*=UTF-8''a%22%3B"), "{said}");
        assert!(response.headers().get("set-cookie").is_none());
        assert_eq!(response.headers().get("x-content-type-options").unwrap(), "nosniff");
    }
}
