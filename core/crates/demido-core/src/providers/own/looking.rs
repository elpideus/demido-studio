//! Finding out what is at an address: where it leads, which program answers there, and what its models can do.
//!
//! Every one of these programs lists its models at `/v1/models`. How much a model holds, whether it takes pictures and
//! how it thinks, each says in its own way, read from its own documentation and source on 2026-12-29: Ollama at
//! `/api/show` and `/api/ps`, LM Studio at `/api/v1/models` (before 0.4: `/api/v0/models`), llama.cpp's server at
//! `/props`, vLLM in the list itself. Looking never has a server load a model.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::{Host, Url};

use super::{OwnKind, OwnState, RunsAt};
use crate::vault::HIDDEN;
use crate::{Error, Result, VERSION};

/// Looks a name up: the numbers it leads to.
pub(super) type Names = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send>> + Send + Sync>;

/// Said when a name that is to be asked only at home leads nowhere but to the internet.
const LEADS_AWAY: &str = "leads to the internet";
/// How long a server has to say what it is. It has nothing to work out for that.
const SAYS_WITHIN: Duration = Duration::from_secs(10);
/// The longest silence while a question is answered: a large model that must be loaded first, on a slow disk, and a long
/// conversation read without a graphics card take many minutes. The person can stop it, and a computer that is gone is
/// noticed sooner (`tcp_keepalive`).
const SILENT_AT_MOST: Duration = Duration::from_secs(30 * 60);
/// The most a server may say of itself.
const LONGEST: usize = 16 * 1024 * 1024;

/// The ways out: to this computer and the home network, and to the rest of the world.
pub(super) struct Net {
    names: Names,
    near: reqwest::Client,
    far: reqwest::Client,
}

/// Whether a number is this computer's own.
fn is_ours(ip: IpAddr) -> bool {
    if ip.is_loopback() {
        return true;
    }
    // What a computer sends to itself it sends from that same address. Nothing is sent by this, only the way is looked up.
    // (That a socket can be bound to an address says less: a system can be set to allow that for any.)
    let any: IpAddr = if ip.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { Ipv6Addr::UNSPECIFIED.into() };
    UdpSocket::bind((any, 0)).and_then(|s| s.connect((ip, 9)).and_then(|()| s.local_addr())).is_ok_and(|from| from.ip() == ip)
}

/// Whether a number is on this computer or its own network. Only the ranges that are set aside for that count: "not on the
/// internet", as `web::guard` has it to keep a model out, takes in others too, and of none of those may be said that what is
/// sent there stays at home.
fn is_near(ip: IpAddr) -> bool {
    let at_home = match ip.to_canonical() {
        // The last is what networks between a person's own computers use, such as Tailscale's.
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1])),
        IpAddr::V6(v6) => v6.is_unique_local() || v6.is_unicast_link_local(),
    };
    at_home || is_ours(ip)
}

async fn numbers(names: &Names, host: &str) -> std::io::Result<Vec<IpAddr>> {
    let plain = host.trim_end_matches('.').to_ascii_lowercase();
    // Not every system looks up `something.localhost`, and none may lead elsewhere.
    if plain == "localhost" || plain.ends_with(".localhost") {
        return Ok(vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()]);
    }
    names(host.to_string()).await
}

/// Hands back only numbers on this computer or its own network, so that the number that was judged is the one that is
/// connected to.
struct NearOnly(Names);

impl Resolve for NearOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let (names, host) = (self.0.clone(), name.as_str().to_string());
        Box::pin(async move {
            let near: Vec<SocketAddr> = numbers(&names, &host).await?.into_iter().filter(|ip| is_near(*ip)).map(|ip| SocketAddr::new(ip, 0)).collect();
            if near.is_empty() {
                return Err(format!("{host} {LEADS_AWAY}").into());
            }
            Ok(Box::new(near.into_iter()) as Addrs)
        })
    }
}

impl Net {
    pub(super) fn new() -> Self {
        let names: Names = Arc::new(|host| Box::pin(async move { Ok(tokio::net::lookup_host((host.as_str(), 0)).await?.map(|a| a.ip()).collect()) }));
        let far = Self::client().build().expect("an HTTP client with these settings can always be made");
        Self::with(names, far)
    }

    pub(super) fn with(names: Names, far: reqwest::Client) -> Self {
        // What is asked at home goes there straight, through nobody's proxy.
        let near = Self::client().no_proxy().dns_resolver(Arc::new(NearOnly(names.clone()))).build().expect("an HTTP client with these settings can always be made");
        Self { names, near, far }
    }

    /// Never sent on to another address: where a server is was judged by the one it was given with.
    pub(super) fn client() -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .user_agent(format!("DemidoStudio/{VERSION} (+https://github.com/elpideus/demido-studio)"))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(SILENT_AT_MOST)
            .tcp_keepalive(Duration::from_secs(20))
    }

    pub(super) fn http(&self, place: RunsAt) -> &reqwest::Client {
        if place.is_near() { &self.near } else { &self.far }
    }

    /// An address as people have it, and where it leads: without `http://`, with what the program's own page showed after
    /// it, or `0.0.0.0`, which is what a server says when it listens to everyone.
    pub(super) async fn read(&self, given: &str) -> Result<(Url, RunsAt)> {
        let given = given.trim();
        if given.is_empty() {
            return Err(Error::Invalid("Give the server's address, as its program shows it: http://127.0.0.1:1234, for example.".into()));
        }
        let with_scheme = given.contains("://");
        let not_one = || Error::Invalid(format!("\"{given}\" is not the address of a server. One looks like http://127.0.0.1:1234."));
        let mut url = Url::parse(&if with_scheme { given.to_string() } else { format!("http://{given}") }).map_err(|_| not_one())?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::Invalid(format!("A server is asked over http or https, not {}.", url.scheme())));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(Error::Invalid("Leave the name and password out of the address: a key has a place of its own.".into()));
        }
        match url.host() {
            None => return Err(not_one()),
            Some(Host::Ipv4(ip)) if ip.is_unspecified() => url.set_ip_host(Ipv4Addr::LOCALHOST.into()).map_err(|_| not_one())?,
            Some(Host::Ipv6(ip)) if ip.is_unspecified() => url.set_ip_host(Ipv6Addr::LOCALHOST.into()).map_err(|_| not_one())?,
            Some(_) => {}
        }
        url.set_query(None);
        url.set_fragment(None);
        let place = self.place_of(&url).await?;
        // What is out on the internet speaks https, unless the person wrote otherwise.
        if !with_scheme && !place.is_near() {
            url.set_scheme("https").map_err(|_| not_one())?;
        }
        Ok((url, place))
    }

    async fn place_of(&self, url: &Url) -> Result<RunsAt> {
        let all = match url.host() {
            Some(Host::Ipv4(ip)) => vec![IpAddr::V4(ip)],
            Some(Host::Ipv6(ip)) => vec![IpAddr::V6(ip).to_canonical()],
            Some(Host::Domain(name)) => numbers(&self.names, name).await.unwrap_or_default(),
            None => Vec::new(),
        };
        if all.is_empty() {
            return Err(Error::Net(format!("There is no computer called {} that this one can find. Is it on, and is the name right?", url.host_str().unwrap_or_default())));
        }
        // One that is reached at home and from outside is asked at home, and only there (`NearOnly`).
        let near: Vec<IpAddr> = all.into_iter().filter(|ip| is_near(*ip)).collect();
        Ok(if near.is_empty() {
            RunsAt::Elsewhere
        } else if near.iter().all(|ip| is_ours(*ip)) {
            RunsAt::Here
        } else {
            RunsAt::Home
        })
    }

    /// What answers at the first of these addresses that has a list of models. `had`: what was known of its models, some
    /// of which it says only while a model is loaded.
    pub(super) async fn find(&self, place: RunsAt, bases: &[String], key: Option<&str>, had: &[Seen]) -> std::result::Result<Found, Miss> {
        let mut first = None;
        for base in bases {
            let at = At { http: self.http(place), root: base.strip_suffix("/v1").unwrap_or(base), key };
            match at.get(&format!("{base}/models")).await {
                Ok(said) => {
                    // Ollama without a model has nothing where the list would be.
                    let none = Vec::new();
                    let data = if said["data"].is_null() && said["object"] == "list" { Some(&none) } else { said["data"].as_array() };
                    if let Some(data) = data.filter(|d| d.iter().all(|m| m["id"].is_string())) {
                        let (kind, mut models) = at.look(data).await;
                        for seen in &mut models {
                            seen.keep_from(had);
                        }
                        return Ok(Found { address: base.clone(), kind, models });
                    }
                    first.get_or_insert(Miss::Strange("it gave no list of models".into()));
                }
                // The other addresses are at the same computer.
                Err(miss @ (Miss::Silent(_) | Miss::Key(_))) => return Err(miss),
                Err(miss) => {
                    first.get_or_insert(miss);
                }
            }
        }
        Err(first.unwrap_or_else(|| Miss::Strange("it gave no list of models".into())))
    }
}

/// What is said of a server that was at home when it was added and is not any more.
pub(super) fn moved(address: &str) -> String {
    format!("{address} was on this computer or your home network, and leads to the internet now. Nothing is sent there. If that is right, save its address again.")
}

/// An address as it is written down and shown: without a `/` at its end.
pub(super) fn written(url: &Url) -> String {
    format!("{}{}", url.origin().ascii_serialization(), url.path().trim_end_matches('/'))
}

/// Where the OpenAI way of asking may be at an address people give: at `/v1` under it, at a version it already ends in,
/// or right there. What a program shows as the address of one thing it does (`/v1/chat/completions`) is cut back.
pub(super) fn bases(url: &Url) -> Vec<String> {
    let origin = url.origin().ascii_serialization();
    let mut path = url.path().trim_end_matches('/');
    for end in ["/chat/completions", "/completions", "/embeddings", "/responses", "/messages", "/models", "/chat", "/api/tags", "/api/generate", "/api/show", "/api/ps", "/api/version"] {
        if let Some(rest) = path.strip_suffix(end) {
            path = rest.trim_end_matches('/');
            break;
        }
    }
    let versioned = path.rsplit('/').next().and_then(|last| last.strip_prefix('v')).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    let mut paths = Vec::new();
    if versioned {
        paths.push(path.to_string());
        // LM Studio's own way of asking has a version too, beside OpenAI's.
        if let Some(rest) = path.strip_suffix("/api/v1").or_else(|| path.strip_suffix("/api/v0")) {
            paths.push(format!("{rest}/v1"));
        }
    } else {
        paths.push(format!("{}/v1", path.strip_suffix("/api").unwrap_or(path)));
        paths.push(path.to_string());
    }
    paths.into_iter().map(|path| format!("{origin}{path}")).collect()
}

/// What answers at an address.
#[derive(Debug)]
pub(super) struct Found {
    /// Where it is asked, `/v1` included.
    pub address: String,
    pub kind: OwnKind,
    pub models: Vec<Seen>,
}

/// Why there is no list of models.
#[derive(Debug)]
pub(super) enum Miss {
    /// Nothing answers.
    Silent(String),
    /// It wants a key, or another one.
    Key(String),
    /// Something answers, and it is not a model server.
    Strange(String),
}

impl Miss {
    pub(super) fn state(&self) -> OwnState {
        match self {
            Miss::Silent(why) if why.contains(LEADS_AWAY) => OwnState::Moved,
            Miss::Silent(_) => OwnState::Silent,
            Miss::Key(_) => OwnState::Refused,
            Miss::Strange(_) => OwnState::Strange,
        }
    }

    /// In words for the person. `kind`: which program it was, when that is known. `had_key`: it was given one.
    pub(super) fn told(self, address: &str, place: RunsAt, kind: OwnKind, had_key: bool) -> Error {
        match self {
            Miss::Silent(why) if why.contains(LEADS_AWAY) => Error::Net(moved(address)),
            Miss::Silent(why) => {
                let start = match kind {
                    OwnKind::LmStudio => " In LM Studio the server is started at the top of the Developer page.",
                    _ => "",
                };
                let listens = if place == RunsAt::Home {
                    " If it is, it may listen only to its own computer: let it be reached from the network too (LM Studio: \"Serve on Local Network\"; Ollama: OLLAMA_HOST=0.0.0.0; llama.cpp and vLLM: --host 0.0.0.0)."
                } else {
                    ""
                };
                Error::Net(format!("Nothing answers at {address}. Is the server running?{start}{listens} ({why})"))
            }
            Miss::Key(why) if had_key => Error::Invalid(format!("The server at {address} did not accept the key. Check it. ({why})")),
            Miss::Key(why) => Error::Invalid(format!("The server at {address} wants a key. Give the one it was started with. ({why})")),
            Miss::Strange(why) => Error::Invalid(format!(
                "Something answers at {address}, but it is no model server that Demido can talk to: {why}. Demido asks the way OpenAI's programs do, which LM Studio, Ollama, llama.cpp and vLLM all take."
            )),
        }
    }
}

/// What a server says when something is wrong, in one line and without the key it was asked with: some repeat it.
pub(super) fn words_of(said: &Value, status: reqwest::StatusCode, key: Option<&str>) -> String {
    let error = &said["error"];
    // OpenAI's way, Ollama's, and that of the programs built on FastAPI.
    let words = [&error["message"], error, &said["message"], &said["detail"]].into_iter().find_map(|w| w.as_str()).filter(|w| !w.trim().is_empty());
    let words = match words {
        Some(words) => clean(words, key),
        None => format!("it answered {status}"),
    };
    if words.chars().count() > 300 { format!("{}…", words.chars().take(300).collect::<String>()) } else { words }
}

pub(super) fn clean(words: &str, key: Option<&str>) -> String {
    let words = words.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    match key {
        Some(key) => words.replace(key, HIDDEN),
        None => words,
    }
}

/// A model as its server shows it. What it does not say is `None`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Seen {
    /// Its name at the server.
    pub name: String,
    /// Its name for a person.
    pub title: String,
    /// How many tokens the server gives a conversation with it.
    pub context: Option<u64>,
    /// How many it could be given.
    pub most: Option<u64>,
    pub images: Option<bool>,
    /// What its thinking can be set to besides off. Empty: it does not think.
    pub thinking: Option<Vec<String>>,
    pub always_thinks: bool,
    /// The computer the server sends its questions on to (Ollama's cloud models).
    pub sent_on_to: Option<String>,
    /// What changes when the model behind the name does.
    pub digest: Option<String>,
}

impl Seen {
    fn named(name: &str) -> Self {
        let last = name.rsplit(['/', '\\']).next().filter(|l| !l.is_empty()).unwrap_or(name);
        Self { name: name.into(), title: last.strip_suffix(".gguf").unwrap_or(last).into(), ..Self::default() }
    }

    /// What was learned before and is not said now stays: a server may know some of it only while the model is loaded.
    fn keep_from(&mut self, had: &[Seen]) {
        let Some(had) = had.iter().find(|h| h.name == self.name && h.digest == self.digest) else { return };
        self.context = self.context.or(had.context);
        self.most = self.most.or(had.most);
        self.images = self.images.or(had.images);
        if self.thinking.is_none() {
            (self.thinking, self.always_thinks) = (had.thinking.clone(), had.always_thinks);
        }
    }
}

/// Ways to set thinking, from the least.
const LEVELS: [&str; 7] = ["minimal", "low", "medium", "high", "xhigh", "ultra", "max"];

/// What thinking can be set to, from the settings a server lists: words, `on` and `off`, or true and false. And whether
/// it cannot be turned off.
fn thinking_in(settings: &[Value]) -> (Vec<String>, bool) {
    let off = settings.iter().any(|s| *s == false || *s == "off" || *s == "none");
    let mut levels: Vec<String> = settings.iter().filter_map(|s| s.as_str()).filter(|s| !matches!(*s, "on" | "off" | "none")).map(str::to_string).collect();
    levels.sort_by_key(|l| LEVELS.iter().position(|known| known == l).unwrap_or(LEVELS.len()));
    if levels.is_empty() && settings.iter().any(|s| *s == true || *s == "on") {
        levels.push("on".into());
    }
    let always = !off && !levels.is_empty();
    (levels, always)
}

/// A name that is not a model to talk to, where nothing else says so.
fn is_not_for_talking(name: &str) -> bool {
    let name = name.to_lowercase();
    ["embed", "rerank", "whisper", "bge-", "-tts", "tts-"].iter().any(|w| name.contains(w))
}

/// A server as it is asked about itself.
struct At<'a> {
    http: &'a reqwest::Client,
    /// Its address without `/v1`, where its own way of asking is.
    root: &'a str,
    key: Option<&'a str>,
}

impl At<'_> {
    async fn get(&self, url: &str) -> std::result::Result<Value, Miss> {
        self.said(self.http.get(url)).await
    }

    async fn said(&self, request: reqwest::RequestBuilder) -> std::result::Result<Value, Miss> {
        let request = match self.key {
            Some(key) => request.bearer_auth(key),
            None => request,
        };
        let silent = |e: reqwest::Error| Miss::Silent(if e.is_timeout() { "it did not answer in time".into() } else { crate::error::without_number(&crate::runtime::root_cause(&e)) });
        let mut res = request.timeout(SAYS_WITHIN).send().await.map_err(silent)?;
        let status = res.status();
        if status.is_redirection() {
            let to = res.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or("another address").to_string();
            return Err(Miss::Strange(format!("it sends on to {to}, and Demido does not follow. Give that address, if it is the server's")));
        }
        let mut all = Vec::new();
        while let Some(piece) = res.chunk().await.map_err(silent)? {
            all.extend_from_slice(&piece);
            if all.len() > LONGEST {
                return Err(Miss::Strange("it says too much of itself".into()));
            }
        }
        let said: std::result::Result<Value, _> = serde_json::from_slice(&all);
        if status.is_success() {
            return said.map_err(|_| Miss::Strange("it gave a page and not a list of models".into()));
        }
        let words = words_of(&said.unwrap_or(Value::Null), status, self.key);
        Err(if matches!(status.as_u16(), 401 | 403) { Miss::Key(words) } else { Miss::Strange(words) })
    }

    /// Which program this is and what its models can do, from its list of them.
    async fn look(&self, data: &[Value]) -> (OwnKind, Vec<Seen>) {
        match data.first().and_then(|m| m["owned_by"].as_str()) {
            Some("llamacpp") => return (OwnKind::LlamaCpp, self.llama_cpp(data).await),
            Some("vllm") => return (OwnKind::Vllm, data.iter().filter_map(plain_model).collect()),
            _ => {}
        }
        // LM Studio answers any address, some with an error in it: what it says is looked at, not that it answers.
        for path in ["/api/v1/models", "/api/v0/models"] {
            if let Ok(said) = self.get(&format!("{}{path}", self.root)).await
                && let Some(rows) = said["models"].as_array().or(said["data"].as_array())
                && rows.iter().all(|m| m["type"].is_string() && (m["key"].is_string() || m["state"].is_string()))
            {
                return (OwnKind::LmStudio, data.iter().filter_map(|m| lm_studio_model(m["id"].as_str()?, rows)).collect());
            }
        }
        if let Ok(said) = self.get(&format!("{}/api/version", self.root)).await
            && said["version"].is_string()
            && let Ok(tags) = self.get(&format!("{}/api/tags", self.root)).await
            && let Some(tags) = tags["models"].as_array()
        {
            return (OwnKind::Ollama, self.ollama(data, tags).await);
        }
        (OwnKind::Other, data.iter().filter_map(plain_model).collect())
    }

    async fn ollama(&self, data: &[Value], tags: &[Value]) -> Vec<Seen> {
        let running = self.get(&format!("{}/api/ps", self.root)).await.unwrap_or_default();
        let running = running["models"].as_array().cloned().unwrap_or_default();
        let each = data.iter().filter_map(|m| m["id"].as_str()).map(|name| {
            let (tag, running) = (tags.iter().find(|t| t["name"] == name), running.iter().find(|r| r["name"] == name));
            async move {
                let show = self.said(self.http.post(format!("{}/api/show", self.root)).json(&json!({ "model": name }))).await.unwrap_or_default();
                ollama_model(name, tag.unwrap_or(&Value::Null), &show, running.unwrap_or(&Value::Null))
            }
        });
        // Collected first: a stream that still holds the closure is not `Send` as far as the compiler can tell.
        let each: Vec<_> = each.collect();
        futures_util::stream::iter(each).buffered(4).collect::<Vec<_>>().await.into_iter().flatten().collect()
    }

    async fn llama_cpp(&self, data: &[Value]) -> Vec<Seen> {
        let props = self.get(&format!("{}/props", self.root)).await.unwrap_or_default();
        // One that runs several models says of each whether it is loaded, and is asked only about those: asked about
        // another, it would load it.
        let several = props["role"] == "router";
        let mut models = Vec::new();
        for m in data {
            let Some(name) = m["id"].as_str() else { continue };
            let own = if !several {
                props.clone()
            } else if m["status"]["value"] == "loaded" {
                let named = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
                self.get(&format!("{}/props?model={named}&autoload=false", self.root)).await.unwrap_or_default()
            } else {
                Value::Null
            };
            models.extend(llama_cpp_model(name, m, &own));
        }
        models
    }
}

/// A model of vLLM, or of a server that is none of the others: what stands in the list.
fn plain_model(m: &Value) -> Option<Seen> {
    let name = m["id"].as_str().filter(|n| !is_not_for_talking(n))?;
    let modalities = m["architecture"]["input_modalities"].as_array();
    Some(Seen {
        context: ["max_model_len", "context_length", "context_window", "max_context_length"].iter().find_map(|k| m[k].as_u64()).or(m["meta"]["n_ctx"].as_u64()).filter(|n| *n > 0),
        images: modalities.map(|all| all.iter().any(|x| x == "image")),
        ..Seen::named(name)
    })
}

/// A model as LM Studio describes it: its rows are its models, by their key, with those that are loaded and how.
fn lm_studio_model(name: &str, rows: &[Value]) -> Option<Seen> {
    let loaded = |row: &Value| row["loaded_instances"].as_array().cloned().unwrap_or_default();
    let Some(row) = rows.iter().find(|r| r["key"] == name || r["id"] == name).or_else(|| rows.iter().find(|r| loaded(r).iter().any(|i| i["id"] == name))) else {
        return (!is_not_for_talking(name)).then(|| Seen::named(name));
    };
    if !matches!(row["type"].as_str(), Some("llm" | "vlm")) {
        return None;
    }
    let instances = loaded(row);
    let instance = instances.iter().find(|i| i["id"] == name).or(instances.first());
    let mut seen = Seen::named(name);
    if let Some(title) = row["display_name"].as_str() {
        seen.title = title.into();
    }
    seen.context = instance.and_then(|i| i["config"]["context_length"].as_u64()).or(row["loaded_context_length"].as_u64());
    seen.most = row["max_context_length"].as_u64();
    let can = &row["capabilities"];
    if can.is_object() {
        seen.images = can["vision"].as_bool();
        // It says nothing of thinking for a model that has none to set.
        let (levels, always) = thinking_in(can["reasoning"]["allowed_options"].as_array().map_or(&[][..], |a| a));
        (seen.thinking, seen.always_thinks) = (Some(levels), always);
    } else {
        // Before 0.4 only the kind of model told it.
        seen.images = Some(row["type"] == "vlm");
    }
    Some(seen)
}

/// A model as Ollama describes it: its row in the list, its own page, and its row among those loaded now.
fn ollama_model(name: &str, tag: &Value, show: &Value, running: &Value) -> Option<Seen> {
    let can: Vec<&str> = show["capabilities"].as_array().or(tag["capabilities"].as_array()).into_iter().flatten().filter_map(|c| c.as_str()).collect();
    if if can.is_empty() { is_not_for_talking(name) } else { !can.contains(&"completion") } {
        return None;
    }
    let number = |v: &Value| v.as_u64().filter(|n| *n > 0);
    let most = show["model_info"].as_object().and_then(|info| info.iter().find(|(k, _)| k.ends_with(".context_length")).and_then(|(_, v)| number(v))).or(number(&tag["details"]["context_length"]));
    let sent_on_to = [&show["remote_host"], &tag["remote_host"]].iter().find_map(|h| h.as_str()).filter(|h| !h.is_empty()).map(|host| {
        // `https://ollama.com:443`, for a person.
        url::Url::parse(host).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| host.to_string())
    });
    // What a loaded model was given, or what was set for it. Nothing else says it: the rest is worked out as it loads.
    let set = show["parameters"].as_str().and_then(|p| p.lines().find_map(|l| l.trim().strip_prefix("num_ctx")?.trim().parse::<u64>().ok()));
    let context = number(&running["context_length"]).or(number(&show["serving_context_length"])).or(set).map(|c| most.map_or(c, |m| c.min(m)));
    let (thinking, always_thinks) = match show["thinking"]["values"].as_array() {
        Some(values) => thinking_in(values),
        None if can.contains(&"thinking") => (vec!["on".into()], false),
        None => (Vec::new(), false),
    };
    Some(Seen {
        // A model in the cloud is given all it can hold.
        context: if sent_on_to.is_some() { most } else { context },
        most,
        images: (!can.is_empty()).then(|| can.contains(&"vision")),
        thinking: (!can.is_empty()).then_some(thinking),
        always_thinks,
        sent_on_to,
        digest: tag["digest"].as_str().map(str::to_string),
        ..Seen::named(name)
    })
}

/// A model as llama.cpp's server describes it: its row in the list, and its properties while it is loaded.
fn llama_cpp_model(name: &str, m: &Value, props: &Value) -> Option<Seen> {
    let modalities = |k: &str| m["architecture"][k].as_array().map(|all| all.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>());
    if modalities("output_modalities").is_some_and(|out| !out.contains(&"text")) || is_not_for_talking(name) {
        return None;
    }
    let mut seen = Seen { most: m["meta"]["n_ctx_train"].as_u64().or(m["context_length"].as_u64()), images: modalities("input_modalities").map(|all| all.contains(&"image")), ..Seen::named(name) };
    if props["default_generation_settings"].is_object() {
        let can = crate::engine::abilities_in(props);
        seen.context = props["default_generation_settings"]["n_ctx"].as_u64();
        seen.images = Some(can.takes.iter().any(|t| t == "images"));
        seen.thinking = Some(can.thinking);
    } else {
        // What it is started with, when that was set.
        let args: Vec<&str> = m["status"]["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
        seen.context = args.iter().position(|a| matches!(*a, "-c" | "--ctx-size" | "-ctx")).and_then(|at| args.get(at + 1)?.parse().ok());
    }
    seen.context = seen.context.filter(|n| *n > 0);
    Some(seen)
}
