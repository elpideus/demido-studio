//! Discord as the person (DECISIONS G18, G36; research note 37): the account's own token, on the same REST API
//! and Gateway a bot uses (`bots::discord`), without `Bot ` before it. Discord forbids this ("self-bots"); the
//! person linked it after a warning that says so (G2).
//!
//! What is used (Read (unofficial): discord-userdoccers): `GET /users/@me` (who the token is), a channel's
//! messages (its newest, older ones, one, its pins), sending (words, a reply, a file, a voice message),
//! changing and deleting one's own, reactions, marking a channel read (`…/ack`), typing, a person's picture
//! and profile; and the Gateway's Identify with no capabilities asked, so that READY gives the direct messages
//! with their people and the servers with their channels, and then each new, changed and deleted message,
//! reactions, typing, presence, and a channel read on another of the person's devices (`MESSAGE_ACK`).

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::{Heard, Line, NewChat, Order};
use crate::{Error, Result};

pub const GATEWAY: &str = "wss://gateway.discord.gg/?v=10&encoding=json";

/// Discord's message flag for a voice message.
const VOICE_MESSAGE: u64 = 1 << 13;
/// Discord's message types that say something happened (someone joined, a call, a pin), not a message.
const SAID_BY_DISCORD: &[u64] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 18, 21, 22, 24, 36, 37, 38, 39, 44, 46];

fn said(e: reqwest::Error) -> Error {
    Error::Net(format!("Discord could not be reached ({}).", e.without_url()))
}

fn http() -> reqwest::Client {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(120)).build().expect("a client can be made")
}

/// A person's name as Discord shows it: their display name, or their username.
pub(crate) fn name_of(user: &Value) -> String {
    user["global_name"].as_str().filter(|s| !s.is_empty()).or_else(|| user["username"].as_str()).unwrap_or("someone").to_string()
}

/// A piece of an address, its bytes escaped (an emoji, `name:id`).
fn in_path(piece: &str) -> String {
    url::form_urlencoded::byte_serialize(piece.as_bytes()).collect()
}

/// An emoji as Demido keeps a reaction: the character, or `:name:` for a server's own.
fn emoji_of(e: &Value) -> String {
    match (e["id"].as_str(), e["name"].as_str()) {
        (Some(_), Some(name)) => format!(":{name}:"),
        (_, Some(name)) => name.to_string(),
        _ => String::new(),
    }
}

/// Discord's waveform (up to 256 values from 0 to 255) as the window draws one (0 to 100), and back.
fn waveform_out(b64: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(bytes.iter().map(|b| ((u16::from(*b) * 100) / 255) as u8).collect::<Vec<_>>()))
}
fn waveform_in(b64: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(bytes.iter().take(256).map(|b| ((u16::from((*b).min(100)) * 255) / 100) as u8).collect::<Vec<_>>()))
}

/// What a message carries, as the window shows it: its first file (a picture, a GIF, a video, a voice message,
/// a sound, a document), else its sticker, else a GIF a link turned into.
fn media_of(m: &Value) -> Option<Value> {
    if let Some(a) = m["attachments"].as_array().and_then(|a| a.first()) {
        let mime = a["content_type"].as_str().unwrap_or("application/octet-stream");
        let voice = m["flags"].as_u64().unwrap_or(0) & VOICE_MESSAGE != 0;
        let kind = if voice {
            "voice"
        } else if mime == "image/gif" {
            "gif"
        } else if mime.starts_with("image/") {
            "image"
        } else if mime.starts_with("video/") {
            "video"
        } else if mime.starts_with("audio/") {
            "audio"
        } else {
            "document"
        };
        let mut media = json!({ "kind": kind, "mime": mime, "size": a["size"], "name": a["filename"], "width": a["width"], "height": a["height"] });
        if let Some(s) = a["duration_secs"].as_f64() {
            media["seconds"] = json!(s.round() as u64);
        }
        if let Some(w) = a["waveform"].as_str().and_then(waveform_out) {
            media["waveform"] = json!(w);
        }
        // Pictures and videos have a smaller one Discord's own proxy makes: fetched as the bubble's thumbnail.
        if matches!(kind, "image" | "gif" | "video") {
            media["preview"] = json!("discord");
        }
        return Some(media);
    }
    if let Some(s) = m["sticker_items"].as_array().and_then(|s| s.first()) {
        // 1 PNG, 2 APNG, 4 GIF are pictures; 3 is Lottie, which Discord draws itself: named only.
        let format = s["format_type"].as_u64().unwrap_or(1);
        if format != 3 {
            return Some(json!({ "kind": "sticker", "format": if format == 4 { "gif" } else { "png" }, "emoji": s["name"], "preview": "discord" }));
        }
    }
    let gif = m["embeds"].as_array().into_iter().flatten().find(|e| e["type"] == "gifv");
    gif.map(|e| json!({ "kind": "gif", "mime": "video/mp4", "width": e["video"]["width"], "height": e["video"]["height"], "preview": "discord" }))
}

/// A link's preview, as the window shows one.
fn link_of(m: &Value) -> Option<Value> {
    let e = m["embeds"].as_array()?.iter().find(|e| e["url"].is_string() && matches!(e["type"].as_str(), Some("link" | "article" | "video" | "rich")))?;
    Some(json!({ "url": e["url"], "site": e["provider"]["name"], "title": e["title"], "description": e["description"] }))
}

/// A message as Discord gives it, as a line Demido keeps: its words, what it carries, the message it answers,
/// its reactions (Discord counts them; who reacted is known for the person's own), whether it was changed.
/// Further files of the same message are named after its words.
pub(crate) fn line_of(m: &Value, me: &str) -> Line {
    let author = &m["author"];
    let from_id = author["id"].as_str().unwrap_or_default().to_string();
    let mut text = m["content"].as_str().unwrap_or_default().to_string();
    let more: Vec<&str> = m["attachments"].as_array().into_iter().flatten().skip(1).filter_map(|f| f["filename"].as_str()).collect();
    if !more.is_empty() {
        text.push_str(&format!("{}[and {}: {}]", if text.is_empty() { "" } else { "\n" }, if more.len() == 1 { "a file" } else { "files" }, more.join(", ")));
    }
    let lottie = m["sticker_items"].as_array().and_then(|s| s.first()).filter(|s| s["format_type"].as_u64() == Some(3));
    if let Some(s) = lottie {
        text = format!("[a sticker: {}]", s["name"].as_str().unwrap_or(""));
    }
    let at = m["timestamp"].as_str().and_then(|t| t.parse::<jiff::Timestamp>().ok()).map_or_else(crate::now_ms, |t| t.as_millisecond());
    let quote = m["referenced_message"]
        .as_object()
        .map(|q| json!({ "id": q.get("id"), "from_id": q.get("author").and_then(|a| a.get("id")), "from_name": q.get("author").map(name_of), "text": q.get("content") }));
    let reactions: Vec<Value> = m["reactions"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| {
            let (emoji, count, mine) = (emoji_of(&r["emoji"]), r["count"].as_u64().unwrap_or(0), r["me"] == true);
            let mut each = Vec::new();
            if mine {
                each.push(json!({ "from_id": me, "from_name": "", "mine": true, "emoji": emoji }));
            }
            for _ in 0..count.saturating_sub(u64::from(mine)).min(50) {
                each.push(json!({ "from_id": "", "from_name": "", "mine": false, "emoji": emoji }));
            }
            each
        })
        .collect();
    let service = m["type"].as_u64().is_some_and(|t| SAID_BY_DISCORD.contains(&t));
    let mut extra = serde_json::Map::new();
    if let Some(link) = link_of(m) {
        extra.insert("link".into(), link);
    }
    if service {
        extra.insert("service".into(), json!(true));
        if text.is_empty() {
            text = match m["type"].as_u64() {
                Some(7) => format!("{} joined", name_of(author)),
                Some(6) => format!("{} pinned a message", name_of(author)),
                Some(3) => format!("{} started a call", name_of(author)),
                _ => "Something happened in the channel".into(),
            };
        }
    }
    let mentions: Vec<&str> = m["mentions"].as_array().into_iter().flatten().filter_map(|u| u["id"].as_str()).collect();
    if !mentions.is_empty() {
        extra.insert("mentions".into(), json!(mentions));
    }
    Line {
        chat: m["channel_id"].as_str().unwrap_or_default().into(),
        id: m["id"].as_str().unwrap_or_default().into(),
        mine: from_id == me,
        from_name: name_of(author),
        from_id,
        text,
        at,
        media: media_of(m),
        quote,
        reactions,
        edited: m["edited_timestamp"].as_str().is_some(),
        pinned: m["pinned"] == true,
        extra: (!extra.is_empty()).then_some(Value::Object(extra)),
        raw: Some(m.to_string()),
        ..Line::default()
    }
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Client {
    pub fn new(api: &str, token: &str) -> Self {
        Self { http: http(), base: api.trim_end_matches('/').to_string(), token: token.trim().to_string() }
    }

    async fn ask(&self, request: reqwest::RequestBuilder) -> Result<Value> {
        let got = request.header("authorization", &self.token).send().await.map_err(said)?;
        let status = got.status();
        if status == 401 {
            return Err(Error::Invalid(
                "Discord says this token is not valid any more (401): it changes when the password does, or when the account signs out everywhere. Link the account again.".into(),
            ));
        }
        if status == 429 {
            let wait: Value = got.json().await.unwrap_or(Value::Null);
            tokio::time::sleep(Duration::from_secs_f64(wait["retry_after"].as_f64().unwrap_or(2.0).min(60.0))).await;
            return Err(Error::Net("Discord says this is too fast (429). Try again in a moment.".into()));
        }
        // Some answers have no body (a reaction, a pin, a deletion): 204.
        if status == 204 {
            return Ok(Value::Null);
        }
        let body: Value = got.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(Error::Net(format!("Discord said no ({status}): {}", body["message"].as_str().unwrap_or("no reason given"))));
        }
        Ok(body)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Who the token is: its id, the name Discord shows, its username. A bot's token is refused: bots are added
    /// as bots (G12), where Discord allows them.
    pub async fn me(&self) -> Result<(String, String, String)> {
        let me = self.ask(self.http.get(self.url("/users/@me"))).await?;
        if me["bot"] == true {
            return Err(Error::Invalid("That token is a bot's. Add it under Bots, where Discord allows it.".into()));
        }
        Ok((me["id"].as_str().unwrap_or_default().into(), name_of(&me), me["username"].as_str().unwrap_or_default().into()))
    }

    /// The newest messages of a chat, the oldest first; or the 50 before one.
    pub async fn history(&self, channel: &str, me: &str) -> Result<Vec<Line>> {
        self.page(channel, None, me).await
    }

    async fn page(&self, channel: &str, before: Option<&str>, me: &str) -> Result<Vec<Line>> {
        let before = before.map(|b| format!("&before={b}")).unwrap_or_default();
        let got = self.ask(self.http.get(self.url(&format!("/channels/{channel}/messages?limit=50{before}")))).await?;
        let mut lines: Vec<Line> = got.as_array().into_iter().flatten().map(|m| line_of(m, me)).collect();
        lines.sort_by_key(|l| l.at);
        Ok(lines)
    }

    /// Sends a message as the person, mentioning nobody it does not name.
    pub async fn send(&self, channel: &str, text: &str, me: &str) -> Result<Line> {
        let sent = self.ask(self.http.post(self.url(&format!("/channels/{channel}/messages"))).json(&json!({ "content": text, "allowed_mentions": { "parse": [] } }))).await?;
        Ok(line_of(&sent, me))
    }

    /// Sends what the window sends: words, as a reply to a message, with a file, or a voice message (which
    /// Discord takes with no words).
    async fn send_full(&self, what: &Value, me: &str) -> Result<Line> {
        let channel = what["chat"].as_str().unwrap_or_default();
        let mut body = json!({ "content": what["text"].as_str().unwrap_or_default(), "allowed_mentions": { "parse": [], "replied_user": true } });
        if let Some(q) = what["quote"]["id"].as_str() {
            body["message_reference"] = json!({ "message_id": q, "fail_if_not_exists": false });
        }
        let url = self.url(&format!("/channels/{channel}/messages"));
        let Some(file) = what["file"].as_object() else {
            return Ok(line_of(&self.ask(self.http.post(&url).json(&body)).await?, me));
        };
        let path = file.get("path").and_then(Value::as_str).ok_or_else(|| Error::Invalid("no file".into()))?;
        let bytes = tokio::fs::read(path).await?;
        let mime = file.get("mime").and_then(Value::as_str).unwrap_or("application/octet-stream").split(';').next().unwrap_or_default().to_string();
        let voice = file.get("kind").and_then(Value::as_str) == Some("voice");
        let name = if voice { "voice-message.ogg".to_string() } else { file.get("name").and_then(Value::as_str).unwrap_or("file").to_string() };
        let mut attachment = json!({ "id": 0, "filename": name });
        if voice {
            body["content"] = json!("");
            body["flags"] = json!(VOICE_MESSAGE);
            attachment["duration_secs"] = json!(file.get("seconds").and_then(Value::as_f64).unwrap_or(1.0));
            attachment["waveform"] = json!(file.get("waveform").and_then(Value::as_str).and_then(waveform_in).unwrap_or_default());
        }
        body["attachments"] = json!([attachment]);
        let form = reqwest::multipart::Form::new()
            .text("payload_json", body.to_string())
            .part("files[0]", reqwest::multipart::Part::bytes(bytes).file_name(name).mime_str(if voice { "audio/ogg" } else { &mime }).map_err(said)?);
        Ok(line_of(&self.ask(self.http.post(&url).multipart(form)).await?, me))
    }

    /// One message, as Discord has it now.
    async fn message(&self, channel: &str, id: &str) -> Result<Value> {
        self.ask(self.http.get(self.url(&format!("/channels/{channel}/messages/{id}")))).await
    }

    /// The person's reaction to a message: one, as Demido shows it (the earlier one goes); empty takes it away.
    async fn react(&self, channel: &str, id: &str, emoji: &str) -> Result<()> {
        let now = self.message(channel, id).await?;
        for r in now["reactions"].as_array().into_iter().flatten().filter(|r| r["me"] == true) {
            let e = &r["emoji"];
            let named = match (e["id"].as_str(), e["name"].as_str()) {
                (Some(i), Some(n)) => format!("{n}:{i}"),
                (_, Some(n)) => n.to_string(),
                _ => continue,
            };
            if emoji_of(e) != emoji {
                self.ask(self.http.delete(self.url(&format!("/channels/{channel}/messages/{id}/reactions/{}/@me", in_path(&named))))).await?;
            }
        }
        if !emoji.is_empty() {
            self.ask(self.http.put(self.url(&format!("/channels/{channel}/messages/{id}/reactions/{}/@me", in_path(emoji))))).await?;
        }
        Ok(())
    }

    /// A file at Discord's CDN, written where it is to be kept. Its address is signed by Discord; no token goes.
    async fn fetch_to(&self, url: &str, path: &str) -> Result<String> {
        let got = self.http.get(url).send().await.map_err(said)?.error_for_status().map_err(said)?;
        let mime = got.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
        let bytes = got.bytes().await.map_err(said)?;
        if let Some(parent) = std::path::Path::new(path).parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(path, &bytes).await?;
        Ok(mime)
    }

    /// The user behind a chat: the person of a direct message, or the id itself when it is a user's.
    async fn person_of(&self, id: &str) -> Result<Value> {
        if let Ok(channel) = self.ask(self.http.get(self.url(&format!("/channels/{id}")))).await
            && let Some(user) = channel["recipients"].as_array().filter(|_| channel["type"].as_u64() == Some(1)).and_then(|r| r.first())
        {
            return Ok(user.clone());
        }
        self.ask(self.http.get(self.url(&format!("/users/{id}")))).await
    }
}

/// A line as an answer to the core, with the message as Discord gave it (which the window is never given): what
/// its file is fetched by later.
fn out(line: &Line) -> Value {
    let mut v = super::more::line_json(line);
    v["raw"] = json!(line.raw);
    v
}

/// What the window asks of the account, done by REST.
async fn answer(client: &Client, shared: &super::members::Shared, me: &str, what: &Value) -> Result<Value> {
    let text = |k: &str| what[k].as_str().unwrap_or_default().to_string();
    let (chat, id) = (text("chat"), text("id"));
    let raw = || what["raw"].as_str().and_then(|r| serde_json::from_str::<Value>(r).ok()).ok_or_else(|| Error::NotFound("Demido kept no way to fetch this file.".into()));
    match what["do"].as_str().unwrap_or_default() {
        "send" => Ok(json!({ "line": out(&client.send_full(what, me).await?) })),
        "download" => {
            let m = raw()?;
            let url = m["attachments"][0]["url"].as_str().or_else(|| m["embeds"].as_array().and_then(|e| e.iter().find(|e| e["type"] == "gifv")).and_then(|e| e["video"]["url"].as_str()));
            let url = match (url, m["sticker_items"][0]["id"].as_str()) {
                (Some(u), _) => u.to_string(),
                (None, Some(s)) => format!("https://media.discordapp.net/stickers/{s}.{}", if m["sticker_items"][0]["format_type"].as_u64() == Some(4) { "gif" } else { "png" }),
                _ => return Err(Error::NotFound("This message carries no file.".into())),
            };
            Ok(json!({ "mime": client.fetch_to(&url, &text("path")).await? }))
        }
        // A smaller one, made by Discord's own proxy: a picture's, or a video's first frame.
        "thumb" => {
            let m = raw()?;
            let a = &m["attachments"][0];
            let proxy = a["proxy_url"].as_str().or_else(|| m["embeds"].as_array().and_then(|e| e.iter().find(|e| e["type"] == "gifv")).and_then(|e| e["thumbnail"]["proxy_url"].as_str()));
            let url = match (proxy, m["sticker_items"][0]["id"].as_str()) {
                (Some(p), _) => format!("{p}{}format=jpeg&width=480&height=480", if p.contains('?') { "&" } else { "?" }),
                (None, Some(s)) => format!("https://media.discordapp.net/stickers/{s}.png?size=160"),
                _ => return Err(Error::NotFound("nothing to show".into())),
            };
            Ok(json!({ "mime": client.fetch_to(&url, &text("path")).await? }))
        }
        "react" => client.react(&chat, &id, &text("emoji")).await.map(|_| json!({})),
        "edit" => {
            client.ask(client.http.patch(client.url(&format!("/channels/{chat}/messages/{id}"))).json(&json!({ "content": text("text") }))).await.map(|m| json!({ "line": out(&line_of(&m, me)) }))
        }
        "delete" => client.ask(client.http.delete(client.url(&format!("/channels/{chat}/messages/{id}")))).await.map(|_| json!({})),
        // Read up to the newest: on the person's other devices too, as Discord's own app does.
        "read" => client.ask(client.http.post(client.url(&format!("/channels/{chat}/messages/{id}/ack"))).json(&json!({ "token": null }))).await.map(|_| json!({})),
        "typing" if what["state"] == "typing" => client.ask(client.http.post(client.url(&format!("/channels/{chat}/typing")))).await.map(|_| json!({})),
        "typing" => Ok(json!({})),
        "older" => Ok(json!({ "lines": client.page(&chat, Some(&id), me).await?.iter().map(out).collect::<Vec<_>>() })),
        // GIFs as Discord's own app searches them (Tenor's, through Discord; DECISIONS G40), or what is trending
        // when nothing is searched. Each is sent as its link, which Discord shows as the GIF.
        "gif_search" => {
            let q = what["q"].as_str().unwrap_or_default().trim();
            let path = if q.is_empty() {
                "/gifs/trending-gifs?media_format=mp4&limit=50".to_string()
            } else {
                format!("/gifs/search?q={}&media_format=mp4&limit=50", url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>())
            };
            let got = client.ask(client.http.get(client.url(&path))).await?;
            let gifs: Vec<Value> =
                got.as_array().into_iter().flatten().filter_map(|g| Some(json!({ "src": g["src"].as_str()?, "url": g["url"].as_str()?, "width": g["width"], "height": g["height"] }))).collect();
            Ok(json!({ "gifs": gifs }))
        }
        "pin" => {
            let url = client.url(&format!("/channels/{chat}/pins/{id}"));
            client.ask(if what["pinned"] == true { client.http.put(url) } else { client.http.delete(url) }).await.map(|_| json!({}))
        }
        "pinned" => {
            let got = client.ask(client.http.get(client.url(&format!("/channels/{chat}/pins")))).await?;
            Ok(json!({ "lines": got.as_array().into_iter().flatten().map(|m| out(&line_of(m, me))).collect::<Vec<_>>() }))
        }
        // A person's picture (or a group's), written where it is kept.
        "picture" => {
            let path = text("path");
            if let Ok(channel) = client.ask(client.http.get(client.url(&format!("/channels/{id}")))).await
                && channel["type"].as_u64() == Some(3)
            {
                let Some(icon) = channel["icon"].as_str() else { return Ok(json!({})) };
                client.fetch_to(&format!("https://cdn.discordapp.com/channel-icons/{id}/{icon}.png?size=128"), &path).await?;
                return Ok(json!({ "saved": true }));
            }
            let user = client.person_of(&id).await?;
            let (Some(uid), Some(avatar)) = (user["id"].as_str(), user["avatar"].as_str()) else { return Ok(json!({})) };
            client.fetch_to(&format!("https://cdn.discordapp.com/avatars/{uid}/{avatar}.png?size=128"), &path).await?;
            Ok(json!({ "saved": true }))
        }
        "info" => {
            let user = client.person_of(&id).await?;
            let uid = user["id"].as_str().unwrap_or_default().to_string();
            let profile = client.ask(client.http.get(client.url(&format!("/users/{uid}/profile")))).await.unwrap_or(Value::Null);
            Ok(json!({ "name": name_of(&user), "username": user["username"], "about": profile["user_profile"]["bio"].as_str().or(profile["user"]["bio"].as_str()) }))
        }
        // A server's member list, as Discord documents it for a person's account (G48).
        "members" => shared.members(&chat, me, what["q"].as_str().unwrap_or_default(), what["after"].as_str()).await,
        // A direct message with someone, opened (or the one there is): Discord's own `POST /users/@me/channels`.
        "open_direct" => {
            let c = client.ask(client.http.post(client.url("/users/@me/channels")).json(&json!({ "recipients": [id] }))).await?;
            let chat = chats_of(&json!({ "private_channels": [c] })).into_iter().next().ok_or_else(|| Error::Net("Discord opened no chat.".into()))?;
            Ok(json!({ "chat": { "id": chat.id, "name": chat.name, "kind": chat.kind } }))
        }
        other => Err(Error::Invalid(format!("Not done for Discord: \"{other}\"."))),
    }
}

/// The chats READY gives: direct messages and groups with their people, and each server's text channels. Both
/// shapes are read: people on the chat (`recipients`) or by their ids beside a list of `users`.
pub(crate) fn chats_of(ready: &Value) -> Vec<NewChat> {
    let users: HashMap<&str, String> = ready["users"].as_array().into_iter().flatten().filter_map(|u| Some((u["id"].as_str()?, name_of(u)))).collect();
    let mut out = Vec::new();
    for c in ready["private_channels"].as_array().into_iter().flatten() {
        let Some(id) = c["id"].as_str() else { continue };
        let people: Vec<String> = match c["recipients"].as_array() {
            Some(r) => r.iter().map(name_of).collect(),
            None => c["recipient_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|i| users.get(i).cloned().unwrap_or_else(|| i.to_string())).collect(),
        };
        let named = c["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string);
        let group = c["type"].as_u64() == Some(3);
        out.push(NewChat { id: id.into(), name: named.unwrap_or_else(|| people.join(", ")), kind: if group { "group" } else { "direct" }.into(), ..NewChat::default() });
    }
    for g in ready["guilds"].as_array().into_iter().flatten() {
        let place = g["name"].as_str().or_else(|| g.pointer("/properties/name").and_then(Value::as_str)).unwrap_or("A server").to_string();
        // Text and announcement channels; voice and stage channels too (G37), with who is in each now. Their own
        // chat is a channel's like any other.
        let mut channels: Vec<&Value> = g["channels"].as_array().into_iter().flatten().filter(|c| matches!(c["type"].as_u64(), Some(0 | 5 | 2 | 13))).collect();
        channels.sort_by_key(|c| (matches!(c["type"].as_u64(), Some(2 | 13)), c["position"].as_i64().unwrap_or(0)));
        let in_voice = voice_of(g, &users);
        for c in channels {
            let Some(id) = c["id"].as_str() else { continue };
            let name = c["name"].as_str().unwrap_or("channel");
            if matches!(c["type"].as_u64(), Some(2 | 13)) {
                let here: Vec<Value> = in_voice.iter().filter(|(_, (channel, _))| channel == id).map(|(who, (_, name))| json!({ "id": who, "name": name })).collect();
                out.push(NewChat { id: id.into(), name: name.into(), kind: "voice".into(), place: Some(place.clone()), members: Some(json!(here)), ..NewChat::default() });
            } else {
                out.push(NewChat { id: id.into(), name: format!("#{name}"), kind: "channel".into(), place: Some(place.clone()), ..NewChat::default() });
            }
        }
    }
    out
}

/// Who is in a server's voice channels now, as READY gives it: each person's channel and name.
fn voice_of(guild: &Value, users: &HashMap<&str, String>) -> HashMap<String, (String, String)> {
    let members: HashMap<&str, String> = guild["members"].as_array().into_iter().flatten().filter_map(|m| Some((m["user"]["id"].as_str()?, name_of(&m["user"])))).collect();
    guild["voice_states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let (who, channel) = (v["user_id"].as_str()?, v["channel_id"].as_str()?);
            let name =
                v["member"]["user"].as_object().map(|_| name_of(&v["member"]["user"])).or_else(|| members.get(who).cloned()).or_else(|| users.get(who).cloned()).unwrap_or_else(|| who.to_string());
            Some((who.to_string(), (channel.to_string(), name)))
        })
        .collect()
}

/// The person's account on Discord: what the Gateway tells, kept, and the window's orders, done by REST beside it
/// (each on its own, so a slow one keeps nothing waiting: G32).
pub async fn run(gateway: String, api: String, token: String, me: String, to: mpsc::Sender<Heard>, mut orders: mpsc::Receiver<Order>) -> Result<()> {
    let client = Client::new(&api, &token);
    let (shared, ops) = super::members::Shared::new();
    let listening = tokio::spawn(listen(gateway, client.clone(), shared.clone(), ops, token, me.clone(), to));
    while let Some(order) = orders.recv().await {
        let (client, me, shared) = (client.clone(), me.clone(), shared.clone());
        match order {
            Order::Ask { what, done } => {
                tokio::spawn(async move {
                    let _ = done.send(answer(&client, &shared, &me, &what).await);
                });
            }
            Order::Send { chat, text, done } => {
                tokio::spawn(async move {
                    let _ = done.send(client.send(&chat, &text, &me).await);
                });
            }
            Order::History { chat, done } => {
                tokio::spawn(async move {
                    let _ = done.send(client.history(&chat, &me).await);
                });
            }
            Order::Fetch { chunks, .. } => {
                let _ = chunks.send(Err(Error::Invalid("Discord's files are fetched whole.".into()))).await;
            }
            Order::Tell { .. } => {}
            Order::SignOut { done } => {
                let _ = done.send(());
                break;
            }
        }
    }
    listening.abort();
    Ok(())
}

/// A message's reactions changed: they are read again, once things are quiet for it, and told whole.
fn reread_reactions(client: &Client, me: &str, to: &mpsc::Sender<Heard>, chat: String, id: String) {
    let (client, me, to) = (client.clone(), me.to_string(), to.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(700)).await;
        if let Ok(m) = client.message(&chat, &id).await {
            let line = line_of(&m, &me);
            let _ = to.send(Heard::Reactions { chat, id, reactions: line.reactions }).await;
        }
    });
}

/// Listens on the Gateway as the person and passes on their chats and what happens in them, until it ends.
async fn listen(gateway: String, client: Client, shared: super::members::Shared, mut ops: mpsc::UnboundedReceiver<Value>, token: String, me: String, to: mpsc::Sender<Heard>) -> Result<()> {
    let (mut out, mut inn) = crate::bots::discord::open_gateway(&gateway).await?.split();
    let hello: Value = match inn.next().await {
        Some(Ok(Message::Text(t))) => serde_json::from_str(&t).unwrap_or(Value::Null),
        _ => return Err(Error::Net("Discord's Gateway said no hello.".into())),
    };
    let every = Duration::from_millis(hello.pointer("/d/heartbeat_interval").and_then(Value::as_u64).unwrap_or(41_250));
    // A person's account needs no intents; no capabilities, so READY comes in its plain shape. It says what it is.
    let identify = json!({ "op": 2, "d": { "token": token.trim(), "capabilities": 0, "properties": { "os": std::env::consts::OS, "browser": "Demido Studio", "device": "" }, "presence": { "status": "unknown", "since": 0, "activities": [], "afk": false }, "compress": false } });
    out.send(Message::Text(identify.to_string().into())).await.map_err(|e| Error::Net(e.to_string()))?;
    let mut beat = tokio::time::interval(every);
    beat.tick().await;
    let mut last_seq = Value::Null;
    // Who is in which voice channel, and their names: the channels' people are told again when someone comes or goes.
    let mut in_voice: HashMap<String, (String, String)> = HashMap::new();
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if out.send(Message::Text(json!({ "op": 1, "d": last_seq }).to_string().into())).await.is_err() {
                    return Err(Error::Net("Discord's Gateway closed.".into()));
                }
            }
            // An op asked by the REST side (the member list's, G48).
            Some(op) = ops.recv() => {
                if out.send(Message::Text(op.to_string().into())).await.is_err() {
                    return Err(Error::Net("Discord's Gateway closed.".into()));
                }
            }
            got = inn.next() => {
                let Some(Ok(message)) = got else { return Err(Error::Net("Discord's Gateway closed.".into())) };
                let text = match message {
                    Message::Text(t) => t.to_string(),
                    // 4004: the token is not valid. Not tried again until the person links it again.
                    Message::Close(Some(frame)) if u16::from(frame.code) == 4004 => return Err(Error::Invalid("Discord says the token is not valid any more. Link the account again.".into())),
                    Message::Close(_) => return Err(Error::Net("Discord's Gateway closed.".into())),
                    _ => continue,
                };
                let e: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                if !e["s"].is_null() {
                    last_seq = e["s"].clone();
                }
                let d = &e["d"];
                let s = |k: &str| d[k].as_str().unwrap_or_default().to_string();
                let heard: Vec<Heard> = match (e["op"].as_u64(), e["t"].as_str()) {
                    (Some(0), Some("READY")) => {
                        let users: HashMap<&str, String> = d["users"].as_array().into_iter().flatten().filter_map(|u| Some((u["id"].as_str()?, name_of(u)))).collect();
                        in_voice = d["guilds"].as_array().into_iter().flatten().flat_map(|g| voice_of(g, &users)).collect();
                        shared.ready(d, &me);
                        vec![Heard::Chats(chats_of(d))]
                    }
                    (Some(0), Some("VOICE_STATE_UPDATE")) if d["guild_id"].is_string() => {
                        let who = s("user_id");
                        let before = in_voice.get(&who).map(|(c, _)| c.clone());
                        let name = d["member"]["user"].as_object().map(|_| name_of(&d["member"]["user"])).or_else(|| in_voice.get(&who).map(|(_, n)| n.clone())).unwrap_or_else(|| who.clone());
                        match d["channel_id"].as_str() {
                            Some(channel) => { in_voice.insert(who, (channel.to_string(), name)); }
                            None => { in_voice.remove(&who); }
                        }
                        let after = d["channel_id"].as_str().map(str::to_string);
                        let changed: Vec<String> = [before, after].into_iter().flatten().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                        let chats = changed
                            .into_iter()
                            .map(|channel| {
                                let here: Vec<Value> = in_voice.iter().filter(|(_, (c, _))| *c == channel).map(|(who, (_, name))| json!({ "id": who, "name": name })).collect();
                                NewChat { id: channel, kind: "voice".into(), members: Some(json!(here)), ..NewChat::default() }
                            })
                            .collect();
                        vec![Heard::Chats(chats)]
                    }
                    (Some(0), Some("GUILD_MEMBERS_CHUNK")) => { shared.chunk(d); Vec::new() }
                    (Some(0), Some("MESSAGE_CREATE")) => {
                        let line = line_of(d, &me);
                        if let (Some(g), Some(who)) = (d["guild_id"].as_str(), d["author"]["id"].as_str()) {
                            shared.saw(g, who);
                        }
                        // A new direct message from someone not in the list yet: named after them.
                        let chat = NewChat { id: line.chat.clone(), name: if line.mine { String::new() } else { line.from_name.clone() }, kind: if d["guild_id"].is_null() { "direct" } else { "channel" }.into(), weak: true, ..NewChat::default() };
                        vec![Heard::Said { chat, line: Box::new(line), count: true }]
                    }
                    // Changed words (marked so), or only what Discord added to it (a link's preview): not marked.
                    (Some(0), Some("MESSAGE_UPDATE")) if d["author"].is_object() => {
                        let line = line_of(d, &me);
                        let mut said = Vec::new();
                        if line.edited {
                            said.push(Heard::Edit { chat: line.chat.clone(), id: line.id.clone(), text: line.text.clone() });
                        }
                        said.push(Heard::Changed { chat: line.chat, id: line.id, media: line.media, extra: line.extra });
                        said
                    }
                    (Some(0), Some("MESSAGE_DELETE")) => vec![Heard::Deleted { chat: s("channel_id"), id: s("id") }],
                    (Some(0), Some("MESSAGE_DELETE_BULK")) => d["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|i| Heard::Deleted { chat: s("channel_id"), id: i.into() }).collect(),
                    (Some(0), Some("MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE" | "MESSAGE_REACTION_REMOVE_ALL" | "MESSAGE_REACTION_REMOVE_EMOJI")) => {
                        reread_reactions(&client, &me, &to, s("channel_id"), s("message_id"));
                        Vec::new()
                    }
                    (Some(0), Some("TYPING_START")) if s("user_id") != me => vec![Heard::Typing { chat: s("channel_id"), from_id: s("user_id"), state: "typing".into() }],
                    // Read on another of the person's devices.
                    (Some(0), Some("MESSAGE_ACK")) => vec![Heard::ReadElsewhere { chat: s("channel_id") }],
                    (Some(0), Some("PRESENCE_UPDATE")) => match d["user"]["id"].as_str() {
                        Some(who) => { shared.presence(who, d["status"].as_str().unwrap_or("offline")); vec![Heard::Presence { who: who.into(), online: !matches!(d["status"].as_str(), Some("offline" | "invisible") | None), last_seen: None }] }
                        None => Vec::new(),
                    },
                    (Some(0), Some("CHANNEL_CREATE")) if e.pointer("/d/guild_id").is_none_or(Value::is_null) => {
                        vec![Heard::Chats(chats_of(&json!({ "private_channels": [d.clone()] })))]
                    }
                    (Some(1), _) => { let _ = out.send(Message::Text(json!({ "op": 1, "d": last_seq }).to_string().into())).await; Vec::new() }
                    (Some(7), _) | (Some(9), _) => return Err(Error::Net("Discord asked to connect again.".into())),
                    _ => Vec::new(),
                };
                for h in heard {
                    if to.send(h).await.is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_discord_message_is_kept_with_its_file_its_reply_its_reactions_and_its_preview() {
        let m = json!({
            "id": "12", "channel_id": "dm-1", "type": 19, "content": "Look", "timestamp": "2026-12-05T09:00:00+00:00", "edited_timestamp": "2026-12-05T09:01:00+00:00",
            "author": { "id": "9", "username": "charles", "global_name": "Charles" },
            "attachments": [
                { "id": "a1", "filename": "heron.png", "size": 2048, "url": "https://cdn.example/heron.png", "proxy_url": "https://media.example/heron.png", "content_type": "image/png", "width": 640, "height": 480 },
                { "id": "a2", "filename": "notes.pdf", "size": 10, "url": "https://cdn.example/notes.pdf", "content_type": "application/pdf" },
            ],
            "referenced_message": { "id": "11", "content": "Tea?", "author": { "id": "7", "username": "ada" } },
            "reactions": [{ "emoji": { "id": null, "name": "👍" }, "count": 3, "me": true }, { "emoji": { "id": "55", "name": "heron" }, "count": 1, "me": false }],
            "embeds": [{ "type": "link", "url": "https://example.org/marsh", "title": "The marsh", "provider": { "name": "Example" } }],
            "mentions": [{ "id": "7" }],
        });
        let line = line_of(&m, "7");
        let media = line.media.unwrap();
        assert_eq!((media["kind"].as_str(), media["name"].as_str(), media["width"].as_u64()), (Some("image"), Some("heron.png"), Some(640)));
        assert_eq!(line.text, "Look\n[and a file: notes.pdf]");
        assert_eq!(line.quote.unwrap()["text"], "Tea?");
        assert_eq!(line.reactions.len(), 4);
        assert_eq!(line.reactions.iter().filter(|r| r["mine"] == true).count(), 1);
        assert!(line.reactions.iter().any(|r| r["emoji"] == ":heron:"));
        assert!(line.edited && !line.mine);
        assert_eq!(line.extra.as_ref().unwrap()["link"]["title"], "The marsh");
        assert!(line.raw.is_some());

        // A voice message: its waveform drawn as the window draws one, 0 to 100.
        let voice = json!({ "id": "13", "channel_id": "dm-1", "flags": VOICE_MESSAGE, "author": { "id": "7" }, "content": "",
            "attachments": [{ "id": "v", "filename": "voice-message.ogg", "content_type": "audio/ogg", "duration_secs": 4.6, "waveform": base64::engine::general_purpose::STANDARD.encode([0u8, 255, 128]) }] });
        let media = line_of(&voice, "7").media.unwrap();
        assert_eq!((media["kind"].as_str(), media["seconds"].as_u64()), (Some("voice"), Some(5)));
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(media["waveform"].as_str().unwrap()).unwrap(), [0, 100, 50]);
        assert_eq!(waveform_in(&base64::engine::general_purpose::STANDARD.encode([0u8, 100, 50])).map(|w| base64::engine::general_purpose::STANDARD.decode(w).unwrap()), Some(vec![0, 255, 127]));
        // Someone joining is said by Discord, not a message.
        let joined = line_of(&json!({ "id": "14", "channel_id": "c", "type": 7, "content": "", "author": { "id": "9", "global_name": "Charles" } }), "7");
        assert_eq!((joined.text.as_str(), joined.extra.unwrap()["service"].as_bool()), ("Charles joined", Some(true)));
    }
}
