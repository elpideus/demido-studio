//! An MCP server reached over HTTP (DECISIONS C22): "Streamable HTTP", as MCP 2026-07-28 has it, and as 2025-11-25 has
//! it for older servers.
//!
//! - **Modern**: each request is a POST of its own, with its version, its method and what it names in headers too, so
//!   that what stands between can route it. The answer is JSON, or a stream of events that ends with it. There is no
//!   session, and nothing to resume: closing the stream is how a request is stopped.
//! - **Legacy**: greeted once (`initialize`), after which it may give a session, sent with every request until the
//!   server forgets it (404) and a new one is begun. A stream that breaks is taken up again where it was
//!   (`Last-Event-ID`), a request is stopped by saying so, and a session is given back when it is no longer used.
//!
//! **Where a request may go.** To the public internet over https only, unless the person said that this server is on
//! this computer or their own network; checked as pages are (`web::guard`): the address as written, and again the
//! number its name leads to. A server that sends Demido on elsewhere is not followed: what is sent holds what a model
//! wrote, and the sign-in, and both are for the server the person added.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};
use url::Url;

use super::talk::{self, Answered, Clock, Era, Facts, Heard, How, LEGACY, MODERN, MOST_ANSWER};
use crate::web::guard;
use crate::{Error, Result};

/// How much of an answer that is not one is read, to find a server's error in it.
const MOST_ERROR: usize = 64_000;
/// How long a server's session is kept when nothing is asked of it.
const SESSION_KEPT: Duration = Duration::from_secs(15 * 60);
/// How often a stream that broke is taken up again before it is given up, and how long the longest wait before it is.
const TAKEN_UP_AT_MOST: u32 = 5;
const WAITS_AT_MOST: Duration = Duration::from_secs(30);

/// Whom a request goes to, and as whom.
#[derive(Clone, Debug, Default)]
pub(super) struct To {
    /// The server's name, for its session and for what is said of it.
    pub name: String,
    pub address: String,
    /// The person said that it is on this computer or their own network.
    pub near: bool,
    /// The person's sign-in there.
    pub token: Option<String>,
    /// Headers of the person's own, such as a key.
    pub headers: Vec<(String, String)>,
    /// Who asks: a Demido session, or the person trying it. Each has a session of its own at a legacy server.
    pub who: String,
}

/// What a server says when it wants a sign-in, or more than it gave (`WWW-Authenticate`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Challenge {
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
}

/// Why a request came to nothing.
#[derive(Debug)]
pub(super) enum Wrong {
    /// It wants a sign-in, or takes this one no more (401).
    SignIn(Challenge),
    /// The sign-in does not reach this far (403, `insufficient_scope`).
    More(Challenge),
    Other(Error),
}

impl From<Error> for Wrong {
    fn from(e: Error) -> Self {
        Wrong::Other(e)
    }
}

/// A legacy server that was greeted: its session, if it gave one, and the version it speaks.
#[derive(Clone, Debug)]
struct Open {
    id: Option<String>,
    facts: Facts,
    used: Instant,
}

pub(super) struct Http {
    /// Reaches only the public internet, whatever a name leads to.
    public: reqwest::Client,
    /// Reaches what the person said is near.
    near: reqwest::Client,
    open: Mutex<HashMap<(String, String), Open>>,
    /// Addresses on this computer that count as public: a test's, and a development build's.
    stand_ins: Arc<Vec<String>>,
    next: std::sync::atomic::AtomicI64,
}

fn authority(url: &Url) -> String {
    match (url.host_str(), url.port_or_known_default()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        _ => String::new(),
    }
}

/// Whether two addresses are of one place: the same scheme, name and port.
pub(super) fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default()
}

/// A server's address, read strictly.
pub(super) fn address(written: &str) -> Result<Url> {
    let written = written.trim();
    if written.is_empty() {
        return Err(Error::Invalid("Give the server's address, such as https://mcp.example.com/mcp.".into()));
    }
    let mut url = guard::address(written).map_err(|why| Error::Invalid(format!("{}.", capital(&why))))?;
    url.set_fragment(None);
    Ok(url)
}

pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The name of the server in what is said of it: its host, never its whole address, which may hold a key.
pub(super) fn host(address: &str) -> String {
    Url::parse(address).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "The server".into())
}

/// Words for a request that did not arrive. The address is left out: it may hold a key of the person's.
fn not_reached(at: &Url, e: reqwest::Error) -> Error {
    let e = e.without_url();
    let said = crate::refused::whole(&e);
    let host = at.host_str().unwrap_or("The server").to_string();
    if said.contains(guard::NOT_PUBLIC) {
        return near_refused(&host);
    }
    if e.is_timeout() {
        return Error::Net(crate::refused::logged(format!("{host} did not answer in time."), &said));
    }
    crate::refused::not_reached(&host, &e)
}

fn near_refused(host: &str) -> Error {
    Error::Invalid(format!("{host} {}. If that is right, turn on \"It is on this computer or my own network\" and try again.", guard::NOT_PUBLIC))
}

impl Http {
    pub(super) fn new(stand_ins: Vec<String>) -> Self {
        // No redirect is followed: `Http::sent` says so to the person.
        let builder = || reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(Duration::from_secs(8)).referer(false).redirect(reqwest::redirect::Policy::none());
        Self {
            public: builder().dns_resolver(Arc::new(guard::PublicOnly)).build().expect("a client can be made"),
            near: builder().no_proxy().build().expect("a client can be made"),
            open: Mutex::default(),
            stand_ins: Arc::new(stand_ins),
            next: std::sync::atomic::AtomicI64::new(1),
        }
    }

    /// The client that may ask an address, or why none may. `beside`: the address of a server the person said is on
    /// their own network, when that is what leads here: its own computer is then near too, and no other.
    pub(super) fn may_ask(&self, url: &Url, beside: Option<&Url>) -> Result<&reqwest::Client> {
        if self.stand_ins.contains(&authority(url)) {
            return Ok(&self.near);
        }
        let host = url.host_str().unwrap_or_default();
        if guard::is_local(url) || beside.is_some_and(|b| b.host_str() == url.host_str()) {
            return match beside {
                Some(b) if b.host_str() == url.host_str() => Ok(&self.near),
                _ => Err(near_refused(host)),
            };
        }
        if url.scheme() != "https" {
            return Err(Error::Invalid(format!("{host} is asked for over http, where anyone on the way can read what is sent and the sign-in with it. Give its address with https.")));
        }
        Ok(&self.public)
    }

    fn client_of(&self, to: &To, url: &Url) -> Result<&reqwest::Client> {
        self.may_ask(url, to.near.then_some(url))
    }

    fn open(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The headers every request to a server has: who asks, and the person's sign-in and headers.
    fn headers(to: &To) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        h.insert(ACCEPT, HeaderValue::from_static("application/json, text/event-stream"));
        for (name, value) in &to.headers {
            let (Ok(name), Ok(mut value)) = (HeaderName::try_from(name.as_str()), HeaderValue::from_str(value)) else {
                return Err(Error::Invalid(format!("The header \"{}\" cannot be sent as it is.", talk::short(name, 60))));
            };
            value.set_sensitive(true);
            h.insert(name, value);
        }
        if let Some(token) = &to.token {
            let mut value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Invalid("The sign-in kept for this server cannot be sent as it is. Sign in again.".into()))?;
            value.set_sensitive(true);
            h.insert(AUTHORIZATION, value);
        }
        Ok(h)
    }

    /// One request sent and its answer's head looked at: a sign-in wanted, or a way elsewhere, is said. `method`: what it
    /// asks for, of which nobody can say whether it was done when it was sent and no answer came.
    async fn sent(&self, request: reqwest::RequestBuilder, at: &Url, method: &str, how: &How<'_>) -> std::result::Result<reqwest::Response, Wrong> {
        let answer = tokio::select! {
            answer = tokio::time::timeout(talk::QUIET_AT_MOST, request.send()) => answer,
            () = talk::stopped(how.stop) => return Err(Error::Stopped(talk::YOU_STOPPED_IT.into()).into()),
        };
        let answer = answer.map_err(|_| talk::unanswered(method, Error::Net(format!("{} said nothing for a minute, so Demido stopped waiting.", at.host_str().unwrap_or("The server")))))?;
        let answer = answer.map_err(|e| {
            let never_sent = e.is_connect() || e.is_builder();
            let why = not_reached(at, e);
            if never_sent { why } else { talk::unanswered(method, why) }
        })?;
        let status = answer.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(Wrong::SignIn(challenge(answer.headers())));
        }
        if status == StatusCode::FORBIDDEN && scheme(answer.headers()).any(|c| c.contains("insufficient_scope")) {
            return Err(Wrong::More(challenge(answer.headers())));
        }
        if status.is_redirection() {
            let to = answer.headers().get(reqwest::header::LOCATION).and_then(|l| l.to_str().ok()).and_then(|l| at.join(l).ok());
            let to = to.map(|mut u| {
                u.set_query(None);
                u.set_fragment(None);
                u.to_string()
            });
            return Err(Error::Invalid(format!(
                "{} sends Demido on to {} instead of answering. Demido does not follow it with your sign-in and what a model wrote: if you trust that address, add the server by it.",
                at.host_str().unwrap_or("The server"),
                to.unwrap_or_else(|| "another address".into())
            ))
            .into());
        }
        Ok(answer)
    }

    /// Finds how a server is spoken to, and what it says of itself. `facts`: they are wanted, so it is asked even when
    /// that is known.
    pub(super) async fn begin(&self, to: &To, era: Era, facts: bool) -> std::result::Result<(Era, Facts), Wrong> {
        let how = How::default();
        if era != Era::Legacy {
            if era == Era::Modern && !facts {
                return Ok((era, Facts { speaks: MODERN.into(), ..Facts::default() }));
            }
            match self.modern(to, "server/discover", json!({}), &[], &how).await? {
                Said::Answer(Ok(found)) => {
                    talk::speaks_modern(&found)?;
                    return Ok((Era::Modern, Facts::read(&found, MODERN)));
                }
                Said::Answer(Err(e)) | Said::Refused(_, Some(e)) if is_modern(&e) => {
                    let code = e.get("code").and_then(Value::as_i64);
                    if code != Some(talk::UNSUPPORTED_VERSION) {
                        return Err(talk::said(&e).into());
                    }
                    // It may still know one of the versions before.
                    let older = e["data"]["supported"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|v| talk::OLDER.contains(&v));
                    if !older {
                        return Err(talk::speaks_modern(&json!({ "supportedVersions": e["data"]["supported"] })).err().unwrap_or_else(|| talk::said(&e)).into());
                    }
                }
                Said::Refused(status, _) if era == Era::Modern => return Err(refused(to, status, "server/discover").into()),
                _ => {}
            }
        }
        // It was greeted before, or is when something is asked of it: a call is no reason for another session.
        if era == Era::Legacy && !facts {
            return Ok((era, Facts::default()));
        }
        let before = self.open().remove(&(to.name.clone(), to.who.clone()));
        let open = self.greet(to).await?;
        if let Some(before) = before {
            self.let_go(to, &before);
        }
        Ok((Era::Legacy, open.facts))
    }

    /// Gives a session back that another took the place of. Nothing waits for it, and a server may not take it (405).
    fn let_go(&self, to: &To, open: &Open) {
        if let (Some(_), Ok(url), Ok(headers)) = (&open.id, address(&to.address), Self::session_headers(to, open))
            && let Ok(client) = self.client_of(to, &url)
        {
            let give_back = client.delete(url).headers(headers).timeout(Duration::from_secs(5)).send();
            tokio::spawn(give_back);
        }
    }

    /// Asks a server something. `also`: the headers this request has beside its own (`Mcp-Param-…`).
    pub(super) async fn request(&self, to: &To, era: Era, method: &str, params: Value, also: &[(String, String)], how: &How<'_>) -> std::result::Result<Answered, Wrong> {
        if era == Era::Modern {
            return match self.modern(to, method, params, also, how).await? {
                Said::Answer(answer) => Ok(answer),
                Said::Refused(_, Some(e)) => Ok(Err(e)),
                Said::Refused(status, None) => Err(refused(to, status, method).into()),
            };
        }
        let known = self.open().get(&(to.name.clone(), to.who.clone())).cloned();
        let fresh = known.is_none();
        let open = match known {
            Some(open) => open,
            None => self.greet(to).await?,
        };
        match self.legacy(to, &open, method, params.clone(), how).await? {
            Said::Answer(answer) => Ok(answer),
            // It has forgotten the session: a new one is begun, once.
            Said::Refused(status, _) if !fresh && (status == StatusCode::NOT_FOUND || (status == StatusCode::BAD_REQUEST && open.id.is_some())) => {
                self.open().remove(&(to.name.clone(), to.who.clone()));
                let open = self.greet(to).await?;
                match self.legacy(to, &open, method, params, how).await? {
                    Said::Answer(answer) => Ok(answer),
                    Said::Refused(_, Some(e)) => Ok(Err(e)),
                    Said::Refused(status, None) => Err(refused(to, status, method).into()),
                }
            }
            Said::Refused(_, Some(e)) => Ok(Err(e)),
            Said::Refused(status, None) => Err(refused(to, status, method).into()),
        }
    }

    fn number(&self) -> i64 {
        self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    async fn modern(&self, to: &To, method: &str, params: Value, also: &[(String, String)], how: &How<'_>) -> std::result::Result<Said, Wrong> {
        let url = address(&to.address)?;
        let client = self.client_of(to, &url)?;
        let id = self.number();
        let mut headers = Self::headers(to)?;
        let mut put = |name: &str, value: &str| {
            if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::from_str(value)) {
                headers.insert(name, value);
            }
        };
        put("mcp-protocol-version", MODERN);
        put("mcp-method", method);
        // What it is about, for the three requests that name something.
        let named = match method {
            "tools/call" | "prompts/get" => params.get("name"),
            "resources/read" => params.get("uri"),
            _ => None,
        };
        if let Some(named) = named.and_then(Value::as_str) {
            put("mcp-name", &as_header(named));
        }
        for (name, value) in also {
            put(name, value);
        }
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": talk::with_meta(Era::Modern, params, how, id) });
        let answer = self.sent(client.post(url.clone()).headers(headers).json(&body), &url, method, how).await?;
        // The stream closed is the request stopped: that is what dropping it does.
        match self.read(to, &url, answer, Asked { id, method }, how, None).await? {
            Some(said) => Ok(said),
            None => Err(broken(&url, method).into()),
        }
    }

    /// Greets a legacy server: `initialize`, its session, and "ready".
    async fn greet(&self, to: &To) -> std::result::Result<Open, Wrong> {
        self.sweep();
        let url = address(&to.address)?;
        let client = self.client_of(to, &url)?;
        let how = How::default();
        let id = self.number();
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": "initialize", "params": talk::greeting() });
        let answer = self.sent(client.post(url.clone()).headers(Self::headers(to)?).json(&body), &url, "initialize", &how).await?;
        let session = answer.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).filter(|s| !s.is_empty() && s.len() <= 1_000 && s.chars().all(|c| c.is_ascii_graphic())).map(str::to_string);
        let hello = match self.read(to, &url, answer, Asked { id, method: "initialize" }, &how, None).await? {
            Some(Said::Answer(Ok(hello))) => hello,
            Some(Said::Answer(Err(e)) | Said::Refused(_, Some(e))) => return Err(talk::said(&e).into()),
            Some(Said::Refused(status, None)) if matches!(status.as_u16(), 400 | 404 | 405 | 406 | 415) => {
                return Err(Error::Invalid(format!(
                    "{} is there, and does not answer as an MCP server does at this address. Look up the address in its maker's own words: it often ends in /mcp. One that ends in /sse is the way of 2024, which Demido does not speak.",
                    url.host_str().unwrap_or("The server")
                ))
                .into());
            }
            Some(Said::Refused(status, None)) => return Err(refused(to, status, "initialize").into()),
            None => return Err(broken(&url, "initialize").into()),
        };
        let open = Open { id: session, facts: Facts::read(&hello, &talk::chosen(&hello)?), used: Instant::now() };
        // A notification: it is taken with 202 and nothing in it.
        let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        self.sent(client.post(url.clone()).headers(Self::session_headers(to, &open)?).json(&ready), &url, "notifications/initialized", &how).await?;
        self.open().insert((to.name.clone(), to.who.clone()), open.clone());
        Ok(open)
    }

    fn session_headers(to: &To, open: &Open) -> Result<HeaderMap> {
        let mut h = Self::headers(to)?;
        if let Ok(v) = HeaderValue::from_str(if open.facts.speaks.is_empty() { LEGACY } else { &open.facts.speaks }) {
            h.insert("mcp-protocol-version", v);
        }
        if let Some(mut v) = open.id.as_deref().and_then(|id| HeaderValue::from_str(id).ok()) {
            v.set_sensitive(true);
            h.insert("mcp-session-id", v);
        }
        Ok(h)
    }

    async fn legacy(&self, to: &To, open: &Open, method: &str, params: Value, how: &How<'_>) -> std::result::Result<Said, Wrong> {
        let url = address(&to.address)?;
        let client = self.client_of(to, &url)?;
        let id = self.number();
        if let Some(o) = self.open().get_mut(&(to.name.clone(), to.who.clone())) {
            o.used = Instant::now();
        }
        let headers = Self::session_headers(to, open)?;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": talk::with_meta(Era::Legacy, params, how, id) });
        let mut place = Place::default();
        let asked = async {
            let answer = self.sent(client.post(url.clone()).headers(headers.clone()).json(&body), &url, method, how).await?;
            if let Some(said) = self.read(to, &url, answer, Asked { id, method }, how, Some((open, &mut place))).await? {
                return Ok(said);
            }
            // The stream ended before the answer was in it: taken up again where it was, if the server marks its events.
            for _ in 0..TAKEN_UP_AT_MOST {
                let Some(last) = place.last.clone() else { break };
                let wait = place.wait.unwrap_or(Duration::from_secs(1)).min(WAITS_AT_MOST);
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    () = talk::stopped(how.stop) => return Err(Error::Stopped(talk::YOU_STOPPED_IT.into()).into()),
                }
                let mut again = headers.clone();
                again.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
                match HeaderValue::from_str(&last) {
                    Ok(v) => again.insert("last-event-id", v),
                    Err(_) => break,
                };
                let answer = match self.sent(client.get(url.clone()).headers(again), &url, "", how).await {
                    Ok(answer) => answer,
                    // Not reached this time: tried again, as often as is allowed.
                    Err(Wrong::Other(Error::Net(_))) => continue,
                    Err(Wrong::Other(e @ Error::Stopped(_))) => return Err(e.into()),
                    // A sign-in wanted now is no reason to begin a tool again that was begun: it is only not known how it went.
                    Err(_) if method == "tools/call" => break,
                    Err(other) => return Err(other),
                };
                if !answer.status().is_success() {
                    break;
                }
                if let Some(said) = self.read(to, &url, answer, Asked { id, method }, how, Some((open, &mut place))).await? {
                    return Ok(said);
                }
            }
            Err(broken(&url, method).into())
        }
        .await;
        if let Err(Wrong::Other(Error::Stopped(_))) = &asked {
            // Closing the stream says nothing to a legacy server: it is told.
            let stop = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": id, "reason": "The person stopped it." } });
            let told = client.post(url.clone()).headers(headers).json(&stop).timeout(Duration::from_secs(5)).send().await;
            if let Err(e) = told {
                tracing::info!("A server was not told that a request was stopped: {}", e.without_url());
            }
        }
        asked
    }

    /// Reads an answer: JSON, or a stream of events until the answer to what was asked is in it. `None`: the stream ended
    /// before. `legacy`: whose session it is, and where in the stream it is.
    async fn read(
        &self,
        to: &To,
        url: &Url,
        mut answer: reqwest::Response,
        Asked { id, method }: Asked<'_>,
        how: &How<'_>,
        mut legacy: Option<(&Open, &mut Place)>,
    ) -> std::result::Result<Option<Said>, Wrong> {
        let status = answer.status();
        let kind = answer.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
        let mut clock = Clock::start();
        let mut read = 0usize;
        let mut sse = Sse::default();
        let mut whole = Vec::new();
        let stream = status.is_success() && kind.starts_with("text/event-stream");
        let most = if status.is_success() { MOST_ANSWER } else { MOST_ERROR };
        loop {
            let chunk = tokio::select! {
                chunk = answer.chunk() => chunk,
                () = tokio::time::sleep(clock.left()) => return Err(talk::unanswered(method, clock.over()).into()),
                () = talk::stopped(how.stop) => return Err(Error::Stopped(talk::YOU_STOPPED_IT.into()).into()),
            };
            let chunk = match chunk {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(e) if stream => {
                    tracing::info!("A server's stream broke: {}", e.without_url());
                    return Ok(None);
                }
                Err(e) => return Err(talk::unanswered(method, not_reached(url, e)).into()),
            };
            read += chunk.len();
            if read > most {
                if !status.is_success() {
                    break;
                }
                let much = format!("{} said more than Demido reads ({} MB).", url.host_str().unwrap_or("The server"), MOST_ANSWER / 1_000_000);
                return Err(talk::unanswered(method, Error::Invalid(much)).into());
            }
            if !stream {
                whole.extend_from_slice(&chunk);
                continue;
            }
            for event in sse.push(&chunk) {
                if let Some((_, place)) = &mut legacy {
                    if event.id.is_some() {
                        place.last = event.id.clone();
                    }
                    if event.retry.is_some() {
                        place.wait = event.retry;
                    }
                }
                let Ok(message) = serde_json::from_str::<Value>(&event.data) else { continue };
                // A server of 2025-03-26 may put several in one.
                let messages = match message {
                    Value::Array(all) => all,
                    one => vec![one],
                };
                for message in messages {
                    match talk::heard(&message, id) {
                        Heard::Answer(answer) => return Ok(Some(Said::Answer(answer))),
                        Heard::Progress(p) => {
                            clock.heard();
                            if let Some(tell) = how.progress {
                                tell(p);
                            }
                        }
                        Heard::Asks(answer) => {
                            // Only a legacy server asks this way, and is answered by a request of its own.
                            if let Some((open, _)) = &legacy {
                                let headers = Self::session_headers(to, open)?;
                                let told = self.client_of(to, url)?.post(url.clone()).headers(headers).json(&answer).timeout(Duration::from_secs(10)).send();
                                // Within the time of the request and until the person stops it: a server may ask without end.
                                tokio::select! {
                                    _ = told => {}
                                    () = tokio::time::sleep(clock.left()) => return Err(talk::unanswered(method, clock.over()).into()),
                                    () = talk::stopped(how.stop) => return Err(Error::Stopped(talk::YOU_STOPPED_IT.into()).into()),
                                }
                            }
                        }
                        Heard::Nothing => {}
                    }
                }
            }
        }
        if stream {
            return Ok(None);
        }
        let said: Option<Value> = serde_json::from_slice(&whole).ok();
        let answer = said.and_then(|v| match v {
            Value::Array(all) => all.into_iter().find(|m| m.get("id").and_then(Value::as_i64) == Some(id)),
            one => Some(one),
        });
        if status.is_success() {
            return match answer.as_ref().map(|a| talk::heard(a, id)) {
                Some(Heard::Answer(answer)) => Ok(Some(Said::Answer(answer))),
                // An error about a request it could not read has no id.
                _ if answer.as_ref().is_some_and(|a| a.get("error").is_some()) => Ok(Some(Said::Answer(Err(answer.expect("just seen")["error"].clone())))),
                _ if status == StatusCode::ACCEPTED => Ok(None),
                _ => {
                    let odd = format!("{} answered, and not as an MCP server does: check its address.", url.host_str().unwrap_or("The server"));
                    Err(talk::unanswered(method, Error::Invalid(odd)).into())
                }
            };
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::too_fast(url.host_str().unwrap_or("The server"), Duration::from_secs(60)).into());
        }
        Ok(Some(Said::Refused(status, answer.and_then(|a| a.get("error").filter(|e| e.is_object()).cloned()))))
    }

    /// Forgets the sessions nobody used for a while, and gives them back.
    fn sweep(&self) {
        let old: Vec<_> = {
            let mut open = self.open();
            let old: Vec<_> = open.iter().filter(|(_, o)| o.used.elapsed() > SESSION_KEPT).map(|(k, _)| k.clone()).collect();
            old.into_iter().filter_map(|k| open.remove(&k)).collect()
        };
        // Where they are is not known here any more, and a server lets go of a session by itself: forgetting is enough.
        if !old.is_empty() {
            tracing::debug!("{} sessions of MCP servers were let go.", old.len());
        }
    }

    /// Gives back every session of a server that is removed, or signed out of. A server may not take it back (405).
    pub(super) async fn give_back(&self, to: &To) {
        let mine: Vec<Open> = {
            let mut open = self.open();
            let keys: Vec<_> = open.keys().filter(|(name, _)| *name == to.name).cloned().collect();
            keys.into_iter().filter_map(|k| open.remove(&k)).collect()
        };
        let Ok(url) = address(&to.address) else { return };
        let Ok(client) = self.client_of(to, &url) else { return };
        for open in mine.iter().filter(|o| o.id.is_some()) {
            if let Ok(headers) = Self::session_headers(to, open) {
                let _ = client.delete(url.clone()).headers(headers).timeout(Duration::from_secs(5)).send().await;
            }
        }
    }

    /// Reads a small JSON document for the sign-in (what a server or a sign-in service says of itself), or `None` when
    /// it is not there. It is never sent the person's sign-in, and is not followed elsewhere.
    pub(super) async fn document(&self, url: &Url, beside: Option<&Url>) -> Result<Option<Value>> {
        let client = self.may_ask(url, beside)?;
        let mut answer = client.get(url.clone()).header(ACCEPT, "application/json").timeout(Duration::from_secs(15)).send().await.map_err(|e| not_reached(url, e))?;
        if answer.status().is_redirection() {
            tracing::info!("{} sends on elsewhere for what it says of its sign-in: not followed.", url.host_str().unwrap_or_default());
            return Ok(None);
        }
        if !answer.status().is_success() {
            return Ok(None);
        }
        let mut whole = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(|e| not_reached(url, e))? {
            whole.extend_from_slice(&chunk);
            if whole.len() > 256_000 {
                return Ok(None);
            }
        }
        Ok(serde_json::from_slice::<Value>(&whole).ok().filter(Value::is_object))
    }

    /// Sends a form, or JSON, to a sign-in service, and gives its answer's number and JSON.
    pub(super) async fn ask_sign_in(&self, url: &Url, beside: Option<&Url>, body: Sent<'_>, basic: Option<(&str, &str)>) -> Result<(StatusCode, Value)> {
        let client = self.may_ask(url, beside)?;
        let mut request = client.post(url.clone()).header(ACCEPT, "application/json").timeout(Duration::from_secs(20));
        if let Some((id, secret)) = basic {
            // RFC 6749 has both written as in a form first.
            let form = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            request = request.basic_auth(form(id), Some(form(secret)));
        }
        let request = match body {
            Sent::Form(fields) => {
                let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields.iter().map(|(k, v)| (*k, v.as_str()))).finish();
                request.header(CONTENT_TYPE, "application/x-www-form-urlencoded").body(body)
            }
            Sent::Json(v) => request.json(v),
        };
        let mut answer = request.send().await.map_err(|e| not_reached(url, e))?;
        let status = answer.status();
        if status.is_redirection() {
            return Err(Error::Invalid(format!(
                "{} sends Demido on elsewhere instead of answering, and Demido does not follow it with your sign-in.",
                url.host_str().unwrap_or("The sign-in service")
            )));
        }
        let mut whole = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(|e| not_reached(url, e))? {
            whole.extend_from_slice(&chunk);
            if whole.len() > 256_000 {
                break;
            }
        }
        Ok((status, serde_json::from_slice(&whole).unwrap_or(Value::Null)))
    }
}

/// What is sent to a sign-in service.
pub(super) enum Sent<'a> {
    Form(&'a [(&'static str, String)]),
    Json(&'a Value),
}

/// What came of a request that reached the server.
enum Said {
    Answer(Answered),
    /// An answer that is not one: its number, and the protocol's own error if it held one.
    Refused(StatusCode, Option<Value>),
}

/// Where a stream was when it broke, and how long to wait before it is taken up again.
#[derive(Default)]
struct Place {
    last: Option<String>,
    wait: Option<Duration>,
}

fn is_modern(e: &Value) -> bool {
    matches!(e.get("code").and_then(Value::as_i64), Some(talk::HEADERS_DIFFER | talk::NEEDS_MORE_OF_THE_CLIENT | talk::UNSUPPORTED_VERSION))
}

/// A request that was sent: its number, and what it asked for.
#[derive(Clone, Copy)]
struct Asked<'a> {
    id: i64,
    method: &'a str,
}

/// An answer that is only a number, in words.
fn refused(to: &To, status: StatusCode, method: &str) -> Error {
    let host = host(&to.address);
    tracing::info!("{host} answered an MCP request with {status}.");
    match status.as_u16() {
        403 => Error::Invalid(format!("{host} does not let Demido in. If it needs a key, add it to the server as a header.")),
        404 | 405 | 410 => Error::Invalid(format!("{host} has nothing at this address any more. Look up its address again.")),
        // It may have broken after the tool did its work.
        500.. if method == "tools/call" => talk::unanswered(method, Error::Net(format!("{host} had a fault of its own."))),
        500.. => Error::Net(format!("{host} has a fault of its own now. Try again later.")),
        _ => Error::Invalid(format!("{host} did not take the request.")),
    }
}

/// The stream broke before the answer came. Of a tool that was called nobody can say whether it ran.
fn broken(url: &Url, method: &str) -> Error {
    let host = url.host_str().unwrap_or("The server");
    if method == "tools/call" {
        Error::Unsure(format!("The connection to {host} broke before its answer came, so it is not known whether the tool did its work. Look before you try again."))
    } else {
        Error::Net(format!("The connection to {host} broke before its answer came. Try again."))
    }
}

fn scheme(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    headers.get_all(reqwest::header::WWW_AUTHENTICATE).iter().filter_map(|v| v.to_str().ok())
}

/// What `WWW-Authenticate: Bearer resource_metadata="…", scope="…"` says.
fn challenge(headers: &HeaderMap) -> Challenge {
    let mut found = Challenge::default();
    for line in scheme(headers) {
        let Some(at) = line.to_ascii_lowercase().find("bearer") else { continue };
        let params = parameters(&line[at + 6..]);
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
        found.resource_metadata = found.resource_metadata.or_else(|| get("resource_metadata"));
        found.scope = found.scope.or_else(|| get("scope"));
    }
    found
}

/// `a="b", c=d`, with `\"` inside the quotes.
fn parameters(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some((name, after)) = rest.split_once('=') {
        let name = name.trim_matches([' ', ',', '\t']).to_ascii_lowercase();
        let after = after.trim_start();
        let (value, left) = if let Some(quoted) = after.strip_prefix('"') {
            let (mut value, mut escaped, mut end) = (String::new(), false, quoted.len());
            for (i, c) in quoted.char_indices() {
                match c {
                    _ if escaped => {
                        value.push(c);
                        escaped = false;
                    }
                    '\\' => escaped = true,
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    _ => value.push(c),
                }
            }
            (value, &quoted[end..])
        } else {
            let end = after.find([',', ' ']).unwrap_or(after.len());
            (after[..end].to_string(), &after[end..])
        };
        out.push((name, value));
        rest = left.trim_start_matches([',', ' ', '\t']);
    }
    out
}

/// A value as a header takes it (2026-07-28, "Value encoding"): as it is when it is plain, else in base64 between
/// marks. One that looks like such marks is written so too, so that it is not taken for one.
pub(super) fn as_header(value: &str) -> String {
    let plain = !value.is_empty() && value.trim() == value && value.bytes().all(|b| (0x20..0x7f).contains(&b)) && !(value.starts_with("=?base64?") && value.ends_with("?="));
    if plain || value.is_empty() {
        return value.to_string();
    }
    use base64::Engine as _;
    format!("=?base64?{}?=", base64::engine::general_purpose::STANDARD.encode(value))
}

/// The arguments of a tool that are sent in a header too (`x-mcp-header` in its schema): the header's name, and where
/// the argument is. `Err`: why such a tool cannot be used over HTTP, as the specification has it.
pub(super) fn mirrored(schema: &Value) -> std::result::Result<Vec<(String, Vec<String>)>, String> {
    fn walk(schema: &Value, at: &[String], out: &mut Vec<(String, Vec<String>)>) -> std::result::Result<(), String> {
        let Some(o) = schema.as_object() else { return Ok(()) };
        for (key, inner) in o {
            if key == "properties" {
                for (name, p) in inner.as_object().into_iter().flatten() {
                    let here: Vec<String> = at.iter().cloned().chain([name.clone()]).collect();
                    if let Some(header) = p.get("x-mcp-header") {
                        let header = header.as_str().unwrap_or_default();
                        if header.is_empty() || !header.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)) {
                            return Err(format!("it wants \"{name}\" in a header whose name cannot be one"));
                        }
                        if !matches!(p.get("type").and_then(Value::as_str), Some("string" | "integer" | "boolean")) {
                            return Err(format!("it wants \"{name}\" in a header, and that is not a text, a whole number or a yes or no"));
                        }
                        if out.iter().any(|(h, _)| h.eq_ignore_ascii_case(header)) {
                            return Err(format!("it wants two things in the one header {header}"));
                        }
                        out.push((header.to_string(), here.clone()));
                    }
                    walk(p, &here, out)?;
                }
            } else if !matches!(key.as_str(), "default" | "const" | "enum" | "examples") && holds_a_mark(inner) {
                return Err("it wants something in a header that is not always there".into());
            }
        }
        Ok(())
    }
    fn holds_a_mark(v: &Value) -> bool {
        match v {
            Value::Object(o) => o.contains_key("x-mcp-header") || o.values().any(holds_a_mark),
            Value::Array(a) => a.iter().any(holds_a_mark),
            _ => false,
        }
    }
    let mut out = Vec::new();
    walk(schema, &[], &mut out)?;
    Ok(out)
}

/// The headers those arguments are sent in. One that is not given is left out.
pub(super) fn mirror(wanted: &[(String, Vec<String>)], args: &Value) -> Vec<(String, String)> {
    wanted
        .iter()
        .filter_map(|(header, path)| {
            let value = path.iter().try_fold(args, |v, k| v.get(k))?;
            let written = match value {
                Value::String(s) => as_header(s),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.as_i64().filter(|n| n.unsigned_abs() < (1 << 53))?.to_string(),
                _ => return None,
            };
            Some((format!("mcp-param-{}", header.to_ascii_lowercase()), written))
        })
        .collect()
}

/// One event of a stream.
#[derive(Clone, Debug, Default, PartialEq)]
struct Event {
    data: String,
    id: Option<String>,
    retry: Option<Duration>,
}

/// Reads a stream of server-sent events as it comes in, in whatever pieces.
#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    data: Vec<String>,
    id: Option<String>,
    retry: Option<Duration>,
    /// The last byte was a carriage return: a line feed after it is part of the same end of a line.
    after_cr: bool,
}

impl Sse {
    fn push(&mut self, bytes: &[u8]) -> Vec<Event> {
        let mut out = Vec::new();
        for &b in bytes {
            let after_cr = std::mem::replace(&mut self.after_cr, b == b'\r');
            match b {
                b'\n' if after_cr => {}
                b'\n' | b'\r' => {
                    let line = std::mem::take(&mut self.line);
                    self.end_of_line(&String::from_utf8_lossy(&line), &mut out);
                }
                _ => self.line.push(b),
            }
        }
        out
    }

    fn end_of_line(&mut self, line: &str, out: &mut Vec<Event>) {
        if line.is_empty() {
            if !self.data.is_empty() || self.id.is_some() || self.retry.is_some() {
                out.push(Event { data: std::mem::take(&mut self.data).join("\n"), id: self.id.take(), retry: self.retry.take() });
            }
            return;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => self.data.push(value.to_string()),
            "id" if !value.contains('\0') => self.id = Some(value.to_string()),
            "retry" => self.retry = value.parse().ok().map(Duration::from_millis),
            // A comment (nothing before the colon) only keeps the connection open.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_is_read_in_whatever_pieces_it_comes() {
        let text = ": hello\r\nid: 1\r\nretry: 250\r\ndata: {\"a\":\r\ndata: 1}\r\n\r\ndata: two\n\nevent: x\rdata: three\r\r";
        let whole = Sse::default().push(text.as_bytes());
        let mut one = Sse::default();
        let bits: Vec<Event> = text.bytes().flat_map(|b| one.push(&[b])).collect();
        assert_eq!(whole, bits);
        assert_eq!(whole.iter().map(|e| e.data.as_str()).collect::<Vec<_>>(), ["{\"a\":\n1}", "two", "three"]);
        assert_eq!((whole[0].id.as_deref(), whole[0].retry), (Some("1"), Some(Duration::from_millis(250))));
        assert_eq!(whole[1].id, None);
    }

    #[test]
    fn what_a_server_wants_before_it_answers_is_read() {
        let mut h = HeaderMap::new();
        h.insert("www-authenticate", HeaderValue::from_static(r#"Basic realm="x""#));
        h.append(
            "www-authenticate",
            HeaderValue::from_static(r#"Bearer error="invalid_token", resource_metadata="https://a.example/.well-known/oauth-protected-resource/mcp", scope="files:read files:\"write\"""#),
        );
        let c = challenge(&h);
        assert_eq!(c.resource_metadata.as_deref(), Some("https://a.example/.well-known/oauth-protected-resource/mcp"));
        assert_eq!(c.scope.as_deref(), Some("files:read files:\"write\""));
        assert_eq!(challenge(&HeaderMap::new()), Challenge::default());
    }

    #[test]
    fn a_value_goes_into_a_header_plain_or_in_base64() {
        for (value, written) in [
            ("us-west1", "us-west1"),
            ("", ""),
            ("a b", "a b"),
            (" padded", "=?base64?IHBhZGRlZA==?="),
            ("日本", "=?base64?5pel5pys?="),
            ("=?base64?eA==?=", "=?base64?PT9iYXNlNjQ/ZUE9PT89?="),
            ("a\nb", "=?base64?YQpi?="),
        ] {
            assert_eq!(as_header(value), written);
        }
    }

    #[test]
    fn a_tool_that_wants_an_argument_in_a_header_is_held_to_the_rules() {
        let fine = json!({ "type": "object", "properties": {
            "region": { "type": "string", "x-mcp-header": "Region" },
            "where": { "type": "object", "properties": { "zone": { "type": "integer", "x-mcp-header": "Zone" } } },
            "dry": { "type": "boolean", "x-mcp-header": "Dry" } } });
        let wanted = mirrored(&fine).unwrap();
        assert_eq!(
            mirror(&wanted, &json!({ "region": "Malmö", "where": { "zone": 4 } })),
            [("mcp-param-region".to_string(), "=?base64?TWFsbcO2?=".to_string()), ("mcp-param-zone".to_string(), "4".to_string())]
        );
        for bad in [
            json!({ "properties": { "a": { "type": "string", "x-mcp-header": "" } } }),
            json!({ "properties": { "a": { "type": "string", "x-mcp-header": "a b" } } }),
            json!({ "properties": { "a": { "type": "number", "x-mcp-header": "A" } } }),
            json!({ "properties": { "a": { "type": "string", "x-mcp-header": "A" }, "b": { "type": "string", "x-mcp-header": "a" } } }),
            json!({ "properties": { "a": { "type": "array", "items": { "type": "string", "x-mcp-header": "A" } } } }),
            json!({ "anyOf": [{ "properties": { "a": { "type": "string", "x-mcp-header": "A" } } }] }),
        ] {
            assert!(mirrored(&bad).is_err(), "{bad}");
        }
        assert!(mirrored(&json!({ "type": "object" })).unwrap().is_empty());
    }

    #[test]
    fn only_the_public_internet_is_asked_unless_the_person_said_it_is_near() {
        let http = Http::new(vec!["127.0.0.1:7440".into()]);
        let url = |s: &str| Url::parse(s).unwrap();
        assert!(http.may_ask(&url("https://mcp.example.com/mcp"), None).is_ok());
        assert!(http.may_ask(&url("http://127.0.0.1:7440/mcp"), None).is_ok(), "a test's own stand-in");
        for near in ["http://127.0.0.1:7441/mcp", "https://192.168.1.10/mcp", "https://printer.local/mcp", "http://localhost/mcp", "https://169.254.169.254/latest"] {
            let e = http.may_ask(&url(near), None).unwrap_err().to_string();
            assert!(e.contains("on this computer or its own network"), "{near}: {e}");
            assert!(http.may_ask(&url(near), Some(&url(near))).is_ok(), "{near}: the person said so");
        }
        // What a near server leads to is near only on the same computer.
        assert!(http.may_ask(&url("http://192.168.1.10:9000/token"), Some(&url("http://192.168.1.10/mcp"))).is_ok());
        assert!(http.may_ask(&url("http://192.168.1.1/admin"), Some(&url("http://192.168.1.10/mcp"))).is_err());
        assert!(http.may_ask(&url("http://mcp.example.com/mcp"), None).unwrap_err().to_string().contains("https"));
    }
}
