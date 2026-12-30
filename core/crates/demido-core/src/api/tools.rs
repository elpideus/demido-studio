//! What others made, over the API (DECISIONS C14 to C29): MCP servers added, looked at, signed in to and tried by hand;
//! skills with their files; what is switched off, everywhere or in one session; and where new servers are found.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use sha2::Digest as _;

use super::*;
use crate::packages::external::{Answer, Server};
use crate::packages::servers::{Ask, By, NewServer, Removed};
use crate::packages::skills::{Skill, SkillGiven, SkillsChecked};
use crate::packages::{How, Packages, Progress, registry, signin};

/// The largest body skills are given in: 20 MB of files (`packages::skills`), in base64, with room for their names.
const MOST_SKILLS: usize = 30_000_000;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/tools/mcp", get(mcp_servers).post(mcp_server_add))
        .route("/tools/mcp/{name}", axum::routing::patch(mcp_server_set).delete(mcp_server_remove))
        .route("/tools/mcp/{name}/look", post(mcp_server_look))
        .route("/tools/mcp/{name}/agree", post(mcp_server_agree))
        .route("/tools/mcp/{name}/use", post(mcp_server_use))
        .route("/tools/mcp/{name}/stop", post(mcp_server_stop))
        .route("/tools/mcp/{name}/sign-in", post(mcp_server_sign_in).delete(mcp_server_sign_out))
        .route("/tools/sign-in/answer", post(sign_in_answer))
        .route("/tools/off", get(off).put(off_set))
        .route("/tools/skills", get(skills).post(skill_add).layer(axum::extract::DefaultBodyLimit::max(MOST_SKILLS)))
        .route("/tools/skills/check", post(skills_check).layer(axum::extract::DefaultBodyLimit::max(MOST_SKILLS)))
        .route("/tools/skills/{name}", axum::routing::delete(skill_remove))
        .route("/tools/skills/{name}/file", get(skill_file))
        .route("/tools/registry", get(registry))
}

// ───────── servers ─────────

/// The MCP servers the person added, each with what it has as it was last read (C14).
#[utoipa::path(get, path = "/api/v1/tools/mcp", tag = "tools", responses((status = 200, body = Vec<Server>)))]
pub(super) async fn mcp_servers(State(app): State<App>) -> Result<Json<Vec<Server>>> {
    Ok(Json(app.packages.servers()?))
}

/// Adds an MCP server: one that is started by a command, shut in the sandbox, or one at an address. It is asked for what
/// it has, and that is kept. One that wants a sign-in is added too, with nothing in it before the person signed in.
#[utoipa::path(post, path = "/api/v1/tools/mcp", tag = "tools", request_body = NewServer, responses((status = 200, body = Server), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn mcp_server_add(State(app): State<App>, Json(body): Json<NewServer>) -> Result<Json<Server>> {
    Ok(Json(app.packages.add_server(body, &app.chat.sandbox()).await?))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ServerSet {
    /// Whether models may read what the server has to read.
    models_read: Option<bool>,
    /// Whether models may use its prompts.
    models_use_prompts: Option<bool>,
    /// A tool of the server's, by the server's own name for it, and whether it goes ahead without asking (C25).
    tool: Option<String>,
    goes_ahead: Option<bool>,
}

/// What the person says of a server, or of one of its tools.
#[utoipa::path(patch, path = "/api/v1/tools/mcp/{name}", tag = "tools", params(("name" = String, Path, description = "The server's name")), request_body = ServerSet, responses((status = 200, body = Server), (status = 404, body = Problem)))]
pub(super) async fn mcp_server_set(State(app): State<App>, Path(name): Path<String>, Json(body): Json<ServerSet>) -> Result<Json<Server>> {
    let goes = body.tool.as_deref().zip(body.goes_ahead);
    Ok(Json(app.packages.set_server(&name, body.models_read, body.models_use_prompts, goes)?))
}

/// Removes an MCP server, with its keys and its sign-in: that is taken back at its service too, where the service can.
#[utoipa::path(delete, path = "/api/v1/tools/mcp/{name}", tag = "tools", params(("name" = String, Path, description = "The server's name")), responses((status = 200, body = Removed), (status = 404, body = Problem)))]
pub(super) async fn mcp_server_remove(State(app): State<App>, Path(name): Path<String>) -> Result<Json<Removed>> {
    Ok(Json(app.packages.remove_server(&name).await?))
}

/// Asks a server again what it has. What changed since the person said yes waits for them (`changed`).
#[utoipa::path(post, path = "/api/v1/tools/mcp/{name}/look", tag = "tools", params(("name" = String, Path, description = "The server's name")), responses((status = 200, body = Server), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn mcp_server_look(State(app): State<App>, Path(name): Path<String>) -> Result<Json<Server>> {
    Ok(Json(app.packages.read_again(&name, &app.chat.sandbox()).await?))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ServerAgreed {
    /// When what the person looked at was seen (`changed.seen_at`).
    seen_at: i64,
}

/// Yes to what a server changed, as the person saw it.
#[utoipa::path(post, path = "/api/v1/tools/mcp/{name}/agree", tag = "tools", params(("name" = String, Path, description = "The server's name")), request_body = ServerAgreed, responses((status = 200, body = Server), (status = 412, body = Problem)))]
pub(super) async fn mcp_server_agree(State(app): State<App>, Path(name): Path<String>, Json(body): Json<ServerAgreed>) -> Result<Json<Server>> {
    Ok(Json(app.packages.agree(&name, body.seen_at)?))
}

/// One thing the person has a server do: a tool, something to read, or a prompt.
#[derive(Deserialize, ToSchema)]
pub(super) struct ServerUse {
    /// A tool, by the server's own name for it.
    tool: Option<String>,
    /// Something to read, its blanks filled in.
    uri: Option<String>,
    prompt: Option<String>,
    /// What the tool or the prompt is given.
    #[serde(default)]
    #[schema(value_type = Object)]
    args: Value,
    /// A name for this use, by which it is stopped, and told of in `mcp.progress`.
    call: String,
    /// What the person answered to what the server asked, and what the server wants back with it.
    #[schema(value_type = Object)]
    answers: Option<Value>,
    state: Option<String>,
}

fn asked(tool: Option<String>, uri: Option<String>, prompt: Option<String>, args: Value) -> Result<Ask> {
    let args = if args.is_null() { json!({}) } else { args };
    match (tool, uri, prompt) {
        (Some(name), None, None) => Ok(Ask::Tool { name, args }),
        (None, Some(uri), None) => Ok(Ask::Read { uri }),
        (None, None, Some(name)) => Ok(Ask::Prompt { name, args }),
        _ => Err(Error::Invalid("Say one thing to do: a tool, something to read, or a prompt.".into())),
    }
}

/// What the person has a server do now. It is not to be stopped any more once this is gone, however it ended: a window
/// that was closed too.
struct Running(Arc<Packages>, String);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.end_call(&self.1);
    }
}

/// Uses a server by hand. What came back is the server's words: shown, and given to no model.
#[utoipa::path(post, path = "/api/v1/tools/mcp/{name}/use", tag = "tools", params(("name" = String, Path, description = "The server's name")), request_body = ServerUse, responses((status = 200, body = Answer), (status = 409, body = Problem), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn mcp_server_use(State(app): State<App>, Path(name): Path<String>, Json(body): Json<ServerUse>) -> Result<Json<Answer>> {
    let ask = asked(body.tool, body.uri, body.prompt, body.args)?;
    let stop = app.packages.begin_call(&body.call);
    let _running = Running(app.packages.clone(), body.call.clone());
    let progress = |p: Progress| app.events.tell("mcp.progress", Some(&name), json!({ "call": body.call, "done": p.done, "of": p.of, "said": p.told() }));
    let by = By { who: "window", folder: None, how: How { progress: Some(&progress), stop: Some(&stop), person: true }, answers: body.answers, state: body.state };
    Ok(Json(app.packages.ask_server(&name, &ask, &by, &app.chat.sandbox()).await?))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ServerStop {
    call: String,
}

/// Stops something the person has a server do. `false`: it was over.
#[utoipa::path(post, path = "/api/v1/tools/mcp/{name}/stop", tag = "tools", params(("name" = String, Path, description = "The server's name")), request_body = ServerStop, responses((status = 200, body = bool)))]
pub(super) async fn mcp_server_stop(State(app): State<App>, Path(_name): Path<String>, Json(body): Json<ServerStop>) -> Json<bool> {
    Json(app.packages.stop_call(&body.call))
}

/// What a server gives, to be shown to a model with a question of the person's (`About`).
pub(super) async fn server_shown(app: &App, name: &str, uri: Option<String>, prompt: Option<String>, args: Value) -> Result<crate::chat::Thing> {
    let server = app.packages.server(name)?;
    let title = match (&uri, &prompt) {
        (Some(uri), _) => server.resources.iter().find(|r| r.uri == *uri).map_or_else(|| uri.clone(), |r| r.title.clone().unwrap_or_else(|| r.name.clone())),
        (_, Some(p)) => server.prompts.iter().find(|x| x.name == *p).and_then(|x| x.title.clone()).unwrap_or_else(|| p.clone()),
        _ => server.called().to_string(),
    };
    let address = Some(format!("{} · {}", server.called(), uri.as_deref().or(prompt.as_deref()).unwrap_or_default()));
    let ask = asked(None, uri, prompt, args)?;
    let by = By { who: "window", folder: None, how: How { person: true, ..How::default() }, answers: None, state: None };
    let answer = app.packages.ask_server(name, &ask, &by, &app.chat.sandbox()).await?;
    if answer.asks.is_some() {
        return Err(Error::Invalid(format!("{} asks something before it gives this. Open it there first.", server.called())));
    }
    Ok(crate::chat::Thing { kind: "server", title, address, text: answer.told().map_err(Error::Invalid)? })
}

// ───────── signing in to a server ─────────

#[derive(Deserialize, ToSchema)]
pub(super) struct ServerSignInAsked {
    /// Demido's own id at the service, where the person made one there by hand: some services know no other way.
    #[schema(value_type = Option<Object>)]
    client: Option<signin::Client>,
}

/// Begins a sign-in to a server (C23): where the person goes for it, in a browser of their own.
#[utoipa::path(post, path = "/api/v1/tools/mcp/{name}/sign-in", tag = "tools", params(("name" = String, Path, description = "The server's name")), request_body = ServerSignInAsked, responses((status = 200, body = signin::Begun), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn mcp_server_sign_in(
    State(app): State<App>,
    Path(name): Path<String>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    https: Option<axum::Extension<OverHttps>>,
    Json(body): Json<ServerSignInAsked>,
) -> Result<Json<signin::Begun>> {
    let host = host_of(&headers, &uri).unwrap_or_default();
    // The browser that signs in comes back to where the window is. On this computer that is always written one way: a
    // service knows the address it was told, to the letter.
    let at = if over_https(https, host) { format!("https://{host}") } else { format!("http://127.0.0.1:{}", host.rsplit_once(':').map_or("80", |(_, port)| port)) };
    Ok(Json(app.packages.sign_in(&name, body.client, &format!("{at}{}", signin::COMES_BACK_TO)).await?))
}

#[derive(Serialize, ToSchema)]
pub(super) struct ServerSignedOut {
    server: Server,
    /// The service took the sign-in back. `false`: it did not, or has no way to. Left out where there was none.
    #[serde(skip_serializing_if = "Option::is_none")]
    taken_back: Option<bool>,
}

/// Signs out of a server, or lets go of a sign-in that was begun. The server stays.
#[utoipa::path(delete, path = "/api/v1/tools/mcp/{name}/sign-in", tag = "tools", params(("name" = String, Path, description = "The server's name")), responses((status = 200, body = ServerSignedOut), (status = 404, body = Problem)))]
pub(super) async fn mcp_server_sign_out(State(app): State<App>, Path(name): Path<String>) -> Result<Json<ServerSignedOut>> {
    let now = app.packages.server(&name)?;
    if app.packages.signing_in(&name) && !now.is_signed_in() {
        app.packages.stop_signing_in(&name);
        return Ok(Json(ServerSignedOut { server: now, taken_back: None }));
    }
    let (server, taken_back) = app.packages.sign_out(&name).await?;
    Ok(Json(ServerSignedOut { server, taken_back }))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct SignInAnswer {
    /// The address the browser ended at, whole.
    address: String,
}

/// The end of a sign-in by hand: the address a browser that cannot reach Demido ended at, copied from there.
#[utoipa::path(post, path = "/api/v1/tools/sign-in/answer", tag = "tools", request_body = SignInAnswer, responses((status = 200, body = Server), (status = 422, body = Problem)))]
pub(super) async fn sign_in_answer(State(app): State<App>, Json(body): Json<SignInAnswer>) -> Result<Json<Server>> {
    let answer = signin::Answer::from_address(&body.address)?;
    Ok(Json(app.packages.signed_in(&answer, &app.chat.sandbox()).await?))
}

/// Where a sign-in service sends the person's browser back to. That browser may hold no key of Demido's: what lets the
/// answer in is the one-time word that Demido put into the address it sent the person to.
pub(super) async fn signed_in(State(app): State<App>, Query(answer): Query<signin::Answer>) -> Response {
    let (status, title, said) = match app.packages.signed_in(&answer, &app.chat.sandbox()).await {
        Ok(server) => (StatusCode::OK, format!("Signed in to {}", server.called()), "You can close this page and go back to Demido.".to_string()),
        Err(e) => (StatusCode::BAD_REQUEST, "Not signed in".to_string(), e.to_string()),
    };
    page(status, &title, &said)
}

/// The one thing that runs in that page: what the service sent along leaves the browser's address, and with it its history.
const TIDY: &str = "history.replaceState(null,'','/tools/signed-in')";

/// A plain page of Demido's own, for a browser that is not in Demido. Nothing in it loads, or runs but `TIDY`.
fn page(status: StatusCode, title: &str, said: &str) -> Response {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let (title, said) = (safe(title), safe(said));
    // The page's rules let that one run by what it is, and nothing else.
    let mark = STANDARD.encode(sha2::Sha256::digest(TIDY));
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{title} · Demido</title><style>:root{{color-scheme:light dark}}body{{margin:0;min-height:100vh;display:grid;place-items:center;font:16px/1.5 system-ui,sans-serif}}main{{max-width:26rem;padding:2rem}}h1{{font-size:1.25rem;margin:0 0 .5rem}}p{{margin:0;opacity:.75}}</style></head><body><main><h1>{title}</h1><p>{said}</p></main><script>{TIDY}</script></body></html>"
    );
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
            (header::CONTENT_SECURITY_POLICY, format!("default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{mark}'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'")),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        html,
    )
        .into_response()
}

// ───────── on and off ─────────

/// What is switched off (C27): each `tool:<name>`, `server:<name>` or `skill:<name>`.
#[derive(Serialize, ToSchema)]
pub(super) struct ToolsOff {
    everywhere: std::collections::BTreeSet<String>,
    /// In the session that was asked about, on top of that.
    session: std::collections::BTreeSet<String>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct OffAsked {
    session: Option<String>,
}

fn off_now(app: &App, session: Option<&str>) -> Result<Json<ToolsOff>> {
    Ok(Json(ToolsOff { everywhere: app.packages.off()?, session: session.map(|s| app.sessions.tools_off(s)).transpose()?.unwrap_or_default() }))
}

/// What is switched off, everywhere and in a session.
#[utoipa::path(get, path = "/api/v1/tools/off", tag = "tools", params(OffAsked), responses((status = 200, body = ToolsOff)))]
pub(super) async fn off(State(app): State<App>, Query(asked): Query<OffAsked>) -> Result<Json<ToolsOff>> {
    off_now(&app, asked.session.as_deref())
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ToolOff {
    /// Each `tool:<name>`, `server:<name>` or `skill:<name>`: one, or several that belong together.
    what: Vec<String>,
    off: bool,
    /// Only in this session. Left out: everywhere.
    session: Option<String>,
}

/// Switches tools, servers or skills off without removing them, or on again. A model is not told of what is off.
#[utoipa::path(put, path = "/api/v1/tools/off", tag = "tools", request_body = ToolOff, responses((status = 200, body = ToolsOff), (status = 404, body = Problem)))]
pub(super) async fn off_set(State(app): State<App>, Json(body): Json<ToolOff>) -> Result<Json<ToolsOff>> {
    match body.session.as_deref() {
        Some(session) => {
            if body.off {
                body.what.iter().try_for_each(|w| app.packages.is_there(w))?;
            }
            body.what.iter().try_for_each(|w| app.sessions.set_tool_off(session, w, body.off))?;
            app.events.append("session.tool_switched", Some(session), json!({ "what": body.what, "off": body.off }))?;
        }
        None => drop(app.packages.switch_all(&body.what, body.off)?),
    }
    off_now(&app, body.session.as_deref())
}

// ───────── skills ─────────

/// The skills brought in, each with its files (C28).
#[utoipa::path(get, path = "/api/v1/tools/skills", tag = "tools", responses((status = 200, body = Vec<Skill>)))]
pub(super) async fn skills(State(app): State<App>) -> Result<Json<Vec<Skill>>> {
    Ok(Json(app.packages.skills()?))
}

/// The skills in what was given, checked, with what Demido's own reading finds in them. Nothing is kept.
#[utoipa::path(post, path = "/api/v1/tools/skills/check", tag = "tools", request_body = SkillGiven, responses((status = 200, body = SkillsChecked), (status = 422, body = Problem)))]
pub(super) async fn skills_check(State(app): State<App>, Json(body): Json<SkillGiven>) -> Result<Json<SkillsChecked>> {
    Ok(Json(places::blocking(move || app.packages.check_skills(&body)).await?))
}

/// Brings in skills: a `SKILL.md`, or a folder or a zip with one or more in it.
#[utoipa::path(post, path = "/api/v1/tools/skills", tag = "tools", request_body = SkillGiven, responses((status = 200, body = Vec<Skill>), (status = 422, body = Problem)))]
pub(super) async fn skill_add(State(app): State<App>, Json(body): Json<SkillGiven>) -> Result<Json<Vec<Skill>>> {
    Ok(Json(places::blocking(move || app.packages.add_skills(&body)).await?))
}

/// Removes a skill and its files.
#[utoipa::path(delete, path = "/api/v1/tools/skills/{name}", tag = "tools", params(("name" = String, Path, description = "The skill's name")), responses((status = 200, body = bool), (status = 404, body = Problem)))]
pub(super) async fn skill_remove(State(app): State<App>, Path(name): Path<String>) -> Result<Json<bool>> {
    app.packages.remove_skill(&name)?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct SkillFileAsked {
    path: String,
}

/// A file of a skill. A picture is given as one; whatever else it is, as plain text or bytes, never as a page.
#[utoipa::path(get, path = "/api/v1/tools/skills/{name}/file", tag = "tools", params(("name" = String, Path, description = "The skill's name"), SkillFileAsked), responses((status = 200, description = "The file"), (status = 404, body = Problem)))]
pub(super) async fn skill_file(State(app): State<App>, Path(name): Path<String>, Query(asked): Query<SkillFileAsked>) -> Result<Response> {
    let bytes = app.packages.skill_file(&name, &asked.path)?;
    let ends = asked.path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let kind = match ends.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ if std::str::from_utf8(&bytes).is_ok_and(|t| !t.contains('\0')) => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    Ok(([(header::CONTENT_TYPE, kind), (header::X_CONTENT_TYPE_OPTIONS, "nosniff"), (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox")], bytes).into_response())
}

// ───────── finding servers ─────────

#[derive(Deserialize, utoipa::IntoParams)]
pub(super) struct RegistryAsked {
    #[serde(default)]
    search: String,
    /// Where the next page begins, from the page before.
    cursor: Option<String>,
}

/// Servers in the official MCP registry (C29): asked for only when the person looks, and kept a day. What is said of a
/// server there was written by whoever put it there.
#[utoipa::path(get, path = "/api/v1/tools/registry", tag = "tools", params(RegistryAsked), responses((status = 200, body = registry::Page), (status = 502, body = Problem)))]
pub(super) async fn registry(State(app): State<App>, Query(asked): Query<RegistryAsked>) -> Result<Json<registry::Page>> {
    Ok(Json(app.packages.registry.search(&asked.search, asked.cursor.as_deref(), app.chat.web()).await?))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{KEY, app_whole, request, send};
    use super::*;
    use crate::packages::stand_in::StandIn;
    use axum::body::Body;
    use tower::ServiceExt;

    async fn asks(router: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let body = if body.is_null() { Body::empty() } else { Body::from(body.to_string()) };
        send(router, request(method, path).header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json").body(body).unwrap()).await
    }

    #[tokio::test]
    async fn things_are_switched_off_everywhere_or_in_one_session_and_told_apart() {
        let home = crate::testing::TempDir::new("demido-api-tools-off");
        let app = app_whole(&home);
        let session = app.sessions.create(None, "m").unwrap().id;
        let router = router(app);
        let (_, skill) = asks(&router, "POST", "/api/v1/tools/skills", json!({ "text": "---\nname: haiku\ndescription: Answer in a haiku.\n---\nFive, seven, five." })).await;
        assert_eq!(skill[0]["name"], "haiku", "{skill}");
        let (status, now) = asks(&router, "PUT", "/api/v1/tools/off", json!({ "what": ["skill:haiku", "tool:time"], "off": true })).await;
        assert_eq!((status, now), (StatusCode::OK, json!({ "everywhere": ["skill:haiku", "tool:time"], "session": [] })));
        let (_, now) = asks(&router, "PUT", "/api/v1/tools/off", json!({ "what": ["tool:calculate"], "off": true, "session": session })).await;
        assert_eq!(now["session"], json!(["tool:calculate"]));
        let (_, now) = asks(&router, "PUT", "/api/v1/tools/off", json!({ "what": ["tool:time"], "off": false })).await;
        assert_eq!(now, json!({ "everywhere": ["skill:haiku"], "session": [] }));
        assert_eq!(asks(&router, "GET", &format!("/api/v1/tools/off?session={session}"), Value::Null).await.1, json!({ "everywhere": ["skill:haiku"], "session": ["tool:calculate"] }));
        // What is not there cannot be switched, and nothing of the list is.
        let (status, said) = asks(&router, "PUT", "/api/v1/tools/off", json!({ "what": ["tool:time", "tool:nothing"], "off": true })).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{said}");
        assert_eq!(asks(&router, "GET", "/api/v1/tools/off", Value::Null).await.1["everywhere"], json!(["skill:haiku"]));
        // Nobody without the key.
        assert_eq!(send(&router, request("GET", "/api/v1/tools/off").body(Body::empty()).unwrap()).await.0, StatusCode::UNAUTHORIZED);
    }

    /// The page a sign-in service sends a browser to is open, as that browser may be signed in to nothing: only the
    /// one-time word lets an answer in, and what is said to it is never taken for markup.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_sign_in_comes_back_in_any_browser_once_and_shows_only_words() {
        let home = crate::testing::TempDir::new("demido-api-sign-in");
        let stand = StandIn::start(0).await;
        stand.set(|w| w.sign_in = Some("notes:read"));
        let mut app = app_whole(&home);
        app.packages = Arc::new(Packages::reaching(&home, app.events.clone(), vec![stand.authority()]).with_vault(Arc::new(Vault::in_file(&home))));
        let router = router(app);
        let (_, server) = asks(&router, "POST", "/api/v1/tools/mcp", json!({ "name": "notes", "address": stand.mcp() })).await;
        assert_eq!((server["name"].as_str(), server["tools"].as_array().map(Vec::len)), (Some("notes"), Some(0)), "{server}");
        let (_, begun) = asks(&router, "POST", "/api/v1/tools/mcp/notes/sign-in", json!({})).await;
        assert_eq!(begun["comes_back_to"], "http://127.0.0.1:7341/tools/signed-in", "{begun}");
        let back = stand.person_signs_in(begun["address"].as_str().unwrap()).await;
        let page = |at: String| {
            let router = router.clone();
            async move {
                let path = at.strip_prefix("http://127.0.0.1:7341").unwrap_or(&at).to_string();
                let answer = router.oneshot(request("GET", &path).body(Body::empty()).unwrap()).await.unwrap();
                let (status, rules) = (answer.status(), answer.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_string());
                (status, rules, String::from_utf8(axum::body::to_bytes(answer.into_body(), 100_000).await.unwrap().to_vec()).unwrap())
            }
        };
        let (status, _, said) = page("/tools/signed-in?state=guessed&error=access_denied&error_description=%3Cscript%3Ealert(1)%3C%2Fscript%3E".into()).await;
        assert!(status == StatusCode::BAD_REQUEST && said.contains("Not signed in") && !said.contains("<script>alert"), "{said}");
        let (status, rules, said) = page(back.clone()).await;
        assert!(status == StatusCode::OK && said.contains("Signed in to Paper Notes") && rules.contains("default-src 'none'"), "{said}");
        let (_, servers) = asks(&router, "GET", "/api/v1/tools/mcp", Value::Null).await;
        assert_eq!(servers[0]["tools"].as_array().map(Vec::len), Some(6), "{servers}");
        assert!(!servers.to_string().contains("access_token") && !servers.to_string().contains("refresh"), "{servers}");
        assert_eq!(page(back).await.0, StatusCode::BAD_REQUEST, "once");
        let (_, gone) = asks(&router, "DELETE", "/api/v1/tools/mcp/notes", Value::Null).await;
        assert_eq!(gone["taken_back"], true, "{gone}");
        assert!(!stand.taken_back().is_empty());
    }
}
