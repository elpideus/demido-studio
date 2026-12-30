//! The API, and the server that offers it.
//!
//! One API for every client. Paths start with `/api/v1`. JSON in, JSON out. An error is always
//! `{ "error": { "code", "message" } }`, and the message is written for a person.
//!
//! Every request passes the guard first:
//! 1. The `Host` must be this server. A page on another site that points a made-up name at this computer
//!    is refused here (the DNS-rebinding trick).
//! 2. API calls need the key (`Authorization: Bearer …`) or a session cookie. `health` and the API
//!    description are open, so a client can tell that a server is there before it has the key.
//! 3. A change made with a cookie must come from this server's own pages, and so must a WebSocket opened with one.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use axum::body::HttpBody;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_stream::{Stream, StreamExt};
use utoipa::{OpenApi, ToSchema};

use crate::auth::{Auth, By, Guest, LINK_LIFETIME, cookie_name};
use crate::chat::{Chat, ContextUse, Turn};
use crate::db::Db;
use crate::desktop::Appearance;
use crate::engine::{Engine, LocalModel, ModelList, ProcessLauncher};
use crate::events::{Event, EventLog};
use crate::jobs::kept_running;
use crate::kept::Kept;
use crate::paths::Paths;
use crate::permissions;
use crate::providers::{Account, ProviderAccount, ProviderView, Providers, RemoteModel, Spending};
use crate::runtime::{Available, Installed, Progress, Runtimes, Source, Status};
use crate::sessions::{Change, Message, Session, Sessions, Summary, Task};
use crate::settings::{Entry, Section, Settings};
use crate::system::{Advice, SystemInfo};

mod apps;
mod browser;
mod charts;
mod desk;
mod email;
mod files;
mod given;
mod models;
mod news;
mod own_servers;
mod places;
mod schedules;
mod search_all;
mod setup;
mod smaller;
pub mod stop;
mod tools;
mod voice;
mod wallpaper;
mod window;
use crate::ui::Ui;
use crate::vault::{Vault, VaultView};
use crate::{Error, Result, VERSION, now_ms};
use stop::Why;

/// The parts of the core that work without a server: what the command line uses directly.
pub struct Core {
    pub settings: Arc<Settings>,
    pub events: Arc<EventLog>,
    pub auth: Arc<Auth>,
    pub runtimes: Arc<Runtimes>,
    pub engine: Arc<Engine>,
    pub sessions: Arc<Sessions>,
    pub chat: Arc<Chat>,
    pub hub: Arc<crate::hub::Hub>,
    pub given: Arc<crate::given::Given>,
    /// Sight lent to a model made without it (L37).
    pub sight: Arc<crate::sight::Sight>,
    /// Models elsewhere, and the vault that keeps their keys.
    pub providers: Arc<Providers>,
    /// Schedules and monitors, and what runs them (DECISIONS section J).
    pub scheduler: Arc<crate::schedules::Scheduler>,
    /// Voice mode's files and conversations (DECISIONS V7).
    pub voice: Arc<crate::voice::Voice>,
    /// The browser a model drives (DECISIONS Z).
    pub browser: Arc<crate::browser::Browser>,
    /// The person's mail (DECISIONS Y).
    pub mail: Arc<crate::email::Mail>,
    /// Bots for Telegram and Discord (DECISIONS G12).
    pub bots: Arc<crate::bots::Bots>,
    /// The person's own WhatsApp, Telegram and Discord accounts (DECISIONS G17).
    pub linked: Arc<crate::linked::Linked>,
    /// Prices, indicators and Pine-compatible scripts (DECISIONS M).
    pub markets: Arc<crate::markets::Markets>,
    /// The tools the person installed (DECISIONS C6).
    pub packages: Arc<crate::packages::Packages>,
    /// The person's characters (DECISIONS E).
    pub characters: Arc<crate::characters::Characters>,
    /// The desktop of each computer: its windows (research note 44).
    pub layouts: Arc<crate::desktop::Layouts>,
    /// The themes the person added (DECISIONS I7).
    pub themes: Arc<crate::themes::Themes>,
    /// The places of Files and the vaults (DECISIONS I8 to I10).
    pub vaults: Arc<crate::vaults::Vaults>,
    /// The pictures the person added as wallpapers (DECISIONS I12).
    pub wallpapers: Arc<crate::wallpaper::Pictures>,
    /// The person's apps (DECISIONS I14).
    pub apps: Arc<crate::apps::Apps>,
    /// The windows of Demido that are open now (DECISIONS I42).
    pub desk: Arc<crate::desk::Desk>,
    /// Demido updating itself (DECISIONS F21 to F23).
    pub updates: Arc<crate::updates::Updates>,
    /// Signing in from elsewhere (DECISIONS F24 to F27).
    pub signin: Arc<crate::signin::SignIn>,
}

impl Core {
    pub fn open(paths: &Paths) -> Result<Self> {
        paths.ensure()?;
        let db = Arc::new(Db::open(&paths.db())?);
        let events = Arc::new(EventLog::new(db.clone()));
        let settings = Arc::new(Settings::load(db.clone(), events.clone())?);
        let (settings_for_updates, events_for_updates, db_for_signin) = (settings.clone(), events.clone(), db.clone());
        let auth = Arc::new(Auth::open(&paths.key())?);
        let runtimes = Arc::new(Runtimes::new(paths.home(), events.clone(), runtime_source())?);
        let engine = Arc::new(Engine::new(paths.home(), runtimes.clone(), settings.clone(), events.clone(), Arc::new(ProcessLauncher)).with_db(db.clone()));
        let vault = Arc::new(Vault::open(paths.home()));
        let providers = Arc::new(Providers::new(db.clone(), vault.clone(), settings.clone(), events.clone()).with_programs(paths.home(), Arc::new(crate::programs::ProcessSpawner)));
        let sessions = Arc::new(Sessions::new(db.clone()));
        let schedules = Arc::new(crate::schedules::Schedules::new(db.clone()));
        let characters = Arc::new(crate::characters::Characters::new(db.clone()));
        let servers = Arc::new(crate::servers::Servers::new(paths.home(), std::env::current_exe().ok().filter(|p| p.file_stem().is_some_and(|s| s == "demido")), events.clone()));
        let web =
            Arc::new(crate::web::Web::new(Some(paths.home().join("cache").join("web"))).reading_pdfs_apart(std::env::current_exe().ok()).with_settings(settings.clone()).with_servers(servers.open()));
        let browser = crate::browser::Browser::new(paths.home(), web.clone(), events.clone()).with_profiles(db.clone(), settings.clone()).with_servers(servers.open()).shared();
        let mail = Arc::new(crate::email::Mail::new(db.clone(), vault.clone(), events.clone()).with_settings(settings.clone()));
        let bots_db = db.clone();
        let packages = Arc::new(crate::packages::Packages::new(paths.home(), events.clone()).with_vault(vault.clone()));
        let markets = Arc::new(crate::markets::Markets::new(crate::markets::Feeds::default(), db.clone()).with_vault(vault.clone()));
        let linked = Arc::new(crate::linked::Linked::new(bots_db.clone(), providers.vault().clone(), events.clone(), paths.home().to_path_buf()));
        let themes = Arc::new(crate::themes::Themes::new(paths.home()));
        let wallpapers = Arc::new(crate::wallpaper::Pictures::new(paths.home()));
        let apps = Arc::new(crate::apps::Apps::new(paths.home()));
        let places = Arc::new(crate::places::Places::new(db.clone(), paths.home()));
        let vaults = Arc::new(crate::vaults::Vaults::new(places, events.clone(), paths.home().join("deleted")));
        let desk = Arc::new(crate::desk::Desk::new(events.clone()));
        let chat = Arc::new(
            Chat::new(sessions.clone(), engine.clone(), events.clone(), settings.clone())
                .with_providers(providers.clone())
                .keeping_programs_in(paths.home().join("programs").join("sessions"))
                .keeping_in(paths.home().join("saved-folders"))
                .keeping_outputs_in(paths.home().join("outputs"))
                .keeping_pictures_in(paths.home().join("pictures"))
                .with_sandbox(crate::sandbox::Sandbox::find_for(paths.home(), std::env::current_exe().ok()))
                .with_web(web.clone())
                .with_browser(browser.clone())
                .with_mail(mail.clone())
                .with_linked(linked.clone())
                .with_schedules(schedules.clone())
                .with_characters(characters.clone())
                .with_packages(packages.clone())
                .with_servers(servers)
                .with_themes(themes.clone())
                .with_wallpapers(wallpapers.clone())
                .with_apps(apps.clone())
                .with_desk(desk.clone())
                .with_vaults(vaults.clone()),
        );
        let hub = Arc::new(crate::hub::Hub::new(paths.home().join("models"), events.clone()).with_vault(vault).with_settings(settings.clone()));
        hub.used_by(engine.clone());
        let given = Arc::new(crate::given::Given::new(db.clone(), settings.clone(), events.clone()));
        let sight = Arc::new(crate::sight::Sight::new(paths.home(), hub.clone(), engine.clone(), events.clone()));
        let scheduler = Arc::new(crate::schedules::Scheduler::new(schedules, sessions.clone(), chat.clone(), events.clone()));
        let voice = Arc::new(crate::voice::Voice::new(paths.home().join("voice"), std::env::current_exe().ok(), events.clone()));
        let bots = Arc::new(crate::bots::Bots::new(bots_db, providers.vault().clone(), events.clone(), chat.clone()));
        let layouts = Arc::new(crate::desktop::Layouts::new(db.clone()));
        Ok(Self {
            settings,
            events,
            auth,
            runtimes,
            engine,
            sessions,
            chat,
            hub,
            given,
            sight,
            providers,
            scheduler,
            voice,
            browser,
            mail,
            bots,
            linked,
            markets,
            packages,
            characters,
            layouts,
            themes,
            vaults,
            wallpapers,
            apps,
            desk,
            updates: Arc::new(crate::updates::Updates::new(paths.home(), settings_for_updates, events_for_updates.clone())),
            signin: Arc::new(crate::signin::SignIn::new(db_for_signin, events_for_updates)),
        })
    }
}

/// Where the runtime's files come from: its publisher.
///
/// A development build can be pointed at a stand-in on this computer (`DEMIDO_DEV_RUNTIME_SOURCE`), to try
/// the whole installation without the internet. A release build has no such switch: the address that decides
/// which program gets installed is not something to leave open.
fn runtime_source() -> Source {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("DEMIDO_DEV_RUNTIME_SOURCE") {
        let base = base.trim_end_matches('/').to_string();
        tracing::warn!("Development build: runtime files come from a stand-in publisher at {base}, not from llama.cpp's releases.");
        return Source { api: base.clone(), repo: "o/r".into(), downloads: format!("{base}/dl/") };
    }
    Source::default()
}

#[derive(Clone)]
pub struct App {
    pub settings: Arc<Settings>,
    /// What an entry that starts this server with the computer starts (DECISIONS F20).
    pub start: Arc<crate::startup::Start>,
    pub events: Arc<EventLog>,
    pub auth: Arc<Auth>,
    pub runtimes: Arc<Runtimes>,
    pub engine: Arc<Engine>,
    pub sessions: Arc<Sessions>,
    pub chat: Arc<Chat>,
    pub hub: Arc<crate::hub::Hub>,
    pub given: Arc<crate::given::Given>,
    pub sight: Arc<crate::sight::Sight>,
    pub providers: Arc<Providers>,
    pub scheduler: Arc<crate::schedules::Scheduler>,
    pub voice: Arc<crate::voice::Voice>,
    pub browser: Arc<crate::browser::Browser>,
    pub mail: Arc<crate::email::Mail>,
    pub bots: Arc<crate::bots::Bots>,
    pub linked: Arc<crate::linked::Linked>,
    pub markets: Arc<crate::markets::Markets>,
    pub packages: Arc<crate::packages::Packages>,
    /// The person's characters (DECISIONS E).
    pub characters: Arc<crate::characters::Characters>,
    /// The desktop of each computer: its windows (research note 44).
    pub layouts: Arc<crate::desktop::Layouts>,
    /// The themes the person added (DECISIONS I7).
    pub themes: Arc<crate::themes::Themes>,
    /// The places of Files and the vaults (DECISIONS I8 to I10).
    pub vaults: Arc<crate::vaults::Vaults>,
    /// The pictures the person added as wallpapers (DECISIONS I12).
    pub wallpapers: Arc<crate::wallpaper::Pictures>,
    /// The person's apps (DECISIONS I14).
    pub apps: Arc<crate::apps::Apps>,
    /// The windows of Demido that are open now (DECISIONS I42).
    pub desk: Arc<crate::desk::Desk>,
    /// Demido updating itself (DECISIONS F21 to F23).
    pub updates: Arc<crate::updates::Updates>,
    /// Signing in from elsewhere (DECISIONS F24 to F27).
    pub signin: Arc<crate::signin::SignIn>,
    /// Changes to the window, made while it runs (DECISIONS I21).
    pub adapt: Arc<crate::adapt::Adapt>,
    /// Which runtime build suits this computer. Worked out once: the hardware does not change while the server runs.
    pub advice: Arc<tokio::sync::OnceCell<Advice>>,
    /// This computer as last read. Memory in use moves, so it is kept only for seconds.
    pub system: Arc<Kept<SystemInfo>>,
    /// The desktop's look as last read.
    pub appearance: Arc<Kept<Appearance>>,
    pub ui: Ui,
    pub started: Instant,
    /// The names this server answers to, for example `127.0.0.1:7341`. Empty means any (not loopback).
    pub hosts: Arc<Vec<String>>,
    /// Where the files a person deletes in the window are kept for 30 days, a folder for each session.
    pub deleted_in: PathBuf,
    /// Asked to stop from the API (the desktop shell's Stop, `demido stop`, an update): the same as the system's stop
    /// signal, and why.
    pub stop: Arc<stop::Stop>,
    /// Demido's own folder.
    pub home: PathBuf,
}

// ───────── errors ─────────

#[derive(Serialize, ToSchema)]
pub struct Problem {
    pub error: ProblemDetail,
}
#[derive(Serialize, ToSchema)]
pub struct ProblemDetail {
    /// A short, stable word for programs: `no_key`, `unknown_setting`, `invalid`.
    pub code: String,
    /// What went wrong and what to do, for a person.
    pub message: String,
    /// Asked again before this many seconds went by, the answer is the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_s: Option<u64>,
}

fn problem(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (status, Json(Problem { error: ProblemDetail { code: code.into(), message: message.into(), retry_after_s: None } })).into_response()
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Error::UnknownSetting(_) => (StatusCode::NOT_FOUND, "unknown_setting"),
            Error::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
            Error::TooLong(_) => (StatusCode::UNPROCESSABLE_ENTITY, "too_long"),
            Error::Changed(_) => (StatusCode::PRECONDITION_FAILED, "changed"),
            Error::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            Error::Busy(_) => (StatusCode::CONFLICT, "busy"),
            Error::Locked(_) => (StatusCode::LOCKED, "locked"),
            Error::Keyring(_) => (StatusCode::LOCKED, "keyring"),
            Error::Unsure(_) => (StatusCode::GATEWAY_TIMEOUT, "not_known"),
            Error::Stopped(_) => (StatusCode::CONFLICT, "stopped"),
            Error::Net(_) => (StatusCode::BAD_GATEWAY, "unreachable"),
            Error::TooFast { .. } => (StatusCode::TOO_MANY_REQUESTS, "too_fast"),
            Error::Json(_) => (StatusCode::BAD_REQUEST, "bad_json"),
            Error::Db(_) | Error::Io(_) | Error::Other(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        };
        // Said to whoever asked, in words. Where another computer did not answer, those name it: a page read, a mail
        // server, a server of the person's own. The log only says that one did not (F45).
        match status {
            StatusCode::INTERNAL_SERVER_ERROR => tracing::error!("{}", crate::refused::whole(&self)),
            _ if status.is_server_error() => tracing::warn!("Another computer did not answer, or refused ({code})."),
            _ => {}
        }
        if let Error::TooFast { wait, .. } = &self {
            let seconds = wait.as_secs_f64().ceil() as u64;
            let said = Problem { error: ProblemDetail { code: code.into(), message: self.to_string(), retry_after_s: Some(seconds) } };
            return (status, [(header::RETRY_AFTER, seconds.to_string())], Json(said)).into_response();
        }
        problem(status, code, self.to_string())
    }
}

// ───────── the guard ─────────

/// The name a request was sent to: its `Host` header, or in HTTP/2 (which HTTPS speaks) its `:authority`.
fn host_of<'a>(headers: &'a HeaderMap, uri: &'a axum::http::Uri) -> Option<&'a str> {
    headers.get(header::HOST).and_then(|h| h.to_str().ok()).or_else(|| uri.authority().map(|a| a.as_str()))
}

/// Who a request was let in as.
#[derive(Clone, Debug)]
enum LetIn {
    Key,
    /// A paired device, by its id.
    Device(String),
    /// A browser, by the fingerprints of the sessions it brought.
    Browser(Vec<String>),
}

impl LetIn {
    /// Comes back once it is let in no more: the browser signed out, the device let go.
    async fn gone(self, app: App) {
        // A session also ends by its age, which nobody says.
        const LOOKED_AT_LEAST_EVERY: std::time::Duration = std::time::Duration::from_secs(3600);
        let mut changes = app.auth.changes();
        while self.still(&app) {
            let _ = tokio::time::timeout(LOOKED_AT_LEAST_EVERY, changes.changed()).await;
        }
    }

    /// Whether it still is.
    fn still(&self, app: &App) -> bool {
        match self {
            LetIn::Key => true,
            LetIn::Device(id) => app.signin.is_paired(id),
            LetIn::Browser(prints) => app.auth.any_in(prints),
        }
    }

    /// An answer that is still coming once it is handed over (a download, the event stream, a file on its way from a
    /// service) ends when whoever asked for it is let in no more (F40). Here for all of them, so that none is forgotten.
    fn hears(self, app: App, answer: Response) -> Response {
        // What is there whole is on its way already.
        if matches!(self, LetIn::Key) || answer.body().size_hint().exact().is_some() {
            return answer;
        }
        // News may end at any time. Of anything else a part must not pass for the whole: it breaks off.
        let news = answer.headers().get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"text/event-stream"));
        let (head, body) = answer.into_parts();
        let (mut rest, mut gone, mut over) = (body.into_data_stream(), Box::pin(self.gone(app)), false);
        let body = futures_util::stream::poll_fn(move |cx| {
            use std::task::Poll;
            if over {
                return Poll::Ready(None);
            }
            // Asked before each piece: a file is read as fast as it is taken, and there is always a next one.
            if gone.as_mut().poll(cx).is_ready() {
                over = true;
                return Poll::Ready((!news).then(|| Err(axum::Error::new("signed out"))));
            }
            futures_util::StreamExt::poll_next_unpin(&mut rest, cx)
        });
        Response::from_parts(head, axum::body::Body::from_stream(body))
    }

    /// The window of Demido that opened a WebSocket. A page gives one no headers of its own, so the window names itself in its
    /// address. The rest is as for `AtWindow`: only a browser that is signed in has windows, and `guard` let it in from
    /// Demido's own page.
    fn window_named(&self, said: Option<&str>) -> Option<String> {
        matches!(self, LetIn::Browser(_)).then_some(said).flatten().and_then(window_name)
    }

    /// Does this for as long as it is let in: what a browser holds open is asked for once, and would go on after it was
    /// signed out. Whether it was done to its end; if not, it is dropped where it was.
    async fn for_as_long(self, app: App, what: impl Future<Output = ()>) -> bool {
        tokio::select! {
            () = what => true,
            () = self.gone(app) => false,
        }
    }
}

/// The window of Demido a request comes from (DECISIONS I42), by the name it gave itself as it was loaded. Only `guard`
/// makes one: for a browser signed in here, at Demido's own page. Whoever has the key or a device's token and names a
/// window is a program that says so, and is none.
#[derive(Clone)]
pub struct AtWindow(pub String);
/// The header a window names itself in.
const WINDOW_HEADER: &str = "x-demido-window";
/// A window as a handler asks for it: none, for everyone else.
type FromWindow = Option<axum::Extension<AtWindow>>;

/// The window something is said from, which the person is then at.
fn said_from<'a>(app: &App, at: &'a FromWindow) -> Option<&'a str> {
    let window = window_of(at)?;
    app.desk.used(window);
    Some(window)
}

/// The window's name, for what takes one.
fn window_of(at: &FromWindow) -> Option<&str> {
    at.as_ref().map(|axum::Extension(AtWindow(window))| window.as_str())
}

/// A window's own name: letters, digits and dashes, as a window makes one.
fn window_name(said: &str) -> Option<String> {
    ((8..=64).contains(&said.len()) && said.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| said.to_string())
}

fn not_let_in() -> Response {
    problem(StatusCode::UNAUTHORIZED, "no_key", "This needs the key. Programs on this computer read it from Demido's data folder; a browser gets in with `demido open`.")
}

async fn guard(State(app): State<App>, mut req: Request, next: Next) -> Response {
    // Of a browser's cookies, only the sessions made at the address it is at go on: all that is asked of them after
    // (how fresh a sign-in is, which browser stays signed in) is asked of those.
    let at = crate::auth::signed_in_at(host_of(req.headers(), req.uri()).unwrap_or(""), req.extensions().get::<OverHttps>().is_some());
    // Over HTTP/2 a browser may send each cookie in a header of its own.
    let cookies = req.headers().get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join("; ");
    let good = app.auth.good_at(Some(&cookies), &at).and_then(|c| header::HeaderValue::from_str(&c).ok());
    let signed_in = good.is_some();
    match good {
        Some(cookies) => req.headers_mut().insert(header::COOKIE, cookies),
        None => req.headers_mut().remove(header::COOKIE),
    };
    let headers = req.headers();
    let text = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let host = host_of(headers, req.uri()).unwrap_or("");
    if !app.hosts.is_empty() && !app.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        return problem(StatusCode::FORBIDDEN, "wrong_host", format!("This server does not answer to \"{host}\". Use {}.", app.hosts[0]));
    }
    let api = req.uri().path().starts_with("/api/");
    let path = req.uri().path();
    // Signing in from elsewhere (F24 to F26) is how a browser or a device gets in: it cannot need being in already.
    let signing_in =
        matches!(path, "/api/v1/sign-in" | "/api/v1/sign-in/passkey/start" | "/api/v1/sign-in/passkey/finish" | "/api/v1/sign-in/password") || (path == "/api/v1/pair" && req.method() == Method::POST);
    let needs_key = path.starts_with("/api/") && path != "/api/v1/health" && path != "/api/v1/openapi.json" && !signing_in;
    let mut at_window = None;
    let mut let_in = None;
    let changes = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if needs_key {
        // The key, or a paired device's token (F26), or a browser's session.
        let device = || text(header::AUTHORIZATION).and_then(|h| h.strip_prefix("Bearer ")).and_then(|t| app.signin.device(t.trim()));
        let who = if app.auth.bearer_ok(text(header::AUTHORIZATION)) {
            LetIn::Key
        } else if let Some(id) = device() {
            LetIn::Device(id)
        } else if signed_in {
            LetIn::Browser(app.auth.prints(text(header::COOKIE)))
        } else {
            return not_let_in();
        };
        // A browser sends cookies along with requests that other sites trigger. A change must come from our own pages. So
        // must a WebSocket: it is asked for with a GET, and any page may open one here and read all that comes. A page
        // of another program on this computer brings our cookie too: to a browser, another port is the same site.
        let socket = headers.contains_key(header::UPGRADE);
        if let LetIn::Browser(sessions) = &who
            && (changes || socket)
        {
            let own = text(header::ORIGIN).and_then(|o| o.split("://").nth(1)).is_some_and(|o| o.eq_ignore_ascii_case(host));
            if !own {
                let what = if changes { "change" } else { "connection" };
                return problem(StatusCode::FORBIDDEN, "wrong_origin", format!("This {what} did not come from Demido's own pages, so it was refused."));
            }
            at_window = headers.get(WINDOW_HEADER).and_then(|v| v.to_str().ok()).and_then(window_name);
            if let Some(window) = &at_window {
                app.desk.is_in(window, sessions);
            }
        }
        let_in = Some(who.clone());
        req.extensions_mut().insert(who);
    }
    if let Some(window) = at_window {
        req.extensions_mut().insert(AtWindow(window));
    }
    let mut res = next.run(req).await;
    if let Some(who) = let_in {
        // Signed out while the answer was being found: what was asked for is not given any more. What was to be done is
        // done, and says so, as signing out itself does.
        if !changes && !who.still(&app) {
            return not_let_in();
        }
        res = who.hears(app, res);
    }
    // What the API says is true now and may not be a second later. A browser must not keep it.
    // (Keeping answers is done on purpose, in the core and in the UI's own store, never by accident in between.)
    if api && !res.headers().contains_key(header::CACHE_CONTROL) {
        res.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    }
    res
}

// ───────── what the API offers ─────────

#[derive(Serialize, ToSchema)]
pub struct Health {
    /// Always `ok` when the server answers.
    pub status: String,
    pub version: String,
    pub uptime_s: u64,
}

/// Stops the server as the system's stop signal would: loaded models unloaded, the browser and the bots ended,
/// requests under way given a moment. Schedules do not run until it is started again.
#[utoipa::path(post, path = "/api/v1/server/stop", tag = "server", responses((status = 202, body = bool)))]
async fn server_stop(State(app): State<App>) -> (StatusCode, Json<bool>) {
    let _ = app.events.append("server.stop_asked", None, json!({}));
    app.stop.now(Why::Asked);
    (StatusCode::ACCEPTED, Json(true))
}

/// Starts the server again, as it was started (F30): what a change to where it listens needs, from `demido server
/// expose` or Settings. The service manager that started it is asked, or the program started again, waiting for this
/// one to stop. Never while a session is being answered.
#[utoipa::path(post, path = "/api/v1/server/restart", tag = "server", responses((status = 202, body = bool), (status = 422, body = Problem)))]
async fn server_restart(State(app): State<App>) -> Result<(StatusCode, Json<bool>)> {
    if app.chat.anyone_answering() {
        return Err(Error::Invalid("A session is being answered: start the server again when it is done, or stop it first.".into()));
    }
    // What the server started again would refuse is said now, while this one still answers: started again with the
    // same options, it reads the settings as they are now.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let given = |flag: &str| {
        args.iter().enumerate().find_map(|(i, a)| match a.strip_prefix(flag) {
            Some("") => args.get(i + 1).cloned(),
            Some(rest) => rest.strip_prefix('=').map(str::to_string),
            None => None,
        })
    };
    let address = given("--listen").map_or_else(|| app.settings.value::<String>("server.address"), Ok)?;
    let remote = given("--remote").map_or_else(|| app.settings.value::<String>("server.remote"), Ok)?;
    listening_plan(&app.home, &app.settings, &app.events, &address, &remote, true)
        .map_err(|e| Error::Invalid(format!("The server was not started again: it would not start as the settings are now. {e}")))?;
    let _ = app.events.append("server.restart_asked", None, json!({}));
    crate::updates::Server::start_again(&app, Why::Restart).inspect_err(|e| {
        let _ = app.events.append("server.restart_failed", None, json!({ "problem": e.to_string() }));
    })?;
    Ok((StatusCode::ACCEPTED, Json(true)))
}

impl crate::updates::Server for App {
    fn shut_when_idle(&self) -> bool {
        self.chat.shut_when_idle()
    }

    fn open_again(&self) {
        self.stop.no_more();
        self.chat.open_again();
    }

    fn start_again(&self, why: Why) -> Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        // Said before the service manager is asked: its signal may come before its answer.
        self.stop.expect(why);
        match self.updates.restart(&args, why) {
            // A moment later, so that whoever asked for it hears that it was heard.
            Ok(true) => {
                let stop = self.stop.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    stop.now(why);
                });
                Ok(())
            }
            Ok(false) => Ok(()),
            Err(e) => {
                self.stop.no_more();
                Err(e)
            }
        }
    }

    fn stopping(&self) -> bool {
        self.stop.has_begun()
    }
}

/// Demido's own updates (DECISIONS F21 to F23): this version, the channel, what is offered, and how this Demido is
/// updated.
#[utoipa::path(get, path = "/api/v1/updates", tag = "server", responses((status = 200, body = crate::updates::UpdatesNow)))]
async fn updates_now(State(app): State<App>) -> Json<crate::updates::UpdatesNow> {
    Json(crate::updates::UpdatesNow { answering: app.chat.anyone_answering(), ..app.updates.now() })
}

/// Asks the project's releases now what the newest version is, on the person's channel.
#[utoipa::path(post, path = "/api/v1/updates/check", tag = "server", responses((status = 200, body = crate::updates::UpdatesNow)))]
async fn updates_check(State(app): State<App>) -> Result<Json<crate::updates::UpdatesNow>> {
    let now = app.updates.check().await?;
    Ok(Json(crate::updates::UpdatesNow { answering: app.chat.anyone_answering(), ..now }))
}

#[derive(Deserialize, ToSchema)]
struct UpdateWhen {
    /// Do not wait for what is being answered: it is stopped, and what was written of it is kept.
    #[serde(default)]
    now: bool,
}

/// Starts installing the version offered, in the background: downloaded, checked against the project's key, tried on a
/// copy of the database, put in place, and the server started again as it was started. How it goes is in `GET /updates`
/// (`installing`, then `problem` if it failed). What is being answered when it is ready is waited for; `now` does not
/// wait, also when sent while it waits already.
#[utoipa::path(post, path = "/api/v1/updates/install", tag = "server", request_body = Option<UpdateWhen>, responses((status = 202, body = crate::updates::UpdatesNow), (status = 422, body = Problem)))]
async fn updates_install(State(app): State<App>, when: Option<Json<UpdateWhen>>) -> Result<(StatusCode, Json<crate::updates::UpdatesNow>)> {
    let now = when.is_some_and(|Json(w)| w.now);
    if !(now && app.updates.hurry()) {
        // What would refuse it is said now; what goes wrong later is in its state.
        app.updates.can_install()?;
        let app = app.clone();
        tokio::spawn(async move { app.updates.install(&app, now).await });
    }
    Ok((StatusCode::ACCEPTED, Json(app.updates.now())))
}

/// Goes back to the version before the last update, which is kept until the next (`before` in `GET /updates`): the
/// server stops, and starts again as that version. When that one cannot read the database as it is now, it gets the copy
/// made before the update, and the newer one is kept beside it. Waits as an install does.
#[utoipa::path(post, path = "/api/v1/updates/back", tag = "server", request_body = Option<UpdateWhen>, responses((status = 202, body = crate::updates::UpdatesNow), (status = 422, body = Problem)))]
async fn updates_back(State(app): State<App>, when: Option<Json<UpdateWhen>>) -> Result<(StatusCode, Json<crate::updates::UpdatesNow>)> {
    let now = when.is_some_and(|Json(w)| w.now);
    if !(now && app.updates.hurry()) {
        app.updates.can_go_back()?;
        let app = app.clone();
        tokio::spawn(async move { app.updates.go_back(&app, now).await });
    }
    Ok((StatusCode::ACCEPTED, Json(app.updates.now())))
}

/// Is a Demido server here? Needs no key.
#[utoipa::path(get, path = "/api/v1/health", tag = "server", responses((status = 200, body = Health)))]
async fn health(State(app): State<App>) -> Json<Health> {
    Json(Health { status: "ok".into(), version: VERSION.into(), uptime_s: app.started.elapsed().as_secs() })
}

#[derive(Deserialize)]
struct FreshQuery {
    fresh: Option<bool>,
}

/// What this computer has, and which model runtime suits it. A reading is kept for five seconds;
/// `fresh=true` reads again now.
#[utoipa::path(get, path = "/api/v1/system", tag = "system", params(("fresh" = Option<bool>, Query, description = "Read again now, even if a reading is seconds old")), responses((status = 200, body = SystemInfo), (status = 401, body = Problem)))]
async fn system(State(app): State<App>, Query(q): Query<FreshQuery>) -> Json<SystemInfo> {
    Json(app.system_info(q.fresh.unwrap_or(false)).await)
}

/// What the desktop of this computer looks like: its accent colour, when it has one and says so.
/// Only means something to a window on the same computer as the core.
#[utoipa::path(get, path = "/api/v1/system/appearance", tag = "system", responses((status = 200, body = Appearance), (status = 401, body = Problem)))]
async fn appearance(State(app): State<App>) -> Json<Appearance> {
    // A window asks when it gets the focus back, often twice in the same instant. One asking serves both.
    Json(app.appearance.get(false, || async { tokio::task::spawn_blocking(crate::desktop::read).await.expect("asking the desktop does not panic") }).await)
}

// ───────── the model runtime ─────────

impl App {
    /// This computer. Reading it asks the graphics driver, which takes a moment, so a reading is kept for a
    /// few seconds and shared by everyone who asks meanwhile. `fresh` reads again now.
    /// What of this computer decides whether a model fits: its graphics memory, its memory, what is kept free,
    /// and the context models are loaded with.
    async fn machine(&self) -> crate::hub::Machine {
        let system = self.system_info(false).await;
        let ram_mb = (system.memory.total_gb * 1024.0) as u64;
        // A card's own memory; graphics that share the computer's memory (Apple) may use about three quarters of it.
        let own = system.gpus.iter().filter_map(|g| g.vram_gb).fold(0.0, f64::max);
        let shared = system.gpus.iter().any(|g| g.shares_memory && g.vendor == "apple");
        let card_mb = if own > 0.0 {
            (own * 1024.0) as u64
        } else if shared {
            ram_mb * 3 / 4
        } else {
            0
        };
        let margin_mb = (self.settings.value::<f64>("models.reserve").unwrap_or(0.9) * 1024.0).round() as u64;
        let context = self.settings.value::<String>("models.context").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(8192);
        crate::hub::Machine { card_mb, ram_mb: if shared { ram_mb / 4 } else { ram_mb }, margin_mb, context }
    }

    async fn system_info(&self, fresh: bool) -> SystemInfo {
        self.system.get(fresh, || async { tokio::task::spawn_blocking(crate::system::detect).await.expect("reading the hardware does not panic") }).await
    }

    async fn advice(&self) -> &Advice {
        self.advice.get_or_init(|| async { self.system_info(false).await.runtime }).await
    }
}

/// The model runtimes on this computer, and the installation under way if there is one.
#[utoipa::path(get, path = "/api/v1/runtime", tag = "runtime", responses((status = 200, body = Status), (status = 401, body = Problem)))]
async fn runtime_status(State(app): State<App>) -> Json<Status> {
    let runtimes = app.runtimes.clone();
    Json(tokio::task::spawn_blocking(move || runtimes.status()).await.expect("listing a folder does not panic"))
}

#[derive(Deserialize)]
struct AvailableQuery {
    fresh: Option<bool>,
}

/// What the runtime's publisher offers for this computer, the recommended build first. Asks the publisher
/// (GitHub) at most once an hour; `fresh=true` asks again now.
#[utoipa::path(get, path = "/api/v1/runtime/available", tag = "runtime", params(("fresh" = Option<bool>, Query, description = "Ask the publisher now, even if it was asked within the hour")), responses((status = 200, body = Available), (status = 502, body = Problem)))]
async fn runtime_available(State(app): State<App>, Query(q): Query<AvailableQuery>) -> Result<Json<Available>> {
    Ok(Json(app.runtimes.available(app.advice().await, q.fresh.unwrap_or(false)).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct InstallRequest {
    /// Which offer, by its id: `cuda-13.5`, `vulkan`, `cpu`. Left out: the recommended one.
    pub backend: Option<String>,
    /// Also download the offer's extra files (NVIDIA's libraries for a CUDA build). Left out: only if this system lacks them.
    pub extra: Option<bool>,
}

/// Starts downloading and installing one build of the runtime. Answers at once. Progress comes on the event
/// stream as `runtime.install.progress` several times a second, and the end as `runtime.installed`,
/// `runtime.install.failed` or `runtime.install.stopped`. One installation at a time.
#[utoipa::path(post, path = "/api/v1/runtime/install", tag = "runtime", request_body = InstallRequest, responses((status = 202, body = Progress), (status = 404, body = Problem), (status = 409, body = Problem), (status = 502, body = Problem)))]
async fn runtime_install(State(app): State<App>, body: Option<Json<InstallRequest>>) -> Result<Response> {
    let ask = body.map(|Json(b)| b).unwrap_or_default();
    // Refusals the caller can act on are given now, not left in the log: nothing offered, or one already running.
    if let Some(busy) = app.runtimes.status().installing {
        return Err(Error::Busy(format!("{} is being installed. Wait for it, or stop it first.", busy.name)));
    }
    let advice = app.advice().await.clone();
    let available = app.runtimes.available(&advice, false).await?;
    let offer = match &ask.backend {
        Some(id) => available.offers.iter().find(|o| &o.id == id),
        None => available.offers.iter().find(|o| o.recommended).or(available.offers.first()),
    };
    let Some(offer) = offer.cloned() else {
        let offered = available.offers.iter().map(|o| o.id.as_str()).collect::<Vec<_>>().join(", ");
        return Err(Error::NotFound(format!("There is no \"{}\" build of the runtime for this computer. Offered: {offered}.", ask.backend.as_deref().unwrap_or("recommended"))));
    };
    let extra = ask.extra.unwrap_or(offer.needs_extra);
    let total = offer.size + if extra { offer.extra_size } else { 0 };
    let started = Progress { id: format!("{}-{}-{}", available.runtime, available.build, offer.id), name: offer.name.clone(), step: "looking".into(), file: None, done: 0, total };
    let runtimes = app.runtimes.clone();
    tokio::spawn(async move {
        // The outcome is written to the log by `install` itself.
        let _ = runtimes.install(&advice, &offer.id, extra).await;
    });
    Ok((StatusCode::ACCEPTED, Json(started)).into_response())
}

#[derive(Serialize, ToSchema)]
pub struct Stopped {
    /// False when nothing was being installed.
    pub stopped: bool,
}

/// Stops the installation under way. What was downloaded is kept, so the next try goes on from there.
#[utoipa::path(delete, path = "/api/v1/runtime/install", tag = "runtime", responses((status = 200, body = Stopped)))]
async fn runtime_stop(State(app): State<App>) -> Json<Stopped> {
    Json(Stopped { stopped: app.runtimes.stop() })
}

/// Tries an installed runtime again: does it start, and which graphics cards does it see? Nothing is
/// downloaded. For after a driver update.
#[utoipa::path(post, path = "/api/v1/runtime/installed/{id}/check", tag = "runtime", params(("id" = String, Path, description = "For example llama.cpp-b12359-cuda-13.5")), responses((status = 200, body = Installed), (status = 404, body = Problem)))]
async fn runtime_check(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Installed>> {
    let runtimes = app.runtimes.clone();
    Ok(Json(tokio::task::spawn_blocking(move || runtimes.check(&id)).await.expect("trying a program does not panic")?))
}

/// Deletes an installed runtime from this computer.
#[utoipa::path(delete, path = "/api/v1/runtime/installed/{id}", tag = "runtime", params(("id" = String, Path, description = "For example llama.cpp-b12359-cuda-13.5")), responses((status = 200, body = Installed), (status = 404, body = Problem)))]
async fn runtime_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Installed>> {
    let runtimes = app.runtimes.clone();
    Ok(Json(tokio::task::spawn_blocking(move || runtimes.remove(&id)).await.expect("deleting a folder does not panic")?))
}

// ───────── models ─────────

/// The models on this computer and what each is doing: unloaded, loading or loaded, what it needs, and
/// when it will be unloaded for being idle. Looking starts nothing.
#[utoipa::path(get, path = "/api/v1/models", tag = "models", responses((status = 200, body = ModelList), (status = 401, body = Problem)))]
async fn models_list(State(app): State<App>) -> Result<Json<ModelList>> {
    Ok(Json(app.engine.list().await?))
}

/// Loads a model and answers when it is ready, which takes from a second to minutes. Starts the model
/// runtime if it is not running. Progress comes on the event stream as `model.loading`. A model that
/// cannot fit on the graphics card is refused, with the numbers. It loads on when the caller leaves; unloading it
/// ends the load, and this is then answered with `stopped`. While another model loads, it waits for that one first.
#[utoipa::path(post, path = "/api/v1/models/{id}/load", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 200, body = LocalModel), (status = 404, body = Problem), (status = 409, body = Problem, description = "It was unloaded while it was loading, or Demido is being stopped"), (status = 422, body = Problem)))]
async fn model_load(State(app): State<App>, Path(id): Path<String>) -> Result<Json<LocalModel>> {
    // In a task of its own: closing the tab does not end what the person asked for.
    let loading = tokio::spawn(async move { app.engine.load(&id).await });
    Ok(Json(loading.await.map_err(|e| Error::Other(format!("The model could not be loaded: {e}")))??))
}

#[derive(Serialize, ToSchema)]
pub struct Unloaded {
    pub unloaded: bool,
}

/// Deletes a model from the models folder: its file, or its folder of parts. A loaded model is unloaded
/// first; one writing an answer is not deleted. Cannot be undone.
#[utoipa::path(delete, path = "/api/v1/models/{id}", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 200, body = LocalModel), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn model_delete(State(app): State<App>, Path(id): Path<String>) -> Result<Json<LocalModel>> {
    Ok(Json(app.engine.delete(&id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ContextChange {
    /// What it is loaded with room for, in tokens. `null`: the context for every model again.
    pub context: Option<u64>,
}

/// Gives a model its own context, or the one for every model again. When nothing is being answered the
/// runtime is started again for it (loaded models unload, and load again when used).
#[utoipa::path(put, path = "/api/v1/models/{id}/context", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), request_body = ContextChange, responses((status = 200, body = LocalModel), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_context(State(app): State<App>, Path(id): Path<String>, Json(body): Json<ContextChange>) -> Result<Json<LocalModel>> {
    Ok(Json(app.engine.set_context(&id, body.context).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct SetupChange {
    /// `auto` (Demido decides: its experts in the computer's memory when all of it would not fit on the card), `card`
    /// (all of it on the graphics card) or `experts` (its experts in the computer's memory, the rest on the card).
    pub setup: crate::engine::Way,
    /// The card's memory for its experts used most, in MiB. `null`: worked out from what is free as it loads.
    #[serde(default)]
    pub cache_mib: Option<u64>,
}

/// Sets how a model is run (DECISIONS K37). Only a model made of experts can keep them in the computer's memory. A
/// loaded model answering nothing is unloaded for it, and loads the new way when it is next used.
#[utoipa::path(put, path = "/api/v1/models/{id}/setup", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), request_body = SetupChange, responses((status = 200, body = LocalModel), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_setup(State(app): State<App>, Path(id): Path<String>, Json(body): Json<SetupChange>) -> Result<Json<LocalModel>> {
    Ok(Json(app.engine.set_setup(&id, body.setup, body.cache_mib).await?))
}

/// How a model on this computer picks its words, thinking and not: what each is sent with and why (the
/// person's own settings, its maker's, the file's or the runtime's), and each of those.
#[utoipa::path(get, path = "/api/v1/models/{id}/settings", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it"), SetQuery), responses((status = 200, body = crate::engine::sampling::ModelSettings), (status = 404, body = Problem)))]
async fn model_settings(State(app): State<App>, Path(id): Path<String>, Query(q): Query<SetQuery>) -> Result<Json<crate::engine::sampling::ModelSettings>> {
    // A model put in the folder by hand, of which nothing is known: its maker is looked for once (K36), and kept.
    if let Some(hints) = app.engine.maker_wanted(&id)? {
        let found = app.hub.find_maker(&hints).await;
        // Hugging Face did not answer: looked for again next time.
        if found.looked_at > 0 {
            app.engine.keep_maker(&id, found)?;
        }
    }
    Ok(Json(match &q.set {
        Some(set) => app.engine.settings_of_set(&id, set)?,
        None => app.engine.model_settings(&id)?,
    }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SetQuery {
    /// One of the model's saved sets, by its id, in place of its usual settings.
    set: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct SettingsChange {
    /// For when it thinks first. A setting left out is its maker's (or the runtime's).
    #[serde(default)]
    pub thinking: crate::engine::sampling::Sampling,
    /// For when it does not.
    #[serde(default)]
    pub plain: crate::engine::sampling::Sampling,
}

/// Sets the person's own settings for a model. Both empty: it follows its maker again.
#[utoipa::path(put, path = "/api/v1/models/{id}/settings", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it"), SetQuery), request_body = SettingsChange, responses((status = 200, body = crate::engine::sampling::ModelSettings), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_settings_set(State(app): State<App>, Path(id): Path<String>, Query(q): Query<SetQuery>, Json(body): Json<SettingsChange>) -> Result<Json<crate::engine::sampling::ModelSettings>> {
    Ok(Json(match &q.set {
        Some(set) => app.engine.change_set(&id, set, body.thinking, body.plain)?,
        None => app.engine.set_model_settings(&id, body.thinking, body.plain)?,
    }))
}

/// Forgets the person's own settings for a model: it follows its maker again.
#[utoipa::path(delete, path = "/api/v1/models/{id}/settings", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 200, body = crate::engine::sampling::ModelSettings), (status = 404, body = Problem)))]
async fn model_settings_reset(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::engine::sampling::ModelSettings>> {
    Ok(Json(app.engine.set_model_settings(&id, Default::default(), Default::default())?))
}

/// Unloads a model: its process ends and its memory is free again. One that is loading, or waits for its turn to, is
/// ended too: whoever waits for it is told so (409, `stopped`).
#[utoipa::path(post, path = "/api/v1/models/{id}/unload", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 200, body = Unloaded), (status = 422, body = Problem)))]
async fn model_unload(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Unloaded>> {
    app.engine.unload(&id, "asked").await?;
    Ok(Json(Unloaded { unloaded: true }))
}

#[derive(Serialize, ToSchema)]
pub struct TrialStarted {
    /// False when the model was being tried already.
    started: bool,
}

/// Tries a model on this computer on its use of tools (DECISIONS L30): a minute or two of short decisions, with a
/// clock and a calculator. Answers at once; it goes on in the background, told as `model.trying`, `model.tried`
/// and `model.trial_stopped`. From then on the model is asked in the words it did best in.
#[utoipa::path(post, path = "/api/v1/models/{id}/trial", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 202, body = TrialStarted), (status = 422, body = Problem)))]
async fn model_trial(State(app): State<App>, Path(id): Path<String>, body: Option<Json<TrialAt>>) -> Result<(StatusCode, Json<TrialStarted>)> {
    if crate::providers::split(&id).is_some() {
        return Err(Error::Invalid("Only a model on this computer is tried.".into()));
    }
    // Debug builds only: a model another program serves on this computer, at its own address (`at`).
    #[cfg(debug_assertions)]
    if let Some(at) = body.and_then(|b| b.0.at) {
        let local = url::Url::parse(&at).ok().is_some_and(|u| matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")));
        if !local {
            return Err(Error::Invalid("A trial is run only against a server on this computer.".into()));
        }
        return Ok((StatusCode::ACCEPTED, Json(TrialStarted { started: app.chat.start_trial_at(&id, Some(at.trim_end_matches('/').to_string()), false) })));
    }
    #[cfg(not(debug_assertions))]
    let _ = body;
    app.engine.model_settings(&id)?;
    Ok((StatusCode::ACCEPTED, Json(TrialStarted { started: app.chat.start_trial(&id, false) })))
}

#[derive(Deserialize, ToSchema)]
pub struct TrialAt {
    /// Debug builds only: the address of a llama.cpp server another program runs on this computer.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    at: Option<String>,
}

/// Stops a model's trial. Nothing it found so far is kept.
#[utoipa::path(delete, path = "/api/v1/models/{id}/trial", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 204)))]
async fn model_trial_stop(State(app): State<App>, Path(id): Path<String>) -> StatusCode {
    app.chat.stop_trial(&id);
    StatusCode::NO_CONTENT
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SightQuery {
    /// Ask Hugging Face again, not what was found this week.
    fresh: Option<bool>,
}

/// A model's sight (DECISIONS L37): whether it sees, how it did at the sight trial, and for one that cannot see, the
/// model it was made from and the vision part made for that model, offered once with its size. Asks Hugging Face for a
/// model that cannot see, once a week at most.
#[utoipa::path(get, path = "/api/v1/models/{id}/sight", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it"), SightQuery), responses((status = 200, body = crate::sight::State), (status = 404, body = Problem)))]
async fn model_sight(State(app): State<App>, Path(id): Path<String>, Query(q): Query<SightQuery>) -> Result<Json<crate::sight::State>> {
    let machine = app.machine().await;
    Ok(Json(app.sight.state(&id, machine, q.fresh.unwrap_or(false)).await?))
}

/// Lends a model the vision part made for the model it was made from (L37): downloaded as a model's files are, given to
/// it, and tried on six pictures; taken away again if it does not see with it. Answers at once; `model.sight` tells how
/// it goes, and the download is among the downloads.
#[utoipa::path(post, path = "/api/v1/models/{id}/sight", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 202, body = crate::sight::Lending), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn model_sight_lend(State(app): State<App>, Path(id): Path<String>) -> Result<(StatusCode, Json<crate::sight::Lending>)> {
    let machine = app.machine().await;
    Ok((StatusCode::ACCEPTED, Json(app.sight.lend(&id, machine).await?)))
}

/// Says no to the vision part offered for a model: it is not offered again.
#[utoipa::path(delete, path = "/api/v1/models/{id}/sight", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 204)))]
async fn model_sight_decline(State(app): State<App>, Path(id): Path<String>) -> StatusCode {
    app.sight.decline(&id);
    StatusCode::NO_CONTENT
}

/// Takes away a vision part Demido lent a model (L37): its file is deleted and the model is as it was before. A vision
/// part the model came with cannot be taken away here.
#[utoipa::path(delete, path = "/api/v1/models/{id}/sight/part", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 200, body = crate::engine::LocalModel), (status = 422, body = Problem)))]
async fn model_sight_take_away(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::engine::LocalModel>> {
    Ok(Json(app.sight.take_away(&id).await?))
}

/// Tries a model that sees at describing six drawn pictures whose facts are known (L37), loading it if it is not, and
/// keeps how it did: what chooses the model that describes pictures for models that cannot see. Seconds on a card.
#[utoipa::path(post, path = "/api/v1/models/{id}/sight/trial", tag = "models", params(("id" = String, Path, description = "The model's name, as the list shows it")), responses((status = 200, body = crate::sight::Trial), (status = 422, body = Problem)))]
async fn model_sight_trial(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::sight::Trial>> {
    Ok(Json(crate::sight::try_on(&app.engine, &id, &std::sync::atomic::AtomicBool::new(false)).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SeersQuery {
    /// The model that cannot see (left out of the list).
    model: Option<String>,
}

/// Who would describe a picture for a model that cannot see (L37): the models on this computer that see, the best
/// first, the person's choice, and, when none sees, the model Demido offers to download.
#[utoipa::path(get, path = "/api/v1/pictures/seers", tag = "sessions", params(SeersQuery), responses((status = 200, body = crate::chat::Seers)))]
async fn pictures_seers(State(app): State<App>, Query(q): Query<SeersQuery>) -> Result<Json<crate::chat::Seers>> {
    Ok(Json(app.chat.seers(q.model.as_deref().unwrap_or("")).await?))
}

/// The models being tried now.
#[utoipa::path(get, path = "/api/v1/models/trials", tag = "models", responses((status = 200, body = Vec<String>)))]
async fn model_trials(State(app): State<App>) -> Json<Vec<String>> {
    Json(app.chat.trying())
}

// ───────── sessions ─────────

/// Every session, the one spoken in most recently first.
#[utoipa::path(get, path = "/api/v1/sessions", tag = "sessions", responses((status = 200, body = Vec<Session>), (status = 401, body = Problem)))]
async fn sessions_list(State(app): State<App>) -> Result<Json<Vec<Session>>> {
    Ok(Json(app.sessions.list()?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SessionSearch {
    /// Words that must all be there, `"a phrase"`, `-word`, `tag:a`, `group:a`, `model:a`, `folder:a`. Capitals and
    /// accents do not matter.
    pub q: String,
    /// Read what was said too, message by message: slower. Left out: only titles, tags and groups.
    #[serde(default)]
    pub inside: bool,
}

/// The sessions a search finds (DECISIONS S12): those found by their name first, then those found by what was said.
#[utoipa::path(get, path = "/api/v1/sessions/search", tag = "sessions", params(SessionSearch), responses((status = 200, body = Vec<crate::sessions::find::Found>)))]
async fn sessions_search(State(app): State<App>, Query(q): Query<SessionSearch>) -> Result<Json<Vec<crate::sessions::find::Found>>> {
    // Reading every message takes a moment, on a thread of its own.
    let found = tokio::task::spawn_blocking(move || app.sessions.find(&q.q, q.inside)).await.map_err(|e| crate::Error::Other(e.to_string()))??;
    Ok(Json(found))
}

/// The person's groups of sessions, in their order (DECISIONS S1).
#[utoipa::path(get, path = "/api/v1/sessions/groups", tag = "sessions", responses((status = 200, body = Vec<crate::sessions::groups::Group>)))]
async fn session_groups(State(app): State<App>) -> Result<Json<Vec<crate::sessions::groups::Group>>> {
    Ok(Json(app.sessions.groups()?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewSessionGroup)]
pub struct NewGroup {
    pub name: String,
}

/// Makes a group, after the others.
#[utoipa::path(post, path = "/api/v1/sessions/groups", tag = "sessions", request_body = NewGroup, responses((status = 200, body = crate::sessions::groups::Group), (status = 422, body = Problem)))]
async fn session_group_new(State(app): State<App>, Json(body): Json<NewGroup>) -> Result<Json<crate::sessions::groups::Group>> {
    let made = app.sessions.new_group(&body.name)?;
    app.events.append("session.groups", Some(&made.id), json!({ "made": made.name }))?;
    Ok(Json(made))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SessionGroupChange)]
pub struct GroupChange {
    pub name: Option<String>,
    /// Whether its sessions are shown under it.
    pub open: Option<bool>,
    /// Its place among the groups, from 1. The others make room.
    pub position: Option<u32>,
}

/// Changes what is given: a group's name, whether it is open, its place.
#[utoipa::path(patch, path = "/api/v1/sessions/groups/{id}", tag = "sessions", params(("id" = String, Path, description = "The group's id")), request_body = GroupChange, responses((status = 200, body = crate::sessions::groups::Group), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_group_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<GroupChange>) -> Result<Json<crate::sessions::groups::Group>> {
    let changed = app.sessions.change_group(&id, body.name.as_deref(), body.open, body.position)?;
    // Folding one is told to the other windows, and is nothing to keep a record of.
    let data = json!({ "name": changed.name, "open": changed.open, "position": changed.position });
    if body.name.is_some() || body.position.is_some() {
        app.events.append("session.groups", Some(&id), data)?;
    } else {
        app.events.tell("session.groups", Some(&id), data);
    }
    Ok(Json(changed))
}

/// Deletes a group. Its sessions stay, in no group.
#[utoipa::path(delete, path = "/api/v1/sessions/groups/{id}", tag = "sessions", params(("id" = String, Path, description = "The group's id")), responses((status = 200, body = crate::sessions::groups::Group), (status = 404, body = Problem)))]
async fn session_group_delete(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::sessions::groups::Group>> {
    let gone = app.sessions.delete_group(&id)?;
    app.events.append("session.groups", Some(&id), json!({ "deleted": gone.name }))?;
    Ok(Json(gone))
}

/// How naming the older sessions stands: running, or how many have no name of a model's yet (DECISIONS S13).
#[utoipa::path(get, path = "/api/v1/sessions/naming", tag = "sessions", responses((status = 200, body = crate::chat::naming::Naming)))]
async fn sessions_naming(State(app): State<App>) -> Result<Json<crate::chat::naming::Naming>> {
    Ok(Json(app.chat.naming_older()?))
}

/// Names and tags the older sessions in the background, with one model on this computer. What you named or tagged
/// yourself is left as it is.
#[utoipa::path(post, path = "/api/v1/sessions/naming", tag = "sessions", responses((status = 202, body = crate::chat::naming::Naming), (status = 422, body = Problem)))]
async fn sessions_naming_start(State(app): State<App>) -> Result<(StatusCode, Json<crate::chat::naming::Naming>)> {
    app.chat.name_older().await?;
    Ok((StatusCode::ACCEPTED, Json(app.chat.naming_older()?)))
}

/// Stops it after the one in hand.
#[utoipa::path(delete, path = "/api/v1/sessions/naming", tag = "sessions", responses((status = 200, body = crate::chat::naming::Naming)))]
async fn sessions_naming_stop(State(app): State<App>) -> Result<Json<crate::chat::naming::Naming>> {
    app.chat.stop_naming_older();
    Ok(Json(app.chat.naming_older()?))
}

/// Gives a session a title and tags by a model, now, in place of those it has.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/name", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Session), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_name(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Session>> {
    Ok(Json(app.chat.name_now(&id).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct NewSession {
    /// Left out: the session takes its title from the first thing said in it.
    pub title: Option<String>,
    /// The model to talk to, by its name. Left out: one that is loaded, or else the one last talked to, or else one
    /// that fits this computer.
    pub model: Option<String>,
    /// A folder on this computer, by its full path, that the session's tools may read and change files in.
    /// Left out: the session has none, and is not offered those tools.
    pub folder: Option<String>,
    /// A character, by its id (DECISIONS E): the session is told its instructions, with its model, its
    /// thinking and its temperature where it has them. A model given here is used over the character's.
    #[serde(default)]
    pub character: Option<String>,
}

/// Starts a session with a model. Nothing is loaded until something is said.
#[utoipa::path(post, path = "/api/v1/sessions", tag = "sessions", request_body = NewSession, responses((status = 200, body = Session), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_new(State(app): State<App>, body: Option<Json<NewSession>>) -> Result<Json<Session>> {
    let ask = body.map(|Json(b)| b).unwrap_or_default();
    // The folder is looked at first: a session is not made and then left without the folder it was asked for.
    if let Some(folder) = ask.folder.as_deref().map(str::trim).filter(|f| !f.is_empty())
        && !std::path::Path::new(folder).is_dir()
    {
        return Err(crate::Error::Invalid(format!("There is no folder \"{folder}\" on this computer.")));
    }
    let character = ask.character.as_deref().filter(|c| !c.is_empty()).map(|id| app.characters.get(id)).transpose()?;
    let model = ask.model.as_deref().or(character.as_ref().and_then(|c| c.model.as_deref()));
    let mut session = app.chat.start_as_chosen(ask.title.as_deref(), model).await?;
    if let Some(character) = &character {
        session = app.sessions.set_character(&session.id, Some(&character.id))?;
        if let Some(thinking) = character.thinking.as_deref() {
            session = app.chat.change(&session.id, None, None, Some(thinking)).await.unwrap_or(session);
        }
    }
    Ok(Json(match ask.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(folder) => app.chat.set_folder(&session.id, Some(folder))?,
        None => session,
    }))
}

#[derive(Serialize, ToSchema)]
pub struct SessionDetail {
    pub session: Session,
    /// What was said, in order.
    pub messages: Vec<Message>,
    /// What the model is told before the conversation, word for word. Nothing a model is told is hidden.
    pub instructions: String,
    /// True while an answer is being written, and while the session is made shorter.
    pub answering: bool,
    /// The answer being written, as it is at this moment: what a window that opens now has not been told. Its text and
    /// thought are the whole of them so far, and the pieces that follow (`message.delta`) say where they go in them
    /// (`text_at`, `thought_at`). `null` when none is being written.
    pub writing: Option<crate::chat::live::Unfinished>,
    /// What thinking can be set to for this session's model, besides `off`. Empty: the model does not think.
    /// `null`: not known yet, because the model has never been loaded.
    pub thinking_choices: Option<Vec<String>>,
    /// Each time the session was made shorter, oldest first. The model is given the last account in place
    /// of the messages up to its `upto_seq`; the messages themselves are all still in `messages`.
    pub summaries: Vec<Summary>,
    /// How much of what the model can hold the session is using.
    pub context: ContextUse,
    /// The tasks that work in this session was split into, in the order they were made. Each names the
    /// answer it is part of (`message_id`) and, for a sub-task, its task (`parent_id`).
    pub tasks: Vec<Task>,
    /// What the model is shown before each answer when it may use tools: the list of tools and the
    /// question, word for word. `null` when tools are turned off.
    pub tools_told: Option<String>,
    /// A use of a tool that is waiting for the person's yes. The answer being written waits with it.
    /// Answer it at `/sessions/{id}/permissions/{request}`.
    pub asking: Option<permissions::Request>,
    /// A plan waiting for the person's yes (DECISIONS L26): answer it at `/sessions/{id}/plan`.
    pub plan: Option<crate::chat::PlanProposal>,
    /// The tools that need not ask again in this session, because the person said so. Forgotten when
    /// Demido stops, and when the session's level is changed.
    pub need_not_ask: Vec<String>,
    /// The changes tools made to files in the session's folder, oldest first. Each can be undone.
    pub changes: Vec<Change>,
    /// The sandbox this computer has for the programs a model runs, or why it has none.
    pub sandbox: crate::sandbox::Sandbox,
    /// What the person sent while the model worked, waiting to be said, in the order it will be (DECISIONS L25).
    pub queued: Vec<crate::sessions::Queued>,
}

/// One session with everything said in it, and what the model is told first.
#[utoipa::path(get, path = "/api/v1/sessions/{id}", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = SessionDetail), (status = 404, body = Problem)))]
async fn session_get(State(app): State<App>, Path(id): Path<String>) -> Result<Json<SessionDetail>> {
    let session = app.sessions.get(&id)?;
    let thinking_choices = app.chat.thinking_choices(&session.model).await?;
    // Read before the messages: an answer that ends in between is then in them whole, and not nowhere.
    let writing = app.chat.unfinished(&id);
    let messages = app.sessions.messages(&id)?;
    let writing = writing.filter(|w| messages.iter().any(|m| m.id == w.message && m.state == "answering"));
    Ok(Json(SessionDetail {
        messages,
        writing,
        instructions: app.chat.told_first(&session),
        answering: app.chat.answering(&id),
        thinking_choices,
        summaries: app.sessions.summaries(&id)?,
        context: app.chat.context_use(&id)?,
        tasks: app.sessions.tasks(&id)?,
        tools_told: app.chat.tools_told(&session),
        asking: app.chat.waiting_for(&id),
        plan: app.chat.plan_waiting(&id),
        need_not_ask: app.chat.need_not_ask(&id),
        changes: app.sessions.changes(&id)?,
        sandbox: app.chat.sandbox(),
        queued: app.chat.queued(&id)?,
        session,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct SessionChange {
    pub title: Option<String>,
    /// Another model on this computer, by its name. The next answer comes from it.
    pub model: Option<String>,
    /// Whether the model thinks before it answers: `off`, `on`, or one of the model's own levels.
    pub thinking: Option<String>,
    /// The folder the session's tools may work in, by its full path. An empty text takes the folder away.
    pub folder: Option<String>,
    /// How much the session may do without asking: `cautious`, `balanced`, `smart` or `autonomous`.
    pub permission: Option<String>,
    /// The account at the model's provider it goes through, by its id. An empty text: the provider's default.
    pub account: Option<String>,
    /// The character it is, by its id; an empty text: none (DECISIONS E). Its model and thinking come with it,
    /// where it has them, unless this change names others.
    #[serde(default)]
    pub character: Option<String>,
    /// The model for this session's agents (DECISIONS O20); an empty text: chosen for each task again.
    #[serde(default)]
    pub agent_model: Option<String>,
    /// The person's tags for it, in place of those it has (DECISIONS S13). A model does not change them after.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// The group it is in, by its id; an empty text: none (DECISIONS S1).
    #[serde(default)]
    pub group: Option<String>,
    /// Whether it is pinned, and shown first (DECISIONS S15).
    #[serde(default)]
    pub pinned: Option<bool>,
}

/// Changes what is given: the title, the model, whether the model thinks before it answers, the folder
/// its tools may work in, how much it may do without asking, the account it goes through, its tags, its group,
/// whether it is pinned.
#[utoipa::path(patch, path = "/api/v1/sessions/{id}", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = SessionChange, responses((status = 200, body = Session), (status = 404, body = Problem)))]
async fn session_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<SessionChange>) -> Result<Json<Session>> {
    let mut session = app.chat.change(&id, body.title.as_deref(), body.model.as_deref(), body.thinking.as_deref()).await?;
    if let Some(folder) = body.folder.as_deref() {
        session = app.chat.set_folder(&id, Some(folder))?;
    }
    if let Some(level) = body.permission.as_deref() {
        session = app.chat.set_permission(&id, level)?;
    }
    if let Some(account) = body.account.as_deref() {
        session = app.chat.set_account(&id, Some(account).filter(|a| !a.is_empty()))?;
    }
    if let Some(model) = body.agent_model.as_deref() {
        session = app.sessions.set_agent_model(&id, Some(model.trim()).filter(|m| !m.is_empty()))?;
        app.events.append("session.changed", Some(&id), json!({ "agent_model": session.agent_model }))?;
    }
    if let Some(tags) = &body.tags {
        session = app.sessions.set_tags(&id, tags, "person")?;
        app.events.append("session.changed", Some(&id), json!({ "tags": session.tags }))?;
    }
    if let Some(group) = body.group.as_deref() {
        session = app.sessions.set_group(&id, Some(group.trim()).filter(|g| !g.is_empty()))?;
        app.events.append("session.changed", Some(&id), json!({ "group": session.group_id }))?;
    }
    if let Some(pinned) = body.pinned {
        session = app.sessions.pin_session(&id, pinned)?;
        app.events.append("session.changed", Some(&id), json!({ "pinned": pinned }))?;
    }
    if let Some(character) = body.character.as_deref() {
        if character.is_empty() {
            session = app.sessions.set_character(&id, None)?;
        } else {
            let c = app.characters.get(character)?;
            session = app.sessions.set_character(&id, Some(&c.id))?;
            let model = if body.model.is_none() { c.model.as_deref() } else { None };
            let thinking = if body.thinking.is_none() { c.thinking.as_deref() } else { None };
            if model.is_some() || thinking.is_some() {
                session = app.chat.change(&id, None, model, thinking).await?;
            }
        }
    }
    Ok(Json(session))
}

/// The models agents may use (DECISIONS O18, O24), quickest first, each with its plain label and its trials.
#[utoipa::path(get, path = "/api/v1/agents/roster", tag = "sessions", responses((status = 200, body = Vec<crate::chat::Member>)))]
async fn agents_roster(State(app): State<App>) -> Result<Json<Vec<crate::chat::Member>>> {
    Ok(Json(app.chat.roster().await?))
}

#[derive(Deserialize, ToSchema)]
pub struct AgentTrial {
    /// A model on this computer.
    pub model: String,
}

#[derive(Serialize, ToSchema)]
pub struct AgentTrials {
    /// At choosing a model for a piece of work (O19).
    pub chooses: crate::engine::Chooses,
    pub may_choose: bool,
    /// At copying work: right of ten (O22).
    pub copies: (u32, u32),
}

/// Tries a model on this computer at choosing a model for a piece of work and at copying work (O19, O22), now: the
/// same trials as the first time a plan would need them. Seconds on a graphics card.
#[utoipa::path(post, path = "/api/v1/agents/trial", tag = "sessions", request_body = AgentTrial, responses((status = 200, body = AgentTrials), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn agents_trial(State(app): State<App>, Json(body): Json<AgentTrial>) -> Result<Json<AgentTrials>> {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let chooses = app.chat.try_choosing(&body.model, &stop).await?;
    let copies = app.chat.try_copying(&body.model, &stop).await?;
    Ok(Json(AgentTrials { may_choose: chooses.passed(), chooses, copies }))
}

/// The person's characters, by name (DECISIONS E).
#[utoipa::path(get, path = "/api/v1/characters", tag = "characters", responses((status = 200, body = Vec<crate::characters::Character>)))]
async fn characters_list(State(app): State<App>) -> Result<Json<Vec<crate::characters::Character>>> {
    Ok(Json(app.characters.list()?))
}

/// Makes a character.
#[utoipa::path(post, path = "/api/v1/characters", tag = "characters", request_body = crate::characters::NewCharacter, responses((status = 200, body = crate::characters::Character), (status = 422, body = Problem)))]
async fn character_new(State(app): State<App>, Json(body): Json<crate::characters::NewCharacter>) -> Result<Json<crate::characters::Character>> {
    let made = app.characters.create(&body)?;
    app.events.append("character.made", Some(&made.id), json!({ "name": made.name }))?;
    Ok(Json(made))
}

/// Changes a character. Sessions set to it are told its new instructions from their next answer on.
#[utoipa::path(put, path = "/api/v1/characters/{id}", tag = "characters", params(("id" = String, Path, description = "The character's id")), request_body = crate::characters::NewCharacter, responses((status = 200, body = crate::characters::Character), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn character_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::characters::NewCharacter>) -> Result<Json<crate::characters::Character>> {
    let changed = app.characters.change(&id, &body)?;
    app.events.append("character.changed", Some(&changed.id), json!({ "name": changed.name }))?;
    Ok(Json(changed))
}

/// Forgets a character. Its sessions stay, set to none.
#[utoipa::path(delete, path = "/api/v1/characters/{id}", tag = "characters", params(("id" = String, Path, description = "The character's id")), responses((status = 200, body = bool)))]
async fn character_delete(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    let gone = app.characters.delete(&id)?;
    if gone {
        app.events.append("character.deleted", Some(&id), json!({}))?;
    }
    Ok(Json(gone))
}

/// A character's picture (E6).
#[utoipa::path(get, path = "/api/v1/characters/{id}/picture", tag = "characters", params(("id" = String, Path, description = "The character's id")), responses((status = 200, content_type = "image/*"), (status = 404, body = Problem)))]
async fn character_picture(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    let (bytes, kind) = app.characters.picture(&id)?.ok_or_else(|| Error::NotFound("This character has no picture.".into()))?;
    Ok(([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, no-cache".to_string())], bytes).into_response())
}

/// Gives a character a picture: the image's bytes, a PNG, JPEG, WebP or GIF of 5 MB at most.
#[utoipa::path(put, path = "/api/v1/characters/{id}/picture", tag = "characters", params(("id" = String, Path, description = "The character's id")), request_body(content = Vec<u8>, content_type = "image/*"), responses((status = 200, body = crate::characters::Character), (status = 422, body = Problem)))]
async fn character_picture_set(State(app): State<App>, Path(id): Path<String>, body: axum::body::Bytes) -> Result<Json<crate::characters::Character>> {
    let changed = app.characters.set_picture(&id, &body)?;
    app.events.append("character.changed", Some(&id), json!({ "name": changed.name, "picture": changed.picture }))?;
    Ok(Json(changed))
}

#[utoipa::path(delete, path = "/api/v1/characters/{id}/picture", tag = "characters", params(("id" = String, Path, description = "The character's id")), responses((status = 200, body = crate::characters::Character)))]
async fn character_picture_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::characters::Character>> {
    let changed = app.characters.remove_picture(&id)?;
    app.events.append("character.changed", Some(&id), json!({ "name": changed.name, "picture": null }))?;
    Ok(Json(changed))
}

/// A character as a file (E9): a character card, the PNG of its picture with the card in it, or the card's JSON.
#[utoipa::path(get, path = "/api/v1/characters/{id}/file", tag = "characters", params(("id" = String, Path, description = "The character's id")), responses((status = 200, description = "The card: image/png or application/json")))]
async fn character_file(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    let character = app.characters.get(&id)?;
    let picture = app.characters.picture(&id)?;
    let (bytes, kind) = crate::characters::card::export(&character, picture.as_ref())?;
    let name = crate::characters::card::file_name(&character, kind == "image/png");
    let disposition = format!("attachment; filename=\"{}\"", name.replace('"', "_"));
    Ok(([(header::CONTENT_TYPE, kind.to_string()), (header::CONTENT_DISPOSITION, disposition)], bytes).into_response())
}

#[derive(Serialize, ToSchema)]
#[schema(as = CharacterImported)]
pub struct Imported {
    pub character: crate::characters::Character,
    /// What was changed on the way, in words: a name already taken, a model not on this computer, instructions cut.
    pub notes: Vec<String>,
}

/// Whether a model can be used here: one on this computer, or one chosen at a provider.
async fn model_here(app: &App, model: &str) -> bool {
    if crate::providers::split(model).is_some() {
        return app.providers.chosen_one(model).ok().flatten().is_some();
    }
    app.engine.list().await.is_ok_and(|l| l.models.iter().any(|m| m.id == model))
}

/// Brings a character in from a file (E9): a character card, as a PNG or as JSON, Demido's or another app's.
#[utoipa::path(post, path = "/api/v1/characters/import", tag = "characters", request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = Imported), (status = 422, body = Problem)))]
async fn character_import(State(app): State<App>, body: axum::body::Bytes) -> Result<Json<Imported>> {
    let crate::characters::card::Brought { mut new, picture, mut notes } = crate::characters::card::import(&body)?;
    let name = app.characters.free_name(&new.name)?;
    if name != new.name {
        notes.push(format!("A character is called \"{}\" already: this one is \"{name}\".", new.name));
        new.name = name;
    }
    if let Some(model) = new.model.clone()
        && !model_here(&app, &model).await
    {
        notes.push(format!("Its model, {model}, is not here: its sessions start with the one a new session would have."));
        new.model = None;
        new.thinking = None;
    }
    let mut made = app.characters.create(&new)?;
    if let Some(picture) = picture {
        made = app.characters.set_picture(&made.id, &picture)?;
    }
    app.events.append("character.made", Some(&made.id), json!({ "name": made.name, "imported": true }))?;
    Ok(Json(Imported { character: made, notes }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct FolderQuery {
    /// A path inside the session's folder, with `/`. Left out: the folder itself.
    #[serde(default)]
    pub path: String,
}

/// The session's folder, the one the model works in.
fn folder_of(app: &App, id: &str) -> Result<std::path::PathBuf> {
    let session = app.sessions.get(id)?;
    session.folder.map(std::path::PathBuf::from).ok_or_else(|| Error::NotFound("This session has no folder.".into()))
}

/// What is in a folder of the session's folder, as a place's is (`/places/{id}/files`): folders first, then files, with
/// what each is shown as. Nothing outside the session's folder is listed.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/files", tag = "sessions", params(("id" = String, Path, description = "The session's id"), files::FolderAsked), responses((status = 200, body = crate::folder::Listing), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_files(State(app): State<App>, Path(id): Path<String>, Query(q): Query<files::FolderAsked>) -> Result<Json<crate::folder::Listing>> {
    let folder = folder_of(&app, &id)?;
    let hidden = q.hidden.unwrap_or(true);
    Ok(Json(places::blocking(move || files::listed(&app, folder, q, hidden)).await?))
}

/// A file of the session's folder, to look at. What a browser would run as a page (HTML and the like) is
/// sent as plain text, and every file with `nosniff` and a `sandbox` policy: it is never a page with
/// Demido's address. A `Range` is answered, so that a video can be moved through. A text file of up to
/// 8 MB comes with its version (`ETag`), which saving it again names; not one in other letters than UTF-8, which is
/// sent with their name and cannot be saved.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/files/content", tag = "sessions", params(("id" = String, Path, description = "The session's id"), FolderQuery), responses((status = 200, description = "The file"), (status = 206, description = "Part of the file"), (status = 404, body = Problem), (status = 416, description = "A range not in the file")))]
async fn session_file(State(app): State<App>, Path(id): Path<String>, Query(q): Query<FolderQuery>, headers: HeaderMap) -> Result<Response> {
    let folder = folder_of(&app, &id)?;
    file_sent(folder, q.path, &headers).await
}

/// A file of a folder (a session's, a place's), sent to be looked at: as `session_file` says.
async fn file_sent(folder: PathBuf, path: String, headers: &HeaderMap) -> Result<Response> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let opened = tokio::task::spawn_blocking(move || crate::folder::open(&folder, &path)).await.map_err(|e| Error::Other(e.to_string()))??;
    // A text file that can be saved is read whole, so that its version is of exactly what is sent.
    let mut file = tokio::fs::File::from_std(opened.file);
    let whole = if opened.kind.is_text() && opened.size <= crate::folder::MOST_SAVED {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await?;
        Some(bytes)
    } else {
        None
    };
    let size = whole.as_ref().map_or(opened.size, |b| b.len() as u64);
    let wanted = crate::folder::range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), size);
    let Ok(wanted) = wanted else {
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))]).into_response());
    };
    let (start, length) = wanted.unwrap_or((0, size));
    let (kind, version) = whole.as_deref().map_or_else(|| (opened.content_type.to_string(), None), crate::folder::letters::sent);
    let body = match whole {
        Some(bytes) => axum::body::Body::from(bytes[start as usize..(start + length) as usize].to_vec()),
        None => {
            file.seek(std::io::SeekFrom::Start(start)).await?;
            axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file.take(length)))
        }
    };
    // Opened by itself, it is a document of no address, which can run nothing and reach nothing. The window
    // draws PDFs itself (pdf.js), so none needs the browser's own viewer.
    let policy = "sandbox; default-src 'none'; img-src 'self' data:; media-src 'self'; style-src 'unsafe-inline'";
    let mut response = Response::builder()
        .status(if wanted.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK })
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_LENGTH, length)
        .header(header::ACCEPT_RANGES, "bytes")
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", policy)
        .header(header::CACHE_CONTROL, "no-store");
    if let Some((start, length)) = wanted {
        response = response.header(header::CONTENT_RANGE, format!("bytes {start}-{}/{size}", start + length - 1));
    }
    if let Some(version) = version {
        response = response.header(header::ETAG, version);
    }
    let printer = jiff::fmt::rfc2822::DateTimePrinter::new();
    if let Some(when) = opened.modified.and_then(|m| jiff::Timestamp::try_from(m).ok()).and_then(|t| printer.timestamp_to_rfc9110_string(&t).ok()) {
        response = response.header(header::LAST_MODIFIED, when);
    }
    response.body(body).map_err(|e| Error::Other(e.to_string()))
}

/// What is different between a text file of the session's folder, as it is now, and the person's edit of it
/// (the body): a unified diff, `-` for lines only the file has, `+` for lines only the edit has. For when the
/// file changed under an edit, before the person chooses which to keep.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/files/compare", tag = "sessions", params(("id" = String, Path, description = "The session's id"), FolderQuery), request_body(content = String, content_type = "text/plain", description = "The person's edit"), responses((status = 200, body = crate::folder::Compared), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_file_compare(State(app): State<App>, Path(id): Path<String>, Query(q): Query<FolderQuery>, mine: axum::body::Bytes) -> Result<Json<crate::folder::Compared>> {
    let folder = folder_of(&app, &id)?;
    Ok(Json(tokio::task::spawn_blocking(move || crate::folder::compare(&folder, &q.path, &mine)).await.map_err(|e| Error::Other(e.to_string()))??))
}

/// A new file for the session's folder, as the person asks.
#[derive(Deserialize, ToSchema)]
pub struct NewFile {
    /// From the session's folder, with `/`.
    pub path: String,
    /// What it holds to begin with: nothing, when left out.
    #[serde(default)]
    pub text: String,
}

/// Makes a file in the session's folder, as the person asks. Never over one that is there (409); the
/// folders on the way are made.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/files", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = NewFile, responses((status = 200, body = crate::folder::Entry), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_file_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewFile>) -> Result<Json<crate::folder::Entry>> {
    let folder = folder_of(&app, &id)?;
    let made = tokio::task::spawn_blocking(move || crate::folder::put(&folder, &body.path, body.text.as_bytes(), false)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("session.file_saved", Some(&id), json!({ "path": made.path, "size": made.size, "made": true }))?;
    Ok(Json(made))
}

/// What is deleted from the session's folder, and how.
#[derive(Deserialize, utoipa::IntoParams)]
pub struct DeleteQuery {
    /// A file or a folder inside the session's folder, with `/`.
    pub path: String,
    /// Removed with nothing kept, as the person asked: for something too big to keep (409 without it).
    #[serde(default)]
    pub for_good: bool,
}

/// Deletes a file or a folder of the session's folder, as the person asks: it is kept for 30 days, to be put
/// back; or, `for_good`, removed with nothing kept. Not the folder itself; of a link, the link. 409: on another disk
/// than Demido's own folder and over 1 GB, too much to copy there and keep.
#[utoipa::path(delete, path = "/api/v1/sessions/{id}/files", tag = "sessions", params(("id" = String, Path, description = "The session's id"), DeleteQuery), responses((status = 200, body = crate::folder::Deleted), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_file_delete(State(app): State<App>, Path(id): Path<String>, Query(q): Query<DeleteQuery>) -> Result<Json<crate::folder::Deleted>> {
    let folder = folder_of(&app, &id)?;
    let kept_in = app.deleted_in.join(&id);
    let gone = tokio::task::spawn_blocking(move || crate::folder::delete(&folder, &q.path, &kept_in, q.for_good)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("session.file_saved", Some(&id), json!({ "path": gone.path, "deleted": true, "kind": gone.kind, "for_good": !gone.kept }))?;
    Ok(Json(gone))
}

/// The files and folders deleted from the session's folder that are still kept, the most recent first.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/files/deleted", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Vec<crate::folder::Deleted>), (status = 404, body = Problem)))]
async fn session_files_deleted(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::folder::Deleted>>> {
    app.sessions.get(&id)?;
    let kept_in = app.deleted_in.join(&id);
    Ok(Json(tokio::task::spawn_blocking(move || crate::folder::deleted(&kept_in)).await.map_err(|e| Error::Other(e.to_string()))??))
}

/// Puts a deleted file or folder back where it was; never over one that is there now (409).
#[utoipa::path(post, path = "/api/v1/sessions/{id}/files/deleted/{deleted}/put-back", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("deleted" = String, Path, description = "The deleted file's id")), responses((status = 200, body = crate::folder::Entry), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn session_file_put_back(State(app): State<App>, Path((id, deleted)): Path<(String, String)>) -> Result<Json<crate::folder::Entry>> {
    let folder = folder_of(&app, &id)?;
    let kept_in = app.deleted_in.join(&id);
    let back = tokio::task::spawn_blocking(move || crate::folder::put_back(&folder, &kept_in, &deleted, false)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("session.file_saved", Some(&id), json!({ "path": back.path, "put_back": true }))?;
    Ok(Json(back))
}

/// A file or folder of the session's folder, and its new name.
#[derive(Deserialize, ToSchema)]
pub struct Renamed {
    pub from: String,
    pub to: String,
}

/// Renames a file or a folder of the session's folder, as the person asks: both inside it, and never over
/// one that is there (409).
#[utoipa::path(post, path = "/api/v1/sessions/{id}/files/rename", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = Renamed, responses((status = 200, body = crate::folder::Entry), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_file_rename(State(app): State<App>, Path(id): Path<String>, Json(body): Json<Renamed>) -> Result<Json<crate::folder::Entry>> {
    let folder = folder_of(&app, &id)?;
    let from = body.from.clone();
    let moved = tokio::task::spawn_blocking(move || crate::folder::rename(&folder, &body.from, &body.to)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("session.file_saved", Some(&id), json!({ "path": moved.path, "renamed_from": from }))?;
    Ok(Json(moved))
}

/// Saves a text file of the session's folder, as the person edited it in the window. `If-Match` says which
/// version it replaces: the `ETag` it was sent with, or `*` for whatever is there. When the file has
/// changed since (the model or another program wrote it), nothing is written and the answer is 412. Only a
/// text file that is there, inside the folder; a new file is not made here.
#[utoipa::path(put, path = "/api/v1/sessions/{id}/files/content", tag = "sessions", params(("id" = String, Path, description = "The session's id"), FolderQuery, ("If-Match" = String, Header, description = "The version this replaces, or `*`")), request_body(content = String, content_type = "text/plain", description = "The file's new text, in UTF-8"), responses((status = 200, body = crate::folder::Saved), (status = 404, body = Problem), (status = 412, body = Problem), (status = 413, description = "More than 8 MB"), (status = 422, body = Problem)))]
async fn session_file_save(State(app): State<App>, Path(id): Path<String>, Query(q): Query<FolderQuery>, headers: HeaderMap, text: axum::body::Bytes) -> Result<Response> {
    let Some(replaces) = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()).map(str::to_string) else {
        return Err(Error::Invalid("Say which version of the file this replaces, with If-Match: the ETag it was sent with, or * for whatever is there.".into()));
    };
    let folder = folder_of(&app, &id)?;
    let saved = tokio::task::spawn_blocking(move || crate::folder::save(&folder, &q.path, &text, &replaces)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("session.file_saved", Some(&id), json!({ "path": saved.path, "size": saved.size }))?;
    Ok(([(header::ETAG, saved.version.clone())], Json(saved)).into_response())
}

/// An artifact with its versions, newest last.
#[derive(Serialize, ToSchema)]
pub struct ArtifactWithVersions {
    pub artifact: crate::sessions::Artifact,
    pub versions: Vec<crate::sessions::VersionFacts>,
}

/// The artifact, if it is this session's.
fn artifact_of(app: &App, id: &str, artifact: &str) -> Result<crate::sessions::Artifact> {
    app.sessions.artifact(artifact).ok().filter(|a| a.session_id == id).ok_or_else(|| Error::NotFound(format!("This session has no artifact \"{artifact}\".")))
}

/// The artifacts models gave in a session: files of its own, with every version kept. The first made first.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/artifacts", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Vec<crate::sessions::Artifact>), (status = 404, body = Problem)))]
async fn session_artifacts(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::sessions::Artifact>>> {
    app.sessions.get(&id)?;
    Ok(Json(app.sessions.artifacts(&id)?))
}

/// What the person keeps as a file: an answer, or part of one.
#[derive(Deserialize, ToSchema)]
pub struct KeptAsFile {
    /// With the ending that says what it is: plan.md, page.html. Without one, it is taken as Markdown.
    pub name: String,
    pub text: String,
    /// The answer it came from.
    #[serde(default)]
    pub message_id: Option<String>,
}

/// What keeping it made.
#[derive(Serialize, ToSchema)]
pub struct KeptArtifact {
    pub artifact: crate::sessions::Artifact,
    /// The version that holds the text now.
    pub n: i64,
}

/// Keeps text as a file of the session's own, as the person asks: an artifact, as if a model had given
/// it. The same name again is a new version of it.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/artifacts", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = KeptAsFile, responses((status = 200, body = KeptArtifact), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_artifact_keep(State(app): State<App>, Path(id): Path<String>, Json(body): Json<KeptAsFile>) -> Result<Json<KeptArtifact>> {
    let made = app.sessions.make_artifact(&id, &body.name, &body.text, body.message_id.as_deref())?;
    app.events.append("session.artifact_kept", Some(&id), json!({ "artifact": made.artifact.id, "name": made.artifact.name, "n": made.n }))?;
    Ok(Json(KeptArtifact { artifact: made.artifact, n: made.n }))
}

/// One artifact, and what each of its versions is.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/artifacts/{artifact}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("artifact" = String, Path, description = "The artifact's id")), responses((status = 200, body = ArtifactWithVersions), (status = 404, body = Problem)))]
async fn session_artifact(State(app): State<App>, Path((id, artifact)): Path<(String, String)>) -> Result<Json<ArtifactWithVersions>> {
    let artifact = artifact_of(&app, &id, &artifact)?;
    let versions = app.sessions.artifact_versions(&artifact.id)?;
    Ok(Json(ArtifactWithVersions { artifact, versions }))
}

/// One version of an artifact, with its text.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/artifacts/{artifact}/versions/{n}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("artifact" = String, Path, description = "The artifact's id"), ("n" = i64, Path, description = "The version: 1 for the first")), responses((status = 200, body = crate::sessions::Version), (status = 404, body = Problem)))]
async fn session_artifact_version(State(app): State<App>, Path((id, artifact, n)): Path<(String, String, i64)>) -> Result<Json<crate::sessions::Version>> {
    let artifact = artifact_of(&app, &id, &artifact)?;
    Ok(Json(app.sessions.artifact_version(&artifact.id, Some(n))?))
}

/// Where a version of an artifact goes in the session's folder.
#[derive(Deserialize, ToSchema)]
pub struct IntoFolder {
    /// From the session's folder, with `/`. Left out: the artifact's own name.
    #[serde(default)]
    pub path: Option<String>,
    /// Replace a file that is there. Without it, a file that is there is left as it is, and the answer is 409.
    #[serde(default)]
    pub replace: bool,
}

/// Puts a version of an artifact into the session's folder, as the person asks: the file a model gave,
/// kept on disk. Only inside the folder; a file that is there is replaced only when the person says so.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/artifacts/{artifact}/versions/{n}/into-folder", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("artifact" = String, Path, description = "The artifact's id"), ("n" = i64, Path, description = "The version")), request_body = IntoFolder, responses((status = 200, body = crate::folder::Entry), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_artifact_into_folder(State(app): State<App>, Path((id, artifact, n)): Path<(String, String, i64)>, Json(body): Json<IntoFolder>) -> Result<Json<crate::folder::Entry>> {
    let artifact = artifact_of(&app, &id, &artifact)?;
    let version = app.sessions.artifact_version(&artifact.id, Some(n))?;
    let folder = folder_of(&app, &id)?;
    let path = body.path.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| artifact.name.clone());
    let put = tokio::task::spawn_blocking(move || crate::folder::put(&folder, &path, version.text.as_bytes(), body.replace)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("session.file_saved", Some(&id), json!({ "path": put.path, "size": put.size, "artifact": artifact.id, "version": n }))?;
    Ok(Json(put))
}

/// One version of an artifact, as a file to download under its name. Like a file of the folder, it is
/// never a page with Demido's address: plain text, `nosniff`, and a `sandbox` policy.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/artifacts/{artifact}/versions/{n}/file", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("artifact" = String, Path, description = "The artifact's id"), ("n" = i64, Path, description = "The version: 1 for the first")), responses((status = 200, description = "The file", content_type = "text/plain"), (status = 404, body = Problem)))]
async fn session_artifact_file(State(app): State<App>, Path((id, artifact, n)): Path<(String, String, i64)>) -> Result<Response> {
    let artifact = artifact_of(&app, &id, &artifact)?;
    let version = app.sessions.artifact_version(&artifact.id, Some(n))?;
    // The name as it was given, for browsers that read it (RFC 6266), and one of plain letters for those that do not.
    let encoded: String = artifact.name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let plain_name: String = artifact.name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{plain_name}\"; filename*=UTF-8''{encoded}"))
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "sandbox; default-src 'none'")
        .header(header::CACHE_CONTROL, "no-store")
        .body(axum::body::Body::from(version.text))
        .map_err(|e| Error::Other(e.to_string()))
}

#[derive(Deserialize, ToSchema)]
pub struct PermissionAnswer {
    /// `once`: yes, this once. `session`: yes, and do not ask again for this tool in this session. `no`.
    pub said: permissions::Said,
}

/// Answers a use of a tool that is waiting for the person's yes (`asking` in the session's detail, and
/// the `permission.asked` event). The answer being written goes on from there.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/permissions/{request}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("request" = String, Path, description = "The request's id")), request_body = PermissionAnswer, responses((status = 204), (status = 404, body = Problem)))]
async fn session_permission(State(app): State<App>, Path((id, request)): Path<(String, String)>, Json(body): Json<PermissionAnswer>) -> Result<StatusCode> {
    app.chat.answer_request(&id, &request, body.said)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The person's answer to a plan: the tasks to do, as they left them, or none to cancel.
#[derive(Deserialize, ToSchema)]
pub struct PlanAnswer {
    /// The tasks, in order (each a line, at most 8); left out or null: cancel, and the answer stops with
    /// nothing done.
    #[serde(default)]
    pub steps: Option<Vec<String>>,
    /// For each task, the model the person chose to do it (DECISIONS O20), or `null` to leave it to be chosen.
    #[serde(default)]
    pub models: Option<Vec<Option<String>>>,
}

/// Answers the plan waiting for the person's yes (`plan` in the session's detail, and the `plan.proposed`
/// event): Go with its tasks, reworded, crossed out or added to, or cancel. 404 when none waits.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/plan", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = PlanAnswer, responses((status = 204), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_plan(State(app): State<App>, Path(id): Path<String>, Json(body): Json<PlanAnswer>) -> Result<StatusCode> {
    app.chat.answer_plan(&id, body.steps, body.models)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Undoes a change a tool made to a file in the session's folder: puts back what the file held before, or
/// removes a file the change created.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/changes/{change}/undo", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("change" = String, Path, description = "The change's id")), responses((status = 200, body = Change), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_undo(State(app): State<App>, Path((id, change)): Path<(String, String)>) -> Result<Json<Change>> {
    Ok(Json(app.chat.undo(&id, &change).await?))
}

/// What an answer changed outside the conversation, said by Demido (DECISIONS J15): files, notes, a program's
/// folder, mail and chat messages sent, schedules, the wallpaper and theme, apps, the window, what it did on sites.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/messages/{message}/made", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("message" = String, Path, description = "The answer's id")), responses((status = 200, body = [crate::chat::made::Made]), (status = 404, body = Problem)))]
async fn message_made(State(app): State<App>, Path((id, message)): Path<(String, String)>) -> Result<Json<Vec<crate::chat::made::Made>>> {
    Ok(Json(app.chat.made(&id, &message)?))
}

/// Undoes one thing an answer changed, by its step (J15). Gives the list as it is after.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/messages/{message}/made/{n}/undo", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("message" = String, Path, description = "The answer's id"), ("n" = usize, Path, description = "The step's place, from 0")), responses((status = 200, body = [crate::chat::made::Made]), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn message_made_undo(State(app): State<App>, Path((id, message, n)): Path<(String, String, usize)>) -> Result<Json<Vec<crate::chat::made::Made>>> {
    Ok(Json(app.chat.undo_made(&id, &message, n).await?))
}

#[derive(Deserialize, ToSchema, utoipa::IntoParams)]
pub struct HubQuery {
    /// Words to look for in models' names.
    q: Option<String>,
    /// `trending` (the default), `downloads`, `likes` or `updated`.
    sort: Option<String>,
    /// Only models that take these in, comma-separated: `images`, `sound`.
    takes: Option<String>,
    /// Only models made to do these, comma-separated: `tools`, `thinking`, `embedding`.
    does: Option<String>,
    /// Only models whose usual size fits this computer.
    fits: Option<bool>,
    /// The next page, as the last page gave it.
    cursor: Option<String>,
    /// Where to look: `huggingface` (the default) or `modelscope`.
    place: Option<crate::hub::Place>,
}

/// Searches Hugging Face, or ModelScope, for models the runtime can run (GGUF), with what each says it does and whether
/// its usual size would fit this computer. Kept ten minutes.
#[utoipa::path(get, path = "/api/v1/hub/models", tag = "models", params(HubQuery), responses((status = 200, body = crate::hub::HubPage), (status = 502, body = Problem), (status = 409, body = Problem)))]
async fn hub_search(State(app): State<App>, Query(q): Query<HubQuery>) -> Result<Json<crate::hub::HubPage>> {
    let list = |s: &Option<String>| s.as_deref().unwrap_or_default().split(',').map(str::trim).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let machine = app.machine().await;
    let sort = q.sort.as_deref().unwrap_or("trending");
    // Measured here first (IDEAS 120): Hugging Face's most downloaded, with what Demido measured put before the rest.
    let measured_first = sort == "measured";
    let mut page = app
        .hub
        .search_at(
            q.place.unwrap_or_default(),
            q.q.as_deref().unwrap_or_default(),
            if measured_first { "downloads" } else { sort },
            &list(&q.takes),
            &list(&q.does),
            q.fits.unwrap_or(false),
            q.cursor.as_deref(),
            machine,
        )
        .await?;
    crate::hub::measure(&mut page.models, &app.engine.repos(), |local| app.engine.tried(local).map(|t| t.score()), measured_first);
    Ok(Json(page))
}

/// A model's page: its files by quantization, what each would need on this computer, which is
/// recommended, and its model card. Kept an hour.
#[utoipa::path(get, path = "/api/v1/hub/models/{owner}/{name}", tag = "models", params(("owner" = String, Path, description = "Its owner there"), ("name" = String, Path, description = "Its name"), PlaceQuery), responses((status = 200, body = crate::hub::HubDetail), (status = 404, body = Problem)))]
async fn hub_model(State(app): State<App>, Path((owner, name)): Path<(String, String)>, Query(q): Query<PlaceQuery>) -> Result<Json<crate::hub::HubDetail>> {
    let machine = app.machine().await;
    Ok(Json(app.hub.detail_at(q.place.unwrap_or_default(), &format!("{owner}/{name}"), machine).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PlaceQuery {
    /// Where it is: `huggingface` (the default) or `modelscope`.
    place: Option<crate::hub::Place>,
}

#[derive(Deserialize, ToSchema)]
pub struct DownloadRequest {
    /// `owner/name` on Hugging Face, or on the `place` named. Not with an `address`.
    #[serde(default)]
    repo: String,
    /// As the model's page names it: `Q4_K_M`.
    #[serde(default)]
    quant: String,
    /// The vision part to download with it, by a word of its file name (`Q8_0`), in place of the one in half
    /// precision. For a repository that holds several.
    #[serde(default)]
    vision: Option<String>,
    #[serde(default)]
    place: crate::hub::Place,
    /// In place of a repository: the address of a GGUF file, as the person gave it (`POST /hub/look` says what is there).
    #[serde(default)]
    address: Option<String>,
    /// The person said yes to an address on this computer or its own network.
    #[serde(default)]
    own_network: bool,
}

/// Starts downloading a model into the models folder: its files, checked against the checksums its place lists (or, at an
/// address that gives none, by their size alone), and its vision part if it has one. Answers at once; progress comes on
/// the event stream as `model.download`. As many go at once as `models.downloadsAtOnce` says; another waits its turn.
#[utoipa::path(post, path = "/api/v1/hub/downloads", tag = "models", request_body = DownloadRequest, responses((status = 202, body = crate::hub::Download), (status = 400, body = Problem), (status = 404, body = Problem)))]
async fn hub_download(State(app): State<App>, Json(body): Json<DownloadRequest>) -> Result<(StatusCode, Json<crate::hub::Download>)> {
    let machine = app.machine().await;
    let started = match &body.address {
        Some(address) => app.hub.start_address(address, body.own_network, machine).await?,
        None => app.hub.start_from(body.place, &body.repo, &body.quant, body.vision.as_deref(), machine).await?,
    };
    Ok((StatusCode::ACCEPTED, Json(started)))
}

/// Whether a Hugging Face token is kept, for gated models: where, and its last four characters. Never its value.
#[utoipa::path(get, path = "/api/v1/hub/token", tag = "models", responses((status = 200, body = Option<crate::vault::KeyFacts>)))]
async fn hub_token(State(app): State<App>) -> Json<Option<crate::vault::KeyFacts>> {
    Json(app.providers.vault().facts(crate::hub::TOKEN))
}

/// Keeps the person's Hugging Face token, in place of one kept before. It is sent only to Hugging Face, with
/// the requests for a gated model's files.
#[utoipa::path(put, path = "/api/v1/hub/token", tag = "models", request_body = NewKey, responses((status = 200, body = crate::vault::KeyFacts), (status = 422, body = Problem)))]
async fn hub_token_set(State(app): State<App>, Json(body): Json<NewKey>) -> Result<Json<crate::vault::KeyFacts>> {
    let vault = app.providers.vault().clone();
    let facts = tokio::task::spawn_blocking(move || vault.put(crate::hub::TOKEN, &body.value)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("hub.token.added", None, json!({ "kept_in": facts.kept_in, "ends_with": facts.ends_with }))?;
    Ok(Json(facts))
}

/// Deletes the Hugging Face token. Models already downloaded stay.
#[utoipa::path(delete, path = "/api/v1/hub/token", tag = "models", responses((status = 200, body = crate::vault::KeyFacts), (status = 404, body = Problem)))]
async fn hub_token_remove(State(app): State<App>) -> Result<Json<crate::vault::KeyFacts>> {
    let vault = app.providers.vault().clone();
    let gone = tokio::task::spawn_blocking(move || vault.remove(crate::hub::TOKEN)).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("hub.token.removed", None, json!({ "kept_in": gone.kept_in }))?;
    Ok(Json(gone))
}

/// A search service the person may give a key for (DECISIONS N17): what it costs, what it gives free, whether
/// a key is kept (never its value), whether it is turned on, and what was counted for it this month.
#[derive(Serialize, ToSchema)]
pub struct SearchService {
    /// `brave`, `exa` or `tavily`.
    pub id: String,
    pub name: String,
    /// One search at its list price, in dollars, as read on 2026-11-23.
    pub price_usd: f64,
    /// What it gives free, in its own words.
    pub free: String,
    /// Where its keys are made.
    pub keys_at: String,
    /// The setting that turns it on and off.
    pub setting: String,
    pub on: bool,
    pub key: Option<crate::vault::KeyFacts>,
    /// Searches made with its key this month, and what Demido counted for them.
    pub searches: u64,
    pub spent_usd: f64,
}

fn search_service(app: &App, service: crate::web::Keyed, month: &std::collections::HashMap<String, (u64, f64)>) -> SearchService {
    let (searches, spent_usd) = month.get(service.id()).copied().unwrap_or((0, 0.0));
    SearchService {
        id: service.id().into(),
        name: service.name().into(),
        price_usd: service.price(),
        free: service.free().into(),
        keys_at: service.keys_at().into(),
        setting: service.setting().into(),
        on: app.settings.value::<bool>(service.setting()).unwrap_or(true),
        key: app.providers.vault().facts(service.vault_name()),
        searches,
        spent_usd: spent_usd + 0.0,
    }
}

fn keyed(id: &str) -> Result<crate::web::Keyed> {
    crate::web::Keyed::from_id(id).ok_or_else(|| Error::NotFound(format!("There is no search service \"{id}\". There are: brave, exa, tavily.")))
}

/// The search services a key can be given for.
#[utoipa::path(get, path = "/api/v1/search/keys", tag = "providers", responses((status = 200, body = Vec<SearchService>)))]
async fn search_keys(State(app): State<App>) -> Result<Json<Vec<SearchService>>> {
    let month = app.providers.searches_this_month()?;
    Ok(Json(crate::web::Keyed::ALL.into_iter().map(|k| search_service(&app, k, &month)).collect()))
}

/// Keeps the person's key for a search service, in place of one kept before. It is sent only to that service,
/// with a search.
#[utoipa::path(put, path = "/api/v1/search/keys/{id}", tag = "providers", params(("id" = String, Path, description = "brave, exa or tavily")), request_body = NewKey, responses((status = 200, body = SearchService), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn search_key_set(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewKey>) -> Result<Json<SearchService>> {
    let service = keyed(&id)?;
    let vault = app.providers.vault().clone();
    let facts = tokio::task::spawn_blocking(move || vault.put(service.vault_name(), body.value.trim())).await.map_err(|e| Error::Other(e.to_string()))??;
    app.chat.web().fresh_key(service);
    app.events.append("search.key.added", Some(service.id()), json!({ "kept_in": facts.kept_in, "ends_with": facts.ends_with }))?;
    let month = app.providers.searches_this_month()?;
    Ok(Json(search_service(&app, service, &month)))
}

/// Deletes the key for a search service. Searches go on with the free services.
#[utoipa::path(delete, path = "/api/v1/search/keys/{id}", tag = "providers", params(("id" = String, Path, description = "brave, exa or tavily")), responses((status = 200, body = SearchService), (status = 404, body = Problem)))]
async fn search_key_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<SearchService>> {
    let service = keyed(&id)?;
    let vault = app.providers.vault().clone();
    let gone = tokio::task::spawn_blocking(move || vault.remove(service.vault_name())).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("search.key.removed", Some(service.id()), json!({ "kept_in": gone.kept_in }))?;
    let month = app.providers.searches_this_month()?;
    Ok(Json(search_service(&app, service, &month)))
}

/// Demido's browser (DECISIONS Z): whether it is offered here, the copy kept, a download under way, the pages
/// open now, and what its proxy let through and refused.
#[utoipa::path(get, path = "/api/v1/browser", tag = "browser", responses((status = 200, body = crate::browser::Status)))]
async fn browser_status(State(app): State<App>) -> Json<crate::browser::Status> {
    Json(app.browser.status().await)
}

/// The newest stable build of Chrome for Testing's headless shell for this computer, and its size.
#[utoipa::path(get, path = "/api/v1/browser/latest", tag = "browser", params(("fresh" = Option<bool>, Query, description = "true asks Chrome for Testing again now")), responses((status = 200, body = crate::browser::copy::Latest), (status = 502, body = Problem)))]
async fn browser_latest(State(app): State<App>, Query(q): Query<FreshQuery>) -> Result<Json<crate::browser::copy::Latest>> {
    Ok(Json(app.browser.copy().latest(q.fresh.unwrap_or(false)).await?))
}

/// Downloads Demido's browser from Google's storage, checks it and keeps it. Answers when it is kept;
/// progress comes on the event stream as `browser.download`.
#[utoipa::path(post, path = "/api/v1/browser", tag = "browser", responses((status = 200, body = crate::browser::copy::Kept), (status = 409, body = Problem), (status = 502, body = Problem)))]
async fn browser_install(State(app): State<App>) -> Result<Json<crate::browser::copy::Kept>> {
    Ok(Json(app.browser.copy().install().await?))
}

/// Stops a download of the browser. What was downloaded is kept, so the next try goes on from there.
#[utoipa::path(delete, path = "/api/v1/browser/download", tag = "browser", responses((status = 200, body = bool)))]
async fn browser_stop(State(app): State<App>) -> Json<bool> {
    Json(app.browser.copy().stop())
}

/// Deletes Demido's browser, with its profile. The pages open in it are closed first.
#[utoipa::path(delete, path = "/api/v1/browser", tag = "browser", responses((status = 200, body = crate::browser::copy::Kept), (status = 404, body = Problem)))]
async fn browser_remove(State(app): State<App>) -> Result<Json<crate::browser::copy::Kept>> {
    app.browser.end().await;
    Ok(Json(app.browser.copy().remove()?))
}

/// The person's sets of sign-ins in Demido's browser (DECISIONS Z20): Mine first, the others, then Private; and the
/// one new sessions use.
#[derive(Serialize, ToSchema)]
pub struct ProfilesListed {
    pub profiles: Vec<crate::browser::profiles::Profile>,
    pub default: String,
}

#[utoipa::path(get, path = "/api/v1/browser/profiles", tag = "browser", responses((status = 200, body = ProfilesListed)))]
async fn browser_profiles(State(app): State<App>) -> Result<Json<ProfilesListed>> {
    let profiles = app.browser.profiles().ok_or_else(|| Error::NotFound("There are no sets of sign-ins here.".into()))?;
    Ok(Json(ProfilesListed { profiles: profiles.list()?, default: app.settings.value::<String>("browser.profile").unwrap_or_else(|_| "mine".into()) }))
}

#[derive(Deserialize, ToSchema)]
pub struct ProfileNamed {
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ProfileChanged {
    pub name: Option<String>,
    /// The person's alone: no session uses it (DECISIONS Z34). Its browser is closed and opened anew for it.
    pub alone: Option<bool>,
}

/// A new set of sign-ins, empty: signed in to from the Browser window, in a tab of the person's own in it.
#[utoipa::path(post, path = "/api/v1/browser/profiles", tag = "browser", request_body = ProfileNamed, responses((status = 200, body = crate::browser::profiles::Profile), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn browser_profile_add(State(app): State<App>, Json(body): Json<ProfileNamed>) -> Result<Json<crate::browser::profiles::Profile>> {
    let profiles = app.browser.profiles().ok_or_else(|| Error::NotFound("There are no sets of sign-ins here.".into()))?;
    let made = profiles.add(&body.name)?;
    app.events.append("browser.profile_added", None, json!({ "profile": made.id, "name": made.name }))?;
    Ok(Json(made))
}

#[utoipa::path(patch, path = "/api/v1/browser/profiles/{id}", tag = "browser", params(("id" = String, Path, description = "The profile's id")), request_body = ProfileChanged, responses((status = 200, body = crate::browser::profiles::Profile), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn browser_profile_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<ProfileChanged>) -> Result<Json<crate::browser::profiles::Profile>> {
    let profiles = app.browser.profiles().ok_or_else(|| Error::NotFound("There are no sets of sign-ins here.".into()))?;
    let mut now = profiles.get(&id)?;
    if let Some(name) = &body.name {
        now = profiles.rename(&id, name)?;
    }
    if let Some(alone) = body.alone {
        now = app.browser.set_alone(&id, alone).await?;
    }
    Ok(Json(now))
}

/// Deletes a set of sign-ins, for good: its browser is stopped, and its folder (cookies, storage, history) deleted.
/// The sessions that used it use the one Settings names from then on.
#[utoipa::path(delete, path = "/api/v1/browser/profiles/{id}", tag = "browser", params(("id" = String, Path, description = "The profile's id")), responses((status = 200, body = crate::browser::profiles::Profile), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn browser_profile_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::browser::profiles::Profile>> {
    let profiles = app.browser.profiles().ok_or_else(|| Error::NotFound("There are no sets of sign-ins here.".into()))?.clone();
    profiles.get(&id)?;
    app.browser.stop_profile(&id).await;
    let gone = profiles.remove(&id)?;
    if let Some(kept) = app.browser.kept() {
        kept.forget_profile(&id)?;
    }
    app.events.append("browser.profile_removed", None, json!({ "profile": id, "name": gone.name }))?;
    Ok(Json(gone))
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct SessionProfile {
    /// A set of sign-ins' id, or `private`.
    pub profile: String,
}

/// The set of sign-ins a session's browser uses.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/browser/profile", tag = "browser", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = SessionProfile)))]
async fn session_browser_profile(State(app): State<App>, Path(id): Path<String>) -> Result<Json<SessionProfile>> {
    app.sessions.get(&id)?;
    Ok(Json(SessionProfile { profile: app.browser.profile_of(&id) }))
}

/// Gives a session's browser another set of sign-ins (or Private): its tabs in the one it used are closed.
#[utoipa::path(put, path = "/api/v1/sessions/{id}/browser/profile", tag = "browser", params(("id" = String, Path, description = "The session's id")), request_body = SessionProfile, responses((status = 200, body = SessionProfile), (status = 404, body = Problem)))]
async fn session_browser_profile_set(State(app): State<App>, Path(id): Path<String>, Json(body): Json<SessionProfile>) -> Result<Json<SessionProfile>> {
    app.sessions.get(&id)?;
    app.browser.use_profile(&id, &body.profile).await.map_err(Error::Invalid)?;
    Ok(Json(SessionProfile { profile: app.browser.profile_of(&id) }))
}

/// Every group of tabs open in Demido's browser, every profile's (DECISIONS Z21): each session's, and the person's
/// own.
#[utoipa::path(get, path = "/api/v1/browser/tabs", tag = "browser", responses((status = 200, body = Vec<crate::browser::Group>)))]
async fn browser_tabs(State(app): State<App>) -> Json<Vec<crate::browser::Group>> {
    Json(app.browser.groups().await)
}

#[derive(Deserialize, ToSchema)]
pub struct TabChosen {
    pub tab: String,
}

/// Puts a tab of a place in front: a session's, or the person's own (`person:` and a profile).
#[utoipa::path(post, path = "/api/v1/browser/places/{owner}/front", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), request_body = TabChosen, responses((status = 200, body = bool)))]
async fn browser_place_front(State(app): State<App>, Path(owner): Path<String>, Json(body): Json<TabChosen>) -> Result<Json<bool>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.activate(&owner, &body.tab).await))
}

#[derive(Deserialize, ToSchema)]
pub struct TabOpened {
    /// An address, or words to search for. Left out: an empty tab.
    #[serde(default)]
    pub address: Option<String>,
}

/// Opens a tab in a place, in front: the person's own, or a session's.
#[utoipa::path(post, path = "/api/v1/browser/places/{owner}/tabs", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), request_body = TabOpened, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn browser_place_tab_new(State(app): State<App>, Path(owner): Path<String>, Json(body): Json<TabOpened>) -> Result<Json<bool>> {
    place_owner(&app, &owner)?;
    app.browser.open_tab(&owner, body.address.as_deref().filter(|a| !a.trim().is_empty())).await.map_err(Error::Invalid)?;
    Ok(Json(true))
}

/// Closes a tab of a place; the last closes the place (in Private, with its cookies). `false`: its page asks first whether
/// it may be left, and the tab stays, in front, until the person answers there.
#[utoipa::path(delete, path = "/api/v1/browser/places/{owner}/tabs/{tab}", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile"), ("tab" = String, Path, description = "The tab's id")), responses((status = 200, body = bool)))]
async fn browser_place_tab_close(State(app): State<App>, Path((owner, tab)): Path<(String, String)>) -> Result<Json<bool>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.person_closes(&owner, &tab).await))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct UploadQuery {
    /// The file's name, as the person's computer gives it.
    pub name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Uploaded {
    /// What the window gives the page it with, over the place's live view (`giveFiles`).
    pub id: String,
}

/// A file the person gives a page of a place (Z23), to upload where the page asked for one or where it was dropped:
/// kept until the tab is closed. The body is the file.
#[utoipa::path(post, path = "/api/v1/browser/places/{owner}/uploads", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile"), UploadQuery), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = Uploaded), (status = 422, body = Problem)))]
async fn browser_place_upload(State(app): State<App>, Path(owner): Path<String>, Query(q): Query<UploadQuery>, body: axum::body::Bytes) -> Result<Json<Uploaded>> {
    place_owner(&app, &owner)?;
    let browser = app.browser.clone();
    let id = tokio::task::spawn_blocking(move || browser.keep_upload(&owner, &q.name, &body)).await.map_err(|e| Error::Other(e.to_string()))?.map_err(Error::Other)?;
    Ok(Json(Uploaded { id }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct DownloadsQuery {
    /// Only those of a place: a session's id, or person: and a profile.
    #[serde(default)]
    pub owner: Option<String>,
}

/// What pages downloaded (Z23), newest first: kept until the person saves or forgets each, or Demido restarts.
#[utoipa::path(get, path = "/api/v1/browser/downloads", tag = "browser", params(DownloadsQuery), responses((status = 200, body = Vec<crate::browser::Download>)))]
async fn browser_downloads(State(app): State<App>, Query(q): Query<DownloadsQuery>) -> Json<Vec<crate::browser::Download>> {
    Json(app.browser.downloads(q.owner.as_deref()))
}

/// A file a page downloaded, to save under its name. Never shown as a page: a download, with `nosniff` and a
/// `sandbox` policy, whatever the site said it was.
#[utoipa::path(get, path = "/api/v1/browser/downloads/{id}/file", tag = "browser", params(("id" = String, Path, description = "The download's id")), responses((status = 200, description = "The file", content_type = "application/octet-stream"), (status = 404, body = Problem)))]
async fn browser_download_file(State(app): State<App>, Path(id): Path<String>, headers: HeaderMap) -> Result<Response> {
    let (d, file) = app.browser.download(&id).ok_or_else(|| Error::NotFound("That download is not kept, or has not finished.".into()))?;
    let encoded: String = d.name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let plain_name: String = d.name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    // A piece at a time: it may be larger than the memory that is free.
    let mut response = kept_file(&file, "application/octet-stream", &d.name, true, &headers).await?;
    let named = header::HeaderValue::from_str(&format!("attachment; filename=\"{plain_name}\"; filename*=UTF-8''{encoded}")).map_err(|e| Error::Other(e.to_string()))?;
    response.headers_mut().insert(header::CONTENT_DISPOSITION, named);
    response.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    app.browser.download_is_saved(&id);
    Ok(response)
}

/// Forgets a download and deletes its file; one still coming is stopped.
#[utoipa::path(delete, path = "/api/v1/browser/downloads/{id}", tag = "browser", params(("id" = String, Path, description = "The download's id")), responses((status = 200, body = bool)))]
async fn browser_download_forget(State(app): State<App>, Path(id): Path<String>) -> Json<bool> {
    Json(app.browser.forget_download(&id))
}

#[derive(Deserialize, ToSchema)]
pub struct LetDownloads {
    /// Whether the page may; if not, those it began are forgotten.
    pub yes: bool,
}

/// Lets a page of a place have what it began to download at once and was stopped (Z36): it begins them again, and may
/// begin more until another page is in its tab. How many.
#[utoipa::path(post, path = "/api/v1/browser/places/{owner}/downloads", tag = "browser", params(("owner" = String, Path, description = "A session's id, or person: and a profile")), request_body = LetDownloads, responses((status = 200, body = usize), (status = 422, body = Problem)))]
async fn browser_downloads_let(State(app): State<App>, Path(owner): Path<String>, Json(b): Json<LetDownloads>) -> Result<Json<usize>> {
    place_owner(&app, &owner)?;
    Ok(Json(app.browser.let_downloads(&owner, b.yes).await.map_err(Error::Invalid)?))
}

/// Whose a place is: a session that is there, or the person's own in a set of sign-ins that is there.
fn place_owner(app: &App, owner: &str) -> Result<()> {
    match owner.strip_prefix(crate::browser::PERSON) {
        Some(profile) => app.browser.profiles().ok_or_else(|| Error::NotFound("There are no sets of sign-ins here.".into()))?.get(profile).map(|_| ()),
        None => app.sessions.get(owner).map(|_| ()),
    }
}

/// The window's view of a place of Demido's browser, as a session's (`/sessions/{id}/browser/live`): the person's
/// own tabs (`person:` and a profile) or a session's.
async fn browser_place_live(
    State(app): State<App>,
    Extension(who): Extension<LetIn>,
    Path(owner): Path<String>,
    connected: Connected,
    headers: HeaderMap,
    uri: axum::http::Uri,
    upgrade: axum::extract::ws::WebSocketUpgrade,
) -> Response {
    if let Err(e) = place_owner(&app, &owner) {
        return e.into_response();
    }
    let browser = app.browser.clone();
    let here = on_this_computer(&connected, &headers, &uri);
    upgrade.on_upgrade(async move |socket| {
        who.for_as_long(app, crate::browser::live::serve(socket, browser, owner, here)).await;
    })
}

/// Closes a session's page in the browser, and forgets its cookies.
#[utoipa::path(delete, path = "/api/v1/sessions/{id}/browser", tag = "browser", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = bool)))]
async fn session_browser_close(State(app): State<App>, Path(id): Path<String>) -> Json<bool> {
    app.browser.close(&id).await;
    Json(true)
}

/// A picture of a page in a session's browser, as it was after a use of it (Z8). Sent as a JPEG that runs nothing.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/browser/pictures/{name}", tag = "browser", params(("id" = String, Path, description = "The session's id"), ("name" = String, Path, description = "The picture's name, from the step")), responses((status = 200, content_type = "image/jpeg"), (status = 404, body = Problem)))]
async fn session_browser_picture(State(app): State<App>, Path((id, name)): Path<(String, String)>) -> Result<axum::response::Response> {
    let bytes = app.browser.picture(&id, &name).ok_or_else(|| Error::NotFound("There is no such picture in this session.".into()))?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")], bytes).into_response())
}

/// What a question asked from the ask panel is about (IDEAS 66, DECISIONS I26).
#[derive(Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum About {
    /// One of the person's chats, by its service and its id or name there (`whatsapp:Ana`; with the account it is in,
    /// `whatsapp/<account>:Ana`), and as it is shown.
    Chat { named: String, title: String },
    /// A message of a mail account.
    Mail {
        account: String,
        folder: Option<String>,
        uid: u32,
        #[serde(default)]
        validity: Option<i64>,
    },
    /// A file of one of the places in Files (a session's folder is `session:<id>`).
    File { place: String, path: String },
    /// The page in front of one of the browser's places: the person's own (`person:<set>`) or a session's.
    Page { owner: String },
    /// A chart in Markets: its symbol, and its candles' interval in minutes.
    Chart { symbol: String, interval: u32 },
    /// What an MCP server has to read, or a prompt of its, its blanks filled in: asked of it now (DECISIONS C26).
    Server {
        server: String,
        uri: Option<String>,
        prompt: Option<String>,
        #[serde(default)]
        args: Value,
    },
}

#[derive(Deserialize, ToSchema)]
pub struct AskAbout {
    pub about: About,
    pub question: String,
    /// The model to answer; the default one when not given.
    pub model: Option<String>,
}

/// A question about the thing in front of the person, in a session of its own that the window shows beside it (I26):
/// it is shown to its model as someone else's words (`read_mail` for a mail, `read_shown` for the rest), and nothing of
/// it, nor what it is called, is in the person's own message.
#[utoipa::path(post, path = "/api/v1/ask", tag = "sessions", request_body = AskAbout, responses((status = 200, body = crate::sessions::Session), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn ask_about(State(app): State<App>, Json(body): Json<AskAbout>) -> Result<Json<crate::sessions::Session>> {
    let model = body.model.as_deref().filter(|m| !m.trim().is_empty());
    let session = match body.about {
        About::Mail { account, folder, uid, validity } => app.chat.ask_about_mail(&account, (folder.as_deref().unwrap_or("INBOX"), validity), uid, &body.question, model).await?,
        About::Chat { named, title } => app.chat.ask_about_chat(&named, &title, &body.question, model).await?,
        About::File { place, path } => {
            let thing = places::file_shown(&app, &place, &path).await?;
            app.chat.ask_about_shown(thing, &body.question, model).await?
        }
        About::Page { owner } => {
            let (title, address, text) = app.browser.page_text(&owner).await.map_err(Error::Invalid)?;
            let title = if title.trim().is_empty() { address.clone() } else { title };
            app.chat.ask_about_shown(crate::chat::Thing { kind: "page", title, address: Some(address), text }, &body.question, model).await?
        }
        About::Chart { symbol, interval } => {
            let candles = app.markets.candles(&symbol, interval, false).await?;
            app.chat.ask_about_shown(chart_shown(&candles), &body.question, model).await?
        }
        About::Server { server, uri, prompt, args } => {
            let thing = tools::server_shown(&app, &server, uri, prompt, args).await?;
            app.chat.ask_about_shown(thing, &body.question, model).await?
        }
    };
    Ok(Json(session))
}

/// A chart as a model is shown it: what it is, where its prices come from, what it did over the range, and its
/// candles, newest first, so that what is read first is what is newest.
fn chart_shown(c: &crate::markets::Candles) -> crate::chat::Thing {
    let every = match c.interval {
        m if m % 1440 == 0 => format!("{} day", m / 1440),
        m if m % 60 == 0 => format!("{} hour", m / 60),
        m => format!("{m} minute"),
    };
    let when = |t: i64| jiff::Timestamp::from_millisecond(t).map(|t| t.strftime("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|_| t.to_string());
    let mut text = format!("{}, a candle every {every}, from {} (times in UTC).\n", c.symbol, c.from);
    if let (Some(first), Some(last)) = (c.candles.first(), c.candles.last()) {
        let high = c.candles.iter().max_by(|a, b| a.h.total_cmp(&b.h)).expect("not empty");
        let low = c.candles.iter().min_by(|a, b| a.l.total_cmp(&b.l)).expect("not empty");
        let change = if first.o != 0.0 { (last.c - first.o) / first.o * 100.0 } else { 0.0 };
        text.push_str(&format!(
            "{} candles, {} to {}. Last close {} at {}. Over the range: {change:+.2}%, from an open of {}. Highest {} at {}; lowest {} at {}.\n\nNewest first (time, open, high, low, close, volume):\n",
            c.candles.len(),
            when(first.t),
            when(last.t),
            last.c,
            when(last.t),
            first.o,
            high.h,
            when(high.t),
            low.l,
            when(low.t)
        ));
        for k in c.candles.iter().rev() {
            text.push_str(&format!("{}, {}, {}, {}, {}, {}\n", when(k.t), k.o, k.h, k.l, k.c, k.v));
        }
    }
    crate::chat::Thing { kind: "chart", title: format!("{}, every {every}", c.symbol), address: Some(format!("{} · {}", c.symbol, every)), text }
}

/// The bots for Telegram and Discord, with whether each is paired and running. Never a token.
#[utoipa::path(get, path = "/api/v1/bots", tag = "bots", responses((status = 200, body = Vec<crate::bots::Bot>)))]
async fn bots_list(State(app): State<App>) -> Result<Json<Vec<crate::bots::Bot>>> {
    Ok(Json(app.bots.all()?))
}

/// Adds a bot, once its service says the token is a bot's, and starts it. Its pairing code comes with it.
#[utoipa::path(post, path = "/api/v1/bots", tag = "bots", request_body = crate::bots::NewBot, responses((status = 200, body = crate::bots::Bot), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn bot_add(State(app): State<App>, Json(body): Json<crate::bots::NewBot>) -> Result<Json<crate::bots::Bot>> {
    Ok(Json(app.bots.add(body).await?))
}

/// Stops a bot and forgets it, with its token and what it kept of its chats. Its session stays.
#[utoipa::path(delete, path = "/api/v1/bots/{id}", tag = "bots", params(("id" = String, Path, description = "The bot's id")), responses((status = 200, body = crate::bots::Bot), (status = 404, body = Problem)))]
async fn bot_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::bots::Bot>> {
    Ok(Json(app.bots.remove(&id).await?))
}

/// Connects a bot again now: one that waits for its next try, or one its service refused.
#[utoipa::path(post, path = "/api/v1/bots/{id}/connect", tag = "bots", params(("id" = String, Path, description = "The bot's id")), responses((status = 200, body = crate::bots::Bot), (status = 404, body = Problem)))]
async fn bot_connect(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::bots::Bot>> {
    Ok(Json(app.bots.connect(&id)?))
}

/// Every message a bot got and sent, the newest last: the owner's, and those of others it did not answer.
#[utoipa::path(get, path = "/api/v1/bots/{id}/messages", tag = "bots", params(("id" = String, Path, description = "The bot's id")), responses((status = 200, body = Vec<crate::bots::Said>)))]
async fn bot_messages(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::bots::Said>>> {
    Ok(Json(app.bots.said(&id)?))
}

/// The person's own linked accounts on WhatsApp, Telegram and Discord, with what linking waits for. Never a secret.
#[utoipa::path(get, path = "/api/v1/linked", tag = "linked", responses((status = 200, body = Vec<crate::linked::Account>)))]
async fn linked_list(State(app): State<App>) -> Result<Json<Vec<crate::linked::Account>>> {
    Ok(Json(app.linked.all()?))
}

/// Links an account, once the person ticked that they understood what it risks (G2). Discord: linked at once.
/// Telegram: waits for the code Telegram sends. WhatsApp: waits for the phone (a QR code, or a code to type).
#[utoipa::path(post, path = "/api/v1/linked", tag = "linked", request_body = crate::linked::NewLink, responses((status = 200, body = crate::linked::Account), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_add(State(app): State<App>, Json(body): Json<crate::linked::NewLink>) -> Result<Json<crate::linked::Account>> {
    Ok(Json(app.linked.link(body).await?))
}

/// The person's answer to a step of linking: Telegram's code, then the account's password if it has one.
#[utoipa::path(post, path = "/api/v1/linked/{id}/answer", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = crate::linked::Answer, responses((status = 200, body = crate::linked::Account), (status = 422, body = Problem)))]
async fn linked_answer(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::linked::Answer>) -> Result<Json<crate::linked::Account>> {
    Ok(Json(app.linked.answer(&id, body).await?))
}

/// Removes an account from Demido: signed out at the service where Demido can (Telegram, WhatsApp), and its
/// sign-in, its chats and what was kept of them deleted.
#[utoipa::path(delete, path = "/api/v1/linked/{id}", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = crate::linked::Account), (status = 404, body = Problem)))]
async fn linked_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::linked::Account>> {
    Ok(Json(app.linked.unlink(&id).await?))
}

/// An account's chats, the newest first.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Vec<crate::linked::Chat>)))]
async fn linked_chats(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::linked::Chat>>> {
    Ok(Json(app.linked.chats(&id)?))
}

/// Connects an account again now: one that waits for its next try, or one its service refused.
#[utoipa::path(post, path = "/api/v1/linked/{id}/connect", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = crate::linked::Account), (status = 404, body = Problem)))]
async fn linked_connect(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::linked::Account>> {
    Ok(Json(app.linked.connect(&id)?))
}

/// Sets every chat of an account as read in Demido: its own unread counts only. Nothing is marked at the service.
#[utoipa::path(post, path = "/api/v1/linked/{id}/read", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = bool), (status = 404, body = Problem)))]
async fn linked_all_read(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    app.linked.all_read(&id)?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedLines {
    /// `true` asks the service for the newest too.
    pub fresh: Option<bool>,
    /// The messages before this time (milliseconds since 1970); none kept, and WhatsApp's phone is asked for more.
    pub before: Option<i64>,
    /// A Telegram forum's topic only, by its id (`1` is the General topic).
    pub topic: Option<String>,
    /// Those around this one, itself with them, by its id, however old: about 50 on each side.
    pub around: Option<String>,
    /// The 50 after this one, by its id: what follows an old part of the chat.
    pub after: Option<String>,
    /// Those around the first one written since this moment (milliseconds since 1970).
    pub from: Option<i64>,
    /// Only these, by their ids with commas between, 200 at most, as they are kept now: what a window shows of older ones
    /// and hears has changed. One that is not kept any more is left out. The service is not asked.
    pub ids: Option<String>,
}

/// A chat's messages, the oldest first: the newest, those before a time, or some by their ids.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/messages", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id at the service"), LinkedLines), responses((status = 200, body = Vec<crate::linked::Line>), (status = 502, body = Problem)))]
async fn linked_lines(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<LinkedLines>) -> Result<Json<Vec<crate::linked::Line>>> {
    if let Some(ids) = &q.ids {
        return Ok(Json(app.linked.these(&id, &chat, &ids.split(',').filter(|i| !i.is_empty()).take(200).collect::<Vec<_>>())?));
    }
    let topic = q.topic.as_deref();
    if let Some(msg) = &q.around {
        return Ok(Json(app.linked.around(&id, &chat, topic, msg).await?));
    }
    if let Some(msg) = &q.after {
        return Ok(Json(app.linked.newer(&id, &chat, topic, msg).await?));
    }
    if let Some(at) = q.from {
        return Ok(Json(app.linked.from_time(&id, &chat, topic, at).await?));
    }
    Ok(Json(match (q.before, topic) {
        (Some(before), Some(topic)) => app.linked.topic_older(&id, &chat, topic, before).await?,
        (None, Some(topic)) => app.linked.topic_lines(&id, &chat, topic, q.fresh.unwrap_or(false)).await?,
        (Some(before), None) => app.linked.older(&id, &chat, before).await?,
        (None, None) => app.linked.lines(&id, &chat, q.fresh.unwrap_or(false)).await?,
    }))
}

/// A Telegram forum group's topics, as Telegram lists them now (DECISIONS G39).
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/topics", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The group's id")), responses((status = 200, body = Object), (status = 422, body = Problem)))]
async fn linked_topics(State(app): State<App>, Path((id, chat)): Path<(String, String)>) -> Result<Json<Value>> {
    Ok(Json(app.linked.topics(&id, &chat).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedMembersQuery {
    /// A name or nickname's start, to find up to 100 by.
    pub q: Option<String>,
    /// The page of recent members to go on from: the `next` of the page before.
    pub after: Option<String>,
}

/// A Discord server's members, laid out as Discord's list is: the roles shown apart, then Online, then Offline
/// (DECISIONS G48). Every member for a person who may manage roles, kick or ban there; else the 10,000 who joined
/// most recently, 1,000 at a time; or those found by name.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/members", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "A channel of the server, or the server's id"), LinkedMembersQuery), responses((status = 200, body = Object), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_members(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<LinkedMembersQuery>) -> Result<Json<Value>> {
    Ok(Json(app.linked.members(&id, &chat, q.q.as_deref().unwrap_or_default(), q.after.as_deref()).await?))
}

/// A direct message with someone on Discord, opened (or the one there is), kept and given back (DECISIONS G48).
#[utoipa::path(post, path = "/api/v1/linked/{id}/people/{who}/direct", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "The person's user id")), responses((status = 200, body = crate::linked::Chat), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_open_direct(State(app): State<App>, Path((id, who)): Path<(String, String)>) -> Result<Json<crate::linked::Chat>> {
    Ok(Json(app.linked.open_direct(&id, &who).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedCommentsQuery {
    /// The comments before this one, by its id; none asks for the newest.
    pub before: Option<String>,
}

/// A Telegram channel post's comments, the oldest first (DECISIONS G39).
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/comments", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The channel's id"), ("msg" = String, Path, description = "The post's id"), LinkedCommentsQuery), responses((status = 200, body = Vec<crate::linked::Line>), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_comments(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Query(q): Query<LinkedCommentsQuery>) -> Result<Json<Vec<crate::linked::Line>>> {
    Ok(Json(app.linked.comments(&id, &chat, &msg, q.before.as_deref()).await?))
}

/// A comment under a Telegram channel's post, as the person (DECISIONS G39).
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/comments", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The channel's id"), ("msg" = String, Path, description = "The post's id")), request_body = crate::linked::threads::Comment, responses((status = 200, body = crate::linked::Line), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_comment(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<crate::linked::threads::Comment>) -> Result<Json<crate::linked::Line>> {
    Ok(Json(app.linked.comment(&id, &chat, &msg, body).await?))
}

/// Sends a message as the person, as they wrote it in the window: words, perhaps in answer to another, perhaps
/// with a file uploaded first (`POST /api/v1/linked/{id}/uploads`).
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/send", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id at the service")), request_body = crate::linked::more::Outgoing, responses((status = 200, body = crate::linked::Line), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_send(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<crate::linked::more::Outgoing>) -> Result<Json<crate::linked::Line>> {
    Ok(Json(app.linked.send_full(&id, &chat, body).await?))
}

#[derive(Serialize, ToSchema)]
pub struct LinkedUpload {
    /// What to send it by.
    pub upload: String,
}

/// A file to send, kept until it is sent (or until the account is removed). Its bytes are the body.
#[utoipa::path(post, path = "/api/v1/linked/{id}/uploads", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = LinkedUpload), (status = 422, body = Problem)))]
async fn linked_upload(State(app): State<App>, Path(id): Path<String>, body: axum::body::Bytes) -> Result<Json<LinkedUpload>> {
    Ok(Json(LinkedUpload { upload: app.linked.upload(&id, &body).await? }))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedFileQuery {
    /// `true`: to be saved, not shown.
    pub download: Option<bool>,
}

/// A file kept on disk, as a picture, a video or a sound is shown (with `Range`, so that a video or a voice message
/// can be moved through), or as a download. Never a page: `nosniff` and a `sandbox` policy.
/// What a file of a linked account is answered with: its type, its length, its part, shown or saved.
fn file_head(mime: &str, name: &str, download: bool, size: u64, wanted: Option<(u64, u64)>) -> axum::http::response::Builder {
    let length = wanted.map_or(size, |(_, l)| l);
    let shown = !download && ["image/", "video/", "audio/"].iter().any(|k| mime.starts_with(k));
    // Pages and scripts are never shown: anything else is a download.
    let mime = if mime.contains("html") || mime.contains("javascript") || mime.contains("svg") { "application/octet-stream" } else { mime };
    let mut response = Response::builder()
        .status(if wanted.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK })
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, length)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, format!("{}; {}", if shown { "inline" } else { "attachment" }, files::file_called(name)))
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "sandbox; default-src 'none'")
        .header(header::CACHE_CONTROL, "private, max-age=86400");
    if let Some((start, length)) = wanted {
        response = response.header(header::CONTENT_RANGE, format!("bytes {start}-{}/{size}", start + length - 1));
    }
    response
}

async fn kept_file(path: &std::path::Path, mime: &str, name: &str, download: bool, headers: &HeaderMap) -> Result<Response> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let size = tokio::fs::metadata(path).await?.len();
    let Ok(wanted) = crate::folder::range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), size) else {
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))]).into_response());
    };
    let (start, length) = wanted.unwrap_or((0, size));
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(std::io::SeekFrom::Start(start)).await?;
    file_head(mime, name, download, size, wanted).body(axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(file.take(length)))).map_err(|e| Error::Other(e.to_string()))
}

/// A file served as it comes: from the part being fetched, or, far ahead of it in a Telegram file, fetched from
/// there at once (`linked/stream.rs`).
async fn growing_file(app: &App, (id, chat, msg): (&str, &str, &str), g: std::sync::Arc<crate::linked::stream::Growing>, download: bool, headers: &HeaderMap) -> Result<Response> {
    use crate::linked::stream::{AHEAD, Grow, growing_body, limited};
    let size = g.size;
    let Ok(wanted) = crate::folder::range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), size) else {
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))]).into_response());
    };
    let (start, length) = wanted.unwrap_or((0, size));
    let have = match &*g.have.borrow() {
        Grow::At(n) => *n,
        Grow::Done => size,
        Grow::Failed(_) => 0,
    };
    let head = file_head(&g.mime, &g.name, download, size, wanted);
    let body = if g.service == "telegram" && start > have + AHEAD {
        axum::body::Body::from_stream(limited(app.linked.fetch_from(id, chat, msg, start).await?, length))
    } else {
        axum::body::Body::from_stream(growing_body(g.clone(), start, start + length))
    };
    head.body(body).map_err(|e| Error::Other(e.to_string()))
}

/// A message's file: a picture, a video, a voice message, a document. Fetched from the service the first time.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/file", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id"), LinkedFileQuery), responses((status = 200, description = "The file"), (status = 206, description = "Part of the file"), (status = 404, body = Problem), (status = 502, body = Problem)))]
async fn linked_file(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Query(q): Query<LinkedFileQuery>, headers: HeaderMap) -> Result<Response> {
    let download = q.download.unwrap_or(false);
    match app.linked.serve(&id, &chat, &msg).await? {
        crate::linked::stream::Served::Kept { path, mime, name } => kept_file(&path, &mime, &name, download, &headers).await,
        crate::linked::stream::Served::Growing(g) => growing_file(&app, (&id, &chat, &msg), g, download, &headers).await,
    }
}

/// A message's thumbnail as its bubble shows it (a photo's, a video's, a document's, a link preview's); while
/// Telegram is slow to give it, the tiny one the message carries (not to be kept), and `linked.thumb` says when it
/// has come. 404 when there is none: WhatsApp's are in the message.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/thumb", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), responses((status = 200, description = "The thumbnail, a JPEG"), (status = 404, body = Problem)))]
async fn linked_thumb(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, headers: HeaderMap) -> Result<Response> {
    match app.linked.thumb(&id, &chat, &msg).await? {
        Some(crate::linked::act::Thumb::Kept(path)) => kept_file(&path, "image/jpeg", "thumb.jpg", false, &headers).await,
        // The tiny one, while the real one is fetched: never kept by the browser under this address.
        Some(crate::linked::act::Thumb::Tiny(bytes)) => Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "no-store")
            .header("x-content-type-options", "nosniff")
            .body(axum::body::Body::from(bytes))
            .map_err(|e| Error::Other(e.to_string())),
        None => Err(Error::NotFound("No thumbnail.".into())),
    }
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedForward {
    /// The chats to forward to, by their ids.
    pub to: Vec<String>,
    /// A name the window gives this sending, given again when it is tried again: then it still arrives only once.
    #[serde(default)]
    pub key: Option<String>,
}

/// Forwards a message to other chats, as forwarded. How many arrived.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/forward", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedForward, responses((status = 200, body = usize), (status = 422, body = Problem)))]
async fn linked_forward(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedForward>) -> Result<Json<usize>> {
    Ok(Json(app.linked.forward(&id, &chat, &[msg], &body.to, body.key.as_deref()).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedFlag {
    pub on: bool,
    /// For how many seconds, where the service lets go of it by itself (a message pinned in WhatsApp: a day, a week or a
    /// month).
    #[serde(default)]
    pub lasts: Option<i64>,
}

/// Pins a message in its chat for everyone, or unpins it.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/pin", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedFlag, responses((status = 200, body = bool)))]
async fn linked_pin(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedFlag>) -> Result<Json<bool>> {
    app.linked.pin(&id, &chat, &msg, body.on, body.lasts).await?;
    Ok(Json(true))
}

/// Stars a message, or no longer (Telegram: saved to Saved Messages).
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/star", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedFlag, responses((status = 200, body = bool)))]
async fn linked_star(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedFlag>) -> Result<Json<bool>> {
    app.linked.star(&id, &chat, &msg, body.on).await?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedVote {
    /// The answers chosen: Telegram's by their `option`, WhatsApp's by their words. None takes the vote back.
    pub options: Vec<String>,
}

/// Votes in a poll.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/vote", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedVote, responses((status = 200, body = crate::linked::Line)))]
async fn linked_vote(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedVote>) -> Result<Json<crate::linked::Line>> {
    Ok(Json(app.linked.vote(&id, &chat, &msg, &body.options).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedPress {
    /// The button's `data`, as the message holds it.
    pub data: String,
}

/// Presses a bot's button under its message: what the bot answered.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/press", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedPress, responses((status = 200, body = Object)))]
async fn linked_press(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedPress>) -> Result<Json<Value>> {
    Ok(Json(app.linked.press(&id, &chat, &msg, &body.data).await?))
}

/// A chat's pinned messages, the newest first.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/pinned", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id")), responses((status = 200, body = Vec<crate::linked::Line>)))]
async fn linked_pinned(State(app): State<App>, Path((id, chat)): Path<(String, String)>) -> Result<Json<Vec<crate::linked::Line>>> {
    Ok(Json(app.linked.pinned(&id, &chat).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedClear {
    /// The chat itself goes too.
    #[serde(default)]
    pub delete: bool,
}

/// Clears a chat's messages for the person, or deletes the chat.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/clear", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id")), request_body = LinkedClear, responses((status = 200, body = bool)))]
async fn linked_clear(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedClear>) -> Result<Json<bool>> {
    app.linked.clear(&id, &chat, body.delete).await?;
    Ok(Json(true))
}

/// Blocks someone, or unblocks them.
#[utoipa::path(post, path = "/api/v1/linked/{id}/people/{who}/block", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "The person's id")), request_body = LinkedFlag, responses((status = 200, body = bool)))]
async fn linked_block(State(app): State<App>, Path((id, who)): Path<(String, String)>, Json(body): Json<LinkedFlag>) -> Result<Json<bool>> {
    app.linked.block(&id, &who, body.on).await?;
    Ok(Json(true))
}

/// Whether someone is online, or when they last were, as the service says; null when it does not.
#[utoipa::path(get, path = "/api/v1/linked/{id}/presence/{who}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "The person's id")), responses((status = 200, body = Object)))]
async fn linked_presence(State(app): State<App>, Path((id, who)): Path<(String, String)>) -> Result<Json<Value>> {
    Ok(Json(app.linked.watch_presence(&id, &who).await?.unwrap_or(Value::Null)))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedNewChat {
    /// A phone number with its country code; on Telegram also a username.
    pub q: String,
}

/// Starts a chat with a number or a username: the chat, kept.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = LinkedNewChat, responses((status = 200, body = crate::linked::Chat), (status = 404, body = Problem)))]
async fn linked_new_chat(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LinkedNewChat>) -> Result<Json<crate::linked::Chat>> {
    Ok(Json(app.linked.start_chat(&id, &body.q).await?))
}

/// The people the person can start a chat with.
#[utoipa::path(get, path = "/api/v1/linked/{id}/contacts", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object)))]
async fn linked_contacts(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.contacts(&id).await?))
}

/// The person's folders of chats (Telegram's).
#[utoipa::path(get, path = "/api/v1/linked/{id}/folders", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object)))]
async fn linked_folders(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.folders(&id).await?))
}

/// The person's stickers: their sets, recent and favourites (Telegram), or their favourites and those of their chats (WhatsApp).
#[utoipa::path(get, path = "/api/v1/linked/{id}/stickers", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object)))]
async fn linked_stickers(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.stickers(&id).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedSetQuery {
    pub hash: String,
}

/// The stickers of one of the person's Telegram sets.
#[utoipa::path(get, path = "/api/v1/linked/{id}/stickers/sets/{set}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("set" = String, Path, description = "The set's id"), LinkedSetQuery), responses((status = 200, body = Object)))]
async fn linked_sticker_set(State(app): State<App>, Path((id, set)): Path<(String, String)>, Query(q): Query<LinkedSetQuery>) -> Result<Json<Value>> {
    Ok(Json(app.linked.sticker_set(&id, &set, &q.hash).await?))
}

/// A sticker or a GIF of the person's Telegram sets.
#[utoipa::path(get, path = "/api/v1/linked/{id}/stickers/{doc}/file", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("doc" = String, Path, description = "The sticker's id")), responses((status = 200, description = "The sticker")))]
async fn linked_sticker_file(State(app): State<App>, Path((id, doc)): Path<(String, String)>, headers: HeaderMap) -> Result<Response> {
    let (path, mime) = app.linked.sticker_file(&id, &doc).await?;
    kept_file(&path, &mime, "sticker", false, &headers).await
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedGifSearch {
    /// The words; none asks for what is trending.
    pub q: Option<String>,
    /// The next page's mark, as the last answer gave it.
    pub next: Option<String>,
}

/// GIFs found for words (DECISIONS G40): Telegram's through its GIF bot, Discord's through Tenor; a WhatsApp
/// account's through one of the person's Telegram or Discord accounts, which the answer names.
#[utoipa::path(get, path = "/api/v1/linked/{id}/gifs/search", tag = "linked", params(("id" = String, Path, description = "The account's id"), LinkedGifSearch), responses((status = 200, body = Object), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_gif_search(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkedGifSearch>) -> Result<Json<Value>> {
    Ok(Json(app.linked.gif_search(&id, q.q.as_deref().unwrap_or_default(), q.next.as_deref()).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedTenorQuery {
    /// The Tenor file's address, as the search gave it.
    pub src: String,
}

/// A Tenor GIF found through Discord, fetched once and kept, so that the window can show it.
#[utoipa::path(get, path = "/api/v1/linked/{id}/gifs/tenor", tag = "linked", params(("id" = String, Path, description = "The account's id"), LinkedTenorQuery), responses((status = 200, description = "The GIF, an MP4"), (status = 422, body = Problem)))]
async fn linked_tenor(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkedTenorQuery>, headers: HeaderMap) -> Result<Response> {
    let path = app.linked.tenor_file(&id, &q.src).await?;
    kept_file(&path, "video/mp4", "gif", false, &headers).await
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedStoreQuery {
    /// Words to find sets by; none shows the sets Telegram features.
    pub q: Option<String>,
    /// The emoji store (custom emoji packs, DECISIONS G51) in place of the sticker store.
    pub emoji: Option<bool>,
}

/// Telegram's sticker store: the sets it features, or those a search finds (DECISIONS G40).
#[utoipa::path(get, path = "/api/v1/linked/{id}/stickers/store", tag = "linked", params(("id" = String, Path, description = "The account's id"), LinkedStoreQuery), responses((status = 200, body = Object), (status = 422, body = Problem)))]
async fn linked_sticker_store(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkedStoreQuery>) -> Result<Json<Value>> {
    Ok(Json(app.linked.sticker_store(&id, q.q.as_deref().unwrap_or_default(), q.emoji == Some(true)).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedSetAdd {
    /// The set's access hash, as the store gave it.
    pub hash: String,
    /// `true` adds the set to the person's stickers; `false` takes it away.
    pub on: bool,
}

/// A sticker made one of the person's favourites, or no longer: Telegram's by `doc`; WhatsApp's by `doc` (a favourite)
/// or by `chat` and `msg` (a message that carries it).
#[derive(Deserialize, ToSchema)]
pub struct LinkedFave {
    pub doc: Option<String>,
    pub chat: Option<String>,
    pub msg: Option<String>,
    /// `true` makes it a favourite; `false` takes it away.
    pub on: bool,
}

/// A sticker made one of the person's favourites, or no longer, on all their devices (DECISIONS G50).
#[utoipa::path(put, path = "/api/v1/linked/{id}/stickers/faved", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = LinkedFave, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_sticker_fave(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LinkedFave>) -> Result<Json<bool>> {
    let message = body.chat.as_deref().zip(body.msg.as_deref());
    app.linked.fave_sticker(&id, body.doc.as_deref(), message, body.on).await?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct EmojiQuery {
    /// The custom emoji's documents, by commas.
    pub ids: String,
}

/// Telegram's custom emoji by their documents: what each is drawn from and the emoji it stands for (DECISIONS G51).
#[utoipa::path(get, path = "/api/v1/linked/{id}/emoji", tag = "linked", params(("id" = String, Path, description = "The account's id"), EmojiQuery), responses((status = 200, body = Object), (status = 422, body = Problem)))]
async fn linked_emoji(State(app): State<App>, Path(id): Path<String>, Query(q): Query<EmojiQuery>) -> Result<Json<Value>> {
    let ids: Vec<String> = q.ids.split(',').map(|s| s.trim().to_string()).collect();
    Ok(Json(app.linked.custom_emoji(&id, &ids).await?))
}

/// The person's custom emoji packs, and whether their Telegram account is Premium (DECISIONS G51).
#[utoipa::path(get, path = "/api/v1/linked/{id}/emoji/sets", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object), (status = 422, body = Problem)))]
async fn linked_emoji_sets(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.emoji_sets(&id).await?))
}

/// A GIF saved to the person's GIFs, or taken away (Telegram).
#[derive(Deserialize, ToSchema)]
pub struct LinkedGifSave {
    /// The GIF's document: one of the saved GIFs, or one the search found.
    pub doc: String,
    /// `true` saves it; `false` takes it away.
    pub on: bool,
}

/// A GIF saved to the person's Telegram GIFs, or taken away, on all their devices (DECISIONS G50).
#[utoipa::path(put, path = "/api/v1/linked/{id}/gifs/saved", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = LinkedGifSave, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_gif_save(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LinkedGifSave>) -> Result<Json<bool>> {
    app.linked.save_gif(&id, &body.doc, body.on).await?;
    Ok(Json(true))
}

/// A Telegram sticker set added to the person's stickers, on all their devices, or taken away.
#[utoipa::path(put, path = "/api/v1/linked/{id}/stickers/sets/{set}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("set" = String, Path, description = "The set's id")), request_body = LinkedSetAdd, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_sticker_set_add(State(app): State<App>, Path((id, set)): Path<(String, String)>, Json(body): Json<LinkedSetAdd>) -> Result<Json<bool>> {
    app.linked.sticker_set_add(&id, &set, &body.hash, body.on).await?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedSecretStart {
    /// The person to have it with: their chat's id (a person on Telegram).
    pub user: String,
}

/// The person starts a Telegram secret chat (DECISIONS G45). It begins when the other phone answers, and it is
/// read in Demido only. Answers the secret chat's own chat.
#[utoipa::path(post, path = "/api/v1/linked/{id}/secret", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = LinkedSecretStart, responses((status = 200, body = String), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_secret_start(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LinkedSecretStart>) -> Result<Json<String>> {
    Ok(Json(app.linked.secret_start(&id, &body.user).await?))
}

/// The person accepts someone's request for a secret chat, here: it will be read in Demido only.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/secret/accept", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The secret chat")), responses((status = 200, body = bool), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_secret_accept(State(app): State<App>, Path((id, chat)): Path<(String, String)>) -> Result<Json<bool>> {
    app.linked.secret_accept(&id, &chat).await?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedSecretClose {
    /// Its messages go too, on both sides.
    #[serde(default)]
    pub delete: bool,
}

/// A request declined, or a secret chat ended, on both sides.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/secret/close", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The secret chat")), request_body = LinkedSecretClose, responses((status = 200, body = bool), (status = 502, body = Problem)))]
async fn linked_secret_close(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedSecretClose>) -> Result<Json<bool>> {
    app.linked.secret_close(&id, &chat, body.delete).await?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedSecretTimer {
    /// Seconds a message lasts once seen; 0, forever.
    pub seconds: i32,
}

/// How long a secret chat's messages last once seen, for both sides, from now on.
#[utoipa::path(put, path = "/api/v1/linked/{id}/chats/{chat}/secret/timer", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The secret chat")), request_body = LinkedSecretTimer, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_secret_timer(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedSecretTimer>) -> Result<Json<bool>> {
    app.linked.secret_timer(&id, &chat, body.seconds).await?;
    Ok(Json(true))
}

/// The calls ringing or going now, on every account (DECISIONS G42).
#[utoipa::path(get, path = "/api/v1/linked/calls", tag = "linked", responses((status = 200, body = Vec<crate::linked::calls::Call>)))]
async fn linked_calls(State(app): State<App>) -> Json<Vec<crate::linked::calls::Call>> {
    Json(app.linked.calls_now())
}

/// The person calls someone through their WhatsApp or their Telegram, one to one. A Telegram call is started by
/// the window, which gives the hash of its half of the key (DECISIONS G49).
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/call", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The person's chat"), LinkedCallVideo), request_body(content = Option<crate::linked::calls::CallKey>), responses((status = 200, body = crate::linked::calls::Call), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_call(
    State(app): State<App>,
    Path((id, chat)): Path<(String, String)>,
    Query(q): Query<LinkedCallVideo>,
    key: Option<Json<crate::linked::calls::CallKey>>,
) -> Result<Json<crate::linked::calls::Call>> {
    let key = key.map(|Json(k)| k).unwrap_or_default();
    Ok(Json(app.linked.call(&id, &chat, q.video.unwrap_or(false), &key).await?))
}

/// Telegram's numbers for a call's key exchange (its prime, generator and randomness), for the window that runs
/// the call (DECISIONS G49).
#[utoipa::path(get, path = "/api/v1/linked/{id}/calls/dh", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_call_dh(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.call_dh(&id).await?))
}

/// Telegram's settings for calls, as its JSON.
#[utoipa::path(get, path = "/api/v1/linked/{id}/calls/config", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_call_config(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.call_config(&id).await?))
}

/// What the window that runs a Telegram call says of it: its connection, the other side's camera, the key's
/// emojis. A connection that failed ends the call.
#[utoipa::path(put, path = "/api/v1/linked/{id}/calls/{call}/seen", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("call" = String, Path, description = "The call's id")), request_body = crate::linked::tgcalls::CallSeen, responses((status = 200, body = crate::linked::calls::Call), (status = 404, body = Problem)))]
async fn linked_call_seen(State(app): State<App>, Path((id, call)): Path<(String, String)>, Json(body): Json<crate::linked::tgcalls::CallSeen>) -> Result<Json<crate::linked::calls::Call>> {
    Ok(Json(app.linked.call_seen(&id, &call, &body).await?))
}

/// A Telegram call's signaling, over a WebSocket: the window's packets out, the other side's in, each already
/// encrypted with the call's key.
async fn linked_call_signaling(State(app): State<App>, Extension(who): Extension<LetIn>, Path((id, call)): Path<(String, String)>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    let linked = app.linked.clone();
    upgrade.on_upgrade(async move |socket| {
        who.for_as_long(app, linked.call_signaling(socket, id, call)).await;
    })
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedCallVideo {
    /// With the camera on: a video call, or a video call answered with video (DECISIONS G46).
    pub video: Option<bool>,
}

/// A call answered, declined or hung up: `answer`, `decline`, `hangup`; and for a Telegram call the person made,
/// `confirm` once the other side answered. A Telegram call is answered and confirmed with the window's part of the
/// key (DECISIONS G49).
#[utoipa::path(post, path = "/api/v1/linked/{id}/calls/{call}/{what}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("call" = String, Path, description = "The call's id"), ("what" = String, Path, description = "answer, decline, hangup or confirm"), LinkedCallVideo), request_body(content = Option<crate::linked::calls::CallKey>), responses((status = 200, body = bool), (status = 404, body = Problem), (status = 502, body = Problem)))]
async fn linked_call_act(
    State(app): State<App>,
    Path((id, call, what)): Path<(String, String, String)>,
    Query(q): Query<LinkedCallVideo>,
    key: Option<Json<crate::linked::calls::CallKey>>,
) -> Result<Json<bool>> {
    let key = key.map(|Json(k)| k).unwrap_or_default();
    match what.as_str() {
        "answer" => app.linked.answer_call(&id, &call, q.video.unwrap_or(false), &key).await.map(|_| ())?,
        "confirm" => app.linked.call_confirm(&id, &call, &key).await.map(|_| ())?,
        "decline" => app.linked.decline_call(&id, &call).await?,
        "hangup" => app.linked.hang_up(&id, &call).await?,
        _ => return Err(crate::Error::NotFound("Answer, decline or hang up.".into())),
    }
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedMute {
    pub muted: bool,
}

/// The person's microphone muted in a call, or not.
#[utoipa::path(put, path = "/api/v1/linked/{id}/calls/{call}/mute", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("call" = String, Path, description = "The call's id")), request_body = LinkedMute, responses((status = 200, body = crate::linked::calls::Call), (status = 404, body = Problem)))]
async fn linked_call_mute(State(app): State<App>, Path((id, call)): Path<(String, String)>, Json(body): Json<LinkedMute>) -> Result<Json<crate::linked::calls::Call>> {
    Ok(Json(app.linked.mute_call(&id, &call, body.muted).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedCamera {
    pub on: bool,
}

/// The person's camera on in a call (turning it to video, or accepting the other side's asking), or off.
#[utoipa::path(put, path = "/api/v1/linked/{id}/calls/{call}/camera", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("call" = String, Path, description = "The call's id")), request_body = LinkedCamera, responses((status = 200, body = crate::linked::calls::Call), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn linked_call_camera(State(app): State<App>, Path((id, call)): Path<(String, String)>, Json(body): Json<LinkedCamera>) -> Result<Json<crate::linked::calls::Call>> {
    Ok(Json(app.linked.camera(&id, &call, body.on).await?))
}

/// A video call's pictures, over a WebSocket: the person's camera in, the other side's out, as H.264.
async fn linked_call_pictures(State(app): State<App>, Extension(who): Extension<LetIn>, Path((id, call)): Path<(String, String)>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    let linked = app.linked.clone();
    upgrade.on_upgrade(async move |socket| {
        who.for_as_long(app, linked.call_pictures(socket, id, call)).await;
    })
}

/// A call's voices, over a WebSocket: the person's microphone in, the other side out, 16 kHz mono 16-bit PCM.
async fn linked_call_voice(State(app): State<App>, Extension(who): Extension<LetIn>, Path((id, call)): Path<(String, String)>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    let linked = app.linked.clone();
    upgrade.on_upgrade(async move |socket| {
        who.for_as_long(app, linked.call_voice(socket, id, call)).await;
    })
}

/// The person's GIFs: Telegram's saved ones, or those of their chats (WhatsApp).
#[utoipa::path(get, path = "/api/v1/linked/{id}/gifs", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object)))]
async fn linked_gifs(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.gifs(&id).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedFresh {
    /// Ask the service again (Telegram's stories).
    pub fresh: Option<bool>,
}

/// The stories and statuses of the last day, the person's own first.
#[utoipa::path(get, path = "/api/v1/linked/{id}/stories", tag = "linked", params(("id" = String, Path, description = "The account's id"), LinkedFresh), responses((status = 200, body = Vec<crate::linked::Story>)))]
async fn linked_stories(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkedFresh>) -> Result<Json<Vec<crate::linked::Story>>> {
    Ok(Json(app.linked.stories(&id, q.fresh.unwrap_or(false)).await?))
}

/// Posts a story or a status as the person, for a day.
#[utoipa::path(post, path = "/api/v1/linked/{id}/stories", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = crate::linked::social::StoryPost, responses((status = 200, body = crate::linked::Story)))]
async fn linked_story_post(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::linked::social::StoryPost>) -> Result<Json<crate::linked::Story>> {
    Ok(Json(app.linked.post_story(&id, body).await?))
}

/// Who saw one of the person's own stories (DECISIONS G41).
#[utoipa::path(get, path = "/api/v1/linked/{id}/stories/{story}/viewers", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("story" = String, Path, description = "The story's id")), responses((status = 200, body = Object), (status = 404, body = Problem)))]
async fn linked_story_viewers(State(app): State<App>, Path((id, story)): Path<(String, String)>) -> Result<Json<Value>> {
    Ok(Json(app.linked.story_viewers(&id, &story).await?))
}

/// Takes one of the person's stories away.
#[utoipa::path(delete, path = "/api/v1/linked/{id}/stories/{story}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("story" = String, Path, description = "The story's id")), responses((status = 200, body = bool)))]
async fn linked_story_delete(State(app): State<App>, Path((id, story)): Path<(String, String)>) -> Result<Json<bool>> {
    app.linked.delete_story(&id, &story).await?;
    Ok(Json(true))
}

/// A story's file.
#[utoipa::path(get, path = "/api/v1/linked/{id}/stories/{who}/{story}/file", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "Who showed it"), ("story" = String, Path, description = "The story's id")), responses((status = 200, description = "The photo or the video")))]
async fn linked_story_file(State(app): State<App>, Path((id, who, story)): Path<(String, String, String)>, headers: HeaderMap) -> Result<Response> {
    let (path, mime) = app.linked.story_file(&id, &who, &story).await?;
    kept_file(&path, &mime, "story", false, &headers).await
}

/// The person saw a story: where they send read receipts, the one who showed it is told.
#[utoipa::path(post, path = "/api/v1/linked/{id}/stories/{who}/{story}/seen", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "Who showed it"), ("story" = String, Path, description = "The story's id")), responses((status = 200, body = bool)))]
async fn linked_story_seen(State(app): State<App>, Path((id, who, story)): Path<(String, String, String)>) -> Result<Json<bool>> {
    app.linked.see_story(&id, &who, &story).await?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedWords {
    pub text: String,
    /// A name the window gives this sending, given again when it is tried again: then it still arrives only once.
    #[serde(default)]
    pub key: Option<String>,
}

/// Answers someone's story: a message to them, in answer to it.
#[utoipa::path(post, path = "/api/v1/linked/{id}/stories/{who}/{story}/reply", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "Who showed it"), ("story" = String, Path, description = "The story's id")), request_body = LinkedWords, responses((status = 200, body = bool)))]
async fn linked_story_reply(State(app): State<App>, Path((id, who, story)): Path<(String, String, String)>, Json(body): Json<LinkedWords>) -> Result<Json<bool>> {
    app.linked.reply_story(&id, &who, &story, &body.text, body.key).await?;
    Ok(Json(true))
}

/// Makes a group with its first members.
#[utoipa::path(post, path = "/api/v1/linked/{id}/groups", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = crate::linked::social::NewGroup, responses((status = 200, body = crate::linked::Chat)))]
async fn linked_group_new(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::linked::social::NewGroup>) -> Result<Json<crate::linked::Chat>> {
    Ok(Json(app.linked.new_group(&id, body).await?))
}

/// Changes a group: its name, its description, its members and admins; or the person leaves it.
#[utoipa::path(patch, path = "/api/v1/linked/{id}/groups/{chat}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The group's id")), request_body = crate::linked::social::GroupChange, responses((status = 200, body = Object)))]
async fn linked_group_change(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<crate::linked::social::GroupChange>) -> Result<Json<Value>> {
    Ok(Json(app.linked.change_group(&id, &chat, body).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedReset {
    /// A new link; the old one stops working.
    pub reset: Option<bool>,
}

/// A group's invite link.
#[utoipa::path(get, path = "/api/v1/linked/{id}/groups/{chat}/link", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The group's id"), LinkedReset), responses((status = 200, body = String)))]
async fn linked_group_link(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<LinkedReset>) -> Result<Json<String>> {
    Ok(Json(app.linked.invite_link(&id, &chat, q.reset.unwrap_or(false)).await?))
}

/// The person's own profile at the service.
#[utoipa::path(get, path = "/api/v1/linked/{id}/profile", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object)))]
async fn linked_profile(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.profile(&id).await?))
}

/// Changes the person's profile at the service: name, about, picture.
#[utoipa::path(patch, path = "/api/v1/linked/{id}/profile", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = crate::linked::social::ProfileChange, responses((status = 200, body = Object)))]
async fn linked_profile_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::linked::social::ProfileChange>) -> Result<Json<Value>> {
    Ok(Json(app.linked.set_profile(&id, body).await?))
}

/// The person's privacy at the service.
#[utoipa::path(get, path = "/api/v1/linked/{id}/privacy", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Object)))]
async fn linked_privacy(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(app.linked.privacy(&id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedChoice {
    /// The service's own choice: `all`, `contacts`, `none`, and the like.
    pub value: String,
}

/// Changes one of the person's privacy settings at the service.
#[utoipa::path(put, path = "/api/v1/linked/{id}/privacy/{key}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("key" = String, Path, description = "The setting")), request_body = LinkedChoice, responses((status = 200, body = Object)))]
async fn linked_privacy_change(State(app): State<App>, Path((id, key)): Path<(String, String)>, Json(body): Json<LinkedChoice>) -> Result<Json<Value>> {
    Ok(Json(app.linked.set_privacy(&id, &key, &body.value).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedSchedule {
    /// When to send it (milliseconds since 1970).
    pub at: i64,
    #[serde(flatten)]
    pub message: crate::linked::more::Outgoing,
}

/// Schedules a message: Telegram sends it itself; WhatsApp's is sent by Demido at its time, while it runs. With a `key`,
/// asked for again it is still scheduled once, and the answer is the one that is there.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/schedule", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id")), request_body = LinkedSchedule, responses((status = 200, body = crate::linked::social::Scheduled)))]
async fn linked_schedule(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedSchedule>) -> Result<Json<crate::linked::social::Scheduled>> {
    Ok(Json(app.linked.schedule(&id, &chat, body.at, body.message).await?))
}

/// A chat's scheduled messages, the soonest first.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/scheduled", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id")), responses((status = 200, body = Vec<crate::linked::social::Scheduled>)))]
async fn linked_scheduled(State(app): State<App>, Path((id, chat)): Path<(String, String)>) -> Result<Json<Vec<crate::linked::social::Scheduled>>> {
    Ok(Json(app.linked.scheduled(&id, &chat).await?))
}

/// An account's scheduled messages, in every chat, the soonest first: WhatsApp's, which Demido keeps itself. Telegram
/// tells only one chat's at a time (422, and `scheduled` of the chat says them).
#[utoipa::path(get, path = "/api/v1/linked/{id}/scheduled", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Vec<crate::linked::social::Scheduled>), (status = 422, body = Problem)))]
async fn linked_all_scheduled(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::linked::social::Scheduled>>> {
    Ok(Json(app.linked.all_scheduled(&id)?))
}

/// Takes a scheduled message back.
#[utoipa::path(delete, path = "/api/v1/linked/{id}/chats/{chat}/scheduled/{sid}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("sid" = String, Path, description = "The scheduled message's id")), responses((status = 200, body = bool)))]
async fn linked_unschedule(State(app): State<App>, Path((id, chat, sid)): Path<(String, String, String)>) -> Result<Json<bool>> {
    app.linked.unschedule(&id, &chat, &sid, false).await?;
    Ok(Json(true))
}

/// Sends a scheduled message now.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/scheduled/{sid}/send", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("sid" = String, Path, description = "The scheduled message's id")), responses((status = 200, body = bool)))]
async fn linked_scheduled_now(State(app): State<App>, Path((id, chat, sid)): Path<(String, String, String)>) -> Result<Json<bool>> {
    app.linked.unschedule(&id, &chat, &sid, true).await?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedStarred {
    /// In this chat only.
    pub chat: Option<String>,
}

/// The person's starred messages, in every chat or in one, the newest first.
#[utoipa::path(get, path = "/api/v1/linked/{id}/starred", tag = "linked", params(("id" = String, Path, description = "The account's id"), LinkedStarred), responses((status = 200, body = Vec<crate::linked::Line>)))]
async fn linked_starred(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkedStarred>) -> Result<Json<Vec<crate::linked::Line>>> {
    Ok(Json(app.linked.starred(&id, q.chat.as_deref())?))
}

/// Someone's or a group's picture, kept for a day. 404 when they have none, or show it to nobody.
#[utoipa::path(get, path = "/api/v1/linked/{id}/pictures/{who}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "A chat's or a person's id")), responses((status = 200, description = "The picture"), (status = 404, body = Problem)))]
async fn linked_picture(State(app): State<App>, Path((id, who)): Path<(String, String)>, headers: HeaderMap) -> Result<Response> {
    match app.linked.picture(&id, &who).await? {
        Some(path) => kept_file(&path, "image/jpeg", "picture.jpg", false, &headers).await,
        None => Err(Error::NotFound("No picture.".into())),
    }
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedReact {
    /// The emoji; empty takes the person's reaction away.
    pub emoji: String,
}

/// Reacts to a message as the person.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/react", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedReact, responses((status = 200, body = crate::linked::Line), (status = 502, body = Problem)))]
async fn linked_react(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedReact>) -> Result<Json<crate::linked::Line>> {
    Ok(Json(app.linked.react(&id, &chat, &msg, &body.emoji).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedEdit {
    pub text: String,
    /// The formatting of the new words, and whom they name, as when a message is sent.
    #[serde(default)]
    pub entities: Vec<crate::linked::more::Mark>,
    #[serde(default)]
    pub mentions: Vec<String>,
}

/// Changes the words of one of the person's own messages, for everyone.
#[utoipa::path(patch, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedEdit, responses((status = 200, body = crate::linked::Line), (status = 422, body = Problem)))]
async fn linked_edit(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedEdit>) -> Result<Json<crate::linked::Line>> {
    Ok(Json(app.linked.edit(&id, &chat, &msg, &body.text, &body.entities, &body.mentions).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedDeleteQuery {
    /// Deleted for the person only: it stays for the others.
    pub for_me: Option<bool>,
}

/// Deletes one of the person's own messages for everyone, or any message for the person only (`for_me`).
#[utoipa::path(delete, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id"), LinkedDeleteQuery), responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_delete(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Query(q): Query<LinkedDeleteQuery>) -> Result<Json<bool>> {
    if q.for_me == Some(true) {
        app.linked.delete_for_me(&id, &chat, &msg).await?;
    } else {
        app.linked.delete(&id, &chat, &msg).await?;
    }
    Ok(Json(true))
}

/// The person opened a chat: none unread, and where the account sends read receipts, the people who wrote are told.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/read", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), LinkedTopicQuery), responses((status = 200, body = bool)))]
async fn linked_read(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<LinkedTopicQuery>) -> Result<Json<bool>> {
    match q.topic.as_deref() {
        // A forum's topic, read on its own as Telegram's apps read one (DECISIONS G39).
        Some(topic) => app.linked.read_topic(&id, &chat, topic).await?,
        None => app.linked.read(&id, &chat).await?,
    }
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedTopicQuery {
    /// A Telegram forum's topic, by its id.
    pub topic: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedTyping {
    /// `typing`, `recording` or `paused`.
    pub state: String,
}

/// The person is typing or recording a voice message in a chat, or stopped.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/typing", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id")), request_body = LinkedTyping, responses((status = 200, body = bool)))]
async fn linked_typing(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedTyping>) -> Result<Json<bool>> {
    app.linked.typing(&id, &chat, &body.state).await?;
    Ok(Json(true))
}

/// Pins, archives or mutes a chat (for a time), marks it unread, puts it among the favourites, or sets how long its
/// messages stay: at the service, and on all the person's devices.
#[utoipa::path(patch, path = "/api/v1/linked/{id}/chats/{chat}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id")), request_body = crate::linked::more::ChatChange, responses((status = 200, body = bool)))]
async fn linked_chat_change(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<crate::linked::more::ChatChange>) -> Result<Json<bool>> {
    app.linked.set_chat(&id, &chat, body).await?;
    Ok(Json(true))
}

/// A Discord account's friends, by name, with who asks to be one, whom the person asked, and whom they blocked (DECISIONS
/// G71).
#[utoipa::path(get, path = "/api/v1/linked/{id}/friends", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Vec<crate::linked::friends::Friend>), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_friends(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::linked::friends::Friend>>> {
    Ok(Json(app.linked.friends(&id).await?))
}

/// On: says yes to somebody who asks to be a friend on Discord. Off: no to them, or what the person asked is taken back, or
/// the friendship ends.
#[utoipa::path(put, path = "/api/v1/linked/{id}/friends/{who}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "The person's id")), request_body = LinkedFlag, responses((status = 200, body = bool), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_befriend(State(app): State<App>, Path((id, who)): Path<(String, String)>, Json(body): Json<LinkedFlag>) -> Result<Json<bool>> {
    app.linked.befriend(&id, &who, body.on).await?;
    Ok(Json(true))
}

/// A Discord account's servers, in the person's own order: each with its picture's name, its folder, its groups of channels,
/// its roles and its own emoji (DECISIONS G64). Empty for the other services.
#[utoipa::path(get, path = "/api/v1/linked/{id}/servers", tag = "linked", params(("id" = String, Path, description = "The account's id")), responses((status = 200, body = Vec<crate::linked::Place>)))]
async fn linked_servers(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::linked::Place>>> {
    Ok(Json(app.linked.places(&id)?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedServerMute {
    /// Until when (milliseconds since 1970); -1: until the person says otherwise; 0: not at all.
    pub muted_until: i64,
    /// One group of its channels alone, by its id.
    #[serde(default)]
    pub group: Option<String>,
}

/// Mutes a whole Discord server, or a group of its channels, or no longer, on all the person's devices.
#[utoipa::path(patch, path = "/api/v1/linked/{id}/servers/{server}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("server" = String, Path, description = "The server's id")), request_body = LinkedServerMute, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_server_change(State(app): State<App>, Path((id, server)): Path<(String, String)>, Json(body): Json<LinkedServerMute>) -> Result<Json<bool>> {
    app.linked.mute_server(&id, &server, body.group.as_deref(), body.muted_until).await?;
    Ok(Json(true))
}

/// Marks every channel of a Discord server read, on all the person's devices.
#[utoipa::path(post, path = "/api/v1/linked/{id}/servers/{server}/read", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("server" = String, Path, description = "The server's id")), responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_server_read(State(app): State<App>, Path((id, server)): Path<(String, String)>) -> Result<Json<bool>> {
    app.linked.read_server(&id, &server).await?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedPosts {
    /// In their names.
    pub q: Option<String>,
    /// With one of these tags, by their ids with commas between.
    pub tags: Option<String>,
    /// How many to pass over: those of the pages before.
    #[serde(default)]
    pub offset: u64,
}

/// A Discord forum's posts, or a channel's threads, those last written in first, 25 at a time: `{ posts: [{ id, name, by,
/// by_name, began, last, count, tags, first, over, closed, pinned, joined }], more, total }`. Each is a chat of its own.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/posts", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The forum's or the channel's id"), LinkedPosts), responses((status = 200, body = Object), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_posts(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<LinkedPosts>) -> Result<Json<Value>> {
    let tags: Vec<String> = q.tags.iter().flat_map(|t| t.split(',')).filter(|t| !t.is_empty()).map(str::to_string).collect();
    Ok(Json(app.linked.posts(&id, &chat, q.q.as_deref().unwrap_or_default(), &tags, q.offset).await?))
}

/// A new post in a Discord forum, as the person: the chat it is.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/posts", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The forum's id")), request_body = crate::linked::look::NewPost, responses((status = 200, body = crate::linked::Chat), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_post_new(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<crate::linked::look::NewPost>) -> Result<Json<crate::linked::Chat>> {
    Ok(Json(app.linked.new_post(&id, &chat, body).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedNewThread {
    pub name: String,
    /// The message it begins on, by its id; none: on none.
    #[serde(default)]
    pub on: Option<String>,
}

/// A new thread in a Discord channel, as the person: the chat it is.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/threads", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The channel's id")), request_body = LinkedNewThread, responses((status = 200, body = crate::linked::Chat), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_thread_new(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedNewThread>) -> Result<Json<crate::linked::Chat>> {
    Ok(Json(app.linked.new_thread(&id, &chat, &body.name, body.on.as_deref()).await?))
}

/// The person follows a Discord thread or post, or no longer.
#[utoipa::path(put, path = "/api/v1/linked/{id}/chats/{chat}/joined", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The thread's id")), request_body = LinkedFlag, responses((status = 200, body = bool)))]
async fn linked_thread_join(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedFlag>) -> Result<Json<bool>> {
    app.linked.join_thread(&id, &chat, body.on).await?;
    Ok(Json(true))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedMoving {
    /// The one that moves.
    #[serde(default)]
    pub moving: bool,
}

/// The picture of one of Discord's own emoji, by its number, kept once it was fetched.
#[utoipa::path(get, path = "/api/v1/linked/{id}/emoji/{emoji}/file", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("emoji" = String, Path, description = "The emoji's number"), LinkedMoving), responses((status = 200, description = "The picture"), (status = 404, body = Problem)))]
async fn linked_own_emoji(State(app): State<App>, Path((id, emoji)): Path<(String, String)>, Query(q): Query<LinkedMoving>, headers: HeaderMap) -> Result<Response> {
    let path = app.linked.emoji_file(&id, &emoji, q.moving).await?;
    kept_file(&path, "image/webp", "emoji.webp", false, &headers).await
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedNaming {
    /// A part of their name.
    pub q: Option<String>,
    /// Those of a Telegram forum's topic first.
    pub topic: Option<String>,
}

/// Whom a message in a chat may name: `[{ id, name, username, kind }]`, `kind` being `person`, `role` or `everyone`.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/people", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), LinkedNaming), responses((status = 200, body = Object), (status = 502, body = Problem)))]
async fn linked_people(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<LinkedNaming>) -> Result<Json<Value>> {
    Ok(Json(app.linked.people_to_name(&id, &chat, q.q.as_deref().unwrap_or_default(), q.topic.as_deref()).await?))
}

/// Everything a chat ever held, by what it carries or says, the newest first: asked of Telegram and Discord themselves; those
/// on this computer for WhatsApp.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/find", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), crate::linked::look::Look), responses((status = 200, body = crate::linked::look::Found), (status = 502, body = Problem)))]
async fn linked_find(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Query(q): Query<crate::linked::look::Look>) -> Result<Json<crate::linked::look::Found>> {
    Ok(Json(app.linked.find(&id, &chat, q).await?))
}

/// Who read one of the person's own messages, and who has it: `{ read, delivered, waiting }`, each `[{ id, name, at }]`.
#[utoipa::path(get, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/readers", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), responses((status = 200, body = Object), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn linked_readers(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>) -> Result<Json<Value>> {
    Ok(Json(app.linked.read_by(&id, &chat, &msg).await?))
}

/// Marks a Discord chat unread again from one of its messages on.
#[utoipa::path(post, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/unread", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), responses((status = 200, body = bool)))]
async fn linked_unread_from(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>) -> Result<Json<bool>> {
    app.linked.unread_from(&id, &chat, &msg).await?;
    Ok(Json(true))
}

/// Keeps a message in a WhatsApp chat whose messages disappear, for everyone, or lets it go with the others again.
#[utoipa::path(put, path = "/api/v1/linked/{id}/chats/{chat}/messages/{msg}/stays", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The chat's id"), ("msg" = String, Path, description = "The message's id")), request_body = LinkedFlag, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_stays(State(app): State<App>, Path((id, chat, msg)): Path<(String, String, String)>, Json(body): Json<LinkedFlag>) -> Result<Json<bool>> {
    app.linked.stay(&id, &chat, &msg, body.on).await?;
    Ok(Json(true))
}

/// Who asked to join a WhatsApp group whose admins let people in: `[{ id, name, at }]`.
#[utoipa::path(get, path = "/api/v1/linked/{id}/groups/{chat}/requests", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The group's id")), responses((status = 200, body = Object), (status = 422, body = Problem)))]
async fn linked_group_asked(State(app): State<App>, Path((id, chat)): Path<(String, String)>) -> Result<Json<Value>> {
    Ok(Json(app.linked.asked_to_join(&id, &chat).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedLetIn {
    /// Whom, by their ids.
    pub who: Vec<String>,
    /// Let in, or turned away.
    pub yes: bool,
}

/// Lets people into a WhatsApp group who asked to join it, or turns them away.
#[utoipa::path(post, path = "/api/v1/linked/{id}/groups/{chat}/requests", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("chat" = String, Path, description = "The group's id")), request_body = LinkedLetIn, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn linked_group_let_in(State(app): State<App>, Path((id, chat)): Path<(String, String)>, Json(body): Json<LinkedLetIn>) -> Result<Json<bool>> {
    app.linked.let_in(&id, &chat, &body.who, body.yes).await?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedInvite {
    /// The group's invite link.
    pub link: String,
    /// Join it; else only what it leads to is said.
    #[serde(default)]
    pub join: bool,
}

/// What the invite link of a WhatsApp or Telegram group, or the name of an open Telegram group or channel, leads to
/// (`{ id, name, about, members, asks, inside }`), or with `join` joining it
/// (`{ chat, waits }`, `waits` where its admins let people in).
#[utoipa::path(post, path = "/api/v1/linked/{id}/invite", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = LinkedInvite, responses((status = 200, body = Object), (status = 422, body = Problem)))]
async fn linked_invite(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LinkedInvite>) -> Result<Json<Value>> {
    Ok(Json(if body.join { app.linked.join_group(&id, &body.link).await? } else { app.linked.invited(&id, &body.link).await? }))
}

/// Who someone is (about text, number), or a group's description and members.
#[utoipa::path(get, path = "/api/v1/linked/{id}/people/{who}", tag = "linked", params(("id" = String, Path, description = "The account's id"), ("who" = String, Path, description = "A person's or a group's id")), responses((status = 200, body = Object)))]
async fn linked_person(State(app): State<App>, Path((id, who)): Path<(String, String)>) -> Result<Json<Value>> {
    Ok(Json(app.linked.info(&id, &who).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LinkedSearch {
    pub q: String,
    /// In this chat only.
    pub chat: Option<String>,
}

/// The kept messages of an account that hold some words, the newest first.
#[utoipa::path(get, path = "/api/v1/linked/{id}/search", tag = "linked", params(("id" = String, Path, description = "The account's id"), LinkedSearch), responses((status = 200, body = Vec<crate::linked::Line>)))]
async fn linked_search(State(app): State<App>, Path(id): Path<String>, Query(q): Query<LinkedSearch>) -> Result<Json<Vec<crate::linked::Line>>> {
    Ok(Json(app.linked.search_in(&id, &q.q, q.chat.as_deref())?))
}

#[derive(Deserialize, ToSchema)]
pub struct LinkedChange {
    /// Whether opening a chat sends read receipts.
    pub send_read: Option<bool>,
}

/// Changes how an account behaves in Demido.
#[utoipa::path(patch, path = "/api/v1/linked/{id}", tag = "linked", params(("id" = String, Path, description = "The account's id")), request_body = LinkedChange, responses((status = 200, body = crate::linked::Account)))]
async fn linked_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LinkedChange>) -> Result<Json<crate::linked::Account>> {
    match body.send_read {
        Some(on) => Ok(Json(app.linked.set_send_read(&id, on)?)),
        None => Ok(Json(app.linked.get(&id)?)),
    }
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SymbolsNamed {
    /// Symbols by their names, with `|` between them; those Demido begins with when left out.
    #[serde(default)]
    pub ids: Option<String>,
}

/// What symbols are, by their names: where each is traded, and its timeframes. One that is not known is left out.
#[utoipa::path(get, path = "/api/v1/markets/symbols", tag = "markets", params(SymbolsNamed), responses((status = 200, body = Vec<crate::markets::Symbol>)))]
async fn markets_symbols(State(app): State<App>, Query(q): Query<SymbolsNamed>) -> Json<Vec<crate::markets::Symbol>> {
    match q.ids {
        Some(ids) => Json(app.markets.symbols_named(&ids.split('|').filter(|s| !s.is_empty()).take(300).collect::<Vec<_>>()).await),
        None => Json(crate::markets::symbols()),
    }
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SymbolSearch {
    /// A name, a pair or a ticker: "apple", "AAPL", "bitcoin euros", "btceur". The best known when left out.
    #[serde(default)]
    pub q: String,
    /// `crypto`, `currency`, `metal`, `token` or `stock`.
    pub kind: Option<String>,
    /// `Kraken`, `Coinbase`, `European Central Bank`, `Central banks` or `US exchanges`.
    pub exchange: Option<String>,
    /// How many at most; 60 when left out.
    pub limit: Option<usize>,
}

/// Symbols by name, letters, kind and exchange (M34): the exchanges' and the central banks' lists, kept a week, and
/// stocks and ETFs from Tiingo when the person gave a token (M22).
#[utoipa::path(get, path = "/api/v1/markets/search", tag = "markets", params(SymbolSearch), responses((status = 200, body = crate::markets::catalogue::Found)))]
async fn markets_search(State(app): State<App>, Query(q): Query<SymbolSearch>) -> Result<Json<crate::markets::catalogue::Found>> {
    let some = |s: Option<String>| s.filter(|s| !s.is_empty());
    Ok(Json(app.markets.search(&crate::markets::catalogue::Wanted { words: q.q, kind: some(q.kind), exchange: some(q.exchange), limit: q.limit }).await?))
}

/// How the exchanges' streams stand, and what they are followed for (M36).
#[utoipa::path(get, path = "/api/v1/markets/live", tag = "markets", responses((status = 200, body = crate::markets::live::LiveNow)))]
async fn markets_live(State(app): State<App>) -> Json<crate::markets::live::LiveNow> {
    Json(app.markets.live.now())
}

/// A window says which charts and prices it shows, and says so again every half minute while it does: they come as
/// `markets.live` events as they change (M36). With none, it is forgotten.
#[utoipa::path(put, path = "/api/v1/markets/live", tag = "markets", request_body = crate::markets::live::Look, responses((status = 200, body = crate::markets::live::LiveNow), (status = 422, body = Problem)))]
async fn markets_look(State(app): State<App>, Json(body): Json<crate::markets::live::Look>) -> Result<Json<crate::markets::live::LiveNow>> {
    Ok(Json(app.markets.look(&body).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct OlderQuery {
    pub symbol: String,
    pub interval: u32,
    /// The time of the chart's first candle, in ms since 1970.
    pub before: i64,
}

/// The candles before a chart's first one, a page of 600 at most (M35): kept on this computer, and asked for once.
#[utoipa::path(get, path = "/api/v1/markets/candles/older", tag = "markets", params(OlderQuery), responses((status = 200, body = crate::markets::history::Older), (status = 404, body = Problem), (status = 502, body = Problem)))]
async fn markets_candles_older(State(app): State<App>, Query(q): Query<OlderQuery>) -> Result<Json<crate::markets::history::Older>> {
    Ok(Json(app.markets.older(&q.symbol, q.interval, q.before).await?))
}

/// How stocks stand (M21): the person's Tiingo token, never its value, and this hour's requests.
#[utoipa::path(get, path = "/api/v1/markets/stocks", tag = "markets", responses((status = 200, body = crate::markets::Stocks)))]
async fn markets_stocks(State(app): State<App>) -> Json<crate::markets::Stocks> {
    Json(app.markets.stocks())
}

/// Keeps the person's Tiingo token, for stocks. It is kept in the vault and never given back.
#[utoipa::path(put, path = "/api/v1/markets/stocks/key", tag = "markets", request_body = NewKey, responses((status = 200, body = crate::markets::Stocks), (status = 422, body = Problem)))]
async fn markets_stocks_key(State(app): State<App>, Json(body): Json<NewKey>) -> Result<Json<crate::markets::Stocks>> {
    let vault = app.providers.vault().clone();
    let facts = tokio::task::spawn_blocking(move || vault.put(crate::markets::TIINGO_KEY, body.value.trim())).await.map_err(|e| Error::Other(e.to_string()))??;
    app.events.append("markets.stocks.key", None, json!({ "kept_in": facts.kept_in, "ends_with": facts.ends_with }))?;
    Ok(Json(app.markets.stocks()))
}

#[utoipa::path(delete, path = "/api/v1/markets/stocks/key", tag = "markets", responses((status = 200, body = crate::markets::Stocks)))]
async fn markets_stocks_key_remove(State(app): State<App>) -> Result<Json<crate::markets::Stocks>> {
    let vault = app.providers.vault().clone();
    let _ = tokio::task::spawn_blocking(move || vault.remove(crate::markets::TIINGO_KEY)).await.map_err(|e| Error::Other(e.to_string()))?;
    app.events.append("markets.stocks.key", None, json!({ "removed": true }))?;
    Ok(Json(app.markets.stocks()))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct CandlesQuery {
    pub symbol: String,
    /// In minutes: 1, 5, 15, 30, 60, 240, 1440 or 10080 (a stock: 5 to 240, 1440 or 10080).
    pub interval: u32,
    /// `true` asks the feed again now.
    pub fresh: Option<bool>,
    /// `true` gives the history kept on this computer (M24), with the feed's newest candles after it.
    pub history: Option<bool>,
}

/// The candles of a symbol, oldest first, from its public feed; kept a quarter of their interval, and 15 s at least.
/// With `history`, the kept history up to now.
#[utoipa::path(get, path = "/api/v1/markets/candles", tag = "markets", params(CandlesQuery), responses((status = 200, body = crate::markets::Candles), (status = 404, body = Problem), (status = 502, body = Problem)))]
async fn markets_candles(State(app): State<App>, Query(q): Query<CandlesQuery>) -> Result<Json<crate::markets::Candles>> {
    if q.history.unwrap_or(false) {
        return Ok(Json(app.markets.history_to_now(&q.symbol, q.interval).await?));
    }
    Ok(Json(app.markets.candles(&q.symbol, q.interval, q.fresh.unwrap_or(false)).await?))
}

#[derive(Serialize, ToSchema)]
pub struct BuiltIn {
    pub id: String,
    pub name: String,
    /// `trend`, `momentum`, `spread` or `volume`.
    pub kind: String,
    /// What it tells, in a sentence.
    pub about: String,
    pub source: String,
}

/// The built-in indicators, each a script of the engine's.
#[utoipa::path(get, path = "/api/v1/markets/built-in", tag = "markets", responses((status = 200, body = Vec<BuiltIn>)))]
async fn markets_built_in() -> Json<Vec<BuiltIn>> {
    Json(crate::markets::indicators::BUILT_IN.iter().map(|b| BuiltIn { id: b.id.into(), name: b.name.into(), kind: b.kind.into(), about: b.about.into(), source: b.source.into() }).collect())
}

#[derive(Deserialize, ToSchema)]
pub struct PineRun {
    pub source: String,
    pub symbol: String,
    pub interval: u32,
    /// Over the symbol's history kept on this computer (M24) rather than the chart's candles.
    #[serde(default)]
    pub history: bool,
    /// From this time on, for a chart that was scrolled back past its own candles (M35).
    #[serde(default)]
    pub since: Option<i64>,
    /// What the script's inputs are set to, by their names; its own values for the rest.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub inputs: crate::markets::pine::Given,
}

#[derive(Serialize, ToSchema)]
pub struct PineRan {
    pub ran: Option<crate::markets::pine::Ran>,
    pub error: Option<crate::markets::pine::PineError>,
    /// The candles' times, so that each value can be put under its candle.
    pub times: Vec<i64>,
}

/// Runs a Pine-compatible script on a symbol's candles, in Demido's own engine (M17). It is not TradingView's.
#[utoipa::path(post, path = "/api/v1/markets/pine/run", tag = "markets", request_body = PineRun, responses((status = 200, body = PineRan), (status = 502, body = Problem)))]
async fn markets_pine_run(State(app): State<App>, Json(body): Json<PineRun>) -> Result<Json<PineRan>> {
    let over = match (body.history, body.since) {
        (true, _) => crate::markets::Over::History,
        (_, Some(t)) => crate::markets::Over::Since(t),
        _ => crate::markets::Over::Chart,
    };
    let (candles, ran) = app.markets.run(&body.source, &body.symbol, body.interval, over, body.inputs).await?;
    let times = candles.candles.iter().map(|c| c.t).collect();
    Ok(Json(match ran {
        Ok(ran) => PineRan { ran: Some(ran), error: None, times },
        Err(e) => PineRan { ran: None, error: Some(e), times },
    }))
}

/// Has a session's model write a script for what the person asked, run it, and mend it from the error, three
/// tries at most (M3). Every try is in the session.
#[utoipa::path(post, path = "/api/v1/markets/pine/write", tag = "markets", request_body = crate::markets::Write, responses((status = 200, body = crate::markets::Written), (status = 422, body = Problem)))]
async fn markets_pine_write(State(app): State<App>, Json(body): Json<crate::markets::Write>) -> Result<Json<crate::markets::Written>> {
    Ok(Json(app.markets.write(&app.chat, &body).await?))
}

/// The person's scripts, kept on this computer, the newest first.
#[utoipa::path(get, path = "/api/v1/markets/scripts", tag = "markets", responses((status = 200, body = Vec<crate::markets::Script>)))]
async fn markets_scripts(State(app): State<App>) -> Result<Json<Vec<crate::markets::Script>>> {
    Ok(Json(crate::markets::scripts(&app.markets.db)?))
}

#[derive(Deserialize, ToSchema)]
pub struct KeptScript {
    pub id: Option<String>,
    pub name: String,
    pub source: String,
}

/// Keeps a script: a new one, or in place of the one with its id.
#[utoipa::path(put, path = "/api/v1/markets/scripts", tag = "markets", request_body = KeptScript, responses((status = 200, body = crate::markets::Script), (status = 422, body = Problem)))]
async fn markets_script_keep(State(app): State<App>, Json(body): Json<KeptScript>) -> Result<Json<crate::markets::Script>> {
    Ok(Json(crate::markets::keep(&app.markets.db, body.id.as_deref(), &body.name, &body.source)?))
}

/// Deletes a kept script.
#[utoipa::path(delete, path = "/api/v1/markets/scripts/{id}", tag = "markets", params(("id" = String, Path, description = "The script's id")), responses((status = 200, body = bool)))]
async fn markets_script_forget(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    crate::markets::forget(&app.markets.db, &id)?;
    Ok(Json(true))
}

/// The histories kept on this computer (M24), the newest first.
#[utoipa::path(get, path = "/api/v1/markets/history", tag = "markets", responses((status = 200, body = Vec<crate::markets::history::History>)))]
async fn markets_histories(State(app): State<App>) -> Result<Json<Vec<crate::markets::history::History>>> {
    Ok(Json(app.markets.histories()?))
}

/// Downloads a symbol's history from a day on, asking only for what is not kept yet: crypto from Coinbase (120
/// requests at most, four a second), currencies from the ECB, stocks from Tiingo's daily prices.
#[utoipa::path(post, path = "/api/v1/markets/history", tag = "markets", request_body = crate::markets::history::Download, responses((status = 200, body = crate::markets::history::History), (status = 404, body = Problem), (status = 502, body = Problem)))]
async fn markets_history_download(State(app): State<App>, Json(body): Json<crate::markets::history::Download>) -> Result<Json<crate::markets::history::History>> {
    let h = app.markets.download(&body).await?;
    app.events.append("markets.history", None, json!({ "symbol": h.symbol, "interval": h.interval, "count": h.count, "asked": h.asked }))?;
    Ok(Json(h))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct HistoryQuery {
    pub symbol: String,
    pub interval: u32,
}

/// A kept history as a CSV file: `time,open,high,low,close,volume`, the time in ISO 8601, UTC.
#[utoipa::path(get, path = "/api/v1/markets/history/csv", tag = "markets", params(HistoryQuery), responses((status = 200, content_type = "text/csv", body = String), (status = 404, body = Problem)))]
async fn markets_history_csv(State(app): State<App>, Query(q): Query<HistoryQuery>) -> Result<Response> {
    let kept = app.markets.kept_history(&q.symbol, q.interval)?;
    let label = match q.interval {
        1440 => "1D".to_string(),
        10080 => "1W".to_string(),
        m if m >= 60 => format!("{}h", m / 60),
        m => format!("{m}m"),
    };
    let day = |t: Option<&crate::markets::Candle>| t.and_then(|c| jiff::Timestamp::from_millisecond(c.t).ok()).map(|t| t.strftime("%Y-%m-%d").to_string()).unwrap_or_default();
    let name = format!("{}_{label}_{}_{}.csv", q.symbol.replace('/', "-"), day(kept.candles.first()), day(kept.candles.last()));
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).collect();
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{safe}\""))], crate::markets::history::csv(&kept.candles))
        .into_response())
}

/// Forgets a kept history.
#[utoipa::path(delete, path = "/api/v1/markets/history", tag = "markets", params(HistoryQuery), responses((status = 200, body = bool)))]
async fn markets_history_forget(State(app): State<App>, Query(q): Query<HistoryQuery>) -> Result<Json<bool>> {
    app.markets.forget_history(&q.symbol, q.interval)?;
    Ok(Json(true))
}

/// The alerts (M29), the newest first.
#[utoipa::path(get, path = "/api/v1/markets/alerts", tag = "markets", responses((status = 200, body = Vec<crate::markets::alerts::Alert>)))]
async fn markets_alerts(State(app): State<App>) -> Result<Json<Vec<crate::markets::alerts::Alert>>> {
    Ok(Json(crate::markets::alerts::all(&app.markets.db)?))
}

/// Sets an alert on a price, a line, a change in percent, volume or an indicator (M29, M38), checked by the core whether
/// a window is open or not.
#[utoipa::path(post, path = "/api/v1/markets/alerts", tag = "markets", request_body = crate::markets::alerts::NewAlert, responses((status = 200, body = crate::markets::alerts::Alert), (status = 422, body = Problem)))]
async fn markets_alert_add(State(app): State<App>, Json(body): Json<crate::markets::alerts::NewAlert>) -> Result<Json<crate::markets::alerts::Alert>> {
    let a = app.markets.add_alert(&body).await?;
    app.events.append("markets.alerts", Some(&a.id), json!({ "added": true }))?;
    Ok(Json(a))
}

/// Changes an alert: its level, direction, message, end, or on and off.
#[utoipa::path(patch, path = "/api/v1/markets/alerts/{id}", tag = "markets", params(("id" = String, Path, description = "The alert's id")), request_body = crate::markets::alerts::AlertChange, responses((status = 200, body = crate::markets::alerts::Alert), (status = 404, body = Problem)))]
async fn markets_alert_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::markets::alerts::AlertChange>) -> Result<Json<crate::markets::alerts::Alert>> {
    let a = app.markets.change_alert(&id, &body)?;
    app.events.append("markets.alerts", Some(&a.id), json!({ "changed": true }))?;
    Ok(Json(a))
}

#[utoipa::path(delete, path = "/api/v1/markets/alerts/{id}", tag = "markets", params(("id" = String, Path, description = "The alert's id")), responses((status = 200, body = bool)))]
async fn markets_alert_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    crate::markets::alerts::remove(&app.markets.db, &id)?;
    app.events.append("markets.alerts", Some(&id), json!({ "removed": true }))?;
    Ok(Json(true))
}

/// The saved layouts of the chart (M30), the newest first.
#[utoipa::path(get, path = "/api/v1/markets/layouts", tag = "markets", responses((status = 200, body = Vec<crate::markets::Layout>)))]
async fn markets_layouts(State(app): State<App>) -> Result<Json<Vec<crate::markets::Layout>>> {
    Ok(Json(crate::markets::layouts(&app.markets.db)?))
}

#[derive(Deserialize, ToSchema)]
pub struct KeptLayout {
    pub id: Option<String>,
    pub name: String,
    pub layout: Value,
}

/// Saves a layout: a new one, or in place of the one with its id.
#[utoipa::path(put, path = "/api/v1/markets/layouts", tag = "markets", request_body = KeptLayout, responses((status = 200, body = crate::markets::Layout), (status = 422, body = Problem)))]
async fn markets_layout_keep(State(app): State<App>, Json(body): Json<KeptLayout>) -> Result<Json<crate::markets::Layout>> {
    Ok(Json(crate::markets::keep_layout(&app.markets.db, body.id.as_deref(), &body.name, &body.layout)?))
}

#[utoipa::path(delete, path = "/api/v1/markets/layouts/{id}", tag = "markets", params(("id" = String, Path, description = "The layout's id")), responses((status = 200, body = bool)))]
async fn markets_layout_forget(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    crate::markets::forget_layout(&app.markets.db, &id)?;
    Ok(Json(true))
}

/// The tools the person installed, with what each asks for and its publisher's key.
#[utoipa::path(get, path = "/api/v1/tools/installed", tag = "tools", responses((status = 200, body = Vec<crate::packages::Installed>)))]
async fn tools_installed(State(app): State<App>) -> Json<Vec<crate::packages::Installed>> {
    Json(app.packages.all())
}

#[derive(Deserialize, ToSchema)]
pub struct PackageGiven {
    /// The package (`.demido-tool`, a `.tar.gz`), in base64.
    pub package: String,
    /// Its minisign signature (`.minisig`), as text.
    pub signature: String,
    /// The person said yes to its publisher and to what it asks for.
    #[serde(default)]
    pub agreed: bool,
}

fn package_bytes(given: &PackageGiven) -> Result<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(given.package.trim()).map_err(|_| Error::Invalid("The package is not in base64.".into()))
}

/// Looks at a package before it is installed: its signature, its publisher's key, what it asks for, what it replaces.
#[utoipa::path(post, path = "/api/v1/tools/check", tag = "tools", request_body = PackageGiven, responses((status = 200, body = crate::packages::Checked), (status = 422, body = Problem)))]
async fn tools_check(State(app): State<App>, Json(body): Json<PackageGiven>) -> Result<Json<crate::packages::Checked>> {
    Ok(Json(app.packages.check(&package_bytes(&body)?, &body.signature)?))
}

/// Installs a package, with `agreed` once the person said yes to it.
#[utoipa::path(post, path = "/api/v1/tools/install", tag = "tools", request_body = PackageGiven, responses((status = 200, body = crate::packages::Installed), (status = 422, body = Problem)))]
async fn tools_install(State(app): State<App>, Json(body): Json<PackageGiven>) -> Result<Json<crate::packages::Installed>> {
    let bytes = package_bytes(&body)?;
    must_be_audited(&app, &bytes)?;
    let packages = app.packages.clone();
    let installed = tokio::task::spawn_blocking(move || packages.install(&bytes, &body.signature, body.agreed)).await.map_err(|e| Error::Other(e.to_string()))??;
    Ok(Json(installed))
}

/// Removes an installed tool, with the person's edits of its guidance.
#[utoipa::path(delete, path = "/api/v1/tools/installed/{name}", tag = "tools", params(("name" = String, Path, description = "The tool's name")), responses((status = 200, body = crate::packages::Installed), (status = 404, body = Problem)))]
async fn tools_remove(State(app): State<App>, Path(name): Path<String>) -> Result<Json<crate::packages::Installed>> {
    Ok(Json(app.packages.remove(&name)?))
}

#[derive(Deserialize, ToSchema)]
pub struct GuidanceEdit {
    /// What a model reads when it picks the tool; `null` puts the package's back.
    pub guidance: Option<String>,
    /// The line a model sees in the list; `null` puts the package's back.
    pub does: Option<String>,
}

/// Keeps the person's own guidance and line for a tool, kept beside it so that an update keeps them (X2).
#[utoipa::path(put, path = "/api/v1/tools/installed/{name}/guidance", tag = "tools", params(("name" = String, Path, description = "The tool's name")), request_body = GuidanceEdit, responses((status = 200, body = crate::packages::Installed), (status = 404, body = Problem)))]
async fn tools_edit(State(app): State<App>, Path(name): Path<String>, Json(body): Json<GuidanceEdit>) -> Result<Json<crate::packages::Installed>> {
    Ok(Json(app.packages.edit(&name, body.guidance.as_deref(), body.does.as_deref())?))
}

/// What a tool's publisher announces as its newest version.
#[utoipa::path(get, path = "/api/v1/tools/installed/{name}/latest", tag = "tools", params(("name" = String, Path, description = "The tool's name")), responses((status = 200, body = crate::packages::Latest), (status = 502, body = Problem)))]
async fn tools_latest(State(app): State<App>, Path(name): Path<String>) -> Result<Json<crate::packages::Latest>> {
    Ok(Json(app.packages.latest(&name, app.chat.web()).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateAsked {
    /// The person's yes, when it asks for more: the mark of the package they looked at (`Checked`).
    #[serde(default)]
    pub yes: Option<String>,
}

/// Downloads and installs a tool's announced version: the same publisher's key, and the person's yes when it
/// asks for more.
#[utoipa::path(post, path = "/api/v1/tools/installed/{name}/update", tag = "tools", params(("name" = String, Path, description = "The tool's name")), request_body = UpdateAsked, responses((status = 200, body = crate::packages::Installed), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn tools_update(State(app): State<App>, Path(name): Path<String>, Json(body): Json<UpdateAsked>) -> Result<Json<crate::packages::Installed>> {
    if app.chat.tools_auditor().is_some() {
        let (archive, _, _) = app.packages.announced(&name, app.chat.web()).await?;
        must_be_audited(&app, &archive)?;
    }
    Ok(Json(app.packages.update(&name, app.chat.web(), body.yes.as_deref()).await?))
}

/// With a model chosen to look at every tool (C20), a package is installed only once it looked.
fn must_be_audited(app: &App, archive: &[u8]) -> Result<()> {
    match app.chat.tools_auditor() {
        Some(model) if !app.packages.was_audited(archive) => Err(Error::Invalid(format!("{model} looks at every tool before it is installed (Settings, Tools): look at this one first."))),
        _ => Ok(()),
    }
}

/// A package downloaded or given, checked, and looked at: by Demido's code, and by the model the person chose (or
/// `model`), which is noted so that it may be installed.
async fn look_at_package(app: &App, archive: &[u8], checked: crate::packages::Checked, model: Option<String>) -> Result<crate::packages::Looked> {
    let model = model.filter(|m| !m.trim().is_empty()).or_else(|| app.chat.tools_auditor());
    let (opened, before) = app.packages.looked_at(archive)?;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let audit = app.chat.audit_tool(model.as_deref(), &opened, before.as_ref().map(|(m, g)| (m, g.as_str())), &stop).await?;
    if audit.model.is_some() {
        app.packages.audited(archive);
    }
    Ok(crate::packages::Looked { checked, audit: Some(audit) })
}

#[derive(Deserialize, ToSchema)]
pub struct PackageLook {
    /// The package (`.demido-tool`) in base64, and its signature.
    pub package: String,
    pub signature: String,
    /// A model to look at it; left out, the one chosen in Settings, else Demido's own reading alone.
    #[serde(default)]
    pub model: Option<String>,
}

/// Looks at a package given as a file: checked, and audited (C20).
#[utoipa::path(post, path = "/api/v1/tools/look", tag = "tools", request_body = PackageLook, responses((status = 200, body = crate::packages::Looked), (status = 422, body = Problem)))]
async fn tools_look(State(app): State<App>, Json(body): Json<PackageLook>) -> Result<Json<crate::packages::Looked>> {
    let given = PackageGiven { package: body.package, signature: body.signature, agreed: false };
    let bytes = package_bytes(&given)?;
    let checked = app.packages.check(&bytes, &given.signature)?;
    Ok(Json(look_at_package(&app, &bytes, checked, body.model).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ModelAsked {
    #[serde(default)]
    pub model: Option<String>,
}

/// Looks at a tool's announced version before it is installed: downloaded, checked, and audited (C20).
#[utoipa::path(post, path = "/api/v1/tools/installed/{name}/look", tag = "tools", params(("name" = String, Path, description = "The tool's name")), request_body = ModelAsked, responses((status = 200, body = crate::packages::Looked), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn tools_update_look(State(app): State<App>, Path(name): Path<String>, Json(body): Json<ModelAsked>) -> Result<Json<crate::packages::Looked>> {
    let (archive, _, checked) = app.packages.announced(&name, app.chat.web()).await?;
    Ok(Json(look_at_package(&app, &archive, checked, body.model).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ListsAsked {
    /// Read every list again now, not only those older than a day.
    #[serde(default)]
    pub now: bool,
}

/// The lists of tools the person added (C19), each read again when older than a day.
#[utoipa::path(get, path = "/api/v1/tools/lists", tag = "tools", params(ListsAsked), responses((status = 200, body = Vec<crate::packages::list::List>)))]
async fn tools_lists(State(app): State<App>, Query(asked): Query<ListsAsked>) -> Result<Json<Vec<crate::packages::list::List>>> {
    Ok(Json(app.packages.lists.fresh(asked.now, app.chat.web()).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ListGiven {
    /// Where the list is; its signature is beside it, at the same address with `.minisig`.
    pub url: String,
    /// Its keeper's minisign public key.
    pub key: String,
}

/// Adds a list of tools: read, and checked against its keeper's key.
#[utoipa::path(post, path = "/api/v1/tools/lists", tag = "tools", request_body = ListGiven, responses((status = 200, body = crate::packages::list::List), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn tools_list_add(State(app): State<App>, Json(body): Json<ListGiven>) -> Result<Json<crate::packages::list::List>> {
    let list = app.packages.lists.add(&body.url, &body.key, app.chat.web()).await?;
    app.events.append("tool.list_added", None, serde_json::json!({ "url": list.url, "key": list.key_id, "tools": list.tools.len() }))?;
    Ok(Json(list))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ListNamed {
    pub url: String,
}

/// Removes a list of tools. The tools installed from it stay.
#[utoipa::path(delete, path = "/api/v1/tools/lists", tag = "tools", params(ListNamed), responses((status = 200, body = bool), (status = 404, body = Problem)))]
async fn tools_list_remove(State(app): State<App>, Query(named): Query<ListNamed>) -> Result<Json<bool>> {
    app.packages.lists.remove(&named.url)?;
    app.events.append("tool.list_removed", None, serde_json::json!({ "url": named.url }))?;
    Ok(Json(true))
}

#[derive(Deserialize, ToSchema)]
pub struct ListedAsked {
    /// The list's address.
    pub list: String,
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    /// For installing: the person said yes to its publisher and to what it asks for, and to which package they did (its
    /// mark, in `Checked`).
    #[serde(default)]
    pub yes: Option<String>,
}

/// Looks at a tool a list offers: downloaded, signed with the key the list names, checked, and audited (C19, C20).
#[utoipa::path(post, path = "/api/v1/tools/listed/look", tag = "tools", request_body = ListedAsked, responses((status = 200, body = crate::packages::Looked), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn tools_listed_look(State(app): State<App>, Json(body): Json<ListedAsked>) -> Result<Json<crate::packages::Looked>> {
    let (archive, _, checked) = app.packages.from_list(&body.list, &body.name, app.chat.web()).await?;
    Ok(Json(look_at_package(&app, &archive, checked, body.model).await?))
}

/// Installs a tool a list offers, with `yes` once the person said yes to it.
#[utoipa::path(post, path = "/api/v1/tools/listed/install", tag = "tools", request_body = ListedAsked, responses((status = 200, body = crate::packages::Installed), (status = 422, body = Problem), (status = 502, body = Problem)))]
async fn tools_listed_install(State(app): State<App>, Json(body): Json<ListedAsked>) -> Result<Json<crate::packages::Installed>> {
    let (archive, signature, checked) = app.packages.from_list(&body.list, &body.name, app.chat.web()).await?;
    checked.is_what_was_seen(body.yes.as_deref())?;
    must_be_audited(&app, &archive)?;
    let packages = app.packages.clone();
    let installed = tokio::task::spawn_blocking(move || packages.install(&archive, &signature, body.yes.is_some())).await.map_err(|e| Error::Other(e.to_string()))??;
    Ok(Json(installed))
}

/// The downloads, in the order they are done: those going, waiting, paused or failed, and those that ended since the
/// server started.
#[utoipa::path(get, path = "/api/v1/hub/downloads", tag = "models", responses((status = 200, body = Vec<crate::hub::Download>)))]
async fn hub_downloads(State(app): State<App>) -> Json<Vec<crate::hub::Download>> {
    Json(app.hub.downloads())
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct StopQuery {
    /// Also remove what was downloaded of it.
    discard: Option<bool>,
}

/// Pauses a download that goes or waits; takes one that is paused or has ended off the list, and what was downloaded of
/// it stays. With `discard`, it is taken off in any case and what was downloaded of it is deleted.
#[utoipa::path(delete, path = "/api/v1/hub/downloads/{id}", tag = "models", params(("id" = String, Path, description = "The download's id"), StopQuery), responses((status = 200, body = crate::hub::Download), (status = 404, body = Problem)))]
async fn hub_stop(State(app): State<App>, Path(id): Path<String>, Query(q): Query<StopQuery>) -> Result<Json<crate::hub::Download>> {
    Ok(Json(app.hub.stop(&id, q.discard.unwrap_or(false)).await?))
}

/// Text the API gives as it is, to be read by a person: a program's output, a diff.
fn plain(text: String) -> Response {
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
}

/// The whole of what a program printed, as a terminal would show it once the program had ended. A step of
/// `run_command` holds its id (`output`). The model was given a short view of it; this is all of it. Only
/// the newest 50 of a session are kept.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/outputs/{output}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("output" = String, Path, description = "The output's id, from the step")), responses((status = 200, description = "The output, as plain text", content_type = "text/plain"), (status = 404, body = Problem)))]
async fn session_output(State(app): State<App>, Path((id, output)): Path<(String, String)>) -> Result<Response> {
    Ok(plain(app.chat.output(&id, &output)?))
}

/// What a change changed, as a unified diff made at the moment of the change: for a file, its lines that
/// went and came; for a program, every file it changed, made or removed in the folder.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/changes/{change}/diff", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("change" = String, Path, description = "The change's id")), responses((status = 200, description = "The diff, as plain text", content_type = "text/plain"), (status = 404, body = Problem)))]
async fn session_diff(State(app): State<App>, Path((id, change)): Path<(String, String)>) -> Result<Response> {
    Ok(plain(app.chat.change_diff(&id, &change)?))
}

/// Makes a session shorter for the model: it writes a short account of the older part of the conversation,
/// and is given that account from then on in place of those messages. The messages stay in the session.
/// Answers when the account is written, which takes a few seconds. Also happens by itself when a session
/// nears what the model can hold (the settings under "Context and compaction").
#[utoipa::path(post, path = "/api/v1/sessions/{id}/compact", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Summary), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_compact(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Summary>> {
    Ok(Json(app.chat.compact(&id, "asked").await?))
}

/// Ends the thought the session's model is in, so that it goes on to its answer now.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/answer-now", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Stopped), (status = 404, body = Problem)))]
async fn session_answer_now(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Stopped>> {
    Ok(Json(Stopped { stopped: app.chat.answer_now(&id).await? }))
}

/// Deletes a session and everything said in it. An answer being written in it is stopped.
#[utoipa::path(delete, path = "/api/v1/sessions/{id}", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Session), (status = 404, body = Problem)))]
async fn session_delete(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Session>> {
    let (chat, deleted_in) = (app.chat.clone(), app.deleted_in.clone());
    let gone = crate::aside::aside(move || {
        let gone = chat.delete(&id)?;
        // The files deleted from its folder, kept to be put back, go with it, and the pictures given with its messages (L27).
        let _ = std::fs::remove_dir_all(deleted_in.join(&gone.id));
        chat.forget_pictures(&gone.id);
        Ok(gone)
    })
    .await?;
    // So does its page in the browser.
    app.browser.forget(&gone.id).await;
    // And the servers its model started (T35).
    if let Some(servers) = app.chat.servers() {
        servers.forget(&gone.id);
    }
    Ok(Json(gone))
}

/// The servers the session's model started (brief 4.26, DECISIONS T32 to T35), running or ended, each port with its
/// address on this computer.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/servers", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Vec<crate::servers::Shown>)))]
async fn session_servers(State(app): State<App>, Path(id): Path<String>) -> Json<Vec<crate::servers::Shown>> {
    Json(app.chat.servers().map(|s| s.of(&id)).unwrap_or_default())
}

/// What a server printed: the latest megabyte of it, as a terminal would show it.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/servers/{n}/output", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("n" = u32, Path, description = "The server's number in the session")), responses((status = 200, body = String, content_type = "text/plain"), (status = 404, body = Problem)))]
async fn session_server_output(State(app): State<App>, Path((id, n)): Path<(String, u32)>) -> Result<String> {
    let (_, output) = app.chat.servers().and_then(|s| s.output(&id, Some(n))).ok_or_else(|| Error::NotFound(format!("This session has no server {n}.")))?;
    Ok(crate::tools::output::as_a_terminal_shows(&output))
}

/// Stops a server. False when it had already ended.
#[utoipa::path(delete, path = "/api/v1/sessions/{id}/servers/{n}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("n" = u32, Path, description = "The server's number in the session")), responses((status = 200, body = bool)))]
async fn session_server_stop(State(app): State<App>, Path((id, n)): Path<(String, u32)>) -> Json<bool> {
    Json(app.chat.servers().is_some_and(|s| s.stop(&id, Some(n), "You stopped it.")))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SessionSaid)]
pub struct Said {
    /// What the person wrote.
    pub content: String,
    /// Plan first: the model is asked for the steps of the request, and Demido then has it do them one at a
    /// time, as tasks. Left out or false: no plan, unless the model asks for one or the setting says always.
    #[serde(default)]
    pub plan: bool,
    /// Said where the person can answer (the window): a plan then waits for their yes first, as the setting
    /// says. Left out or false (the command line, a program): it runs as it is made.
    #[serde(default)]
    pub watched: bool,
    /// Pictures that go with it, kept first (`POST /sessions/{id}/pictures`), by their ids (DECISIONS L27).
    #[serde(default)]
    pub pictures: Vec<String>,
}

/// Keeps a picture for the next message of a session (DECISIONS L27): the picture's bytes as the body, a PNG,
/// JPEG, WebP or GIF of at most 5 MB. It is sent with the message that names it.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/pictures", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses((status = 200, body = crate::sessions::Picture), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_picture_new(State(app): State<App>, Path(id): Path<String>, body: axum::body::Bytes) -> Result<Json<crate::sessions::Picture>> {
    Ok(Json(app.chat.keep_picture(&id, &body)?))
}

/// A picture given with a message of the session.
#[utoipa::path(get, path = "/api/v1/sessions/{id}/pictures/{picture}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("picture" = String, Path, description = "The picture's id")), responses((status = 200, content_type = "image/*"), (status = 404, body = Problem)))]
async fn session_picture(State(app): State<App>, Path((id, picture)): Path<(String, String)>) -> Result<Response> {
    let (bytes, mime) = app.chat.picture(&id, &picture)?;
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")], bytes).into_response())
}

/// Says something in a session. Answers at once with what was said and the answer that is now being
/// written. The answer's words follow on the event stream as `message.delta`, several times a second,
/// and it is stored whole at `message.done` (or `message.stopped`, or `message.failed` with the reason).
/// The session's model is loaded first if it is not. One answer at a time in a session.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/messages", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = Said, responses((status = 202, body = Turn), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_say(State(app): State<App>, at: FromWindow, Path(id): Path<String>, Json(body): Json<Said>) -> Result<Response> {
    Ok((StatusCode::ACCEPTED, Json(app.chat.say_from(&id, &body.content, body.plan, body.watched, &body.pictures, said_from(&app, &at))?)).into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct SaidAgain {
    /// The message edited; left out, it is said as it was.
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub plan: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct TaskAgain {
    /// What was wrong with what it gave, in the person's words. May be empty.
    #[serde(default)]
    pub said: String,
}

/// Does one task of the session's last answer again, by itself (DECISIONS L33): with what the person says was wrong, on
/// the model it was done on; the tasks before it are not done again, and the answer is then written anew. 202 with
/// the answer, being written again; 409 while the session is answering; 422 for a task of an earlier answer.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/tasks/{task}/again", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("task" = String, Path, description = "The task's id")), request_body = TaskAgain, responses((status = 202, body = crate::sessions::Message), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_task_again(State(app): State<App>, Path((id, task)): Path<(String, String)>, Json(body): Json<TaskAgain>) -> Result<Response> {
    let answer = app.chat.task_again(&id, &task, &body.said)?;
    Ok((StatusCode::ACCEPTED, Json(answer)).into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct Pinned {
    pub pinned: bool,
}

/// Pins a message, or lets it go (DECISIONS L32): a pinned message is given to the model word for word however short
/// the conversation is made.
#[utoipa::path(put, path = "/api/v1/sessions/{id}/messages/{message}/pin", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("message" = String, Path, description = "The message's id")), request_body = Pinned, responses((status = 200, body = crate::sessions::Message), (status = 404, body = Problem)))]
async fn session_pin(State(app): State<App>, Path((id, message)): Path<(String, String)>, Json(body): Json<Pinned>) -> Result<Json<crate::sessions::Message>> {
    let m = app.sessions.set_pinned(&id, &message, body.pinned)?;
    app.events.append("session.pinned", Some(&id), json!({ "message": message, "pinned": body.pinned }))?;
    Ok(Json(m))
}

/// Says one of the person's messages again, as it was or edited: it and every message after it go first, and
/// it is said anew. Changes made to files stay. 409 while the session is being answered.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/messages/{message}/again", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("message" = String, Path, description = "The message's id")), request_body = SaidAgain, responses((status = 202, body = Turn), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn session_say_again(State(app): State<App>, at: FromWindow, Path((id, message)): Path<(String, String)>, Json(body): Json<SaidAgain>) -> Result<Response> {
    Ok((StatusCode::ACCEPTED, Json(app.chat.again_from(&id, &message, body.content.as_deref(), body.plan, said_from(&app, &at))?)).into_response())
}

/// Keeps something the person sends while the model works (DECISIONS L25): it waits under the answer and is said
/// when the answer comes to its end, or at once when no answer is being written. Every window is told
/// (`message.queued`). After an answer that was stopped or failed, what waits is held for the person.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/queued", tag = "sessions", params(("id" = String, Path, description = "The session's id")), request_body = Said, responses((status = 200, body = crate::sessions::Queued), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn session_queue(State(app): State<App>, at: FromWindow, Path(id): Path<String>, Json(body): Json<Said>) -> Result<Json<crate::sessions::Queued>> {
    Ok(Json(app.chat.queue_from(&id, &body.content, body.plan, &body.pictures, said_from(&app, &at))?))
}

/// Sends one that waits at once: the answer being written is stopped where it is, what it wrote stays, and this is
/// said next.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/queued/{queued}/now", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("queued" = String, Path, description = "What waits, by its id")), responses((status = 200, body = bool), (status = 404, body = Problem)))]
async fn session_queued_now(State(app): State<App>, Path((id, queued)): Path<(String, String)>) -> Result<Json<bool>> {
    app.chat.send_now(&id, &queued)?;
    Ok(Json(true))
}

/// Takes one that waits back, unsent, and gives it back, so its words can be put in the box again.
#[utoipa::path(delete, path = "/api/v1/sessions/{id}/queued/{queued}", tag = "sessions", params(("id" = String, Path, description = "The session's id"), ("queued" = String, Path, description = "What waits, by its id")), responses((status = 200, body = crate::sessions::Queued), (status = 404, body = Problem)))]
async fn session_unqueue(State(app): State<App>, Path((id, queued)): Path<(String, String)>) -> Result<Json<crate::sessions::Queued>> {
    Ok(Json(app.chat.unqueue(&id, &queued)?))
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct DesktopLayout {
    /// The windows of a desktop, as the window gives them; `null` when none was kept.
    #[schema(value_type = Option<Object>)]
    pub layout: Option<serde_json::Value>,
}

/// The desktop kept for a computer (research note 44): its windows, what each shows and where it is.
#[utoipa::path(get, path = "/api/v1/desktop/{device}", tag = "settings", params(("device" = String, Path, description = "The browser or app window, as it names itself")), responses((status = 200, body = DesktopLayout), (status = 422, body = Problem)))]
async fn desktop_layout(State(app): State<App>, Path(device): Path<String>) -> Result<Json<DesktopLayout>> {
    Ok(Json(DesktopLayout { layout: app.layouts.get(&device)? }))
}

/// Keeps a computer's desktop, in place of the one before.
#[utoipa::path(put, path = "/api/v1/desktop/{device}", tag = "settings", params(("device" = String, Path, description = "The browser or app window, as it names itself")), request_body = DesktopLayout, responses((status = 200, body = DesktopLayout), (status = 422, body = Problem)))]
async fn desktop_layout_keep(State(app): State<App>, Path(device): Path<String>, Json(body): Json<DesktopLayout>) -> Result<Json<DesktopLayout>> {
    if let Some(layout) = &body.layout {
        app.layouts.set(&device, layout)?;
    }
    Ok(Json(body))
}

/// The themes the person added (DECISIONS I7); Demido's own come with the window.
#[utoipa::path(get, path = "/api/v1/themes", tag = "settings", responses((status = 200, body = Vec<crate::themes::ThemeSummary>)))]
async fn themes_list(State(app): State<App>) -> Result<Json<Vec<crate::themes::ThemeSummary>>> {
    Ok(Json(app.themes.list()?))
}

/// One theme the person added, whole, as the window uses it: its CSS only if they allowed it.
#[utoipa::path(get, path = "/api/v1/themes/{id}", tag = "settings", params(("id" = String, Path, description = "The theme's id")), responses((status = 200, body = Object), (status = 404, body = Problem)))]
async fn theme_get(State(app): State<App>, Path(id): Path<String>) -> Result<Json<serde_json::Value>> {
    Ok(Json(app.themes.get(&id)?))
}

#[derive(Deserialize, ToSchema)]
pub struct ThemeAdded {
    /// The theme, as its file holds it (`demido-theme/1`).
    #[schema(value_type = Object)]
    pub theme: serde_json::Value,
    /// The person allowed its CSS, told what it can do. Left out: its CSS is kept but not used.
    #[serde(default)]
    pub allow_css: bool,
}

/// Adds a theme from its file, checked; or replaces one the person added before under the same id.
#[utoipa::path(post, path = "/api/v1/themes", tag = "settings", request_body = ThemeAdded, responses((status = 200, body = crate::themes::ThemeSummary), (status = 422, body = Problem)))]
async fn theme_add(State(app): State<App>, Json(body): Json<ThemeAdded>) -> Result<Json<crate::themes::ThemeSummary>> {
    let added = app.themes.add(&body.theme, body.allow_css)?;
    app.events.append("theme.added", None, serde_json::json!({ "theme": added.id, "css_allowed": added.css_allowed }))?;
    Ok(Json(added))
}

#[derive(Deserialize, ToSchema)]
pub struct ThemeLooked {
    /// The theme, as its file holds it (`demido-theme/1`).
    #[schema(value_type = Object)]
    pub theme: serde_json::Value,
    /// The model to look at it: one on this computer, or one at a provider (`provider/model`). Left out: only Demido's
    /// own reading of it.
    #[serde(default)]
    pub model: Option<String>,
    /// The account at the model's provider. Left out: the provider's default.
    #[serde(default)]
    pub account: Option<String>,
}

/// A theme looked at before it is added (DECISIONS I7): Demido's own reading of what its CSS reaches and does, and,
/// with a model, what that model makes of the whole. The model is given the theme alone. Nothing is kept.
#[utoipa::path(post, path = "/api/v1/themes/audit", tag = "settings", request_body = ThemeLooked, responses((status = 200, body = crate::themes::audit::Audit), (status = 422, body = Problem)))]
async fn theme_audit(State(app): State<App>, Json(body): Json<ThemeLooked>) -> Result<Json<crate::themes::audit::Audit>> {
    let theme = crate::themes::check(&body.theme)?;
    let Some(model) = body.model.filter(|m| !m.trim().is_empty()) else {
        return Ok(Json(crate::themes::audit::Audit::by_code(&theme)));
    };
    // The person closing the warning drops this request, and the answer with it.
    let stop = std::sync::atomic::AtomicBool::new(false);
    let looked = app.chat.audit_theme(&model, body.account.as_deref(), None, &theme, &stop).await?;
    app.events.append("theme.audited", None, serde_json::json!({ "theme": theme["id"], "model": model, "verdict": looked.verdict }))?;
    Ok(Json(looked))
}

/// Removes a theme the person added.
#[utoipa::path(delete, path = "/api/v1/themes/{id}", tag = "settings", params(("id" = String, Path, description = "The theme's id")), responses((status = 200, body = bool), (status = 404, body = Problem)))]
async fn theme_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    app.themes.remove(&id)?;
    app.events.append("theme.removed", None, serde_json::json!({ "theme": id }))?;
    Ok(Json(true))
}

/// Stops the answer being written in a session. What was written so far is kept.
#[utoipa::path(post, path = "/api/v1/sessions/{id}/stop", tag = "sessions", params(("id" = String, Path, description = "The session's id")), responses((status = 200, body = Stopped)))]
async fn session_stop(State(app): State<App>, Path(id): Path<String>) -> Json<Stopped> {
    Json(Stopped { stopped: app.chat.stop(&id) })
}

// ───────── keys, providers and what they cost ─────────

/// The keys Demido keeps: their names (`<provider>.<account>`), where each is kept and its last four
/// characters. Never a value. A key is added with its account (`POST /providers/{id}/accounts`).
#[utoipa::path(get, path = "/api/v1/vault", tag = "providers", responses((status = 200, body = VaultView)))]
async fn vault_get(State(app): State<App>) -> Json<VaultView> {
    Json(app.providers.vault().view())
}

#[derive(Deserialize, ToSchema)]
pub struct Passphrase {
    pub passphrase: String,
    /// The passphrase it has now: to change it.
    #[serde(default)]
    pub now: Option<String>,
}

/// Runs a vault change that may stretch a passphrase (Argon2id, a moment of the processor's own) off the threads that
/// answer, and says what happened in the log.
async fn vault_change(app: &App, kind: &str, change: impl FnOnce(&crate::vault::Vault) -> Result<crate::vault::LockFacts> + Send + 'static) -> Result<Json<VaultView>> {
    let vault = app.providers.vault().clone();
    let facts = tokio::task::spawn_blocking(move || change(&vault)).await.map_err(|e| Error::Other(e.to_string()))??;
    let _ = app.events.append(kind, None, json!({ "by": facts.by, "unlocked": facts.unlocked }));
    Ok(Json(app.providers.vault().view()))
}

/// A vault change that looks at the passphrase it has now: wrong ones are held back as wrong sign-ins are (F27).
async fn vault_try(app: &App, connected: Connected, kind: &str, change: impl FnOnce(&crate::vault::Vault) -> Result<crate::vault::LockFacts> + Send + 'static) -> Result<Json<VaultView>> {
    let who = caller(connected);
    app.signin.may_try(&who)?;
    let room = app.signin.room().await;
    app.signin.begin_try(&who)?;
    let changed = vault_change(app, kind, move |v| {
        let _room = room;
        change(v)
    });
    let changed = changed.await;
    match &changed {
        Ok(_) => app.signin.right(&who),
        Err(Error::Invalid(_)) => app.signin.wrong(&who, "the vault's passphrase"),
        Err(_) => {}
    }
    changed
}

/// Unlocks the vault's locked file with its passphrase (U41): its keys can be read, and what waited for one goes on
/// (U43).
#[utoipa::path(post, path = "/api/v1/vault/unlock", tag = "providers", request_body = Passphrase, responses((status = 200, body = VaultView), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn vault_unlock(State(app): State<App>, connected: Connected, Json(body): Json<Passphrase>) -> Result<Json<VaultView>> {
    vault_try(&app, connected, "vault.unlocked", move |v| v.unlock(&body.passphrase)).await
}

/// Locks it again: its key and the values read from it are let go, until it is unlocked.
#[utoipa::path(post, path = "/api/v1/vault/lock", tag = "providers", responses((status = 200, body = VaultView)))]
async fn vault_lock(State(app): State<App>) -> Result<Json<VaultView>> {
    vault_change(&app, "vault.locked", |v| Ok(v.lock())).await
}

/// Locks the keys kept in a file with a passphrase, or changes it (U41): needs a recent sign-in, and to change it,
/// the passphrase it has now.
#[utoipa::path(put, path = "/api/v1/vault/passphrase", tag = "providers", request_body = Passphrase, responses((status = 200, body = VaultView), (status = 422, body = Problem), (status = 423, body = Problem), (status = 429, body = Problem)))]
async fn vault_passphrase_set(State(app): State<App>, headers: HeaderMap, connected: Connected, Json(body): Json<Passphrase>) -> Result<Json<VaultView>> {
    fresh_enough(&app, &headers)?;
    let guesses = body.now.is_some();
    let set = move |v: &crate::vault::Vault| v.set_passphrase(&body.passphrase, body.now.as_deref());
    if guesses { vault_try(&app, connected, "vault.passphrase_set", set).await } else { vault_change(&app, "vault.passphrase_set", set).await }
}

/// Takes the lock away, with its passphrase: the keys go back to the plain file only this user can read.
#[utoipa::path(delete, path = "/api/v1/vault/passphrase", tag = "providers", request_body = Passphrase, responses((status = 200, body = VaultView), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn vault_passphrase_remove(State(app): State<App>, headers: HeaderMap, connected: Connected, Json(body): Json<Passphrase>) -> Result<Json<VaultView>> {
    fresh_enough(&app, &headers)?;
    vault_try(&app, connected, "vault.passphrase_removed", move |v| v.remove_lock(&body.passphrase)).await
}

/// Lets systemd unlock the vault when the server starts (U42), with a credential sealed to this computer; or not.
#[utoipa::path(put, path = "/api/v1/vault/systemd", tag = "providers", responses((status = 200, body = VaultView), (status = 422, body = Problem), (status = 423, body = Problem)))]
async fn vault_systemd_on(State(app): State<App>, headers: HeaderMap) -> Result<Json<VaultView>> {
    fresh_enough(&app, &headers)?;
    let view = vault_change(&app, "vault.systemd_on", |v| v.systemd_on()).await?;
    // The server's own unit asks for the credential: written again, if the server starts with the computer.
    let (start, wanted) = (app.start.clone(), app.settings.value::<bool>("server.startWithComputer").unwrap_or(false));
    if wanted {
        let _ = tokio::task::spawn_blocking(move || crate::startup::keep_to(&start, true)).await;
    }
    Ok(view)
}

#[utoipa::path(delete, path = "/api/v1/vault/systemd", tag = "providers", responses((status = 200, body = VaultView)))]
async fn vault_systemd_off(State(app): State<App>, headers: HeaderMap) -> Result<Json<VaultView>> {
    fresh_enough(&app, &headers)?;
    vault_change(&app, "vault.systemd_off", |v| v.systemd_off()).await
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NewKeyAccount)]
pub struct NewAccount {
    /// The person's own name for it: "Personal", "Work". None: "Account 1", "Account 2".
    pub label: Option<String>,
    /// For an API, its key, as the provider gave it: it is kept, and never given back. Claude Code takes
    /// none: its account signs in afterwards (`…/sign-in`).
    pub key: Option<String>,
}

/// Adds an account at a provider: a key for an API, or an account of Claude Code to sign in. The first one
/// is the default. What comes back holds no key's value.
#[utoipa::path(post, path = "/api/v1/providers/{id}/accounts", tag = "providers", params(("id" = String, Path, description = "anthropic, gemini, openrouter or claude-code")), request_body = NewAccount, responses((status = 201, body = ProviderAccount), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn account_add(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewAccount>) -> Result<Response> {
    let providers = app.providers.clone();
    let added = tokio::task::spawn_blocking(move || providers.add_account(&id, body.label.as_deref(), body.key.as_deref())).await.map_err(|e| Error::Other(e.to_string()))??;
    Ok((StatusCode::CREATED, Json(added)).into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct AccountChange {
    /// Another name for it.
    pub label: Option<String>,
    /// True: sessions use this one unless they name another.
    pub default: Option<bool>,
}

/// Renames an account, or makes it the default.
#[utoipa::path(patch, path = "/api/v1/providers/{id}/accounts/{account}", tag = "providers", params(("id" = String, Path, description = "The provider"), ("account" = String, Path, description = "The account's id")), request_body = AccountChange, responses((status = 200, body = ProviderAccount), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn account_change(State(app): State<App>, Path((id, account)): Path<(String, String)>, Json(body): Json<AccountChange>) -> Result<Json<ProviderAccount>> {
    Ok(Json(app.providers.change_account(&id, &account, body.label.as_deref(), body.default == Some(true))?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewKey {
    /// The key, as the provider gave it. It is kept, and never given back.
    pub value: String,
}

/// Gives an account of an API another key, in place of the one it had.
#[utoipa::path(put, path = "/api/v1/providers/{id}/accounts/{account}/key", tag = "providers", params(("id" = String, Path, description = "anthropic, gemini or openrouter"), ("account" = String, Path, description = "The account's id")), request_body = NewKey, responses((status = 200, body = ProviderAccount), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn account_key(State(app): State<App>, Path((id, account)): Path<(String, String)>, Json(body): Json<NewKey>) -> Result<Json<ProviderAccount>> {
    let providers = app.providers.clone();
    Ok(Json(tokio::task::spawn_blocking(move || providers.set_account_key(&id, &account, &body.value)).await.map_err(|e| Error::Other(e.to_string()))??))
}

/// Deletes an account: its key, or for Claude Code its profile with its login and history (signed out
/// first). Sessions that named it use the default from then on. What it cost stays counted.
#[utoipa::path(delete, path = "/api/v1/providers/{id}/accounts/{account}", tag = "providers", params(("id" = String, Path, description = "The provider"), ("account" = String, Path, description = "The account's id")), responses((status = 200, body = ProviderAccount), (status = 404, body = Problem)))]
async fn account_remove(State(app): State<App>, Path((id, account)): Path<(String, String)>) -> Result<Json<ProviderAccount>> {
    Ok(Json(app.providers.remove_account(&id, &account).await?))
}

/// The providers: each one's accounts (never a key's value), the models chosen there, and what Demido counted this month.
#[utoipa::path(get, path = "/api/v1/providers", tag = "providers", responses((status = 200, body = Vec<ProviderView>)))]
async fn providers_list(State(app): State<App>) -> Result<Json<Vec<ProviderView>>> {
    Ok(Json(app.providers.view().await?))
}

#[derive(Deserialize)]
struct ModelsQuery {
    fresh: Option<bool>,
}

/// The models a provider has, as it says. Its list is asked again after an hour, or with `fresh=true`.
#[utoipa::path(get, path = "/api/v1/providers/{id}/models", tag = "providers", params(("id" = String, Path, description = "anthropic, gemini or openrouter"), ("fresh" = Option<bool>, Query, description = "Ask the provider now, not from what was kept")), responses((status = 200, body = Vec<RemoteModel>), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn provider_models(State(app): State<App>, Path(id): Path<String>, Query(q): Query<ModelsQuery>) -> Result<Json<Vec<RemoteModel>>> {
    Ok(Json(app.providers.models(&id, q.fresh.unwrap_or(false)).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ModelChoice {
    /// The model's name at the provider, or as a session names it (`provider/model`).
    pub model: String,
    /// True to choose it, false to let it go.
    pub chosen: bool,
}

/// Chooses a model of a provider, so that sessions may use it, or lets it go. Nothing is sent to a model
/// that is not chosen.
#[utoipa::path(put, path = "/api/v1/providers/{id}/chosen", tag = "providers", params(("id" = String, Path, description = "anthropic, gemini or openrouter")), request_body = ModelChoice, responses((status = 200, body = RemoteModel), (status = 404, body = Problem)))]
async fn provider_choose(State(app): State<App>, Path(id): Path<String>, Json(body): Json<ModelChoice>) -> Result<Json<RemoteModel>> {
    Ok(Json(app.providers.choose(&id, &body.model, body.chosen).await?))
}

#[derive(Deserialize)]
struct AccountQuery {
    account: Option<String>,
}

/// What the provider itself says about an account (the default, unless `account` names another): what it
/// spent, its limits. Only OpenRouter can be asked this with an ordinary key; for the others it says where
/// to look.
#[utoipa::path(get, path = "/api/v1/providers/{id}/account", tag = "providers", params(("id" = String, Path, description = "anthropic, gemini or openrouter"), ("account" = Option<String>, Query, description = "The account's id; the default when left out")), responses((status = 200, body = Account), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn provider_account(State(app): State<App>, Path(id): Path<String>, Query(q): Query<AccountQuery>) -> Result<Json<Account>> {
    Ok(Json(app.providers.account(&id, q.account.as_deref()).await?))
}

/// Downloads Demido's own copy of a program (`claude-code`, `opencode`) from its maker, checked, into Demido's
/// own folder. Answers at once; the download is told as it goes (`program.download`), and its end is in the
/// log (`program.downloaded`, `program.download.failed`). Nothing is installed on the system.
#[utoipa::path(post, path = "/api/v1/providers/{id}/program", tag = "providers", params(("id" = String, Path, description = "claude-code or opencode")), responses((status = 202, body = Stopped), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn program_download(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    app.providers.start_download(&id)?;
    Ok((StatusCode::ACCEPTED, Json(Stopped { stopped: false })).into_response())
}

/// Deletes Demido's copy of a program. Its profiles (their settings and, for Claude Code, the logins) stay.
#[utoipa::path(delete, path = "/api/v1/providers/{id}/program", tag = "providers", params(("id" = String, Path, description = "claude-code or opencode")), responses((status = 200, body = crate::programs::copies::Kept), (status = 404, body = Problem)))]
async fn program_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::programs::copies::Kept>> {
    Ok(Json(app.providers.remove_copy(&id)?))
}

/// Stops the download of Demido's copy. What was downloaded is kept, so the next try goes on from there.
#[utoipa::path(delete, path = "/api/v1/providers/{id}/program/download", tag = "providers", params(("id" = String, Path, description = "claude-code or opencode")), responses((status = 200, body = Stopped)))]
async fn program_stop(State(app): State<App>, Path(id): Path<String>) -> Json<Stopped> {
    Json(Stopped { stopped: app.providers.copies().stop(&id) })
}

/// The newest version the program's maker offers, and how large it is.
#[utoipa::path(get, path = "/api/v1/providers/{id}/program/latest", tag = "providers", params(("id" = String, Path, description = "claude-code or opencode")), responses((status = 200, body = crate::programs::copies::Latest), (status = 502, body = Problem)))]
async fn program_latest(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::programs::copies::Latest>> {
    Ok(Json(app.providers.copies().latest(&id).await?))
}

/// Starts Claude Code's own sign-in for one of its accounts: Anthropic's page opens in the browser, and
/// Claude Code keeps the login in the account's profile. Demido never reads, asks for or passes on the
/// login. Answers at once; how it goes is told (`program.signin`).
#[utoipa::path(post, path = "/api/v1/providers/{id}/accounts/{account}/sign-in", tag = "providers", params(("id" = String, Path, description = "claude-code"), ("account" = String, Path, description = "The account's id")), responses((status = 202, body = Stopped), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn program_sign_in(State(app): State<App>, Path((id, account)): Path<(String, String)>) -> Result<Response> {
    app.providers.sign_in(&id, &account)?;
    Ok((StatusCode::ACCEPTED, Json(Stopped { stopped: false })).into_response())
}

fn opencode_only(id: &str) -> Result<()> {
    if id != "opencode" {
        return Err(Error::NotFound(format!("Only OpenCode signs in to providers of its own; \"{id}\" does not.")));
    }
    Ok(())
}

/// The providers OpenCode can sign in to, how, and its sign-ins there (U46): asked of OpenCode's own server, started in
/// its profile for a while.
#[utoipa::path(get, path = "/api/v1/providers/{id}/integrations", tag = "providers", params(("id" = String, Path, description = "opencode")), responses((status = 200, body = Vec<crate::programs::Integration>), (status = 404, body = Problem)))]
async fn opencode_integrations(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Vec<crate::programs::Integration>>> {
    opencode_only(&id)?;
    Ok(Json(app.providers.opencode_integrations().await?))
}

#[derive(Deserialize, ToSchema)]
pub struct IntegrationKey {
    pub key: String,
    /// The person's own name for it.
    #[serde(default)]
    pub label: Option<String>,
}

/// Signs OpenCode in to a provider with the person's key, which OpenCode keeps; Demido keeps nothing of it.
#[utoipa::path(post, path = "/api/v1/providers/{id}/integrations/{integration}/key", tag = "providers", params(("id" = String, Path, description = "opencode"), ("integration" = String, Path, description = "OpenCode's id for the provider")), request_body = IntegrationKey, responses((status = 200, body = Vec<crate::programs::Integration>), (status = 422, body = Problem)))]
async fn opencode_key(State(app): State<App>, Path((id, integration)): Path<(String, String)>, Json(body): Json<IntegrationKey>) -> Result<Json<Vec<crate::programs::Integration>>> {
    opencode_only(&id)?;
    Ok(Json(app.providers.opencode_connect_key(&integration, &body.key, body.label.as_deref()).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct IntegrationWay {
    /// The sign-in's id, as OpenCode names it.
    pub method: String,
}

/// Begins a provider's own sign-in in the browser, for OpenCode: its page, and what to do there.
#[utoipa::path(post, path = "/api/v1/providers/{id}/integrations/{integration}/oauth", tag = "providers", params(("id" = String, Path, description = "opencode"), ("integration" = String, Path, description = "OpenCode's id for the provider")), request_body = IntegrationWay, responses((status = 200, body = crate::programs::Attempt), (status = 422, body = Problem)))]
async fn opencode_oauth(State(app): State<App>, Path((id, integration)): Path<(String, String)>, Json(body): Json<IntegrationWay>) -> Result<Json<crate::programs::Attempt>> {
    opencode_only(&id)?;
    Ok(Json(app.providers.opencode_oauth(&integration, &body.method).await?))
}

/// How a sign-in in the browser stands.
#[utoipa::path(get, path = "/api/v1/providers/{id}/integrations/{integration}/oauth/{attempt}", tag = "providers", params(("id" = String, Path, description = "opencode"), ("integration" = String, Path, description = "OpenCode's id for the provider"), ("attempt" = String, Path, description = "The sign-in's id")), responses((status = 200, body = crate::programs::AttemptState)))]
async fn opencode_oauth_state(State(app): State<App>, Path((id, integration, attempt)): Path<(String, String, String)>) -> Result<Json<crate::programs::AttemptState>> {
    opencode_only(&id)?;
    Ok(Json(app.providers.opencode_oauth_state(&integration, &attempt).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct IntegrationCode {
    /// The code the provider's page showed, or the address the browser ended at.
    pub code: String,
}

/// Ends a sign-in in the browser with the code its page showed.
#[utoipa::path(post, path = "/api/v1/providers/{id}/integrations/{integration}/oauth/{attempt}", tag = "providers", params(("id" = String, Path, description = "opencode"), ("integration" = String, Path, description = "OpenCode's id for the provider"), ("attempt" = String, Path, description = "The sign-in's id")), request_body = IntegrationCode, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn opencode_oauth_complete(State(app): State<App>, Path((id, integration, attempt)): Path<(String, String, String)>, Json(body): Json<IntegrationCode>) -> Result<Json<bool>> {
    opencode_only(&id)?;
    app.providers.opencode_oauth_complete(&integration, &attempt, &body.code).await?;
    Ok(Json(true))
}

/// Gives up a sign-in in the browser.
#[utoipa::path(delete, path = "/api/v1/providers/{id}/integrations/{integration}/oauth/{attempt}", tag = "providers", params(("id" = String, Path, description = "opencode"), ("integration" = String, Path, description = "OpenCode's id for the provider"), ("attempt" = String, Path, description = "The sign-in's id")), responses((status = 200, body = bool)))]
async fn opencode_oauth_cancel(State(app): State<App>, Path((id, integration, attempt)): Path<(String, String, String)>) -> Result<Json<bool>> {
    opencode_only(&id)?;
    app.providers.opencode_oauth_cancel(&integration, &attempt).await?;
    Ok(Json(true))
}

/// Takes one of OpenCode's sign-ins away.
#[utoipa::path(delete, path = "/api/v1/providers/{id}/integrations/{integration}/sign-ins/{credential}", tag = "providers", params(("id" = String, Path, description = "opencode"), ("integration" = String, Path, description = "OpenCode's id for the provider"), ("credential" = String, Path, description = "OpenCode's id for the sign-in")), responses((status = 200, body = Vec<crate::programs::Integration>)))]
async fn opencode_remove(State(app): State<App>, Path((id, integration, credential)): Path<(String, String, String)>) -> Result<Json<Vec<crate::programs::Integration>>> {
    opencode_only(&id)?;
    Ok(Json(app.providers.opencode_remove(&integration, &credential).await?))
}

/// What Demido counted this month on models elsewhere, by model, and the month's limit.
#[utoipa::path(get, path = "/api/v1/usage", tag = "providers", responses((status = 200, body = Spending)))]
async fn usage(State(app): State<App>) -> Result<Json<Spending>> {
    Ok(Json(app.providers.spending()?))
}

#[derive(Deserialize, ToSchema)]
pub struct LimitSet {
    /// Dollars for the month; `null` takes the provider's own limit away.
    pub usd: Option<f64>,
}

/// Sets a provider's own limit for the month, or takes it away (DECISIONS U47): a provider of models or a search
/// service. What was counted, with every limit, comes back.
#[utoipa::path(put, path = "/api/v1/providers/{id}/limit", tag = "providers", params(("id" = String, Path, description = "The provider's id, or a search service's")), request_body = LimitSet, responses((status = 200, body = Spending), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn provider_limit_set(State(app): State<App>, Path(id): Path<String>, Json(body): Json<LimitSet>) -> Result<Json<Spending>> {
    app.providers.set_provider_limit(&id, body.usd)?;
    app.events.append("providers.limit", Some(&id), json!({ "usd": body.usd }))?;
    Ok(Json(app.providers.spending()?))
}

#[derive(Serialize, ToSchema)]
pub struct SettingsList {
    pub sections: Vec<Section>,
    pub settings: Vec<Entry>,
}

/// Every setting: what it means, its default, its value now.
#[utoipa::path(get, path = "/api/v1/settings", tag = "settings", responses((status = 200, body = SettingsList), (status = 401, body = Problem)))]
async fn settings_list(State(app): State<App>) -> Json<SettingsList> {
    Json(SettingsList { sections: app.settings.sections().to_vec(), settings: app.settings.list() })
}

/// One setting.
#[utoipa::path(get, path = "/api/v1/settings/{id}", tag = "settings", params(("id" = String, Path, description = "For example events.keepDays")), responses((status = 200, body = Entry), (status = 404, body = Problem)))]
async fn setting_get(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Entry>> {
    Ok(Json(app.settings.get(&id)?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewValue {
    #[schema(value_type = Object)]
    pub value: Value,
}

/// Changes a setting. The value must fit the setting's kind; the error says what it takes.
#[utoipa::path(put, path = "/api/v1/settings/{id}", tag = "settings", params(("id" = String, Path, description = "For example events.keepDays")), request_body = NewValue, responses((status = 200, body = Entry), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn setting_set(State(app): State<App>, Path(id): Path<String>, Json(body): Json<NewValue>) -> Result<Json<Entry>> {
    if id == "server.startWithComputer" {
        let on = body.value.as_bool().ok_or_else(|| Error::Invalid("Start the server with the computer is true or false.".into()))?;
        start_with_computer(&app, on).await?;
    }
    let entry = app.settings.set(&id, body.value)?;
    // The runtime reads the folders of models when it starts (K38).
    if id == "models.folders" {
        app.engine.folders_changed().await;
    }
    Ok(Json(entry))
}

/// One of the person's other folders of models (K38).
#[derive(Serialize, ToSchema)]
pub struct ModelFolder {
    pub path: String,
    /// It is there now: a disk not attached, or a folder moved, is not read until it is back.
    pub there: bool,
    /// How many models Demido found in it.
    pub models: usize,
}

/// Where models are (DECISIONS K38): Demido's own folder, the person's others, and where downloads go.
#[derive(Serialize, ToSchema)]
pub struct ModelFolders {
    pub own: String,
    pub folders: Vec<ModelFolder>,
    /// The folder downloads go into, when it is one of the person's; `null`: Demido's own.
    pub download_to: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct ModelFoldersSet {
    pub folders: Vec<String>,
    /// One of `folders`, or `null` for Demido's own.
    pub download_to: Option<String>,
}

fn model_folders(app: &App, list: &crate::engine::ModelList) -> ModelFolders {
    let own = app.engine.folders().into_iter().next().map(|d| d.display().to_string()).unwrap_or_default();
    let chosen = app.settings.value::<String>("models.folders").unwrap_or_default();
    let folders = std::env::split_paths(chosen.trim())
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| {
            let path = d.display().to_string();
            ModelFolder { there: d.is_dir(), models: list.models.iter().filter(|m| m.folder.as_deref() == Some(path.as_str())).count(), path }
        })
        .collect();
    let download_to = app.settings.value::<String>("models.downloadTo").ok().map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    ModelFolders { own, folders, download_to }
}

/// Where models are found and downloaded (DECISIONS K38).
#[utoipa::path(get, path = "/api/v1/models/folders", tag = "models", responses((status = 200, body = ModelFolders)))]
async fn models_folders(State(app): State<App>) -> Result<Json<ModelFolders>> {
    let list = app.engine.list().await?;
    Ok(Json(model_folders(&app, &list)))
}

/// Sets the person's other folders of models, and where downloads go (DECISIONS K38). Each is a folder that is there,
/// given whole (absolute); Demido's own is not one of them. The runtime starts again when nothing is answered.
#[utoipa::path(put, path = "/api/v1/models/folders", tag = "models", request_body = ModelFoldersSet, responses((status = 200, body = ModelFolders), (status = 422, body = Problem)))]
async fn models_folders_set(State(app): State<App>, Json(body): Json<ModelFoldersSet>) -> Result<Json<ModelFolders>> {
    let own = app.engine.folders().into_iter().next().unwrap_or_default();
    let same = |a: &std::path::Path, b: &std::path::Path| std::fs::canonicalize(a).ok().zip(std::fs::canonicalize(b).ok()).is_some_and(|(a, b)| a == b);
    let mut folders: Vec<std::path::PathBuf> = Vec::new();
    for written in body.folders.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        let dir = std::path::PathBuf::from(written);
        if !dir.is_absolute() {
            return Err(Error::Invalid(format!("\"{written}\" is not a whole path: give it from the top (/home/…, D:\\…).")));
        }
        if !dir.is_dir() {
            return Err(Error::Invalid(format!("There is no folder at {written}.")));
        }
        if same(&dir, &own) {
            return Err(Error::Invalid("That is Demido's own models folder: it is always read.".into()));
        }
        if !folders.iter().any(|d| same(d, &dir)) {
            folders.push(dir);
        }
    }
    let joined = std::env::join_paths(&folders).map_err(|_| Error::Invalid("A folder's path has the character that separates paths in it: it cannot be listed.".into()))?;
    let download_to = body.download_to.as_deref().map(str::trim).filter(|d| !d.is_empty());
    if let Some(d) = download_to
        && !folders.iter().any(|f| same(f, std::path::Path::new(d)))
    {
        return Err(Error::Invalid("Downloads go into Demido's own folder or one of your folders of models.".into()));
    }
    app.settings.set("models.folders", json!(joined.to_string_lossy()))?;
    app.settings.set("models.downloadTo", json!(download_to.unwrap_or_default()))?;
    let restarted = app.engine.folders_changed().await;
    app.events.append("models.folders", None, json!({ "folders": folders.len(), "download_to": download_to.is_some(), "runtime_restarted": restarted }))?;
    let list = app.engine.list().await?;
    Ok(Json(model_folders(&app, &list)))
}

/// Writes or takes out the entry that starts this server with the computer (DECISIONS F20), before the setting says so.
async fn start_with_computer(app: &App, on: bool) -> Result<()> {
    let start = app.start.clone();
    tokio::task::spawn_blocking(move || if on { crate::startup::turn_on(&start, None) } else { crate::startup::turn_off(&start) }).await.map_err(|e| Error::Other(e.to_string()))??;
    Ok(())
}

/// Puts a setting back to its default.
#[utoipa::path(delete, path = "/api/v1/settings/{id}", tag = "settings", params(("id" = String, Path, description = "For example events.keepDays")), responses((status = 200, body = Entry), (status = 404, body = Problem)))]
async fn setting_reset(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Entry>> {
    if id == "server.startWithComputer" {
        start_with_computer(&app, false).await?;
    }
    Ok(Json(app.settings.reset(&id)?))
}

#[derive(Deserialize)]
struct EventsQuery {
    after: Option<i64>,
    limit: Option<u32>,
}

/// The log of what happened. With `after`, the events that came later; without it, the newest ones.
#[utoipa::path(get, path = "/api/v1/events", tag = "events", params(("after" = Option<i64>, Query, description = "Only events with a number greater than this"), ("limit" = Option<u32>, Query, description = "At most this many. Default 100, at most 1000")), responses((status = 200, body = Vec<Event>)))]
async fn events_list(State(app): State<App>, Query(q): Query<EventsQuery>) -> Result<Json<Vec<Event>>> {
    let limit = q.limit.unwrap_or(100).clamp(1, 1000);
    Ok(Json(match q.after {
        Some(seq) => app.events.after(seq, limit)?,
        None => app.events.latest(limit)?,
    }))
}

/// The log, live, as Server-Sent Events. A client that reconnects sends `Last-Event-ID` and is given what was stored
/// since. What is only told (progress, and the words of an answer as they are written) is not stored; a client that did
/// not hear some of it, or was away for more than 1,000 events, is sent `events.missed`, and reads anew what it shows.
/// `events.here` comes at once and every 15 seconds: the connection is alive. The same news over a WebSocket, which a
/// browser does not count among its six connections to one address: `/events/socket`.
#[utoipa::path(get, path = "/api/v1/events/stream", tag = "events", responses((status = 200, description = "A stream of events. Each one's id is its number in the log. `events.missed` (no id) says that some were not sent.", content_type = "text/event-stream")))]
async fn events_stream(State(app): State<App>, headers: HeaderMap) -> Sse<impl Stream<Item = std::result::Result<SseEvent, Infallible>>> {
    let seen = headers.get("last-event-id").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    Sse::new(news::news(&app.events, seen, news::BEAT).map(|e| {
        let line = SseEvent::default().event(e.kind.clone()).data(serde_json::to_string(&e).unwrap_or_default());
        // Number 0 is news that is told and not kept. It has no place in the log, so it carries no id.
        Ok(if e.seq > 0 { line.id(e.seq.to_string()) } else { line })
    }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = SignInLink)]
pub struct Link {
    /// Open this in a browser on this computer. It works once.
    pub path: String,
    pub expires_in_s: u64,
}

#[derive(Default, Deserialize, ToSchema)]
#[schema(as = SignInLinkFor)]
pub struct LinkFor {
    /// For Demido's desktop app, which lets itself in with the key.
    #[serde(default)]
    pub app: bool,
}

/// Makes a one-use link that lets a browser in without the key ever appearing in an address. It needs the key, or a
/// browser whose sign-in is recent; the one it lets in is then no more recent than that (F24).
#[utoipa::path(post, path = "/api/v1/session/link", tag = "server", request_body(content = Option<LinkFor>), responses((status = 200, body = Link), (status = 401, body = Problem), (status = 422, body = Problem)))]
async fn link_new(State(app): State<App>, Extension(who): Extension<LetIn>, headers: HeaderMap, body: Option<Json<LinkFor>>) -> Result<Json<Link>> {
    fresh_enough(&app, &headers)?;
    let of_the_app = body.is_some_and(|Json(b)| b.app);
    let code = match who {
        LetIn::Key => Some(app.auth.new_link(if of_the_app { By::App } else { By::Link })),
        LetIn::Browser(_) => app.auth.new_link_from(cookies_of(&headers)),
        LetIn::Device(_) => None,
    };
    let code = code.ok_or_else(|| Error::Invalid("Only the key, or a browser signed in, lets another browser in.".into()))?;
    Ok(Json(Link { path: format!("/enter?code={code}"), expires_in_s: LINK_LIFETIME.as_secs() }))
}

#[derive(Deserialize)]
struct EnterQuery {
    code: String,
}

/// The sessions a browser brought that are good where it is: all that the guard left of its cookies.
fn cookies_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::COOKIE).and_then(|v| v.to_str().ok())
}

/// A browser that comes in, at the address its session will be good at.
fn guest<'a>(headers: &'a HeaderMap, at: &'a str) -> Guest<'a> {
    Guest { at, agent: headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()), cookies: cookies_of(headers) }
}

/// The cookie a session is given in. Beyond this computer a request came over HTTPS (F14), and its cookie is never
/// sent otherwise.
fn session_cookie(host: Option<&str>, session: &str) -> String {
    let name = cookie_name(host);
    let here = host.is_some_and(|h| ["127.0.0.1:", "localhost:", "[::1]:"].iter().any(|own| h.starts_with(own)));
    let secure = if here { "" } else { "; Secure" };
    format!("{name}={session}; HttpOnly; SameSite=Strict; Path=/{secure}")
}

// ───────── signing in from elsewhere (DECISIONS F24 to F27) ─────────

/// Whether a request came over the HTTPS listener (F15): set on that listener's requests.
#[derive(Clone, Copy)]
pub struct OverHttps;

/// The address a connection came from, on either listener.
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub std::net::SocketAddr);

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, tokio::net::TcpListener>> for Peer {
    fn connect_info(stream: axum::serve::IncomingStream<'_, tokio::net::TcpListener>) -> Self {
        Peer(*stream.remote_addr())
    }
}

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, crate::listening::TlsListener>> for Peer {
    fn connect_info(stream: axum::serve::IncomingStream<'_, crate::listening::TlsListener>) -> Self {
        Peer(*stream.remote_addr())
    }
}

type Connected = Option<axum::Extension<axum::extract::ConnectInfo<Peer>>>;

/// Whether the browser reached Demido over HTTPS: on the HTTPS listener (F15), or at one of its names on this
/// computer's own listener, where only a proxy on this computer that serves HTTPS sends it (Tailscale Serve, Caddy;
/// F16, F30). A browser that came in plain HTTP all the same is refused by its own rules: a passkey's origin would not
/// match, and the session's cookie is `Secure`.
fn over_https(https: Option<axum::Extension<OverHttps>>, host: &str) -> bool {
    https.is_some() || !crate::signin::this_computer(host)
}

/// Who a request came from, for holding back guesses (F27): the address it came from, or an IPv6 one's network. Behind a
/// proxy every request comes from the proxy (F16: forwarded headers are never read).
fn caller(connected: Connected) -> String {
    connected.map_or_else(|| "this computer".to_string(), |c| crate::signin::guesser(c.0.0.0.ip()))
}

/// Whether the window that asks is on the computer Demido runs on: it came from here, and to an address of here. What a
/// proxy on this computer passes on has the first of these, not the second.
fn on_this_computer(connected: &Connected, headers: &HeaderMap, uri: &axum::http::Uri) -> bool {
    connected.as_ref().is_some_and(|c| c.0.0.0.ip().to_canonical().is_loopback()) && host_of(headers, uri).is_some_and(crate::signin::this_computer)
}

/// How one can sign in at the address this browser is at. Needs no sign-in.
#[utoipa::path(get, path = "/api/v1/sign-in", tag = "server", responses((status = 200, body = crate::signin::Here)))]
async fn sign_in_here(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri, https: Option<axum::Extension<OverHttps>>) -> Result<Json<crate::signin::Here>> {
    let host = host_of(&headers, &uri).unwrap_or("");
    Ok(Json(app.signin.here(host, over_https(https, host))?))
}

#[derive(Serialize, ToSchema)]
pub struct Ceremony {
    /// The ceremony's id, given back with what the browser made.
    pub id: String,
    /// What the browser's `navigator.credentials` is asked for (WebAuthn's JSON).
    #[schema(value_type = Object)]
    pub asked: Value,
}

/// Starts signing in with a passkey. Needs no sign-in.
#[utoipa::path(post, path = "/api/v1/sign-in/passkey/start", tag = "server", responses((status = 200, body = Ceremony), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn sign_in_passkey_start(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri, https: Option<axum::Extension<OverHttps>>, connected: Connected) -> Result<Json<Ceremony>> {
    let host = host_of(&headers, &uri).unwrap_or("");
    let (id, asked) = app.signin.sign_in_start(host, over_https(https, host), &caller(connected))?;
    Ok(Json(Ceremony { id, asked: serde_json::to_value(asked)? }))
}

#[derive(Deserialize, ToSchema)]
pub struct Signed {
    pub id: String,
    /// What the browser's passkey signed (`PublicKeyCredential.toJSON()`).
    #[schema(value_type = Object)]
    pub signed: Value,
}

/// Finishes signing in with a passkey: the browser gets its session. Needs no sign-in.
#[utoipa::path(post, path = "/api/v1/sign-in/passkey/finish", tag = "server", request_body = Signed, responses((status = 200, body = bool), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn sign_in_passkey_finish(
    State(app): State<App>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    https: Option<axum::Extension<OverHttps>>,
    connected: Connected,
    Json(body): Json<Signed>,
) -> Result<Response> {
    let signed: webauthn_rs::prelude::PublicKeyCredential = serde_json::from_value(body.signed).map_err(|_| Error::Invalid("That is not what a passkey signs.".into()))?;
    let host = host_of(&headers, &uri).unwrap_or("");
    let at = crate::auth::signed_in_at(host, https.is_some());
    app.signin.sign_in_finish(&body.id, &signed, over_https(https, host), &caller(connected))?;
    let session = app.auth.new_session(By::Passkey, &guest(&headers, &at));
    Ok(([(header::SET_COOKIE, session_cookie(host_of(&headers, &uri), &session))], Json(true)).into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct PasswordAndCode {
    pub password: String,
    /// The code the person's authenticator app shows now.
    pub code: String,
}

/// Signs in with the password and a code (F25): the browser gets its session. Needs no sign-in.
#[utoipa::path(post, path = "/api/v1/sign-in/password", tag = "server", request_body = PasswordAndCode, responses((status = 200, body = bool), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn sign_in_password(
    State(app): State<App>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    https: Option<axum::Extension<OverHttps>>,
    connected: Connected,
    Json(body): Json<PasswordAndCode>,
) -> Result<Response> {
    let host = host_of(&headers, &uri).unwrap_or("").to_string();
    let at = crate::auth::signed_in_at(&host, https.is_some());
    let signin = app.signin.clone();
    let who = caller(connected);
    // One that waits already is told so without waiting for room.
    signin.may_try(&who)?;
    let room = signin.room().await;
    // Argon2 takes a moment of the processor's own: not on the server's threads that answer.
    let checked = tokio::task::spawn_blocking(move || {
        let _room = room;
        signin.sign_in_with_password(&body.password, &body.code, &host, &who)
    });
    checked.await.map_err(|e| Error::Other(e.to_string()))??;
    let session = app.auth.new_session(By::Password, &guest(&headers, &at));
    Ok(([(header::SET_COOKIE, session_cookie(host_of(&headers, &uri), &session))], Json(true)).into_response())
}

#[derive(Deserialize, ToSchema)]
pub struct Pairing {
    pub code: String,
    /// The device's own name: "The laptop".
    pub name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Paired {
    pub device: crate::signin::Device,
    /// The device's token: sent with each of its requests (`Authorization: Bearer`), shown this once.
    pub token: String,
}

/// Pairs a device with a code made in Settings (F26). Needs no sign-in.
#[utoipa::path(post, path = "/api/v1/pair", tag = "server", request_body = Pairing, responses((status = 200, body = Paired), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn pair(State(app): State<App>, connected: Connected, Json(body): Json<Pairing>) -> Result<Json<Paired>> {
    let (device, token) = app.signin.pair(&body.code, &body.name, &caller(connected))?;
    Ok(Json(Paired { device, token }))
}

/// A paired device lets itself go: its token stops working.
#[utoipa::path(delete, path = "/api/v1/pair", tag = "server", responses((status = 200, body = bool)))]
async fn unpair(State(app): State<App>, headers: HeaderMap) -> Result<Json<bool>> {
    let token = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ")).unwrap_or_default().trim();
    let Some(id) = app.signin.device(token) else { return Err(Error::Invalid("Only a paired device lets itself go: this request did not come from one.".into())) };
    let gone = app.signin.forget_device(&id)?;
    app.auth.changed();
    Ok(Json(gone))
}

/// Changing how one signs in, or letting another browser in, needs the key, or a browser that signed in in the last fifteen minutes; never a paired
/// device's token (F24).
fn fresh_enough(app: &App, headers: &HeaderMap) -> Result<()> {
    let text = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    if app.auth.bearer_ok(text(header::AUTHORIZATION)) {
        return Ok(());
    }
    match app.auth.session_age(text(header::COOKIE)) {
        Some(age) if age < crate::signin::FRESH => Ok(()),
        Some(_) => Err(Error::Invalid(
            "Changing how you sign in, or letting another browser in, needs a recent sign-in: sign in again (on this computer `demido open`; elsewhere with a passkey or the password and a code), then do it within fifteen minutes."
                .into(),
        )),
        None => Err(Error::Invalid("Changing how you sign in, or letting a browser in, needs a browser signed in, or the key: a paired device cannot.".into())),
    }
}

/// How one signs in, from where: passkeys, the password and the code, paired devices, browsers signed in.
#[utoipa::path(get, path = "/api/v1/security", tag = "server", responses((status = 200, body = crate::signin::Security)))]
async fn security(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri, https: Option<axum::Extension<OverHttps>>) -> Result<Json<crate::signin::Security>> {
    Ok(Json(crate::signin::Security {
        here: app.signin.here(host_of(&headers, &uri).unwrap_or(""), over_https(https, host_of(&headers, &uri).unwrap_or("")))?,
        passkeys: app.signin.passkeys()?,
        password: app.signin.password_set()?,
        code: app.signin.code_set()?,
        devices: app.signin.devices()?,
        browsers: app.auth.browsers(cookies_of(&headers)),
        fresh: fresh_enough(&app, &headers).is_ok(),
        certificate: match app.settings.value::<String>("server.tls").unwrap_or_default().as_str() {
            "lan" => crate::listening::certificate_fingerprint(&app.home.join("tls").join("server.pem").to_string_lossy()),
            "acme" => None,
            _ => crate::listening::certificate_fingerprint(&app.settings.value::<String>("server.tlsCert").unwrap_or_default()),
        },
        authority: if app.settings.value::<String>("server.tls").unwrap_or_default() == "lan" { crate::certificates::Lan::new(&app.home).authority_fingerprint() } else { None },
        beyond: std::fs::read_to_string(app.home.join("running.json")).ok().and_then(|n| serde_json::from_str::<Value>(&n).ok()).and_then(|n| n["remote"].as_str().map(str::to_string)),
        tls: app.settings.value::<String>("server.tls").unwrap_or_default(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct PasskeyName {
    #[serde(default)]
    pub name: String,
}

/// Starts making a passkey for the name this browser is at (F24).
#[utoipa::path(post, path = "/api/v1/security/passkeys/start", tag = "server", request_body = PasskeyName, responses((status = 200, body = Ceremony), (status = 422, body = Problem)))]
async fn passkey_start(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri, https: Option<axum::Extension<OverHttps>>, Json(body): Json<PasskeyName>) -> Result<Json<Ceremony>> {
    fresh_enough(&app, &headers)?;
    let host = host_of(&headers, &uri).unwrap_or("");
    let (id, asked) = app.signin.passkey_start(host, over_https(https, host), &body.name)?;
    Ok(Json(Ceremony { id, asked: serde_json::to_value(asked)? }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PasskeyMade)]
pub struct Made {
    pub id: String,
    /// What the browser made (`PublicKeyCredential.toJSON()`).
    #[schema(value_type = Object)]
    pub made: Value,
}

/// Keeps the passkey the browser made.
#[utoipa::path(post, path = "/api/v1/security/passkeys/finish", tag = "server", request_body = Made, responses((status = 200, body = crate::signin::PasskeyFacts), (status = 422, body = Problem)))]
async fn passkey_finish(
    State(app): State<App>,
    headers: HeaderMap,
    uri: axum::http::Uri,
    https: Option<axum::Extension<OverHttps>>,
    Json(body): Json<Made>,
) -> Result<Json<crate::signin::PasskeyFacts>> {
    fresh_enough(&app, &headers)?;
    let made: webauthn_rs::prelude::RegisterPublicKeyCredential = serde_json::from_value(body.made).map_err(|_| Error::Invalid("That is not what a browser makes for a passkey.".into()))?;
    Ok(Json(app.signin.passkey_finish(&body.id, &made, over_https(https, host_of(&headers, &uri).unwrap_or("")))?))
}

#[utoipa::path(delete, path = "/api/v1/security/passkeys/{id}", tag = "server", params(("id" = String, Path, description = "The passkey's id")), responses((status = 200, body = bool)))]
async fn passkey_forget(State(app): State<App>, headers: HeaderMap, Path(id): Path<String>) -> Result<Json<bool>> {
    fresh_enough(&app, &headers)?;
    Ok(Json(app.signin.forget_passkey(&id)?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewPassword {
    pub password: String,
}

/// Sets the password (F25): with a code, how a browser signs in at an address by numbers.
#[utoipa::path(put, path = "/api/v1/security/password", tag = "server", request_body = NewPassword, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn password_set(State(app): State<App>, headers: HeaderMap, Json(body): Json<NewPassword>) -> Result<Json<bool>> {
    fresh_enough(&app, &headers)?;
    let signin = app.signin.clone();
    tokio::task::spawn_blocking(move || signin.set_password(Some(&body.password))).await.map_err(|e| Error::Other(e.to_string()))??;
    Ok(Json(true))
}

#[utoipa::path(delete, path = "/api/v1/security/password", tag = "server", responses((status = 200, body = bool)))]
async fn password_forget(State(app): State<App>, headers: HeaderMap) -> Result<Json<bool>> {
    fresh_enough(&app, &headers)?;
    app.signin.set_password(None)?;
    Ok(Json(true))
}

/// Starts setting up the code (F25): a secret for the person's authenticator app, as a picture and in letters.
#[utoipa::path(post, path = "/api/v1/security/code/start", tag = "server", responses((status = 200, body = crate::signin::CodeSetUp), (status = 422, body = Problem)))]
async fn code_start(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri) -> Result<Json<crate::signin::CodeSetUp>> {
    fresh_enough(&app, &headers)?;
    Ok(Json(app.signin.code_start(host_of(&headers, &uri).unwrap_or("demido"))?))
}

#[derive(Deserialize, ToSchema)]
pub struct CodeGiven {
    pub code: String,
}

/// Keeps the code set up, once the app's first code matches.
#[utoipa::path(post, path = "/api/v1/security/code/finish", tag = "server", request_body = CodeGiven, responses((status = 200, body = bool), (status = 422, body = Problem)))]
async fn code_finish(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri, Json(body): Json<CodeGiven>) -> Result<Json<bool>> {
    fresh_enough(&app, &headers)?;
    app.signin.code_finish(&body.code, host_of(&headers, &uri).unwrap_or("demido"))?;
    Ok(Json(true))
}

#[utoipa::path(delete, path = "/api/v1/security/code", tag = "server", responses((status = 200, body = bool)))]
async fn code_forget(State(app): State<App>, headers: HeaderMap) -> Result<Json<bool>> {
    fresh_enough(&app, &headers)?;
    app.signin.forget_code()?;
    Ok(Json(true))
}

#[derive(Serialize, ToSchema)]
pub struct PairingCode {
    /// Typed on the device: `demido remote add`.
    pub code: String,
    pub expires_in_s: u64,
}

/// A code a device pairs with, good once for ten minutes (F26).
#[utoipa::path(post, path = "/api/v1/security/pairing", tag = "server", responses((status = 200, body = PairingCode), (status = 422, body = Problem)))]
async fn pairing_code(State(app): State<App>, headers: HeaderMap) -> Result<Json<PairingCode>> {
    fresh_enough(&app, &headers)?;
    Ok(Json(PairingCode { code: app.signin.pairing_code(app.auth.prints(cookies_of(&headers))), expires_in_s: 600 }))
}

/// Takes a paired device's token back.
#[utoipa::path(delete, path = "/api/v1/security/devices/{id}", tag = "server", params(("id" = String, Path, description = "The device's id")), responses((status = 200, body = bool)))]
async fn device_forget(State(app): State<App>, Path(id): Path<String>) -> Result<Json<bool>> {
    let gone = app.signin.forget_device(&id)?;
    app.auth.changed();
    Ok(Json(gone))
}

/// Signs one browser out: what it holds open ends at once, and it is asked to sign in again. `false`: it was not
/// signed in.
#[utoipa::path(delete, path = "/api/v1/security/browsers/{id}", tag = "server", params(("id" = String, Path, description = "The browser's id")), responses((status = 200, body = bool)))]
async fn browser_sign_out(State(app): State<App>, Path(id): Path<String>) -> Json<bool> {
    let gone = app.auth.sign_out(&id);
    app.signin.forget_codes(|maker| app.auth.any_in(maker));
    if let Some(browser) = &gone {
        let _ = app.events.append("signin.browser_signed_out", None, json!({ "id": browser.id, "name": browser.name, "at": browser.at }));
    }
    Json(gone.is_some())
}

/// Signs every other browser out: how many were.
#[utoipa::path(post, path = "/api/v1/security/browsers/sign-out", tag = "server", responses((status = 200, body = usize)))]
async fn browsers_sign_out(State(app): State<App>, headers: HeaderMap) -> Json<usize> {
    let signed_out = app.auth.sign_out_others(cookies_of(&headers));
    app.signin.forget_codes(|maker| app.auth.any_in(maker));
    let _ = app.events.append("signin.browsers_signed_out", None, json!({ "count": signed_out }));
    Json(signed_out)
}

/// Demido's own authority for this network (F28), for a device to trust: its certificate, public, needing no sign-in.
async fn authority(State(app): State<App>, uri: axum::http::Uri) -> Response {
    let Some(pem) = crate::certificates::Lan::new(&app.home).authority_pem().filter(|_| app.settings.value::<String>("server.tls").unwrap_or_default() == "lan") else {
        return (StatusCode::NOT_FOUND, "Demido makes no certificate of its own here (server.tls is not lan).\n").into_response();
    };
    if uri.path().ends_with(".pem") {
        return ([(header::CONTENT_TYPE, "application/x-pem-file"), (header::CONTENT_DISPOSITION, "attachment; filename=\"demido-authority.pem\"")], pem).into_response();
    }
    // The same in DER, as `application/x-x509-ca-cert`: what a phone offers to install when it is downloaded.
    use tokio_rustls::rustls::pki_types::{CertificateDer, pem::PemObject};
    match CertificateDer::from_pem_slice(pem.as_bytes()) {
        Ok(der) => ([(header::CONTENT_TYPE, "application/x-x509-ca-cert"), (header::CONTENT_DISPOSITION, "attachment; filename=\"demido-authority.crt\"")], der.to_vec()).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Demido's authority's certificate cannot be read.\n").into_response(),
    }
}

/// Where a one-use link lands: it is traded for a session cookie, then the UI opens.
async fn enter(State(app): State<App>, headers: HeaderMap, uri: axum::http::Uri, https: Option<axum::Extension<OverHttps>>, Query(q): Query<EnterQuery>) -> Response {
    let at = crate::auth::signed_in_at(host_of(&headers, &uri).unwrap_or(""), https.is_some());
    match app.auth.redeem(&q.code, &guest(&headers, &at)) {
        Some(session) => ([(header::SET_COOKIE, session_cookie(host_of(&headers, &uri), &session))], Redirect::to("/")).into_response(),
        None => (StatusCode::FORBIDDEN, "This link was already used, or is older than a minute. Run `demido open` again.\n").into_response(),
    }
}

/// Demido's approval tool, as an MCP server for one turn of Claude Code's (`--permission-prompt-tool`). The
/// token in the address is made for that turn and dies with it; it lets Claude Code ask the person, and
/// nothing else. A minimal server over MCP's HTTP transport: JSON answers, no stream.
async fn program_approve(State(app): State<App>, Path(token): Path<String>, Json(said): Json<Value>) -> Response {
    let Some(id) = said.get("id").cloned() else {
        // A notification (`notifications/initialized`): nothing to answer.
        return StatusCode::ACCEPTED.into_response();
    };
    let answer = |result: Value| Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response();
    match said["method"].as_str().unwrap_or_default() {
        "initialize" => answer(json!({
            "protocolVersion": said["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "demido", "version": VERSION },
        })),
        "ping" => answer(json!({})),
        "tools/list" => {
            let mut tools = vec![json!({
                "name": "approve",
                "description": "Asks the person, in Demido, whether a tool may be used.",
                "inputSchema": { "type": "object", "properties": { "tool_name": { "type": "string" }, "input": { "type": "object" }, "tool_use_id": { "type": "string" } }, "required": ["tool_name", "input"] },
            })];
            // Demido's own tools, for a program's turn (DECISIONS U40).
            tools.extend(app.chat.program_tools(Some(&token)));
            answer(json!({ "tools": tools }))
        }
        "tools/call" if said["params"]["name"] == "approve" => {
            let args = &said["params"]["arguments"];
            let (yes, why) = app.chat.program_approval(&token, args["tool_name"].as_str().unwrap_or("?"), args["input"].clone()).await;
            // Claude Code reads one text block: allow, or deny with the reason.
            let text = if yes { json!({ "behavior": "allow" }) } else { json!({ "behavior": "deny", "message": why }) };
            answer(json!({ "content": [{ "type": "text", "text": text.to_string() }] }))
        }
        "tools/call" => {
            let name = said["params"]["name"].as_str().unwrap_or_default().to_string();
            let (text, failed) = app.chat.program_tool(&token, &name, said["params"]["arguments"].clone()).await;
            answer(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
        }
        other => Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Demido's approval tool does not offer {other}.") } })).into_response(),
    }
}

/// The approval tool has no stream of its own to offer.
async fn program_approve_stream() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

// ───────── voice ─────────

/// What voice mode has and lacks: its files (downloaded on demand from their makers, about 790 MB), its voices,
/// and a download under way.
#[utoipa::path(get, path = "/api/v1/voice", tag = "voice", responses((status = 200, body = crate::voice::Status)))]
async fn voice_status(State(app): State<App>) -> Json<crate::voice::Status> {
    Json(app.voice.status())
}

/// Sets up the sandbox where the person can (Windows, DECISIONS T27): Windows asks for an administrator first,
/// on this computer's screen. Waits until it is done, and gives back the sandbox there is now.
#[utoipa::path(post, path = "/api/v1/sandbox/set-up", tag = "sessions", responses((status = 200, body = crate::sandbox::Sandbox), (status = 400, body = Problem)))]
async fn sandbox_set_up(State(app): State<App>) -> Result<Json<crate::sandbox::Sandbox>> {
    let sandbox = app.chat.sandbox();
    if !sandbox.can_set_up {
        return Err(Error::Invalid("This computer's sandbox is not set up from Demido.".into()));
    }
    let made = tokio::task::spawn_blocking(move || sandbox.set_up()).await.map_err(|e| Error::Other(e.to_string()))?.map_err(Error::Invalid)?;
    app.chat.set_sandbox(made.clone());
    let _ = app.events.append("sandbox.set_up", None, json!({ "kind": made.kind }));
    Ok(Json(made))
}

#[derive(Deserialize, ToSchema)]
pub struct VoiceDownload {
    /// Whisper turbo too (about 1 GB), for when Parakeet hears nothing.
    #[serde(default)]
    pub whisper: bool,
}

/// Downloads what voice mode lacks, from its makers, each file checked against the sum they publish. Returns at
/// once; `/voice` shows how far it has got, and the log says when it is done (`voice.downloaded`).
#[utoipa::path(post, path = "/api/v1/voice/download", tag = "voice", request_body = VoiceDownload, responses((status = 202, body = crate::voice::Status), (status = 409, body = Problem)))]
async fn voice_download(State(app): State<App>, Json(body): Json<VoiceDownload>) -> Result<(StatusCode, Json<crate::voice::Status>)> {
    app.voice.begin_download(body.whisper)?;
    Ok((StatusCode::ACCEPTED, Json(app.voice.status())))
}

/// A voice's own recording, to hear it before choosing it: donated to Kyutai for this use, CC0.
#[utoipa::path(get, path = "/api/v1/voice/voices/{id}", tag = "voice", params(("id" = String, Path, description = "The voice's id")), responses((status = 200, description = "The recording, as WAV"), (status = 404, body = Problem)))]
async fn voice_sample(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
    let path = app.voice.voice_path(&id).filter(|p| p.is_file()).ok_or_else(|| Error::NotFound(format!("The voice {id} is not downloaded.")))?;
    let bytes = tokio::fs::read(path).await?;
    Ok(([(header::CONTENT_TYPE, "audio/wav"), (header::CACHE_CONTROL, "max-age=86400")], bytes).into_response())
}

/// What `/voice/read/ready` is asked with.
#[derive(Deserialize, utoipa::IntoParams)]
pub struct VoiceReady {
    /// The voice the answer will be read in, by its id. Left out: the first.
    pub voice: Option<String>,
}

/// Gets reading aloud ready before the speaker is pressed (DECISIONS V15): the window asks when the pointer comes
/// over a speaker. A speaking engine is started, or the one ready is kept a while longer; a press then needs no wait
/// for it. Returns at once; `ready` is false when voice's files are not all there.
#[utoipa::path(post, path = "/api/v1/voice/read/ready", tag = "voice", params(VoiceReady), responses((status = 200, description = "Whether a speaking engine is ready or getting ready")))]
async fn voice_read_ready(State(app): State<App>, Query(q): Query<VoiceReady>) -> Json<Value> {
    Json(json!({ "ready": crate::voice::talk::get_ready(&app.voice, q.voice.as_deref()) }))
}

/// A spoken conversation, over a WebSocket (`voice::talk` says what goes each way).
/// The voice a session speaks in: its character's, when it has one with a voice (DECISIONS E7).
fn character_voice(app: &App, session: &str) -> Option<String> {
    let character = app.sessions.get(session).ok()?.character_id?;
    app.characters.get(&character).ok()?.voice
}

async fn voice_talk(State(app): State<App>, Extension(who): Extension<LetIn>, Query(mut opened): Query<crate::voice::talk::Opened>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    // A talk begun with a character is a new session set to it (E7), or none at all: without it, nobody is there to talk to.
    let mut refused = None;
    if opened.session.is_none()
        && let Some(character) = opened.character.as_deref()
    {
        match crate::voice::talk::begin_with(&app.chat, &app.sessions, &app.characters, character, opened.model.as_deref()).await {
            Ok(session) => opened.session = Some(session),
            Err(why) => refused = Some(why),
        }
    }
    if let Some(voice) = opened.session.as_deref().and_then(|s| character_voice(&app, s)) {
        opened.voice = Some(voice);
    }
    opened.window = who.window_named(opened.window.as_deref());
    if let (Some(window), LetIn::Browser(sessions)) = (&opened.window, &who) {
        app.desk.is_in(window, sessions);
        app.desk.used(window);
    }
    let (voice, chat, sessions, events) = (app.voice.clone(), app.chat.clone(), app.sessions.clone(), app.events.clone());
    upgrade.on_upgrade(async move |socket| match refused {
        Some(why) => crate::voice::talk::refuse(socket, why).await,
        None => _ = who.for_as_long(app, crate::voice::talk::run(socket, voice, chat, sessions, events, opened)).await,
    })
}

/// Reads one answer aloud with voice mode's voice (DECISIONS V11), over a WebSocket: the sound comes as binary
/// messages, a sentence at a time; `{"type":"stop"}` stops it.
async fn voice_read(State(app): State<App>, Extension(who): Extension<LetIn>, Query(mut opened): Query<crate::voice::talk::ReadOpened>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    // An answer of a session with a character is read in its voice (E7).
    if let Some(voice) = opened.message.as_deref().and_then(|m| app.sessions.message(m).ok()).and_then(|m| character_voice(&app, &m.session_id)) {
        opened.voice = Some(voice);
    }
    let (voice, sessions, events) = (app.voice.clone(), app.sessions.clone(), app.events.clone());
    upgrade.on_upgrade(async move |socket| {
        if !who.for_as_long(app, crate::voice::talk::read_aloud(socket, voice.clone(), sessions, events, opened)).await {
            // Cut short, it did not say that its speaker is back, and each read after it would wait a moment for it.
            let _ = voice.speakers_out.try_update(Relaxed, Relaxed, |n| n.checked_sub(1));
        }
    })
}

/// A session's browser in the window, over a WebSocket (DECISIONS Z12): the tab in front as it is drawn, and the
/// person's mouse, keys, addresses and tabs.
async fn session_browser_live(State(app): State<App>, Extension(who): Extension<LetIn>, Path(id): Path<String>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    if let Err(e) = app.sessions.get(&id) {
        return e.into_response();
    }
    let browser = app.browser.clone();
    upgrade.on_upgrade(async move |socket| {
        who.for_as_long(app, crate::browser::live::serve(socket, browser, id, false)).await;
    })
}

/// Dictation into the message box with voice mode's ears (DECISIONS V11), over a WebSocket: the microphone's sound
/// in, each finished sentence out as `heard`. Nothing is said in a session by it.
async fn voice_dictate(State(app): State<App>, Extension(who): Extension<LetIn>, Query(opened): Query<crate::voice::talk::ReadOpened>, upgrade: axum::extract::ws::WebSocketUpgrade) -> Response {
    let (voice, events, chat) = (app.voice.clone(), app.events.clone(), app.chat.clone());
    upgrade.on_upgrade(async move |socket| {
        who.for_as_long(app, crate::voice::talk::dictate(socket, voice, events, chat, opened)).await;
    })
}

/// What dictation heard, tidied (DECISIONS V16, V17): by Demido's rules, and by a model on this computer when asked.
#[derive(Debug, Deserialize, ToSchema)]
pub struct TidyAsk {
    text: String,
    /// The session whose model may tidy it.
    #[serde(default)]
    session: Option<String>,
    /// A model on this computer, loaded if it must be (for trials and the window's try).
    #[serde(default)]
    model: Option<String>,
    /// Also by a model; left out: as the setting `voice.tidy` says.
    #[serde(default)]
    with_model: Option<bool>,
}

#[utoipa::path(post, path = "/api/v1/voice/tidy", tag = "voice", request_body = TidyAsk, responses((status = 200, body = crate::voice::tidy::Tidied)))]
async fn voice_tidy(State(app): State<App>, Json(ask): Json<TidyAsk>) -> Result<Json<crate::voice::tidy::Tidied>> {
    let with_model = ask.with_model.unwrap_or_else(|| app.chat.dictation_tidied() == "model");
    Ok(Json(app.chat.tidy_dictation(&ask.text, ask.session.as_deref(), ask.model.as_deref(), with_model).await))
}

// ───────── schedules ─────────

/// A sentence, to be read as a schedule.
#[derive(Deserialize, ToSchema)]
pub struct Sentence {
    /// "Give me my email report every morning at 7".
    pub text: String,
}

/// What a sentence is read as, before anything is kept ("Understood as …"): what to do, when, and for a
/// monitor what it watches for. Read by code, not by a model. Nothing is made.
#[utoipa::path(post, path = "/api/v1/schedules/understand", tag = "schedules", request_body = Sentence, responses((status = 200, body = crate::schedules::Understood)))]
async fn schedule_understand(State(app): State<App>, Json(body): Json<Sentence>) -> Json<crate::schedules::Understood> {
    let mut read = crate::schedules::when::understand(&body.text, now_ms(), &app.scheduler.schedules().tz());
    read.gives = app.chat.has_news_of(read.gives);
    Json(read)
}

/// Every schedule, the next due first.
#[utoipa::path(get, path = "/api/v1/schedules", tag = "schedules", responses((status = 200, body = Vec<crate::schedules::Schedule>)))]
async fn schedules_list(State(app): State<App>) -> Result<Json<Vec<crate::schedules::Schedule>>> {
    Ok(Json(app.scheduler.schedules().list()?))
}

/// Makes a schedule, and the session of its own its runs are in. It always runs autonomously, with every
/// tool (DECISIONS J2). Not more often than every 15 minutes, and never by a program such as Claude Code.
#[utoipa::path(post, path = "/api/v1/schedules", tag = "schedules", request_body = crate::schedules::New, responses((status = 200, body = crate::schedules::Schedule), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn schedule_new(State(app): State<App>, Json(body): Json<crate::schedules::New>) -> Result<Json<crate::schedules::Schedule>> {
    Ok(Json(app.scheduler.make(&body).await?))
}

/// A schedule, with its runs, the last first.
#[derive(Serialize, ToSchema)]
pub struct ScheduleWithRuns {
    pub schedule: crate::schedules::Schedule,
    pub runs: Vec<crate::schedules::Run>,
    /// There are more runs before these: `/schedules/{id}/runs` gives them.
    pub more: bool,
    /// It is running now.
    pub running: bool,
}

#[utoipa::path(get, path = "/api/v1/schedules/{id}", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), responses((status = 200, body = ScheduleWithRuns), (status = 404, body = Problem)))]
async fn schedule_get(State(app): State<App>, Path(id): Path<String>) -> Result<Json<ScheduleWithRuns>> {
    let schedule = app.scheduler.schedules().get(&id)?;
    let (runs, more) = app.scheduler.schedules().runs_before(&id, None, schedules::RUNS)?;
    Ok(Json(ScheduleWithRuns { running: app.scheduler.is_running(&id), schedule, runs, more }))
}

/// Changes what a schedule does, when, until when, its limit, what it is given and what is told of it, or pauses it and
/// turns it on again. Turned on, or given a new time, it is due at the next moment its rule gives.
#[utoipa::path(patch, path = "/api/v1/schedules/{id}", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), request_body = crate::schedules::Change, responses((status = 200, body = crate::schedules::Schedule), (status = 404, body = Problem), (status = 422, body = Problem)))]
async fn schedule_change(State(app): State<App>, Path(id): Path<String>, Json(body): Json<crate::schedules::Change>) -> Result<Json<crate::schedules::Schedule>> {
    let changed = app.scheduler.schedules().change(&id, &body)?;
    app.events.append("schedule.changed", Some(&id), json!({ "state": changed.state, "when": changed.when_said, "what": changed.what }))?;
    Ok(Json(changed))
}

/// Deletes a schedule: it runs no more. For 30 days it can be brought back with its runs (`/schedules/{id}/restore`). Its
/// session stays, with everything its runs wrote in it.
#[utoipa::path(delete, path = "/api/v1/schedules/{id}", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), responses((status = 200, body = crate::schedules::Schedule), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn schedule_delete(State(app): State<App>, Path(id): Path<String>) -> Result<Json<crate::schedules::Schedule>> {
    if app.scheduler.is_running(&id) {
        return Err(Error::Busy("This schedule is running. Wait for the run to end, or stop its answer in its session.".into()));
    }
    let gone = app.scheduler.schedules().delete(&id)?;
    app.events.append("schedule.deleted", Some(&id), json!({ "what": gone.what, "session": gone.session_id }))?;
    Ok(Json(gone))
}

/// Runs a schedule now, as the person asked: its next time does not move. Returns at once; the run's end
/// is in the log (`schedule.ran`) and in the schedule's session.
#[utoipa::path(post, path = "/api/v1/schedules/{id}/run", tag = "schedules", params(("id" = String, Path, description = "The schedule's id")), responses((status = 202, body = crate::schedules::Schedule), (status = 404, body = Problem), (status = 409, body = Problem)))]
async fn schedule_run(State(app): State<App>, Path(id): Path<String>) -> Result<(StatusCode, Json<crate::schedules::Schedule>)> {
    let schedule = app.scheduler.schedules().get(&id)?;
    if app.scheduler.is_running(&id) {
        return Err(Error::Busy("This schedule is running already.".into()));
    }
    let scheduler = app.scheduler.clone();
    tokio::spawn(async move {
        if let Err(e) = scheduler.run(&id, true).await {
            tracing::warn!("A run of the schedule {id} could not be made: {e}");
        }
    });
    Ok((StatusCode::ACCEPTED, Json(schedule)))
}

async fn ui_file(State(app): State<App>, req: Request) -> Response {
    let path = req.uri().path();
    if path.starts_with("/api/") {
        return problem(StatusCode::NOT_FOUND, "not_found", format!("There is nothing at {path}. The API is described at /api/v1/openapi.json."));
    }
    let has = req.headers().get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok());
    // Demido's own window, without any change (DECISIONS I21): the way back, whatever a change did. The same files;
    // the window itself leaves the changes out at this address.
    if path == "/demido" {
        return axum::response::Redirect::permanent("/demido/").into_response();
    }
    if let Some(rest) = path.strip_prefix("/demido/") {
        return app.ui.serve(rest, has).await;
    }
    app.ui.serve(path, has).await
}

#[derive(OpenApi)]
#[openapi(
    info(title = "Demido Studio", description = "One API for every client: the window, a browser, the command line, your own programs. Send the key as `Authorization: Bearer <key>`. An error is always `{ error: { code, message } }`."),
    paths(health, desk::desk_now, desk::desk_used, desk::desk_gone, desk::desk_answered, desk::notices_now, desk::notices_change, search_all::search_all, server_stop, server_restart, updates_now, updates_check, updates_install, updates_back, sign_in_here, sign_in_passkey_start, sign_in_passkey_finish, sign_in_password, pair, unpair, security, passkey_start, passkey_finish, passkey_forget, password_set, password_forget, code_start, code_finish, code_forget, pairing_code, device_forget, browser_sign_out, browsers_sign_out, system, appearance, runtime_status, runtime_available, runtime_install, runtime_stop, runtime_check, runtime_remove, models_list, models_folders, models_folders_set, model_load, model_unload, model_delete, model_context, model_setup, model_settings, model_settings_set, model_settings_reset, model_trial, model_trial_stop, model_trials, model_sight, model_sight_lend, model_sight_decline, model_sight_take_away, model_sight_trial, pictures_seers, charts::chart_draw, setup::setup_plan, setup::setup_start, sessions_list, sessions_search, session_groups, session_group_new, session_group_change, session_group_delete, sessions_naming, sessions_naming_start, sessions_naming_stop, session_name, session_new, session_get, session_change, session_delete, session_say, session_say_again, session_pin, session_task_again, session_stop, session_queue, session_queued_now, session_unqueue, desktop_layout, desktop_layout_keep, themes_list, theme_get, theme_add, theme_audit, theme_remove, window::window_now, window::window_file, window::window_changes, window::window_change_diff, window::window_change_undo, window::window_change_again, window::window_change_failed, window::window_change_forget, window::window_change_review, window::window_use, window::window_open, apps::apps_list, apps::app_check, apps::app_review, apps::app_add, apps::app_get, apps::app_change, apps::app_remove, apps::app_page, apps::app_versions, apps::app_version_use, apps::app_data_keys, apps::app_data_get, apps::app_data_set, apps::app_data_remove, apps::app_ask, apps::app_fetch, wallpaper::wallpaper_list, wallpaper::wallpaper_system_picture, wallpaper::wallpaper_picture, wallpaper::wallpaper_picture_add, wallpaper::wallpaper_picture_from_place, wallpaper::wallpaper_picture_remove, places::places_list, places::place_add, places::vault_new, places::vault_import, places::place_change, places::place_forget, places::place_step, files::place_files, files::place_file, files::place_file_save, files::place_file_compare, files::place_file_new, files::place_folder_new, files::place_file_upload, files::place_file_delete, files::place_files_deleted, files::place_file_put_back, files::place_file_move, files::place_file_about, files::place_file_small, files::place_files_search, files::place_files_there, files::place_file_open, files::place_archive, files::place_archive_unpack, files::place_files_let_go, files::place_file_let_go, files::files_bring, files::files_delete, files::files_undo, files::files_pack, files::files_packed, files::files_work, files::files_work_stop, places::notes_list, places::note_shown, places::notes_graph, places::notes_tags, places::notes_search, places::note_resolve, session_answer_now, session_servers, session_server_output, session_server_stop, session_compact, session_permission, session_plan, session_picture_new, session_picture, session_undo, message_made, message_made_undo, session_output, session_diff, session_files, session_file_new, session_file_rename, session_file_delete, session_files_deleted, session_file_put_back, session_file, session_file_save, session_file_compare, session_artifacts, session_artifact_keep, session_artifact, session_artifact_version, session_artifact_file, session_artifact_into_folder, hub_search, hub_model, hub_download, hub_downloads, hub_stop, hub_token, hub_token_set, hub_token_remove, search_keys, search_key_set, search_key_remove, tools_installed, tools_check, tools_install, tools_remove, tools_edit, tools_latest, tools_update, tools_look, tools_update_look, tools_lists, tools_list_add, tools_list_remove, tools_listed_look, tools_listed_install, tools::mcp_servers, tools::mcp_server_add, tools::mcp_server_set, tools::mcp_server_remove, tools::mcp_server_look, tools::mcp_server_agree, tools::mcp_server_use, tools::mcp_server_stop, tools::mcp_server_sign_in, tools::mcp_server_sign_out, tools::sign_in_answer, tools::off, tools::off_set, tools::skills, tools::skills_check, tools::skill_add, tools::skill_file, tools::skill_remove, tools::registry, markets_symbols, markets_search, markets_live, markets_look, markets_candles_older, markets_stocks, markets_stocks_key, markets_stocks_key_remove, markets_candles, markets_built_in, markets_pine_run, markets_pine_write, markets_scripts, markets_script_keep, markets_script_forget, markets_histories, markets_history_download, markets_history_csv, markets_history_forget, markets_alerts, markets_alert_add, markets_alert_change, markets_alert_remove, markets_layouts, markets_layout_keep, markets_layout_forget, agents_roster, agents_trial, characters_list, character_new, character_change, character_delete, character_picture, character_picture_set, character_picture_remove, character_file, character_import, bots_list, bot_add, bot_remove, bot_connect, bot_messages, linked_list, linked_add, linked_answer, linked_remove, linked_secret_start, linked_secret_accept, linked_secret_close, linked_secret_timer, linked_calls, linked_call, linked_call_dh, linked_call_config, linked_call_seen, linked_call_act, linked_call_mute, linked_call_camera, linked_chats, linked_all_read, linked_connect, linked_lines, linked_topics, linked_members, linked_open_direct, linked_comments, linked_comment, linked_gif_search, linked_tenor, linked_sticker_store, linked_sticker_set_add, linked_sticker_fave, linked_gif_save, linked_emoji, linked_emoji_sets, linked_send, linked_upload, linked_file, linked_picture, linked_react, linked_edit, linked_delete, linked_read, linked_typing, linked_chat_change, linked_servers, linked_friends, linked_befriend, linked_server_change, linked_server_read, linked_posts, linked_post_new, linked_thread_new, linked_thread_join, linked_own_emoji, linked_people, linked_find, linked_readers, linked_stays, linked_unread_from, linked_group_asked, linked_group_let_in, linked_invite, linked_person, linked_search, linked_change, linked_thumb, linked_forward, linked_pin, linked_star, linked_vote, linked_press, linked_pinned, linked_clear, linked_block, linked_presence, linked_new_chat, linked_contacts, linked_folders, linked_stickers, linked_sticker_set, linked_sticker_file, linked_gifs, linked_starred, linked_stories, linked_story_post, linked_story_delete, linked_story_viewers, linked_story_file, linked_story_seen, linked_story_reply, linked_group_new, linked_group_change, linked_group_link, linked_profile, linked_profile_change, linked_privacy, linked_privacy_change, linked_schedule, linked_scheduled, linked_all_scheduled, linked_unschedule, linked_scheduled_now, email::email_accounts, email::email_account_add, email::email_servers, email::email_account_change, email::email_account_remove, email::email_messages, email::email_message, email::email_layout, email::email_source, email::email_unsubscribe, email::email_conversation, email::email_snoozed, email::email_send, email::email_outbox, email::email_out_send, email::email_out_back, email::email_out_went, email::email_folders, email::email_folder_make, email::email_folder_rename, email::email_folder_delete, email::email_folder_empty, email::email_folder_read, email::email_search, email::email_chosen_flags, email::email_chosen_move, email::email_moved_back, email::email_chosen_delete, email::email_chosen_labels, email::email_chosen_snooze, email::email_help, email::email_ask, email::email_file, email::email_drafts, email::email_draft_keep, email::email_draft_forget, email::email_draft_files, email::email_people, email::email_person_keep, email::email_person_forget, email::email_person_treat, email::email_people_out, email::email_people_in, email::email_rules, email::email_rule_keep, email::email_rule_forget, email::email_rule_now, email::email_away, email::email_away_set, ask_about, browser_status, browser_latest, browser_install, browser_stop, browser_remove, browser_profiles, browser_profile_add, browser_profile_remove, browser_profile_change, browser::bookmarks_list, browser::bookmark_add, browser::bookmark_change, browser::bookmark_remove, browser::bookmarks_file, browser::bookmarks_bring_in, browser::history_list, browser::history_forget, browser::taken_over, browser::icon, browser::page_pdf, browser::page_picture, browser::site, browser::site_clear, browser::page_log, browser::page_log_console, session_browser_profile, session_browser_profile_set, browser_tabs, browser_place_front, browser_place_tab_new, browser_place_tab_close, browser_place_upload, browser_downloads, browser_download_file, browser_download_forget, browser_downloads_let, session_browser_close, session_browser_picture, vault_get, account_add, account_change, account_key, account_remove, providers_list, provider_models, provider_choose, provider_account, own_servers::own_servers_list, own_servers::own_server_add, own_servers::own_server_where, own_servers::own_server_change, own_servers::own_server_remove, own_servers::own_server_look, own_servers::own_server_model, program_download, program_remove, program_stop, program_latest, program_sign_in, opencode_integrations, opencode_key, opencode_oauth, opencode_oauth_state, opencode_oauth_complete, opencode_oauth_cancel, opencode_remove, voice_status, voice_download, voice::voice_download_stop, voice::voice_remove, voice_sample, voice_read_ready, voice_tidy, sandbox_set_up, schedule_understand, schedules_list, schedule_new, schedule_get, schedule_change, schedule_delete, schedule_run, schedules::schedule_runs, schedules::schedule_skip, schedules::schedule_unskip, schedules::schedules_deleted, schedules::schedule_restore, vault_unlock, vault_lock, vault_passphrase_set, vault_passphrase_remove, vault_systemd_on, vault_systemd_off, usage, provider_limit_set, settings_list, setting_get, setting_set, setting_reset, events_list, events_stream, news::events_socket, link_new),
    tags((name = "server", description = "Is it there, and letting a browser in"), (name = "system", description = "This computer"), (name = "runtime", description = "The program that runs models: what is installed, what is offered, installing it"), (name = "models", description = "The models on this computer: loading and unloading them"), (name = "providers", description = "Models elsewhere: the keys Demido keeps for them, choosing them, and what they cost"), (name = "sessions", description = "Conversations with a model: what was said, saying something, stopping an answer"), (name = "voice", description = "Voice mode: its files, downloaded on demand, and spoken conversations"), (name = "tools", description = "Tools other people write: packages of a WebAssembly component, checked against their publisher's signature, run with only what they ask for"), (name = "markets", description = "Prices from public feeds, indicators worked out here, and a Pine-compatible engine of Demido's own. Nothing places an order"), (name = "bots", description = "Bots for Telegram and Discord: the person talks to Demido from the chat app, and only they are answered"), (name = "linked", description = "The person's own WhatsApp, Telegram and Discord accounts: their chats, read and sent from in the window"), (name = "email", description = "The person's own mail accounts: reading by IMAP, which marks nothing, and sending by SMTP"), (name = "browser", description = "Demido's browser, which a model drives: its copy, downloaded on demand, and the pages open in it"), (name = "schedules", description = "Work done with nobody there: schedules and monitors, each a session of its own, and their runs"), (name = "files", description = "Files and vaults: the folders the person added, the vaults (read as Obsidian's), and what is in them"), (name = "apps", description = "Apps a model makes when asked, or the person adds from a file: pages in a frame of their own, with what the person grants them"), (name = "window", description = "Changes to Demido's window that a model makes while it runs, when the person asks: what the window uses, undoing and using again"), (name = "settings", description = "Every setting"), (name = "events", description = "The log of what happened"))
)]
struct Doc;

fn document() -> utoipa::openapi::OpenApi {
    let mut doc = Doc::openapi();
    doc.merge(models::Doc::openapi());
    doc.merge(given::Doc::openapi());
    doc.info.version = VERSION.into();
    doc
}

/// The API's own description, generated from the code. Needs no key.
async fn openapi() -> Json<utoipa::openapi::OpenApi> {
    Json(document())
}

pub fn router(app: App) -> Router {
    // A window of a browser that was signed out is no window any more (F40, I42).
    let auth = app.auth.clone();
    app.desk.asks_who_is_signed_in(move |sessions| auth.any_in(sessions));
    let api = Router::new()
        .route("/health", get(health))
        .route("/openapi.json", get(openapi))
        .route("/system", get(system))
        .route("/system/appearance", get(appearance))
        .route("/setup", get(setup::setup_plan).post(setup::setup_start))
        .route("/runtime", get(runtime_status))
        .route("/runtime/available", get(runtime_available))
        .route("/runtime/install", post(runtime_install).delete(runtime_stop))
        .route("/runtime/installed/{id}", axum::routing::delete(runtime_remove))
        .route("/runtime/installed/{id}/check", post(runtime_check))
        .route("/models", get(models_list))
        .route("/models/folders", get(models_folders).put(models_folders_set))
        .route("/models/{id}", axum::routing::delete(model_delete))
        .route("/models/{id}/load", post(model_load))
        .route("/models/{id}/context", axum::routing::put(model_context))
        .route("/models/{id}/setup", axum::routing::put(model_setup))
        .route("/models/{id}/settings", get(model_settings).put(model_settings_set).delete(model_settings_reset))
        .route("/models/trials", get(model_trials))
        .route("/models/{id}/trial", post(model_trial).delete(model_trial_stop))
        .route("/models/{id}/sight", get(model_sight).post(model_sight_lend).delete(model_sight_decline))
        .route("/models/{id}/sight/trial", post(model_sight_trial))
        .route("/models/{id}/sight/part", axum::routing::delete(model_sight_take_away))
        .route("/pictures/seers", get(pictures_seers))
        .route("/hub/models", get(hub_search))
        .route("/hub/models/{owner}/{name}", get(hub_model))
        .route("/hub/downloads", get(hub_downloads).post(hub_download))
        .route("/hub/downloads/{id}", axum::routing::delete(hub_stop).put(models::hub_download_change))
        .merge(models::routes())
        .merge(given::routes())
        .route("/hub/token", get(hub_token).put(hub_token_set).delete(hub_token_remove))
        .route("/search/keys", get(search_keys))
        .route("/tools/installed", get(tools_installed))
        // A package is up to 20 MB, sent in base64.
        .route("/tools/check", post(tools_check).layer(axum::extract::DefaultBodyLimit::max(30_000_000)))
        .route("/tools/install", post(tools_install).layer(axum::extract::DefaultBodyLimit::max(30_000_000)))
        .route("/tools/installed/{name}", axum::routing::delete(tools_remove))
        .route("/tools/installed/{name}/guidance", axum::routing::put(tools_edit))
        .route("/tools/installed/{name}/latest", get(tools_latest))
        .route("/tools/installed/{name}/update", post(tools_update))
        .route("/tools/installed/{name}/look", post(tools_update_look))
        .route("/tools/look", post(tools_look).layer(axum::extract::DefaultBodyLimit::max(30_000_000)))
        .route("/tools/lists", get(tools_lists).post(tools_list_add).delete(tools_list_remove))
        .route("/tools/listed/look", post(tools_listed_look))
        .route("/tools/listed/install", post(tools_listed_install))
        .merge(tools::routes())
        .route("/markets/symbols", get(markets_symbols))
        .route("/markets/search", get(markets_search))
        .route("/markets/stocks", get(markets_stocks))
        .route("/markets/stocks/key", axum::routing::put(markets_stocks_key).delete(markets_stocks_key_remove))
        .route("/markets/live", get(markets_live).put(markets_look))
        .route("/markets/candles", get(markets_candles))
        .route("/markets/candles/older", get(markets_candles_older))
        .route("/markets/built-in", get(markets_built_in))
        .route("/markets/pine/run", post(markets_pine_run))
        .route("/markets/pine/write", post(markets_pine_write))
        .route("/markets/scripts", get(markets_scripts).put(markets_script_keep))
        .route("/markets/scripts/{id}", axum::routing::delete(markets_script_forget))
        .route("/markets/history", get(markets_histories).post(markets_history_download).delete(markets_history_forget))
        .route("/markets/history/csv", get(markets_history_csv))
        .route("/markets/alerts", get(markets_alerts).post(markets_alert_add))
        .route("/markets/alerts/{id}", axum::routing::patch(markets_alert_change).delete(markets_alert_remove))
        .route("/markets/layouts", get(markets_layouts).put(markets_layout_keep))
        .route("/markets/layouts/{id}", axum::routing::delete(markets_layout_forget))
        .route("/agents/roster", get(agents_roster))
        .route("/charts", post(charts::chart_draw))
        .route("/agents/trial", post(agents_trial))
        .route("/characters", get(characters_list).post(character_new))
        .route("/characters/{id}", axum::routing::put(character_change).delete(character_delete))
        .route(
            "/characters/{id}/picture",
            get(character_picture).put(character_picture_set).delete(character_picture_remove).layer(axum::extract::DefaultBodyLimit::max(crate::characters::LARGEST_PICTURE + 1024)),
        )
        .route("/characters/{id}/file", get(character_file))
        .route("/characters/import", post(character_import).layer(axum::extract::DefaultBodyLimit::max(crate::characters::card::LARGEST_FILE + 1024)))
        .route("/bots", get(bots_list).post(bot_add))
        .route("/bots/{id}", axum::routing::delete(bot_remove))
        .route("/bots/{id}/connect", post(bot_connect))
        .route("/bots/{id}/messages", get(bot_messages))
        .route("/linked", get(linked_list).post(linked_add))
        .route("/linked/{id}", axum::routing::delete(linked_remove).patch(linked_change))
        .route("/linked/{id}/uploads", post(linked_upload).layer(axum::extract::DefaultBodyLimit::max(crate::linked::more::MOST_SENT + 1024)))
        .route("/linked/{id}/pictures/{who}", get(linked_picture))
        .route("/linked/{id}/people/{who}", get(linked_person))
        .route("/linked/{id}/search", get(linked_search))
        .route("/linked/{id}/chats/{chat}", axum::routing::patch(linked_chat_change))
        .route("/linked/{id}/chats/{chat}/read", post(linked_read))
        .route("/linked/{id}/servers", get(linked_servers))
        .route("/linked/{id}/friends", get(linked_friends))
        .route("/linked/{id}/friends/{who}", axum::routing::put(linked_befriend))
        .route("/linked/{id}/servers/{server}", axum::routing::patch(linked_server_change))
        .route("/linked/{id}/servers/{server}/read", post(linked_server_read))
        .route("/linked/{id}/chats/{chat}/posts", get(linked_posts).post(linked_post_new))
        .route("/linked/{id}/chats/{chat}/threads", post(linked_thread_new))
        .route("/linked/{id}/chats/{chat}/joined", axum::routing::put(linked_thread_join))
        .route("/linked/{id}/chats/{chat}/people", get(linked_people))
        .route("/linked/{id}/chats/{chat}/find", get(linked_find))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/readers", get(linked_readers))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/stays", axum::routing::put(linked_stays))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/unread", post(linked_unread_from))
        .route("/linked/{id}/emoji/{emoji}/file", get(linked_own_emoji))
        .route("/linked/{id}/groups/{chat}/requests", get(linked_group_asked).post(linked_group_let_in))
        .route("/linked/{id}/invite", post(linked_invite))
        .route("/linked/{id}/chats/{chat}/typing", post(linked_typing))
        .route("/linked/{id}/chats/{chat}/messages/{msg}", axum::routing::patch(linked_edit).delete(linked_delete))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/file", get(linked_file))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/react", post(linked_react))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/thumb", get(linked_thumb))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/forward", post(linked_forward))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/pin", post(linked_pin))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/star", post(linked_star))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/vote", post(linked_vote))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/press", post(linked_press))
        .route("/linked/{id}/chats/{chat}/pinned", get(linked_pinned))
        .route("/linked/{id}/chats/{chat}/clear", post(linked_clear))
        .route("/linked/{id}/people/{who}/block", post(linked_block))
        .route("/linked/{id}/presence/{who}", get(linked_presence))
        .route("/linked/{id}/contacts", get(linked_contacts))
        .route("/linked/{id}/folders", get(linked_folders))
        .route("/linked/{id}/stickers", get(linked_stickers))
        .route("/linked/{id}/stickers/sets/{set}", get(linked_sticker_set).put(linked_sticker_set_add))
        .route("/linked/{id}/stickers/store", get(linked_sticker_store))
        .route("/linked/{id}/stickers/faved", axum::routing::put(linked_sticker_fave))
        .route("/linked/{id}/gifs/saved", axum::routing::put(linked_gif_save))
        .route("/linked/{id}/emoji", get(linked_emoji))
        .route("/linked/{id}/emoji/sets", get(linked_emoji_sets))
        .route("/linked/{id}/gifs/search", get(linked_gif_search))
        .route("/linked/calls", get(linked_calls))
        .route("/linked/{id}/secret", post(linked_secret_start))
        .route("/linked/{id}/chats/{chat}/secret/accept", post(linked_secret_accept))
        .route("/linked/{id}/chats/{chat}/secret/close", post(linked_secret_close))
        .route("/linked/{id}/chats/{chat}/secret/timer", axum::routing::put(linked_secret_timer))
        .route("/linked/{id}/chats/{chat}/call", post(linked_call))
        .route("/linked/{id}/calls/dh", get(linked_call_dh))
        .route("/linked/{id}/calls/config", get(linked_call_config))
        .route("/linked/{id}/calls/{call}/seen", axum::routing::put(linked_call_seen))
        .route("/linked/{id}/calls/{call}/signaling", get(linked_call_signaling))
        .route("/linked/{id}/calls/{call}/mute", axum::routing::put(linked_call_mute))
        .route("/linked/{id}/calls/{call}/voice", get(linked_call_voice))
        .route("/linked/{id}/calls/{call}/video", get(linked_call_pictures))
        .route("/linked/{id}/calls/{call}/camera", axum::routing::put(linked_call_camera))
        .route("/linked/{id}/calls/{call}/{what}", post(linked_call_act))
        .route("/linked/{id}/gifs/tenor", get(linked_tenor))
        .route("/linked/{id}/stickers/{doc}/file", get(linked_sticker_file))
        .route("/linked/{id}/gifs", get(linked_gifs))
        .route("/linked/{id}/starred", get(linked_starred))
        .route("/linked/{id}/scheduled", get(linked_all_scheduled))
        .route("/linked/{id}/stories", get(linked_stories).post(linked_story_post))
        .route("/linked/{id}/stories/{story}", axum::routing::delete(linked_story_delete))
        .route("/linked/{id}/stories/{story}/viewers", get(linked_story_viewers))
        .route("/linked/{id}/stories/{who}/{story}/file", get(linked_story_file))
        .route("/linked/{id}/stories/{who}/{story}/seen", post(linked_story_seen))
        .route("/linked/{id}/stories/{who}/{story}/reply", post(linked_story_reply))
        .route("/linked/{id}/groups", post(linked_group_new))
        .route("/linked/{id}/groups/{chat}", axum::routing::patch(linked_group_change))
        .route("/linked/{id}/groups/{chat}/link", get(linked_group_link))
        .route("/linked/{id}/profile", get(linked_profile).patch(linked_profile_change))
        .route("/linked/{id}/privacy", get(linked_privacy))
        .route("/linked/{id}/privacy/{key}", axum::routing::put(linked_privacy_change))
        .route("/linked/{id}/chats/{chat}/schedule", post(linked_schedule))
        .route("/linked/{id}/chats/{chat}/scheduled", get(linked_scheduled))
        .route("/linked/{id}/chats/{chat}/scheduled/{sid}", axum::routing::delete(linked_unschedule))
        .route("/linked/{id}/chats/{chat}/scheduled/{sid}/send", post(linked_scheduled_now))
        .route("/linked/{id}/answer", post(linked_answer))
        .route("/linked/{id}/chats", get(linked_chats).post(linked_new_chat))
        .route("/linked/{id}/read", post(linked_all_read))
        .route("/linked/{id}/connect", post(linked_connect))
        .route("/linked/{id}/chats/{chat}/messages", get(linked_lines))
        .route("/linked/{id}/chats/{chat}/topics", get(linked_topics))
        .route("/linked/{id}/chats/{chat}/members", get(linked_members))
        .route("/linked/{id}/people/{who}/direct", post(linked_open_direct))
        .route("/linked/{id}/chats/{chat}/messages/{msg}/comments", get(linked_comments).post(linked_comment))
        .route("/linked/{id}/chats/{chat}/send", post(linked_send))
        .merge(email::routes())
        .route("/ask", post(ask_about))
        .route("/browser", get(browser_status).post(browser_install).delete(browser_remove))
        .route("/browser/profiles", get(browser_profiles).post(browser_profile_add))
        .route("/browser/profiles/{id}", axum::routing::patch(browser_profile_change).delete(browser_profile_remove))
        .route("/browser/tabs", get(browser_tabs))
        .route("/browser/places/{owner}/uploads", post(browser_place_upload).layer(axum::extract::DefaultBodyLimit::max(crate::browser::UPLOAD_AT_MOST)))
        .route("/browser/downloads", get(browser_downloads))
        .route("/browser/places/{owner}/downloads", post(browser_downloads_let))
        .route("/browser/downloads/{id}/file", get(browser_download_file))
        .route("/browser/downloads/{id}", axum::routing::delete(browser_download_forget))
        .route("/browser/places/{owner}/front", post(browser_place_front))
        .route("/browser/places/{owner}/tabs", post(browser_place_tab_new))
        .route("/browser/places/{owner}/tabs/{tab}", axum::routing::delete(browser_place_tab_close))
        .route("/browser/places/{owner}/live", get(browser_place_live))
        .route("/browser/places/{owner}/pdf", get(browser::page_pdf))
        .route("/browser/places/{owner}/picture", get(browser::page_picture))
        .route("/browser/places/{owner}/site", get(browser::site).delete(browser::site_clear))
        .route("/browser/places/{owner}/log", get(browser::page_log).post(browser::page_log_console))
        .route("/browser/bookmarks", get(browser::bookmarks_list).post(browser::bookmark_add))
        .route("/browser/bookmarks/file", get(browser::bookmarks_file).post(browser::bookmarks_bring_in).layer(axum::extract::DefaultBodyLimit::max(crate::browser::bookmark_file::AT_MOST)))
        .route("/browser/bookmarks/{id}", axum::routing::patch(browser::bookmark_change).delete(browser::bookmark_remove))
        .route("/browser/history", get(browser::history_list).delete(browser::history_forget))
        .route("/browser/taken-over", post(browser::taken_over).layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024)))
        .route("/browser/icons/{id}", get(browser::icon))
        .route("/sessions/{id}/browser/profile", get(session_browser_profile).put(session_browser_profile_set))
        .route("/browser/latest", get(browser_latest))
        .route("/browser/download", axum::routing::delete(browser_stop))
        .route("/sessions/{id}/browser", axum::routing::delete(session_browser_close))
        .route("/sessions/{id}/browser/pictures/{name}", get(session_browser_picture))
        .route("/search/keys/{id}", axum::routing::put(search_key_set).delete(search_key_remove))
        .route("/models/{id}/unload", post(model_unload))
        .route("/sessions", get(sessions_list).post(session_new))
        .route("/sessions/search", get(sessions_search))
        .route("/sessions/groups", get(session_groups).post(session_group_new))
        .route("/sessions/groups/{id}", axum::routing::patch(session_group_change).delete(session_group_delete))
        .route("/sessions/naming", get(sessions_naming).post(sessions_naming_start).delete(sessions_naming_stop))
        .route("/sessions/{id}/name", post(session_name))
        .route("/sessions/{id}", get(session_get).patch(session_change).delete(session_delete))
        .route("/sessions/{id}/messages", post(session_say))
        .route("/sessions/{id}/messages/{message}/again", post(session_say_again))
        .route("/sessions/{id}/messages/{message}/pin", axum::routing::put(session_pin))
        .route("/sessions/{id}/tasks/{task}/again", post(session_task_again))
        .route("/sessions/{id}/stop", post(session_stop))
        .route("/desktop/{device}", get(desktop_layout).put(desktop_layout_keep))
        .route("/themes", get(themes_list).post(theme_add))
        .route("/themes/audit", post(theme_audit))
        .route("/places", get(places::places_list).post(places::place_add))
        .route("/places/vaults", post(places::vault_new))
        .route("/places/import", post(places::vault_import))
        .route("/places/{id}", axum::routing::patch(places::place_change).delete(places::place_forget))
        .route("/places/{id}/step", post(places::place_step))
        .route("/files/bring", post(files::files_bring))
        .route("/files/delete", post(files::files_delete))
        .route("/files/undo", post(files::files_undo))
        .route("/files/pack", post(files::files_pack))
        .route("/files/packed", get(files::files_packed))
        .route("/files/work", get(files::files_work))
        .route("/files/work/{work}", axum::routing::delete(files::files_work_stop))
        .route("/places/{id}/files", get(files::place_files).post(files::place_file_new).delete(files::place_file_delete))
        .route("/places/{id}/files/content", get(files::place_file).put(files::place_file_save).layer(axum::extract::DefaultBodyLimit::max(crate::folder::MOST_SAVED as usize)))
        .route("/places/{id}/files/compare", post(files::place_file_compare).layer(axum::extract::DefaultBodyLimit::max(crate::folder::MOST_SAVED as usize)))
        .route("/places/{id}/files/upload", axum::routing::put(files::place_file_upload))
        .route("/places/{id}/files/there", post(files::place_files_there))
        .route("/places/{id}/files/move", post(files::place_file_move))
        .route("/places/{id}/files/about", get(files::place_file_about))
        .route("/places/{id}/files/small", get(files::place_file_small))
        .route("/places/{id}/files/search", get(files::place_files_search))
        .route("/places/{id}/files/open", post(files::place_file_open))
        .route("/places/{id}/files/archive", get(files::place_archive))
        .route("/places/{id}/files/unpack", post(files::place_archive_unpack))
        .route("/places/{id}/files/deleted", get(files::place_files_deleted).delete(files::place_files_let_go))
        .route("/places/{id}/files/deleted/{deleted}", axum::routing::delete(files::place_file_let_go))
        .route("/places/{id}/files/deleted/{deleted}/put-back", post(files::place_file_put_back))
        .route("/places/{id}/folders", post(files::place_folder_new))
        .route("/places/{id}/notes", get(places::notes_list))
        .route("/places/{id}/notes/note", get(places::note_shown))
        .route("/places/{id}/notes/graph", get(places::notes_graph))
        .route("/places/{id}/notes/tags", get(places::notes_tags))
        .route("/places/{id}/notes/search", get(places::notes_search))
        .route("/places/{id}/notes/resolve", get(places::note_resolve))
        .route("/themes/{id}", get(theme_get).delete(theme_remove))
        .route("/desk", get(desk::desk_now))
        .route("/desk/window", axum::routing::put(desk::desk_used).delete(desk::desk_gone))
        .route("/desk/asked/{id}", post(desk::desk_answered))
        .route("/notices", get(desk::notices_now).put(desk::notices_change))
        .route("/search", get(search_all::search_all))
        .route("/window", get(window::window_now))
        .route("/window/files/{file}", get(window::window_file))
        .route("/window/changes", get(window::window_changes))
        .route("/window/changes/{n}", axum::routing::delete(window::window_change_forget))
        .route("/window/changes/{n}/diff", get(window::window_change_diff))
        .route("/window/changes/{n}/undo", post(window::window_change_undo))
        .route("/window/changes/{n}/again", post(window::window_change_again))
        .route("/window/changes/{n}/failed", post(window::window_change_failed))
        .route("/window/changes/{n}/review", post(window::window_change_review))
        .route("/window/use", axum::routing::put(window::window_use))
        .route("/window/open", axum::routing::put(window::window_open))
        .route("/apps", get(apps::apps_list).post(apps::app_add).layer(axum::extract::DefaultBodyLimit::max(2 * crate::apps::MOST_PAGE)))
        .route("/apps/check", post(apps::app_check).layer(axum::extract::DefaultBodyLimit::max(2 * crate::apps::MOST_PAGE)))
        .route("/apps/review", post(apps::app_review).layer(axum::extract::DefaultBodyLimit::max(2 * crate::apps::MOST_PAGE)))
        .route("/apps/{id}", get(apps::app_get).patch(apps::app_change).delete(apps::app_remove))
        .route("/apps/{id}/page", get(apps::app_page))
        .route("/apps/{id}/versions", get(apps::app_versions))
        .route("/apps/{id}/versions/{n}", post(apps::app_version_use))
        .route("/apps/{id}/data", get(apps::app_data_keys))
        .route("/apps/{id}/data/{key}", get(apps::app_data_get).put(apps::app_data_set).delete(apps::app_data_remove).layer(axum::extract::DefaultBodyLimit::max(crate::apps::MOST_DATA)))
        .route("/apps/{id}/ask", post(apps::app_ask))
        .route("/apps/{id}/fetch", post(apps::app_fetch))
        .route("/wallpaper", get(wallpaper::wallpaper_list))
        .route("/wallpaper/system/picture", get(wallpaper::wallpaper_system_picture))
        .route("/wallpaper/pictures", post(wallpaper::wallpaper_picture_add).layer(axum::extract::DefaultBodyLimit::max(crate::wallpaper::LARGEST_PICTURE)))
        .route("/wallpaper/pictures/from-place", post(wallpaper::wallpaper_picture_from_place))
        .route("/wallpaper/pictures/{id}", get(wallpaper::wallpaper_picture).delete(wallpaper::wallpaper_picture_remove))
        .route("/sessions/{id}/queued", post(session_queue))
        .route("/sessions/{id}/queued/{queued}", axum::routing::delete(session_unqueue))
        .route("/sessions/{id}/queued/{queued}/now", post(session_queued_now))
        .route("/server/stop", post(server_stop))
        .route("/server/restart", post(server_restart))
        .route("/sign-in", get(sign_in_here))
        .route("/sign-in/passkey/start", post(sign_in_passkey_start))
        .route("/sign-in/passkey/finish", post(sign_in_passkey_finish))
        .route("/sign-in/password", post(sign_in_password))
        .route("/pair", post(pair).delete(unpair))
        .route("/security", get(security))
        .route("/security/passkeys/start", post(passkey_start))
        .route("/security/passkeys/finish", post(passkey_finish))
        .route("/security/passkeys/{id}", axum::routing::delete(passkey_forget))
        .route("/security/password", axum::routing::put(password_set).delete(password_forget))
        .route("/security/code/start", post(code_start))
        .route("/security/code/finish", post(code_finish))
        .route("/security/code", axum::routing::delete(code_forget))
        .route("/security/pairing", post(pairing_code))
        .route("/security/devices/{id}", axum::routing::delete(device_forget))
        .route("/security/browsers/sign-out", post(browsers_sign_out))
        .route("/security/browsers/{id}", axum::routing::delete(browser_sign_out))
        .route("/updates", get(updates_now))
        .route("/updates/check", post(updates_check))
        .route("/updates/install", post(updates_install))
        .route("/updates/back", post(updates_back))
        .route("/sessions/{id}/answer-now", post(session_answer_now))
        .route("/sessions/{id}/servers", get(session_servers))
        .route("/sessions/{id}/servers/{n}", axum::routing::delete(session_server_stop))
        .route("/sessions/{id}/servers/{n}/output", get(session_server_output))
        .route("/sessions/{id}/compact", post(session_compact))
        .route("/sessions/{id}/permissions/{request}", post(session_permission))
        .route("/sessions/{id}/plan", post(session_plan))
        .route("/sessions/{id}/pictures", post(session_picture_new).layer(axum::extract::DefaultBodyLimit::max(6 * 1024 * 1024)))
        .route("/sessions/{id}/pictures/{picture}", get(session_picture))
        .route("/sessions/{id}/changes/{change}/undo", post(session_undo))
        .route("/sessions/{id}/messages/{message}/made", get(message_made))
        .route("/sessions/{id}/messages/{message}/made/{n}/undo", post(message_made_undo))
        .route("/sessions/{id}/changes/{change}/diff", get(session_diff))
        .route("/sessions/{id}/outputs/{output}", get(session_output))
        .route("/sessions/{id}/files", get(session_files).post(session_file_new).delete(session_file_delete))
        .route("/sessions/{id}/files/deleted", get(session_files_deleted))
        .route("/sessions/{id}/files/deleted/{deleted}/put-back", post(session_file_put_back))
        .route("/sessions/{id}/files/rename", post(session_file_rename))
        .route("/sessions/{id}/files/compare", post(session_file_compare).layer(axum::extract::DefaultBodyLimit::max(crate::folder::MOST_SAVED as usize)))
        .route("/sessions/{id}/artifacts", get(session_artifacts).post(session_artifact_keep))
        .route("/sessions/{id}/artifacts/{artifact}", get(session_artifact))
        .route("/sessions/{id}/artifacts/{artifact}/versions/{n}", get(session_artifact_version))
        .route("/sessions/{id}/artifacts/{artifact}/versions/{n}/file", get(session_artifact_file))
        .route("/sessions/{id}/artifacts/{artifact}/versions/{n}/into-folder", post(session_artifact_into_folder))
        // A saved text file may be up to 8 MB, more than the 2 MB a request may carry elsewhere.
        .route("/sessions/{id}/files/content", get(session_file).put(session_file_save).layer(axum::extract::DefaultBodyLimit::max(crate::folder::MOST_SAVED as usize)))
        .route("/vault", get(vault_get))
        .route("/vault/unlock", post(vault_unlock))
        .route("/vault/lock", post(vault_lock))
        .route("/vault/passphrase", axum::routing::put(vault_passphrase_set).delete(vault_passphrase_remove))
        .route("/vault/systemd", axum::routing::put(vault_systemd_on).delete(vault_systemd_off))
        .route("/providers", get(providers_list))
        .route("/providers/{id}/accounts", post(account_add))
        .route("/providers/{id}/accounts/{account}", axum::routing::patch(account_change).delete(account_remove))
        .route("/providers/{id}/accounts/{account}/key", axum::routing::put(account_key))
        .route("/providers/{id}/accounts/{account}/sign-in", post(program_sign_in))
        .route("/providers/{id}/models", get(provider_models))
        .route("/providers/{id}/chosen", axum::routing::put(provider_choose))
        .route("/providers/{id}/account", get(provider_account))
        .route("/own-servers", get(own_servers::own_servers_list).post(own_servers::own_server_add))
        .route("/own-servers/where", post(own_servers::own_server_where))
        .route("/own-servers/{id}", axum::routing::patch(own_servers::own_server_change).delete(own_servers::own_server_remove))
        .route("/own-servers/{id}/look", post(own_servers::own_server_look))
        .route("/own-servers/{id}/models", axum::routing::put(own_servers::own_server_model))
        .route("/providers/{id}/program", post(program_download).delete(program_remove))
        .route("/providers/{id}/program/download", axum::routing::delete(program_stop))
        .route("/providers/{id}/program/latest", get(program_latest))
        .route("/providers/{id}/integrations", get(opencode_integrations))
        .route("/providers/{id}/integrations/{integration}/key", post(opencode_key))
        .route("/providers/{id}/integrations/{integration}/oauth", post(opencode_oauth))
        .route("/providers/{id}/integrations/{integration}/oauth/{attempt}", get(opencode_oauth_state).post(opencode_oauth_complete).delete(opencode_oauth_cancel))
        .route("/providers/{id}/integrations/{integration}/sign-ins/{credential}", axum::routing::delete(opencode_remove))
        .route("/sandbox/set-up", post(sandbox_set_up))
        .route("/voice", get(voice_status))
        .route("/voice/download", post(voice_download))
        .route("/voice/download/stop", post(voice::voice_download_stop))
        .route("/voice/files/{part}", axum::routing::delete(voice::voice_remove))
        .route("/voice/voices/{id}", get(voice_sample))
        .route("/voice/talk", get(voice_talk))
        .route("/sessions/{id}/browser/live", get(session_browser_live))
        .route("/voice/read", get(voice_read))
        .route("/voice/read/ready", post(voice_read_ready))
        .route("/voice/dictate", get(voice_dictate))
        .route("/voice/tidy", post(voice_tidy))
        .route("/schedules", get(schedules_list).post(schedule_new))
        .route("/schedules/understand", post(schedule_understand))
        .route("/schedules/{id}", get(schedule_get).patch(schedule_change).delete(schedule_delete))
        .route("/schedules/{id}/run", post(schedule_run))
        .route("/schedules/{id}/runs", get(schedules::schedule_runs))
        .route("/schedules/{id}/skip", post(schedules::schedule_skip).delete(schedules::schedule_unskip))
        .route("/schedules/{id}/restore", post(schedules::schedule_restore))
        .route("/schedules/deleted", get(schedules::schedules_deleted))
        .route("/usage", get(usage))
        .route("/providers/{id}/limit", axum::routing::put(provider_limit_set))
        .route("/settings", get(settings_list))
        .route("/settings/{id}", get(setting_get).put(setting_set).delete(setting_reset))
        .route("/events", get(events_list))
        .route("/events/stream", get(events_stream))
        .route("/events/socket", get(news::events_socket))
        .route("/session/link", post(link_new));
    Router::new()
        .nest("/api/v1", api)
        .route("/enter", get(enter))
        .route("/authority.pem", get(authority))
        .route("/authority.crt", get(authority))
        .route("/page-frame", get(|| async { crate::ui::page_frame() }))
        .route(crate::packages::signin::COMES_BACK_TO, get(tools::signed_in))
        .route("/mail-frame", get(|| async { crate::email::frame() }))
        .route("/programs/approve/{token}", post(program_approve).get(program_approve_stream))
        .merge(given::for_programs())
        .fallback(ui_file)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(smaller::layer())
        .layer(middleware::map_request(smaller::as_it_is_here))
        .with_state(app)
}

// ───────── the server ─────────

pub struct Options {
    pub paths: Paths,
    /// Overrides the `server.address` setting for this run.
    pub listen: Option<String>,
    /// Overrides the `server.remote` setting for this run.
    pub remote: Option<String>,
    pub ui_dir: Option<PathBuf>,
}

/// What the server listens on, as `address` and `remote` say, with the certificate beyond this computer from where
/// `server.tls` says (F15, F28, F29). `checking`: only whether `serve` would refuse it, with nothing asked of Let's
/// Encrypt: what is checked before the server is started again (F30).
pub fn listening_plan(home: &std::path::Path, settings: &Settings, events: &Arc<EventLog>, address: &str, remote: &str, checking: bool) -> Result<crate::listening::Plan> {
    let names = settings.value::<String>("server.names")?;
    match settings.value::<String>("server.tls").unwrap_or_default().as_str() {
        // Its own names and network addresses are names it answers to as well (F28): the certificate is made for them
        // all, and a request for any of them is not refused.
        "lan" => crate::listening::plan_with(address, remote, &crate::certificates::Lan::names(&names), |at, given| {
            let (mut names, mut addresses) = (Vec::new(), Vec::new());
            for n in given {
                match n.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>() {
                    Ok(ip) => addresses.push(ip),
                    Err(_) => names.push(n.clone()),
                }
            }
            if !at.ip().is_unspecified() {
                addresses.push(at.ip());
            }
            let (cert, key) = crate::certificates::Lan::new(home).certificate(&names, &addresses)?;
            crate::listening::tls_config(&cert, &key)
        }),
        "acme" if checking => crate::listening::plan_with(address, remote, &names, |_, names| {
            crate::certificates::acme_names(names)?;
            crate::certificates::nothing_yet()
        }),
        "acme" => {
            let (home, contact, events) = (home.to_path_buf(), settings.value::<String>("server.acmeEmail").unwrap_or_default(), events.clone());
            crate::listening::plan_with(address, remote, &names, move |_, names| crate::certificates::acme(&home, names, &contact, events))
        }
        _ => crate::listening::plan(address, remote, &settings.value::<String>("server.tlsCert")?, &settings.value::<String>("server.tlsKey")?, &names),
    }
}

/// Runs the server until it is told to stop (Ctrl+C, or the system's stop signal). A change of version that is under way
/// comes first, before the database is opened (DECISIONS F41 to F43): a new version is on trial until it has answered,
/// and one that is to go gives its place back and starts the one before.
pub async fn serve(opts: Options) -> Result<()> {
    use crate::updates::change::AtStart;
    let place = crate::updates::here(opts.paths.home());
    let found = match &place {
        Some(place) => crate::updates::begins(place).await?,
        None => AtStart::Usual,
    };
    match (place, found) {
        (Some(place), AtStart::WentBack) => crate::updates::hand_over(&place, &std::env::args().skip(1).collect::<Vec<_>>()),
        (Some(place), AtStart::OnTrial(within_s)) => {
            crate::updates::give_up_after(&place, within_s);
            // A crash that says nothing, for the trial of the way back (core/dev/server-update-trial.sh).
            #[cfg(debug_assertions)]
            if std::env::var("DEMIDO_DEV_CRASHES_AS").is_ok_and(|v| v == VERSION) {
                std::process::abort();
            }
            serve_from_here(opts).await.inspect_err(|e| {
                place.failed(&e.to_string());
                // Whoever watches over it does that: the service manager, or the version before.
                tracing::error!("Version {VERSION} did not come up. Started again, it gives its place back to the version before.");
            })
        }
        _ => serve_from_here(opts).await,
    }
}

async fn serve_from_here(opts: Options) -> Result<()> {
    let core = Core::open(&opts.paths)?;
    let keep: u32 = core.settings.value("events.keepDays")?;
    let forgotten = core.events.forget_older_than(keep)?;
    let address = match opts.listen {
        Some(a) => a,
        None => core.settings.value::<String>("server.address")?,
    };
    let remote = match opts.remote {
        Some(r) => r,
        None => core.settings.value::<String>("server.remote")?,
    };
    // What may listen where (DECISIONS F14 to F18): refused here, before anything listens.
    crate::listening::not_as_root()?;
    let plan = listening_plan(opts.paths.home(), &core.settings, &core.events, &address, &remote, false)?;
    let listener = tokio::net::TcpListener::bind(plan.local).await.map_err(|e| crate::listening::cannot_listen(plan.local, &e))?;
    let local = listener.local_addr()?;
    let remote = match plan.remote {
        Some((at, config)) => Some(crate::listening::TlsListener::bind(at, config).await?),
        None => None,
    };
    let remote_at = remote.as_ref().map(axum::serve::Listener::local_addr).transpose()?;
    // Where a program on this computer reaches Demido's approval tool.
    let reach_at = if local.ip().is_unspecified() { std::net::SocketAddr::new(std::net::Ipv4Addr::LOCALHOST.into(), local.port()) } else { local };
    core.chat.set_address(format!("http://{reach_at}"));
    let ui = Ui::find(opts.ui_dir);
    // Changes to the window (DECISIONS I21), from the source its build ships beside it; carried onto this window when
    // Demido was updated since they were made.
    let adapt = Arc::new(crate::adapt::Adapt::new(opts.paths.home(), ui.dir.clone(), core.events.clone()));
    core.chat.set_adapt(adapt.clone());
    {
        let adapt = adapt.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = adapt.carry() {
                tracing::warn!("The changes to the window could not be carried onto this Demido: {e}");
            }
        });
    }
    // This program as it was when it started (rebuilt or updated since, `current_exe` would name it "(deleted)").
    let program = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("demido"));
    let start = Arc::new(crate::startup::Start::of(&program, ui.dir.as_deref()).with_credential(crate::vault::credential_name(opts.paths.home())));
    let app = App {
        start: start.clone(),
        settings: core.settings,
        events: core.events.clone(),
        auth: core.auth,
        runtimes: core.runtimes,
        engine: core.engine.clone(),
        sessions: core.sessions.clone(),
        chat: core.chat.clone(),
        hub: core.hub.clone(),
        given: core.given.clone(),
        sight: core.sight.clone(),
        providers: core.providers.clone(),
        scheduler: core.scheduler.clone(),
        voice: core.voice.clone(),
        browser: core.browser.clone(),
        mail: core.mail.clone(),
        bots: core.bots.clone(),
        linked: core.linked.clone(),
        markets: core.markets.clone(),
        packages: core.packages.clone(),
        characters: core.characters.clone(),
        layouts: core.layouts.clone(),
        themes: core.themes.clone(),
        vaults: core.vaults.clone(),
        wallpapers: core.wallpapers.clone(),
        apps: core.apps.clone(),
        desk: core.desk.clone(),
        updates: core.updates.clone(),
        signin: core.signin.clone(),
        adapt,
        advice: Arc::default(),
        system: Arc::new(Kept::new(SYSTEM_KEEPS)),
        appearance: Arc::new(Kept::new(APPEARANCE_KEEPS)),
        ui: ui.clone(),
        started: Instant::now(),
        hosts: Arc::new(crate::listening::hosts(local, remote_at, &plan.names)),
        deleted_in: opts.paths.home().join("deleted"),
        stop: Arc::default(),
        home: opts.paths.home().to_path_buf(),
    };

    // Demido's own updates (DECISIONS F21 to F23): what an update left behind is tidied, then the project's releases
    // are asked a while after the start and once a day, while the person lets it; an update is installed by itself
    // only when they said so, and once nothing is being answered.
    app.updates.tidy();
    app.updates.say_how_it_ended();
    {
        let (updates, app) = (app.updates.clone(), app.clone());
        #[allow(unused_mut)]
        let mut first = crate::updates::FIRST_LOOK_AFTER;
        #[cfg(debug_assertions)]
        if let Some(s) = std::env::var("DEMIDO_DEV_UPDATES_FIRST").ok().and_then(|s| s.parse().ok()) {
            first = std::time::Duration::from_secs(s);
        }
        tokio::spawn(async move {
            tokio::time::sleep(first).await;
            loop {
                if updates.now().check {
                    let _ = updates.check().await;
                }
                if updates.would_install_by_itself()
                    && let Err(e) = updates.install(&app, false).await
                {
                    tracing::warn!("An update was not installed: {e}");
                }
                tokio::time::sleep(crate::updates::LOOK_EVERY).await;
            }
        });
    }
    let remote_url = remote_at.map(|r| crate::listening::remote_url(r, &plan.names));
    app.given.listens_at(format!("http://{reach_at}"), remote_url.clone());
    crate::files::write(
        &opts.paths.running(),
        json!({ "address": local.to_string(), "remote": remote_url, "pid": std::process::id(), "started_at": now_ms(), "version": VERSION, "program": program.display().to_string() }).to_string(),
    )?;
    crate::log::runs(opts.paths.home());
    core.events.append("server.started", None, json!({ "address": local.to_string(), "version": VERSION }))?;
    // Starting with the computer (DECISIONS F20): the entry is written again for this program when the setting is on,
    // and one this Demido folder made is taken out when it is off.
    {
        let wanted = app.settings.value::<bool>("server.startWithComputer").unwrap_or(false);
        tokio::task::spawn_blocking(move || {
            if let Err(e) = crate::startup::keep_to(&start, wanted) {
                tracing::warn!("Starting the server with the computer could not be kept as the setting says: {e}");
            }
        });
    }
    tracing::info!("Demido {VERSION} is listening on http://{local}");
    tracing::info!("Files: {}", opts.paths.home().display());
    match &ui.dir {
        Some(dir) => tracing::info!("Web UI: {}", dir.display()),
        None => tracing::warn!("Web UI: not found. The API works; pages do not. Build it with `pnpm app:build`."),
    }
    if forgotten > 0 {
        tracing::info!("Forgot {forgotten} log entries older than {keep} days.");
    }
    if remote_url.is_some() {
        // Not at which address: that may be a name of the person's own.
        tracing::info!("Also listening beyond this computer, over HTTPS only. Sign in from another device with a link from `demido open --remote`.");
    }

    let (stopping, mut stopped) = tokio::sync::watch::channel(false);
    // A runtime left running by an earlier Demido that was killed would hold graphics memory for nothing.
    core.engine.end_leftover();
    // An answer that was being written when Demido last stopped was never finished. Say so in its place.
    core.sessions.close_unfinished()?;
    // So with a run of a schedule: it failed, and its schedule is due again by its rule.
    core.scheduler.close_unfinished()?;
    // Every few seconds: run the schedules that are due (DECISIONS J). One missed while Demido was not running is due
    // now, and runs once, late.
    let schedules_kept = {
        let scheduler = core.scheduler.clone();
        tokio::spawn(async move { scheduler.keep_looking().await })
    };
    // What there is to tell the person, as it happens (DECISIONS I48).
    let notices_told = tokio::spawn(crate::notices::Notices::new(core.events.clone(), core.sessions.clone(), core.chat.clone(), app.linked.clone()).watch());
    // The exchanges' streams, while a window or an alert needs them (DECISIONS M36).
    let markets_live = {
        let (markets, events) = (app.markets.clone(), core.events.clone());
        tokio::spawn(async move { markets.keep_live(&events).await })
    };
    // Every half minute, and as soon as a price moves: the alerts (DECISIONS M29), whether a window is open or not.
    let alerts_kept = {
        let (markets, events) = (app.markets.clone(), core.events.clone());
        tokio::spawn(async move {
            let round = || markets.look_at_alerts(&events);
            kept_running("alerts", "The price alerts", crate::markets::alerts::LOOK_EVERY, events.clone(), round).await;
        })
    };
    // Mail goes at its time and comes back from a snooze, and new mail is noticed (DECISIONS Y22, Y25, Y31).
    let mail_sent = tokio::spawn(core.mail.clone().keep_time());
    let mail_noticed = tokio::spawn(core.mail.clone().keep_looking());
    // Every six hours: tools that update by themselves, when the person turned that on (DECISIONS C21).
    let tools_updated = {
        let (chat, events) = (core.chat.clone(), core.events.clone());
        tokio::spawn(async move {
            let (first, then) = crate::chat::tools_look::update_times();
            tokio::time::sleep(first).await;
            let round = || async {
                chat.update_tools_by_themselves().await;
                Ok(())
            };
            kept_running("tool updates", "The updates of your tools", then, events, round).await;
        })
    };
    // What was being moved or downloaded when Demido last stopped is put right and goes on; and the places models came from
    // are asked for newer versions, rarely (DECISIONS H14, H15, K43).
    let models_kept = tokio::spawn(models::looked_after(app.clone()));
    // Every few seconds: unload what nobody uses, stop a runtime with nothing loaded, notice one that died.
    // Every minute: close the browser's pages nobody used for a while, and the browser with the last (Z3).
    let caretaker = {
        let (engine, chat, browser, servers, events) = (core.engine.clone(), core.chat.clone(), core.browser.clone(), core.chat.servers().cloned(), core.events.clone());
        tokio::spawn(async move {
            // Two jobs, so that a fault in one leaves the other at work.
            let models = kept_running("model care", "The care of loaded models", LOOK_AFTER_EVERY, events.clone(), || async {
                // A model whose answer is at work with a tool is not one that nobody uses.
                chat.keep_models_in_use().await;
                engine.look_after().await;
                Ok(())
            });
            let others = kept_running("tidying", "The tidying of the browser and of servers", LOOK_AFTER_EVERY * 12, events, || async {
                browser.tidy().await;
                // Servers nothing reached for two hours are stopped (T35).
                if let Some(servers) = &servers {
                    servers.look_after();
                }
                Ok(())
            });
            tokio::join!(models, others);
        })
    };
    let (events, runtimes, engine, browser, bots, linked) = (core.events.clone(), app.runtimes.clone(), core.engine.clone(), core.browser.clone(), core.bots.clone(), core.linked.clone());
    let providers = core.providers.clone();
    // The bots connect to their services (DECISIONS G12), and the person's own accounts to theirs (G17).
    core.providers.adopt_old_keys();
    core.bots.start_all();
    core.linked.start_all();
    core.linked.run_schedules();
    // A model downloaded is tried on its use of tools at once (IDEAS 120, DECISIONS H11): what Demido measured on this
    // computer is what it recommends models by. Giving way as soon as anyone asks it anything, as after a first answer.
    let trying = {
        let (chat, settings, mut news) = (app.chat.clone(), app.settings.clone(), app.events.listen());
        tokio::spawn(async move {
            loop {
                match news.recv().await {
                    Ok(e) if e.kind == "model.downloaded" => {
                        let on = |id: &str| settings.value::<bool>(id).unwrap_or(true);
                        if let Some(model) = e.subject.as_deref()
                            && on("models.tryTools")
                            && on("tools.use")
                        {
                            chat.start_trial(model, true);
                        }
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        })
    };
    // The vaults watched, and what changes in them followed (DECISIONS I9, I10); a vault kept in step is stepped
    // once now, for what changed while Demido was not running.
    if let Err(e) = core.vaults.watch_all() {
        tracing::warn!("The vaults are not watched: {e}");
    }
    let following = tokio::spawn(core.vaults.clone().follow());
    {
        let vaults = core.vaults.clone();
        tokio::task::spawn_blocking(move || {
            for place in vaults.places().list().unwrap_or_default().into_iter().filter(|p| p.keep_in_step.is_some()) {
                if let Err(e) = vaults.step(&place, None, None) {
                    tracing::warn!("The vault {} could not be kept in step: {e}", place.id);
                }
            }
        });
    }
    // Everything is up: a new version on trial stays once it has answered.
    let comes_up = {
        let updates = app.updates.clone();
        tokio::spawn(async move { updates.comes_up(reach_at).await })
    };
    let (stop, chat) = (app.stop.clone(), app.chat.clone());
    let (updates, stopped_for) = (app.updates.clone(), app.stop.clone());
    let becomes = app.updates.clone();
    let asked_to_stop = async move {
        tokio::select! { _ = stop_signal() => {}, _ = stop.asked() => {} }
        let why = stop.begins();
        let said = json!({ "kind": why, "version": becomes.coming() });
        tracing::info!("Stopping.");
        comes_up.abort();
        caretaker.abort();
        models_kept.abort();
        schedules_kept.abort();
        alerts_kept.abort();
        markets_live.abort();
        mail_sent.abort();
        mail_noticed.abort();
        notices_told.abort();
        tools_updated.abort();
        trying.abort();
        following.abort();
        chat.close(ANSWERS_END_WITHIN).await; // answers being written are stopped, and what was written of them is stored
        events.tell(STOPPING, None, said.clone()); // the windows know, and end their event streams, before what may take seconds
        browser.end().await; // the browser ends with its pages and their cookies
        bots.end();
        linked.end();
        providers.end().await; // OpenCode's server, if it was started to sign it in (U46)
        runtimes.stop(); // a download under way keeps what it has, and says so in the log
        engine.shutdown().await; // loaded models are unloaded and the model runtime ends
        events.tell(STOPPING, None, said); // ends every open event stream and socket
        let _ = stopping.send(true);
    };
    // Beyond this computer, over HTTPS: the same API and pages, ended with the rest.
    let remote_served = remote.map(|tls| {
        let mut ends = stopped.clone();
        let router = router(app.clone()).layer(axum::Extension(OverHttps)).into_make_service_with_connect_info::<Peer>();
        tokio::spawn(async move {
            axum::serve(tls, router)
                .with_graceful_shutdown(async move {
                    let _ = ends.changed().await;
                })
                .await
        })
    });
    let served = tokio::select! {
        served = axum::serve(listener, router(app).into_make_service_with_connect_info::<Peer>()).with_graceful_shutdown(asked_to_stop) => served,
        // Requests under way get a moment to finish. A connection that will not close does not get to keep the server alive.
        _ = async { let _ = stopped.changed().await; tokio::time::sleep(LAST_MOMENT).await } => Ok(()),
    };
    if let Some(remote) = remote_served {
        remote.abort();
    }
    std::fs::remove_file(opts.paths.running()).ok();
    core.events.append("server.stopped", None, json!({ "kind": stopped_for.begins() }))?;
    if served.is_ok() {
        // Stopped as it was told to, so it had come up, also when it was not asked yet.
        updates.came_up();
    }
    tracing::info!("Stopped.");
    Ok(served?)
}

/// How long a reading of the hardware is used. Long enough for a screen that asks three times while it opens;
/// short enough that "memory in use" is not old news.
const SYSTEM_KEEPS: std::time::Duration = std::time::Duration::from_secs(5);
/// How long a reading of the desktop's look is used.
const APPEARANCE_KEEPS: std::time::Duration = std::time::Duration::from_secs(2);

/// How often loaded models and the model runtime are looked after.
const LOOK_AFTER_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// Told (not kept) when the server is asked to stop.
const STOPPING: &str = "server.stopping";
/// How long the answers being written get to stop and be stored, before the browser and the models are ended under them.
const ANSWERS_END_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);
/// How long requests under way get to finish once the server is asked to stop.
const LAST_MOMENT: std::time::Duration = std::time::Duration::from_secs(5);

async fn stop_signal() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.ok() };
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("the stop signal can be watched");
        tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
    }
    #[cfg(not(unix))]
    {
        ctrl_c.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::COOKIE;
    use axum::body::Body;
    use tower::ServiceExt;

    pub(super) const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

    /// "Relazione_.pdf" and "_____.pdf" are not what somebody sent; and no mark in a name makes a program look like a photo.
    #[test]
    fn a_file_saved_from_a_linked_chat_keeps_its_name() {
        let said = |name: &str, download: bool| file_head("application/pdf", name, download, 10, None).body(()).unwrap().headers()[header::CONTENT_DISPOSITION].to_str().unwrap().to_string();
        assert_eq!(said("Città.pdf", true), "attachment; filename=\"Citt_.pdf\"; filename*=UTF-8''Citt%C3%A0%2Epdf");
        assert_eq!(said("photo\u{202e}gpj.exe", false), "attachment; filename=\"photo gpj.exe\"; filename*=UTF-8''photo%20gpj%2Eexe");
    }

    /// Only a window on this computer has the sound of the person's tabs (DECISIONS Z34).
    #[test]
    fn a_window_is_on_this_computer_only_when_it_came_from_it_to_an_address_of_it() {
        let is = |from: &str, host: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::HOST, host.parse().unwrap());
            let connected = Some(axum::Extension(axum::extract::ConnectInfo(Peer(from.parse().unwrap()))));
            on_this_computer(&connected, &headers, &axum::http::Uri::from_static("/live"))
        };
        assert!(is("127.0.0.1:50000", "localhost:7341") && is("[::1]:50000", "[::1]:7341") && is("[::ffff:127.0.0.1]:50000", "127.0.0.1:7341"));
        // From another computer, whatever it calls this one; and what a proxy on this computer passes on from elsewhere.
        assert!(!is("192.168.1.20:50000", "localhost:7341") && !is("192.168.1.20:50000", "192.168.1.5:7341"));
        assert!(!is("127.0.0.1:50000", "demido.boats.example") && !is("127.0.0.1:50000", "localhost.boats.example"));
        // Not known where it came from.
        assert!(!on_this_computer(&None, &HeaderMap::new(), &axum::http::Uri::from_static("http://localhost/live")));
    }

    fn app() -> (Router, Arc<Auth>) {
        let (router, auth, _) = app_and_log();
        (router, auth)
    }

    fn app_and_log() -> (Router, Arc<Auth>, Arc<EventLog>) {
        // A folder that does not exist: these tests install nothing.
        app_at(&std::env::temp_dir().join("demido-api-tests-no-runtimes"))
    }

    /// The API over a data folder of the caller's choosing.
    fn app_at(home: &std::path::Path) -> (Router, Arc<Auth>, Arc<EventLog>) {
        let (router, auth, events, _) = app_with_sessions(home);
        (router, auth, events)
    }

    /// The same, with its sessions: for what only a model makes, such as an artifact.
    fn app_with_sessions(home: &std::path::Path) -> (Router, Arc<Auth>, Arc<EventLog>, Arc<Sessions>) {
        let app = app_whole(home);
        let (auth, events, sessions) = (app.auth.clone(), app.events.clone(), app.sessions.clone());
        (router(app), auth, events, sessions)
    }

    /// All of it, before it is a server.
    pub(super) fn app_whole(home: &std::path::Path) -> App {
        let db = Arc::new(Db::memory().unwrap());
        let events = Arc::new(EventLog::new(db.clone()));
        let settings = Arc::new(Settings::load(db.clone(), events.clone()).unwrap());
        let providers = Arc::new(Providers::new(db.clone(), Arc::new(Vault::in_file(home)), settings.clone(), events.clone()));
        let sessions = Arc::new(Sessions::new(db.clone()));
        let auth = Arc::new(Auth::with_key(KEY.into()));
        let runtimes = Arc::new(Runtimes::new(home, events.clone(), Source::default()).unwrap());
        let engine = Arc::new(Engine::new(home, runtimes.clone(), settings.clone(), events.clone(), Arc::new(ProcessLauncher)).with_db(db.clone()));
        let themes = Arc::new(crate::themes::Themes::new(home));
        let desk = Arc::new(crate::desk::Desk::new(events.clone()));
        let chat = Arc::new(Chat::new(sessions.clone(), engine.clone(), events.clone(), settings.clone()).with_providers(providers.clone()).with_themes(themes.clone()).with_desk(desk.clone()));
        let schedules = Arc::new(crate::schedules::Schedules::new(db.clone()));
        let scheduler = Arc::new(crate::schedules::Scheduler::new(schedules, sessions.clone(), chat.clone(), events.clone()));
        App {
            start: Arc::default(),
            settings: settings.clone(),
            events: events.clone(),
            auth: auth.clone(),
            runtimes,
            engine: engine.clone(),
            sessions: sessions.clone(),
            chat: chat.clone(),
            given: Arc::new(crate::given::Given::new(db.clone(), settings.clone(), events.clone())),
            hub: Arc::new(crate::hub::Hub::new(home.join("models"), events.clone())),
            sight: Arc::new(crate::sight::Sight::new(home, Arc::new(crate::hub::Hub::new(home.join("models"), events.clone())), engine.clone(), events.clone())),
            providers,
            scheduler,
            voice: Arc::new(crate::voice::Voice::new(home.join("voice"), None, events.clone())),
            browser: Arc::new(crate::browser::Browser::new(home, Arc::new(crate::web::Web::new(None)), events.clone())),
            mail: Arc::new(crate::email::Mail::new(db.clone(), Arc::new(Vault::in_file(home)), events.clone())),
            bots: Arc::new(crate::bots::Bots::new(db.clone(), Arc::new(Vault::in_file(home)), events.clone(), chat.clone())),
            linked: Arc::new(crate::linked::Linked::new(db.clone(), Arc::new(Vault::in_file(home)), events.clone(), home.to_path_buf())),
            markets: Arc::new(crate::markets::Markets::new(crate::markets::Feeds::default(), db.clone())),
            packages: Arc::new(crate::packages::Packages::new(home, events.clone())),
            layouts: Arc::new(crate::desktop::Layouts::new(db.clone())),
            themes,
            wallpapers: Arc::new(crate::wallpaper::Pictures::new(home)),
            apps: Arc::new(crate::apps::Apps::new(home)),
            desk,
            updates: Arc::new(crate::updates::Updates::new(home, settings.clone(), events.clone())),
            signin: Arc::new(crate::signin::SignIn::new(db.clone(), events.clone())),
            adapt: Arc::new(crate::adapt::Adapt::new(home, None, events.clone())),
            vaults: Arc::new(crate::vaults::Vaults::new(Arc::new(crate::places::Places::new(db.clone(), home)), events.clone(), home.join("deleted"))),
            characters: Arc::new(crate::characters::Characters::new(db.clone())),
            advice: Arc::default(),
            system: Arc::new(Kept::new(SYSTEM_KEEPS)),
            appearance: Arc::new(Kept::new(APPEARANCE_KEEPS)),
            ui: Ui::default(),
            started: Instant::now(),
            hosts: Arc::new(vec!["127.0.0.1:7341".into()]),
            deleted_in: home.join("deleted"),
            stop: Arc::default(),
            home: home.to_path_buf(),
        }
    }

    pub(super) fn request(method: &str, path: &str) -> axum::http::request::Builder {
        axum::http::Request::builder().method(method).uri(path).header("host", "127.0.0.1:7341")
    }

    pub(super) async fn send(router: &Router, req: axum::http::Request<Body>) -> (StatusCode, Value) {
        let res = router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Signing in from elsewhere (DECISIONS F24 to F27): the ways in need no key, a paired device's token lets it in,
    /// and changing how one signs in needs the key or a recent sign-in, never a device's token.
    /// A character's picture, its file out and back in, a model that is not here, and its voice (E6, E7, E9).
    /// The desktop's own list: the sessions something was said in, and nothing waiting.
    #[tokio::test]
    async fn everything_is_searched_at_one_address_and_only_with_the_key() {
        let home = crate::testing::TempDir::new("demido-api-search");
        let (router, _, _, sessions) = app_with_sessions(&home);
        let id = sessions.create(Some("Trip to Lisbon"), "small").unwrap().id;
        let get = |path: &str| request("GET", path).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap();
        let (status, found) = send(&router, get("/api/v1/search?q=LISBON%20trip&kinds=sessions,%20chats&deep=true")).await;
        assert_eq!((status, &found["hits"][0]["open"]["of"], &found["found"][0]["found"]), (StatusCode::OK, &json!(id), &json!(1)));
        assert_eq!(send(&router, get("/api/v1/search?q=lisbon&kinds=chats")).await.1["hits"], json!([]));
        assert_eq!(send(&router, get("/api/v1/search?q=lisbon&kinds=keys")).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(send(&router, request("GET", "/api/v1/search?q=lisbon").body(Body::empty()).unwrap()).await.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn the_desktop_is_told_what_to_go_on_with() {
        let home = crate::testing::TempDir::new("demido-api-desk");
        let (r, _, _, sessions) = app_with_sessions(&home);
        sessions.create(Some("Nothing said yet"), "Qwen3-4B").unwrap();
        let said = sessions.create(Some("Lisbon in March"), "Qwen3-4B").unwrap();
        sessions.add(&said.id, "user", "Three days, no car", "done", None).unwrap();
        let (status, now) = send(&r, request("GET", "/api/v1/desk").header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{now}");
        let titles: Vec<_> = now["recent"].as_array().unwrap().iter().map(|x| x["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["Lisbon in March"], "a session with nothing in it is not something to go on with");
        assert_eq!((now["working"].as_array().unwrap().len(), now["needs_in_all"].as_u64()), (0, Some(0)));
    }

    /// The notices that went by (I48): each leads somewhere, and is cleared, taken off and silenced as the person says.
    #[tokio::test]
    async fn notices_that_went_by_are_read_again_cleared_and_silenced() {
        let home = crate::testing::TempDir::new("demido-api-notices");
        let (r, _, events, sessions) = app_with_sessions(&home);
        let s = sessions.create(Some("Trip to Lisbon"), "small").unwrap().id;
        let asked = |n: u32| events.append("permission.asked", Some(&s), json!({ "id": format!("q{n}"), "what": format!("Delete file {n}") })).unwrap().seq;
        let first = asked(1);
        events.append("schedule.ran", Some("x"), json!({ "session": "gone", "what": "Morning report", "state": "failed", "note": "No answer." })).unwrap();
        events.append("schedule.ran", Some("x"), json!({ "session": s, "what": "Morning report", "state": "quiet" })).unwrap();
        events.append("permission.asked", Some("gone"), json!({ "id": "q", "what": "Delete it" })).unwrap();
        let last = asked(2);
        events.append("markets.alert", Some("m"), json!({ "symbol": "BTC/EUR", "said": "BTC/EUR crossed up through 65000: now 65012." })).unwrap();
        let put =
            |body: Value| request("PUT", "/api/v1/notices").header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let (status, now) = send(&r, request("GET", "/api/v1/notices").header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{now}");
        let texts = |v: &Value| v["notices"].as_array().unwrap().iter().map(|n| n["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(texts(&now), ["Crossed up through 65000: now 65012.", "Delete file 2", "Failed. No answer.", "Delete file 1"], "the newest first, and nothing of what is gone");
        assert_eq!((&now["notices"][0]["path"], &now["notices"][0]["title"]), (&json!("/markets?symbol=BTC%2FEUR"), &json!("BTC/EUR")));
        assert_eq!((&now["notices"][1]["path"], &now["notices"][1]["waits"]), (&json!(format!("/sessions/{s}")), &json!(false)));
        assert_eq!(now["notices"][2]["path"], json!("/schedules"), "its session is gone, its schedules are not");
        assert_eq!((&now["seen"], &now["quiet_until"]), (&json!(0), &json!(0)));
        // One taken off, those seen, and a silence.
        let now = send(&r, put(json!({ "take_off": last, "seen": last, "quiet_minutes": 60 }))).await.1;
        assert_eq!((texts(&now).len(), &now["seen"]), (3, &json!(last)));
        assert!(now["quiet_until"].as_i64().unwrap() > now_ms() + 50 * 60_000, "{now}");
        // Seen once is seen: a window that is behind does not take it back. A number from nowhere hides nothing to come.
        assert_eq!(send(&r, put(json!({ "seen": first, "quiet_minutes": 0 }))).await.1["seen"], json!(last));
        let now = send(&r, put(json!({ "clear": i64::MAX }))).await.1;
        assert_eq!((texts(&now).len(), &now["quiet_until"]), (0, &json!(0)));
        asked(3);
        assert_eq!(texts(&send(&r, put(json!({ "clear": first }))).await.1), ["Delete file 3"], "a window that was behind brings nothing back");
        assert_eq!(send(&r, put(json!({ "quiet_minutes": 99_999 }))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    }

    /// The same of a talk, whose window names itself in the address.
    #[test]
    fn only_a_signed_in_browser_talks_from_a_window() {
        let named = |who: LetIn| who.window_named(Some("abcdef-123456"));
        assert_eq!((named(LetIn::Key), named(LetIn::Device("d".into()))), (None, None));
        assert_eq!(named(LetIn::Browser(vec!["p".into()])).as_deref(), Some("abcdef-123456"));
        assert_eq!(LetIn::Browser(vec!["p".into()]).window_named(Some("no name; at all")), None);
    }

    /// Safety (I42): only a signed-in browser at Demido's own page is a window. Who has the key and names one is not.
    #[tokio::test]
    async fn only_a_signed_in_browser_is_a_window() {
        let home = crate::testing::TempDir::new("demido-api-window");
        let (r, auth, _, _) = app_with_sessions(&home);
        let cookie = format!("{COOKIE}={}", auth.a_session());
        let used = |window: Option<&str>| {
            let b = request("PUT", "/api/v1/desk/window");
            if let Some(window) = window { b.header("x-demido-window", window) } else { b }
        };
        let by_cookie = |b: axum::http::request::Builder, origin: &str| b.header("cookie", &cookie).header("origin", origin).body(Body::empty()).unwrap();
        let (own, evil) = ("http://127.0.0.1:7341", "https://evil.example");
        let by_key = used(Some("abcdef-123456")).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap();
        assert_eq!(send(&r, by_key).await.0, StatusCode::UNPROCESSABLE_ENTITY, "a program with the key says so in vain");
        assert_eq!(send(&r, by_cookie(used(Some("abcdef-123456")), evil)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(send(&r, by_cookie(used(None), own)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(send(&r, by_cookie(used(Some("no name; at all")), own)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(send(&r, by_cookie(used(Some("abcdef-123456")), own)).await.0, StatusCode::NO_CONTENT);
        // An answer nobody waits for is refused: the window puts back what it did.
        let answer = |b: axum::http::request::Builder| b.header("content-type", "application/json").header("x-demido-window", "abcdef-123456");
        let late = answer(request("POST", "/api/v1/desk/asked/none")).header("cookie", &cookie).header("origin", own).body(Body::from("{}")).unwrap();
        assert_eq!(send(&r, late).await.0, StatusCode::NOT_FOUND);
        let by_key = answer(request("POST", "/api/v1/desk/asked/none")).header("authorization", format!("Bearer {KEY}")).body(Body::from("{}")).unwrap();
        assert_eq!(send(&r, by_key).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        let gone = by_cookie(request("DELETE", "/api/v1/desk/window").header("x-demido-window", "abcdef-123456"), own);
        assert_eq!(send(&r, gone).await.0, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn a_character_has_a_picture_goes_out_as_a_card_and_comes_back_in() {
        let (r, _, _) = app_and_log();
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}"));
        let json_of = |v: Value| Body::from(v.to_string());
        let (status, made) = send(
            &r,
            key(request("POST", "/api/v1/characters"))
                .header("content-type", "application/json")
                .body(json_of(json!({ "name": "Mira", "instructions": "Be brief.", "model": "a-model-not-here", "voice": crate::voice::VOICES[2].id,
                    "greeting": "What shall we read?", "starters": ["Summarise a file"], "tools": ["files"] })))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{made}");
        let id = made["id"].as_str().unwrap().to_string();
        let (status, said) = send(&r, key(request("POST", "/api/v1/characters")).header("content-type", "application/json").body(json_of(json!({ "name": "Odd", "voice": "nobody" }))).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        // A picture: what is not one is refused; a PNG is kept, and given back as it was.
        use base64::Engine as _;
        let png = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==").unwrap();
        let (status, _) = send(&r, key(request("PUT", &format!("/api/v1/characters/{id}/picture"))).body(Body::from("not a picture")).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, with) = send(&r, key(request("PUT", &format!("/api/v1/characters/{id}/picture"))).header("content-type", "image/png").body(Body::from(png.clone())).unwrap()).await;
        assert_eq!((status, with["picture"].as_str()), (StatusCode::OK, Some("image/png")));
        let got = r.clone().oneshot(key(request("GET", &format!("/api/v1/characters/{id}/picture"))).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(got.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(axum::body::to_bytes(got.into_body(), 1 << 20).await.unwrap().to_vec(), png);
        // Its file: a PNG card, named for it; brought back in, it is another character, its name made free, and its
        // model, which is not here, left for the default.
        let file = r.clone().oneshot(key(request("GET", &format!("/api/v1/characters/{id}/file"))).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(file.headers()[header::CONTENT_DISPOSITION], "attachment; filename=\"Mira.png\"");
        let card = axum::body::to_bytes(file.into_body(), 1 << 20).await.unwrap();
        let (status, brought) = send(&r, key(request("POST", "/api/v1/characters/import")).body(Body::from(card)).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{brought}");
        assert_eq!(brought["character"]["name"], "Mira (2)");
        assert_eq!((brought["character"]["instructions"].as_str(), brought["character"]["model"].as_str()), (Some("Be brief."), None));
        assert_eq!(brought["character"]["voice"], crate::voice::VOICES[2].id);
        assert_eq!(
            (&brought["character"]["greeting"], &brought["character"]["starters"], &brought["character"]["tools"]),
            (&json!("What shall we read?"), &json!(["Summarise a file"]), &json!(["files"]))
        );
        assert_eq!(brought["character"]["picture"], "image/png");
        let notes = brought["notes"].to_string();
        assert!(notes.contains("Mira (2)") && notes.contains("a-model-not-here"), "{notes}");
        let (status, _) = send(&r, key(request("POST", "/api/v1/characters/import")).body(Body::from("{}")).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        // Its picture taken away.
        let (_, without) = send(&r, key(request("DELETE", &format!("/api/v1/characters/{id}/picture"))).body(Body::empty()).unwrap()).await;
        assert!(without["picture"].is_null());
    }

    /// Voice's files over the API (V18): what each part is, nothing to stop, and only its own parts to remove.
    #[tokio::test]
    async fn voices_files_are_said_part_by_part_and_removed() {
        let home = crate::testing::TempDir::new("demido-api-voice");
        let (r, _, _) = app_at(&home);
        let key = |method: &str, at: &str| request(method, at).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap();
        std::fs::create_dir_all(home.join("voice")).unwrap();
        std::fs::write(home.join("voice/silero_vad.onnx.part"), "some of it").unwrap();
        let (status, now) = send(&r, key("GET", "/api/v1/voice")).await;
        assert_eq!(status, StatusCode::OK);
        let parts: Vec<_> = now["parts"].as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p["state"].as_str().unwrap(), p["needed"].as_bool().unwrap())).collect();
        assert_eq!(parts, [("hearing", "partly", true), ("speaking", "missing", true), ("voices", "missing", true), ("whisper", "missing", false)]);
        assert_eq!(send(&r, key("POST", "/api/v1/voice/download/stop")).await.0, StatusCode::OK, "nothing to stop is no fault");
        assert_eq!(send(&r, key("DELETE", "/api/v1/voice/files/everything")).await.0, StatusCode::NOT_FOUND);
        let (status, now) = send(&r, key("DELETE", "/api/v1/voice/files/all")).await;
        assert_eq!((status, &now["parts"][0]["state"]), (StatusCode::OK, &json!("missing")));
        assert!(!home.join("voice/silero_vad.onnx.part").exists());
    }

    #[tokio::test]
    async fn the_server_is_not_started_again_into_settings_it_would_not_start_with() {
        let (r, _, _) = app_and_log();
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");
        // A certificate from Let's Encrypt with no domain to get it for: refused before anything is started (F30).
        for (id, value) in [("server.remote", "127.0.0.1:0"), ("server.tls", "acme"), ("server.names", "")] {
            let (status, said) = send(&r, key(request("PUT", &format!("/api/v1/settings/{id}"))).body(Body::from(json!({ "value": value }).to_string())).unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{said}");
        }
        let (status, said) = send(&r, key(request("POST", "/api/v1/server/restart")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        assert!(said["error"]["message"].as_str().unwrap().contains("needs a domain"), "{said}");
    }

    #[tokio::test]
    async fn signing_in_from_elsewhere_needs_no_key_and_a_paired_device_cannot_change_how_one_signs_in() {
        let (r, _, _) = app_and_log();
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");
        // The ways in are open; what is behind them is not.
        let (status, here) = send(&r, request("GET", "/api/v1/sign-in").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!((here["this_computer"].as_bool(), here["passkeys_possible"].as_bool(), here["password"].as_bool()), (Some(true), Some(false), Some(false)));
        let (status, _) = send(&r, request("GET", "/api/v1/security").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, said) =
            send(&r, request("POST", "/api/v1/sign-in/password").header("content-type", "application/json").body(Body::from(r#"{"password":"anything at all here","code":"123456"}"#)).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        // A device pairs with a code made with the key, and its token gets in.
        let (status, made) = send(&r, key(request("POST", "/api/v1/security/pairing")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{made}");
        let (status, paired) =
            send(&r, request("POST", "/api/v1/pair").header("content-type", "application/json").body(Body::from(json!({ "code": made["code"], "name": "The laptop" }).to_string())).unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{paired}");
        let token = paired["token"].as_str().unwrap().to_string();
        let device = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {token}")).header("content-type", "application/json");
        let (status, security) = send(&r, device(request("GET", "/api/v1/security")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(security["devices"][0]["name"], "The laptop");
        assert_eq!(security["fresh"], false, "a device's token is never fresh enough to change how one signs in");
        let (status, said) = send(&r, device(request("POST", "/api/v1/security/pairing")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        let (status, said) = send(&r, device(request("PUT", "/api/v1/security/password")).body(Body::from(r#"{"password":"grey herons wade at dawn"}"#)).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        // With the key, the password is set; then the device lets itself go, and its token no longer gets in.
        let (status, _) = send(&r, key(request("PUT", "/api/v1/security/password")).body(Body::from(r#"{"password":"grey herons wade at dawn"}"#)).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(&r, device(request("DELETE", "/api/v1/pair")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(&r, device(request("GET", "/api/v1/security")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    /// A window keeps the event stream open for as long as it lives. The server must still be able to stop.
    #[tokio::test]
    async fn the_event_stream_carries_news_and_ends_when_the_server_stops() {
        let (r, _, events) = app_and_log();
        let res = r.clone().oneshot(request("GET", "/api/v1/events/stream").header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        events.append("test.kept", Some("a"), json!({})).unwrap();
        events.tell("test.told", Some("b"), json!({ "done": 1 }));
        events.tell(STOPPING, None, json!({ "kind": "restart" }));
        events.append("test.after", None, json!({})).unwrap();
        // The body ends by itself: reading it to the end would hang forever if the stream stayed open.
        let body = tokio::time::timeout(std::time::Duration::from_secs(5), axum::body::to_bytes(res.into_body(), 1 << 20)).await.expect("the stream ended").unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("event: test.kept") && text.contains("id: 1"), "{text}");
        // News that is told and not kept has no number to come back to.
        let told = text.split("\n\n").find(|block| block.contains("event: test.told")).expect("the told event arrived");
        assert!(!told.contains("id:"), "{told}");
        let last = text.split("\n\n").find(|block| block.contains("event: server.stopping")).expect("it is said that it stops");
        assert!(last.contains(r#""kind":"restart""#), "and why: {last}");
        assert!(!text.contains("test.after"), "nothing is sent after the stop");
    }

    /// A download can be larger than the memory that is free: it is given out piece by piece, as asked for, under its name.
    #[tokio::test]
    async fn a_download_is_given_a_piece_at_a_time() {
        let home = std::env::temp_dir().join(format!("demido-api-download-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        let app = app_whole(&home);
        let id = app.browser.has_downloaded("Pl\u{e4}ne \"1\".html", b"<script>0123456789</script>");
        let r = router(app);
        let ask = |b: axum::http::request::Builder| r.clone().oneshot(b.header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap());
        let whole = ask(request("GET", &format!("/api/v1/browser/downloads/{id}/file"))).await.unwrap();
        let h = |name: &str| whole.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        assert_eq!(
            (whole.status(), h("content-type").as_str(), h("x-content-type-options").as_str(), h("cache-control").as_str()),
            (StatusCode::OK, "application/octet-stream", "nosniff", "no-store")
        );
        assert!(h("content-security-policy").starts_with("sandbox"), "{}", h("content-security-policy"));
        assert_eq!(h("content-disposition"), "attachment; filename=\"Pl_ne _1_.html\"; filename*=UTF-8''Pl%C3%A4ne%20%221%22.html");
        assert_eq!(axum::body::to_bytes(whole.into_body(), 1 << 20).await.unwrap().as_ref(), b"<script>0123456789</script>");
        let part = ask(request("GET", &format!("/api/v1/browser/downloads/{id}/file")).header("range", "bytes=8-11")).await.unwrap();
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(axum::body::to_bytes(part.into_body(), 1 << 20).await.unwrap().as_ref(), b"0123");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn a_sessions_folder_is_listed_and_its_files_sent_never_as_a_page() {
        let home = std::env::temp_dir().join(format!("demido-api-folder-{}", uuid::Uuid::new_v4()));
        let work = home.join("work");
        std::fs::create_dir_all(home.join("models")).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(home.join("models/tiny.gguf"), b"not really a model").unwrap();
        std::fs::write(work.join("page.html"), "<script>alert(1)</script>").unwrap();
        std::fs::write(work.join("clip.mp4"), (0u8..100).collect::<Vec<u8>>()).unwrap();
        std::fs::write(home.join("secret.txt"), "not in the folder").unwrap();
        let (r, _, _) = app_at(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");
        let (_, made) = send(&r, key(request("POST", "/api/v1/sessions")).body(Body::from("{}")).unwrap()).await;
        let id = made["id"].as_str().unwrap().to_string();
        // No folder yet: nothing to list.
        assert_eq!(send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/files"))).body(Body::empty()).unwrap()).await.0, StatusCode::NOT_FOUND);
        let change = json!({ "folder": work.display().to_string() }).to_string();
        send(&r, key(request("PATCH", &format!("/api/v1/sessions/{id}"))).body(Body::from(change)).unwrap()).await;
        let (status, listed) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/files"))).body(Body::empty()).unwrap()).await;
        assert_eq!((status, listed["entries"].as_array().map(Vec::len)), (StatusCode::OK, Some(2)), "{listed}");
        // A page comes as text, and with the walls that keep it from being one.
        let res = r.clone().oneshot(key(request("GET", &format!("/api/v1/sessions/{id}/files/content?path=page.html"))).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let h = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        assert_eq!((h("content-type").as_str(), h("x-content-type-options").as_str()), ("text/plain; charset=utf-8", "nosniff"));
        assert!(h("content-security-policy").starts_with("sandbox"), "{}", h("content-security-policy"));
        // Part of a video, as a browser asks for it to move through it.
        let res = r.clone().oneshot(key(request("GET", &format!("/api/v1/sessions/{id}/files/content?path=clip.mp4"))).header("range", "bytes=10-19").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(res.headers().get("content-range").unwrap(), "bytes 10-19/100");
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        assert_eq!(bytes.as_ref(), (10u8..20).collect::<Vec<u8>>().as_slice());
        // Nothing outside the folder.
        let (status, _) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/files/content?path=../secret.txt"))).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test]
    async fn a_text_file_is_saved_from_the_window_only_over_the_version_it_opened() {
        let home = crate::testing::TempDir::new("demido-api-save");
        let work = home.join("work");
        std::fs::create_dir_all(home.join("models")).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(home.join("models/tiny.gguf"), b"not really a model").unwrap();
        std::fs::write(work.join("notes.md"), "# Notes\n").unwrap();
        std::fs::write(work.join("photo.png"), [0x89, b'P', b'N', b'G']).unwrap();
        let (r, _, _) = app_at(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}"));
        let (_, made) = send(&r, key(request("POST", "/api/v1/sessions")).header("content-type", "application/json").body(Body::from("{}")).unwrap()).await;
        let id = made["id"].as_str().unwrap().to_string();
        let change = json!({ "folder": work.display().to_string() }).to_string();
        send(&r, key(request("PATCH", &format!("/api/v1/sessions/{id}"))).header("content-type", "application/json").body(Body::from(change)).unwrap()).await;
        let at = |path: &str| format!("/api/v1/sessions/{id}/files/content?path={path}");
        let put = |path: &str, version: Option<&str>, text: &'static str| {
            let b = key(request("PUT", &at(path))).header("content-type", "text/plain; charset=utf-8");
            let b = match version {
                Some(v) => b.header("if-match", v),
                None => b,
            };
            b.body(Body::from(text)).unwrap()
        };

        // Opened: it comes with its version.
        let res = r.clone().oneshot(key(request("GET", &at("notes.md"))).body(Body::empty()).unwrap()).await.unwrap();
        let opened = res.headers().get("etag").unwrap().to_str().unwrap().to_string();
        assert_eq!(opened, crate::folder::version_of(b"# Notes\n"));
        assert!(res.headers().get("last-modified").unwrap().to_str().unwrap().ends_with(" GMT"));
        // A picture has none: it is not edited here.
        let res = r.clone().oneshot(key(request("GET", &at("photo.png"))).body(Body::empty()).unwrap()).await.unwrap();
        assert!(res.headers().get("etag").is_none());

        // Saved over the version opened.
        let (status, saved) = send(&r, put("notes.md", Some(&opened), "# Notes\n\nMore.\n")).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(std::fs::read_to_string(work.join("notes.md")).unwrap(), "# Notes\n\nMore.\n");
        assert_ne!(saved["version"], json!(opened));
        // The model writes it meanwhile; a save over the old version is refused, and nothing is lost.
        std::fs::write(work.join("notes.md"), "# The model's notes\n").unwrap();
        let (status, said) = send(&r, put("notes.md", saved["version"].as_str(), "# Mine\n")).await;
        assert_eq!((status, said["error"]["code"].as_str()), (StatusCode::PRECONDITION_FAILED, Some("changed")));
        assert_eq!(std::fs::read_to_string(work.join("notes.md")).unwrap(), "# The model's notes\n");
        // The person says to keep theirs.
        assert_eq!(send(&r, put("notes.md", Some("*"), "# Mine\n")).await.0, StatusCode::OK);
        assert_eq!(std::fs::read_to_string(work.join("notes.md")).unwrap(), "# Mine\n");
        // The person makes a file, and renames it; never over one that is there.
        let json_post = |path: &str, body: Value| key(request("POST", path)).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let (status, made) = send(&r, json_post(&format!("/api/v1/sessions/{id}/files"), json!({ "path": "drafts/plan.md" }))).await;
        assert_eq!((status, made["path"].as_str()), (StatusCode::OK, Some("drafts/plan.md")), "{made}");
        assert_eq!(send(&r, json_post(&format!("/api/v1/sessions/{id}/files"), json!({ "path": "drafts/plan.md" }))).await.0, StatusCode::CONFLICT);
        let (status, moved) = send(&r, json_post(&format!("/api/v1/sessions/{id}/files/rename"), json!({ "from": "drafts/plan.md", "to": "plan.md" }))).await;
        assert_eq!((status, moved["path"].as_str()), (StatusCode::OK, Some("plan.md")));
        assert_eq!(send(&r, json_post(&format!("/api/v1/sessions/{id}/files/rename"), json!({ "from": "plan.md", "to": "notes.md" }))).await.0, StatusCode::CONFLICT);
        // Deleted: kept, listed, and put back where it was.
        let (status, gone) = send(&r, key(request("DELETE", &format!("/api/v1/sessions/{id}/files?path=plan.md"))).body(Body::empty()).unwrap()).await;
        assert_eq!((status, gone["path"].as_str()), (StatusCode::OK, Some("plan.md")), "{gone}");
        assert!(!work.join("plan.md").exists());
        let (_, kept) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/files/deleted"))).body(Body::empty()).unwrap()).await;
        assert_eq!(kept[0]["id"], gone["id"]);
        let (status, back) = send(&r, json_post(&format!("/api/v1/sessions/{id}/files/deleted/{}/put-back", gone["id"].as_str().unwrap()), json!({}))).await;
        assert_eq!((status, back["path"].as_str()), (StatusCode::OK, Some("plan.md")));
        assert!(work.join("plan.md").exists());
        // Before choosing, the person can see what is different between the file now and their edit.
        let compare = key(request("POST", &format!("/api/v1/sessions/{id}/files/compare?path=notes.md"))).header("content-type", "text/plain").body(Body::from("# Mine\n\nMore.\n")).unwrap();
        let (status, compared) = send(&r, compare).await;
        assert_eq!((status, compared["stat"].as_str()), (StatusCode::OK, Some("+2 −0")), "{compared}");
        // A save that names no version is refused: it could overwrite what it never saw.
        assert_eq!(send(&r, put("notes.md", None, "# Blind\n")).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        // Only text, only inside.
        assert_eq!(send(&r, put("photo.png", Some("*"), "x")).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(send(&r, put("../models/tiny.gguf", Some("*"), "x")).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(std::fs::read(home.join("models/tiny.gguf")).unwrap(), b"not really a model");
        // More than 2 MB is taken: the most for any other request.
        let big: &'static str = Box::leak("a".repeat(3_000_000).into_boxed_str());
        assert_eq!(send(&r, put("notes.md", Some("*"), big)).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_sessions_artifacts_are_listed_with_their_versions_and_downloaded_under_their_name() {
        let home = crate::testing::TempDir::new("demido-api-artifacts");
        std::fs::create_dir_all(home.join("models")).unwrap();
        std::fs::write(home.join("models/tiny.gguf"), b"not really a model").unwrap();
        let (r, _, _, sessions) = app_with_sessions(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}"));
        let (_, made) = send(&r, key(request("POST", "/api/v1/sessions")).header("content-type", "application/json").body(Body::from("{}")).unwrap()).await;
        let (_, other) = send(&r, key(request("POST", "/api/v1/sessions")).header("content-type", "application/json").body(Body::from("{}")).unwrap()).await;
        let (id, other) = (made["id"].as_str().unwrap().to_string(), other["id"].as_str().unwrap().to_string());
        let first = sessions.make_artifact(&id, "Café menu.html", "<script>alert(1)</script><h1>Menu</h1>", None).unwrap();
        sessions.make_artifact(&id, "Café menu.html", "<h1>Menu</h1><p>Coffee</p>", None).unwrap();
        let a = first.artifact.id;

        let (status, listed) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/artifacts"))).body(Body::empty()).unwrap()).await;
        assert_eq!((status, listed[0]["name"].as_str(), listed[0]["versions"].as_i64(), listed[0]["shown_as"].as_str()), (StatusCode::OK, Some("Café menu.html"), Some(2), Some("html")));
        let (_, one) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/artifacts/{a}"))).body(Body::empty()).unwrap()).await;
        assert_eq!(one["versions"].as_array().map(Vec::len), Some(2));
        let (_, v1) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/artifacts/{a}/versions/1"))).body(Body::empty()).unwrap()).await;
        assert_eq!(v1["text"], json!("<script>alert(1)</script><h1>Menu</h1>"));

        // Downloaded under its name, and never a page with Demido's address.
        let res = r.clone().oneshot(key(request("GET", &format!("/api/v1/sessions/{id}/artifacts/{a}/versions/1/file"))).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let h = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        assert_eq!(h("content-disposition"), "attachment; filename=\"Caf_ menu.html\"; filename*=UTF-8''Caf%C3%A9%20menu.html");
        assert_eq!((h("content-type").as_str(), h("x-content-type-options").as_str()), ("text/plain; charset=utf-8", "nosniff"));
        assert!(h("content-security-policy").starts_with("sandbox"));

        // The person keeps part of an answer as a file: the same as a model's, and a new version by its name.
        let keep = |name: &str, text: &str| {
            key(request("POST", &format!("/api/v1/sessions/{id}/artifacts"))).header("content-type", "application/json").body(Body::from(json!({ "name": name, "text": text }).to_string())).unwrap()
        };
        let (status, kept) = send(&r, keep("Café menu.html", "<h1>Menu</h1><p>Tea</p>")).await;
        assert_eq!((status, kept["n"].as_i64(), kept["artifact"]["id"].as_str()), (StatusCode::OK, Some(3), Some(a.as_str())));
        assert_eq!(send(&r, keep("../out.md", "x")).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        // Put into the session's folder: not without a folder; a file that is there only when the person says so.
        let into = |body: Value| {
            key(request("POST", &format!("/api/v1/sessions/{id}/artifacts/{a}/versions/2/into-folder"))).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
        };
        assert_eq!(send(&r, into(json!({}))).await.0, StatusCode::NOT_FOUND, "the session has no folder yet");
        let work = home.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let change = json!({ "folder": work.display().to_string() }).to_string();
        send(&r, key(request("PATCH", &format!("/api/v1/sessions/{id}"))).header("content-type", "application/json").body(Body::from(change)).unwrap()).await;
        let (status, put) = send(&r, into(json!({}))).await;
        assert_eq!((status, put["path"].as_str(), put["shown_as"].as_str()), (StatusCode::OK, Some("Café menu.html"), Some("html")), "{put}");
        assert_eq!(std::fs::read_to_string(work.join("Café menu.html")).unwrap(), "<h1>Menu</h1><p>Coffee</p>");
        assert_eq!(send(&r, into(json!({}))).await.0, StatusCode::CONFLICT, "there now: not replaced unasked");
        assert_eq!(send(&r, into(json!({ "replace": true }))).await.0, StatusCode::OK);
        assert_eq!(send(&r, into(json!({ "path": "../out.html" }))).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        // Only through its own session; a version that is not there is not found.
        assert_eq!(send(&r, key(request("GET", &format!("/api/v1/sessions/{other}/artifacts/{a}"))).body(Body::empty()).unwrap()).await.0, StatusCode::NOT_FOUND);
        assert_eq!(send(&r, key(request("GET", &format!("/api/v1/sessions/{id}/artifacts/{a}/versions/4"))).body(Body::empty()).unwrap()).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_session_is_made_spoken_in_read_renamed_and_deleted() {
        // A model file, and no runtime to run it: everything works up to the answer, which says what is missing.
        let home = std::env::temp_dir().join(format!("demido-api-sessions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(home.join("models")).unwrap();
        std::fs::write(home.join("models/tiny.gguf"), b"not really a model").unwrap();
        let (r, _, events) = app_at(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");

        let (status, made) = send(&r, key(request("POST", "/api/v1/sessions")).body(Body::from("{}")).unwrap()).await;
        assert_eq!((status, made["model"].as_str(), made["title"].as_str()), (StatusCode::OK, Some("tiny"), Some("New session")));
        let id = made["id"].as_str().unwrap().to_string();
        let (status, _) = send(&r, key(request("POST", "/api/v1/sessions")).body(Body::from(r#"{"model":"no-such"}"#)).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, turn) = send(&r, key(request("POST", &format!("/api/v1/sessions/{id}/messages"))).body(Body::from(r#"{"content":"Hello there"}"#)).unwrap()).await;
        assert_eq!((status, turn["said"]["content"].as_str(), turn["answer"]["state"].as_str()), (StatusCode::ACCEPTED, Some("Hello there"), Some("answering")));
        let (status, _) = send(&r, key(request("POST", &format!("/api/v1/sessions/{id}/messages"))).body(Body::from(r#"{"content":"  "}"#)).unwrap()).await;
        assert!(status == StatusCode::UNPROCESSABLE_ENTITY || status == StatusCode::CONFLICT);

        // The answer ends by itself: there is no runtime, and it says so in the message.
        let mut detail = Value::Null;
        for _ in 0..300 {
            detail = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}"))).body(Body::empty()).unwrap()).await.1;
            if detail["answering"] == false {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(detail["session"]["title"], "Hello there");
        let told = detail["instructions"].as_str().unwrap();
        assert!(told.starts_with("Today's date: ") && told.ends_with(crate::chat::INSTRUCTIONS), "the day, and how to answer: {told}");
        assert!(detail["tools_told"].as_str().unwrap().contains("- none(): No tool is needed."), "what the model is shown of the tools is not hidden either");
        assert_eq!(detail["tasks"], json!([]));
        assert!(detail["writing"].is_null() && detail.get("writing").is_some(), "nothing is being written any more");
        let answer = &detail["messages"][1];
        assert_eq!(answer["state"], "failed");
        assert!(answer["problem"].as_str().unwrap().contains("No model runtime is installed"), "{answer}");
        assert!(events.after(0, 50).unwrap().iter().any(|e| e.kind == "message.failed"));

        let (status, renamed) = send(&r, key(request("PATCH", &format!("/api/v1/sessions/{id}"))).body(Body::from(r#"{"title":"Greetings"}"#)).unwrap()).await;
        assert_eq!((status, renamed["title"].as_str()), (StatusCode::OK, Some("Greetings")));
        let (_, list) = send(&r, key(request("GET", "/api/v1/sessions")).body(Body::empty()).unwrap()).await;
        assert_eq!((list.as_array().unwrap().len(), list[0]["messages"].as_u64()), (1, Some(2)));
        let (status, _) = send(&r, key(request("POST", &format!("/api/v1/sessions/{id}/stop"))).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(&r, key(request("DELETE", &format!("/api/v1/sessions/{id}"))).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(&r, key(request("GET", &format!("/api/v1/sessions/{id}"))).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test]
    async fn what_the_api_says_is_never_kept_by_a_browser() {
        let (r, _) = app();
        for path in ["/api/v1/health", "/api/v1/settings", "/api/v1/nothing-here"] {
            let res = r.clone().oneshot(request("GET", path).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()).await.unwrap();
            assert_eq!(res.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()), Some("no-store"), "{path}");
        }
    }

    #[tokio::test]
    async fn the_server_is_stopped_only_with_the_key() {
        let (r, _, events) = app_and_log();
        let (status, _) = send(&r, request("POST", "/api/v1/server/stop").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, said) = send(&r, request("POST", "/api/v1/server/stop").header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()).await;
        assert_eq!((status, said), (StatusCode::ACCEPTED, json!(true)));
        assert!(events.latest(5).unwrap().iter().any(|e| e.kind == "server.stop_asked"));
    }

    #[tokio::test]
    async fn health_is_open_and_everything_else_needs_the_key() {
        let (r, _) = app();
        let (status, body) = send(&r, request("GET", "/api/v1/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
        let (status, body) = send(&r, request("GET", "/api/v1/settings").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], "no_key");
        let (status, _) = send(&r, request("GET", "/api/v1/settings").header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_sentence_is_read_as_a_schedule_before_anything_is_made() {
        let (r, _) = app();
        let key = format!("Bearer {KEY}");
        let post = |path: &str, body: Value| request("POST", path).header("authorization", &key).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let (status, read) = send(&r, post("/api/v1/schedules/understand", json!({ "text": "Give me my email report every morning at 7" }))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (read["what"].as_str(), read["when"]["kind"].as_str(), read["when"]["at"].as_str(), read["when_said"].as_str()),
            (Some("Give me my email report"), Some("daily"), Some("07:00"), Some("Every day at 07:00"))
        );
        let (_, list) = send(&r, request("GET", "/api/v1/schedules").header("authorization", &key).body(Body::empty()).unwrap()).await;
        assert_eq!(list, json!([]), "reading it made nothing");
        // Too often is refused, before any session is made.
        let (status, body) = send(&r, post("/api/v1/schedules", json!({ "said": "x", "what": "Check", "when": { "kind": "every", "minutes": 5 } }))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body["error"]["message"].as_str().unwrap().contains("at most every 15 minutes"));
        let (status, _) = send(&r, request("GET", "/api/v1/schedules/nope").header("authorization", &key).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = send(&r, post("/api/v1/schedules/nope/run", json!({}))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // Those deleted have a list of their own, and are no schedule called "deleted".
        let (status, gone) = send(&r, request("GET", "/api/v1/schedules/deleted").header("authorization", &key).body(Body::empty()).unwrap()).await;
        assert_eq!((status, gone), (StatusCode::OK, json!([])));
        for path in ["skip", "restore"] {
            let (status, _) = send(&r, post(&format!("/api/v1/schedules/nope/{path}"), json!({}))).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        let (status, _) = send(&r, request("GET", "/api/v1/schedules/nope/runs?before=x").header("authorization", &key).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // Mail a sentence asks for is offered only where there is an account to read.
        assert_eq!(read["gives"], json!([]));
    }

    #[tokio::test]
    async fn a_foreign_host_is_refused() {
        let (r, _) = app();
        let req = axum::http::Request::builder().uri("/api/v1/health").header("host", "evil.example").body(Body::empty()).unwrap();
        let (status, body) = send(&r, req).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"]["code"], "wrong_host");
        // HTTP/2 (HTTPS) has no Host header: its name is the request's authority, and it is held to the same list.
        let h2 = |uri: &str| axum::http::Request::builder().uri(uri).version(axum::http::Version::HTTP_2).body(Body::empty()).unwrap();
        assert_eq!(send(&r, h2("https://evil.example:7341/api/v1/health")).await.0, StatusCode::FORBIDDEN);
        assert_eq!(send(&r, h2("https://127.0.0.1:7341/api/v1/health")).await.0, StatusCode::OK);
        // With neither, nothing.
        assert_eq!(send(&r, axum::http::Request::builder().uri("/api/v1/health").body(Body::empty()).unwrap()).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_setting_can_be_changed_read_and_reset_and_it_is_logged() {
        let (r, _) = app();
        let key = format!("Bearer {KEY}");
        let put = request("PUT", "/api/v1/settings/events.keepDays").header("authorization", &key).header("content-type", "application/json").body(Body::from(r#"{"value":30}"#)).unwrap();
        let (status, body) = send(&r, put).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["value"], 30);
        assert_eq!(body["changed"], true);

        let bad = request("PUT", "/api/v1/settings/events.keepDays").header("authorization", &key).header("content-type", "application/json").body(Body::from(r#"{"value":"soon"}"#)).unwrap();
        let (status, body) = send(&r, bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "invalid");

        let (status, _) = send(&r, request("GET", "/api/v1/settings/no.such").header("authorization", &key).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (_, body) = send(&r, request("DELETE", "/api/v1/settings/events.keepDays").header("authorization", &key).body(Body::empty()).unwrap()).await;
        assert_eq!(body["changed"], false);

        let (_, log) = send(&r, request("GET", "/api/v1/events?after=0").header("authorization", &key).body(Body::empty()).unwrap()).await;
        let kinds: Vec<&str> = log.as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["setting.changed", "setting.changed"]);
    }

    #[tokio::test]
    async fn a_browser_gets_in_with_a_one_use_link_and_may_only_change_things_from_our_own_pages() {
        let (r, auth) = app();
        let session = auth.a_session();
        let cookie = format!("{COOKIE}={session}");
        let (status, _) = send(&r, request("GET", "/api/v1/settings").header("cookie", &cookie).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        // A change triggered by another site carries the cookie but not our origin.
        let foreign = request("DELETE", "/api/v1/settings/events.keepDays").header("cookie", &cookie).header("origin", "https://evil.example").body(Body::empty()).unwrap();
        assert_eq!(send(&r, foreign).await.0, StatusCode::FORBIDDEN);
        let own = request("DELETE", "/api/v1/settings/events.keepDays").header("cookie", &cookie).header("origin", "http://127.0.0.1:7341").body(Body::empty()).unwrap();
        assert_eq!(send(&r, own).await.0, StatusCode::OK);
    }

    /// Every WebSocket of the API: what answers it, and its address.
    const SOCKETS: [(&str, &str); 9] = [
        ("browser_place_live", "/browser/places/{owner}/live"),
        ("events_socket", "/events/socket"),
        ("linked_call_pictures", "/linked/{id}/calls/{call}/video"),
        ("linked_call_signaling", "/linked/{id}/calls/{call}/signaling"),
        ("linked_call_voice", "/linked/{id}/calls/{call}/voice"),
        ("session_browser_live", "/sessions/{id}/browser/live"),
        ("voice_dictate", "/voice/dictate"),
        ("voice_read", "/voice/read"),
        ("voice_talk", "/voice/talk"),
    ];

    #[tokio::test]
    async fn a_page_of_another_program_opens_no_socket_with_the_persons_cookie() {
        let (r, auth) = app();
        let cookie = format!("{COOKIE}={}", auth.a_session());
        let asked = |at: &str| {
            let at = at.replace(['{', '}'], "");
            request("GET", &format!("/api/v1{at}"))
                .header("connection", "Upgrade")
                .header("upgrade", "websocket")
                .header("sec-websocket-version", "13")
                .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        };
        for (_, at) in SOCKETS {
            let with_cookie = || asked(at).header("cookie", &cookie);
            // Another site, a page at another port of this computer (whose requests bring the cookie), and one that does not say.
            for origin in [Some("https://evil.example"), Some("http://127.0.0.1:5173"), Some("http://localhost:7341"), Some("null"), None] {
                let req = origin.map_or_else(with_cookie, |o| with_cookie().header("origin", o)).body(Body::empty()).unwrap();
                let (status, said) = send(&r, req).await;
                assert_eq!((status, &said["error"]["code"]), (StatusCode::FORBIDDEN, &json!("wrong_origin")), "{at} from {origin:?}");
            }
            // Our own page, and a program with the key, get to the socket itself: only the connection under it is missing here.
            let own = with_cookie().header("origin", "http://127.0.0.1:7341").body(Body::empty()).unwrap();
            assert_eq!(send(&r, own).await.0, StatusCode::UPGRADE_REQUIRED, "{at}");
            let program = asked(at).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap();
            assert_eq!(send(&r, program).await.0, StatusCode::UPGRADE_REQUIRED, "{at}");
            assert_eq!(send(&r, asked(at).body(Body::empty()).unwrap()).await.0, StatusCode::UNAUTHORIZED, "{at}");
        }
    }

    /// The list above holds every one there is: read from the source, so that a new one is not forgotten.
    #[test]
    fn every_socket_of_the_api_is_in_the_list() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![src.join("api.rs")];
        files.extend(std::fs::read_dir(src.join("api")).unwrap().flatten().map(|e| e.path()));
        // With one kind of line end: Windows has the other in its copy of the source.
        let code: String = files.iter().map(|f| std::fs::read_to_string(f).unwrap().replace("\r\n", "\n").split("#[cfg(test)]").next().unwrap().to_string()).collect();
        let mut found: Vec<(&str, &str)> = Vec::new();
        for handler in code.split("async fn ").skip(1) {
            let (name, rest) = handler.split_once('(').unwrap();
            if !rest.split(" {\n").next().unwrap().contains("WebSocketUpgrade") {
                continue;
            }
            let routed = code.lines().find(|l| l.contains(&format!("get({name})")) || l.contains(&format!("::{name})"))).unwrap_or_else(|| panic!("{name} has no address"));
            found.push((name, routed.split('"').nth(1).unwrap()));
        }
        found.sort();
        assert_eq!(found, SOCKETS);
        // None is made another way than by a handler of its own, and each ends when who opened it is let in no more.
        assert_eq!(code.matches(".on_upgrade(").count(), SOCKETS.len());
        assert_eq!(code.matches("who.for_as_long(app, ").count() + code.matches("who.gone(app)))").count(), SOCKETS.len());
    }

    /// The window's way to the news, through the guard and over a real connection.
    #[tokio::test]
    async fn a_window_with_the_cookie_follows_the_news_over_a_socket() {
        use tokio_tungstenite::tungstenite::{Message as Heard, client::IntoClientRequest};
        let (r, auth, events) = app_and_log();
        let cookie = format!("{COOKIE}={}", auth.a_session());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, r).await });
        let open = async |origin: &'static str| {
            let mut ask = "ws://127.0.0.1:7341/api/v1/events/socket".into_client_request().unwrap();
            ask.headers_mut().insert("cookie", cookie.parse().unwrap());
            ask.headers_mut().insert("origin", origin.parse().unwrap());
            tokio_tungstenite::client_async(ask, tokio::net::TcpStream::connect(at).await.unwrap()).await
        };
        assert!(open("http://127.0.0.1:5173").await.is_err());
        let (mut window, _) = open("http://127.0.0.1:7341").await.unwrap();
        let mut next = async || match window.next().await {
            Some(Ok(Heard::Text(text))) => Some(serde_json::from_str::<Event>(&text).unwrap()),
            _ => None,
        };
        while next().await.is_none_or(|e| e.kind != crate::events::HERE) {}
        events.append("setting.changed", Some("look.theme"), json!({ "to": "dark" })).unwrap();
        let e = next().await.unwrap();
        assert_eq!((e.kind.as_str(), e.seq, &e.data["to"]), ("setting.changed", 1, &json!("dark")));
    }

    /// A session is asked for when a stream or a socket is opened, and never again: each must end when it is taken back.
    #[tokio::test]
    async fn a_browser_that_is_signed_out_hears_nothing_more_and_the_others_do() {
        use tokio_tungstenite::tungstenite::{Message as Heard, client::IntoClientRequest};
        let (r, auth, events) = app_and_log();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let served = r.clone();
        tokio::spawn(async move { axum::serve(listener, served).await });
        let open = async |cookie: &str| {
            let mut ask = "ws://127.0.0.1:7341/api/v1/events/socket".into_client_request().unwrap();
            ask.headers_mut().insert("cookie", cookie.parse().unwrap());
            ask.headers_mut().insert("origin", "http://127.0.0.1:7341".parse().unwrap());
            tokio_tungstenite::client_async(ask, tokio::net::TcpStream::connect(at).await.unwrap()).await.unwrap().0
        };
        let cookie = |session: String| format!("{COOKIE}={session}");
        let (stays, goes) = (cookie(auth.a_session()), cookie(auth.a_session()));
        let (mut stays_open, mut ends) = (open(&stays).await, open(&goes).await);
        let stream = r.clone().oneshot(request("GET", "/api/v1/events/stream").header("cookie", &goes).body(Body::empty()).unwrap()).await.unwrap();

        let (_, security) = send(&r, request("GET", "/api/v1/security").header("cookie", &stays).body(Body::empty()).unwrap()).await;
        let browsers = security["browsers"].as_array().unwrap();
        assert_eq!((browsers.len(), &browsers[0]["this"], &browsers[1]["this"]), (2, &json!(true), &json!(false)));
        let out = |id: &str| request("DELETE", &format!("/api/v1/security/browsers/{id}")).header("cookie", &stays).header("origin", "http://127.0.0.1:7341").body(Body::empty()).unwrap();
        let id = browsers[1]["id"].as_str().unwrap();
        assert_eq!(send(&r, out(id)).await, (StatusCode::OK, json!(true)));
        assert_eq!(send(&r, out(id)).await, (StatusCode::OK, json!(false)));
        assert_eq!(send(&r, request("GET", "/api/v1/settings").header("cookie", &goes).body(Body::empty()).unwrap()).await.0, StatusCode::UNAUTHORIZED);

        let soon = std::time::Duration::from_secs(10);
        let why = tokio::time::timeout(soon, async {
            loop {
                match ends.next().await {
                    Some(Ok(Heard::Close(why))) => break why.map(|w| u16::from(w.code)),
                    Some(Ok(_)) => {}
                    _ => break None,
                }
            }
        });
        assert_eq!(why.await.expect("it ends"), Some(1008));
        tokio::time::timeout(soon, axum::body::to_bytes(stream.into_body(), 1 << 20)).await.expect("the stream ends too").unwrap();
        events.append("setting.changed", Some("look.theme"), json!({ "to": "dark" })).unwrap();
        let heard = tokio::time::timeout(soon, async {
            while let Some(Ok(said)) = stays_open.next().await {
                if let Heard::Text(text) = said
                    && text.contains("setting.changed")
                {
                    return true;
                }
            }
            false
        });
        assert!(heard.await.expect("the other is still told"));
    }

    #[tokio::test]
    async fn a_link_for_another_browser_needs_a_recent_sign_in_and_a_device_makes_none() {
        let (r, auth, _) = app_and_log();
        let own = |cookie: &str| request("POST", "/api/v1/session/link").header("cookie", cookie).header("origin", "http://127.0.0.1:7341").body(Body::empty()).unwrap();
        let cookie = format!("{COOKIE}={}", auth.a_session());
        let (status, link) = send(&r, own(&cookie)).await;
        assert_eq!(status, StatusCode::OK, "{link}");
        // Its session comes as a cookie of its own, and is as old as the one it was made with.
        let entered = r
            .clone()
            .oneshot(request("GET", link["path"].as_str().unwrap()).header("user-agent", "Mozilla/5.0 (X11; Linux x86_64; rv:147.0) Gecko/20100101 Firefox/147.0").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(entered.status(), StatusCode::SEE_OTHER);
        let theirs = entered.headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_string();
        assert_eq!(auth.browsers(Some(&theirs))[0].name, "Firefox on Linux");
        auth.later(crate::signin::FRESH);
        for old in [&cookie, &theirs] {
            let (status, said) = send(&r, own(old)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
            assert!(said["error"]["message"].as_str().unwrap().contains("recent sign-in"), "{said}");
        }
        // The key makes one whenever it is asked; a paired device's token never does.
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");
        assert_eq!(send(&r, key(request("POST", "/api/v1/session/link")).body(Body::from(r#"{"app":true}"#)).unwrap()).await.0, StatusCode::OK);
        let (_, made) = send(&r, key(request("POST", "/api/v1/security/pairing")).body(Body::empty()).unwrap()).await;
        let pair = Body::from(json!({ "code": made["code"], "name": "The laptop" }).to_string());
        let (_, paired) = send(&r, request("POST", "/api/v1/pair").header("content-type", "application/json").body(pair).unwrap()).await;
        let device = format!("Bearer {}", paired["token"].as_str().unwrap());
        let (status, said) = send(&r, request("POST", "/api/v1/session/link").header("authorization", &device).body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "or a lost laptop would let itself in as a browser, for thirty days: {said}");
    }

    /// F40: signed out is out at once, for a download as for the news: what is still coming breaks off, and does not pass
    /// for the whole file. Whoever has the key is given all of it.
    #[tokio::test]
    async fn a_download_breaks_off_when_its_browser_is_signed_out() {
        const SIZE: usize = 3_000_000;
        let home = crate::testing::TempDir::new("demido-api-download");
        let (r, auth, _, sessions) = app_with_sessions(&home);
        let folder = home.join("work");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("film.mp4"), vec![7u8; SIZE]).unwrap();
        let session = sessions.create(Some("Films"), "small").unwrap();
        sessions.set_folder(&session.id, Some(&folder.display().to_string())).unwrap();
        let film = async |who: &str, what: &str| {
            let res = r.clone().oneshot(request("GET", &format!("/api/v1/sessions/{}/files/content?path=film.mp4", session.id)).header(who, what).body(Body::empty()).unwrap()).await.unwrap();
            assert_eq!((res.status(), res.headers()[header::CONTENT_LENGTH].to_str().unwrap()), (StatusCode::OK, SIZE.to_string().as_str()));
            res.into_body().into_data_stream()
        };
        let cookie = format!("{COOKIE}={}", auth.a_session());
        let (mut theirs, mut by_key) = (film("cookie", &cookie).await, film("authorization", &format!("Bearer {KEY}")).await);
        assert!(theirs.next().await.unwrap().is_ok() && by_key.next().await.unwrap().is_ok());
        assert!(auth.sign_out(&auth.browsers(Some(&cookie))[0].id).is_some());
        assert!(theirs.next().await.expect("not as if it had come to its end").is_err());
        assert!(theirs.next().await.is_none());
        let mut rest = 0;
        while let Some(piece) = by_key.next().await {
            rest += piece.unwrap().len();
        }
        assert!(rest > SIZE / 2, "{rest}");
    }

    /// The same where the answer is still being found: a file fetched from a service, say. What was to be done is done, and
    /// says so.
    #[tokio::test]
    async fn what_is_found_after_its_browser_was_signed_out_is_not_given() {
        let home = crate::testing::TempDir::new("demido-api-slow");
        let app = app_whole(&home);
        let auth = app.auth.clone();
        let out = {
            let auth = auth.clone();
            // Signed out while this is being answered.
            move || async move {
                for browser in auth.browsers(None) {
                    auth.sign_out(&browser.id);
                }
                "a letter"
            }
        };
        let r = Router::new().route("/api/v1/slow", get(out.clone()).post(out)).layer(middleware::from_fn_with_state(app, guard));
        for (method, status) in [("GET", StatusCode::UNAUTHORIZED), ("POST", StatusCode::OK)] {
            let cookie = format!("{COOKIE}={}", auth.a_session());
            let ask = request(method, "/api/v1/slow").header("cookie", cookie).header("origin", "http://127.0.0.1:7341").body(Body::empty()).unwrap();
            let res = r.clone().oneshot(ask).await.unwrap();
            assert_eq!(res.status(), status);
            let said = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
            assert_eq!(said == "a letter", status == StatusCode::OK, "{said:?}");
        }
    }

    /// F40, I42: a window of a browser that was signed out is none any more, open or closed, and what was asked from it is
    /// asked of no other.
    #[tokio::test]
    async fn a_window_of_a_browser_that_was_signed_out_is_asked_nothing_and_nor_is_another_in_its_place() {
        let home = crate::testing::TempDir::new("demido-api-windows");
        let app = app_whole(&home);
        let (auth, desk) = (app.auth.clone(), app.desk.clone());
        let r = router(app);
        let window = async |method: &str, name: &str, cookie: &str| {
            let ask = request(method, "/api/v1/desk/window").header("x-demido-window", name).header("cookie", cookie).header("origin", "http://127.0.0.1:7341");
            assert_eq!(send(&r, ask.body(Body::empty()).unwrap()).await.0, StatusCode::NO_CONTENT);
        };
        let (mine, theirs) = (format!("{COOKIE}={}", auth.a_session()), format!("{COOKIE}={}", auth.a_session()));
        window("PUT", "their-open-one", &theirs).await;
        window("PUT", "their-closed-one", &theirs).await;
        window("DELETE", "their-closed-one", &theirs).await;
        let out = |cookie: &str| auth.sign_out(&auth.browsers(Some(cookie))[0].id).unwrap();
        let ask = async |from: &str| tokio::time::timeout(std::time::Duration::from_millis(100), desk.ask(from, &crate::desk::Do::See)).await;
        window("PUT", "the-one-of-mine", &mine).await;
        assert!(desk.any() && ask("their-closed-one").await.is_err(), "signed in, a closed one's place is taken: that one is waited for");
        out(&theirs);
        for from in ["their-open-one", "their-closed-one"] {
            let said = ask(from).await.expect("nobody is waited for").unwrap_err();
            assert!(said.contains("no window of Demido is open"), "{from}: {said}");
        }
        window("PUT", "the-one-of-mine", &mine).await;
        out(&mine);
        assert!(!desk.any());
    }

    /// F40: a browser that was signed out is out. What it made to let another in, a link or a code to pair with, would let
    /// it back in.
    #[tokio::test]
    async fn what_a_browser_made_to_let_another_in_goes_when_it_is_signed_out() {
        let (r, auth, _) = app_and_log();
        let own = |cookie: &str, path: &str| request("POST", path).header("cookie", cookie).header("origin", "http://127.0.0.1:7341").body(Body::empty()).unwrap();
        let by_key = |method: &str, path: &str| request(method, path).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap();
        let pair = |made: &Value| {
            let body = json!({ "code": made["code"], "name": "The laptop" }).to_string();
            request("POST", "/api/v1/pair").header("content-type", "application/json").body(Body::from(body)).unwrap()
        };
        for all_of_them in [false, true] {
            let cookie = format!("{COOKIE}={}", auth.a_session());
            let (_, link) = send(&r, own(&cookie, "/api/v1/session/link")).await;
            let (_, code) = send(&r, own(&cookie, "/api/v1/security/pairing")).await;
            let (_, of_the_key) = send(&r, by_key("POST", "/api/v1/security/pairing")).await;
            let id = auth.browsers(Some(&cookie))[0].id.clone();
            let signs_out = if all_of_them { by_key("POST", "/api/v1/security/browsers/sign-out") } else { by_key("DELETE", &format!("/api/v1/security/browsers/{id}")) };
            assert_eq!(send(&r, signs_out).await.0, StatusCode::OK);
            let entered = r.clone().oneshot(request("GET", link["path"].as_str().unwrap()).body(Body::empty()).unwrap()).await.unwrap();
            assert_eq!(entered.status(), StatusCode::FORBIDDEN);
            assert_eq!(send(&r, pair(&code)).await.0, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(send(&r, pair(&of_the_key)).await.0, StatusCode::OK, "what the key made stays");
        }
    }

    #[tokio::test]
    async fn too_many_wrong_tries_say_how_long_to_wait() {
        let (r, _, _) = app_and_log();
        let try_one = || request("POST", "/api/v1/pair").header("content-type", "application/json").body(Body::from(r#"{"code":"AAAA-BBBB-CCCC","name":"x"}"#)).unwrap();
        for _ in 0..5 {
            assert_eq!(send(&r, try_one()).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        }
        let held = r.clone().oneshot(try_one()).await.unwrap();
        assert_eq!(held.status(), StatusCode::TOO_MANY_REQUESTS);
        let after: u64 = held.headers()[header::RETRY_AFTER].to_str().unwrap().parse().unwrap();
        let said: Value = serde_json::from_slice(&axum::body::to_bytes(held.into_body(), 1 << 20).await.unwrap()).unwrap();
        assert_eq!((said["error"]["code"].as_str(), said["error"]["retry_after_s"].as_u64()), (Some("too_fast"), Some(after)));
        assert!((890..=900).contains(&after), "{after}");
        // Any other problem says nothing of waiting.
        let (_, other) = send(&r, request("GET", "/api/v1/settings").body(Body::empty()).unwrap()).await;
        assert!(other["error"].get("retry_after_s").is_none(), "{other}");
    }

    #[tokio::test]
    async fn keys_go_in_with_their_accounts_and_never_come_out() {
        let home = std::env::temp_dir().join(format!("demido-api-vault-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        let (r, _, events) = app_at(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");
        let add = |label: &str, secret: &str| key(request("POST", "/api/v1/providers/openrouter/accounts")).body(Body::from(json!({ "label": label, "key": secret }).to_string())).unwrap();
        let (status, work) = send(&r, add("Work", "sk-or-v1-test-not-a-real-key-7f3a")).await;
        assert_eq!((status, work["key"]["ends_with"].as_str(), work["key"]["kept_in"].as_str(), work["is_default"].as_bool()), (StatusCode::CREATED, Some("7f3a"), Some("file"), Some(true)));
        let (status, mine) = send(&r, add("Personal", "sk-or-v1-test-not-a-real-key-9b2c")).await;
        assert_eq!((status, mine["is_default"].as_bool()), (StatusCode::CREATED, Some(false)));
        // Two accounts cannot have one name.
        assert_eq!(send(&r, add("work", "sk-or-v1-test-not-a-real-key-0000")).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        // Nowhere the API answers, and nowhere in the log, is a value.
        for path in ["/api/v1/vault", "/api/v1/providers", "/api/v1/events?after=0"] {
            let (status, said) = send(&r, key(request("GET", path)).body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert!(!said.to_string().contains("not-a-real-key"), "{path}: {said}");
        }
        let (_, providers) = send(&r, key(request("GET", "/api/v1/providers")).body(Body::empty()).unwrap()).await;
        let openrouter = providers.as_array().unwrap().iter().find(|p| p["id"] == "openrouter").unwrap();
        let labels: Vec<&str> = openrouter["accounts"].as_array().unwrap().iter().map(|a| a["label"].as_str().unwrap()).collect();
        assert_eq!((labels, openrouter["spent_usd"].as_f64()), (vec!["Work", "Personal"], Some(0.0)));
        // The second becomes the default; the first is deleted, key and all.
        let mine_at = format!("/api/v1/providers/openrouter/accounts/{}", mine["id"].as_str().unwrap());
        let (status, changed) = send(&r, key(request("PATCH", &mine_at)).body(Body::from(r#"{"default":true}"#)).unwrap()).await;
        assert_eq!((status, changed["is_default"].as_bool()), (StatusCode::OK, Some(true)));
        let work_at = format!("/api/v1/providers/openrouter/accounts/{}", work["id"].as_str().unwrap());
        assert_eq!(send(&r, key(request("DELETE", &work_at)).body(Body::empty()).unwrap()).await.0, StatusCode::OK);
        let (_, vault) = send(&r, key(request("GET", "/api/v1/vault")).body(Body::empty()).unwrap()).await;
        assert_eq!(vault["keys"].as_array().unwrap().iter().map(|k| k["ends_with"].as_str().unwrap()).collect::<Vec<_>>(), vec!["9b2c"]);
        // A provider Demido does not know of has no accounts.
        let (status, _) = send(&r, key(request("POST", "/api/v1/providers/bank/accounts")).body(Body::from(r#"{"key":"0123456789abcdef"}"#)).unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let kinds: Vec<String> = events.after(0, 50).unwrap().into_iter().map(|e| e.kind).collect();
        assert!(kinds.contains(&"provider.account.added".to_string()) && kinds.contains(&"provider.account.removed".to_string()), "{kinds:?}");
        // A model elsewhere that was not chosen cannot be given to a session.
        let (status, said) = send(&r, key(request("POST", "/api/v1/sessions")).body(Body::from(r#"{"model":"anthropic/claude-opus-5-5"}"#)).unwrap()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        assert!(said["error"]["message"].as_str().unwrap().contains("not chosen"), "{said}");
        std::fs::remove_dir_all(home).ok();
    }

    /// A model server of the person's own over the API: where it leads, added, its models, changed, removed.
    #[tokio::test]
    async fn a_model_server_of_ones_own_is_added_changed_and_removed() {
        use crate::providers::own::tests::Stand;
        let home = crate::testing::TempDir::new("demido-api-own-servers");
        let (r, _, events) = app_at(&home);
        let stand = Stand::new(crate::providers::own::OwnKind::Vllm).await;
        const SECRET: &str = "own-server-key-not-real";
        stand.now().key = Some(SECRET);
        let ask = async |method: &str, path: &str, body: Value| {
            let b = request(method, path).header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json");
            let (status, said) = send(&r, b.body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) }).unwrap()).await;
            assert!(!said.to_string().contains(SECRET), "{path}: {said}");
            (status, said)
        };
        assert_eq!(ask("GET", "/api/v1/own-servers", Value::Null).await, (StatusCode::OK, json!([])));
        let (status, leads) = ask("POST", "/api/v1/own-servers/where", json!({ "address": "192.168.1.9:1234" })).await;
        assert_eq!((status, leads), (StatusCode::OK, json!({ "address": "http://192.168.1.9:1234", "place": "home", "unencrypted": false })));
        assert_eq!(ask("POST", "/api/v1/own-servers/where", json!({ "address": "ftp://x" })).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        let (status, said) = ask("POST", "/api/v1/own-servers", json!({ "address": stand.address })).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(said["error"]["message"].as_str().unwrap().contains("wants a key"), "{said}");
        assert_eq!(ask("POST", "/api/v1/own-servers", json!({ "address": "127.0.0.1:9" })).await.0, StatusCode::BAD_GATEWAY);
        let (status, added) = ask("POST", "/api/v1/own-servers", json!({ "address": stand.address, "key": SECRET, "name": "Workshop" })).await;
        assert_eq!(
            (status, &added["id"], &added["kind"], &added["place"], &added["state"], &added["key"]["ends_with"]),
            (StatusCode::CREATED, &json!("workshop"), &json!("vllm"), &json!("here"), &json!("ready"), &json!("real"))
        );
        let model = &added["models"][0];
        assert_eq!((&model["facts"]["id"], &model["facts"]["unknown"], &model["most_context"]), (&json!("own/workshop/Qwen/Qwen3-8B"), &json!(["images", "thinking"]), &Value::Null));

        // A session begins with its model, as with any other.
        let (status, session) = ask("POST", "/api/v1/sessions", json!({ "model": "own/workshop/Qwen/Qwen3-8B" })).await;
        assert_eq!((status.is_success(), &session["model"]), (true, &json!("own/workshop/Qwen/Qwen3-8B")));

        let (status, now) = ask("PUT", "/api/v1/own-servers/workshop/models", json!({ "model": "Qwen/Qwen3-8B", "chosen": false, "said": { "images": true } })).await;
        assert_eq!(
            (status, &now["models"][0]["facts"]["chosen"], &now["models"][0]["facts"]["takes"], &now["models"][0]["said"]["images"]),
            (StatusCode::OK, &json!(false), &json!(["images"]), &json!(true))
        );
        assert_eq!(ask("PUT", "/api/v1/own-servers/workshop/models", json!({ "model": "none" })).await.0, StatusCode::NOT_FOUND);
        assert_eq!(ask("PATCH", "/api/v1/own-servers/workshop", json!({ "name": "Shed" })).await.1["name"], "Shed");
        assert_eq!(ask("POST", "/api/v1/own-servers/workshop/look", Value::Null).await.1["state"], "ready");
        assert_eq!(ask("DELETE", "/api/v1/own-servers/workshop", Value::Null).await.0, StatusCode::OK);
        for (method, path) in [("DELETE", "/api/v1/own-servers/workshop"), ("PATCH", "/api/v1/own-servers/workshop"), ("POST", "/api/v1/own-servers/workshop/look")] {
            assert_eq!(ask(method, path, json!({})).await.0, StatusCode::NOT_FOUND, "{method} {path}");
        }
        assert_eq!(ask("GET", "/api/v1/vault", Value::Null).await.1["keys"], json!([]));
        ask("GET", "/api/v1/events?after=0", Value::Null).await;
        let kinds: Vec<String> = events.after(0, 50).unwrap().into_iter().map(|e| e.kind).filter(|k| k.starts_with("provider.own.")).collect();
        assert_eq!(kinds, ["provider.own.added", "provider.own.model", "provider.own.changed", "provider.own.removed"]);
        // And it is in the API's description of itself.
        let doc = ask("GET", "/api/v1/openapi.json", Value::Null).await.1;
        assert!(doc["paths"]["/api/v1/own-servers/{id}/models"]["put"].is_object() && doc["components"]["schemas"]["OwnServer"].is_object());
    }

    #[tokio::test]
    async fn the_approval_tool_speaks_mcp_and_a_token_of_no_turn_is_refused() {
        let (r, _) = app();
        let call = |body: Value| request("POST", "/programs/approve/no-such-turn").header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        // No key is needed (the token is the key), but the host must be this server.
        let (status, said) = send(&r, call(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }))).await;
        assert_eq!((status, said["result"]["protocolVersion"].as_str(), said["result"]["serverInfo"]["name"].as_str()), (StatusCode::OK, Some("2025-06-18"), Some("demido")));
        let (status, _) = send(&r, call(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let (_, said) = send(&r, call(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))).await;
        assert_eq!(said["result"]["tools"][0]["name"], "approve");
        let (_, said) =
            send(&r, call(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "approve", "arguments": { "tool_name": "Bash", "input": { "command": "rm -rf /" } } } })))
                .await;
        let answer: Value = serde_json::from_str(said["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(answer["behavior"], "deny");
        let foreign =
            axum::http::Request::builder().method("POST").uri("/programs/approve/x").header("host", "evil.example").header("content-type", "application/json").body(Body::from("{}")).unwrap();
        assert_eq!(send(&r, foreign).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn the_api_describes_itself() {
        let (r, _) = app();
        let (status, doc) = send(&r, request("GET", "/api/v1/openapi.json").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert!(doc["paths"]["/api/v1/settings/{id}"]["put"].is_object(), "the settings path is missing from the description");
        assert_eq!(doc["info"]["version"], VERSION);
    }

    /// The description holds one schema of a name: of two types with the same one, a client would read the other's fields.
    /// Such a type is given a name of its own there (`#[schema(as = …)]`).
    #[test]
    fn no_two_schemas_of_the_api_share_a_name() {
        fn sources(dir: &std::path::Path, all: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                match e.path() {
                    p if p.is_dir() => sources(&p, all),
                    p if p.extension().is_some_and(|x| x == "rs") => all.push(p),
                    _ => {}
                }
            }
        }
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut named: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let mut lines = text.lines().map(str::trim).enumerate();
            while let Some((_, line)) = lines.next() {
                if !(line.starts_with("#[derive(") && line.contains("ToSchema")) {
                    continue;
                }
                let mut own = None;
                for (n, line) in lines.by_ref() {
                    own = line.split_once("schema(as = ").and_then(|(_, a)| a.split([',', ')']).next()).map(str::to_string).or(own);
                    let mut words = line.split(|c: char| !c.is_alphanumeric() && c != '_').skip_while(|w| !matches!(*w, "struct" | "enum"));
                    if !line.starts_with(['/', '#']) && words.next().is_some() {
                        let name = own.take().unwrap_or_else(|| words.next().unwrap().to_string());
                        named.entry(name).or_default().push(format!("{}:{}", file.display(), n + 1));
                        break;
                    }
                }
            }
        }
        assert!(named.len() > 300, "the types are found: {}", named.len());
        named.retain(|_, places| places.len() > 1);
        assert!(named.is_empty(), "{named:#?}");
        // And the description names them so.
        let doc = serde_json::to_value(document()).unwrap();
        let has = |schema: &str, field: &str| doc["components"]["schemas"][schema]["properties"][field].is_object();
        assert!(has("LinkedAccount", "send_read") && has("EmailAccount", "imap_host") && has("LinkedStep", "problem"));
    }

    /// A vault kept in step whose other folder lost many files waits for the person (DECISIONS I10): the window is told
    /// why, and their yes is for what they were shown.
    #[tokio::test]
    async fn a_vault_that_waits_says_why_and_goes_on_with_the_persons_yes() {
        let outer = crate::testing::TempDir::new("demido-api-held");
        let (home, vault) = (outer.join("demido"), outer.join("Obsidian"));
        std::fs::create_dir_all(home.join("models")).unwrap();
        std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
        for i in 0..12 {
            std::fs::write(vault.join(format!("{i}.md")), format!("note {i}")).unwrap();
        }
        let (r, _, _, _) = app_with_sessions(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}"));
        let with = |method: &str, path: &str, body: Value| key(request(method, path)).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let get = |path: &str| key(request("GET", path)).body(Body::empty()).unwrap();
        let (status, made) = send(&r, with("POST", "/api/v1/places/import", json!({ "from": vault.display().to_string(), "keep_in_step": true }))).await;
        assert_eq!((status, made["files"].as_u64(), made["left"].as_array().map(Vec::len)), (StatusCode::OK, Some(12), Some(0)), "{made}");
        let id = made["place"]["id"].as_str().unwrap().to_string();
        let mine = PathBuf::from(made["place"]["path"].as_str().unwrap());
        for i in 0..11 {
            std::fs::remove_file(vault.join(format!("{i}.md"))).unwrap();
        }
        let step = format!("/api/v1/places/{id}/step");
        let (status, said) = send(&r, with("POST", &step, json!({}))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{said}");
        assert!(mine.join("0.md").exists());
        let (_, listed) = send(&r, get("/api/v1/places")).await;
        let place = listed["places"].as_array().unwrap().iter().find(|p| p["id"] == id.as_str()).unwrap();
        let held = &place["in_step"]["held"];
        assert_eq!((held["why"].as_str(), held["side"].as_str(), held["deletes_here"].as_u64()), (Some("many"), Some("there"), Some(11)), "{place}");
        assert_eq!(said["error"]["message"], held["message"]);
        assert_eq!(send(&r, with("POST", &format!("{step}?go_on=not-it"), json!({}))).await.0, StatusCode::CONFLICT);
        let (status, done) = send(&r, with("POST", &format!("{step}?go_on={}", held["go_on"].as_str().unwrap()), json!({}))).await;
        assert_eq!((status, done["deleted_here"].as_array().map(Vec::len)), (StatusCode::OK, Some(11)), "{done}");
        assert!(!mine.join("0.md").exists() && mine.join("11.md").exists());
        let (_, listed) = send(&r, get("/api/v1/places")).await;
        let place = listed["places"].as_array().unwrap().iter().find(|p| p["id"] == id.as_str()).unwrap();
        assert!(place["in_step"]["held"].is_null() && place["in_step"]["at"].as_i64() > Some(0), "{place}");
    }

    /// A folder moved from a place to another goes whole: hidden files and links too.
    #[tokio::test]
    async fn a_folder_moved_to_another_place_takes_all_it_holds() {
        let outer = crate::testing::TempDir::new("demido-api-across");
        let home = outer.join("demido");
        std::fs::create_dir_all(home.join("models")).unwrap();
        for (path, text) in [("one/project/a.txt", "a"), ("one/project/.git/HEAD", "ref"), ("one/project/node_modules/x.js", "x"), ("one/project/.env", "secret"), ("two/there.txt", "t")] {
            std::fs::create_dir_all(outer.join(path).parent().unwrap()).unwrap();
            std::fs::write(outer.join(path), text).unwrap();
        }
        std::fs::create_dir_all(outer.join("one/project/empty")).unwrap();
        let (r, _, _, _) = app_with_sessions(&home);
        let post =
            |path: &str, body: Value| request("POST", path).header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let mut ids = Vec::new();
        for name in ["one", "two"] {
            let (_, place) = send(&r, post("/api/v1/places", json!({ "path": outer.join(name).display().to_string() }))).await;
            ids.push(place["id"].as_str().unwrap().to_string());
        }
        let go = |to: &str, copy: bool| post(&format!("/api/v1/places/{}/files/move", ids[0]), json!({ "from": "project", "to_place": ids[1], "to": to, "copy": copy }));
        for (to, copy) in [("in/copied", true), ("moved", false)] {
            let (status, said) = send(&r, go(to, copy)).await;
            assert_eq!(status, StatusCode::OK, "{said}");
            let at = outer.join("two").join(to);
            for path in ["a.txt", ".git/HEAD", "node_modules/x.js", ".env", "empty"] {
                assert!(at.join(path).exists(), "{to}/{path}");
            }
            assert_eq!(outer.join("one/project/.git/HEAD").exists(), copy);
        }
        assert_eq!(send(&r, go("moved", false)).await.0, StatusCode::NOT_FOUND);
    }

    /// Files reaches only the places added and the vaults (DECISIONS I8, I9): a vault opened where it is, its notes
    /// and links, a move that keeps the links leading where they did, a file moved between places, a deletion kept,
    /// and Demido's own folder out of reach through a place that holds it.
    #[tokio::test]
    async fn files_reach_the_places_added_and_a_vault_is_read_as_obsidians() {
        let outer = crate::testing::TempDir::new("demido-api-places");
        let home = outer.join("demido");
        let vault = outer.join("Notes");
        for (path, text) in [("Home.md", "[[Inertia]] and [[Missing]] #start"), ("physics/Inertia.md", "Back to [[Home]]."), (".obsidian/app.json", "{}")] {
            std::fs::create_dir_all(vault.join(path).parent().unwrap()).unwrap();
            std::fs::write(vault.join(path), text).unwrap();
        }
        std::fs::create_dir_all(home.join("models")).unwrap();
        let (r, _, _, _) = app_with_sessions(&home);
        let key = |b: axum::http::request::Builder| b.header("authorization", format!("Bearer {KEY}"));
        let with = |method: &str, path: &str, body: Value| key(request(method, path)).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        let get = |path: &str| key(request("GET", path)).body(Body::empty()).unwrap();

        let (status, opened) = send(&r, with("POST", "/api/v1/places", json!({ "path": vault.display().to_string(), "kind": "vault" }))).await;
        assert_eq!((status, opened["obsidian"].as_bool()), (StatusCode::OK, Some(true)), "{opened}");
        let id = opened["id"].as_str().unwrap().to_string();
        let (_, listed) = send(&r, get("/api/v1/places")).await;
        let kinds: Vec<&str> = listed["places"].as_array().unwrap().iter().map(|p| p["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["vault", "vault"], "Demido's own vault, then the one opened");
        let (_, files) = send(&r, get(&format!("/api/v1/places/{id}/files"))).await;
        let names: Vec<&str> = files["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["physics", "Home.md"], "Obsidian's own folder is hidden");
        let (_, all) = send(&r, get(&format!("/api/v1/places/{id}/files?hidden=true"))).await;
        assert_eq!(all["entries"].as_array().unwrap().len(), 3);

        let (_, notes) = send(&r, get(&format!("/api/v1/places/{id}/notes"))).await;
        assert_eq!(notes["notes"].as_array().unwrap().len(), 2, "{notes}");
        let (_, home_note) = send(&r, get(&format!("/api/v1/places/{id}/notes/note?path=Home.md"))).await;
        assert_eq!(home_note["backlinks"][0]["from"], "physics/Inertia.md");
        let missing = home_note["links"].as_array().unwrap().iter().find(|l| l["target"] == "Missing").unwrap();
        assert_eq!((missing["to"].clone(), missing["would_be"].as_str()), (Value::Null, Some("Missing.md")));
        assert_eq!(home_note["tags"], json!(["start"]));

        // Moved within the vault: the links to it lead to it still.
        let (status, moved) = send(&r, with("POST", &format!("/api/v1/places/{id}/files/move"), json!({ "from": "physics/Inertia.md", "to": "Laws/First law.md" }))).await;
        assert_eq!((status, moved["links_updated"].as_u64()), (StatusCode::OK, Some(1)), "{moved}");
        assert_eq!(std::fs::read_to_string(vault.join("Home.md")).unwrap(), "[[First law]] and [[Missing]] #start");
        let (_, graph) = send(&r, get(&format!("/api/v1/places/{id}/notes/graph"))).await;
        assert!(graph["links"].as_array().unwrap().iter().any(|e| e["source"] == "Home.md" && e["target"] == "Laws/First law.md"), "{graph}");
        let (_, found) = send(&r, get(&format!("/api/v1/places/{id}/notes/search?q=back"))).await;
        assert_eq!(found[0]["path"], "Laws/First law.md");
        let (_, resolved) = send(&r, get(&format!("/api/v1/places/{id}/notes/resolve?link=First%20law&from=Home.md"))).await;
        assert_eq!(resolved["to"], "Laws/First law.md");

        // A place that holds Demido's own folder: added, and Demido's folder kept out of it.
        let (status, around) = send(&r, with("POST", "/api/v1/places", json!({ "path": outer.display().to_string(), "name": "Everything" }))).await;
        assert_eq!(status, StatusCode::OK, "{around}");
        let around_id = around["id"].as_str().unwrap().to_string();
        let (_, files) = send(&r, get(&format!("/api/v1/places/{around_id}/files"))).await;
        let names: Vec<&str> = files["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Notes"], "Demido's own folder is not shown");
        assert_eq!(send(&r, get(&format!("/api/v1/places/{around_id}/files?path=demido"))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(send(&r, with("POST", "/api/v1/places", json!({ "path": home.display().to_string() }))).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        // A file dropped into one place, moved to another, deleted there and kept.
        let up = key(request("PUT", &format!("/api/v1/places/{around_id}/files/upload?path=pic.png"))).body(Body::from(vec![1u8, 2, 3])).unwrap();
        assert_eq!(send(&r, up).await.0, StatusCode::OK);
        let (status, across) = send(&r, with("POST", &format!("/api/v1/places/{around_id}/files/move"), json!({ "from": "pic.png", "to_place": id, "to": "pics/pic.png" }))).await;
        assert_eq!(status, StatusCode::OK, "{across}");
        assert!(vault.join("pics/pic.png").exists() && !outer.join("pic.png").exists());
        let (status, gone) = send(&r, key(request("DELETE", &format!("/api/v1/places/{id}/files?path=pics/pic.png"))).body(Body::empty()).unwrap()).await;
        assert_eq!((status, gone["kept"].as_bool()), (StatusCode::OK, Some(true)), "{gone}");
        let (_, deleted) = send(&r, get(&format!("/api/v1/places/{id}/files/deleted"))).await;
        assert_eq!(deleted.as_array().unwrap().len(), 1);

        // Forgotten: Files no longer shows it, and nothing in it was touched.
        assert_eq!(send(&r, key(request("DELETE", &format!("/api/v1/places/{id}"))).body(Body::empty()).unwrap()).await.0, StatusCode::OK);
        assert!(vault.join("Home.md").exists() && vault.join(".obsidian/app.json").exists());
        assert_eq!(send(&r, get(&format!("/api/v1/places/{id}/files"))).await.0, StatusCode::NOT_FOUND);
    }

    /// Two folders as places of Files, and what asks for things in them (DECISIONS I53 to I60).
    async fn two_places(name: &str) -> (crate::testing::TempDir, Router, String, String) {
        let outer = crate::testing::TempDir::new(name);
        for folder in ["demido/models", "one", "two"] {
            std::fs::create_dir_all(outer.join(folder)).unwrap();
        }
        let (r, _, _, _) = app_with_sessions(&outer.join("demido"));
        let mut ids = Vec::new();
        for name in ["one", "two"] {
            let (status, place) = send(&r, posted("/api/v1/places", json!({ "path": outer.join(name).display().to_string() }))).await;
            assert_eq!(status, StatusCode::OK, "{place}");
            ids.push(place["id"].as_str().unwrap().to_string());
        }
        let two = ids.pop().unwrap();
        (outer, r, ids.pop().unwrap(), two)
    }
    fn posted(path: &str, body: Value) -> axum::http::Request<Body> {
        request("POST", path).header("authorization", format!("Bearer {KEY}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
    }
    fn got(path: &str) -> axum::http::Request<Body> {
        request("GET", path).header("authorization", format!("Bearer {KEY}")).body(Body::empty()).unwrap()
    }

    /// A folder of thousands: all of it, in parts of one reading, in the order asked for; and not sent again unchanged.
    #[tokio::test]
    async fn a_folder_of_thousands_comes_whole_in_parts_and_in_order() {
        let (outer, r, one, _) = two_places("demido-api-thousands").await;
        for i in 0..2_300 {
            std::fs::write(outer.join(format!("one/Day {i}.txt")), "").unwrap();
        }
        let at = format!("/api/v1/places/{one}/files");
        let (_, first) = send(&r, got(&at)).await;
        let mark = first["mark"].as_str().unwrap();
        assert_eq!((first["entries"].as_array().unwrap().len(), first["more"].as_u64(), first["all"].as_u64()), (2_000, Some(300), Some(2_300)));
        // One that comes while the parts are fetched does not shift them.
        std::fs::write(outer.join("one/A new one.txt"), "").unwrap();
        let (_, rest) = send(&r, got(&format!("{at}?from=2000&mark={mark}"))).await;
        assert_eq!((rest["entries"].as_array().unwrap().len(), rest["more"].as_u64()), (300, Some(0)));
        let names: Vec<&str> = [&first, &rest].iter().flat_map(|l| l["entries"].as_array().unwrap()).map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, (0..2_300).map(|i| format!("Day {i}.txt")).collect::<Vec<_>>());
        let (_, down) = send(&r, got(&format!("{at}?down=true&most=1"))).await;
        assert_eq!((down["entries"][0]["name"].as_str(), down["more"].as_u64()), (Some("Day 2299.txt"), Some(2_300)));
        let mark = send(&r, got(&at)).await.1["mark"].as_str().unwrap().to_string();
        let (_, same) = send(&r, got(&format!("{at}?mark={mark}"))).await;
        assert_eq!((same["same"].as_bool(), same["entries"].as_array().map(Vec::len)), (Some(true), Some(0)));
    }

    /// Asked first, then done, then undone; and an undo that is over says so.
    #[tokio::test]
    async fn files_are_brought_deleted_and_undone_over_the_address() {
        let (outer, r, one, two) = two_places("demido-api-bring").await;
        for (path, text) in [("one/a.txt", "new"), ("two/a.txt", "old")] {
            std::fs::write(outer.join(path), text).unwrap();
        }
        let is = |path: &str| std::fs::read_to_string(outer.join(path)).ok();
        let mut wanted = json!({ "things": [{ "place": one, "path": "a.txt" }], "to_place": two });
        let (status, asked) = send(&r, posted("/api/v1/files/bring", wanted.clone())).await;
        assert_eq!((status, asked["there"][0]["old"]["size"].as_u64(), is("two/a.txt").as_deref()), (StatusCode::OK, Some(3), Some("old")), "{asked}");
        wanted["there"] = json!({ "a.txt": "replace" });
        let (_, done) = send(&r, posted("/api/v1/files/bring", wanted)).await;
        assert_eq!((is("one/a.txt"), is("two/a.txt").as_deref()), (None, Some("new")), "{done}");
        let (_, undone) = send(&r, posted("/api/v1/files/undo", json!({ "ids": [done["undo"]] }))).await;
        assert_eq!((is("one/a.txt").as_deref(), is("two/a.txt").as_deref()), (Some("new"), Some("old")), "{undone}");
        assert_eq!(send(&r, posted("/api/v1/files/undo", json!({ "ids": [done["undo"]] }))).await.0, StatusCode::NOT_FOUND);
        let (_, gone) = send(&r, posted("/api/v1/files/delete", json!({ "things": [{ "place": one, "path": "a.txt" }, { "place": two, "path": "a.txt" }] }))).await;
        assert_eq!((gone["gone"].as_array().map(Vec::len), is("one/a.txt")), (Some(2), None), "{gone}");
        send(&r, posted("/api/v1/files/undo", json!({ "ids": [gone["undo"]] }))).await;
        assert_eq!((is("one/a.txt").as_deref(), is("two/a.txt").as_deref()), (Some("new"), Some("old")));
        // Demido's own folder does not go anywhere, nor does what holds it.
        let (_, around) = send(&r, posted("/api/v1/places", json!({ "path": outer.display().to_string(), "name": "Everything" }))).await;
        let (_, no) = send(&r, posted("/api/v1/files/delete", json!({ "things": [{ "place": around["id"], "path": "demido" }], "for_good": true }))).await;
        assert_eq!((no["gone"].as_array().map(Vec::len), no["failed"].as_array().map(Vec::len)), (Some(0), Some(1)), "{no}");
        assert!(outer.join("demido/models").exists());
    }

    /// Names that are no text, that turn the reading round, or break the line: listed, opened, moved, deleted, and put
    /// back, each by the path its listing gives.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn awkward_names_are_listed_opened_moved_and_deleted_as_any_other() {
        use std::os::unix::ffi::OsStrExt;
        let (outer, r, one, two) = two_places("demido-api-names").await;
        let long = "\u{65e5}".repeat(85);
        let names: Vec<&[u8]> = vec![b"not \xff text.txt", "line\nbreak.txt".as_bytes(), "photo\u{202e}gnp.txt".as_bytes(), b"same.txt", b"Same.txt", long.as_bytes(), b"a%b?c#d&e.txt", b" space "];
        for name in &names {
            std::fs::write(outer.join("one").join(std::ffi::OsStr::from_bytes(name)), name).unwrap();
        }
        let url = |place: &str, what: &str, path: &str| format!("/api/v1/places/{place}/files{what}?path={}", percent_encoding::utf8_percent_encode(path, percent_encoding::NON_ALPHANUMERIC));
        let (_, listed) = send(&r, got(&url(&one, "", ""))).await;
        let paths: Vec<String> = listed["entries"].as_array().unwrap().iter().map(|e| e["path"].as_str().unwrap().to_string()).collect();
        assert_eq!(paths.len(), names.len());
        for path in &paths {
            let res = r.clone().oneshot(got(&url(&one, "/content", path))).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{path:?}");
            let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
            assert!(names.contains(&&bytes[..]), "{path:?} is the file of that name");
        }
        let all: Vec<Value> = paths.iter().map(|p| json!({ "place": one, "path": p })).collect();
        let (_, moved) = send(&r, posted("/api/v1/files/bring", json!({ "things": all, "to_place": two, "to_folder": "" }))).await;
        assert_eq!((moved["entries"].as_array().map(Vec::len), moved["failed"].as_array().map(Vec::len)), (Some(names.len()), Some(0)), "{moved}");
        for name in &names {
            assert_eq!(&std::fs::read(outer.join("two").join(std::ffi::OsStr::from_bytes(name))).unwrap(), name, "its name is the very same");
        }
        let all: Vec<Value> = moved["entries"].as_array().unwrap().iter().map(|e| json!({ "place": two, "path": e["entry"]["path"] })).collect();
        let (_, gone) = send(&r, posted("/api/v1/files/delete", json!({ "things": all }))).await;
        assert_eq!(gone["gone"].as_array().map(Vec::len), Some(names.len()), "{gone}");
        assert_eq!(std::fs::read_dir(outer.join("two")).unwrap().count(), 0);
        send(&r, posted("/api/v1/files/undo", json!({ "ids": [gone["undo"]] }))).await;
        for name in &names {
            assert_eq!(&std::fs::read(outer.join("two").join(std::ffi::OsStr::from_bytes(name))).unwrap(), name);
        }
    }

    /// A search answers as it finds, one JSON to a line; an archive is made, looked in and taken apart; and a program
    /// opens only for a window at this computer.
    #[tokio::test]
    async fn files_are_searched_packed_and_opened_only_here() {
        let (outer, r, one, two) = two_places("demido-api-search-files").await;
        std::fs::create_dir_all(outer.join("one/beds")).unwrap();
        std::fs::write(outer.join("one/beds/north.md"), "leeks\nno slugs yet\n").unwrap();
        let res = r.clone().oneshot(got(&format!("/api/v1/places/{one}/files/search?q=slugs&inside=true"))).await.unwrap();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let says: Vec<Value> = bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|l| serde_json::from_slice(l).unwrap()).collect();
        let found = says.iter().find_map(|s| s.get("found")).unwrap();
        assert_eq!((found["entry"]["path"].as_str(), found["lines"][0]["line"].as_u64()), (Some("beds/north.md"), Some(2)), "{says:?}");
        assert!(says.last().unwrap().get("over").is_some());

        let (status, packed) = send(&r, posted("/api/v1/files/pack", json!({ "things": [{ "place": one, "path": "beds" }], "to_place": two, "name": "beds" }))).await;
        assert_eq!(status, StatusCode::OK, "{packed}");
        let zip = packed["entry"]["path"].as_str().unwrap();
        let (_, inside) = send(&r, got(&format!("/api/v1/places/{two}/files/archive?path={zip}"))).await;
        assert!(inside["entries"].as_array().unwrap().iter().any(|e| e["path"] == "beds/north.md"), "{inside}");
        let (_, out) = send(&r, posted(&format!("/api/v1/places/{two}/files/unpack"), json!({ "path": zip }))).await;
        let folder = out["entry"]["path"].as_str().unwrap_or_else(|| panic!("{out}"));
        assert!(outer.join("two").join(folder).join("north.md").exists() || outer.join("two").join(folder).join("beds/north.md").exists());
        let res = r
            .clone()
            .oneshot(got(&format!("/api/v1/files/packed?things={}", percent_encoding::utf8_percent_encode(&json!([{ "place": one, "path": "beds" }]).to_string(), percent_encoding::NON_ALPHANUMERIC))))
            .await
            .unwrap();
        assert_eq!(res.headers()["content-disposition"].to_str().unwrap().split(';').next(), Some("attachment"));
        assert!(axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap().starts_with(b"PK"));

        let open = |path: &str| posted(&format!("/api/v1/places/{one}/files/open"), json!({ "path": path, "how": "open" }));
        assert_eq!(send(&r, open("beds/north.md")).await.0, StatusCode::FORBIDDEN, "nobody knows where this window is");
        std::fs::write(outer.join("one/run.sh"), "#!/bin/sh\n").unwrap();
        let mut here = open("run.sh");
        here.extensions_mut().insert(axum::extract::ConnectInfo(Peer("127.0.0.1:5000".parse().unwrap())));
        assert_eq!(send(&r, here).await.0, StatusCode::UNPROCESSABLE_ENTITY, "a script is not run");
    }
}
