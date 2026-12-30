//! Signing in at an MCP server (DECISIONS C23): OAuth 2.1 as MCP 2026-07-28 has it ("Authorization").
//!
//! A server that wants a sign-in answers 401 and says where what it asks for is written down (RFC 9728). That names a
//! sign-in service, which says of itself where its pages are (RFC 8414, or OpenID Connect's own file). Demido is then
//! made known there, the person signs in on that service's own page, in their own browser, and the answer comes back to
//! Demido at an address that is good for that one sign-in.
//!
//! What is held to, each for a known attack:
//! - **PKCE with S256, always.** A service that does not say it has it is not used.
//! - **The answer is for the one who asked**: `state` is made at random for one sign-in, taken once, for ten minutes.
//! - **The answer is from the service the person was sent to** (RFC 9207, `iss`): kept before they are sent, and
//!   compared letter by letter. What a service says of itself must carry its own name (`issuer`) too.
//! - **A token is for this server only** (RFC 8707, `resource`), and what a client got at one service is never shown to
//!   another.
//! - **Nothing on this computer or its network is asked** because a server on the internet says so (`Http::may_ask`).
//! - **Tokens are in the vault**, sent only in a header, and never in an address, a file or the log.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;
use utoipa::ToSchema;

use super::http::{Challenge, Http, Sent, same_origin};
use super::talk::short;
use crate::{Error, Result, now_ms};

/// How long a sign-in that was begun waits for its answer.
const WAITS: Duration = Duration::from_secs(10 * 60);
/// Where an answer comes back to, on Demido's own address. Outside `/api`: a browser that is not Demido's window opens
/// it, and has no key to Demido.
pub const COMES_BACK_TO: &str = "/tools/signed-in";

/// How a server's sign-in stands. The tokens themselves are in the vault, and never here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerSignIn)]
pub struct SignedIn {
    /// The sign-in service: its own name for itself, which is an address.
    pub issuer: String,
    /// Who Demido is there.
    pub client_id: String,
    /// How it came to be known there: `made` (the service gave Demido a number of its own when asked), `document` (a page
    /// about Demido that the service reads) or `person` (the person made it there and gave it).
    pub client_from: String,
    /// The person is signed in now, as far as Demido knows.
    pub signed_in: bool,
    /// What the sign-in allows, in the service's own words.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// When it runs out, if it is not renewed before.
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// It is renewed by itself.
    #[serde(default)]
    pub renews: bool,
    /// Since when.
    #[serde(default)]
    pub since: i64,
    #[serde(default)]
    pub(super) token_endpoint: String,
    #[serde(default)]
    pub(super) revocation_endpoint: Option<String>,
    /// How Demido says who it is where it asks for tokens: `none`, `client_secret_basic` or `client_secret_post`.
    #[serde(default)]
    pub(super) says_who_by: String,
    #[serde(default)]
    pub(super) resource: String,
    #[serde(default)]
    pub(super) comes_back_to: String,
}

/// What a sign-in service says of itself.
#[derive(Clone, Debug, PartialEq)]
struct Service {
    issuer: String,
    authorization: Url,
    token: Url,
    registration: Option<Url>,
    revocation: Option<Url>,
    /// It reads who a client is from a page of the client's own.
    reads_documents: bool,
    /// It says in every answer who it is.
    says_who_answers: bool,
    methods: Vec<String>,
    scopes: Vec<String>,
}

/// A client's name and secret at a service, as the person gave them.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[schema(as = ServerClient)]
pub struct Client {
    pub id: String,
    #[serde(default)]
    pub secret: Option<String>,
}

/// What came of tokens asked for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    pub expires_at: Option<i64>,
    pub scopes: Option<Vec<String>>,
}

/// One sign-in on its way.
struct Flow {
    server: String,
    state: String,
    verifier: String,
    says_who_answers: bool,
    signed: SignedIn,
    secret: Option<String>,
    beside: Option<Url>,
    until: Instant,
}

/// The sign-ins on their way, one for a server at a time.
#[derive(Default)]
pub(super) struct Flows(Mutex<Vec<Flow>>);

/// Where the person goes to sign in.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[schema(as = ServerSignInBegun)]
pub struct Begun {
    /// The sign-in service's page, to be opened in the person's browser.
    pub address: String,
    /// The service, by its host: what the person looks for in that page's address.
    pub service: String,
    /// Where the answer comes back to. A browser on another computer cannot open it: its address is then pasted.
    pub comes_back_to: String,
}

/// What Demido asks a sign-in for.
pub(super) struct Wanted<'a> {
    pub server: &'a str,
    pub address: Url,
    pub near: bool,
    pub challenge: Challenge,
    /// The sign-in there was before, for a wider one, and to be known by the same number again.
    pub before: Option<&'a SignedIn>,
    pub before_secret: Option<String>,
    pub client: Option<Client>,
    /// A page about Demido that a service may read (Client ID Metadata Document), if there is one on the web.
    pub document: Option<&'a str>,
    /// Demido's own address, where the answer comes back to.
    pub comes_back_to: String,
}

fn random() -> Result<String> {
    use base64::Engine as _;
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error::Other(format!("This computer gave no random numbers: {e}")))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge_of(verifier: &str) -> String {
    use base64::Engine as _;
    use sha2::Digest as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()))
}

fn host_of(url: &str) -> String {
    super::http::host(url)
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 200).take(100).map(str::to_string).collect()
}

/// The address with a well-known path put in: before the address's own path, or at its root.
fn well_known(of: &Url, name: &str, own_path: bool) -> Url {
    let path = of.path().trim_end_matches('/');
    let mut url = of.clone();
    url.set_query(None);
    url.set_fragment(None);
    url.set_path(&if own_path { format!("/.well-known/{name}{path}") } else { format!("/.well-known/{name}") });
    url
}

/// What is said of a server's words that lead to this computer or its network.
fn leads_home(host: &str, e: Error) -> Error {
    match e {
        Error::Invalid(why) if why.contains(crate::web::guard::NOT_PUBLIC) => {
            Error::Invalid(format!("{host} sends its sign-in to an address on this computer or your network. A server on the internet has no business there, so Demido did not ask it."))
        }
        other => other,
    }
}

/// Which sign-in service a server uses, and what it wants asked for there: (the service, `resource`, its scopes).
async fn find(http: &Http, address: &Url, beside: Option<&Url>, challenge: &Challenge) -> Result<(Service, String, Vec<String>)> {
    let host = address.host_str().unwrap_or("The server").to_string();
    let mut places = Vec::new();
    if let Some(said) = &challenge.resource_metadata {
        places.push(Url::parse(said).map_err(|_| Error::Invalid(format!("{host} wants a sign-in, and says where in a way that is no address.")))?);
    }
    places.push(well_known(address, "oauth-protected-resource", true));
    places.push(well_known(address, "oauth-protected-resource", false));
    places.dedup();
    let mut about = None;
    for place in &places {
        if let Some(found) = http.document(place, beside).await.map_err(|e| leads_home(&host, e))?
            && found.get("authorization_servers").is_some_and(|a| !texts(a).is_empty())
        {
            about = Some(found);
            break;
        }
    }
    let Some(about) = about else {
        // The way before 2025-06-18: the server's own computer is the sign-in service.
        let mut own = address.clone();
        own.set_path("");
        own.set_query(None);
        let issuer = own.as_str().trim_end_matches('/').to_string();
        return match service(http, &issuer, beside, &host).await? {
            Some(service) => Ok((service, resource_of(address), Vec::new())),
            None => Err(Error::Invalid(format!("{host} wants a sign-in, and does not say where. If its maker gives a key instead, add it to the server as a header."))),
        };
    };
    // What it says must be about this server: another's sign-in would hand out a token for the other.
    let said = about.get("resource").and_then(Value::as_str).unwrap_or_default();
    let covers = Url::parse(said).is_ok_and(|r| {
        let (theirs, ours) = (r.path().trim_end_matches('/'), address.path().trim_end_matches('/'));
        same_origin(&r, address) && (ours == theirs || ours.strip_prefix(theirs).is_some_and(|rest| rest.starts_with('/')))
    });
    if !covers {
        return Err(Error::Invalid(format!("{host} says its sign-in is for another address ({}), so Demido did not go on.", short(said, 80))));
    }
    let mut why = None;
    for issuer in texts(&about["authorization_servers"]).iter().take(5) {
        match service(http, issuer, beside, &host).await {
            Ok(Some(service)) => return Ok((service, said.to_string(), texts(&about["scopes_supported"]))),
            Ok(None) => why = why.or_else(|| Some(Error::Invalid(format!("{} does not say how to sign in there, so Demido cannot.", host_of(issuer))))),
            Err(e) => why = Some(e),
        }
    }
    Err(why.unwrap_or_else(|| Error::Invalid(format!("{host} names no sign-in service."))))
}

/// The server's own name for a token's `resource`: its address, with no `#` and no slash of its own at the end.
fn resource_of(address: &Url) -> String {
    let mut url = address.clone();
    url.set_fragment(None);
    let written = url.to_string();
    if url.path() == "/" && url.query().is_none() { written.trim_end_matches('/').to_string() } else { written }
}

/// Reads what a sign-in service says of itself, and holds it to the rules. `None`: it says nothing.
async fn service(http: &Http, issuer: &str, beside: Option<&Url>, host: &str) -> Result<Option<Service>> {
    let at = Url::parse(issuer).map_err(|_| Error::Invalid(format!("{host} names a sign-in service that is no address.")))?;
    let mut places = vec![well_known(&at, "oauth-authorization-server", true), well_known(&at, "openid-configuration", true)];
    if !at.path().trim_end_matches('/').is_empty() {
        let mut inside = at.clone();
        inside.set_path(&format!("{}/.well-known/openid-configuration", at.path().trim_end_matches('/')));
        places.push(inside);
    }
    for place in &places {
        let Some(m) = http.document(place, beside).await.map_err(|e| leads_home(host, e))? else { continue };
        return read_service(http, &m, issuer, beside, host).map(Some);
    }
    Ok(None)
}

fn read_service(http: &Http, m: &Value, issuer: &str, beside: Option<&Url>, host: &str) -> Result<Service> {
    let name = host_of(issuer);
    if m.get("issuer").and_then(Value::as_str) != Some(issuer) {
        return Err(Error::Invalid(format!(
            "The sign-in service at {name} gives itself another name ({}), so Demido did not go on: a page could be standing in for it.",
            short(m["issuer"].as_str().unwrap_or("none"), 80)
        )));
    }
    let place = |key: &str| -> Result<Option<Url>> {
        let Some(said) = m.get(key).and_then(Value::as_str) else { return Ok(None) };
        let url = Url::parse(said).map_err(|_| Error::Invalid(format!("The sign-in service at {name} gives an address that is none.")))?;
        if !matches!(url.scheme(), "https" | "http") {
            return Err(Error::Invalid(format!("The sign-in service at {name} gives an address that is no web page.")));
        }
        http.may_ask(&url, beside).map_err(|e| leads_home(host, e))?;
        Ok(Some(url))
    };
    if !texts(&m["code_challenge_methods_supported"]).iter().any(|c| c == "S256") {
        return Err(Error::Invalid(format!("The sign-in service at {name} does not say that it protects a sign-in on its way back (PKCE), so Demido does not use it.")));
    }
    let (Some(authorization), Some(token)) = (place("authorization_endpoint")?, place("token_endpoint")?) else {
        return Err(Error::Invalid(format!("The sign-in service at {name} does not say where to sign in.")));
    };
    let methods = texts(&m["token_endpoint_auth_methods_supported"]);
    Ok(Service {
        issuer: issuer.into(),
        authorization,
        token,
        registration: place("registration_endpoint")?,
        revocation: place("revocation_endpoint")?,
        reads_documents: m["client_id_metadata_document_supported"] == json!(true),
        says_who_answers: m["authorization_response_iss_parameter_supported"] == json!(true),
        methods,
        scopes: texts(&m["scopes_supported"]),
    })
}

/// What is asked for: what the server said it wants, else all it knows; what there was before stays; and that the
/// sign-in may be renewed, where the service has a word for it.
fn scopes(challenge: &Challenge, of_the_server: &[String], of_the_service: &[String], before: Option<&SignedIn>) -> Vec<String> {
    let mut all: Vec<String> = match &challenge.scope {
        Some(said) => said.split_whitespace().map(str::to_string).collect(),
        None => of_the_server.to_vec(),
    };
    all.extend(before.into_iter().flat_map(|b| b.scopes.clone()));
    if !all.is_empty() && of_the_service.iter().any(|s| s == "offline_access") {
        all.push("offline_access".into());
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| seen.insert(s.clone()));
    all
}

impl Flows {
    fn all(&self) -> std::sync::MutexGuard<'_, Vec<Flow>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Finds the sign-in service, makes Demido known there, and says where the person signs in.
    pub(super) async fn begin(&self, http: &Http, wanted: Wanted<'_>) -> Result<Begun> {
        let beside = wanted.near.then(|| wanted.address.clone());
        let (service, resource, of_the_server) = find(http, &wanted.address, beside.as_ref(), &wanted.challenge).await?;
        let name = host_of(&service.issuer);
        let same = wanted.before.filter(|b| b.issuer == service.issuer);
        let scopes = scopes(&wanted.challenge, &of_the_server, &service.scopes, same);
        // Who Demido is there: what the person gave; what it was before at this same service; a page about it; and else a
        // number the service makes for it.
        let (id, secret, from, by) = if let Some(client) = wanted.client.filter(|c| !c.id.trim().is_empty()) {
            let secret = client.secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let by = says_who_by(&service, secret.is_some());
            (client.id.trim().to_string(), secret, "person", by)
        } else if let Some(b) = same.filter(|b| b.client_from == "person" || (b.client_from == "made" && b.comes_back_to == wanted.comes_back_to)) {
            (b.client_id.clone(), wanted.before_secret.clone(), if b.client_from == "person" { "person" } else { "made" }, b.says_who_by.clone())
        } else if let (true, Some(document)) = (service.reads_documents, wanted.document) {
            (document.to_string(), None, "document", "none".to_string())
        } else if let Some(at) = &service.registration {
            let (id, secret, by) = made_known(http, at, beside.as_ref(), &wanted.comes_back_to, &service, &scopes, &name).await?;
            (id, secret, "made", by)
        } else {
            return Err(Error::Invalid(format!(
                "{name} does not take a program it does not know. Make an app for Demido there, with {} as the address it comes back to, and give its client id here.",
                wanted.comes_back_to
            )));
        };
        let (state, verifier) = (random()?, random()?);
        let mut address = service.authorization.clone();
        {
            let mut q = address.query_pairs_mut();
            q.append_pair("response_type", "code")
                .append_pair("client_id", &id)
                .append_pair("redirect_uri", &wanted.comes_back_to)
                .append_pair("code_challenge", &challenge_of(&verifier))
                .append_pair("code_challenge_method", "S256")
                .append_pair("state", &state)
                .append_pair("resource", &resource);
            if !scopes.is_empty() {
                q.append_pair("scope", &scopes.join(" "));
            }
            // A sign-in that may be renewed is asked about each time, where OpenID Connect has it so.
            if scopes.iter().any(|s| s == "offline_access") {
                q.append_pair("prompt", "consent");
            }
        }
        let signed = SignedIn {
            issuer: service.issuer.clone(),
            client_id: id,
            client_from: from.into(),
            signed_in: false,
            scopes,
            expires_at: None,
            renews: false,
            since: now_ms(),
            token_endpoint: service.token.to_string(),
            revocation_endpoint: service.revocation.as_ref().map(Url::to_string),
            says_who_by: by,
            resource,
            comes_back_to: wanted.comes_back_to.clone(),
        };
        let mut all = self.all();
        all.retain(|f| f.until > Instant::now() && f.server != wanted.server);
        all.push(Flow { server: wanted.server.into(), state, verifier, says_who_answers: service.says_who_answers, signed, secret, beside, until: Instant::now() + WAITS });
        Ok(Begun { address: address.to_string(), service: service.authorization.host_str().unwrap_or(&name).to_string(), comes_back_to: wanted.comes_back_to })
    }

    /// The server whose sign-in an answer is for, without taking it.
    pub(super) fn waits_for(&self, server: &str) -> bool {
        self.all().iter().any(|f| f.server == server && f.until > Instant::now())
    }

    /// Lets go of a sign-in on its way: the person stopped it, or the server is removed.
    pub(super) fn forget(&self, server: &str) {
        self.all().retain(|f| f.server != server);
    }

    /// Takes the answer the person's browser brought back, once: checked, and changed for tokens.
    pub(super) async fn finish(&self, http: &Http, answer: &Answer) -> Result<Finished> {
        let flow = {
            let mut all = self.all();
            all.retain(|f| f.until > Instant::now());
            let at = all.iter().position(|f| !f.state.is_empty() && Some(f.state.as_str()) == answer.state.as_deref());
            at.map(|i| all.swap_remove(i))
        };
        let Some(flow) = flow else {
            return Err(Error::Invalid("Demido is not waiting for this answer: it was used already, or the sign-in was begun more than ten minutes ago. Begin it again in Tools.".into()));
        };
        let name = host_of(&flow.signed.issuer);
        // Who answers is looked at before anything the answer says, an error too.
        match &answer.iss {
            Some(iss) if *iss != flow.signed.issuer => {
                return Err(Error::Invalid(format!(
                    "The answer came from {}, and you were sent to {name}. Demido did not take it: begin the sign-in again, and look at the address of the page you sign in on.",
                    short(&host_of(iss), 80)
                )));
            }
            None if flow.says_who_answers => {
                return Err(Error::Invalid(format!("{name} always says who it is when it answers, and this answer does not. Demido did not take it: begin the sign-in again.")));
            }
            _ => {}
        }
        if let Some(error) = &answer.error {
            tracing::info!("{name} answered a sign-in with {}.", short(error, 60));
            return Err(Error::Invalid(match error.as_str() {
                "access_denied" => format!("{name} says the sign-in was not allowed. If you said no there, that is all: nothing changed."),
                "temporarily_unavailable" | "server_error" => format!("{name} has a fault of its own now. Try the sign-in again later."),
                "invalid_scope" => format!("{name} does not give what this server asks for."),
                _ => format!("{name} did not let Demido in. Try the sign-in again."),
            }));
        }
        let code = answer.code.as_deref().filter(|c| !c.is_empty()).ok_or_else(|| Error::Invalid(format!("{name} answered without letting Demido in. Try the sign-in again.")))?;
        let mut form = vec![
            ("grant_type", "authorization_code".to_string()),
            ("code", code.to_string()),
            ("redirect_uri", flow.signed.comes_back_to.clone()),
            ("code_verifier", flow.verifier.clone()),
            ("resource", flow.signed.resource.clone()),
        ];
        let tokens = ask_for_tokens(http, &flow.signed, flow.secret.as_deref(), flow.beside.as_ref(), &mut form).await?;
        let Some(tokens) = tokens else {
            return Err(Error::Invalid(format!("{name} did not take its own answer back: it may have run out. Try the sign-in again.")));
        };
        let mut signed = flow.signed;
        signed.signed_in = true;
        signed.since = now_ms();
        signed.expires_at = tokens.expires_at;
        signed.renews = tokens.refresh.is_some();
        if let Some(scopes) = &tokens.scopes {
            signed.scopes = scopes.clone();
        }
        Ok(Finished { server: flow.server, signed, secret: flow.secret, tokens })
    }
}

/// A sign-in that is done.
pub(super) struct Finished {
    pub server: String,
    pub signed: SignedIn,
    pub secret: Option<String>,
    pub tokens: Tokens,
}

/// What a sign-in service sends the person's browser back with.
#[derive(Clone, Debug, Default, Deserialize, utoipa::IntoParams)]
pub struct Answer {
    pub code: Option<String>,
    pub state: Option<String>,
    pub iss: Option<String>,
    pub error: Option<String>,
}

impl Answer {
    /// From the whole address the browser ended at, as the person pasted it.
    pub fn from_address(written: &str) -> Result<Self> {
        let written = written.trim();
        let query = written.split_once('?').map(|(_, q)| q.split('#').next().unwrap_or_default()).unwrap_or_default();
        let mut a = Self::default();
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            let v = Some(v.into_owned());
            match &*k {
                "code" => a.code = v,
                "state" => a.state = v,
                "iss" => a.iss = v,
                "error" => a.error = v,
                _ => {}
            }
        }
        if a.state.is_none() {
            return Err(Error::Invalid("That is not the address the sign-in ended at. It is the one in your browser's address bar after you signed in, with \"state=\" in it.".into()));
        }
        Ok(a)
    }
}

fn says_who_by(service: &Service, secret: bool) -> String {
    let has = |m: &str| service.methods.iter().any(|x| x == m);
    match secret {
        false => "none",
        // The way it is when a service says nothing (RFC 8414).
        true if service.methods.is_empty() || has("client_secret_basic") => "client_secret_basic",
        true => "client_secret_post",
    }
    .into()
}

/// Asks a service for a number of Demido's own there (RFC 7591).
async fn made_known(http: &Http, at: &Url, beside: Option<&Url>, comes_back_to: &str, service: &Service, scopes: &[String], name: &str) -> Result<(String, Option<String>, String)> {
    let here = comes_back_to.starts_with("http://");
    let mut asked = json!({
        "client_name": "Demido Studio",
        "client_uri": "https://github.com/elpideus/demido-studio",
        "redirect_uris": [comes_back_to],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": if service.methods.is_empty() || service.methods.iter().any(|m| m == "none") { "none".to_string() } else { says_who_by(service, true) },
        "application_type": if here { "native" } else { "web" },
    });
    if !scopes.is_empty() {
        asked["scope"] = json!(scopes.join(" "));
    }
    let (status, said) = http.ask_sign_in(at, beside, Sent::Json(&asked), None).await?;
    let id = said.get("client_id").and_then(Value::as_str).filter(|i| !i.is_empty() && i.len() <= 2_000);
    let Some(id) = id.filter(|_| status.is_success()) else {
        let why = short(said.get("error").and_then(Value::as_str).unwrap_or_default(), 80);
        tracing::info!("{name} did not make Demido known ({status}): {why}");
        return Err(if status.is_server_error() {
            Error::Net(format!("{name} has a fault of its own now. Try again later."))
        } else {
            Error::Invalid(format!("{name} does not take a program it does not know. Make an app for Demido there, with {comes_back_to} as the address it comes back to, and give its client id here."))
        });
    };
    let secret = said.get("client_secret").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let by = match (said.get("token_endpoint_auth_method").and_then(Value::as_str), &secret) {
        (_, None) => "none".to_string(),
        (Some(by @ ("client_secret_basic" | "client_secret_post")), Some(_)) => by.to_string(),
        (Some("none"), Some(_)) => "none".to_string(),
        (_, Some(_)) => says_who_by(service, true),
    };
    Ok((id.to_string(), secret, by))
}

/// Asks for tokens. `None`: the service takes what it was shown no more (`invalid_grant`), so the person signs in again.
async fn ask_for_tokens(http: &Http, signed: &SignedIn, secret: Option<&str>, beside: Option<&Url>, form: &mut Vec<(&'static str, String)>) -> Result<Option<Tokens>> {
    let name = host_of(&signed.issuer);
    let at = Url::parse(&signed.token_endpoint).map_err(|_| Error::Invalid(format!("Where {name} gives sign-ins is not known any more. Sign in again.")))?;
    let basic = who(signed, secret, form);
    let (status, said) = http.ask_sign_in(&at, beside, Sent::Form(form), basic.as_ref().map(|(i, s)| (i.as_str(), s.as_str()))).await?;
    if !status.is_success() {
        let error = said.get("error").and_then(Value::as_str).unwrap_or_default();
        tracing::info!("{name} gave no sign-in ({status}): {}", short(error, 80));
        return match error {
            "invalid_grant" => Ok(None),
            "invalid_client" | "unauthorized_client" => Err(Error::Invalid(format!("{name} does not know Demido any more. Sign out of this server, and sign in again."))),
            _ if status.is_server_error() => Err(Error::Net(format!("{name} has a fault of its own now. Try again later."))),
            _ if status.as_u16() == 429 => Err(Error::too_fast(&name, Duration::from_secs(60))),
            _ => Err(Error::Invalid(format!("{name} did not give Demido a sign-in. Try again."))),
        };
    }
    let access = said.get("access_token").and_then(Value::as_str).filter(|t| !t.is_empty());
    let bearer = said.get("token_type").and_then(Value::as_str).is_none_or(|t| t.eq_ignore_ascii_case("bearer"));
    let (Some(access), true) = (access, bearer) else {
        return Err(Error::Invalid(format!("{name} gave a sign-in of a kind Demido does not know.")));
    };
    let lasts = said.get("expires_in").and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).filter(|s| *s > 0);
    Ok(Some(Tokens {
        access: access.to_string(),
        refresh: said.get("refresh_token").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string),
        expires_at: lasts.map(|s| now_ms() + s.min(10 * 365 * 86_400) * 1_000),
        scopes: said.get("scope").and_then(Value::as_str).map(|s| s.split_whitespace().map(str::to_string).collect()),
    }))
}

/// Says who Demido is: in the form, or beside it (what is given back).
fn who(signed: &SignedIn, secret: Option<&str>, form: &mut Vec<(&'static str, String)>) -> Option<(String, String)> {
    match (signed.says_who_by.as_str(), secret) {
        ("client_secret_basic", Some(secret)) => return Some((signed.client_id.clone(), secret.to_string())),
        ("client_secret_post", Some(secret)) => form.push(("client_secret", secret.to_string())),
        _ => {}
    }
    form.push(("client_id", signed.client_id.clone()));
    None
}

/// Renews a sign-in. `None`: it is over, and the person signs in again.
pub(super) async fn renew(http: &Http, signed: &SignedIn, secret: Option<&str>, refresh: &str, beside: Option<&Url>) -> Result<Option<Tokens>> {
    let mut form = vec![("grant_type", "refresh_token".to_string()), ("refresh_token", refresh.to_string()), ("resource", signed.resource.clone())];
    ask_for_tokens(http, signed, secret, beside, &mut form).await
}

/// Tells the service that a token is no longer used (RFC 7009), where it has a place for that. Whether it took it.
pub(super) async fn take_back(http: &Http, signed: &SignedIn, secret: Option<&str>, tokens: &[(&str, String)], beside: Option<&Url>) -> bool {
    let Some(at) = signed.revocation_endpoint.as_deref().and_then(|r| Url::parse(r).ok()) else { return false };
    let mut all = true;
    for (kind, token) in tokens {
        let mut form = vec![("token", token.clone()), ("token_type_hint", kind.to_string())];
        let basic = who(signed, secret, &mut form);
        match http.ask_sign_in(&at, beside, Sent::Form(&form), basic.as_ref().map(|(i, s)| (i.as_str(), s.as_str()))).await {
            Ok((status, _)) if status.is_success() => {}
            Ok((status, _)) => {
                tracing::info!("{} did not take a sign-in back ({status}).", host_of(&signed.issuer));
                all = false;
            }
            Err(_) => all = false,
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http() -> Http {
        Http::new(vec!["127.0.0.1:7440".into()])
    }

    fn good() -> Value {
        json!({
            "issuer": "https://id.example.com/t1",
            "authorization_endpoint": "https://id.example.com/t1/authorize",
            "token_endpoint": "https://id.example.com/t1/token",
            "code_challenge_methods_supported": ["plain", "S256"],
        })
    }

    #[test]
    fn a_sign_in_service_is_held_to_the_rules() {
        let read = |m: &Value| read_service(&http(), m, "https://id.example.com/t1", None, "mcp.example.com").map_err(|e| e.to_string());
        assert_eq!(read(&good()).unwrap().token.as_str(), "https://id.example.com/t1/token");
        for (change, said) in [
            (json!({ "issuer": "https://evil.example.com" }), "another name"),
            (json!({ "issuer": "https://id.example.com/t1/" }), "another name"),
            (json!({ "code_challenge_methods_supported": null }), "PKCE"),
            (json!({ "code_challenge_methods_supported": ["plain"] }), "PKCE"),
            (json!({ "token_endpoint": "http://127.0.0.1:8080/token" }), "on this computer or your network"),
            (json!({ "registration_endpoint": "https://192.168.1.1/register" }), "on this computer or your network"),
            (json!({ "token_endpoint": "http://id.example.com/token" }), "https"),
            (json!({ "authorization_endpoint": "javascript:alert(1)" }), "no web page"),
            (json!({ "token_endpoint": null }), "where to sign in"),
        ] {
            let mut m = good();
            m.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            let e = read(&m).unwrap_err();
            assert!(e.contains(said), "{change}: {e}");
        }
    }

    #[test]
    fn what_is_asked_for_is_what_the_server_wants_and_what_there_was() {
        let server = ["a".to_string(), "b".to_string()];
        let offline = ["offline_access".to_string()];
        let wants = |s: &str| Challenge { scope: Some(s.into()), ..Challenge::default() };
        assert_eq!(scopes(&Challenge::default(), &server, &[], None), ["a", "b"]);
        assert_eq!(scopes(&wants("c"), &server, &offline, None), ["c", "offline_access"]);
        assert!(scopes(&Challenge::default(), &[], &offline, None).is_empty(), "nothing is known of what it wants: nothing is asked for");
        let before = SignedIn { scopes: vec!["a".into(), "c".into()], ..signed() };
        assert_eq!(scopes(&wants("c d"), &server, &[], Some(&before)), ["c", "d", "a"], "a wider sign-in keeps what there was");
    }

    fn signed() -> SignedIn {
        SignedIn {
            issuer: "https://id.example.com".into(),
            client_id: "demido".into(),
            client_from: "made".into(),
            signed_in: true,
            scopes: Vec::new(),
            expires_at: None,
            renews: false,
            since: 0,
            token_endpoint: "https://id.example.com/token".into(),
            revocation_endpoint: None,
            says_who_by: "none".into(),
            resource: "https://mcp.example.com/mcp".into(),
            comes_back_to: "http://127.0.0.1:7341/tools/signed-in".into(),
        }
    }

    #[tokio::test]
    async fn an_answer_is_taken_once_and_only_from_where_the_person_was_sent() {
        let flows = Flows::default();
        let flow = |state: &str, says_who_answers| Flow {
            server: format!("s-{state}"),
            state: state.into(),
            verifier: "v".into(),
            says_who_answers,
            signed: signed(),
            secret: None,
            beside: None,
            until: Instant::now() + WAITS,
        };
        for f in [flow("one", false), flow("two", true), flow("three", false), Flow { until: Instant::now(), ..flow("late", false) }] {
            flows.all().push(f);
        }
        let http = http();
        let answer = |state: &str, iss: Option<&str>, error: Option<&str>| Answer { code: Some("c".into()), state: Some(state.into()), iss: iss.map(str::to_string), error: error.map(str::to_string) };
        let said = async |a: Answer| flows.finish(&http, &a).await.err().expect("refused").to_string();
        assert!(said(answer("other", None, None)).await.contains("not waiting"));
        assert!(said(answer("late", None, None)).await.contains("not waiting"));
        assert!(said(Answer::default()).await.contains("not waiting"));
        // From elsewhere: refused, and what it says of an error is not repeated.
        let e = said(answer("one", Some("https://evil.example.com"), Some("access_denied"))).await;
        assert!(e.contains("evil.example.com") && e.contains("id.example.com") && !e.contains("not allowed"), "{e}");
        assert!(said(answer("one", Some("https://id.example.com"), None)).await.contains("not waiting"), "one answer, right or wrong, is all there is");
        assert!(said(answer("two", None, None)).await.contains("always says who it is"));
        assert!(said(answer("three", Some("https://id.example.com"), Some("access_denied"))).await.contains("not allowed"));
    }

    #[test]
    fn an_answer_is_read_from_a_pasted_address() {
        let a = Answer::from_address(" http://127.0.0.1:7341/tools/signed-in?code=a%2Fb&state=xyz&iss=https%3A%2F%2Fid.example.com#x ").unwrap();
        assert_eq!((a.code.as_deref(), a.state.as_deref(), a.iss.as_deref()), (Some("a/b"), Some("xyz"), Some("https://id.example.com")));
        assert!(Answer::from_address("https://id.example.com/login").is_err());
    }

    #[test]
    fn where_things_are_written_down_is_worked_out_from_the_address() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert_eq!(well_known(&u("https://a.example/x/mcp?k=1"), "oauth-protected-resource", true).as_str(), "https://a.example/.well-known/oauth-protected-resource/x/mcp");
        assert_eq!(well_known(&u("https://a.example/x/mcp"), "oauth-protected-resource", false).as_str(), "https://a.example/.well-known/oauth-protected-resource");
        assert_eq!(resource_of(&u("https://a.example/")), "https://a.example");
        assert_eq!(resource_of(&u("https://a.example/mcp")), "https://a.example/mcp");
        // The verifier of RFC 7636's own example.
        assert_eq!(challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
