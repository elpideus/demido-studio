//! The models on this computer for other programs (DECISIONS C31): `/v1/…`, in OpenAI's words and Anthropic's, and the
//! page where the person says who may.
//!
//! What is asked is passed to the runtime as it is, and so is what it answers, while it is written. Demido adds what the
//! runtime would lack: the model is loaded when it is not, answers are written with the settings the person (or the
//! model's maker) chose where the program says none, and a model that answers a program is not unloaded for being idle. A
//! picture or a file named by its address is refused: the runtime would fetch it, from the home network too.

use axum::body::{Body, Bytes};
use axum::http::HeaderValue;

use super::*;
use crate::given::{Asker, GivenKey, GivenLog, GivenState, NewGivenKey, No, OpenLine, counts_in, fetched_from_elsewhere, program_in};

#[derive(OpenApi)]
#[openapi(paths(given_now, given_key_new, given_key_change, given_key_remove, given_log, given_log_clear))]
pub(super) struct Doc;

/// The page's own, under `/api/v1`.
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/given", get(given_now))
        .route("/given/keys", post(given_key_new))
        .route("/given/keys/{id}", axum::routing::patch(given_key_change).delete(given_key_remove))
        .route("/given/log", get(given_log).delete(given_log_clear))
}

/// How giving the models on this computer to other programs stands: on or off, the addresses, the keys (never their
/// values).
#[utoipa::path(get, path = "/api/v1/given", tag = "models", responses((status = 200, body = GivenState)))]
async fn given_now(State(app): State<App>) -> Result<Json<GivenState>> {
    Ok(Json(app.given.state()?))
}

#[derive(Deserialize, ToSchema)]
pub struct GivenKeyName {
    /// The program it is for, to know it by.
    name: String,
}

/// Makes a key for a program. The key is in this answer and nowhere else after it.
#[utoipa::path(post, path = "/api/v1/given/keys", tag = "models", request_body = GivenKeyName, responses((status = 201, body = NewGivenKey), (status = 422, body = Problem)))]
async fn given_key_new(State(app): State<App>, Json(body): Json<GivenKeyName>) -> Result<(StatusCode, Json<NewGivenKey>)> {
    Ok((StatusCode::CREATED, Json(app.given.add_key(&body.name)?)))
}

/// Gives a key another name.
#[utoipa::path(patch, path = "/api/v1/given/keys/{id}", tag = "models", params(("id" = String, Path, description = "The key's id")), request_body = GivenKeyName, responses((status = 200, body = GivenKey), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn given_key_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<GivenKeyName>) -> Result<Json<GivenKey>> {
    Ok(Json(app.given.rename_key(&id, &body.name)?))
}

/// Takes a key back: the program that has it is refused from now on.
#[utoipa::path(delete, path = "/api/v1/given/keys/{id}", tag = "models", params(("id" = String, Path, description = "The key's id")), responses((status = 200, body = GivenKey), (status = 404, body = Problem)))]
async fn given_key_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<GivenKey>> {
    Ok(Json(app.given.remove_key(&id)?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct GivenLogQuery {
    /// Only lines older than this one.
    before: Option<i64>,
    limit: Option<usize>,
    /// Only this key's.
    key: Option<String>,
    /// Only lines with this in the key's name, the program, the model or the address.
    q: Option<String>,
}

/// Who asked the models here for what, and when, the newest first. What was asked and answered is not kept.
#[utoipa::path(get, path = "/api/v1/given/log", tag = "models", params(GivenLogQuery), responses((status = 200, body = GivenLog)))]
async fn given_log(State(app): State<App>, Query(q): Query<GivenLogQuery>) -> Result<Json<GivenLog>> {
    Ok(Json(app.given.log(q.before, q.limit.unwrap_or(100), q.key.as_deref(), q.q.as_deref().unwrap_or_default())?))
}

/// Deletes that log.
#[utoipa::path(delete, path = "/api/v1/given/log", tag = "models", responses((status = 200, body = GivenLog)))]
async fn given_log_clear(State(app): State<App>) -> Result<Json<GivenLog>> {
    app.given.clear_log()?;
    Ok(Json(app.given.log(None, 100, None, "")?))
}

// ───────── what programs ask ─────────

/// The most a request may be: a long conversation with pictures in it.
const LARGEST: usize = 64 * 1024 * 1024;
/// So much of the beginning and of the end of an answer is looked at for the runtime's own count.
const HEAD: usize = 4 * 1024;
const TAIL: usize = 16 * 1024;

/// The programs' own, at the top of the address.
pub(super) fn for_programs() -> Router<App> {
    let ask = |way: &'static Way| post(move |State(app): State<App>, came: Came, request: Request| async move { asked(app, way, came, request.into_body()).await }).options(before_a_page_asks);
    Router::new()
        .route("/v1/models", get(models_given).options(before_a_page_asks))
        .route("/v1/models/{*id}", get(model_given).options(before_a_page_asks))
        .route("/v1/chat/completions", ask(&CHAT))
        .route("/v1/completions", ask(&TEXT))
        .route("/v1/embeddings", ask(&EMBEDDINGS))
        .route("/v1/responses", ask(&RESPONSES))
        .route("/v1/messages", ask(&MESSAGES))
        .route("/v1/messages/count_tokens", ask(&COUNT))
        .route("/v1/{*other}", axum::routing::any(no_such_thing))
}

/// One of the things that can be asked: what the log calls it, where the runtime answers it, and whether it is in
/// Anthropic's words.
struct Way {
    what: &'static str,
    path: &'static str,
    anthropic: bool,
    writes: bool,
}

const CHAT: Way = Way { what: "chat", path: "/v1/chat/completions", anthropic: false, writes: true };
const TEXT: Way = Way { what: "text", path: "/v1/completions", anthropic: false, writes: true };
const EMBEDDINGS: Way = Way { what: "embeddings", path: "/v1/embeddings", anthropic: false, writes: false };
const RESPONSES: Way = Way { what: "responses", path: "/v1/responses", anthropic: false, writes: true };
const MESSAGES: Way = Way { what: "messages", path: "/v1/messages", anthropic: true, writes: true };
const COUNT: Way = Way { what: "count", path: "/v1/messages/count_tokens", anthropic: true, writes: false };

/// How a request came: who asks, and the key it brought.
struct Came {
    asker: Asker,
    key: Option<String>,
    anthropic: bool,
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Came {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, _: &S) -> std::result::Result<Self, Infallible> {
        let text = |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok());
        let host = host_of(&parts.headers, &parts.uri).unwrap_or("");
        let name = crate::signin::name_of(host);
        let at_home = matches!(name, "127.0.0.1" | "localhost" | "[::1]" | "::1");
        // At a name of its own on this computer's own listener, a proxy here brings what others ask (F16).
        let proxied = !at_home || ["x-forwarded-for", "forwarded", "x-real-ip"].iter().any(|h| parts.headers.contains_key(*h));
        let beyond = proxied || parts.extensions.get::<OverHttps>().is_some();
        let peer = parts.extensions.get::<axum::extract::ConnectInfo<Peer>>().map(|p| p.0.0.ip());
        let source = match peer {
            _ if !beyond => String::new(),
            Some(ip) if !ip.is_loopback() => ip.to_string(),
            _ => text("x-forwarded-for").and_then(|f| f.split(',').next()).and_then(|ip| ip.trim().parse::<std::net::IpAddr>().ok()).map_or_else(|| name.to_string(), |ip| ip.to_string()),
        };
        let bearer = text("authorization").and_then(|a| a.split_once(' ')).filter(|(kind, _)| kind.eq_ignore_ascii_case("bearer")).map(|(_, key)| key.trim());
        Ok(Self {
            asker: Asker { beyond, source, program: program_in(text("user-agent").unwrap_or_default()), origin: text("origin").map(str::to_string) },
            // An empty one is none: programs told to use another place's models send their own key empty beside the token.
            key: text("x-api-key").map(str::trim).filter(|k| !k.is_empty()).or(bearer).filter(|k| !k.is_empty()).map(str::to_string),
            anthropic: parts.headers.contains_key("anthropic-version"),
        })
    }
}

/// A refusal in the words the program's own library reads.
fn refusal(no: &No, anthropic: bool) -> Response {
    let status = StatusCode::from_u16(no.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let kind = match no.status {
        401 => "authentication_error",
        403 => "permission_error",
        404 => "not_found_error",
        429 => "rate_limit_error",
        400..=499 => "invalid_request_error",
        _ => "api_error",
    };
    let said =
        if anthropic { json!({ "type": "error", "error": { "type": kind, "message": no.words } }) } else { json!({ "error": { "message": no.words, "type": kind, "param": null, "code": no.code } }) };
    (status, Json(said)).into_response()
}

/// What Demido's own faults are for a program.
fn no_for(e: &Error) -> No {
    let (status, code) = match e {
        Error::NotFound(_) => (404, "model_not_found"),
        Error::Busy(_) => (503, "busy"),
        Error::Stopped(_) => (503, "stopped"),
        Error::TooLong(_) => (400, "context_length_exceeded"),
        Error::Invalid(_) => (400, "invalid"),
        _ => {
            tracing::warn!("What another program asked for was not answered: {}", crate::refused::whole(e));
            (500, "internal")
        }
    };
    No { status, code, words: e.to_string() }
}

/// Lets the browser of a page the person allows read the answer.
fn for_page(app: &App, asker: &Asker, mut answer: Response) -> Response {
    if app.given.page_may(asker) == Some(true)
        && let Some(origin) = asker.origin.as_deref().and_then(|o| HeaderValue::from_str(o).ok())
    {
        answer.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        answer.headers_mut().append(header::VARY, HeaderValue::from_static("Origin"));
    }
    answer
}

/// A page's browser asks first whether the page may ask.
async fn before_a_page_asks(State(app): State<App>, came: Came, headers: HeaderMap) -> Response {
    if app.given.page_may(&came.asker) != Some(true) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut answer = StatusCode::NO_CONTENT.into_response();
    let into = answer.headers_mut();
    into.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST"));
    into.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
    if let Some(wanted) = headers.get(header::ACCESS_CONTROL_REQUEST_HEADERS) {
        into.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, wanted.clone());
    }
    for_page(&app, &came.asker, answer)
}

async fn no_such_thing(State(app): State<App>, came: Came, uri: axum::http::Uri) -> Response {
    let no = match app.given.let_in(&came.asker, came.key.as_deref(), "other") {
        Err(no) => no,
        Ok(_) => No {
            status: 404,
            code: "not_here",
            words: format!("Demido does not answer {}. It answers /v1/models, /v1/chat/completions, /v1/completions, /v1/embeddings, /v1/responses and /v1/messages.", uri.path()),
        },
    };
    for_page(&app, &came.asker, refusal(&no, came.anthropic))
}

/// A model as both kinds of program read it.
fn listed(m: &LocalModel) -> Value {
    // When a model was made is not known; the field has to be there.
    json!({ "id": m.id, "object": "model", "type": "model", "display_name": m.id, "created": 0, "created_at": "1970-01-01T00:00:00Z", "owned_by": "this computer", "loaded": m.state == "loaded", "context_length": m.context, "max_context_length": m.context_length })
}

async fn models_given(State(app): State<App>, came: Came) -> Response {
    let answer = match app.given.let_in(&came.asker, came.key.as_deref(), "models") {
        Err(no) => refusal(&no, came.anthropic),
        Ok(_) => match app.engine.list().await {
            Err(e) => refusal(&no_for(&e), came.anthropic),
            Ok(list) => {
                let data: Vec<Value> = list.models.iter().map(listed).collect();
                let id = |m: Option<&LocalModel>| m.map(|m| m.id.clone());
                Json(json!({ "object": "list", "data": data, "has_more": false, "first_id": id(list.models.first()), "last_id": id(list.models.last()) })).into_response()
            }
        },
    };
    for_page(&app, &came.asker, answer)
}

async fn model_given(State(app): State<App>, came: Came, Path(id): Path<String>) -> Response {
    let answer = match app.given.let_in(&came.asker, came.key.as_deref(), "models") {
        Err(no) => refusal(&no, came.anthropic),
        Ok(_) => match app.engine.list().await.map(|l| l.models.into_iter().find(|m| m.id == id)) {
            Err(e) => refusal(&no_for(&e), came.anthropic),
            Ok(Some(m)) => Json(listed(&m)).into_response(),
            Ok(None) => refusal(&no_model(&id), came.anthropic),
        },
    };
    for_page(&app, &came.asker, answer)
}

fn no_model(id: &str) -> No {
    let id: String = id.chars().take(120).collect();
    No { status: 404, code: "model_not_found", words: format!("There is no model called \"{id}\" on this computer. /v1/models lists those there are.") }
}

/// Hears a request out that is refused, and keeps nothing of it: a program that is still sending would not hear why.
async fn hear_out(body: Body) {
    let mut pieces = body.into_data_stream();
    let mut heard = 0;
    while let Ok(Some(Ok(piece))) = tokio::time::timeout(std::time::Duration::from_secs(5), pieces.next()).await {
        heard += piece.len();
        if heard > LARGEST {
            break;
        }
    }
}

/// What it asks is read only once it is known who asks: a request may be large.
async fn asked(app: App, way: &'static Way, came: Came, body: Body) -> Response {
    let who = match app.given.let_in(&came.asker, came.key.as_deref(), way.what) {
        Ok(who) => who,
        Err(no) => {
            hear_out(body).await;
            return for_page(&app, &came.asker, refusal(&no, way.anthropic));
        }
    };
    let answer = match axum::body::to_bytes(body, LARGEST).await {
        Err(_) => Err((String::new(), No { status: 413, code: "too_large", words: format!("A request may be {} MB at most.", LARGEST / 1024 / 1024) })),
        Ok(body) => answered(&app, way, &came.asker, &who, &body).await,
    };
    let answer = answer.unwrap_or_else(|(model, no)| {
        app.given.write_refusal(&came.asker, Some(&who), &model, way.what, &no);
        refusal(&no, way.anthropic)
    });
    for_page(&app, &came.asker, answer)
}

/// Passes a request to the runtime, and its answer back. `Err`: why it was not asked, and for which model.
async fn answered(app: &App, way: &'static Way, asker: &Asker, who: &(String, String), body: &[u8]) -> std::result::Result<Response, (String, No)> {
    let bad = |words: &str| No { status: 400, code: "invalid", words: words.into() };
    let mut body: Value = serde_json::from_slice(body).ok().filter(Value::is_object).ok_or_else(|| (String::new(), bad("The request is not a JSON object.")))?;
    let models = app.engine.list().await.map_err(|e| (String::new(), no_for(&e)))?.models;
    let wanted = body["model"].as_str().unwrap_or_default().trim().to_string();
    // Without a name, as some small programs ask: the one that is loaded, or the first there is.
    let m = match wanted.as_str() {
        "" | "default" => models.iter().find(|m| m.state == "loaded").or_else(|| app.engine.first_of(&models, &[])),
        name => models.iter().find(|m| m.id == name),
    };
    let m =
        m.ok_or_else(|| (wanted.clone(), if models.is_empty() { No { status: 404, code: "model_not_found", words: "There is no model on this computer yet.".into() } } else { no_model(&wanted) }))?;
    let id = m.id.clone();
    let refuse = |no: No| (id.clone(), no);
    if let Some(address) = fetched_from_elsewhere(&body) {
        let words = format!("Demido does not fetch pictures or files for another program ({address}). Send them in the request, as data:…;base64,…");
        return Err(refuse(No { status: 400, code: "not_fetched", words }));
    }
    if app.engine.only_embeds(&id) != (way.what == "embeddings") {
        return Err(refuse(bad(&if way.what == "embeddings" {
            format!("{id} writes answers and gives no embeddings. Download a model made for them, in Demido, under Models.")
        } else {
            format!("{id} is made for embeddings and writes no answers.")
        })));
    }
    if m.state != "loaded" && !app.given.loads() {
        return Err(refuse(No { status: 503, code: "not_loaded", words: format!("{id} is not loaded, and Demido is set to let programs use only a model that is. Load it in Demido, under Models.") }));
    }
    let mut line = app.given.open(asker, who, &id, way.what).map_err(|e| refuse(no_for(&e)))?;
    let failed = |line: &mut OpenLine, e: Error| {
        let no = no_for(&e);
        line.close("failed", Some(&no.words), (None, None));
        refusal(&no, way.anthropic)
    };
    // Waited for as long as it takes. When the program leaves meanwhile this is dropped, and the load given up.
    if m.state != "loaded"
        && let Err(e) = app.engine.load(&id).await
    {
        return Ok(failed(&mut line, e));
    }
    body["model"] = json!(id);
    if way.writes {
        let off = body.pointer("/chat_template_kwargs/enable_thinking") == Some(&Value::Bool(false)) || body.pointer("/thinking/type").and_then(Value::as_str) == Some("disabled");
        let mut ours = json!({});
        app.engine.sampling_for(&id, !off && app.engine.thinks(&id)).into_request(&mut ours);
        for (name, value) in ours.as_object().into_iter().flatten() {
            if body[name.as_str()].is_null() {
                body[name.as_str()] = value.clone();
            }
        }
    }
    let (res, writing) = match app.engine.pass(&id, way.path, &body).await {
        Ok(passed) => passed,
        Err(e) => return Ok(failed(&mut line, e)),
    };
    let mut answer = Response::builder().status(res.status().as_u16());
    for name in [header::CONTENT_TYPE, header::CACHE_CONTROL] {
        if let Some(value) = res.headers().get(&name) {
            answer = answer.header(name, value.clone());
        }
    }
    let good = res.status().is_success();
    let passing = Passing { from: Box::pin(res.bytes_stream()), line, good, head: Vec::new(), tail: Vec::new(), _writing: Box::new(writing) };
    answer.body(Body::from_stream(passing)).map_err(|e| refuse(no_for(&Error::Other(e.to_string()))))
}

/// An answer on its way from the runtime to the program. Its line in the log is closed when it is over, or when the
/// program leaves: then the runtime is let go of too, and stops writing.
struct Passing {
    from: std::pin::Pin<Box<dyn Stream<Item = reqwest::Result<Bytes>> + Send>>,
    line: OpenLine,
    good: bool,
    head: Vec<u8>,
    tail: Vec<u8>,
    _writing: Box<dyn Send>,
}

impl Passing {
    fn saw(&mut self, piece: &[u8]) {
        let room = HEAD.saturating_sub(self.head.len()).min(piece.len());
        self.head.extend_from_slice(&piece[..room]);
        self.tail.extend_from_slice(&piece[piece.len().saturating_sub(TAIL)..]);
        if self.tail.len() > 2 * TAIL {
            self.tail.drain(..self.tail.len() - TAIL);
        }
    }
}

impl Stream for Passing {
    type Item = reqwest::Result<Bytes>;

    fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Self::Item>> {
        let got = std::task::ready!(self.from.as_mut().poll_next(cx));
        match &got {
            Some(Ok(piece)) => self.saw(piece),
            Some(Err(_)) => self.line.close("failed", Some("The model runtime ended in the middle of the answer."), (None, None)),
            None => {
                let counts = counts_in(&self.head, &self.tail);
                let broke = self.tail.windows(9).any(|w| w == b"\"error\":{");
                match self.good && !broke {
                    true => self.line.close("done", None, counts),
                    false => self.line.close("failed", Some("The model runtime refused what was asked."), counts),
                }
            }
        }
        std::task::Poll::Ready(got)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{KEY, app_whole, request, send};
    use super::*;
    use crate::engine::stand_in::{Stand, StandLauncher};
    use std::sync::atomic::Ordering;

    /// A Demido with a runtime that is a stand-in, two models, and one made for embeddings.
    fn world(home: &std::path::Path) -> (App, Arc<Stand>) {
        std::fs::create_dir_all(home.join("models")).unwrap();
        crate::engine::gguf::write_for_test(&home.join("models/small.gguf"), &[("general.architecture", "llama")], &[]);
        crate::engine::gguf::write_for_test(&home.join("models/embed.gguf"), &[("general.architecture", "bert")], &[("bert.pooling_type", 1.0)]);
        let folder = home.join("runtimes/llama.cpp/llama.cpp-test-cpu");
        std::fs::create_dir_all(&folder).unwrap();
        let note = json!({ "id": "llama.cpp-test-cpu", "runtime": "llama.cpp", "build": "test", "backend": "cpu", "name": "llama.cpp · CPU", "files": [], "checked": true,
            "server": "llama-server", "lib_dirs": [], "version": "version: test", "problem": null, "installed_at": 1, "size": 1 });
        std::fs::write(folder.join("demido-runtime.json"), note.to_string()).unwrap();
        let mut app = app_whole(home);
        let stand = Stand::new(home.join("models"));
        app.engine = Arc::new(Engine::new(home, app.runtimes.clone(), app.settings.clone(), app.events.clone(), Arc::new(StandLauncher(stand.clone()))));
        app.settings.set("models.give", json!(true)).unwrap();
        (app, stand)
    }

    fn asks(path: &str, key: &str, body: Value) -> Request {
        request("POST", path)
            .header("authorization", format!("Bearer {key}"))
            .header("content-type", "application/json")
            .header("user-agent", "OpenAI/Python 1.99")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    async fn text(r: &Router, req: Request) -> (StatusCode, HeaderMap, String) {
        use tower::ServiceExt as _;
        let res = r.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8_lossy(&body).into_owned())
    }

    /// A request's body in pieces of a megabyte, and how many of them were read.
    fn large(pieces: usize) -> (Body, Arc<std::sync::atomic::AtomicUsize>) {
        let read = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counts = read.clone();
        let body = futures_util::stream::iter(0..pieces).map(move |_| {
            counts.fetch_add(1, Ordering::Relaxed);
            Ok::<_, Infallible>(Bytes::from(vec![b' '; 1024 * 1024]))
        });
        (Body::from_stream(body), read)
    }

    #[tokio::test]
    async fn a_large_request_is_kept_only_from_one_who_may_ask() {
        let home = crate::testing::TempDir::new("demido-given-large");
        let (app, _) = world(&home);
        let key = app.given.add_key("My editor").unwrap().secret;
        let r = router(app);
        let ask = |key: &str, body: Body| request("POST", "/v1/chat/completions").header("authorization", format!("Bearer {key}")).body(body).unwrap();
        // Without a key it is heard out, so that the program reads why, and let go of after as much as a request may be.
        let (body, read) = large(3);
        let (status, _, said) = text(&r, ask("dmk_not-one", body)).await;
        assert_eq!((status, read.load(Ordering::Relaxed)), (StatusCode::UNAUTHORIZED, 3));
        assert!(said.contains("wrong_key"), "{said}");
        let (body, read) = large(500);
        assert_eq!(text(&r, ask("dmk_not-one", body)).await.0, StatusCode::UNAUTHORIZED);
        assert!(read.load(Ordering::Relaxed) <= LARGEST / 1024 / 1024 + 1, "{read:?}");
        // With one it is read, up to what a request may be.
        let (body, _) = large(500);
        let (status, _, said) = text(&r, ask(&key, body)).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(said.contains("64 MB at most"), "{said}");
    }

    #[tokio::test]
    async fn a_program_with_a_key_asks_a_model_and_the_log_says_so_without_its_words() {
        let home = crate::testing::TempDir::new("demido-given");
        let (app, stand) = world(&home);
        let (given, engine) = (app.given.clone(), app.engine.clone());
        engine.set_model_settings("small", Default::default(), crate::engine::sampling::Sampling { temperature: Some(0.3), top_k: Some(7), ..Default::default() }).unwrap();
        let r = router(app);
        // Demido's own key is not one for this, nor is none.
        let hello = json!({ "model": "small", "messages": [{ "role": "user", "content": "a secret question" }], "temperature": 1.0, "stream": true });
        assert_eq!(send(&r, asks("/v1/chat/completions", KEY, hello.clone())).await.0, StatusCode::UNAUTHORIZED);
        let (status, said) = send(&r, request("GET", "/v1/models").body(Body::empty()).unwrap()).await;
        assert_eq!((status, said["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("no_key")));
        let key = given.add_key("My editor").unwrap().secret;
        let (status, listed) = send(&r, request("GET", "/v1/models").header("x-api-key", &key).body(Body::empty()).unwrap()).await;
        assert_eq!((status, listed["data"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect::<Vec<_>>()), (StatusCode::OK, vec!["embed", "small"]));
        // A key for programs opens nothing else.
        assert_eq!(send(&r, request("GET", "/api/v1/models").header("authorization", format!("Bearer {key}")).body(Body::empty()).unwrap()).await.0, StatusCode::UNAUTHORIZED);

        *stand.reply.lock().unwrap() = "a secret answer of six words".into();
        let (status, headers, answer) = text(&r, asks("/v1/chat/completions", &key, hello)).await;
        assert_eq!((status, headers["content-type"].to_str().unwrap()), (StatusCode::OK, "text/event-stream"));
        assert!(answer.contains("secret") && answer.ends_with("data: [DONE]\n\n"), "{answer}");
        // Loaded for it; what the program says stands, and the rest is the person's.
        assert!(engine.is_loaded("small").await);
        let asked = stand.asked.lock().unwrap().last().unwrap().clone();
        assert_eq!((asked["temperature"].as_f64(), asked["top_k"].as_u64()), (Some(1.0), Some(7)));

        let log = given.log(None, 10, None, "").unwrap().lines;
        assert_eq!((log[0].state.as_str(), log[0].model.as_str(), log[0].what.as_str(), log[0].key_name.as_str(), log[0].program.as_str()), ("done", "small", "chat", "My editor", "OpenAI/Python"));
        assert_eq!(log[0].written, Some(6));
        assert!(log[0].read.is_some() && log[0].source.is_empty());
        let kept = serde_json::to_string(&log).unwrap() + &serde_json::to_string(&serde_json::to_value(given.state().unwrap()).unwrap()).unwrap();
        assert!(!kept.contains("secret"));

        let (status, said) = send(&r, asks("/v1/embeddings", &key, json!({ "model": "embed", "input": "x" }))).await;
        assert_eq!((status, said["data"][0]["embedding"][1].as_f64()), (StatusCode::OK, Some(0.2)));
        let presets = std::fs::read_to_string(home.join("engine/presets.ini")).unwrap();
        assert!(presets.contains("[embed]\nembeddings = true"), "{presets}");
        engine.shutdown().await;
    }

    /// As Claude Code sends them when it is told to use another place's models: its own key left empty, the token beside it.
    #[tokio::test]
    async fn an_empty_key_beside_a_good_one_is_no_key() {
        let home = crate::testing::TempDir::new("demido-given-empty");
        let (app, _) = world(&home);
        let r = router(app.clone());
        let key = app.given.add_key("Terminal").unwrap().secret;
        let with = |x: &str| request("GET", "/v1/models").header("x-api-key", x).header("authorization", format!("Bearer {key}")).body(Body::empty()).unwrap();
        assert_eq!(send(&r, with("")).await.0, StatusCode::OK);
        assert_eq!(send(&r, with("dmk_not_one")).await.0, StatusCode::UNAUTHORIZED, "one that is written is the one that counts");
    }

    #[tokio::test]
    async fn what_is_refused_is_said_in_the_words_a_programs_library_reads() {
        let home = crate::testing::TempDir::new("demido-given-no");
        let (app, stand) = world(&home);
        let (given, settings) = (app.given.clone(), app.settings.clone());
        let key = given.add_key("k").unwrap().secret;
        let r = router(app);
        let say = |model: &str| json!({ "model": model, "messages": [] });
        for (path, body, status, code) in [
            ("/v1/chat/completions", say("gpt-6"), 404, "model_not_found"),
            ("/v1/chat/completions", json!([1]), 400, "invalid"),
            ("/v1/chat/completions", say("embed"), 400, "invalid"),
            ("/v1/embeddings", json!({ "model": "small", "input": "x" }), 400, "invalid"),
            (
                "/v1/chat/completions",
                json!({ "model": "small", "messages": [{ "role": "user", "content": [{ "type": "image_url", "image_url": { "url": "http://192.168.1.1/a.png" } }] }] }),
                400,
                "not_fetched",
            ),
            ("/v1/images/generations", json!({}), 404, "not_here"),
        ] {
            let (got, said) = send(&r, asks(path, &key, body.clone())).await;
            assert_eq!((got.as_u16(), said["error"]["code"].as_str()), (status, Some(code)), "{path} {body}: {said}");
        }
        let (status, said) = send(&r, asks("/v1/messages", &key, say("none"))).await;
        assert_eq!((status, said["type"].as_str(), said["error"]["type"].as_str()), (StatusCode::NOT_FOUND, Some("error"), Some("not_found_error")));
        assert!(stand.asked.lock().unwrap().is_empty(), "none of it reached the runtime");
        let log = given.log(None, 100, None, "").unwrap();
        assert!(!serde_json::to_string(&log).unwrap().contains("192.168.1.1"), "an address asked for is not written down: {log:?}");
        settings.set("models.giveLoads", json!(false)).unwrap();
        let (_, said) = send(&r, asks("/v1/chat/completions", &key, say("small"))).await;
        assert_eq!(said["error"]["code"], "not_loaded");
        assert_eq!(stand.launches.load(Ordering::Relaxed), 0);

        // From elsewhere: over HTTPS, or through a proxy on this computer.
        let mut far = asks("/v1/chat/completions", &key, say("small"));
        far.extensions_mut().insert(OverHttps);
        assert_eq!(send(&r, far).await.1["error"]["code"], "only_this_computer");
        let mut proxied = asks("/v1/chat/completions", &key, say("small"));
        proxied.headers_mut().insert("x-forwarded-for", "100.64.0.7".parse().unwrap());
        assert_eq!(send(&r, proxied).await.1["error"]["code"], "only_this_computer");
        assert_eq!(given.log(None, 1, None, "").unwrap().lines[0].source, "100.64.0.7");

        // A page in a browser: not until the person allows it, and then its browser is told so.
        let page = |method: &str| request(method, "/v1/chat/completions").header("origin", "http://localhost:3000").header("access-control-request-headers", "authorization");
        assert_eq!(text(&r, page("OPTIONS").body(Body::empty()).unwrap()).await.0, StatusCode::FORBIDDEN);
        settings.set("models.giveOrigins", json!("http://localhost:3000")).unwrap();
        let (status, headers, _) = text(&r, page("OPTIONS").body(Body::empty()).unwrap()).await;
        assert_eq!(
            (status, headers["access-control-allow-origin"].to_str().unwrap(), headers["access-control-allow-headers"].to_str().unwrap()),
            (StatusCode::NO_CONTENT, "http://localhost:3000", "authorization")
        );
        settings.set("models.give", json!(false)).unwrap();
        assert_eq!(send(&r, asks("/v1/chat/completions", &key, say("small"))).await.1["error"]["code"], "turned_off");
    }

    #[tokio::test]
    async fn the_page_makes_a_key_once_and_takes_it_back() {
        let home = crate::testing::TempDir::new("demido-given-page");
        let (app, _) = world(&home);
        app.given.listens_at("http://127.0.0.1:7341".into(), None);
        let r = router(app);
        let mine = |method: &str, path: &str, body: Value| {
            request(method, path).header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
        };
        let (status, made) = send(&r, mine("POST", "/api/v1/given/keys", json!({ "name": "Editor" }))).await;
        assert_eq!(status, StatusCode::CREATED);
        let (secret, id) = (made["secret"].as_str().unwrap().to_string(), made["key"]["id"].as_str().unwrap().to_string());
        let (_, now) = send(&r, mine("GET", "/api/v1/given", json!({}))).await;
        assert_eq!((now["address"].as_str(), now["keys"][0]["name"].as_str()), (Some("http://127.0.0.1:7341/v1"), Some("Editor")));
        assert!(!now.to_string().contains(&secret));
        let (status, _) = send(&r, mine("PATCH", &format!("/api/v1/given/keys/{id}"), json!({ "name": "Other" }))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(send(&r, mine("DELETE", &format!("/api/v1/given/keys/{id}"), json!({}))).await.1["name"], "Other");
        assert_eq!(send(&r, asks("/v1/chat/completions", &secret, json!({}))).await.0, StatusCode::UNAUTHORIZED);
        assert!(send(&r, mine("GET", "/api/v1/given/log?limit=5", json!({}))).await.1["lines"].as_array().is_some_and(|l| !l.is_empty()));
    }
}
