//! A file watched as it comes (DECISIONS G30): a video plays, and a voice message, a song or a document opens,
//! while it is still being fetched, as the services' own apps do.
//!
//! The first time a big file is asked for, it is fetched once into `<file>.part` beside where it is kept, and
//! everyone who asks for it meanwhile reads that part as it grows, waiting where it has not come yet. Telegram's is
//! fetched by the core itself, several chunks at once and in order (`tg::fetch`); WhatsApp's helper decrypts it
//! into the part as it downloads. Once whole it is kept (`linked_messages.file`) and served from disk, with ranges.
//! A jump far ahead in a Telegram video (the player wanting the end of a file, or the person moving through it) is
//! fetched from there at once, beside the part, and not kept.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{mpsc, watch};

use super::more::{ext_of, mime_of, safe};
use super::{Linked, Order};
use crate::{Error, Result};

/// How far a file being fetched has come.
#[derive(Clone, Debug, PartialEq)]
pub enum Grow {
    At(u64),
    Done,
    Failed(String),
}

/// A file being fetched, as those who read it see it.
pub struct Growing {
    pub service: String,
    /// Where it is written as it comes, and where it is kept once whole.
    pub part: PathBuf,
    pub kept: PathBuf,
    pub size: u64,
    pub mime: String,
    pub name: String,
    pub have: watch::Receiver<Grow>,
}

/// What a message's file is served from.
pub enum Served {
    /// Kept whole.
    Kept { path: PathBuf, mime: String, name: String },
    /// Being fetched.
    Growing(Arc<Growing>),
}

/// Below this, a file is fetched whole before it is served: a photo, a sticker, a short voice message.
const SMALL: u64 = 1024 * 1024;
/// How far beyond what has come a Telegram file is read from its own place, instead of waiting.
pub const AHEAD: u64 = 3 * 1024 * 1024;

impl Linked {
    /// A message's file to serve: kept, or fetched now and served as it comes.
    pub async fn serve(self: &Arc<Self>, id: &str, chat: &str, msg: &str) -> Result<Served> {
        let line = self.one(id, chat, msg)?;
        let media = line.media.clone().ok_or_else(|| Error::NotFound("This message carries no file.".into()))?;
        let size = media["size"].as_u64().unwrap_or(0);
        let kind = media["kind"].as_str().unwrap_or_default();
        let service = self.get(id)?.service;
        let streamed = size >= SMALL && matches!(kind, "video" | "gif" | "audio" | "voice" | "document") && matches!(service.as_str(), "telegram" | "whatsapp");
        if !streamed || (service == "whatsapp" && line.raw.is_none()) {
            let (path, mime, name) = self.file(id, chat, msg).await?;
            return Ok(Served::Kept { path, mime, name });
        }
        let mime = mime_of(&media);
        let name = media["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("{kind}-{}.{}", safe(msg), ext_of(&mime)));
        let dir = self.folder(id).join("media");
        let kept: Option<String> = self.db.with(|c| c.query_row("SELECT file FROM linked_messages WHERE account = ?1 AND chat = ?2 AND id = ?3", [id, chat, msg], |r| r.get(0)))?;
        if let Some(kept) = kept.map(|k| dir.join(k)).filter(|p| p.is_file()) {
            return Ok(Served::Kept { path: kept, mime, name });
        }
        let key = format!("{id}/{chat}/{msg}");
        let mut fetching = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(g) = fetching.get(&key).filter(|g| !matches!(*g.have.borrow(), Grow::Failed(_))) {
            return Ok(Served::Growing(g.clone()));
        }
        std::fs::create_dir_all(&dir)?;
        let file = format!("{}.{}", safe(msg), ext_of(&mime));
        let (tx, have) = watch::channel(Grow::At(0));
        let g = Arc::new(Growing { service: service.clone(), part: dir.join(format!("{file}.part")), kept: dir.join(&file), size, mime, name, have });
        fetching.insert(key.clone(), g.clone());
        drop(fetching);
        let me = self.clone();
        let (id, chat, msg, part, whole) = (id.to_string(), chat.to_string(), msg.to_string(), g.part.clone(), g.kept.clone());
        tokio::spawn(async move {
            let went = if service == "telegram" { me.fetch_telegram(&id, &chat, &msg, &part, &tx).await } else { me.fetch_whatsapp(&id, &chat, &msg, &part, &tx).await };
            let kept = went.and_then(|()| {
                std::fs::rename(&part, &whole)?;
                me.db.with(|c| c.execute("UPDATE linked_messages SET file = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3", rusqlite::params![id, chat, msg, file]))?;
                Ok(())
            });
            let _ = tx.send(match kept {
                Ok(()) => Grow::Done,
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    Grow::Failed(e.to_string())
                }
            });
            me.fetching.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        });
        Ok(Served::Growing(g))
    }

    /// A Telegram file's chunks from a byte on, as they come.
    pub async fn fetch_from(&self, id: &str, chat: &str, msg: &str, from: u64) -> Result<mpsc::Receiver<Result<Vec<u8>>>> {
        let orders = self.lock().orders.get(id).cloned().ok_or_else(|| Error::Invalid("The account is not connected now.".into()))?;
        let (chunks, rx) = mpsc::channel(8);
        orders.send(Order::Fetch { what: json!({ "chat": chat, "id": msg, "from": from }), chunks }).await.map_err(|_| Error::Invalid("The account is not connected now.".into()))?;
        Ok(rx)
    }

    async fn fetch_telegram(&self, id: &str, chat: &str, msg: &str, part: &std::path::Path, tx: &watch::Sender<Grow>) -> Result<()> {
        let mut rx = self.fetch_from(id, chat, msg, 0).await?;
        let mut out = tokio::fs::File::create(part).await?;
        let mut at = 0u64;
        while let Some(chunk) = tokio::time::timeout(Duration::from_secs(90), rx.recv()).await.map_err(|_| Error::Net("Telegram stopped sending the file.".into()))? {
            let chunk = chunk?;
            out.write_all(&chunk).await?;
            out.flush().await?;
            at += chunk.len() as u64;
            let _ = tx.send(Grow::At(at));
        }
        if at == 0 {
            return Err(Error::Net("Telegram sent nothing of the file.".into()));
        }
        Ok(())
    }

    /// WhatsApp's helper writes the file as it decrypts it; how far it got is read off the part's length.
    async fn fetch_whatsapp(&self, id: &str, chat: &str, msg: &str, part: &std::path::Path, tx: &watch::Sender<Grow>) -> Result<()> {
        let line = self.one(id, chat, msg)?;
        let asked = self.ask(id, json!({ "do": "download", "raw": line.raw, "path": part, "chat": chat, "id": msg, "from_id": line.from_id, "mine": line.mine }), Duration::from_secs(600));
        tokio::pin!(asked);
        loop {
            tokio::select! {
                went = &mut asked => return went.map(|_| ()),
                _ = tokio::time::sleep(Duration::from_millis(200)) => {
                    if let Ok(m) = tokio::fs::metadata(part).await {
                        let _ = tx.send(Grow::At(m.len()));
                    }
                }
            }
        }
    }
}

/// Reads a file being fetched from `start` to `end`, waiting where it has not come yet.
pub fn growing_body(g: Arc<Growing>, start: u64, end: u64) -> impl futures_util::Stream<Item = std::io::Result<Vec<u8>>> + Send + 'static {
    struct State {
        g: Arc<Growing>,
        rx: watch::Receiver<Grow>,
        file: Option<tokio::fs::File>,
        pos: u64,
        end: u64,
    }
    let rx = g.have.clone();
    futures_util::stream::unfold(State { g, rx, file: None, pos: start, end }, |mut st| async move {
        loop {
            if st.pos >= st.end {
                return None;
            }
            let now = st.rx.borrow().clone();
            let have = match now {
                Grow::At(n) => n,
                Grow::Done => st.g.size,
                Grow::Failed(e) => {
                    st.end = st.pos;
                    return Some((Err(std::io::Error::other(e)), st));
                }
            };
            if st.pos < have {
                if st.file.is_none() {
                    // The part, or the kept file once it was renamed.
                    let opened = match tokio::fs::File::open(&st.g.part).await {
                        Ok(f) => Ok(f),
                        Err(_) => tokio::fs::File::open(&st.g.kept).await,
                    };
                    match opened {
                        Ok(mut f) => {
                            if let Err(e) = f.seek(std::io::SeekFrom::Start(st.pos)).await {
                                st.end = st.pos;
                                return Some((Err(e), st));
                            }
                            st.file = Some(f);
                        }
                        Err(e) => {
                            st.end = st.pos;
                            return Some((Err(e), st));
                        }
                    }
                }
                let want = (have - st.pos).min(st.end - st.pos).min(256 * 1024) as usize;
                let mut buf = vec![0u8; want];
                let read = match st.file.as_mut() {
                    Some(f) => f.read(&mut buf).await,
                    None => Ok(0),
                };
                match read {
                    Ok(0) => tokio::time::sleep(Duration::from_millis(40)).await,
                    Ok(n) => {
                        buf.truncate(n);
                        st.pos += n as u64;
                        return Some((Ok(buf), st));
                    }
                    Err(e) => {
                        st.end = st.pos;
                        return Some((Err(e), st));
                    }
                }
                continue;
            }
            let gone = st.rx.changed().await.is_err();
            let done = matches!(*st.rx.borrow(), Grow::Done);
            if gone && !done {
                st.end = st.pos;
                return Some((Err(std::io::Error::other("the file stopped coming")), st));
            }
        }
    })
}

/// Chunks as they come, the first `length` bytes of them.
pub fn limited(rx: mpsc::Receiver<Result<Vec<u8>>>, length: u64) -> impl futures_util::Stream<Item = std::io::Result<Vec<u8>>> + Send + 'static {
    futures_util::stream::unfold((rx, length), |(mut rx, left)| async move {
        if left == 0 {
            return None;
        }
        match rx.recv().await? {
            Ok(mut chunk) => {
                chunk.truncate(left.min(chunk.len() as u64) as usize);
                let left = left - chunk.len() as u64;
                Some((Ok(chunk), (rx, left)))
            }
            Err(e) => Some((Err(std::io::Error::other(e.to_string())), (rx, 0))),
        }
    })
}
