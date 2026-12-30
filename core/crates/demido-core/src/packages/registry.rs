//! Finding MCP servers (DECISIONS C29): the protocol's own registry, `registry.modelcontextprotocol.io`. It is public and
//! wants no account. It says who may use a name, and nothing of whether a server is good: what is in it was written by
//! those who put it there, and is shown as theirs.
//!
//! It is asked when the person searches, one short answer a search, and what it said is kept for a day (P).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use super::talk::short;
use crate::{Error, Result, files, now_ms};

const AT: &str = "https://registry.modelcontextprotocol.io";
const FRESH_MS: i64 = 24 * 60 * 60 * 1000;
/// How many searches are kept.
const KEPT: usize = 60;
const A_PAGE: usize = 30;

/// Something to fill in before a server can be used: a part of its address, or a header.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = FoundBlank)]
pub struct Blank {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub secret: bool,
    /// What is there when nothing is said, and what there is to choose from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// An address a server is reached at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = FoundAddress)]
pub struct Address {
    /// With `{blanks}` in it, where it has any.
    pub url: String,
    pub blanks: Vec<Blank>,
    pub headers: Vec<Blank>,
}

/// A server as the registry has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = FoundServer)]
pub struct Entry {
    /// Its name there: `com.example/server`.
    pub name: String,
    pub title: String,
    pub description: String,
    pub version: String,
    pub website: Option<String>,
    pub source: Option<String>,
    pub addresses: Vec<Address>,
    /// Programs it is given out as: "npm: @example/server".
    pub programs: Vec<String>,
    /// It is reached only in the way of 2024, which Demido does not speak.
    pub only_the_old_way: bool,
    pub updated_at: Option<String>,
}

/// What a search found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = FoundServers)]
pub struct Page {
    pub servers: Vec<Entry>,
    /// To ask for more.
    pub next: Option<String>,
    /// When the registry said this.
    pub read_at: i64,
    /// Why it could not be asked now, when what is shown is older.
    #[serde(default)]
    pub problem: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    asked: String,
    page: Page,
}

pub struct Registry {
    file: PathBuf,
    kept: Mutex<Option<Vec<Kept>>>,
}

fn text(v: &Value, key: &str, most: usize) -> String {
    v.get(key).and_then(Value::as_str).map(|s| short(s, most)).unwrap_or_default()
}

/// A page of the web, or nothing: an address of another kind is not one to press on.
fn page(v: Option<&Value>) -> Option<String> {
    let said = v?.as_str()?;
    url::Url::parse(said).ok().filter(|u| u.scheme() == "https").map(|u| u.to_string())
}

fn blank(name: String, v: &Value) -> Blank {
    let yes = |k: &str| v.get(k) == Some(&Value::Bool(true));
    let said = |k: &str| v.get(k).and_then(Value::as_str).map(|s| short(s, 300)).filter(|s| !s.is_empty());
    Blank {
        name,
        description: text(v, "description", 300),
        required: yes("isRequired"),
        secret: yes("isSecret"),
        value: said("value").or_else(|| said("default")),
        choices: v.get("choices").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|s| short(s, 100)).take(50).collect(),
    }
}

/// One entry, or nothing where it is none to show.
fn entry(v: &Value) -> Option<Entry> {
    let s = v.get("server").unwrap_or(v);
    let about = v.get("_meta").and_then(|m| m.get("io.modelcontextprotocol.registry/official"));
    // Taken out by its owner, or by those who keep the registry: they ask that it is shown no more.
    if about.and_then(|a| a.get("status")).and_then(Value::as_str) == Some("deleted") {
        return None;
    }
    let name = text(s, "name", 200);
    if name.is_empty() {
        return None;
    }
    let remotes: Vec<&Value> = s.get("remotes").and_then(Value::as_array).into_iter().flatten().collect();
    let addresses: Vec<Address> = remotes
        .iter()
        .filter(|r| r.get("type").and_then(Value::as_str) == Some("streamable-http"))
        .filter_map(|r| {
            let url = r.get("url").and_then(Value::as_str).filter(|u| u.len() <= 1_000 && (u.starts_with("https://") || u.starts_with("{") || u.starts_with("http://")))?;
            Some(Address {
                url: url.to_string(),
                blanks: r.get("variables").and_then(Value::as_object).into_iter().flatten().take(20).map(|(k, v)| blank(k.clone(), v)).collect(),
                headers: r.get("headers").and_then(Value::as_array).into_iter().flatten().take(20).map(|h| blank(text(h, "name", 100), h)).filter(|h| !h.name.is_empty()).collect(),
            })
        })
        .take(5)
        .collect();
    let programs: Vec<String> =
        s.get("packages").and_then(Value::as_array).into_iter().flatten().take(6).map(|p| format!("{}: {}", text(p, "registryType", 20), text(p, "identifier", 200))).filter(|p| p.len() > 3).collect();
    Some(Entry {
        title: Some(text(s, "title", 100)).filter(|t| !t.is_empty()).unwrap_or_else(|| name.rsplit('/').next().unwrap_or(&name).to_string()),
        description: text(s, "description", 400),
        version: text(s, "version", 40),
        website: page(s.get("websiteUrl")),
        source: page(s.get("repository").and_then(|r| r.get("url"))),
        only_the_old_way: addresses.is_empty() && programs.is_empty() && !remotes.is_empty(),
        addresses,
        programs,
        updated_at: about.and_then(|a| a.get("updatedAt").or_else(|| a.get("publishedAt"))).and_then(Value::as_str).map(|s| short(s, 40)),
        name,
    })
}

pub(super) fn read(answer: &Value) -> Page {
    let mut servers: Vec<Entry> = Vec::new();
    for e in answer.get("servers").and_then(Value::as_array).into_iter().flatten().filter_map(entry) {
        // One of each name, the first said: a registry may give every version there was.
        if !servers.iter().any(|s| s.name == e.name) {
            servers.push(e);
        }
    }
    let next = answer.get("metadata").and_then(|m| m.get("nextCursor")).and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string);
    Page { servers, next, read_at: now_ms(), problem: None }
}

impl Registry {
    pub fn new(home: &Path) -> Self {
        Self { file: home.join("cache").join("mcp-registry.json"), kept: Mutex::default() }
    }

    fn kept(&self) -> Vec<Kept> {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        // Only what can be asked for again: one that cannot be read is begun anew.
        kept.get_or_insert_with(|| files::read_json(&self.file).ok().flatten().unwrap_or_default()).clone()
    }

    /// The servers whose name holds these words, from what is kept or from the registry.
    pub async fn search(&self, words: &str, cursor: Option<&str>, web: &crate::web::Web) -> Result<Page> {
        let words: String = words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().chars().take(100).collect();
        let asked = format!("{words}\n{}", cursor.unwrap_or_default());
        let before = self.kept().into_iter().find(|k| k.asked == asked).map(|k| k.page);
        if let Some(page) = before.as_ref().filter(|p| now_ms() - p.read_at < FRESH_MS) {
            return Ok(page.clone());
        }
        let mut at = url::Url::parse(&format!("{AT}/v0.1/servers")).map_err(|_| Error::Other("Where the registry is cannot be read.".into()))?;
        {
            let mut q = at.query_pairs_mut();
            q.append_pair("version", "latest").append_pair("limit", &A_PAGE.to_string());
            if !words.is_empty() {
                q.append_pair("search", &words);
            }
            if let Some(cursor) = cursor {
                q.append_pair("cursor", cursor);
            }
        }
        let got = web.fetch_bytes(at.as_str(), 4_000_000).await.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).map_err(|_| "it did not answer as a registry does".to_string()));
        let answer = match got {
            Ok(answer) => answer,
            Err(why) => {
                let said = crate::refused::logged("The registry of MCP servers did not answer.", &why);
                return match before {
                    Some(page) => Ok(Page { problem: Some(format!("{said} This is what it said before.")), ..page }),
                    None => Err(Error::Net(format!("{said} Try again later, or add a server by its address."))),
                };
            }
        };
        let page = read(&answer);
        let mut kept = self.kept();
        kept.retain(|k| k.asked != asked);
        kept.push(Kept { asked, page: page.clone() });
        let over = kept.len().saturating_sub(KEPT);
        kept.drain(..over);
        if let Some(above) = self.file.parent() {
            std::fs::create_dir_all(above)?;
        }
        files::write(&self.file, serde_json::to_vec(&kept)?)?;
        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = Some(kept);
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_the_registry_says_is_read_and_what_was_taken_out_is_not_shown() {
        let official = |status: &str| json!({ "io.modelcontextprotocol.registry/official": { "status": status, "updatedAt": "2026-10-01T00:00:00Z" } });
        let p = read(&json!({
            "servers": [
                { "server": { "name": "com.example/weather", "description": "Weather\n for a place", "version": "1.2.0", "websiteUrl": "javascript:alert(1)", "repository": { "url": "https://github.com/example/weather" },
                    "remotes": [
                        { "type": "sse", "url": "https://old.example.com/sse" },
                        { "type": "streamable-http", "url": "https://{region}.example.com/mcp", "variables": { "region": { "description": "Where", "isRequired": true, "choices": ["eu", "us"], "default": "eu" } }, "headers": [{ "name": "X-Key", "isSecret": true, "isRequired": true }] } ] }, "_meta": official("active") },
                { "server": { "name": "com.example/weather", "version": "1.1.0" }, "_meta": official("active") },
                { "server": { "name": "com.example/gone" }, "_meta": official("deleted") },
                { "server": { "name": "com.example/old", "remotes": [{ "type": "sse", "url": "https://old.example.com/sse" }] } },
                { "server": { "name": "io.github.x/prog", "title": "Prog", "packages": [{ "registryType": "npm", "identifier": "@x/prog" }] } },
                { "nothing": 1 } ],
            "metadata": { "nextCursor": "abc" } }));
        assert_eq!(p.servers.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["weather", "old", "Prog"]);
        let w = &p.servers[0];
        assert_eq!((w.website.as_deref(), w.source.as_deref(), w.description.as_str()), (None, Some("https://github.com/example/weather"), "Weather for a place"));
        assert_eq!(w.addresses.len(), 1);
        assert_eq!((w.addresses[0].blanks[0].value.as_deref(), w.addresses[0].headers[0].secret), (Some("eu"), true));
        assert!(p.servers[1].only_the_old_way && !w.only_the_old_way);
        assert_eq!(p.servers[2].programs, ["npm: @x/prog"]);
        assert_eq!(p.next.as_deref(), Some("abc"));
    }
}
