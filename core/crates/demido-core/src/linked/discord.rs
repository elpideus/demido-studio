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
//!
//! What the window asks goes by REST, whether or not the Gateway is connected: a message can be sent while it is not.
//! A message is sent with an id of its own (its `nonce`), for which Discord keeps one message however often it is
//! sent, for a few minutes; after those, a second try looks first for the message in the chat.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::history::{Mark, Newest, PAGE};
use super::orders::{Reply, given_up};
use super::sends::{Like, Look, not_found_again};
use super::{Heard, Line, NewChat, Order};
use crate::bots::discord::{Gateway, Kept, Went, patiently, send_once};
use crate::{Error, Result, refused};

pub const GATEWAY: &str = "wss://gateway.discord.gg/?v=10&encoding=json";

/// The first second of 2015, from which Discord's ids count.
const DISCORD_EPOCH: i64 = 1_420_070_400_000;
/// Discord's message flag for a voice message.
const VOICE_MESSAGE: u64 = 1 << 13;
/// Sent without a sound.
const SILENT: u64 = 1 << 12;
/// How many pages of a hundred messages are looked through for a first try, at most, and the pause between them.
const LOOKED_AT: usize = 10;
const BETWEEN: Duration = Duration::from_millis(500);
/// Discord's message types that say something happened (someone joined, a call, a pin), not a message.
const SAID_BY_DISCORD: &[u64] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 18, 21, 22, 24, 36, 37, 38, 39, 44, 46];

fn said(e: reqwest::Error) -> Error {
    refused::not_reached("Discord", &e.without_url())
}

/// One for all of the accounts: its connections are used again.
pub(super) fn http() -> reqwest::Client {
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

/// When something with this id was made (Discord's ids begin with it), and the first id of a time.
fn time_of(id: &str) -> i64 {
    id.parse::<u64>().map_or(0, |i| (i >> 22) as i64 + DISCORD_EPOCH)
}
fn number(m: &Value) -> u64 {
    m["id"].as_str().and_then(|id| id.parse().ok()).unwrap_or(0)
}
fn id_at(at: i64) -> u64 {
    (at.saturating_sub(DISCORD_EPOCH).max(0) as u64) << 22
}

/// The last id there could be before a message: what is read up to it leaves the message unread.
pub(super) fn just_before(msg: &str) -> Option<String> {
    msg.parse::<u64>().ok().and_then(|id| (id >> 22).checked_sub(1)).map(|at| (at << 22).to_string())
}

/// An emoji as Demido keeps a reaction: the character, or a server's own as Discord writes one in a message
/// (`<:name:id>`, `<a:name:id>` when it moves).
fn emoji_of(e: &Value) -> String {
    match (e["id"].as_str(), e["name"].as_str()) {
        (Some(id), name) => format!("<{}:{}:{id}>", if e["animated"] == true { "a" } else { "" }, name.unwrap_or("emoji")),
        (_, Some(name)) => name.to_string(),
        _ => String::new(),
    }
}

/// The same emoji as Discord's addresses name one: the character, or `name:id`.
fn emoji_at(emoji: &str) -> String {
    match emoji.strip_prefix('<').and_then(|e| e.strip_suffix('>')).and_then(|e| e.split_once(':')) {
        Some((_, named)) => in_path(named),
        None => in_path(emoji),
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

/// What a message says and carries: its own, or for one sent on to this chat what it said where it was written.
fn carried(m: &Value) -> &Value {
    let on = &m["message_snapshots"][0]["message"];
    if m["message_reference"]["type"].as_u64() == Some(1) && on.is_object() { on } else { m }
}

/// A poll as the window shows one, with the votes Discord counts.
fn poll_of(m: &Value) -> Option<Value> {
    let p = m["poll"].as_object()?;
    let counts = m["poll"]["results"]["answer_counts"].as_array();
    let count = |id: &Value| counts.and_then(|c| c.iter().find(|c| c["id"] == *id));
    let answers: Vec<Value> = p
        .get("answers")?
        .as_array()?
        .iter()
        .map(|a| {
            let (emoji, text) = (emoji_of(&a["poll_media"]["emoji"]), a["poll_media"]["text"].as_str().unwrap_or_default());
            let theirs = count(&a["answer_id"]);
            json!({
                "text": if emoji.is_empty() { text.to_string() } else { format!("{emoji} {text}") },
                "option": a["answer_id"].to_string(),
                "voters": theirs.map_or(0, |c| c["count"].as_u64().unwrap_or(0)),
                "chosen": theirs.is_some_and(|c| c["me_voted"] == true),
            })
        })
        .collect();
    let over =
        m["poll"]["results"]["is_finalized"] == true || p.get("expiry").and_then(Value::as_str).and_then(|t| t.parse::<jiff::Timestamp>().ok()).is_some_and(|t| t.as_millisecond() < crate::now_ms());
    Some(json!({
        "kind": "poll", "question": m["poll"]["question"]["text"], "answers": answers, "multiple": p.get("allow_multiselect"),
        "voted": answers.iter().any(|a| a["chosen"] == true), "closed": over, "total": answers.iter().map(|a| a["voters"].as_u64().unwrap_or(0)).sum::<u64>(),
    }))
}

/// One of a message's files as the window shows it.
fn file_of(m: &Value, a: &Value) -> Value {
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
    // One its writer hid until it is asked for.
    if a["flags"].as_u64().unwrap_or(0) & (1 << 3) != 0 || a["filename"].as_str().is_some_and(|n| n.starts_with("SPOILER_")) {
        media["spoiler"] = json!(true);
    }
    // Pictures and videos have a smaller one Discord's own proxy makes: fetched as the bubble's thumbnail.
    if matches!(kind, "image" | "gif" | "video") {
        media["preview"] = json!("discord");
    }
    media
}

/// What a message carries, as the window shows it: its first file (a picture, a GIF, a video, a voice message,
/// a sound, a document), else its poll, its sticker, or a GIF a link turned into.
fn media_of(m: &Value) -> Option<Value> {
    if let Some(a) = m["attachments"].as_array().and_then(|a| a.first()) {
        return Some(file_of(m, a));
    }
    if let Some(poll) = poll_of(m) {
        return Some(poll);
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

/// The picture of a link's preview or of a bot's frame: the first there is, where the message has no files of its own.
/// Its number among them, and its address at Discord's own proxy: never that of the site it comes from.
fn pictured(m: &Value) -> Option<(usize, &str)> {
    if m["attachments"].as_array().is_some_and(|a| !a.is_empty()) || m["sticker_items"].as_array().is_some_and(|s| !s.is_empty()) {
        return None;
    }
    m["embeds"].as_array()?.iter().enumerate().find_map(|(n, e)| Some((n, ["image", "thumbnail"].iter().find_map(|k| e[k]["proxy_url"].as_str())?)))
}

/// A link's preview, as the window shows one.
fn link_of(m: &Value) -> Option<Value> {
    let (n, e) = m["embeds"].as_array()?.iter().enumerate().find(|(_, e)| e["url"].is_string() && matches!(e["type"].as_str(), Some("link" | "article" | "video")))?;
    let mut link = json!({ "url": e["url"], "site": e["provider"]["name"], "title": e["title"], "description": e["description"] });
    if pictured(m).is_some_and(|(at, _)| at == n) {
        link["photo"] = json!(true);
    }
    Some(link)
}

/// What a bot or a website put beside its words: a title, which may lead somewhere, some text, pairs of names and
/// values (`inline`: beside each other), and a picture.
fn cards_of(m: &Value) -> Vec<Value> {
    let picture = pictured(m).map(|(n, _)| n);
    m["embeds"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, e)| e["type"] == "rich")
        .map(|(n, e)| {
            let fields: Vec<Value> = e["fields"].as_array().into_iter().flatten().map(|f| json!({ "name": f["name"], "value": f["value"], "inline": f["inline"] == true })).collect();
            let mut card = json!({ "title": e["title"], "text": e["description"], "color": e["color"], "by": e["author"]["name"], "foot": e["footer"]["text"], "fields": fields });
            if e["url"].is_string() {
                card["url"] = e["url"].clone();
            }
            if picture == Some(n) {
                card["photo"] = json!(true);
            }
            card
        })
        .filter(|c| c["title"].is_string() || c["text"].is_string() || c["by"].is_string() || c["fields"].as_array().is_some_and(|f| !f.is_empty()))
        .collect()
}

/// A message as Discord gives it, as a line Demido keeps: its words, what it carries, the message it answers,
/// its reactions (Discord counts them; who reacted is known for the person's own), whether it was changed, and
/// whether it names the person: by themselves, by one of their roles (`roles`), as everyone, or by answering them.
pub(crate) fn line_of(m: &Value, me: &str, roles: &HashSet<String>) -> Line {
    let author = &m["author"];
    let from_id = author["id"].as_str().unwrap_or_default().to_string();
    let said = carried(m);
    let mut text = said["content"].as_str().unwrap_or_default().to_string();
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
            // The others are a number: Discord does not say here who they are.
            let others = count.saturating_sub(u64::from(mine));
            if others > 0 {
                each.push(json!({ "from_id": "", "from_name": "", "mine": false, "emoji": emoji, "count": others }));
            }
            each
        })
        .collect();
    let service = m["type"].as_u64().is_some_and(|t| SAID_BY_DISCORD.contains(&t));
    let mut extra = serde_json::Map::new();
    if let Some(link) = link_of(said) {
        extra.insert("link".into(), link);
    }
    let cards = cards_of(said);
    if !cards.is_empty() {
        extra.insert("cards".into(), json!(cards));
    }
    // A message carries up to ten files: those after the first.
    let more: Vec<Value> = said["attachments"].as_array().into_iter().flatten().skip(1).map(|a| file_of(said, a)).collect();
    if !more.is_empty() {
        extra.insert("more".into(), json!(more));
    }
    // A thread begun on it.
    if let (Some(id), Some(name)) = (m["thread"]["id"].as_str(), m["thread"]["name"].as_str()) {
        extra.insert("thread".into(), json!({ "id": id, "name": name, "count": m["thread"]["message_count"] }));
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
        // Discord says who they are: one who never wrote here has a name too.
        let names: serde_json::Map<String, Value> = m["mentions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| Some((u["id"].as_str()?.to_string(), json!(if u["member"].is_object() { u["member"]["nick"].as_str().map_or_else(|| name_of(u), str::to_string) } else { name_of(u) }))))
            .collect();
        extra.insert("names".into(), Value::Object(names));
        extra.insert("mentions".into(), json!(mentions));
    }
    let role = m["mention_roles"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|r| roles.contains(r));
    if from_id != me && (mentions.contains(&me) || role || m["mention_everyone"] == true) {
        extra.insert("for_me".into(), json!(true));
    }
    Line {
        chat: m["channel_id"].as_str().unwrap_or_default().into(),
        id: m["id"].as_str().unwrap_or_default().into(),
        mine: from_id == me,
        from_name: name_of(author),
        from_id,
        text,
        at,
        media: media_of(said),
        forwarded: m["message_reference"]["type"].as_u64() == Some(1),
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
    /// The person's roles in their servers: what names one of them names the person.
    roles: Arc<HashSet<String>>,
}

impl Client {
    pub fn new(api: &str, token: &str) -> Self {
        Self::with(http(), api, token)
    }

    pub(super) fn with(http: reqwest::Client, api: &str, token: &str) -> Self {
        Self { http, base: api.trim_end_matches('/').to_string(), token: token.trim().to_string(), roles: Arc::default() }
    }

    pub(super) fn of_roles(self, roles: HashSet<String>) -> Self {
        Self { roles: Arc::new(roles), ..self }
    }

    fn line(&self, m: &Value, me: &str) -> Line {
        line_of(m, me, &self.roles)
    }

    fn lines(&self, all: &Value, me: &str) -> Vec<Value> {
        all.as_array().into_iter().flatten().map(|m| out(&self.line(m, me))).collect()
    }

    async fn ask(&self, request: reqwest::RequestBuilder) -> Result<Value> {
        let got = match patiently(request.header("authorization", &self.token)).await.map_err(said)? {
            Went::Answered(got) => got,
            Went::TooFast(wait) => return Err(Error::too_fast("Discord", wait)),
        };
        let status = got.status();
        if status == 401 {
            return Err(Error::Invalid("Discord says this token is not valid any more: it changes when the password does, or when the account signs out everywhere. Link the account again.".into()));
        }
        // Some answers have no body (a reaction, a pin, a deletion): 204.
        if status == 204 {
            return Ok(Value::Null);
        }
        let body: Value = got.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(Error::Net(refused::discord(status.as_u16(), &body)));
        }
        Ok(body)
    }

    /// Whether an address is one of Discord's own proxy, which fetches the pictures of other sites for its apps. A made-up
    /// Discord's are beside its own address.
    fn proxied(&self, url: &str) -> bool {
        let Ok(url) = reqwest::Url::parse(url) else { return false };
        if self.base.starts_with("https://discord.com") {
            return url.scheme() == "https" && url.host_str().is_some_and(|h| h.ends_with(".discordapp.net"));
        }
        reqwest::Url::parse(&self.base).is_ok_and(|own| own.origin() == url.origin())
    }

    /// Where Discord keeps pictures that anyone may fetch: people's, servers', emoji. A made-up Discord has them itself.
    fn pictures(&self) -> &str {
        if self.base.starts_with("https://discord.com") { "https://cdn.discordapp.com" } else { &self.base }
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

    /// The newest messages of a chat, or the 50 before one; and whether there may be older ones.
    async fn page(&self, channel: &str, before: Option<&str>, me: &str) -> Result<Value> {
        let before = before.map(|b| format!("&before={b}")).unwrap_or_default();
        let got = self.ask(self.http.get(self.url(&format!("/channels/{channel}/messages?limit={PAGE}{before}")))).await?;
        let all = self.lines(&got, me);
        Ok(json!({ "more": all.len() >= PAGE, "lines": all }))
    }

    /// The messages around one, or the 50 after one; and whether there may be more on each side of them.
    async fn beside(&self, channel: &str, how: &str, id: &str, me: &str) -> Result<Value> {
        let limit = if how == "around" { PAGE * 2 } else { PAGE };
        let got = self.ask(self.http.get(self.url(&format!("/channels/{channel}/messages?limit={limit}&{how}={id}")))).await?;
        let of = id.parse::<u64>().unwrap_or(0);
        let ids: Vec<u64> = got.as_array().into_iter().flatten().map(number).collect();
        let (older, newer) = (ids.iter().filter(|i| **i < of).count(), ids.iter().filter(|i| **i > of).count());
        let half = if how == "around" { limit / 2 - 1 } else { limit };
        Ok(json!({ "more": older >= half, "newer": newer >= half, "lines": self.lines(&got, me) }))
    }

    /// What a search or a list of posts answers, waited for where Discord has not read the channel through yet.
    async fn searched(&self, path: &str) -> Result<Value> {
        for _ in 0..3 {
            let got = self.ask(self.http.get(self.url(path))).await?;
            if got["code"].as_u64() != Some(110_000) {
                return Ok(got);
            }
            tokio::time::sleep(Duration::from_secs_f64(got["retry_after"].as_f64().unwrap_or(0.0).clamp(1.0, 5.0))).await;
        }
        Err(Error::Net("Discord is still reading these messages for its search. Try again in a minute.".into()))
    }

    /// The posts of a forum, or the threads of a channel, those last written in first: 25 at a time.
    async fn posts(&self, what: &Value, me: &str) -> Result<Value> {
        let channel = what["chat"].as_str().unwrap_or_default();
        let (q, offset) = (what["q"].as_str().unwrap_or_default().trim(), what["offset"].as_u64().unwrap_or(0).min(9_975));
        let mut path = format!("/channels/{channel}/threads/search?sort_by={}&sort_order=desc&limit=25&offset={offset}", if q.is_empty() { "last_message_time" } else { "relevance" });
        if !q.is_empty() {
            path.push_str(&format!("&name={}", in_path(&q.chars().take(100).collect::<String>())));
        }
        for tag in what["tags"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            path.push_str(&format!("&tag={}", in_path(tag)));
        }
        let got = self.searched(&path).await?;
        let first = |id: &str| got["first_messages"].as_array().into_iter().flatten().find(|m| m["channel_id"] == id || m["id"] == id);
        let joined: HashSet<&str> = got["members"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).collect();
        let posts: Vec<Value> = got["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let id = t["id"].as_str()?;
                Some(json!({
                    "id": id, "name": t["name"], "began": time_of(id), "last": t["last_message_id"].as_str().map_or_else(|| time_of(id), time_of), "count": t["message_count"],
                    "by": t["owner_id"], "tags": t["applied_tags"], "over": t["thread_metadata"]["archived"], "closed": t["thread_metadata"]["locked"],
                    "pinned": t["flags"].as_u64().unwrap_or(0) & (1 << 1) != 0, "joined": joined.contains(id), "first": first(id).map(|m| out(&self.line(m, me))), "channel": t,
                }))
            })
            .collect();
        Ok(json!({ "posts": posts, "more": got["has_more"] == true, "total": got["total_results"] }))
    }

    /// Messages found by Discord itself, in all there are: in a server's channel, in the whole server, or in one of the
    /// person's own chats.
    async fn find(&self, what: &Value, me: &str) -> Result<Value> {
        let text = |k: &str| what[k].as_str().unwrap_or_default();
        let mut path = match text("server") {
            "" => format!("/channels/{}/messages/search?", text("chat")),
            server if text("chat").is_empty() => format!("/guilds/{server}/messages/search?"),
            server => format!("/guilds/{server}/messages/search?channel_id={}&", text("chat")),
        };
        path.push_str("sort_by=timestamp&sort_order=desc&limit=25");
        if let Some(before) = what["before"].as_str().filter(|b| !b.is_empty()) {
            path.push_str(&format!("&max_id={}", in_path(before)));
        }
        if !text("q").trim().is_empty() {
            path.push_str(&format!("&content={}", in_path(&text("q").trim().chars().take(1024).collect::<String>())));
        }
        for has in match text("kind") {
            "photos" => &["image", "video"][..],
            "files" => &["file"],
            "links" => &["link"],
            "voice" => &["sound"],
            _ => &[],
        } {
            path.push_str(&format!("&has={has}"));
        }
        let got = self.searched(&path).await?;
        // Each found message comes with those around it, itself marked.
        let found: Vec<Value> = got["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|group| group.as_array().and_then(|g| g.iter().find(|m| m["hit"] == true).or_else(|| g.first())))
            .map(|m| out(&self.line(m, me)))
            .collect();
        Ok(json!({ "more": found.len() >= 20, "total": got["total_results"], "lines": found }))
    }

    /// The part of a message to send that names people: those the person picked, and nobody else a word happens to name.
    fn naming(what: &Value) -> Value {
        let picked: Vec<&str> = what["mentions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let users: Vec<&str> = picked.iter().copied().filter(|p| p.bytes().all(|b| b.is_ascii_digit())).take(100).collect();
        let roles: Vec<&str> = picked.iter().filter_map(|p| p.strip_prefix('&')).take(100).collect();
        let parse: &[&str] = if picked.iter().any(|p| matches!(*p, "everyone" | "here")) { &["everyone"] } else { &[] };
        json!({ "parse": parse, "users": users, "roles": roles, "replied_user": true })
    }

    /// Something made at Discord with a new message in it, or with nothing: not done twice by itself, as its answer may be
    /// lost.
    async fn made(&self, request: reqwest::RequestBuilder, done: &Reply<Value>) -> Result<Value> {
        if !done.begin() {
            return Err(given_up());
        }
        send_once(request.header("authorization", &self.token)).await
    }

    /// Sends what the window sends, as the person, mentioning nobody it does not name: words, as a reply to a message,
    /// with its files, or a voice message (which Discord takes with no words). `done` is begun just before it goes.
    async fn send(&self, what: &Value, me: &str, done: &Reply<Value>) -> Result<Line> {
        let channel = what["chat"].as_str().unwrap_or_default();
        let mut body = json!({
            "content": what["text"].as_str().unwrap_or_default(),
            "allowed_mentions": Self::naming(what),
            "nonce": what["sid"],
            "enforce_nonce": true,
        });
        if let Some(q) = what["quote"]["id"].as_str() {
            body["message_reference"] = json!({ "message_id": q, "fail_if_not_exists": false });
        }
        // One sent on from another chat, as Discord's own app does it: its words are shown as its writer's.
        if let Some(on) = what["on"].as_object() {
            body["message_reference"] = json!({ "type": 1, "channel_id": on.get("chat"), "message_id": on.get("id") });
            body.as_object_mut().map(|b| b.remove("allowed_mentions"));
        }
        if let Some(poll) = what["poll"].as_object() {
            let answers: Vec<Value> = poll.get("options").and_then(Value::as_array).into_iter().flatten().map(|o| json!({ "poll_media": { "text": o } })).collect();
            body["poll"] = json!({ "question": { "text": poll.get("question") }, "answers": answers, "allow_multiselect": poll.get("multiple"), "duration": 24, "layout_type": 1 });
        }
        if what["silent"] == true {
            body["flags"] = json!(SILENT);
        }
        let request = self.http.post(self.url(&format!("/channels/{channel}/messages"))).header("authorization", &self.token);
        let files: Vec<&serde_json::Map<String, Value>> = what["file"].as_object().into_iter().chain(what["more"].as_array().into_iter().flatten().filter_map(Value::as_object)).collect();
        let (request, size) = if files.is_empty() {
            (request.json(&body), None)
        } else {
            let (mut parts, mut attachments, mut first) = (Vec::new(), Vec::new(), None);
            for (n, file) in files.into_iter().enumerate() {
                let path = file.get("path").and_then(Value::as_str).ok_or_else(|| Error::Invalid("no file".into()))?;
                let bytes = tokio::fs::read(path).await?;
                first = first.or(Some(bytes.len() as u64));
                let mime = file.get("mime").and_then(Value::as_str).unwrap_or("application/octet-stream").split(';').next().unwrap_or_default().to_string();
                let voice = file.get("kind").and_then(Value::as_str) == Some("voice");
                let name = if voice { "voice-message.ogg".to_string() } else { file.get("name").and_then(Value::as_str).unwrap_or("file").to_string() };
                let mut attachment = json!({ "id": n, "filename": name });
                if voice {
                    body["content"] = json!("");
                    body["flags"] = json!(VOICE_MESSAGE | body["flags"].as_u64().unwrap_or(0));
                    attachment["duration_secs"] = json!(file.get("seconds").and_then(Value::as_f64).unwrap_or(1.0));
                    attachment["waveform"] = json!(file.get("waveform").and_then(Value::as_str).and_then(waveform_in).unwrap_or_default());
                }
                attachments.push(attachment);
                parts.push(reqwest::multipart::Part::bytes(bytes).file_name(name).mime_str(if voice { "audio/ogg" } else { &mime }).map_err(said)?);
            }
            body["attachments"] = json!(attachments);
            let form = reqwest::multipart::Form::new().text("payload_json", body.to_string());
            let form = parts.into_iter().enumerate().fold(form, |form, (n, part)| form.part(format!("files[{n}]"), part));
            (request.multipart(form), first)
        };
        if what["again"].is_i64()
            && let Some(line) = self.sent_before(channel, me, &body, size, what).await?
        {
            return Ok(line);
        }
        if !done.begin() {
            return Err(given_up());
        }
        Ok(self.line(&send_once(request).await?, me))
    }

    /// The message a first try became, if it arrived: the first of the person's since then that is like it (`Look`), as
    /// later ones may have been written on the phone. Discord itself knows the id a message was sent with for a few
    /// minutes only. `Unsure` where nobody can say.
    async fn sent_before(&self, channel: &str, me: &str, body: &Value, size: Option<u64>, what: &Value) -> Result<Option<Line>> {
        let mut look = Look::of(what);
        // A voice message goes with no words.
        look.text = body["content"].as_str().unwrap_or_default().into();
        if let (Some(media), Some(size)) = (look.media.as_mut(), size) {
            media["size"] = json!(size);
        }
        let (known, first) = look.after();
        let mut after = known.unwrap_or_else(|| id_at(first));
        let mut maybe = false;
        for page in 0..LOOKED_AT {
            if page > 0 {
                tokio::time::sleep(BETWEEN).await;
            }
            let got = self.ask(self.http.get(self.url(&format!("/channels/{channel}/messages?limit=100&after={after}")))).await?;
            let mut all: Vec<&Value> = got.as_array().into_iter().flatten().collect();
            all.sort_by_key(|m| number(m));
            for m in &all {
                let line = self.line(m, me);
                // Where Discord says the id a message was sent with, that says it all.
                match m["nonce"].as_str() {
                    Some(nonce) if body["nonce"] == nonce => return Ok(Some(line)),
                    Some(_) => continue,
                    None => {}
                }
                match look.like(&line) {
                    Like::Same => return Ok(Some(line)),
                    Like::Maybe => maybe = true,
                    Like::Not => {}
                }
            }
            match all.last() {
                Some(last) if all.len() >= 100 => after = number(last),
                _ if maybe => break,
                _ => return Ok(None),
            }
        }
        Err(not_found_again("Discord"))
    }

    /// One message, as Discord has it now. Asked for as the messages around it, of which one: Discord gives a message by
    /// its own address to bots only.
    async fn message(&self, channel: &str, id: &str) -> Result<Value> {
        let got = self.ask(self.http.get(self.url(&format!("/channels/{channel}/messages?limit=1&around={id}")))).await?;
        got.as_array().into_iter().flatten().find(|m| m["id"] == id).cloned().ok_or_else(|| Error::NotFound("This message is no longer at Discord.".into()))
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
            if !super::same_emoji(&emoji_of(e), emoji) {
                self.ask(self.http.delete(self.url(&format!("/channels/{channel}/messages/{id}/reactions/{}/@me", in_path(&named))))).await?;
            }
        }
        if !emoji.is_empty() {
            self.ask(self.http.put(self.url(&format!("/channels/{channel}/messages/{id}/reactions/{}/@me", emoji_at(emoji))))).await?;
        }
        Ok(())
    }

    /// A file's address as it can be fetched now. Discord signs it for a day (`ex`: until when, in seconds and
    /// hexadecimal), so one that was kept longer is had anew, as Discord's own app has it; one at a time. `of`: the file's
    /// own address, where this is its picture's at the proxy: both are signed alike.
    async fn current(&self, url: &str, of: &str) -> Result<String> {
        static TURN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let Ok(mut at) = reqwest::Url::parse(url) else { return Ok(url.into()) };
        let until = at.query_pairs().find(|(k, _)| k == "ex").and_then(|(_, v)| i64::from_str_radix(&v, 16).ok());
        if !at.path().contains("attachments/") || until.is_none_or(|s| s.saturating_mul(1000) > crate::now_ms() + 60_000) {
            return Ok(url.into());
        }
        let _turn = TURN.acquire().await.map_err(|e| Error::Other(e.to_string()))?;
        let got = self.ask(self.http.post(self.url("/attachments/refresh-urls")).json(&json!({ "attachment_urls": [of] }))).await?;
        let fresh = got["refreshed_urls"][0]["refreshed"].as_str().and_then(|u| reqwest::Url::parse(u).ok());
        at.set_query(fresh.ok_or_else(|| Error::NotFound("It is no longer there on Discord.".into()))?.query());
        Ok(at.into())
    }

    /// A file at Discord's CDN, written where it is to be kept. Its address is signed by Discord; no token goes.
    async fn fetch_to(&self, url: &str, path: &str) -> Result<String> {
        let got = self.http.get(url).send().await.map_err(said)?;
        if got.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::NotFound("It is no longer there on Discord.".into()));
        }
        let got = got.error_for_status().map_err(said)?;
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

/// Up to where a channel is to be read: the newest that Demido kept, or a newer one that Discord named when the account
/// connected. `None`: the person had read as far already (`before`), on another device perhaps, and a mark never goes back.
fn upto(shared: Option<&super::members::Shared>, channel: &str, kept: Option<&str>, before: Option<&str>) -> Option<u64> {
    let of = |id: Option<&str>| id.and_then(|i| i.parse::<u64>().ok());
    of(kept).max(shared.and_then(|s| s.newest(channel))).filter(|newest| of(before).is_none_or(|b| *newest > b))
}

/// What the window asks of the account, done by REST, unless it was given up before it began. `shared`: what the
/// Gateway knows of the servers, for their member lists.
pub(super) async fn answer(client: &Client, shared: Option<&super::members::Shared>, me: &str, what: &Value, done: &Reply<Value>) -> Result<Value> {
    // A message begins when it goes, once its file is read.
    if what["do"] != "send" && !done.begin() {
        return Err(given_up());
    }
    let text = |k: &str| what[k].as_str().unwrap_or_default().to_string();
    let (chat, id) = (text("chat"), text("id"));
    let raw = || what["raw"].as_str().and_then(|r| serde_json::from_str::<Value>(r).ok()).ok_or_else(|| Error::NotFound("Demido kept no way to fetch this file.".into()));
    match what["do"].as_str().unwrap_or_default() {
        "send" => Ok(json!({ "line": out(&client.send(what, me, done).await?) })),
        "history" => client.page(&chat, None, me).await,
        "download" => {
            let (whole, n) = (raw()?, what["part"].as_u64().unwrap_or(0) as usize);
            let m = carried(&whole);
            // A clip of another site's comes from Discord's proxy: that site would learn the person's address.
            let clip = || {
                let video = &m["embeds"].as_array()?.iter().find(|e| e["type"] == "gifv")?["video"];
                [&video["proxy_url"], &video["url"]].into_iter().filter_map(Value::as_str).find(|u| client.proxied(u))
            };
            let url = match (m["attachments"][n]["url"].as_str().or_else(clip), m["sticker_items"][0]["id"].as_str()) {
                (Some(u), _) => client.current(u, u).await?,
                (None, Some(s)) => format!("https://media.discordapp.net/stickers/{s}.{}", if m["sticker_items"][0]["format_type"].as_u64() == Some(4) { "gif" } else { "png" }),
                _ => return Err(Error::NotFound("This message carries no file.".into())),
            };
            Ok(json!({ "mime": client.fetch_to(&url, &text("path")).await? }))
        }
        // A smaller one, made by Discord's own proxy: a picture's, or a video's first frame.
        "thumb" => {
            let (whole, n) = (raw()?, what["part"].as_u64().unwrap_or(0) as usize);
            let m = carried(&whole);
            let a = &m["attachments"][n];
            let proxy = a["proxy_url"].as_str().or_else(|| pictured(m).map(|(_, p)| p).filter(|p| client.proxied(p)));
            let url = match (proxy, m["sticker_items"][0]["id"].as_str()) {
                (Some(p), _) => {
                    let p = client.current(p, a["url"].as_str().unwrap_or(p)).await?;
                    format!("{p}{}format=jpeg&width=480&height=480", if p.contains('?') { "&" } else { "?" })
                }
                (None, Some(s)) => format!("https://media.discordapp.net/stickers/{s}.png?size=160"),
                _ => return Err(Error::NotFound("nothing to show".into())),
            };
            Ok(json!({ "mime": client.fetch_to(&url, &text("path")).await? }))
        }
        "react" => client.react(&chat, &id, &text("emoji")).await.map(|_| json!({})),
        "edit" => client
            .ask(client.http.patch(client.url(&format!("/channels/{chat}/messages/{id}"))).json(&json!({ "content": text("text"), "allowed_mentions": Client::naming(what) })))
            .await
            .map(|m| json!({ "line": out(&client.line(&m, me)) })),
        "delete" => client.ask(client.http.delete(client.url(&format!("/channels/{chat}/messages/{id}")))).await.map(|_| json!({})),
        // Read up to the newest: on the person's other devices too, as Discord's own app does.
        "read" => match upto(shared, &chat, what["id"].as_str(), what["read_to"].as_str()) {
            Some(newest) => client.ask(client.http.post(client.url(&format!("/channels/{chat}/messages/{newest}/ack"))).json(&json!({ "token": null }))).await.map(|_| json!({})),
            None => Ok(json!({})),
        },
        "unread" => client.ask(client.http.post(client.url(&format!("/channels/{chat}/messages/{id}/ack"))).json(&json!({ "manual": true }))).await.map(|_| json!({})),
        // Several channels at once, 100 at a time as Discord takes them.
        "server_read" => {
            let newest: Vec<Value> = what["chats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| {
                    let channel = c["channel_id"].as_str()?;
                    let upto = upto(shared, channel, c["message_id"].as_str(), c["read_to"].as_str())?;
                    Some(json!({ "channel_id": channel, "message_id": upto.to_string(), "read_state_type": 0 }))
                })
                .collect();
            for part in newest.chunks(100) {
                client.ask(client.http.post(client.url("/read-states/ack-bulk")).json(&json!({ "read_states": part }))).await?;
            }
            Ok(json!({}))
        }
        "typing" if what["state"] == "typing" => client.ask(client.http.post(client.url(&format!("/channels/{chat}/typing")))).await.map(|_| json!({})),
        "typing" => Ok(json!({})),
        "older" => client.page(&chat, Some(&id), me).await,
        "around" => client.beside(&chat, "around", &id, me).await,
        "newer" => client.beside(&chat, "after", &id, me).await,
        // The messages around a moment: an id begins with its time.
        "at" => {
            let mut got = client.beside(&chat, "around", &id_at(what["at"].as_i64().unwrap_or(0)).to_string(), me).await?;
            got["around"] = json!(true);
            Ok(got)
        }
        "find" => client.find(what, me).await,
        "posts" => {
            let mut got = client.posts(what, me).await?;
            for post in got["posts"].as_array_mut().into_iter().flatten() {
                post["chat"] = shared.and_then(|s| s.learnt(&post["channel"], post["joined"] == true, me)).unwrap_or_default();
            }
            Ok(got)
        }
        // A post of a forum, with its first message; or a thread, on a message or on none.
        "post_new" => {
            let body = json!({ "name": text("name"), "auto_archive_duration": 4320, "applied_tags": what["tags"], "message": { "content": text("text"), "allowed_mentions": Client::naming(what) } });
            let made = client.made(client.http.post(client.url(&format!("/channels/{chat}/threads"))).json(&body), done).await?;
            Ok(json!({ "chat": shared.and_then(|s| s.learnt(&made, true, me)) }))
        }
        "thread_new" => {
            let (path, body) = match id.as_str() {
                "" => (format!("/channels/{chat}/threads"), json!({ "name": text("name"), "auto_archive_duration": 4320, "type": 11 })),
                on => (format!("/channels/{chat}/messages/{on}/threads"), json!({ "name": text("name"), "auto_archive_duration": 4320 })),
            };
            let made = client.made(client.http.post(client.url(&path)).json(&body), done).await?;
            Ok(json!({ "chat": shared.and_then(|s| s.learnt(&made, true, me)) }))
        }
        "thread_join" => {
            let url = client.url(&format!("/channels/{chat}/thread-members/@me"));
            client.ask(if what["on"] == true { client.http.put(url) } else { client.http.delete(url) }).await.map(|_| json!({}))
        }
        // Muted for a time, or until the person says otherwise, on all their devices: a chat, or a whole server.
        "chat_set" | "server_set" => {
            let until = what["muted_until"].as_i64().unwrap_or(0);
            let config = (until > 0).then(|| {
                let end = jiff::Timestamp::from_millisecond(until).map(|t| t.to_string()).unwrap_or_default();
                json!({ "end_time": end, "selected_time_window": ((until - crate::now_ms()) / 1000).max(0) })
            });
            let config = config.unwrap_or_else(|| json!({ "end_time": null, "selected_time_window": -1 }));
            let muted = json!({ "muted": until != 0, "mute_config": if until == 0 { Value::Null } else { config } });
            let server = what["server"].as_str().unwrap_or("@me");
            let body = if what["do"] == "server_set" { muted } else { json!({ "channel_overrides": { (chat.as_str()): muted } }) };
            client.ask(client.http.patch(client.url(&format!("/users/@me/guilds/{server}/settings"))).json(&body)).await.map(|_| json!({}))
        }
        "vote" => {
            let picked: Vec<u64> = what["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str()?.parse().ok()).collect();
            client.ask(client.http.put(client.url(&format!("/channels/{chat}/polls/{id}/answers/@me"))).json(&json!({ "answer_ids": picked }))).await?;
            client.message(&chat, &id).await.map(|m| json!({ "line": out(&client.line(&m, me)) }))
        }
        // A server's own emoji, by its number, from where Discord keeps them all.
        "emoji" => {
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Error::Invalid("This is not an emoji of Discord's.".into()));
            }
            let mime = client.fetch_to(&format!("{}/emojis/{id}.webp?size=96{}", client.pictures(), if what["moving"] == true { "&animated=true" } else { "" }), &text("path")).await?;
            Ok(json!({ "mime": mime }))
        }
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
            Ok(json!({ "lines": client.lines(&got, me) }))
        }
        // A person's picture (or a group's), written where it is kept.
        "picture" => {
            let path = text("path");
            // A server's, by its id and its picture's name.
            if let Some((server, icon)) = id.strip_prefix("server:").and_then(|s| s.split_once(':')) {
                let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                if !plain(server) || !plain(icon) {
                    return Ok(json!({}));
                }
                client.fetch_to(&format!("{}/icons/{server}/{icon}.png?size=128", client.pictures()), &path).await?;
                return Ok(json!({ "saved": true }));
            }
            // Somebody whose picture's name came with what they wrote.
            if let Some(avatar) = what["avatar"].as_str().filter(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
                client.fetch_to(&format!("{}/avatars/{id}/{avatar}.png?size=128", client.pictures()), &path).await?;
                return Ok(json!({ "saved": true }));
            }
            if let Ok(channel) = client.ask(client.http.get(client.url(&format!("/channels/{id}")))).await
                && channel["type"].as_u64() == Some(3)
            {
                let Some(icon) = channel["icon"].as_str() else { return Ok(json!({})) };
                client.fetch_to(&format!("{}/channel-icons/{id}/{icon}.png?size=128", client.pictures()), &path).await?;
                return Ok(json!({ "saved": true }));
            }
            let user = client.person_of(&id).await?;
            let (Some(uid), Some(avatar)) = (user["id"].as_str(), user["avatar"].as_str()) else { return Ok(json!({})) };
            client.fetch_to(&format!("{}/avatars/{uid}/{avatar}.png?size=128", client.pictures()), &path).await?;
            Ok(json!({ "saved": true }))
        }
        "info" => {
            let user = client.person_of(&id).await?;
            let uid = user["id"].as_str().unwrap_or_default().to_string();
            let profile = client.ask(client.http.get(client.url(&format!("/users/{uid}/profile")))).await.unwrap_or(Value::Null);
            Ok(json!({ "name": name_of(&user), "username": user["username"], "about": profile["user_profile"]["bio"].as_str().or(profile["user"]["bio"].as_str()) }))
        }
        // A server's member list, as Discord documents it for a person's account (G48).
        "members" => match shared {
            Some(shared) => shared.members(&chat, me, what["q"].as_str().unwrap_or_default(), what["after"].as_str()).await,
            None => Err(Error::Net("Discord is not connected now.".into())),
        },
        // Whom a message in a server may name: people by the start of a name, then its roles.
        "people" => match shared {
            Some(shared) => shared.people(&chat, me, what["q"].as_str().unwrap_or_default()).await,
            None => Err(Error::Net("Discord is not connected now.".into())),
        },
        // A direct message with someone, opened (or the one there is): Discord's own `POST /users/@me/channels`.
        "friends" => Ok(json!({ "friends": shared.and_then(super::members::Shared::friends) })),
        "befriend" | "block" => {
            let at = client.url(&format!("/users/@me/relationships/{id}"));
            let kind = match (what["do"] == "block", what["blocked"] == true || what["yes"] == true) {
                (_, false) => None,
                (true, true) => Some(2),
                (false, true) => Some(1),
            };
            match kind {
                None => client.ask(client.http.delete(at)).await?,
                // Said to no kind: it is the answer to the one who asked.
                Some(1) => client.ask(client.http.put(at).json(&json!({}))).await?,
                Some(kind) => client.ask(client.http.put(at).json(&json!({ "type": kind }))).await?,
            };
            // Discord says it on the Gateway too, in its own time.
            if let Some(shared) = shared {
                match kind {
                    None => shared.friend_was(&id),
                    Some(kind) => shared.friend_is(&json!({ "id": id, "type": kind })),
                }
            }
            Ok(json!({}))
        }
        "open_direct" => {
            let c = client.ask(client.http.post(client.url("/users/@me/channels")).json(&json!({ "recipients": [id] }))).await?;
            let chat = chats_of(&json!({ "private_channels": [c] })).into_iter().next().ok_or_else(|| Error::Net("Discord opened no chat.".into()))?;
            Ok(json!({ "chat": { "id": chat.id, "name": chat.name, "kind": chat.kind } }))
        }
        other => Err(Error::Invalid(format!("Not done for Discord: \"{other}\"."))),
    }
}

/// How far something was read, as Discord counts it: up to which message, and how many there are to look at.
struct Read {
    last: Option<String>,
    count: i64,
}

/// What READY says was read, by the chat. A list, or a list in an object, by what the client says it can take.
fn read_in(ready: &Value) -> HashMap<String, Read> {
    let states = ready["read_state"].as_array().or_else(|| ready["read_state"]["entries"].as_array());
    states
        .into_iter()
        .flatten()
        // Other kinds are of a server's events and the like, whose ids are no chat's.
        .filter(|r| r["read_state_type"].as_u64().unwrap_or(0) == 0)
        .filter_map(|r| {
            let last = &r["last_message_id"];
            let last = last.as_str().map(str::to_string).or_else(|| last.as_u64().map(|n| n.to_string()));
            Some((r["id"].as_str()?.to_string(), Read { last, count: r["mention_count"].as_i64().unwrap_or(0) }))
        })
        .collect()
}

fn is_newer(id: &str, than: &str) -> bool {
    id.parse::<u64>().unwrap_or(0) > than.parse::<u64>().unwrap_or(0)
}

/// The person's own chats READY gives: direct messages and groups with their people. Both shapes are read: people on
/// the chat (`recipients`) or by their ids beside a list of `users`. With what is unread in each, as Discord counts it.
pub(crate) fn chats_of(ready: &Value) -> Vec<NewChat> {
    let users: HashMap<&str, String> = ready["users"].as_array().into_iter().flatten().filter_map(|u| Some((u["id"].as_str()?, name_of(u)))).collect();
    let read = read_in(ready);
    let settings = ready["user_guild_settings"].as_array().or_else(|| ready["user_guild_settings"]["entries"].as_array());
    let muted: HashMap<String, i64> = settings.and_then(|s| s.iter().find(|s| s["guild_id"].is_null())).map(super::servers::own_mutes).unwrap_or_default().into_iter().collect();
    let mut out = Vec::new();
    for c in ready["private_channels"].as_array().into_iter().flatten() {
        let Some(id) = c["id"].as_str() else { continue };
        let people: Vec<(String, String)> = match c["recipients"].as_array() {
            Some(r) => r.iter().map(|u| (u["id"].as_str().unwrap_or_default().to_string(), name_of(u))).collect(),
            None => c["recipient_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|i| (i.to_string(), users.get(i).cloned().unwrap_or_else(|| i.to_string()))).collect(),
        };
        let named = c["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string);
        let group = c["type"].as_u64() == Some(3);
        let last = c["last_message_id"].as_str();
        // Those of a muted chat are not counted by Discord: they are when the chat is read.
        let unread = match (read.get(id), last) {
            (Some(r), Some(last)) if r.last.as_deref().is_some_and(|r| !is_newer(last, r)) => Some(0),
            (Some(r), _) if r.count > 0 => Some(r.count),
            _ => None,
        };
        out.push(NewChat {
            id: id.into(),
            name: named.unwrap_or_else(|| people.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")),
            kind: if group { "group" } else { "direct" }.into(),
            unread,
            newest: last.filter(|_| unread.is_some()).map(time_of),
            read_to: read.get(id).and_then(|r| r.last.clone()),
            muted_until: settings.is_some().then(|| muted.get(id).copied().unwrap_or(0)),
            members: group.then(|| people.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect()),
            extra: (!group).then(|| people.first().map(|(who, _)| json!({ "with": who }))).flatten(),
            ..NewChat::default()
        });
    }
    out
}

/// What is unread in a server's channels: Discord says that there is something, and how often it names the person.
fn unread_in(chats: &mut [NewChat], ready: &Value) {
    let read = read_in(ready);
    let newest: HashMap<&str, &str> = ready["guilds"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| ["channels", "threads"].into_iter().flat_map(|k| g[k].as_array().into_iter().flatten()))
        .filter_map(|c| Some((c["id"].as_str()?, c["last_message_id"].as_str()?)))
        .collect();
    for chat in chats {
        let (Some(read), Some(last)) = (read.get(&chat.id), newest.get(chat.id.as_str())) else { continue };
        let new = read.last.as_deref().is_none_or(|r| is_newer(last, r));
        chat.newest = Some(time_of(last));
        chat.read_to = read.last.clone();
        chat.some = new;
        chat.unread = (!new).then_some(0);
        chat.mentions = Some(if new { read.count } else { 0 });
    }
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

/// Each chat's newest message as READY gives it, and up to where the person read their direct messages and groups: what
/// came there while Demido was away is read now. (A server's channels are read when they are opened: there may be
/// thousands of messages in them.)
fn newest_of(ready: &Value) -> Vec<Newest> {
    let read = read_in(ready);
    let newest = |c: &Value, own: bool| {
        let (chat, id) = (c["id"].as_str()?.to_string(), c["last_message_id"].as_str()?.to_string());
        // Where Discord does not say how far it was read, it is taken for read.
        let state = read.get(&chat).filter(|_| own);
        let read = own.then(|| state.and_then(|r| r.last.clone()).unwrap_or_else(|| id.clone()));
        Some(Newest { mark: Mark { at: time_of(&id), id }, chat, given: false, read, counted: state.is_some_and(|r| r.count > 0) })
    };
    let own = ready["private_channels"].as_array().into_iter().flatten().filter_map(|c| newest(c, true));
    let servers = ready["guilds"].as_array().into_iter().flatten().flat_map(|g| ["channels", "threads"].into_iter().flat_map(|k| g[k].as_array().into_iter().flatten()));
    // A forum's newest is a post of its own, not a message in it.
    own.chain(servers.filter(|c| !matches!(c["type"].as_u64(), Some(15 | 16))).filter_map(|c| newest(c, false))).collect()
}

/// What a connection to the Gateway leaves to the next: its session, and what it told of the servers and of who is in
/// their voice channels, which is not told again when the session goes on.
#[derive(Clone, Default)]
pub struct Before {
    session: Kept,
    servers: super::members::Servers,
    in_voice: Arc<Mutex<HashMap<String, (String, String)>>>,
}

/// The person's account on Discord: what the Gateway tells, kept, until the connection ends. Of the window's orders only
/// those that need what the Gateway told come here; the others are done by REST (`Linked::place_until`).
pub async fn run(gateway: String, client: Client, before: Before, me: String, to: mpsc::Sender<Heard>, mut orders: mpsc::Receiver<Order>) -> Result<()> {
    let (shared, ops) = super::members::Shared::new(&before.servers);
    let listening = listen(gateway, client.clone(), shared.clone(), ops, before, me.clone(), to);
    tokio::pin!(listening);
    loop {
        let order = tokio::select! {
            ended = &mut listening => return ended,
            order = orders.recv() => order,
        };
        match order {
            Some(Order::Ask { what, done, .. }) => {
                let (client, me, shared) = (client.clone(), me.clone(), shared.clone());
                tokio::spawn(async move {
                    let got = answer(&client, Some(&shared), &me, &what, &done).await;
                    done.send(got);
                });
            }
            Some(Order::Fetch { chunks, .. }) => {
                let _ = chunks.try_send(Err(Error::Invalid("Discord's files are fetched whole.".into())));
            }
            Some(Order::Tell { .. }) => {}
            Some(Order::SignOut { done }) => {
                let _ = done.send(());
                return Ok(());
            }
            None => return Ok(()),
        }
    }
}

/// What the Gateway says of a message's reactions: one more, one fewer, all of an emoji gone, or all of them. It says it
/// all, so nothing is asked: a server's messages get reactions faster than a person's account may ask for them.
fn reacted(name: &str, d: &Value, me: &str) -> Heard {
    let s = |k: &str| d[k].as_str().unwrap_or_default().to_string();
    let who = d["user_id"].as_str().map(|who| super::Reactor {
        id: who.into(),
        name: if d["member"]["user"].is_object() { super::members::member_name(&d["member"]) } else { String::new() },
        mine: who == me,
    });
    Heard::Reacted { chat: s("channel_id"), id: s("message_id"), who, emoji: d["emoji"].is_object().then(|| emoji_of(&d["emoji"])), on: name == "MESSAGE_REACTION_ADD" }
}

/// Listens on the Gateway as the person and passes on their chats and what happens in them, until it ends.
async fn listen(gateway: String, client: Client, shared: super::members::Shared, ops: mpsc::UnboundedReceiver<Value>, before: Before, me: String, to: mpsc::Sender<Heard>) -> Result<()> {
    // A person's account needs no intents; no capabilities, so READY comes in its plain shape. It says what it is.
    let identify = json!({ "op": 2, "d": { "token": client.token, "capabilities": 0, "properties": { "os": std::env::consts::OS, "browser": "Demido Studio", "device": "" }, "presence": { "status": "unknown", "since": 0, "activities": [], "afk": false }, "compress": false } });
    let mut gateway = Gateway::open(&gateway, &client.token, identify, before.session.clone()).await?.taking(ops);
    let mut connected = false;
    // The servers' chats, with who is in their voice channels now.
    let seated = |mut chats: Vec<NewChat>, in_voice: &HashMap<String, (String, String)>| {
        for chat in chats.iter_mut().filter(|c| c.kind == "voice") {
            let here: Vec<Value> = in_voice.iter().filter(|(_, (channel, _))| *channel == chat.id).map(|(who, (_, name))| json!({ "id": who, "name": name })).collect();
            chat.members = Some(json!(here));
        }
        chats
    };
    loop {
        let (name, d) = gateway.next().await?;
        // Taken in: signed in anew, or gone on with where the last connection broke.
        if !std::mem::replace(&mut connected, true) && to.send(Heard::Connected).await.is_err() {
            return Ok(());
        }
        let s = |k: &str| d[k].as_str().unwrap_or_default().to_string();
        let heard: Vec<Heard> = match name.as_str() {
            "READY" => {
                let users: HashMap<&str, String> = d["users"].as_array().into_iter().flatten().filter_map(|u| Some((u["id"].as_str()?, name_of(u)))).collect();
                *before.in_voice.lock().unwrap_or_else(|e| e.into_inner()) = d["guilds"].as_array().into_iter().flatten().flat_map(|g| voice_of(g, &users)).collect();
                shared.ready(&d, &me);
                let all = shared.all(&me);
                let mut chats = seated(all.chats, &before.in_voice.lock().unwrap_or_else(|e| e.into_inner()));
                unread_in(&mut chats, &d);
                let mut heard = vec![Heard::Places { places: all.places, whole: true }, Heard::Chats([chats_of(&d), chats].concat())];
                heard.extend(shared.channels().into_iter().map(|(server, all)| Heard::Channels { server, all }));
                heard.push(Heard::Newest(newest_of(&d)));
                heard.push(Heard::Friends);
                heard
            }
            "VOICE_STATE_UPDATE" if d["guild_id"].is_string() => vec![Heard::Chats(moved(&d, &mut before.in_voice.lock().unwrap_or_else(|e| e.into_inner())))],
            "RELATIONSHIP_ADD" | "RELATIONSHIP_UPDATE" => {
                shared.friend_is(&d);
                vec![Heard::Friends]
            }
            "RELATIONSHIP_REMOVE" => {
                shared.friend_was(&s("id"));
                vec![Heard::Friends]
            }
            "GUILD_MEMBERS_CHUNK" => {
                shared.chunk(&d);
                Vec::new()
            }
            "MESSAGE_CREATE" => {
                let mut line = line_of(&d, &me, &shared.my_roles());
                if let (Some(g), Some(who)) = (d["guild_id"].as_str(), d["author"]["id"].as_str()) {
                    shared.saw(g, who);
                    // What the person asked Discord not to count: it is still shown as naming them.
                    let (everyone, roles) = shared.left_out(g);
                    let roles_of = shared.my_roles();
                    let by_name = d["mentions"].as_array().is_some_and(|m| m.iter().any(|u| u["id"] == me.as_str()));
                    let by_role = d["mention_roles"].as_array().is_some_and(|m| m.iter().filter_map(Value::as_str).any(|r| roles_of.contains(r)));
                    if !by_name
                        && (everyone || d["mention_everyone"] != true)
                        && (roles || !by_role)
                        && let Some(e) = line.extra.as_mut().filter(|e| e["for_me"] == true)
                    {
                        e["for_me"] = json!("quietly");
                    }
                }
                // One Demido sent: known by the id it was sent with, also when its answer never came.
                let settled = d["nonce"].as_str().filter(|_| line.mine).map(|sid| Heard::Settled { sid: sid.into(), chat: line.chat.clone(), id: line.id.clone() });
                // A new direct message from someone not in the list yet: named after them. A server's channel is not: it
                // is known by its own name, or by none.
                let direct = d["guild_id"].is_null();
                if direct {
                    shared.own(&line.chat);
                }
                // Writing in a chat reads it, at Discord.
                let mine = line.mine.then(|| Heard::ReadElsewhere { chat: line.chat.clone(), upto: super::ReadTo::Message(line.id.clone()) });
                let chat = NewChat {
                    id: line.chat.clone(),
                    name: if line.mine || !direct { String::new() } else { line.from_name.clone() },
                    kind: if direct { "direct" } else { "channel" }.into(),
                    place: d["guild_id"].as_str().and_then(|g| shared.place(g)),
                    weak: true,
                    ..NewChat::default()
                };
                [Some(Heard::Said { chat, line: Box::new(line), count: true }), settled, mine].into_iter().flatten().collect()
            }
            // Changed words (marked so), or only what Discord added to it (a link's preview): not marked.
            "MESSAGE_UPDATE" if d["author"].is_object() => {
                let line = line_of(&d, &me, &shared.my_roles());
                let mut said = Vec::new();
                if line.edited {
                    // What the new words do not have any more goes with the old ones.
                    let gone = json!({ "for_me": null, "mentions": null, "names": null, "cards": null, "link": null });
                    said.push(Heard::Edit { chat: line.chat.clone(), id: line.id.clone(), text: line.text.clone(), extra: Some(gone) });
                }
                said.push(Heard::Changed { chat: line.chat, id: line.id, media: line.media, extra: line.extra });
                said
            }
            "MESSAGE_DELETE" => vec![Heard::Deleted { chat: s("channel_id"), id: s("id") }],
            "MESSAGE_DELETE_BULK" => d["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|i| Heard::Deleted { chat: s("channel_id"), id: i.into() }).collect(),
            "MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE" | "MESSAGE_REACTION_REMOVE_ALL" | "MESSAGE_REACTION_REMOVE_EMOJI" => {
                vec![reacted(&name, &d, &me)]
            }
            "TYPING_START" if s("user_id") != me => vec![Heard::Typing { chat: s("channel_id"), from_id: s("user_id"), state: "typing".into() }],
            // Marked unread on another of the person's devices, from after a message on.
            "MESSAGE_ACK" if d["manual"] == true => vec![Heard::UnreadAfter { chat: s("channel_id"), id: s("message_id") }],
            // Read there, up to a message.
            "MESSAGE_ACK" => vec![Heard::ReadElsewhere { chat: s("channel_id"), upto: d["message_id"].as_str().map_or(super::ReadTo::All, |m| super::ReadTo::Message(m.into())) }],
            "PRESENCE_UPDATE" => match d["user"]["id"].as_str() {
                Some(who) => {
                    shared.presence(who, d["status"].as_str().unwrap_or("offline"));
                    vec![Heard::Presence { who: who.into(), online: !matches!(d["status"].as_str(), Some("offline" | "invisible") | None), last_seen: None }]
                }
                None => Vec::new(),
            },
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" if d["guild_id"].is_null() => {
                shared.own(&s("id"));
                vec![Heard::Chats(chats_of(&json!({ "private_channels": [d.clone()] })))]
            }
            // A server the person joined on another device, or one Discord could not reach when the account connected.
            "GUILD_CREATE" => {
                let one = json!({ "guilds": [d.clone()] });
                before.in_voice.lock().unwrap_or_else(|e| e.into_inner()).extend(voice_of(&d, &HashMap::new()));
                shared.joined(&one, &me);
                let now = shared.worked_out(&s("id"), &me);
                let chats = seated(now.chats, &before.in_voice.lock().unwrap_or_else(|e| e.into_inner()));
                vec![Heard::Places { places: now.places, whole: false }, Heard::Chats(chats), Heard::Newest(newest_of(&one))]
            }
            // One Discord cannot reach for a while is still theirs.
            "GUILD_DELETE" if d["unavailable"] == true => Vec::new(),
            "GUILD_DELETE" => {
                shared.left(&s("id"));
                vec![Heard::PlaceGone(s("id"))]
            }
            "CHANNEL_DELETE" | "THREAD_DELETE" => {
                let mut heard = vec![Heard::ChatGone(s("id"))];
                if let Some(server) = shared.take(&name, &d, &me) {
                    heard.push(Heard::Places { places: shared.worked_out(&server, &me).places, whole: false });
                }
                heard
            }
            // Discord does not send everything written in a big server: it says now and then where there is something new.
            "CHANNEL_UNREAD_UPDATE" => {
                let new: Vec<(&str, &str)> = d["channel_unread_updates"].as_array().into_iter().flatten().filter_map(|c| Some((c["id"].as_str()?, c["last_message_id"].as_str()?))).collect();
                let of = |id: &str| shared.chat(id, &me).filter(|c| c.kind != "forum");
                let newest = new
                    .iter()
                    .filter(|(id, _)| of(id).is_some())
                    .map(|(chat, id)| Newest { mark: Mark { at: time_of(id), id: (*id).into() }, chat: (*chat).into(), given: false, read: None, counted: true })
                    .collect();
                let chats = new.iter().filter_map(|(id, last)| shared.chat(id, &me).map(|c| NewChat { some: true, newest: Some(time_of(last)), ..c })).collect();
                vec![Heard::Chats(chats), Heard::Newest(newest)]
            }
            // The person's own chats muted, on another device.
            "USER_GUILD_SETTINGS_UPDATE" if d["guild_id"].is_null() => {
                let muted = super::servers::own_mutes(&d).into_iter().filter(|(id, _)| shared.is_own(id)).map(|(id, until)| NewChat { id, muted_until: Some(until), ..NewChat::default() });
                vec![Heard::Chats(muted.collect())]
            }
            "USER_SETTINGS_UPDATE" => {
                shared.take(&name, &d, &me);
                vec![Heard::Places { places: shared.all(&me).places, whole: false }]
            }
            // Someone voted, or took it back: the message says how many now.
            "MESSAGE_POLL_VOTE_ADD" | "MESSAGE_POLL_VOTE_REMOVE" => {
                vec![Heard::Voted { chat: s("channel_id"), id: s("message_id"), option: d["answer_id"].to_string(), mine: s("user_id") == me, on: name.ends_with("ADD") }]
            }
            // Anything else of a server: a channel or a thread made or named anew, its roles, its emoji, what was muted.
            _ => match shared.take(&name, &d, &me) {
                Some(server) => {
                    let now = shared.worked_out(&server, &me);
                    let chats = seated(now.chats, &before.in_voice.lock().unwrap_or_else(|e| e.into_inner()));
                    vec![Heard::Places { places: now.places, whole: false }, Heard::Chats(chats)]
                }
                None => Vec::new(),
            },
        };
        let heard = heard.into_iter().filter(|h| !matches!(h, Heard::Chats(c) if c.is_empty()) && !matches!(h, Heard::Places { places, whole: false } if places.is_empty()));
        for h in heard {
            if to.send(h).await.is_err() {
                return Ok(());
            }
        }
    }
}

/// Someone came into a server's voice channel, or left one: the people of the channels it changes.
fn moved(d: &Value, in_voice: &mut HashMap<String, (String, String)>) -> Vec<NewChat> {
    let who = d["user_id"].as_str().unwrap_or_default().to_string();
    let before = in_voice.get(&who).map(|(c, _)| c.clone());
    let name = d["member"]["user"].as_object().map(|_| name_of(&d["member"]["user"])).or_else(|| in_voice.get(&who).map(|(_, n)| n.clone())).unwrap_or_else(|| who.clone());
    let after = d["channel_id"].as_str().map(str::to_string);
    match &after {
        Some(channel) => in_voice.insert(who, (channel.clone(), name)),
        None => in_voice.remove(&who),
    };
    [before, after]
        .into_iter()
        .flatten()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|channel| {
            let here: Vec<Value> = in_voice.iter().filter(|(_, (c, _))| *c == channel).map(|(who, (_, name))| json!({ "id": who, "name": name })).collect();
            NewChat { id: channel, kind: "voice".into(), members: Some(json!(here)), ..NewChat::default() }
        })
        .collect()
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
        let none = HashSet::new();
        let line = line_of(&m, "7", &none);
        let media = line.media.unwrap();
        assert_eq!((media["kind"].as_str(), media["name"].as_str(), media["width"].as_u64()), (Some("image"), Some("heron.png"), Some(640)));
        assert_eq!(line.text, "Look");
        assert_eq!(line.extra.as_ref().unwrap()["more"][0]["name"], "notes.pdf", "its second file");
        assert_eq!(line.extra.as_ref().unwrap()["for_me"], true, "it names the person");
        assert_eq!(line.quote.unwrap()["text"], "Tea?");
        let given: Vec<(Option<bool>, Option<u64>)> = line.reactions.iter().map(|r| (r["mine"].as_bool(), r["count"].as_u64())).collect();
        assert_eq!(given, [(Some(true), None), (Some(false), Some(2)), (Some(false), Some(1))], "the person's own, two others, and one");
        assert!(line.reactions.iter().any(|r| r["emoji"] == "<:heron:55>"));
        assert!(line.edited && !line.mine);
        assert_eq!(line.extra.as_ref().unwrap()["link"]["title"], "The marsh");
        assert!(line.raw.is_some());

        // A bot's frame is shown whole, with where its title leads; its picture comes from Discord's own proxy alone.
        let frame = |proxy: &str| {
            json!({ "id": "15", "channel_id": "c", "content": "", "author": { "id": "9" }, "embeds": [
            { "type": "link", "url": "https://example.org/a", "title": "A page" },
            { "type": "rich", "title": "Water level", "description": "**0.42 m**", "url": "https://example.org/water", "image": { "url": "https://example.org/level.png", "proxy_url": proxy },
              "fields": [{ "name": "Yesterday", "value": "0.47 m", "inline": true }, { "name": "Note", "value": "falling" }] },
        ] })
        };
        let at_discord = "https://images-ext-1.discordapp.net/external/x/https/example.org/level.png";
        let extra = line_of(&frame(at_discord), "7", &none).extra.unwrap();
        let card = &extra["cards"][0];
        assert_eq!((card["title"].as_str(), card["url"].as_str(), card["photo"].as_bool()), (Some("Water level"), Some("https://example.org/water"), Some(true)), "{extra}");
        assert_eq!((card["fields"][0]["inline"].as_bool(), card["fields"][1]["inline"].as_bool()), (Some(true), Some(false)));
        assert!(extra["link"]["title"] == "A page" && extra["link"].get("photo").is_none(), "{extra}");
        let client = Client::new("https://discord.com/api/v10", "t");
        assert!(client.proxied(at_discord));
        for not in [
            "https://example.org/level.png",
            "https://evil.example/.discordapp.net/a",
            "https://media.discordapp.net@evil.example/a",
            "https://evil.example#.discordapp.net",
            "http://media.discordapp.net/a",
            "https://notdiscordapp.net/a",
            "level.png",
        ] {
            assert!(!client.proxied(not), "{not}");
        }

        // A voice message: its waveform drawn as the window draws one, 0 to 100.
        let voice = json!({ "id": "13", "channel_id": "dm-1", "flags": VOICE_MESSAGE, "author": { "id": "7" }, "content": "",
            "attachments": [{ "id": "v", "filename": "voice-message.ogg", "content_type": "audio/ogg", "duration_secs": 4.6, "waveform": base64::engine::general_purpose::STANDARD.encode([0u8, 255, 128]) }] });
        let media = line_of(&voice, "7", &none).media.unwrap();
        assert_eq!((media["kind"].as_str(), media["seconds"].as_u64()), (Some("voice"), Some(5)));
        assert_eq!(base64::engine::general_purpose::STANDARD.decode(media["waveform"].as_str().unwrap()).unwrap(), [0, 100, 50]);
        assert_eq!(waveform_in(&base64::engine::general_purpose::STANDARD.encode([0u8, 100, 50])).map(|w| base64::engine::general_purpose::STANDARD.decode(w).unwrap()), Some(vec![0, 255, 127]));
        // Someone joining is said by Discord, not a message.
        let joined = line_of(&json!({ "id": "14", "channel_id": "c", "type": 7, "content": "", "author": { "id": "9", "global_name": "Charles" } }), "7", &none);
        assert_eq!((joined.text.as_str(), joined.extra.unwrap()["service"].as_bool()), ("Charles joined", Some(true)));
    }
}
