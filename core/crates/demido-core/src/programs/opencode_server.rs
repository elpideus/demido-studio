//! OpenCode signed in to providers (DECISIONS U46): through OpenCode's own server, as its own command line and window
//! do it, so that nothing of its sign-in is Demido's.
//!
//! OpenCode 2.x keeps its sign-ins ("integrations": an API key, or a provider's own sign-in in the browser) in its own
//! service; `opencode auth login` asks for them in a terminal, and Demido has none. So Demido starts `opencode serve`
//! in OpenCode's profile (U28), on this computer's own address and a port of its own, reads the password it prints,
//! and asks its API: the integrations and how each signs in (`GET /api/integration`), a key
//! (`POST …/connect/key`), a sign-in in the browser (`POST …/connect/oauth`, then its state, or the code the page
//! shows), a sign-in taken away (`DELETE /api/credential/…`). The key goes from the person to OpenCode once; Demido
//! keeps nothing of it, and never reads what OpenCode keeps. The server stops after ten idle minutes.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::AsyncBufReadExt;
use utoipa::ToSchema;

use super::{Spawner, Started};
use crate::{Error, Result};

/// How long OpenCode has to say where it listens.
const STARTS_WITHIN: Duration = Duration::from_secs(30);
/// How long its plugins have to say which integrations there are.
const INTEGRATIONS_WITHIN: Duration = Duration::from_secs(60);
/// An idle server is stopped after this.
pub(crate) const IDLE_FOR: Duration = Duration::from_secs(600);

/// A provider OpenCode can sign in to, and how; and its sign-ins there.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Integration {
    pub id: String,
    pub name: String,
    /// The ways to sign in that Demido can offer: an API key, or a sign-in in the browser (each by its id).
    pub methods: Vec<SignInWay>,
    /// Its sign-ins kept by OpenCode now.
    pub connections: Vec<Connection>,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct SignInWay {
    /// `key` or `oauth`.
    pub kind: String,
    /// For `oauth`: the method's id, as OpenCode names it.
    pub id: Option<String>,
    /// What OpenCode calls it: "Sign in with ChatGPT".
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Connection {
    /// OpenCode's id for it: what takes it away.
    pub id: String,
    pub label: String,
    /// How it was made: `key`, an OAuth method's id; or `environment`, from a variable OpenCode was given.
    pub method: String,
}

/// A sign-in in the browser, under way.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Attempt {
    pub attempt: String,
    /// The provider's page.
    pub url: String,
    /// What the provider asks the person to do there, in OpenCode's words.
    pub instructions: String,
    /// The page shows a code the person brings back (`complete`); otherwise it ends by itself.
    pub code: bool,
    /// The address the browser ends at may be pasted instead, when that browser cannot reach this computer.
    pub paste: bool,
}

/// How a sign-in in the browser stands: `pending`, `complete`, `failed`, `expired`.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct AttemptState {
    pub state: String,
    pub message: Option<String>,
}

/// OpenCode's server, running.
pub(crate) struct OpenCodeServer {
    /// The process, ended when this is dropped.
    _started: Started,
    base: String,
    password: String,
    http: reqwest::Client,
    pub(crate) used: Instant,
}

impl OpenCodeServer {
    /// Starts `opencode serve` on this computer's own address, and reads where it listens and its password.
    pub(crate) async fn start(spawner: &dyn Spawner, program: &Path, cwd: &Path, env: &[(&str, String)]) -> Result<Self> {
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| Error::Other(crate::refused::logged("No port was free for OpenCode.", &e)))?;
        let args: Vec<String> = ["serve", "--hostname", "127.0.0.1", "--port", &port.to_string()].iter().map(|s| s.to_string()).collect();
        let mut started = spawner.spawn(program, &args, cwd, env)?;
        let (mut base, mut password) = (None, None);
        let read = async {
            let mut line = String::new();
            while base.is_none() || password.is_none() {
                line.clear();
                if started.stdout.read_line(&mut line).await? == 0 {
                    break;
                }
                let line = strip_colours(line.trim());
                if let Some(at) = line.strip_prefix("server listening on ") {
                    base = Some(at.trim().trim_end_matches('/').to_string());
                } else if let Some(p) = line.strip_prefix("server password ") {
                    password = Some(p.trim().to_string());
                }
            }
            Ok::<_, std::io::Error>(())
        };
        match tokio::time::timeout(STARTS_WITHIN, read).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(Error::Other(crate::refused::logged("OpenCode's server could not be read.", &e))),
            Err(_) => return Err(Error::Other(format!("OpenCode's server did not say where it listens within {} seconds.", STARTS_WITHIN.as_secs()))),
        }
        let (Some(base), Some(password)) = (base, password) else {
            let said = started.stderr.lock().map(|s| s.trim().to_string()).unwrap_or_default();
            return Err(Error::Other(format!("OpenCode's server ended before it said where it listens. {said}")));
        };
        // Only this computer's own address: the password goes nowhere else.
        if !(base.starts_with("http://127.0.0.1:") || base.starts_with("http://localhost:") || base.starts_with("http://[::1]:")) {
            return Err(Error::Other(format!("OpenCode's server listens at {base}, which is not this computer's own address.")));
        }
        let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build().map_err(|e| Error::Other(e.to_string()))?;
        Ok(Self { _started: started, base, password, http, used: Instant::now() })
    }

    async fn call(&mut self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        self.used = Instant::now();
        let mut request = self.http.request(method, format!("{}{path}", self.base)).basic_auth("opencode", Some(&self.password));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let answer = request.send().await.map_err(|e| Error::Other(crate::refused::logged("OpenCode's server did not answer.", &e.without_url())))?;
        let status = answer.status();
        let text = answer.text().await.unwrap_or_default();
        let said: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !status.is_success() {
            let message = said["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("OpenCode answered {status}."));
            return Err(if status.is_client_error() { Error::Invalid(message) } else { Error::Other(message) });
        }
        Ok(said)
    }

    /// The integrations, once OpenCode's plugins have said which there are (a moment after it starts).
    pub(crate) async fn integrations(&mut self) -> Result<Vec<Integration>> {
        let asked = Instant::now();
        loop {
            let said = self.call(reqwest::Method::GET, "/api/integration", None).await?;
            let list = read_integrations(&said);
            if !list.is_empty() {
                return Ok(list);
            }
            if asked.elapsed() > INTEGRATIONS_WITHIN {
                return Err(Error::Other("OpenCode named no provider it can sign in to.".into()));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    pub(crate) async fn connect_key(&mut self, integration: &str, key: &str, label: Option<&str>) -> Result<()> {
        let mut body = json!({ "key": key });
        if let Some(label) = label.map(str::trim).filter(|l| !l.is_empty()) {
            body["label"] = json!(label);
        }
        self.call(reqwest::Method::POST, &format!("/api/integration/{}/connect/key", segment(integration)), Some(body)).await.map(|_| ())
    }

    pub(crate) async fn oauth(&mut self, integration: &str, method: &str) -> Result<Attempt> {
        let said = self.call(reqwest::Method::POST, &format!("/api/integration/{}/connect/oauth", segment(integration)), Some(json!({ "methodID": method }))).await?;
        let a = &said["data"];
        Ok(Attempt {
            attempt: a["attemptID"].as_str().ok_or_else(|| Error::Other("OpenCode began no sign-in.".into()))?.to_string(),
            url: a["url"].as_str().unwrap_or_default().to_string(),
            instructions: a["instructions"].as_str().unwrap_or_default().to_string(),
            code: a["mode"] == "code",
            paste: a["paste"] == true,
        })
    }

    pub(crate) async fn oauth_state(&mut self, integration: &str, attempt: &str) -> Result<AttemptState> {
        let said = self.call(reqwest::Method::GET, &format!("/api/integration/{}/connect/oauth/{}", segment(integration), segment(attempt)), None).await?;
        Ok(AttemptState { state: said["data"]["status"].as_str().unwrap_or("pending").to_string(), message: said["data"]["message"].as_str().map(str::to_string) })
    }

    pub(crate) async fn oauth_complete(&mut self, integration: &str, attempt: &str, code: &str) -> Result<()> {
        self.call(reqwest::Method::POST, &format!("/api/integration/{}/connect/oauth/{}/complete", segment(integration), segment(attempt)), Some(json!({ "code": code.trim() }))).await.map(|_| ())
    }

    pub(crate) async fn oauth_cancel(&mut self, integration: &str, attempt: &str) -> Result<()> {
        self.call(reqwest::Method::DELETE, &format!("/api/integration/{}/connect/oauth/{}", segment(integration), segment(attempt)), None).await.map(|_| ())
    }

    pub(crate) async fn remove(&mut self, credential: &str) -> Result<()> {
        self.call(reqwest::Method::DELETE, &format!("/api/credential/{}", segment(credential)), None).await.map(|_| ())
    }
}

/// One part of a path: an id as OpenCode makes them, never anything that would leave its place in the path.
fn segment(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')).collect::<String>().replace("..", "")
}

fn strip_colours(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The integrations as OpenCode 2.5.1 lists them: the sign-ins Demido can offer (a key, a sign-in in the browser),
/// and the sign-ins it keeps. One with no such way and no sign-in is left out (a variable, a command).
pub(crate) fn read_integrations(said: &Value) -> Vec<Integration> {
    said["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let id = i["id"].as_str()?.to_string();
            let methods: Vec<SignInWay> = i["methods"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|m| m["type"] == "key" || m["type"] == "oauth")
                .map(|m| SignInWay { kind: m["type"].as_str().unwrap_or_default().to_string(), id: m["id"].as_str().map(str::to_string), label: m["label"].as_str().map(str::to_string) })
                .collect();
            let connections: Vec<Connection> = i["connections"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| Connection {
                    id: c["id"].as_str().unwrap_or_default().to_string(),
                    label: c["label"].as_str().or(c["name"].as_str()).unwrap_or_default().to_string(),
                    method: if c["type"] == "env" { "environment".into() } else { c["method"].as_str().unwrap_or("key").to_string() },
                })
                .collect();
            (!methods.is_empty() || !connections.is_empty()).then(|| Integration { id, name: i["name"].as_str().unwrap_or_default().to_string(), methods, connections })
        })
        .collect()
}
