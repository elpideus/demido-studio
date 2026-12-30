//! Lists of tools to browse and install from (brief 4.12; DECISIONS C19; research note 66). A list is one JSON file
//! (`demido-tools/1`) that someone keeps on the web, signed with their minisign key, with the signature beside it
//! (`<list>.minisig`), as F-Droid's repositories are: the person adds a list by its address and its keeper's key,
//! and a list that is not signed with that key is not read. Each entry names a tool's package and signature, and the
//! key its publisher signs with; the package is still checked as any (C7), and must be signed with the key its entry
//! names, so a list cannot swap a tool for another publisher's.
//!
//! A list is read when it is added, then when the person looks and it is older than a day (P: few requests), and kept
//! on disk with what its server said (ETag), so that an unchanged list costs one short answer.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Asks, key_id};
use crate::error::{Error, Result};

pub const FORMAT: &str = "demido-tools/1";
/// A list's file is at most this.
const MOST_BYTES: usize = 2_000_000;
/// A list is read again when it is older than this and the person looks.
const FRESH_MS: i64 = 24 * 3600 * 1000;

/// A tool as a list offers it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolListed)]
pub struct Listed {
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// The minisign key its packages are signed with: the package must be signed with this one.
    pub publisher_key: String,
    /// What it does, for a person.
    pub about: String,
    #[serde(default)]
    pub asks: Asks,
    /// Where the package is.
    pub package: String,
    /// Where its signature is.
    pub signature: String,
    /// Its publisher's own page, if any.
    #[serde(default)]
    pub home: Option<String>,
}

/// A list's file.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct ListFile {
    format: String,
    /// The list's name, in its keeper's words.
    name: String,
    #[serde(default)]
    tools: Vec<Listed>,
}

/// A list the person added, as last read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct List {
    pub url: String,
    /// Its keeper's minisign key.
    pub key: String,
    /// The key's id, as minisign shows it.
    pub key_id: String,
    pub name: String,
    pub tools: Vec<Listed>,
    /// When it was last read (ms), and what its server said of that version.
    pub read_at: i64,
    #[serde(default)]
    pub etag: Option<String>,
    /// Why it could not be read the last time, if it could not: the kept copy is shown.
    #[serde(default)]
    pub problem: Option<String>,
}

pub struct Lists {
    file: PathBuf,
    all: RwLock<Vec<List>>,
}

/// The list's file and signature, checked: signed with the keeper's key, in the format, every entry fine.
pub fn read(bytes: &[u8], signature: &str, key: &str) -> Result<(String, Vec<Listed>)> {
    let public =
        minisign_verify::PublicKey::from_base64(key.trim()).map_err(|_| Error::Invalid("That is not a minisign public key (the line after \"untrusted comment\" in its .pub file).".into()))?;
    let sig = minisign_verify::Signature::decode(signature).map_err(|_| Error::Invalid("The list's signature is not a minisign signature.".into()))?;
    public.verify(bytes, &sig, false).map_err(|_| Error::Invalid("The list is not signed with that key, or it was changed after it was signed.".into()))?;
    let file: ListFile = serde_json::from_slice(bytes).map_err(|e| Error::Invalid(format!("The list cannot be read: {e}.")))?;
    if file.format != FORMAT {
        return Err(Error::Invalid(format!("That is not a list of Demido's tools (its format is \"{}\", not \"{FORMAT}\").", file.format)));
    }
    let mut tools = Vec::new();
    for t in file.tools {
        let fine = super::name_is_fine(&t.name)
            && super::version_is_fine(&t.version)
            && minisign_verify::PublicKey::from_base64(t.publisher_key.trim()).is_ok()
            && [&t.package, &t.signature].iter().all(|u| u.starts_with("https://") || u.starts_with("http://"))
            && matches!(t.asks.folder.as_str(), "none" | "read" | "write");
        // An entry that is not fine is left out, not the list.
        if fine && !tools.iter().any(|o: &Listed| o.name == t.name) {
            tools.push(t);
        }
    }
    let name = file.name.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok((name.chars().take(80).collect(), tools))
}

impl Lists {
    pub fn new(home: &Path) -> Self {
        let file = home.join("tool-lists.json");
        let all = crate::files::read_json(&file).unwrap_or_else(|why| {
            tracing::error!("{why}");
            None
        });
        let all = all.unwrap_or_default();
        Self { file, all: RwLock::new(all) }
    }

    pub fn all(&self) -> Vec<List> {
        self.all.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn keep(&self, all: Vec<List>) -> Result<()> {
        // Lists that are there and cannot be read are not written over: the person is told, and they stay.
        crate::files::read_json::<Vec<List>>(&self.file)?;
        crate::files::write(&self.file, serde_json::to_vec_pretty(&all)?)?;
        *self.all.write().unwrap_or_else(|e| e.into_inner()) = all;
        Ok(())
    }

    /// Adds a list: read, checked against its keeper's key, and kept.
    pub async fn add(&self, url: &str, key: &str, web: &crate::web::Web) -> Result<List> {
        let url = url.trim().to_string();
        if self.all().iter().any(|l| l.url == url) {
            return Err(Error::Invalid("That list is added already.".into()));
        }
        let list = fetched(&url, key.trim(), None, web).await?.ok_or_else(|| Error::Net("The list's server said nothing new.".into()))?;
        let mut all = self.all();
        all.push(list.clone());
        self.keep(all)?;
        Ok(list)
    }

    pub fn remove(&self, url: &str) -> Result<()> {
        let mut all = self.all();
        let before = all.len();
        all.retain(|l| l.url != url);
        if all.len() == before {
            return Err(Error::NotFound("There is no such list.".into()));
        }
        self.keep(all)
    }

    /// Every list, each read again if it is older than a day (or `now`). One that cannot be read keeps its last
    /// copy, with why.
    pub async fn fresh(&self, now: bool, web: &crate::web::Web) -> Result<Vec<List>> {
        let mut read = Vec::new();
        for mut list in self.all() {
            if !now && crate::now_ms() - list.read_at < FRESH_MS {
                continue;
            }
            match fetched(&list.url, &list.key, list.etag.as_deref(), web).await {
                Ok(Some(again)) => list = again,
                Ok(None) => {
                    list.read_at = crate::now_ms();
                    list.problem = None;
                }
                Err(e) => list.problem = Some(e.to_string()),
            }
            read.push(list);
        }
        if read.is_empty() { Ok(self.all()) } else { self.keep_read(read) }
    }

    /// Keeps the lists that were read again. Reading takes a while: one the person took away meanwhile stays away, and one
    /// they added stays.
    fn keep_read(&self, read: Vec<List>) -> Result<Vec<List>> {
        let mut all = self.all();
        for list in read {
            if let Some(kept) = all.iter_mut().find(|l| l.url == list.url && l.key == list.key) {
                *kept = list;
            }
        }
        self.keep(all.clone())?;
        Ok(all)
    }

    /// A tool as a list offers it.
    pub fn find(&self, url: &str, name: &str) -> Result<Listed> {
        let all = self.all();
        let list = all.iter().find(|l| l.url == url).ok_or_else(|| Error::NotFound("There is no such list.".into()))?;
        list.tools.iter().find(|t| t.name == name).cloned().ok_or_else(|| Error::NotFound(format!("{} offers no tool named {name}.", list.name)))
    }
}

/// A list read from its address; `None` when its server said it is unchanged since `etag`.
async fn fetched(url: &str, key: &str, etag: Option<&str>, web: &crate::web::Web) -> Result<Option<List>> {
    let (bytes, etag) = match web.fetch_if_changed(url, etag, MOST_BYTES).await.map_err(|e| Error::Net(format!("{url} could not be read: {e}")))? {
        Some(got) => got,
        None => return Ok(None),
    };
    let signature = web.fetch_bytes(&format!("{url}.minisig"), 10_000).await.map_err(|e| Error::Net(format!("The list's signature ({url}.minisig) could not be read: {e}")))?;
    let (name, tools) = read(&bytes, &String::from_utf8_lossy(&signature), key)?;
    Ok(Some(List { url: url.to_string(), key: key.to_string(), key_id: key_id(key), name, tools, read_at: crate::now_ms(), etag, problem: None }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(pair: &minisign::KeyPair, bytes: &[u8]) -> String {
        minisign::sign(Some(&pair.pk), &pair.sk, std::io::Cursor::new(bytes), None, None).unwrap().to_string()
    }

    fn entry(name: &str, key: &str) -> String {
        format!(
            r#"{{"name":"{name}","version":"1.0.0","publisher":"A test","publisher_key":"{key}","about":"Counts words.","asks":{{"folder":"read"}},"package":"https://example.org/{name}.demido-tool","signature":"https://example.org/{name}.demido-tool.minisig"}}"#
        )
    }

    #[test]
    fn a_list_taken_away_or_added_while_the_others_are_read_stays_so() {
        let home = crate::testing::TempDir::new("demido-lists");
        let lists = Lists::new(&home);
        let list = |url: &str, name: &str| List { url: url.into(), key: "k".into(), key_id: "K".into(), name: name.into(), tools: Vec::new(), read_at: 0, etag: None, problem: None };
        lists.keep(vec![list("https://a.example", "A"), list("https://b.example", "B")]).unwrap();
        // Both are being read again. Meanwhile:
        lists.remove("https://a.example").unwrap();
        lists.keep([lists.all(), vec![list("https://c.example", "C")]].concat()).unwrap();
        let now = lists.keep_read(vec![list("https://a.example", "A"), list("https://b.example", "B, read again")]).unwrap();
        assert_eq!(now.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["B, read again", "C"]);
        assert_eq!(lists.all().len(), 2);
    }

    #[test]
    fn a_list_is_read_only_when_signed_with_its_keepers_key() {
        let keeper = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let other = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let publisher = other.pk.to_base64();
        let list =
            format!(r#"{{"format":"demido-tools/1","name":"  A   test list ","tools":[{},{},{}]}}"#, entry("word_count", &publisher), entry("Bad Name", &publisher), entry("word_count", &publisher));
        let (name, tools) = read(list.as_bytes(), &signed(&keeper, list.as_bytes()), &keeper.pk.to_base64()).unwrap();
        // A bad entry and a second of the same name are left out, not the list.
        assert_eq!((name.as_str(), tools.len(), tools[0].asks.folder.as_str()), ("A test list", 1, "read"));
        let err = read(list.as_bytes(), &signed(&other, list.as_bytes()), &keeper.pk.to_base64()).unwrap_err().to_string();
        assert!(err.contains("not signed with that key"), "{err}");
        let changed = list.replace("Counts", "Steals");
        assert!(read(changed.as_bytes(), &signed(&keeper, list.as_bytes()), &keeper.pk.to_base64()).is_err());
        let wrong = r#"{"format":"demido-theme/1","name":"x"}"#;
        assert!(read(wrong.as_bytes(), &signed(&keeper, wrong.as_bytes()), &keeper.pk.to_base64()).unwrap_err().to_string().contains("not a list"));
        assert!(read(b"{}", "", "not a key").unwrap_err().to_string().contains("minisign public key"));
    }
}
