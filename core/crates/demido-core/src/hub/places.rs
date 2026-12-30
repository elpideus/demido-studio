//! Where a model can be taken from: Hugging Face, ModelScope, and any address of a GGUF file (DECISIONS H12, H13).
//!
//! **An address is the person's.** They paste or type it; none that a model or a page gave is looked at by itself. It is
//! looked at before anything is taken: what the file is (its first bytes say, a megabyte at most), how large, who gives
//! it, whether a download that broke off can go on, and whether there is a checksum to compare it with. A page of
//! Hugging Face or ModelScope is read as the model it is of, and goes the way every model of theirs goes.
//!
//! **This computer and its own network** are not looked at until the person says yes to just that (`own_network`): an
//! address can be pointed at a router's page as easily as at a file. It is checked as written, again when its name is
//! looked up, and again at every redirect (`web::guard`).
//!
//! **Checksums.** Hugging Face and ModelScope list each file's SHA-256. Another place may say one in its answer
//! (`Repr-Digest`, RFC 9530, or what the hubs' own servers send); where it does not, that is said, before and after: then
//! only the size is compared, and Demido keeps the SHA-256 of what came, to know the file again.
//!
//! ModelScope is asked through its open interface for searches and its public one for a model's files, without an
//! account. What it answers is put into the form Hugging Face's answers have, so that one page shows both.

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;
use utoipa::ToSchema;

use super::{A_PAGE, Hub, HubFile, HubPage, Machine, PAGE_IS_FRESH, SEARCH_IS_FRESH, base_name, fits, is_repo, model_from, needs_mb, quant_of, without_shard};
use crate::engine::gguf;
use crate::web::guard;
use crate::{Error, Result, files, refused};

/// A place models are taken from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = HubPlace)]
pub enum Place {
    #[default]
    HuggingFace,
    ModelScope,
    /// An address of the person's.
    Link,
}

impl Place {
    /// As a person is told it. An address is named by its own host instead.
    pub fn name(self) -> &'static str {
        match self {
            Place::HuggingFace => "Hugging Face",
            Place::ModelScope => "ModelScope",
            Place::Link => "that address",
        }
    }

    pub fn is_hugging_face(&self) -> bool {
        *self == Place::HuggingFace
    }
}

/// How much of a file is read to say what it is: its names stand at its start.
const START: usize = 1024 * 1024;
/// How long a look at an address may take.
const LOOK_AT_MOST: Duration = Duration::from_secs(30);
/// What was seen at an address is used this long.
const LOOK_IS_FRESH: Duration = Duration::from_secs(10 * 60);
const MOST_REDIRECTS: usize = 10;
/// A model in more parts than this is no model.
const MOST_PARTS: u32 = 200;

/// What the person wrote, read.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Named {
    /// A model of a hub, the size they named, and the file they pointed at.
    Repo {
        place: Place,
        repo: String,
        quant: Option<String>,
        file: Option<String>,
    },
    Link(Url),
}

/// What is at an address the person gave (`Hub::look`).
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = HubLooked)]
pub struct Looked {
    /// `model` (a model's page on Hugging Face or ModelScope: `repo`), `file` (a GGUF file: `file`), or `own_network` (it
    /// is on this computer or its own network: nothing was asked there, and it waits for the person's yes).
    pub what: String,
    pub place: Place,
    /// Of `own_network`: what is asked of the person, in words.
    pub says: Option<String>,
    pub repo: Option<String>,
    /// The size they pointed at, by its file or its name (`Q4_K_M`).
    pub quant: Option<String>,
    pub file: Option<LinkFile>,
}

/// A GGUF file at an address, as its first bytes and its server say (DECISIONS H13).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct LinkFile {
    /// The address, without what follows its `?`: that may be a key.
    pub address: String,
    /// Who gives the file: where the address led in the end.
    pub host: String,
    pub name: String,
    /// All its parts together, in bytes.
    pub size: u64,
    /// How many files it is in.
    pub parts: u32,
    /// The server gives a SHA-256 for every part: the download is compared with it.
    pub checksum: bool,
    /// A download that broke off can go on from there. Else it begins again.
    pub resumes: bool,
    /// Nobody on the way can read or change it (`https`).
    pub encrypted: bool,
    /// It is on this computer or its own network.
    pub own_network: bool,
    /// What the file calls itself.
    pub title: Option<String>,
    pub architecture: Option<String>,
    /// How many parameters, as it writes it: `7B`.
    pub size_label: Option<String>,
    pub context_length: Option<u64>,
    /// Its quantization, by its name.
    pub quant: Option<String>,
    /// The repository on Hugging Face of the model it was made from, as the file says.
    pub base_model: Option<String>,
    /// What it would be called in the models folder.
    pub local_id: String,
    pub on_disk: bool,
    /// About how much memory it would need here, in MiB (`needs_mb`), and whether it fits (`fits`).
    pub needs_mb: u64,
    pub fits: String,
}

/// One file to be downloaded: where from, and what is known of it before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Piece {
    pub file: HubFile,
    pub address: String,
    /// What the server said of the version that was looked at (`runtime::download_as`).
    #[serde(default)]
    pub stamp: Option<String>,
}

/// What was seen at an address: for the person, and for the download.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Seen {
    pub file: LinkFile,
    pub pieces: Vec<Piece>,
}

/// The beginning of a file, and what its server says of it.
struct Start {
    host: String,
    encrypted: bool,
    own_network: bool,
    name: Option<String>,
    size: Option<u64>,
    sha256: Option<String>,
    stamp: Option<String>,
    resumes: bool,
    is_page: bool,
    bytes: Vec<u8>,
}

/// It is on this computer or its own network, and the person did not say yes to that: where it is.
struct OwnNetwork(String);

// ----- reading what a person writes -----------------------------------------------------------------------

/// A model's name as Hugging Face's own pages and other programs write it: `owner/name`, or with its size
/// (`owner/name:Q4_K_M`). Not an address: a name with a dot before the `/` is a site's.
fn plain_name(written: &str) -> Option<Named> {
    let (repo, quant) = match written.split_once(':') {
        Some((repo, quant)) => (repo, Some(quant)),
        None => (written, None),
    };
    let owner = repo.split('/').next()?;
    let is_name = is_repo(repo) && !owner.contains('.') && !repo.to_lowercase().ends_with(".gguf") && quant.is_none_or(|q| !q.is_empty() && q.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    is_name.then(|| Named::Repo { place: Place::HuggingFace, repo: repo.to_string(), quant: quant.map(str::to_uppercase), file: None })
}

fn decoded(text: &str) -> String {
    percent_encoding::percent_decode_str(text).decode_utf8_lossy().into_owned()
}

/// Reads what the person wrote: a model's name, a page of Hugging Face or ModelScope, or the address of a file.
pub(super) fn read_address(written: &str) -> Result<Named> {
    let written = written.trim();
    if written.is_empty() {
        return Err(Error::Invalid("Give the address of a model: its page on Hugging Face or ModelScope, or a GGUF file anywhere.".into()));
    }
    if let Some(named) = plain_name(written) {
        return Ok(named);
    }
    let url = guard::address(written).map_err(|why| Error::Invalid(format!("That is not an address Demido can look at: {why}.")))?;
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let parts: Vec<String> = url.path_segments().into_iter().flatten().filter(|p| !p.is_empty()).map(decoded).collect();
    let at = |i: usize| parts.get(i).map(String::as_str).unwrap_or_default();
    let usual = |revision: &str| matches!(revision, "main" | "master" | "");
    match host {
        "huggingface.co" | "hf.co" => {
            if matches!(at(0), "datasets" | "spaces" | "collections" | "papers" | "docs" | "blog") {
                return Err(Error::Invalid("That page of Hugging Face is not a model's. A model's page is huggingface.co/owner/name.".into()));
            }
            // `hf.co/owner/name:Q4_K_M`, as Ollama writes it.
            let (name, quant) = at(1).split_once(':').map_or((at(1), None), |(n, q)| (n, Some(q.to_uppercase())));
            let repo = format!("{}/{name}", at(0));
            if !is_repo(&repo) {
                return Err(Error::Invalid("That is not a model's page on Hugging Face: one is huggingface.co/owner/name.".into()));
            }
            let is_file = matches!(at(2), "blob" | "resolve" | "raw") && parts.len() > 4;
            // A file of another branch is not the one the model's page lists: it is taken as the file it is.
            if is_file && !usual(at(3)) {
                let mut file = url.clone();
                file.set_path(&url.path().replacen("/blob/", "/resolve/", 1));
                return Ok(Named::Link(file));
            }
            Ok(Named::Repo { place: Place::HuggingFace, repo, quant, file: is_file.then(|| parts[4..].join("/")) })
        }
        "modelscope.cn" => {
            // `/models/owner/name/…`, and the address its own programs download from (`/api/v1/models/…/repo?FilePath=`).
            let from = if at(0) == "api" { 3 } else { 1 };
            let repo = format!("{}/{}", at(from), at(from + 1));
            if at(from - 1) != "models" || !is_repo(&repo) {
                return Err(Error::Invalid("That is not a model's page on ModelScope: one is modelscope.cn/models/owner/name.".into()));
            }
            let asked = url.query_pairs().find(|(k, _)| k == "FilePath").map(|(_, v)| v.into_owned());
            let file = asked.or_else(|| match (at(from + 2), at(from + 3)) {
                ("resolve", _) if parts.len() > from + 4 => Some(parts[from + 4..].join("/")),
                ("file", "view") if parts.len() > from + 5 => Some(parts[from + 5..].join("/")),
                _ => None,
            });
            Ok(Named::Repo { place: Place::ModelScope, repo, quant: None, file })
        }
        "ollama.com" | "registry.ollama.ai" => Err(Error::Invalid("Ollama's library gives its models to Ollama only. Most of them are on Hugging Face too: look for the name there.".into())),
        _ => Ok(Named::Link(url)),
    }
}

/// The number of a part and how many there are: `model-00002-of-00005.gguf`.
fn part_of_name(name: &str) -> Option<(u32, u32)> {
    if without_shard(name) == name {
        return None;
    }
    let mut parts = name.strip_suffix(".gguf")?.rsplitn(4, '-');
    let (of, _, n) = (parts.next()?, parts.next()?, parts.next()?);
    Some((n.parse().ok()?, of.parse().ok()?)).filter(|(n, of)| (1..=*of).contains(n) && *of > 1)
}

/// The same address with another file's name at its end.
fn beside(url: &Url, name: &str) -> Url {
    let mut other = url.clone();
    if let Ok(mut segments) = other.path_segments_mut() {
        segments.pop_if_empty().pop().push(name);
    }
    other
}

/// The file's name an answer gives (`Content-Disposition`), in either of its two writings.
fn name_in(disposition: &str) -> Option<String> {
    let value = |key: &str| disposition.split(';').map(str::trim).find_map(|p| p.strip_prefix(key)).map(|v| v.trim().trim_matches('"').to_string());
    value("filename*=").and_then(|v| v.rsplit_once('\'').map(|(_, name)| decoded(name))).or_else(|| value("filename=").map(|n| decoded(&n))).filter(|n| !n.is_empty())
}

/// A SHA-256 an answer gives: the standard's own (`Repr-Digest: sha-256=:…:`), or as the hubs' servers write it.
fn sha256_in(headers: &header::HeaderMap) -> Option<String> {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let is_hex = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    let standard = text("repr-digest").and_then(|d| {
        use base64::Engine as _;
        let value = d.split(',').find_map(|p| p.trim().strip_prefix("sha-256="))?.trim().trim_matches(':');
        let bytes = base64::engine::general_purpose::STANDARD.decode(value).ok().filter(|b| b.len() == 32)?;
        Some(bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
    });
    standard.or_else(|| ["x-linked-etag", "x-checksum-sha256"].iter().filter_map(|name| text(name)).map(|t| t.trim_matches('"').to_ascii_lowercase()).find(|t| is_hex(t)))
}

/// What a server says of the version it has: its `ETag` when it means these very bytes, or else when it last changed.
fn stamp_in(headers: &header::HeaderMap) -> Option<String> {
    let text = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    text(header::ETAG).filter(|e| e.starts_with('"')).or_else(|| text(header::LAST_MODIFIED))
}

/// A name for a file in the models folder, from one that came from outside.
fn safe_name(name: &str) -> Option<String> {
    let name: String = base_name(name).chars().map(|c| if c.is_control() || r#"/\:*?"<>|[];="#.contains(c) { '-' } else { c }).collect();
    let name = name.trim().trim_start_matches('.');
    let stem = name.strip_suffix(".gguf").or_else(|| name.strip_suffix(".GGUF")).unwrap_or(name).trim_end_matches(['.', ' ']);
    let whole = format!("{stem}.gguf");
    (!stem.is_empty() && files::is_plain_name(&whole)).then_some(whole)
}

/// An address as it is shown and written down: what follows the `?` may be a key.
pub(super) fn shown(url: &Url) -> String {
    let mut short = url.clone();
    short.set_query(None);
    short.set_fragment(None);
    short.to_string()
}

pub(super) fn authority(url: &Url) -> String {
    format!("{}:{}", url.host_str().unwrap_or_default(), url.port_or_known_default().unwrap_or(0))
}

// ----- ModelScope's answers -------------------------------------------------------------------------------

/// What ModelScope calls a kind of model that Hugging Face calls otherwise. The rest are named alike.
fn kind_of(task: &str) -> &str {
    match task {
        "text-to-image-synthesis" => "text-to-image",
        "sentence-embedding" => "feature-extraction",
        "text-to-video-synthesis" => "text-to-video",
        other => other,
    }
}

fn day_of(seconds: i64) -> Option<String> {
    jiff::Timestamp::from_second(seconds).ok().map(|t| t.to_string())
}

/// A model in ModelScope's search, in Hugging Face's form.
fn listed_there(item: &Value) -> Value {
    let task = item.pointer("/tasks/0").and_then(Value::as_str).map(kind_of);
    json!({
        "id": item["id"], "downloads": item["downloads"], "likes": item["likes"], "lastModified": item["last_modified"],
        "gated": item["gated"], "pipeline_tag": task, "tags": item["tags"],
        "cardData": { "license": item["license"].as_str().filter(|l| !l.is_empty()) }, "gguf": { "total": item["params"] },
    })
}

/// A model's facts and files on ModelScope, in Hugging Face's form. Its files are asked for by the branch they are on and
/// checked by their checksums: a file changed since is noticed.
fn page_there(repo: &str, facts: &Value, listed: &Value) -> Value {
    let siblings: Vec<Value> = listed
        .get("Files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|f| f["Type"].as_str() != Some("tree"))
        .map(|f| json!({ "rfilename": f["Path"], "size": f["Size"], "lfs": { "size": f["Size"], "sha256": f["Sha256"].as_str().filter(|s| s.len() == 64) } }))
        .collect();
    json!({
        "id": repo, "author": repo.split('/').next(), "sha": "master",
        "downloads": facts["Downloads"], "likes": facts["Stars"], "lastModified": facts["LastUpdatedTime"].as_i64().and_then(day_of),
        "gated": false, "pipeline_tag": facts.pointer("/Tasks/0/Name").and_then(Value::as_str).map(kind_of), "tags": facts["Tags"],
        "cardData": { "license": facts["License"].as_str().filter(|l| !l.is_empty()), "base_model": facts["BaseModel"] },
        "gguf": { "architecture": facts.pointer("/ModelInfos/gguf/architecture"), "chat_template": facts.pointer("/ModelInfos/gguf/chat_template"), "context_length": facts.pointer("/ModelInfos/gguf/context_length") },
        "siblings": siblings,
    })
}

impl Hub {
    /// Where a file of a hub's model is given from.
    pub(super) fn address_of(&self, place: Place, repo: &str, revision: &str, path: &str) -> String {
        match place {
            Place::ModelScope => format!("{}/models/{repo}/resolve/{revision}/{path}", self.scope),
            _ => format!("{}/{repo}/resolve/{revision}/{path}", self.base),
        }
    }

    /// A model's page on the hub it is of.
    pub(super) fn page_of(place: Place, repo: &str) -> String {
        match place {
            Place::ModelScope => format!("https://modelscope.cn/models/{repo}"),
            _ => format!("https://huggingface.co/{repo}"),
        }
    }

    /// One page of ModelScope's GGUF models. It says less of each than Hugging Face does: not what it was trained to do,
    /// beyond seeing pictures.
    pub(super) async fn search_there(&self, words: &str, sort: &str, takes: &[String], fits_only: bool, cursor: Option<&str>, machine: Machine) -> Result<HubPage> {
        let mut address = Url::parse(&format!("{}/openapi/v1/models", self.scope)).map_err(|_| Error::Other("ModelScope's address is wrong".into()))?;
        let page: u64 = cursor.and_then(|c| c.parse().ok()).unwrap_or(1).max(1);
        {
            let mut q = address.query_pairs_mut();
            q.append_pair("filter.library", "gguf").append_pair("page_size", &A_PAGE.to_string()).append_pair("page_number", &page.to_string());
            match sort {
                "downloads" | "likes" => drop(q.append_pair("sort", sort)),
                "updated" => drop(q.append_pair("sort", "last_modified")),
                _ => {}
            }
            let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
            if !words.is_empty() {
                q.append_pair("search", &words.chars().take(100).collect::<String>());
            }
        }
        let (answer, _) = self.ask_at(Place::ModelScope, address.as_str(), SEARCH_IS_FRESH).await?;
        let listed = answer.pointer("/data/models").and_then(Value::as_array).cloned().unwrap_or_default();
        let total = answer.pointer("/data/total_count").and_then(Value::as_u64).unwrap_or(0);
        let models = listed
            .iter()
            .filter(|m| m["tags"].as_array().is_none_or(|t| t.iter().any(|t| t == "library:gguf")))
            .filter_map(|m| model_from(&listed_there(m), &machine))
            .filter(|m| !m.makes_other_things && takes.iter().all(|t| m.takes.contains(t)) && (!fits_only || m.fits.as_deref() == Some("fits")))
            .collect();
        let next = (page * (A_PAGE as u64) < total && !listed.is_empty()).then(|| (page + 1).to_string());
        Ok(HubPage { models, next, machine, place: Place::ModelScope })
    }

    /// A model's page on ModelScope: its facts and its files, in the form of Hugging Face's answer, and its card.
    pub(super) async fn facts_there(&self, repo: &str) -> Result<(Value, Option<String>)> {
        let of = |what: &str| format!("{}/api/v1/models/{repo}{what}", self.scope);
        let (facts, _) = self.ask_at(Place::ModelScope, &of(""), PAGE_IS_FRESH).await?;
        let (listed, _) = self.ask_at(Place::ModelScope, &of("/repo/files?Revision=master&Recursive=true"), PAGE_IS_FRESH).await?;
        let (Some(facts), Some(listed)) = (facts.get("Data").filter(|d| d.is_object()), listed.get("Data").filter(|d| d.is_object())) else {
            return Err(Error::NotFound("ModelScope has no such model.".into()));
        };
        let card = facts["ReadMeContent"].as_str().map(str::to_string).filter(|c| !c.trim().is_empty());
        Ok((page_there(repo, facts, listed), card))
    }

    // ----- an address --------------------------------------------------------------------------------------

    /// What is at an address the person gave: a model's page, or a GGUF file. `own_network`: they said yes to one on
    /// this computer or its own network.
    pub async fn look(&self, written: &str, own_network: bool, machine: Machine) -> Result<Looked> {
        match read_address(written)? {
            Named::Repo { place, repo, quant, file } => {
                let detail = self.detail_at(place, &repo, machine).await?;
                let mut quant = quant;
                if let Some(path) = file {
                    let of = detail.quants.iter().find(|q| q.files.iter().any(|f| f.path == path));
                    if of.is_none() && path.to_lowercase().ends_with(".gguf") {
                        return Err(Error::Invalid(if path.to_lowercase().contains("mmproj") {
                            format!("{} is the part of {repo} that sees: it comes with the model, whichever size of it is downloaded. Give the address of the model's page.", base_name(&path))
                        } else {
                            format!("{} is no model of its own: it comes with {repo} for something else. Give the address of the model's page.", base_name(&path))
                        }));
                    }
                    quant = of.map(|q| q.name.clone());
                }
                if detail.quants.is_empty() {
                    return Err(Error::Invalid(format!("{repo} has no GGUF file, which is what the runtime reads. Look for a copy of it with GGUF in its name.")));
                }
                Ok(Looked { what: "model".into(), place, says: None, repo: Some(repo), quant, file: None })
            }
            Named::Link(url) => match self.look_at(&url, own_network, machine).await? {
                Ok(seen) => Ok(Looked { what: "file".into(), place: Place::Link, says: None, repo: None, quant: seen.file.quant.clone(), file: Some(seen.file) }),
                Err(OwnNetwork(host)) => Ok(Looked {
                    what: "own_network".into(),
                    place: Place::Link,
                    says: Some(format!("{host} {}, not on the internet. Look there only if you know what answers at that address.", guard::NOT_PUBLIC)),
                    repo: None,
                    quant: None,
                    file: None,
                }),
            },
        }
    }

    /// The file at an address, for its download: as it was looked at a moment ago, or looked at now.
    pub(super) async fn seen_at(&self, url: &Url, own_network: bool, machine: Machine) -> Result<Seen> {
        self.look_at(url, own_network, machine).await?.map_err(|OwnNetwork(host)| Error::Invalid(format!("{host} {}: say yes to that first.", guard::NOT_PUBLIC)))
    }

    async fn look_at(&self, url: &Url, own_network: bool, machine: Machine) -> Result<std::result::Result<Seen, OwnNetwork>> {
        let kept = self.links.lock().expect("not poisoned").get(url.as_str()).cloned();
        if let Some((at, mut seen)) = kept
            && at.elapsed() < LOOK_IS_FRESH
            && (own_network || !seen.file.own_network)
        {
            seen.file.on_disk = self.has(&seen.file.local_id);
            return Ok(Ok(seen));
        }
        let start = match self.start_of(url, own_network, START).await? {
            Ok(start) => start,
            Err(own) => return Ok(Err(own)),
        };
        let host = start.host.clone();
        if start.is_page {
            return Err(Error::Invalid(format!("At that address {host} gives a page, not a file. Copy the address of the file itself: it often ends in .gguf.")));
        }
        let Some(said) = gguf::read_start(&start.bytes) else {
            return Err(Error::Invalid(format!("What {host} gives at that address is not a GGUF file, which is what the runtime reads.")));
        };
        match said.kind.as_deref() {
            Some("adapter") => return Err(Error::Invalid("That file is not a model: it is an adapter, which changes another model, and Demido does not load one by itself.".into())),
            Some("mmproj") => return Err(Error::Invalid("That file is not a model: it is the part that lets one see pictures.".into())),
            _ if said.architecture.as_deref() == Some("clip") => return Err(Error::Invalid("That file is not a model: it is the part that lets one see pictures.".into())),
            _ => {}
        }
        // Its name: as the address or the server gives it, or else as the file calls itself.
        let last = url.path_segments().and_then(|mut s| s.next_back()).map(decoded).filter(|n| n.to_lowercase().ends_with(".gguf"));
        let name = last
            .or_else(|| start.name.clone().filter(|n| n.to_lowercase().ends_with(".gguf")))
            .or_else(|| said.name.clone())
            .or_else(|| start.name.clone())
            .and_then(|n| safe_name(&n))
            .unwrap_or_else(|| "model.gguf".into());
        let no_size = || Error::Invalid(format!("{host} does not say how large the file is, so Demido cannot tell whether there is room for it."));
        let part = |start: &Start, address: &Url, name: &str| -> Result<Piece> {
            Ok(Piece {
                file: HubFile { path: name.to_string(), size: start.size.filter(|s| *s > 0).ok_or_else(no_size)?, sha256: start.sha256.clone() },
                address: address.to_string(),
                stamp: start.stamp.clone(),
            })
        };
        let mut pieces = Vec::new();
        let mut resumes = start.resumes;
        match part_of_name(&name) {
            // A model in several files: the others are beside it, under their numbers.
            Some((n, of)) if of <= MOST_PARTS => {
                let stem = without_shard(&name);
                let stem = stem.trim_end_matches(".gguf");
                for i in 1..=of {
                    let named = format!("{stem}-{i:05}-of-{of:05}.gguf");
                    if i == n {
                        pieces.push(part(&start, url, &named)?);
                        continue;
                    }
                    let address = beside(url, &named);
                    let other = match self.start_of(&address, own_network, 4).await {
                        Ok(Ok(other)) if other.bytes.starts_with(b"GGUF") => other,
                        Ok(Err(own)) => return Ok(Err(own)),
                        Err(e @ Error::Net(_)) => return Err(e),
                        _ => return Err(Error::Invalid(format!("This model is in {of} files, and {host} does not give number {i} beside this one ({named})."))),
                    };
                    resumes &= other.resumes;
                    pieces.push(part(&other, &address, &named)?);
                }
            }
            _ => pieces.push(part(&start, url, &name)?),
        }
        let whole = without_shard(&name);
        let local_id = whole.trim_end_matches(".gguf").to_string();
        let size = pieces.iter().map(|p| p.file.size).sum();
        let needs = needs_mb(size, None, machine.context);
        let file = LinkFile {
            address: shown(url),
            name: whole.clone(),
            size,
            parts: pieces.len() as u32,
            checksum: pieces.iter().all(|p| p.file.sha256.is_some()),
            resumes,
            encrypted: start.encrypted,
            own_network: start.own_network,
            title: said.name,
            architecture: said.architecture,
            size_label: said.size_label,
            context_length: said.context_length,
            quant: quant_of(&whole).map(str::to_string),
            base_model: said.base_repo,
            on_disk: self.has(&local_id),
            local_id,
            needs_mb: needs,
            fits: fits(needs, &machine).into(),
            host,
        };
        let seen = Seen { file, pieces };
        self.links.lock().expect("not poisoned").insert(url.to_string(), (Instant::now(), seen.clone()));
        Ok(Ok(seen))
    }

    /// Whether a model of this name is on this computer.
    fn has(&self, local_id: &str) -> bool {
        self.in_a_folder(local_id) || self.in_a_folder(&format!("{local_id}.gguf"))
    }

    fn is_own_network(&self, url: &Url) -> bool {
        guard::is_local(url) && !self.stand_ins.contains(&authority(url))
    }

    /// The client that takes a file from an address. It goes on to where that sends it, never to this computer or its
    /// own network unless the person said yes to that.
    pub(super) fn link_client(&self, own_network: bool) -> Result<reqwest::Client> {
        let stand_ins = self.stand_ins.clone();
        self.client_for(
            own_network,
            reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= MOST_REDIRECTS {
                    return attempt.error("a redirect was not followed: the site sent the request on too often");
                }
                let next = attempt.url();
                if !own_network && guard::is_local(next) && !stand_ins.contains(&authority(next)) {
                    return attempt.error(format!("a redirect was not followed: it {}", guard::NOT_PUBLIC));
                }
                attempt.follow()
            }),
        )
    }

    fn client_for(&self, own_network: bool, redirects: reqwest::redirect::Policy) -> Result<reqwest::Client> {
        let client = reqwest::Client::builder().user_agent(crate::web::name()).connect_timeout(Duration::from_secs(15)).referer(false).redirect(redirects);
        // A test's stand-in is on this computer, and its name is looked up as any.
        let client = if own_network || !self.stand_ins.is_empty() { client } else { client.dns_resolver(Arc::new(guard::PublicOnly)) };
        client.build().map_err(|e| Error::Other(e.to_string()))
    }

    /// Asks an address for the first bytes of what it has, from one redirect to the next: each is checked like the first,
    /// and what each says of the file counts (Hugging Face gives the checksum before it sends on).
    async fn start_of(&self, url: &Url, own_network: bool, most: usize) -> Result<std::result::Result<Start, OwnNetwork>> {
        let client = self.client_for(own_network, reqwest::redirect::Policy::none())?;
        match tokio::time::timeout(LOOK_AT_MOST, self.start_with_client(&client, url, own_network, most)).await {
            Ok(done) => done,
            Err(_) => Err(Error::Net(format!("{} did not answer in {} seconds. Try again.", url.host_str().unwrap_or_default(), LOOK_AT_MOST.as_secs()))),
        }
    }

    async fn start_with_client(&self, client: &reqwest::Client, url: &Url, own_network: bool, most: usize) -> Result<std::result::Result<Start, OwnNetwork>> {
        let mut at = url.clone();
        let (mut sha256, mut name, mut encrypted, mut own) = (None, None, true, false);
        for _ in 0..=MOST_REDIRECTS {
            let host = at.host_str().unwrap_or_default().to_string();
            if self.is_own_network(&at) {
                if !own_network {
                    return Ok(Err(OwnNetwork(host)));
                }
                own = true;
            }
            encrypted &= at.scheme() == "https";
            let mut res = match client.get(at.clone()).header(header::RANGE, format!("bytes=0-{}", most - 1)).send().await {
                Ok(res) => res,
                // Its name leads to this computer or its own network.
                Err(e) if refused::whole(&e).contains(guard::NOT_PUBLIC) => return Ok(Err(OwnNetwork(host))),
                Err(e) => return Err(refused::not_reached(&host, &e)),
            };
            let headers = res.headers();
            sha256 = sha256.or_else(|| sha256_in(headers));
            name = name.or_else(|| headers.get(header::CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()).and_then(name_in));
            if res.status().is_redirection() {
                let next = headers.get(header::LOCATION).and_then(|l| l.to_str().ok()).and_then(|l| at.join(l).ok());
                at = next.filter(|n| matches!(n.scheme(), "http" | "https")).ok_or_else(|| Error::Invalid(format!("{host} sends on to an address that cannot be read.")))?;
                continue;
            }
            match res.status().as_u16() {
                200 | 206 => {}
                401 | 403 => return Err(Error::Invalid(format!("{host} does not give this without signing in, which Demido does not do there."))),
                404 | 410 => return Err(Error::NotFound(format!("{host} has nothing at that address."))),
                429 => return Err(Error::Busy(format!("{host} says it is asked too much right now. Try again in a while."))),
                other => {
                    tracing::info!("{host} answered {other} to a look at an address");
                    return Err(Error::Net(format!("{host} did not give what is at that address. Try again later.")));
                }
            }
            let text = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
            let resumes = res.status().as_u16() == 206 || text(header::ACCEPT_RANGES) == Some("bytes");
            let size = match text(header::CONTENT_RANGE) {
                Some(range) => range.rsplit('/').next().and_then(|s| s.trim().parse().ok()),
                None => res.content_length(),
            };
            let is_page = text(header::CONTENT_TYPE).is_some_and(|t| t.starts_with("text/html"));
            let stamp = stamp_in(headers);
            let mut bytes = Vec::new();
            while bytes.len() < most
                && let Some(piece) = res.chunk().await.map_err(|e| refused::not_reached(&host, &e))?
            {
                bytes.extend_from_slice(&piece);
            }
            bytes.truncate(most);
            return Ok(Ok(Start { host, encrypted, own_network: own, name, size, sha256, stamp, resumes, is_page, bytes }));
        }
        Err(Error::Invalid(format!("{} sends on from one address to the next without an end.", url.host_str().unwrap_or_default())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(place: Place, repo: &str, quant: Option<&str>, file: Option<&str>) -> Named {
        Named::Repo { place, repo: repo.into(), quant: quant.map(str::to_string), file: file.map(str::to_string) }
    }

    #[test]
    fn what_a_person_pastes_is_read_as_what_it_is() {
        use Place::{HuggingFace as Hf, ModelScope as Ms};
        for (written, named) in [
            ("Qwen/Qwen3-4B-GGUF", repo(Hf, "Qwen/Qwen3-4B-GGUF", None, None)),
            ("  bartowski/Llama-3.2-3B-GGUF:q4_k_m ", repo(Hf, "bartowski/Llama-3.2-3B-GGUF", Some("Q4_K_M"), None)),
            ("hf.co/Qwen/Qwen3-4B-GGUF:Q8_0", repo(Hf, "Qwen/Qwen3-4B-GGUF", Some("Q8_0"), None)),
            ("https://huggingface.co/Qwen/Qwen3-4B-GGUF/tree/main", repo(Hf, "Qwen/Qwen3-4B-GGUF", None, None)),
            ("https://huggingface.co/Qwen/Qwen3-4B-GGUF/blob/main/sub/Qwen3-4B-Q8_0.gguf", repo(Hf, "Qwen/Qwen3-4B-GGUF", None, Some("sub/Qwen3-4B-Q8_0.gguf"))),
            ("https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/main/Qwen3-4B-Q8_0.gguf?download=true", repo(Hf, "Qwen/Qwen3-4B-GGUF", None, Some("Qwen3-4B-Q8_0.gguf"))),
            ("https://modelscope.cn/models/Qwen/Qwen3-4B-GGUF/summary", repo(Ms, "Qwen/Qwen3-4B-GGUF", None, None)),
            ("www.modelscope.cn/models/Qwen/Qwen3-4B-GGUF/files", repo(Ms, "Qwen/Qwen3-4B-GGUF", None, None)),
            ("https://modelscope.cn/models/Qwen/Qwen3-4B-GGUF/resolve/master/Qwen3-4B-Q8_0.gguf", repo(Ms, "Qwen/Qwen3-4B-GGUF", None, Some("Qwen3-4B-Q8_0.gguf"))),
            ("https://modelscope.cn/models/Qwen/Qwen3-4B-GGUF/file/view/master/Qwen3-4B-Q8_0.gguf?status=2", repo(Ms, "Qwen/Qwen3-4B-GGUF", None, Some("Qwen3-4B-Q8_0.gguf"))),
            ("https://modelscope.cn/api/v1/models/Qwen/Qwen3-4B-GGUF/repo?Revision=master&FilePath=Qwen3-4B-Q8_0.gguf", repo(Ms, "Qwen/Qwen3-4B-GGUF", None, Some("Qwen3-4B-Q8_0.gguf"))),
        ] {
            assert_eq!(read_address(written).unwrap(), named, "{written}");
        }
        // A file on a site whose address looks like a model's name; a file of another branch; a file on the home network.
        for written in ["example.org/tiny.gguf", "https://huggingface.co/a/b/resolve/v2/m.gguf", "http://192.168.1.20:8080/m.gguf"] {
            assert!(matches!(read_address(written).unwrap(), Named::Link(_)), "{written}");
        }
        for (written, why) in [
            ("", "Give the address"),
            ("https://huggingface.co/datasets/a/b", "is not a model's"),
            ("https://huggingface.co/Qwen", "is not a model's page"),
            ("https://modelscope.cn/datasets/a/b", "is not a model's page"),
            ("https://ollama.com/library/qwen3", "to Ollama only"),
            ("ftp://example.org/m.gguf", "only http and https"),
            ("https://me:secret@example.org/m.gguf", "a name or a password"),
        ] {
            let said = read_address(written).unwrap_err().to_string();
            assert!(said.contains(why), "{written}: {said}");
        }
    }

    #[test]
    fn a_name_from_outside_becomes_one_plain_name_and_the_parts_of_a_model_are_counted() {
        assert_eq!(safe_name("Qwen3-4B-Q8_0.gguf").as_deref(), Some("Qwen3-4B-Q8_0.gguf"));
        assert_eq!(safe_name("../../.bashrc").as_deref(), Some("bashrc.gguf"));
        assert_eq!(safe_name("a\\b: c?.gguf").as_deref(), Some("a-b- c-.gguf"));
        assert_eq!(safe_name("con.gguf"), None);
        assert_eq!(safe_name("..."), None);
        assert_eq!(part_of_name("big-Q4-00002-of-00005.gguf"), Some((2, 5)));
        assert_eq!(part_of_name("big-Q4-00007-of-00005.gguf"), None);
        assert_eq!(part_of_name("big-Q4.gguf"), None);
        let url = Url::parse("https://example.org/a%20b/big-00001-of-00002.gguf?key=x").unwrap();
        assert_eq!(beside(&url, "big-00002-of-00002.gguf").as_str(), "https://example.org/a%20b/big-00002-of-00002.gguf?key=x");
        assert_eq!(shown(&url), "https://example.org/a%20b/big-00001-of-00002.gguf");
    }

    #[test]
    fn what_a_server_says_of_a_file_is_read_in_every_way_it_is_written() {
        assert_eq!(name_in("attachment; filename=\"tiny model.gguf\"").as_deref(), Some("tiny model.gguf"));
        assert_eq!(name_in("attachment; filename=\"x\"; filename*=UTF-8''gr%C3%B6%C3%9Fe.gguf").as_deref(), Some("größe.gguf"));
        assert_eq!(name_in("inline"), None);
        let headers = |pairs: &[(&'static str, &str)]| pairs.iter().map(|(n, v)| (header::HeaderName::from_static(n), header::HeaderValue::from_str(v).unwrap())).collect::<header::HeaderMap>();
        let sum = "9465e63a22add5354d9bb4b99e90117043c7124007664907259bd16d043bb031";
        assert_eq!(sha256_in(&headers(&[("x-linked-etag", &format!("\"{sum}\""))])).as_deref(), Some(sum));
        // "abc" in the standard's own writing.
        assert_eq!(
            sha256_in(&headers(&[("repr-digest", "sha-256=:ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=:")])).as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        // An ETag may be anything: no checksum.
        assert_eq!(sha256_in(&headers(&[("etag", &format!("\"{sum}\""))])), None);
        assert_eq!(stamp_in(&headers(&[("etag", "W/\"1\""), ("last-modified", "Wed, 08 Apr 2026 03:05:59 GMT")])).as_deref(), Some("Wed, 08 Apr 2026 03:05:59 GMT"));
        assert_eq!(stamp_in(&headers(&[("etag", "\"1\"")])).as_deref(), Some("\"1\""));
    }
}
