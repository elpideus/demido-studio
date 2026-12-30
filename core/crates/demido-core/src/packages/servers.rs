//! What is done with MCP servers: added, read again, agreed to, signed in to, used, removed (DECISIONS C14, C22 to C26).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;
use utoipa::ToSchema;

use super::external::{self, Answer, Era, Listing, Server, ServerTool};
use super::http::{self, Challenge, Http, To, Wrong};
use super::signin::{self, Begun, Client, SignedIn, Tokens};
use super::talk::{self, Answered, Facts, How, Program};
use super::{Packages, name_is_fine};
use crate::sandbox::Sandbox;
use crate::vault::Vault;
use crate::{Error, Result, files, now_ms};

/// How old what is known of a server's tools may be when one of them is used: then it is asked again first.
const READ_AGAIN_AFTER: i64 = 24 * 60 * 60 * 1000;
/// A sign-in that runs out in less than this is renewed before it is used.
const RENEWED_BEFORE: i64 = 60 * 1000;
/// How long taking a sign-in back may take, when a server is removed: nobody waits longer for it.
const TAKING_BACK: std::time::Duration = std::time::Duration::from_secs(20);

/// A server as the person gives it: a command, or an address.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewServer {
    /// Small letters, digits and `_`; its tools are offered as `mcp_<name>_<tool>`.
    pub name: String,
    /// The command that starts it, run shut in the sandbox.
    #[serde(default)]
    pub command: Option<String>,
    /// The folder of the person's that program is in: it starts there, and may read what is in it. Not needed for one
    /// that is installed on the computer.
    #[serde(default)]
    pub folder: Option<String>,
    /// Where it is, for one reached over HTTP: `https://mcp.example.com/mcp`.
    #[serde(default)]
    pub address: Option<String>,
    /// The person says that this address is on this computer or their own network.
    #[serde(default)]
    pub near: bool,
    /// Headers it wants with every request, such as a key. Their values are kept in the vault.
    #[serde(default)]
    pub headers: Vec<NewHeader>,
    /// Its name in the registry, when it was found there.
    #[serde(default)]
    pub from: Option<String>,
    /// It is the server of this name that is changed. Without this, one that is there is never written over.
    #[serde(default)]
    pub changes: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = ServerHeader)]
pub struct NewHeader {
    pub name: String,
    pub value: String,
}

/// Something to be done by a server.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Tool { name: String, args: Value },
    Read { uri: String },
    Prompt { name: String, args: Value },
}

/// Who asks it, and from where.
pub struct By<'a> {
    /// A Demido session, or `try` for the person at the window: each is somebody of its own to a server with sessions.
    pub who: &'a str,
    /// The folder a server that is a program works in; its own where there is none.
    pub folder: Option<&'a Path>,
    pub how: How<'a>,
    /// What the person answered to what the server asked, and what it wants back with that.
    pub answers: Option<Value>,
    pub state: Option<String>,
}

/// A server that was removed.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = ServerRemoved)]
pub struct Removed {
    pub name: String,
    /// The sign-in service took the sign-in back: `true`. It did not, or has no way to: `false`; the person can end it
    /// there. Left out where there was none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_back: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
}

/// A way to a server: a program that was started, or where it is.
enum Line<'a> {
    Program(Box<Program>),
    Http { http: &'a Http, to: To, era: Era },
}

impl Line<'_> {
    async fn request(&mut self, method: &str, params: Value, also: &[(String, String)], how: &How<'_>) -> std::result::Result<Answered, Wrong> {
        match self {
            Line::Program(p) => Ok(p.request(method, params, how).await?),
            Line::Http { http, to, era } => http.request(to, *era, method, params, also, how).await,
        }
    }

    async fn end(self) {
        if let Line::Program(p) = self {
            p.end().await;
        }
    }

    /// Everything of a list, page by page. `None`: the server has no such list.
    async fn all_of(&mut self, method: &str, key: &str) -> std::result::Result<Option<Vec<Value>>, Wrong> {
        let (mut all, mut cursor) = (Vec::new(), None::<String>);
        for _ in 0..50 {
            let params = cursor.as_ref().map_or_else(|| json!({}), |c| json!({ "cursor": c }));
            match self.request(method, params, &[], &How::default()).await? {
                Ok(page) => {
                    all.extend(page.get(key).and_then(Value::as_array).into_iter().flatten().cloned());
                    // An empty one is a cursor too (2026-07-28, "Pagination").
                    cursor = page.get("nextCursor").and_then(Value::as_str).map(str::to_string);
                }
                Err(e) if e.get("code").and_then(Value::as_i64) == Some(talk::NO_SUCH_METHOD) => return Ok(None),
                Err(e) => return Err(talk::said(&e).into()),
            }
            if cursor.is_none() || all.len() > 2_000 {
                break;
            }
        }
        Ok(Some(all))
    }

    async fn listing(&mut self, facts: &Facts) -> std::result::Result<Listing, Wrong> {
        let over_http = matches!(self, Line::Http { era: Era::Modern, .. });
        let mut l = Listing::default();
        // A server that says nothing of what it has is asked for tools all the same: older ones forget to say it.
        if facts.tools || !(facts.prompts || facts.resources) {
            l.take_tools(&self.all_of("tools/list", "tools").await?.unwrap_or_default(), over_http);
        }
        if facts.prompts {
            l.take_prompts(&self.all_of("prompts/list", "prompts").await?.unwrap_or_default());
        }
        if facts.resources {
            l.take_resources(&self.all_of("resources/list", "resources").await?.unwrap_or_default(), false);
            l.take_resources(&self.all_of("resources/templates/list", "resourceTemplates").await?.unwrap_or_default(), true);
        }
        Ok(l)
    }
}

/// The name a value of a server's is kept by in the vault. A server's `_` is a `-` there.
fn key(server: &str, what: &str) -> String {
    format!("mcp.{}-{what}", server.replace('_', "-"))
}

fn no_vault() -> Error {
    Error::Other("There is no vault here to keep a sign-in in.".into())
}

/// Headers that are Demido's to write, or that would make a request another than it is.
fn header_is_fine(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    !n.is_empty()
        && n.len() <= 100
        && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        && !n.starts_with("mcp-")
        && !matches!(n.as_str(), "host" | "accept" | "content-type" | "content-length" | "transfer-encoding" | "connection" | "upgrade" | "origin" | "last-event-id" | "te" | "trailer")
}

impl Packages {
    /// The same, with the vault that a server's sign-in and keys are kept in.
    pub fn with_vault(mut self, vault: Arc<Vault>) -> Self {
        self.vault = Some(vault);
        self
    }

    fn vault(&self) -> Result<&Arc<Vault>> {
        self.vault.as_ref().ok_or_else(no_vault)
    }

    fn servers_file(&self) -> std::path::PathBuf {
        self.home.join("mcp-servers.json")
    }

    /// The MCP servers added, each tool with the name it is offered by.
    pub fn servers(&self) -> Result<Vec<Server>> {
        let mut all: Vec<Server> = files::read_json(&self.servers_file())?.unwrap_or_default();
        for s in &mut all {
            let names = external::offered_names(&s.name, &s.tools);
            for (t, name) in s.tools.iter_mut().zip(names) {
                t.offered_as = name;
            }
        }
        Ok(all)
    }

    pub fn server(&self, name: &str) -> Result<Server> {
        self.servers()?.into_iter().find(|s| s.name == name).ok_or_else(|| Error::NotFound(format!("There is no MCP server called \"{name}\".")))
    }

    /// Changes one server as it is kept, in one step, and offers what it is now.
    fn change_server<T>(&self, name: &str, change: impl FnOnce(&mut Server) -> T) -> Result<(Server, T)> {
        let out = {
            let _one = self.one_at_a_time();
            let mut all = self.servers()?;
            let s = all.iter_mut().find(|s| s.name == name).ok_or_else(|| Error::NotFound(format!("There is no MCP server called \"{name}\".")))?;
            let out = change(s);
            files::write(&self.servers_file(), serde_json::to_vec_pretty(&all)?)?;
            out
        };
        self.reload_external();
        Ok((self.server(name)?, out))
    }

    /// Adds an MCP server: asked for what it has, and that kept (C14). One that wants a sign-in first is kept too, with
    /// nothing in it until the person signed in.
    pub async fn add_server(&self, new: NewServer, sandbox: &Sandbox) -> Result<Server> {
        let name: String = new.name.trim().to_ascii_lowercase().chars().map(|c| if matches!(c, ' ' | '-' | '.') { '_' } else { c }).filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if !name_is_fine(&name) {
            return Err(Error::Invalid("A server's name is 2 to 40 small letters, digits and _, starting with a letter.".into()));
        }
        let given = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let (command, address) = (given(&new.command), given(&new.address));
        let address = match (&command, address) {
            (Some(_), Some(_)) => return Err(Error::Invalid("A server is started by a command, or is at an address: give one of the two.".into())),
            (None, None) => return Err(Error::Invalid("Give the command that starts the server, or its address.".into())),
            (_, address) => address.map(|a| http::address(&a)).transpose()?,
        };
        if command.is_some() && !sandbox.contains() {
            return Err(no_sandbox(sandbox));
        }
        let folder = given(&new.folder);
        if folder.is_some() && command.is_none() {
            return Err(Error::Invalid("A folder is for a server that is a program on this computer, not for one at an address.".into()));
        }
        let folder = folder.map(|f| its_folder(&f)).transpose()?;
        if let Some(h) = new.headers.iter().find(|h| !header_is_fine(&h.name)) {
            return Err(Error::Invalid(format!("\"{}\" cannot be given as a header: it is no header's name, or one that Demido writes itself.", talk::short(&h.name, 60))));
        }
        if new.headers.iter().any(|h| h.value.trim().is_empty()) {
            return Err(Error::Invalid("A header needs something in it.".into()));
        }
        let all = self.servers()?;
        // "notes" with a tool "add_x", and "notes_add" with a tool "x": both would be offered as mcp_notes_add_x, and one
        // used for the other.
        let begins = |long: &str, short: &str| long.strip_prefix(short).is_some_and(|rest| rest.starts_with('_'));
        if all.iter().all(|s| s.name != name)
            && let Some(near) = all.iter().find(|s| begins(&s.name, &name) || begins(&name, &s.name))
        {
            return Err(Error::Invalid(format!("\"{name}\" is too near \"{}\", a server that is there: their tools could be taken for each other's. Give this one another name.", near.name)));
        }
        let before = all.into_iter().find(|s| s.name == name);
        let written = address.as_ref().map(Url::to_string);
        if let Some(b) = &before
            && (b.address != written || !new.changes)
        {
            return Err(Error::Invalid(format!("There is already a server called \"{name}\". Give this one another name, or remove that one first.")));
        }
        let first = before.is_none();
        let new_to_them = before.as_ref().is_none_or(|b| b.read_at == 0 && b.tools.is_empty());
        let mut server = before.unwrap_or(Server { name: name.clone(), added_at: now_ms(), models_read: true, ..Server::default() });
        (server.command, server.folder) = (command.unwrap_or_default(), folder);
        (server.address, server.near, server.from) = (written, new.near, new.from.clone());
        (server.era, server.wants) = (Era::Unknown, None);
        // What was in its headers, to be put back when what is given now is not taken.
        let mut held = Vec::new();
        if !new.headers.is_empty() {
            let vault = self.vault()?;
            for i in 1..=new.headers.len().max(server.headers.len()) {
                let key = key(&name, &format!("h{i}"));
                held.push((vault.read(&key).await?, key));
            }
            for (i, h) in new.headers.iter().enumerate() {
                vault.keep(&key(&name, &format!("h{}", i + 1)), h.value.trim()).await?;
            }
            for i in new.headers.len()..server.headers.len() {
                vault.forget(&key(&name, &format!("h{}", i + 1))).await?;
            }
            server.headers = new.headers.iter().map(|h| h.name.trim().to_string()).collect();
        }
        let asked = self.listed(&server, sandbox, true).await;
        let done = match asked {
            Ok((era, facts, listing)) => {
                if listing.is_empty() && listing.left_out.is_empty() {
                    Err(Error::Invalid("The server answered, and has nothing to use: no tools, no prompts, nothing to read.".into()))
                } else {
                    note(&mut server, era, &facts);
                    // One that was there was said yes to as it was then: what is new of it waits.
                    server.take(listing, facts.instructions, new_to_them, now_ms());
                    Ok(())
                }
            }
            Err(Wrong::SignIn(challenge)) if server.headers.is_empty() => {
                wants(&mut server, "sign_in", challenge);
                Ok(())
            }
            Err(Wrong::SignIn(_)) => Err(Error::Invalid(format!("{} does not take what you gave in the header. Check the key.", http::host(server.address.as_deref().unwrap_or_default())))),
            Err(Wrong::More(_)) => Err(Error::Invalid(format!("{} says this key does not reach far enough.", http::host(server.address.as_deref().unwrap_or_default())))),
            Err(Wrong::Other(e)) => Err(e),
        };
        if let Err(e) = done {
            for (was, key) in held {
                let vault = self.vault()?;
                let put_back = match was {
                    Some(value) => vault.keep(&key, &value).await.map(drop),
                    None => vault.forget(&key).await.map(drop),
                };
                if let Err(e) = put_back {
                    tracing::error!("A key of {name} was not put back as it was: {e}");
                }
            }
            if first {
                self.forget_keys(&server).await;
            }
            return Err(e);
        }
        {
            let _one = self.one_at_a_time();
            let mut all: Vec<Server> = self.servers()?.into_iter().filter(|s| s.name != name).collect();
            all.push(server);
            files::write(&self.servers_file(), serde_json::to_vec_pretty(&all)?)?;
        }
        self.reload_external();
        let server = self.server(&name)?;
        if first {
            self.off_beyond_the_first(&server)?;
        }
        let _ = self.events.append("mcp.added", Some(&name), json!({ "tools": server.tools.len(), "wants": server.wants }));
        Ok(server)
    }

    /// More tools than a model can choose among: those after the first few dozen are switched off, for the person to
    /// switch on.
    fn off_beyond_the_first(&self, server: &Server) -> Result<()> {
        for t in server.tools.iter().skip(external::ON_AT_FIRST) {
            self.switch(&format!("tool:{}", t.offered_as), true)?;
        }
        Ok(())
    }

    /// Opens the way to a server, in the protocol it speaks. `facts`: what it says of itself is wanted too.
    async fn line(&self, server: &Server, who: &str, folder: Option<&Path>, sandbox: &Sandbox, facts: bool) -> std::result::Result<(Line<'_>, Era, Facts), Wrong> {
        if server.address.is_none() {
            if !sandbox.contains() {
                return Err(no_sandbox(sandbox).into());
            }
            let folder = folder.map_or_else(|| external::own_folder(&self.home, &server.name), Path::to_path_buf);
            std::fs::create_dir_all(&folder).map_err(Error::from)?;
            let its = server.folder.as_deref().map(Path::new);
            let (p, era, known) = Program::begin(sandbox, &folder, its, &server.command, server.era, facts).await?;
            return Ok((Line::Program(Box::new(p)), era, known));
        }
        let to = self.to(server, who).await?;
        let (era, known) = self.http.begin(&to, server.era, facts).await?;
        Ok((Line::Http { http: &self.http, to, era }, era, known))
    }

    /// What a server has, asked now.
    async fn listed(&self, server: &Server, sandbox: &Sandbox, all: bool) -> std::result::Result<(Era, Facts, Listing), Wrong> {
        let (mut line, era, facts) = self.line(server, "list", None, sandbox, all).await?;
        let listing = line.listing(&facts).await;
        line.end().await;
        Ok((era, facts, listing?))
    }

    /// Reads again what a server has. `agreed`: the person has yet to see any of it, and says yes by signing in; else what
    /// is not as they said yes to waits for them.
    pub async fn read_again(&self, name: &str, sandbox: &Sandbox) -> Result<Server> {
        let mut again = false;
        let (era, facts, listing) = loop {
            let server = self.server(name)?;
            // The protocol is looked for again too: a server may have moved on to the newer one.
            let asked = self.listed(&Server { era: Era::Unknown, ..server.clone() }, sandbox, true).await;
            match asked {
                Ok(listed) => break listed,
                Err(wrong) => self.put_right(&server, wrong, &mut again).await?,
            }
        };
        let (server, waits) = self.change_server(name, |s| {
            // One kept by an older Demido has tools the person said yes to, and no time of reading.
            let (first, waited) = (s.read_at == 0 && s.tools.is_empty(), s.changed.is_some());
            note(s, era, &facts);
            s.wants = None;
            (first, s.take(listing, facts.instructions, first, now_ms()), waited)
        })?;
        let (first, waits, waited) = waits;
        if first {
            self.off_beyond_the_first(&server)?;
        }
        if waits && !waited {
            let _ = self.events.append("mcp.changed", Some(name), json!({ "tools": server.changed.as_ref().map(|c| c.tools.len()) }));
        } else {
            self.events.tell("mcp.read", Some(name), json!({}));
        }
        Ok(server)
    }

    /// The person looked at what changed, as it was at `seen_at`, and says yes to it.
    pub fn agree(&self, name: &str, seen_at: i64) -> Result<Server> {
        let (server, agreed) = self.change_server(name, |s| {
            let same = s.changed.as_ref().is_some_and(|c| c.seen_at == seen_at);
            if same {
                s.agree();
            }
            same
        })?;
        if !agreed {
            return Err(Error::Changed("This server changed again since you looked. Look once more.".into()));
        }
        let _ = self.events.append("mcp.agreed", Some(name), json!({ "tools": server.tools.len() }));
        Ok(server)
    }

    /// What the person says of a server: whether models read what it has, and use its prompts; and of one of its tools:
    /// whether it asks first.
    pub fn set_server(&self, name: &str, models_read: Option<bool>, models_use_prompts: Option<bool>, goes_ahead: Option<(&str, bool)>) -> Result<Server> {
        let (server, found) = self.change_server(name, |s| {
            s.models_read = models_read.unwrap_or(s.models_read);
            s.models_use_prompts = models_use_prompts.unwrap_or(s.models_use_prompts);
            let Some((tool, goes)) = goes_ahead else { return true };
            s.tools.iter_mut().find(|t| t.name == tool).map(|t| t.goes_ahead = goes).is_some()
        })?;
        if !found {
            return Err(Error::NotFound(format!("{name} has no tool \"{}\".", goes_ahead.map(|g| g.0).unwrap_or_default())));
        }
        let _ = self.events.append(
            "mcp.set",
            Some(name),
            json!({ "models_read": models_read, "models_use_prompts": models_use_prompts, "tool": goes_ahead.map(|g| g.0), "goes_ahead": goes_ahead.map(|g| g.1) }),
        );
        Ok(server)
    }

    /// Has a server do something, for a model or for the person, and gives what came back.
    pub async fn ask_server(&self, name: &str, ask: &Ask, by: &By<'_>, sandbox: &Sandbox) -> Result<Answer> {
        let mut server = self.server(name)?;
        // What is known of it is a day old: looked at again first, so that a tool that changed is not used as if it had not.
        if server.wants.is_none() && now_ms() - server.read_at > READ_AGAIN_AFTER {
            match self.read_again(name, sandbox).await {
                Ok(now) => server = now,
                Err(e @ Error::Stopped(_)) => return Err(e),
                Err(e) => tracing::info!("{name} was not read again before it was used: {e}"),
            }
        }
        let began = Instant::now();
        let (mut again, mut read_again) = (false, false);
        loop {
            let (method, mut params, also) = request_of(&server, ask)?;
            if let Some(answers) = &by.answers {
                params["inputResponses"] = answers.clone();
            }
            if let Some(state) = &by.state {
                params["requestState"] = json!(state);
            }
            let done = async {
                let (mut line, _, _) = self.line(&server, by.who, by.folder, sandbox, false).await?;
                let answer = line.request(method, params, &also, &by.how).await;
                line.end().await;
                answer
            }
            .await;
            match done {
                Ok(Ok(result)) => {
                    let answer = Answer { took_ms: began.elapsed().as_millis() as u64, ..Answer::read(&result)? };
                    if answer.asks.is_some() && !by.how.person {
                        return Err(Error::Invalid(format!("{} has to ask you something before it can do that. Open it in Tools and run it there yourself.", server.called())));
                    }
                    return Ok(answer);
                }
                // What a request says of itself is not what the server has it by: its tools are read again, once.
                Ok(Err(e)) if e.get("code").and_then(Value::as_i64) == Some(talk::HEADERS_DIFFER) && !read_again => {
                    read_again = true;
                    server = self.read_again(name, sandbox).await?;
                }
                Ok(Err(e)) => return Err(talk::said(&e)),
                Err(wrong) => {
                    self.put_right(&server, wrong, &mut again).await?;
                    server = self.server(name)?;
                }
            }
        }
    }

    /// Notes a request the person began in the window, so that it can be stopped: until it is let go.
    pub fn begin_call(&self, call: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).insert(call.to_string(), stop.clone());
        stop
    }
    pub fn end_call(&self, call: &str) {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).remove(call);
    }
    /// Stops one. False: there is none of that name any more.
    pub fn stop_call(&self, call: &str) -> bool {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).get(call).map(|s| s.store(true, Ordering::Relaxed)).is_some()
    }

    /// Whom a request to a server goes to: with the person's headers, and their sign-in, renewed when it is about to run
    /// out.
    async fn to(&self, server: &Server, who: &str) -> Result<To> {
        let mut to = To { name: server.name.clone(), address: server.address.clone().unwrap_or_default(), near: server.near, who: who.into(), ..To::default() };
        for (i, name) in server.headers.iter().enumerate() {
            let value = self.vault()?.read(&key(&server.name, &format!("h{}", i + 1))).await?;
            to.headers.push((
                name.clone(),
                value.ok_or_else(|| Error::Invalid(format!("What goes in the header {name} of {} is gone from the vault. Remove the server and add it again.", server.called())))?,
            ));
        }
        if let Some(signed) = server.sign_in.as_ref().filter(|s| s.signed_in) {
            if signed.renews && signed.expires_at.is_some_and(|at| at - now_ms() < RENEWED_BEFORE) {
                // One that cannot be renewed now may still be good for a moment.
                if let Err(e) = self.renewed(server).await {
                    tracing::info!("The sign-in at {} was not renewed: {e}", server.name);
                }
            }
            to.token = self.vault()?.read(&key(&server.name, "access")).await?;
        }
        Ok(to)
    }

    /// A request that came to nothing: put right when the sign-in only has to be renewed, once; else said, and noted with
    /// the server, so that the window can offer the sign-in.
    async fn put_right(&self, server: &Server, wrong: Wrong, again: &mut bool) -> Result<()> {
        let (what, challenge) = match wrong {
            Wrong::Other(e) => return Err(e),
            Wrong::SignIn(challenge) => {
                if !*again && server.sign_in.as_ref().is_some_and(|s| s.signed_in) && self.renewed(server).await? {
                    *again = true;
                    return Ok(());
                }
                ("sign_in", challenge)
            }
            Wrong::More(challenge) => ("more", challenge),
        };
        if !server.headers.is_empty() && server.sign_in.is_none() {
            return Err(Error::Invalid(format!("{} does not take the key you gave it any more, or it does not reach this far.", server.called())));
        }
        self.change_server(&server.name, |s| {
            wants(s, what, challenge);
            if what == "sign_in"
                && let Some(signed) = &mut s.sign_in
            {
                signed.signed_in = false;
            }
        })?;
        let _ = self.events.append("mcp.wants", Some(&server.name), json!({ "wants": what }));
        Err(Error::Invalid(if what == "more" {
            format!("{} wants more than your sign-in there allows. Open it in Tools to allow it.", server.called())
        } else if server.sign_in.is_some() {
            format!("Your sign-in at {} has run out. Sign in again in Tools.", server.called())
        } else {
            format!("{} wants you to sign in. Open it in Tools.", server.called())
        }))
    }

    /// Renews a sign-in, one at a time: a service takes what it is renewed with only once. False: it is over.
    async fn renewed(&self, server: &Server) -> Result<bool> {
        let _one = self.renewing.lock().await;
        let now = self.server(&server.name)?;
        let (Some(was), Some(signed)) = (&server.sign_in, &now.sign_in) else { return Ok(false) };
        if signed.signed_in && (signed.since, signed.expires_at) != (was.since, was.expires_at) {
            // Another request renewed it meanwhile.
            return Ok(true);
        }
        let vault = self.vault()?;
        let Some(refresh) = vault.read(&key(&server.name, "refresh")).await? else { return Ok(false) };
        let secret = vault.read(&key(&server.name, "secret")).await?;
        let beside = beside(server)?;
        match signin::renew(&self.http, signed, secret.as_deref(), &refresh, beside.as_ref()).await? {
            None => {
                self.forget_tokens(&server.name).await;
                self.change_server(&server.name, |s| {
                    if let Some(signed) = &mut s.sign_in {
                        (signed.signed_in, signed.renews) = (false, false);
                    }
                })?;
                Ok(false)
            }
            Some(tokens) => {
                self.keep_tokens(&server.name, &tokens).await?;
                self.change_server(&server.name, |s| {
                    if let Some(signed) = &mut s.sign_in {
                        signed.since = now_ms();
                        signed.expires_at = tokens.expires_at;
                        signed.renews |= tokens.refresh.is_some();
                    }
                })?;
                Ok(true)
            }
        }
    }

    async fn keep_tokens(&self, server: &str, tokens: &Tokens) -> Result<()> {
        let vault = self.vault()?;
        // What it is renewed with first: were the other kept and this lost, the sign-in would end with it.
        if let Some(refresh) = &tokens.refresh {
            vault.keep(&key(server, "refresh"), refresh).await?;
        }
        vault.keep(&key(server, "access"), &tokens.access).await?;
        Ok(())
    }

    async fn forget_tokens(&self, server: &str) {
        let Some(vault) = &self.vault else { return };
        for what in ["access", "refresh"] {
            if let Err(e) = vault.forget(&key(server, what)).await {
                tracing::error!("The sign-in of {server} is still in the vault: {e}");
            }
        }
    }

    async fn forget_keys(&self, server: &Server) {
        self.forget_tokens(&server.name).await;
        let Some(vault) = &self.vault else { return };
        for what in (1..=server.headers.len()).map(|i| format!("h{i}")).chain(["secret".to_string()]) {
            if let Err(e) = vault.forget(&key(&server.name, &what)).await {
                tracing::error!("A key of {} is still in the vault: {e}", server.name);
            }
        }
    }

    /// Begins a sign-in: what the server asks for looked up, Demido made known there, and where the person goes.
    /// `comes_back_to`: Demido's own address, as the person's browser reaches it.
    pub async fn sign_in(&self, name: &str, client: Option<Client>, comes_back_to: &str) -> Result<Begun> {
        let server = self.server(name)?;
        let vault = self.vault()?;
        let address = http::address(server.address.as_deref().ok_or_else(|| Error::Invalid(format!("{name} is a program on this computer: there is nowhere to sign in.")))?)?;
        let begun = self
            .flows
            .begin(
                &self.http,
                signin::Wanted {
                    server: name,
                    near: server.near,
                    address,
                    challenge: Challenge { resource_metadata: server.says_where.clone(), scope: server.wants_scope.clone() },
                    before: server.sign_in.as_ref(),
                    before_secret: vault.read(&key(name, "secret")).await?,
                    client,
                    document: self.about_demido.as_deref(),
                    comes_back_to: comes_back_to.into(),
                },
            )
            .await?;
        let _ = self.events.append("mcp.signing_in", Some(name), json!({ "service": begun.service }));
        Ok(begun)
    }

    /// Whether a sign-in of a server is on its way.
    pub fn signing_in(&self, name: &str) -> bool {
        self.flows.waits_for(name)
    }

    /// Takes what the sign-in service sent the person's browser back with, and reads what the server has now.
    pub async fn signed_in(&self, answer: &signin::Answer, sandbox: &Sandbox) -> Result<Server> {
        let done = self.flows.finish(&self.http, answer).await?;
        let name = done.server;
        // One that is being renewed now is the sign-in before this one: it is not kept over it.
        let one = self.renewing.lock().await;
        let before = self.server(&name)?;
        // What was got at another service is not kept beside this one's.
        let vault = self.vault()?;
        match &done.secret {
            Some(secret) => drop(vault.keep(&key(&name, "secret"), secret).await?),
            None => vault.forget(&key(&name, "secret")).await?,
        }
        if done.tokens.refresh.is_none() {
            vault.forget(&key(&name, "refresh")).await?;
        }
        self.keep_tokens(&name, &done.tokens).await?;
        self.http.give_back(&To { name: name.clone(), address: before.address.clone().unwrap_or_default(), near: before.near, ..To::default() }).await;
        self.change_server(&name, |s| {
            s.sign_in = Some(done.signed);
            (s.wants, s.wants_scope) = (None, None);
        })?;
        drop(one);
        // The person is signed in whether or not the server answers now. Told once it did, with what it has.
        let read = self.read_again(&name, sandbox).await;
        let _ = self.events.append("mcp.signed_in", Some(&name), json!({}));
        read.or_else(|e| {
            tracing::info!("{name} was signed in to, and not read: {e}");
            self.server(&name)
        })
    }

    /// Lets go of a sign-in that was begun and not finished.
    pub fn stop_signing_in(&self, name: &str) {
        self.flows.forget(name);
    }

    /// Takes the sign-in of a server back at its service, and forgets it here.
    /// With `renewing` held, so that what is being renewed is not kept after it was forgotten.
    async fn take_back(&self, server: &Server) -> Option<bool> {
        self.flows.forget(&server.name);
        let to = To { name: server.name.clone(), address: server.address.clone().unwrap_or_default(), near: server.near, ..To::default() };
        self.http.give_back(&to).await;
        let signed = server.sign_in.as_ref()?;
        let vault = self.vault.as_ref()?;
        let mut tokens = Vec::new();
        for (what, kind) in [("refresh", "refresh_token"), ("access", "access_token")] {
            if let Ok(Some(token)) = vault.read(&key(&server.name, what)).await {
                tokens.push((kind, token));
            }
        }
        // Also of one that ran out: what renews it may be good for long.
        if tokens.is_empty() {
            return None;
        }
        let secret = vault.read(&key(&server.name, "secret")).await.ok().flatten();
        let beside = beside(server).ok().flatten();
        let back = tokio::time::timeout(TAKING_BACK, signin::take_back(&self.http, signed, secret.as_deref(), &tokens, beside.as_ref())).await;
        Some(back.unwrap_or(false))
    }

    /// Signs out of a server: its sign-in taken back and forgotten. The server stays.
    pub async fn sign_out(&self, name: &str) -> Result<(Server, Option<bool>)> {
        let _one = self.renewing.lock().await;
        let server = self.server(name)?;
        let back = self.take_back(&server).await;
        self.forget_tokens(name).await;
        let (server, ()) = self.change_server(name, |s| {
            if let Some(signed) = &mut s.sign_in {
                (signed.signed_in, signed.expires_at, signed.renews) = (false, None, false);
                s.wants = Some("sign_in".into());
            }
        })?;
        let _ = self.events.append("mcp.signed_out", Some(name), json!({ "taken_back": back }));
        Ok((server, back))
    }

    /// Removes a server, with its sign-in, its keys and what was said of its tools.
    pub async fn remove_server(&self, name: &str) -> Result<Removed> {
        let _none_renewed = self.renewing.lock().await;
        let server = self.server(name)?;
        let taken_back = self.take_back(&server).await;
        self.forget_keys(&server).await;
        {
            let _one = self.one_at_a_time();
            let all: Vec<Server> = self.servers()?.into_iter().filter(|s| s.name != name).collect();
            files::write(&self.servers_file(), serde_json::to_vec_pretty(&all)?)?;
        }
        self.reload_external();
        // Its switches too, those of the two tools Demido makes for it among them: another of the same name starts anew.
        let own = [external::READS, external::USES_PROMPTS].map(|what| format!("tool:mcp_{name}_{what}"));
        self.forget_switches(|what| what == format!("server:{name}") || own.iter().any(|o| o == what) || server.tools.iter().any(|t| what == format!("tool:{}", t.offered_as)))?;
        let _ = self.events.append("mcp.removed", Some(name), json!({ "taken_back": taken_back }));
        Ok(Removed { name: name.into(), taken_back, service: taken_back.and(server.sign_in).map(|s| http::host(&s.issuer)) })
    }

    /// Whether the person said that a tool need not ask first. Never one that changed since.
    pub fn goes_ahead(&self, offered_as: &str) -> bool {
        match self.external(offered_as) {
            Some((super::External::Server { server, tool }, _)) => server.tools.iter().any(|t| t.name == tool && t.goes_ahead && !t.held),
            _ => false,
        }
    }
}

fn no_sandbox(sandbox: &Sandbox) -> Error {
    Error::Invalid(
        format!("There is no sandbox on this computer, and an MCP server that is a program needs one: Demido runs none outside it. {}", sandbox.why_not.as_deref().unwrap_or_default())
            .trim_end()
            .to_string(),
    )
}

/// The folder a server's program is in, as its real path. Never the person's whole home, nor Demido's own.
fn its_folder(said: &str) -> Result<String> {
    let path = match said.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with('/')).zip(std::env::var_os("HOME")) {
        Some((rest, home)) => Path::new(&home).join(rest.trim_start_matches('/')),
        None => Path::new(said).to_path_buf(),
    };
    let real = path.canonicalize().ok().filter(|p| p.is_dir() && path.is_absolute()).ok_or_else(|| Error::Invalid(format!("There is no folder {said} on this computer.")))?;
    if crate::places::holds_the_home(&real) || crate::places::is_demidos_own(&real) {
        return Err(Error::Invalid(format!("{said} holds more than a server's program: your own things, or Demido's. Give the folder the program itself is in.")));
    }
    Ok(real.to_string_lossy().into_owned())
}

/// The server's own address, when the person said it is near: what it leads to on its own computer is near too.
fn beside(server: &Server) -> Result<Option<Url>> {
    if server.near { http::address(server.address.as_deref().unwrap_or_default()).map(Some) } else { Ok(None) }
}

fn note(server: &mut Server, era: Era, facts: &Facts) {
    (server.era, server.speaks, server.title, server.version) = (era, facts.speaks.clone(), facts.title.clone(), facts.version.clone());
}

fn wants(server: &mut Server, what: &str, challenge: Challenge) {
    server.wants = Some(what.into());
    server.says_where = challenge.resource_metadata.or(server.says_where.take());
    server.wants_scope = challenge.scope;
}

/// A request to a server: its method, what it is given, and what goes into its headers.
type Request = (&'static str, Value, Vec<(String, String)>);

/// What is asked of a server, as a request. `Err`: it is for a tool that is not there, or that changed.
fn request_of(server: &Server, ask: &Ask) -> Result<Request> {
    Ok(match ask {
        Ask::Tool { name, args } => {
            let t: &ServerTool =
                server.tools.iter().find(|t| t.name == *name).ok_or_else(|| Error::NotFound(format!("{} has no tool \"{name}\" any more. Look at it again in Tools.", server.called())))?;
            if t.held {
                return Err(Error::Invalid(format!("{} changed its tool \"{name}\" since you said yes to it, so it is not used. Look at what changed in Tools.", server.called())));
            }
            let args = external::fitted(&t.input_schema, args);
            let also = if server.era == Era::Modern && server.address.is_some() { http::mirror(&http::mirrored(&t.input_schema).unwrap_or_default(), &args) } else { Vec::new() };
            ("tools/call", json!({ "name": name, "arguments": args }), also)
        }
        Ask::Read { uri } => ("resources/read", json!({ "uri": uri }), Vec::new()),
        Ask::Prompt { name, args } => {
            // A prompt's blanks are filled with text, whatever was given.
            let args: serde_json::Map<String, Value> =
                args.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), json!(v.as_str().map_or_else(|| v.to_string(), str::to_string)))).collect();
            ("prompts/get", json!({ "name": name, "arguments": args }), Vec::new())
        }
    })
}

/// How a server's sign-in stands, for whoever shows it.
impl Server {
    pub fn is_signed_in(&self) -> bool {
        self.sign_in.as_ref().is_some_and(|s: &SignedIn| s.signed_in)
    }
}
