//! Apps over the API (DECISIONS I14 to I16): the person's apps, an app added from a file, its page for its frame, its
//! versions and grants, and what it asks of Demido. The window that holds an app's frame passes the app's asks on; the
//! core checks each against what the person granted, whoever asks.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::places::blocking;
use super::*;
use crate::apps::{self, AppSummary};
use crate::themes::audit::Audit;

fn granted(app: &App, id: &str, need: &str) -> Result<()> {
    if app.apps.granted(id, need) {
        Ok(())
    } else {
        let said = apps::said(need);
        let mut words = said.chars();
        let said = words.next().map(|c| c.to_lowercase().chain(words).collect::<String>()).unwrap_or_default();
        Err(Error::Invalid(format!("The person did not let this app {said}.")))
    }
}

#[utoipa::path(get, path = "/api/v1/apps", tag = "apps", responses((status = 200, body = Vec<AppSummary>)))]
pub(super) async fn apps_list(State(app): State<App>) -> Json<Vec<AppSummary>> {
    Json(app.apps.list())
}

#[derive(Deserialize, ToSchema)]
pub(super) struct GivenApp {
    /// An app file: a `demido-app/1` object.
    app: Value,
}

/// A need of an app's, with what it means for the person.
#[derive(Serialize, ToSchema)]
#[schema(as = AppNeed)]
pub(super) struct Need {
    need: String,
    said: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = AppChecked)]
pub(super) struct Checked {
    /// The app as Demido keeps it.
    app: Value,
    needs: Vec<Need>,
    /// Demido's own reading of it; no model asked yet.
    review: Audit,
    /// An app of the same id is there already: adding this one adds it beside, under another id.
    taken: bool,
}

/// An app file, checked and read by Demido's code, before the person decides.
#[utoipa::path(post, path = "/api/v1/apps/check", tag = "apps", request_body = GivenApp, responses((status = 200, body = Checked), (status = 400, body = Problem)))]
pub(super) async fn app_check(State(app): State<App>, Json(body): Json<GivenApp>) -> Result<Json<Checked>> {
    let given = apps::check(&body.app)?;
    let taken = app.apps.get(given["id"].as_str().unwrap_or_default()).is_ok();
    let needs = apps::needs(&given).into_iter().map(|n| Need { said: apps::said(&n), need: n }).collect();
    Ok(Json(Checked { review: apps::review::by_code(&given), app: given, needs, taken }))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ReviewAsked {
    app: Value,
    /// One of the person's models: on this computer, or `provider/model`.
    model: String,
    account: Option<String>,
}

/// An app looked at by one of the person's models, as a theme is (I15).
#[utoipa::path(post, path = "/api/v1/apps/review", tag = "apps", request_body = ReviewAsked, responses((status = 200, body = Audit), (status = 400, body = Problem)))]
pub(super) async fn app_review(State(app): State<App>, Json(body): Json<ReviewAsked>) -> Result<Json<Audit>> {
    let given = apps::check(&body.app)?;
    let stop = std::sync::atomic::AtomicBool::new(false);
    Ok(Json(app.chat.review_app(&body.model, body.account.as_deref(), None, &given, &stop).await?))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct AppAdded {
    app: Value,
    /// What the person granted of what it needs.
    #[serde(default)]
    granted: Vec<String>,
}

/// Adds an app from a file, with what the person granted.
#[utoipa::path(post, path = "/api/v1/apps", tag = "apps", request_body = AppAdded, responses((status = 201, body = AppSummary), (status = 400, body = Problem)))]
pub(super) async fn app_add(State(app): State<App>, Json(body): Json<AppAdded>) -> Result<(StatusCode, Json<AppSummary>)> {
    let added = app.apps.add(&body.app, &body.granted, "added from a file")?;
    app.events.append("app.added", Some(&added.id), json!({ "app": added.id, "name": added.name, "version": added.version }))?;
    Ok((StatusCode::CREATED, Json(added)))
}

/// An app, whole, as its file is: to save it, or to look at it.
#[utoipa::path(get, path = "/api/v1/apps/{id}", tag = "apps", params(("id" = String, Path, description = "The app's id")), responses((status = 200, body = Value), (status = 404, body = Problem)))]
pub(super) async fn app_get(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.apps.get(&id)?))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct AppChange {
    granted: Option<Vec<String>>,
    in_dock: Option<bool>,
    /// What the person calls it. Empty: what it calls itself.
    name: Option<String>,
}

/// What an app is granted, whether it is in the dock, or what it is called.
#[utoipa::path(patch, path = "/api/v1/apps/{id}", tag = "apps", params(("id" = String, Path, description = "The app's id")), request_body = AppChange, responses((status = 200, body = AppSummary), (status = 404, body = Problem)))]
pub(super) async fn app_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<AppChange>) -> Result<Json<AppSummary>> {
    let changed = app.apps.set(&id, body.granted.as_deref(), body.in_dock, body.name.as_deref())?;
    app.events.append("app.changed", Some(&id), json!({ "app": id, "granted": changed.granted, "in_dock": changed.in_dock, "name": changed.name }))?;
    Ok(Json(changed))
}

/// Deletes an app, every version and its data.
#[utoipa::path(delete, path = "/api/v1/apps/{id}", tag = "apps", params(("id" = String, Path, description = "The app's id")), responses((status = 200, body = AppSummary), (status = 404, body = Problem)))]
pub(super) async fn app_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<AppSummary>> {
    let gone = app.apps.remove(&id)?;
    app.events.append("app.removed", Some(&id), json!({ "app": id, "name": gone.name }))?;
    Ok(Json(gone))
}

/// One kept version, as listed.
#[derive(Serialize, ToSchema)]
#[schema(as = AppVersion)]
pub(super) struct Version {
    n: u32,
    name: String,
    needs: Vec<String>,
    size: usize,
}

#[utoipa::path(get, path = "/api/v1/apps/{id}/versions", tag = "apps", params(("id" = String, Path, description = "The app's id")), responses((status = 200, body = Vec<Version>), (status = 404, body = Problem)))]
pub(super) async fn app_versions(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<Version>>> {
    let s = app.apps.summary(&id)?;
    Ok(Json(
        (1..=s.versions)
            .rev()
            .filter_map(|n| {
                app.apps.version(&id, n).ok().map(|v| Version {
                    n,
                    name: v["name"].as_str().unwrap_or_default().to_string(),
                    needs: apps::needs(&v),
                    size: v["page"].as_str().map(str::len).unwrap_or(0),
                })
            })
            .collect(),
    ))
}

/// Goes back (or forward) to a kept version.
#[utoipa::path(post, path = "/api/v1/apps/{id}/versions/{n}", tag = "apps", params(("id" = String, Path, description = "The app's id"), ("n" = u32, Path, description = "The version")), responses((status = 200, body = AppSummary), (status = 404, body = Problem)))]
pub(super) async fn app_version_use(State(app): State<App>, Path((id, n)): Path<(String, u32)>) -> Result<Json<AppSummary>> {
    let used = app.apps.use_version(&id, n)?;
    app.events.append("app.changed", Some(&id), json!({ "app": id, "version": n }))?;
    Ok(Json(used))
}

/// The policy an app's page runs under: a frame of no origin of its own (it holds nothing of Demido's and cannot act as
/// the person), scripts and styles only from the page itself, and no connection anywhere. What it needs it asks for.
pub const APP_POLICY: &str = "sandbox allow-scripts allow-forms; default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'; frame-ancestors 'self'";

/// An app's page, as its frame loads it: Demido's bridge first, under the app's policy.
#[utoipa::path(get, path = "/api/v1/apps/{id}/page", tag = "apps", params(("id" = String, Path, description = "The app's id")), responses((status = 200, description = "The page"), (status = 404, body = Problem)))]
pub(super) async fn app_page(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    let page = app.apps.get(&id)?["page"].as_str().unwrap_or_default().to_string();
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", APP_POLICY)
        .header(crate::ui::NO_CONNECTION.0, crate::ui::NO_CONNECTION.1)
        .header(header::CACHE_CONTROL, "no-cache")
        .body(axum::body::Body::from(apps::served(&page)))
        .expect("a response can be made"))
}

// ───────── what an app asks of Demido ─────────

#[utoipa::path(get, path = "/api/v1/apps/{id}/data", tag = "apps", params(("id" = String, Path, description = "The app's id")), responses((status = 200, body = Vec<String>), (status = 400, body = Problem)))]
pub(super) async fn app_data_keys(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<String>>> {
    granted(&app, &id, "storage")?;
    Ok(Json(app.apps.data_keys(&id)?))
}

#[utoipa::path(get, path = "/api/v1/apps/{id}/data/{key}", tag = "apps", params(("id" = String, Path, description = "The app's id"), ("key" = String, Path, description = "The key")), responses((status = 200, body = Value), (status = 400, body = Problem)))]
pub(super) async fn app_data_get(State(app): State<App>, Path((id, key)): Path<(String, String)>) -> Result<Json<Value>> {
    granted(&app, &id, "storage")?;
    Ok(Json(app.apps.data_get(&id, &key)?.unwrap_or(Value::Null)))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct DataSet {
    value: Value,
}

#[utoipa::path(put, path = "/api/v1/apps/{id}/data/{key}", tag = "apps", params(("id" = String, Path, description = "The app's id"), ("key" = String, Path, description = "The key")), request_body = DataSet, responses((status = 200, body = bool), (status = 400, body = Problem)))]
pub(super) async fn app_data_set(State(app): State<App>, Path((id, key)): Path<(String, String)>, Json(body): Json<DataSet>) -> Result<Json<bool>> {
    granted(&app, &id, "storage")?;
    blocking(move || app.apps.data_set(&id, &key, Some(body.value))).await?;
    Ok(Json(true))
}

#[utoipa::path(delete, path = "/api/v1/apps/{id}/data/{key}", tag = "apps", params(("id" = String, Path, description = "The app's id"), ("key" = String, Path, description = "The key")), responses((status = 200, body = bool), (status = 400, body = Problem)))]
pub(super) async fn app_data_remove(State(app): State<App>, Path((id, key)): Path<(String, String)>) -> Result<Json<bool>> {
    granted(&app, &id, "storage")?;
    blocking(move || app.apps.data_set(&id, &key, None)).await?;
    Ok(Json(true))
}

/// How often an app may ask a model: at most `ASKS_A_MINUTE` in a minute, so that an app gone round in a loop does not
/// spend without end.
const ASKS_A_MINUTE: usize = 20;

fn ask_allowed(id: &str) -> bool {
    static ASKED: Mutex<Option<HashMap<String, VecDeque<Instant>>>> = Mutex::new(None);
    let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let times = all.get_or_insert_with(HashMap::new).entry(id.to_string()).or_default();
    let now = Instant::now();
    while times.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
        times.pop_front();
    }
    if times.len() >= ASKS_A_MINUTE {
        return false;
    }
    times.push_back(now);
    true
}

#[derive(Deserialize, ToSchema)]
pub(super) struct AppAsks {
    prompt: String,
    system: Option<String>,
    /// The model the window chose: Settings' model for apps, or the one new sessions start with.
    model: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct AppAnswer {
    text: String,
    model: String,
}

/// An app asks one of the person's models (`models`).
#[utoipa::path(post, path = "/api/v1/apps/{id}/ask", tag = "apps", params(("id" = String, Path, description = "The app's id")), request_body = AppAsks, responses((status = 200, body = AppAnswer), (status = 400, body = Problem)))]
pub(super) async fn app_ask(State(app): State<App>, Path(id): Path<String>, Json(body): Json<AppAsks>) -> Result<Json<AppAnswer>> {
    granted(&app, &id, "models")?;
    if body.prompt.trim().is_empty() || body.prompt.len() > 100_000 {
        return Err(Error::Invalid("An app's question is text, of at most 100,000 characters.".into()));
    }
    if !ask_allowed(&id) {
        return Err(Error::Busy(format!("This app asked {ASKS_A_MINUTE} times in a minute: it waits a moment.")));
    }
    let stop = std::sync::atomic::AtomicBool::new(false);
    let text = app.chat.ask_for_app(&body.model, &body.prompt, body.system.as_deref(), &stop).await?;
    app.events.tell("app.asked", Some(&id), json!({ "model": body.model }));
    Ok(Json(AppAnswer { text, model: body.model }))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct AppFetch {
    url: String,
    method: Option<String>,
    #[serde(default)]
    headers: HashMap<String, String>,
    body: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct AppFetched {
    status: u16,
    kind: String,
    /// Its text; or its bytes in base64 when it is not text.
    body: String,
    base64: bool,
}

/// The most an answer to an app may be.
const MOST_FETCHED: usize = 5_000_000;

/// A request an app makes to one of its sites (`network:<site>`).
#[utoipa::path(post, path = "/api/v1/apps/{id}/fetch", tag = "apps", params(("id" = String, Path, description = "The app's id")), request_body = AppFetch, responses((status = 200, body = AppFetched), (status = 400, body = Problem)))]
pub(super) async fn app_fetch(State(app): State<App>, Path(id): Path<String>, Json(body): Json<AppFetch>) -> Result<Json<AppFetched>> {
    let url = crate::web::guard::address(&body.url).map_err(Error::Invalid)?;
    if url.scheme() != "https" {
        return Err(Error::Invalid("An app reaches its sites over https only.".into()));
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    granted(&app, &id, &format!("network:{host}"))?;
    if !app.settings.value::<bool>("web.use").unwrap_or(true) {
        return Err(Error::Invalid("Reading the internet is turned off in Settings.".into()));
    }
    let headers: Vec<(String, String)> = body.headers.into_iter().collect();
    let (status, kind, bytes) = app.chat.web().for_an_app(&url, body.method.as_deref().unwrap_or("GET"), &headers, body.body, MOST_FETCHED).await.map_err(Error::Net)?;
    let textual = kind.starts_with("text/") || kind.contains("json") || kind.contains("xml") || kind.contains("javascript") || kind.is_empty();
    let (body, base64) = match (textual, String::from_utf8(bytes)) {
        (true, Ok(text)) => (text, false),
        (_, Ok(text)) => (base64_of(text.as_bytes()), true),
        (_, Err(e)) => (base64_of(e.as_bytes()), true),
    };
    Ok(Json(AppFetched { status, kind, body, base64 }))
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
