//! GIFs searched, and Telegram's sticker store (DECISIONS G40).
//!
//! Telegram searches GIFs through the GIF bot its settings name, as its own apps do; Discord through Tenor, as its
//! own app does. WhatsApp's apps search with keys of their own, which Demido does not use: a WhatsApp account
//! searches through one of the person's Telegram or Discord accounts, and the window says which. A GIF found
//! through Discord is a Tenor file, which Demido fetches and keeps for the window, since the window shows only
//! what Demido serves. Telegram's sticker store is its featured sets and its search, with each set added or taken
//! away; WhatsApp's store and Discord's packs are not built (G40 says why).

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use super::Linked;
use crate::{Error, Result};

/// The most Tenor files kept for the window; the oldest go first.
const TENOR_KEPT: usize = 400;
/// A Tenor file is this big at most.
const TENOR_MOST: usize = 20 * 1024 * 1024;

/// A GIF found by a search, to send.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct GifPick {
    /// The account that found it, when it is not the one sending.
    #[serde(default)]
    pub via: Option<String>,
    /// A Telegram document, by its id.
    #[serde(default)]
    pub doc: Option<String>,
    /// A Tenor file's address (found through Discord).
    #[serde(default)]
    pub src: Option<String>,
    /// Tenor's page for it, which Discord shows as the GIF.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

/// Only Tenor's own files are fetched.
fn tenor_url(src: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(src).map_err(|_| Error::Invalid("That is not a GIF's address.".into()))?;
    if url.scheme() != "https" || !matches!(url.host_str(), Some("media.tenor.com" | "c.tenor.com" | "media1.tenor.com")) {
        return Err(Error::Invalid("Demido fetches GIFs from Tenor only.".into()));
    }
    Ok(url)
}

impl Linked {
    /// GIFs found for words, or the trending ones for none, with the next page's mark where there is one.
    pub async fn gif_search(&self, id: &str, q: &str, next: Option<&str>) -> Result<Value> {
        let account = self.get(id)?;
        let searcher = match account.service.as_str() {
            "telegram" | "discord" => account,
            _ => self
                .all()?
                .into_iter()
                .filter(|a| a.running && matches!(a.service.as_str(), "telegram" | "discord"))
                .min_by_key(|a| a.service != "telegram")
                .ok_or_else(|| Error::Invalid("WhatsApp gives Demido no GIF search of its own. Link a Telegram or Discord account, and Demido searches through it.".into()))?,
        };
        let answer = self.ask(&searcher.id, json!({ "do": "gif_search", "q": q.trim(), "next": next }), Duration::from_secs(30)).await?;
        let via = (searcher.id != id).then(|| searcher.id.clone());
        let gifs: Vec<Value> = answer["gifs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| {
                let mut g = if g["id"].is_string() { json!({ "doc": g["id"], "format": g["format"], "width": g["width"], "height": g["height"] }) } else { g.clone() };
                if let Some(v) = &via {
                    g["via"] = json!(v);
                }
                g
            })
            .collect();
        Ok(json!({ "gifs": gifs, "next": answer["next"], "via": via.map(|_| json!({ "service": searcher.service, "name": searcher.name })) }))
    }

    /// A Tenor GIF, fetched once and kept for the window.
    pub async fn tenor_file(&self, id: &str, src: &str) -> Result<PathBuf> {
        self.get(id)?;
        let url = tenor_url(src)?;
        let name = format!("{}.mp4", Sha256::digest(src.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect::<String>());
        let dir = self.folder(id).join("gifs");
        let path = dir.join(&name);
        if path.is_file() {
            return Ok(path);
        }
        tokio::fs::create_dir_all(&dir).await?;
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(60)).build().map_err(|e| Error::Net(e.to_string()))?;
        let got = client.get(url).send().await.and_then(reqwest::Response::error_for_status).map_err(|e| Error::Net(format!("Tenor could not be reached ({}).", e.without_url())))?;
        if got.content_length().is_some_and(|n| n as usize > TENOR_MOST) {
            return Err(Error::Invalid("That GIF is too big.".into()));
        }
        let bytes = got.bytes().await.map_err(|e| Error::Net(format!("Tenor could not be reached ({}).", e.without_url())))?;
        if bytes.len() > TENOR_MOST {
            return Err(Error::Invalid("That GIF is too big.".into()));
        }
        let part = dir.join(format!("{name}.part"));
        tokio::fs::write(&part, &bytes).await?;
        tokio::fs::rename(&part, &path).await?;
        // The oldest kept go, past a few hundred.
        if let Ok(read) = std::fs::read_dir(&dir) {
            let mut all: Vec<(std::time::SystemTime, PathBuf)> = read.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
            if all.len() > TENOR_KEPT {
                all.sort();
                for (_, old) in all.iter().take(all.len() - TENOR_KEPT) {
                    let _ = std::fs::remove_file(old);
                }
            }
        }
        Ok(path)
    }

    /// A GIF found by a search, made ready to send from a WhatsApp account: its file put where files to send wait,
    /// as an upload would put it. Answers the upload's name.
    pub(super) async fn gif_upload(&self, id: &str, pick: &GifPick) -> Result<String> {
        let from = match (&pick.doc, &pick.src) {
            (Some(doc), _) => self.sticker_file(pick.via.as_deref().unwrap_or(id), doc).await?.0,
            (None, Some(src)) => self.tenor_file(pick.via.as_deref().unwrap_or(id), src).await?,
            (None, None) => return Err(Error::Invalid("No GIF was chosen.".into())),
        };
        let bytes = tokio::fs::read(&from).await?;
        self.upload(id, &bytes).await
    }

    /// Telegram's sticker store: the sets it features, or those a search finds, each with a few of its stickers and
    /// whether the person has it.
    pub async fn sticker_store(&self, id: &str, q: &str, emoji: bool) -> Result<Value> {
        if self.get(id)?.service != "telegram" {
            return Err(Error::Invalid("The sticker store here is Telegram's.".into()));
        }
        let answer = self.ask(id, json!({ "do": "sticker_store", "q": q, "emoji": emoji }), Duration::from_secs(30)).await?;
        let doc = |s: &Value| json!({ "doc": s["id"], "emoji": s["emoji"], "format": s["format"] });
        let sets: Vec<Value> = answer["sets"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| json!({ "id": s["id"], "hash": s["hash"], "title": s["title"], "count": s["count"], "installed": s["installed"], "covers": s["covers"].as_array().into_iter().flatten().map(doc).collect::<Vec<_>>() }))
            .collect();
        Ok(json!({ "sets": sets }))
    }

    /// A Telegram sticker set added to the person's stickers (on all their devices), or taken away.
    pub async fn sticker_set_add(&self, id: &str, set: &str, hash: &str, on: bool) -> Result<()> {
        if self.get(id)?.service != "telegram" {
            return Err(Error::Invalid("The sticker store here is Telegram's.".into()));
        }
        self.ask(id, json!({ "do": "sticker_set_add", "set": set, "hash": hash, "on": on }), Duration::from_secs(30)).await?;
        self.events.append("linked.sticker_set", Some(id), json!({ "added": on }))?;
        Ok(())
    }
}
