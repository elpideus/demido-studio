//! Telegram in full (DECISIONS G27, G30): what Telegram's own apps do, through `grammers`, answering the same
//! orders WhatsApp's helper answers (`linked/whatsapp.rs`), so the window and the models use one way for both.
//!
//! A message is read with what it carries (photos and videos with their thumbnails, GIFs, round videos, voice
//! messages with their waveform, audio, documents, stickers of every kind, places, contacts, polls with their
//! votes), what it holds beside (its formatting, a bot's buttons, its link's preview, the album it is in, how many
//! saw it), what it answers, its reactions, and whether it was edited or forwarded; a service message (someone
//! joined, a name changed, a call) says what happened. A file is fetched in chunks, several at once and in order,
//! so a video plays as it comes and from where it is moved to (`fetch`); nothing waits behind a download.
//!
//! What is done for the person: words, replies, photos, videos and files with a caption, voice messages, stickers
//! and GIFs (their own sets, recent and saved), forwarding, reactions, votes, a bot's buttons, editing, deleting
//! (for everyone or for themselves), pinning messages, marking a chat read or unread, typing and recording,
//! pinning, archiving, muting, clearing and deleting a chat, blocking, finding a chat by username or number, the
//! person's folders and contacts, a chat's older messages, a group's members, someone's about text and picture.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt as _;
use grammers_client::media::{Attribute, Downloadable, Media, PhotoSize};
use grammers_client::message::InputMessage;
use grammers_client::peer::Peer;
use grammers_client::tl;
use grammers_client::{Client, InvocationError};
use grammers_session::types::{PeerId, PeerRef};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::history::is_channel;
use super::orders::{Reply, given_up};
use super::sends::{Like, Look, not_found_again, nth_random_id};
use super::{Heard, Line, NewChat};
use crate::{Error, Result, refused};

pub fn chat_id(peer: PeerId) -> String {
    peer.bot_api_dialog_id_unchecked().to_string()
}

pub(super) fn net<E: std::fmt::Display + 'static>(e: E) -> Error {
    let asked = (&e as &dyn std::any::Any).downcast_ref::<InvocationError>();
    match asked.and_then(too_fast) {
        Some(wait) => Error::too_fast("Telegram", wait),
        // It said nothing: the connection broke, or never came to be.
        None => Error::Net(match asked {
            Some(InvocationError::Rpc(r)) => refused::telegram(&r.name, r.code),
            Some(e @ (InvocationError::Io(_) | InvocationError::Transport(_) | InvocationError::Dropped(_))) => return refused::not_reached("Telegram", e),
            _ => refused::telegram(&e.to_string(), 0),
        }),
    }
}

/// How long Telegram asks to be left alone, where that is what it answers (`FLOOD_WAIT_420`, `SLOWMODE_WAIT_30`). Up to a
/// minute the library waits by itself; a longer one comes here.
fn too_fast(e: &InvocationError) -> Option<Duration> {
    match e {
        InvocationError::Rpc(r) if r.code == 420 || r.name.ends_with("_WAIT") => r.value.map(|s| Duration::from_secs(s.into())),
        _ => None,
    }
}

/// Whether Telegram ended this sign-in, by what it answered: nothing works with it any more.
pub(super) fn signed_out(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(r) if r.code == 401 || r.name == "AUTH_KEY_DUPLICATED")
}

/// What became of a message whose sending ended in an error: Telegram said no, and it did not go; or the connection broke,
/// or Telegram itself failed, and nobody knows.
fn went_or_not(e: InvocationError) -> Error {
    match e {
        InvocationError::Rpc(ref r) if r.code.abs() < 500 => net(e),
        InvocationError::Session(_) | InvocationError::InvalidDc | InvocationError::Authentication(_) => net(e),
        _ => refused::broke_sending("Telegram", &e.to_string(), "Look in the chat. If you send it again from here, it still arrives only once."),
    }
}

/// Telegram has a message sent with this id already: the first try arrived.
fn sent_already(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(r) if r.name == "RANDOM_ID_DUPLICATE")
}

/// Said just before something goes: from here on it cannot be given up (`orders.rs`).
fn begin(done: &Reply<Value>) -> Result<()> {
    if done.begin() { Ok(()) } else { Err(given_up()) }
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn unb64(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

/// Telegram's waveform: 5-bit values, packed. Out as 0 to 100, as the window draws them.
pub(super) fn waveform_out(packed: &[u8]) -> Vec<u8> {
    let count = packed.len() * 8 / 5;
    (0..count)
        .map(|i| {
            let bit = i * 5;
            let (byte, shift) = (bit / 8, bit % 8);
            let word = u16::from(packed[byte]) | (u16::from(packed.get(byte + 1).copied().unwrap_or(0)) << 8);
            (((word >> shift) & 0x1F) as u32 * 100 / 31) as u8
        })
        .collect()
}

/// Values from 0 to 100, packed as Telegram's 5-bit waveform.
pub(super) fn waveform_in(values: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; (values.len() * 5).div_ceil(8) + 1];
    for (i, v) in values.iter().enumerate() {
        let five = (u32::from(*v).min(100) * 31 / 100) as u16;
        let bit = i * 5;
        let (byte, shift) = (bit / 8, bit % 8);
        out[byte] |= (five << shift) as u8;
        if shift > 3 {
            out[byte + 1] |= (five >> (8 - shift)) as u8;
        }
    }
    out.truncate((values.len() * 5).div_ceil(8));
    out
}

/* ───────── files: where one is, and its chunks ───────── */

/// Where a file is at Telegram, how big it is and in which data centre: a message's file, one of its thumbnails,
/// a sticker or a GIF of the person's sets.
#[derive(Clone)]
pub struct Located {
    location: tl::enums::InputFileLocation,
    size: Option<usize>,
    dc: Option<i32>,
}

impl Downloadable for Located {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        Some(self.location.clone())
    }
    fn size(&self) -> Option<usize> {
        self.size
    }
    fn dc_id(&self) -> Option<i32> {
        self.dc
    }
}

impl Located {
    fn of(d: &impl Downloadable) -> Option<Self> {
        Some(Self { location: d.to_raw_input_location()?, size: d.size(), dc: d.dc_id() })
    }

    /// A document (a sticker, a GIF), or one of its thumbnails by its type (`m`: 320 pixels).
    fn document(d: &tl::types::Document, thumb: Option<&str>) -> Self {
        let location = tl::types::InputDocumentFileLocation { id: d.id, access_hash: d.access_hash, file_reference: d.file_reference.clone(), thumb_size: thumb.unwrap_or("").into() };
        Self { location: location.into(), size: if thumb.is_none() { Some(d.size as usize) } else { None }, dc: Some(d.dc_id) }
    }
}

/// The size of a chunk: Telegram's largest. Several are asked for at once, never more than `CHUNKS` for all files.
const CHUNK: u64 = 512 * 1024;
static CHUNKS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);

/// A file's chunks from the `first` on, four asked for at once and given in order, until the file ends. Not
/// `patient` (a thumbnail, which has a smaller stand-in), a chunk Telegram is slow to give is not asked again.
fn chunks(client: &Client, file: &Located, first: u64, patient: bool) -> impl futures_util::Stream<Item = Result<Vec<u8>>> + Send + 'static {
    let total = file.size.map(|s| (s as u64).div_ceil(CHUNK)).unwrap_or(u64::MAX);
    let (client, file) = (client.clone(), file.clone());
    futures_util::stream::iter(first..total)
        .map(move |k| {
            let (client, file) = (client.clone(), file.clone());
            async move {
                let _turn = CHUNKS.acquire().await.map_err(|e| Error::Other(e.to_string()))?;
                // Telegram answers "-503 Timeout" when its storage is slow; its own apps ask again, and so does Demido.
                let mut wait = Duration::from_millis(300);
                for attempt in 0.. {
                    let mut part = client.iter_download(&file).skip_chunks(k as i32);
                    match part.next().await {
                        Ok(chunk) => return Ok(chunk),
                        Err(e) if patient && attempt < 6 && (e.to_string().contains("Timeout") || e.to_string().contains("-503")) => {
                            tokio::time::sleep(wait).await;
                            wait *= 2;
                        }
                        Err(e) => return Err(net(e)),
                    }
                }
                unreachable!()
            }
        })
        .buffered(4)
        .take_while(|r| std::future::ready(!matches!(r, Ok(None))))
        .map(|r| r.map(Option::unwrap_or_default))
}

/// A whole file, written where it is to go.
async fn save(client: &Client, file: &Located, path: &str, patient: bool) -> Result<u64> {
    use tokio::io::AsyncWriteExt;
    if let Some(dir) = std::path::Path::new(path).parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let mut out = tokio::fs::File::create(path).await?;
    let mut all = std::pin::pin!(chunks(client, file, 0, patient));
    let mut written = 0u64;
    while let Some(chunk) = all.next().await {
        let chunk = chunk?;
        out.write_all(&chunk).await?;
        written += chunk.len() as u64;
    }
    out.flush().await?;
    Ok(written)
}

/// A message's file from a byte on, as it comes, until the window stops wanting it (`chunks` is dropped).
pub async fn fetch(client: Client, peer: PeerRef, id: i32, from: u64, out: mpsc::Sender<Result<Vec<u8>>>) {
    let went = async {
        let m = client.get_messages_by_id(peer, &[id]).await.map_err(net)?.into_iter().flatten().next().ok_or_else(|| Error::NotFound("Telegram has no such message any more.".into()))?;
        let media = m.media().ok_or_else(|| Error::NotFound("This message carries no file.".into()))?;
        let file = Located::of(&media).ok_or_else(|| Error::NotFound("This file cannot be fetched.".into()))?;
        let mut skip = (from % CHUNK) as usize;
        let mut all = std::pin::pin!(chunks(&client, &file, from / CHUNK, true));
        while let Some(chunk) = all.next().await {
            let mut chunk = chunk?;
            if skip > 0 {
                chunk.drain(..skip.min(chunk.len()));
                skip = 0;
            }
            if out.send(Ok(chunk)).await.is_err() {
                break;
            }
        }
        Ok::<(), Error>(())
    }
    .await;
    if let Err(e) = went {
        let _ = out.send(Err(e)).await;
    }
}

/* ───────── what a message carries ───────── */

/// A photo's or a document's thumbnails: the tiny one in the message (a JPEG, base64), the type of the one to
/// show in a bubble (`x` for a photo, 800 pixels; `m` for a document, 320), and the photo's own size.
fn thumbs_of(sizes: &[PhotoSize], largest: u32) -> (Option<String>, Option<String>, Option<(i32, i32)>) {
    let tiny = sizes.iter().find(|s| matches!(s, PhotoSize::Stripped(_) | PhotoSize::Cached(_))).and_then(Downloadable::to_data).filter(|d| !d.is_empty()).map(|d| b64(&d));
    let dims = |s: &PhotoSize| match s {
        PhotoSize::Size(x) => Some((x.width, x.height)),
        PhotoSize::Progressive(x) => Some((x.width, x.height)),
        _ => None,
    };
    let sized: Vec<(&PhotoSize, (i32, i32))> = sizes.iter().filter_map(|s| dims(s).map(|d| (s, d))).collect();
    let full = sized.iter().map(|(_, d)| *d).max_by_key(|(w, h)| (*w as i64) * (*h as i64));
    let shown = sized
        .iter()
        .filter(|(_, (w, h))| (*w).max(*h) as u32 <= largest)
        .max_by_key(|(_, (w, h))| (*w as i64) * (*h as i64))
        .or_else(|| sized.iter().min_by_key(|(_, (w, _))| *w))
        .map(|(s, _)| s.photo_type());
    (tiny, shown, full)
}

fn attributes(d: &grammers_client::media::Document) -> Vec<tl::enums::DocumentAttribute> {
    match &d.raw.document {
        Some(tl::enums::Document::Document(doc)) => doc.attributes.clone(),
        _ => Vec::new(),
    }
}

/// A sticker's or a GIF's own document, as the window lists one to send: its id, what it is, its emoji.
fn document_json(d: &tl::types::Document) -> Value {
    let mut emoji = String::new();
    let (mut w, mut h, mut seconds, mut tinted) = (None, None, None, false);
    for a in &d.attributes {
        match a {
            tl::enums::DocumentAttribute::Sticker(s) => emoji = s.alt.clone(),
            // A custom emoji: `text_color`, drawn in the colour of the words around it.
            tl::enums::DocumentAttribute::CustomEmoji(c) => (emoji, tinted) = (c.alt.clone(), c.text_color),
            tl::enums::DocumentAttribute::ImageSize(s) => (w, h) = (Some(s.w), Some(s.h)),
            tl::enums::DocumentAttribute::Video(v) => (w, h, seconds) = (Some(v.w), Some(v.h), Some(v.duration.round() as u64)),
            _ => {}
        }
    }
    let format = match d.mime_type.as_str() {
        "application/x-tgsticker" => "tgs",
        "video/webm" => "webm",
        "video/mp4" => "mp4",
        _ => "webp",
    };
    json!({ "id": d.id.to_string(), "mime": d.mime_type, "size": d.size, "emoji": emoji, "format": format, "width": w, "height": h, "seconds": seconds, "tinted": tinted })
}

/// A poll: its question, each answer with its votes, who voted for what where Telegram says it.
fn poll_json(poll: &tl::types::Poll, results: &tl::types::PollResults) -> Value {
    let text = |t: &tl::enums::TextWithEntities| match t {
        tl::enums::TextWithEntities::Entities(t) => t.text.clone(),
    };
    let counted: HashMap<Vec<u8>, (i32, bool, bool)> =
        results.results.iter().flatten().map(|tl::enums::PollAnswerVoters::Voters(v)| (v.option.clone(), (v.voters.unwrap_or(0), v.chosen, v.correct))).collect();
    let answers: Vec<Value> = poll
        .answers
        .iter()
        .filter_map(|a| match a {
            tl::enums::PollAnswer::Answer(a) => {
                let (voters, chosen, correct) = counted.get(&a.option).copied().unwrap_or((0, false, false));
                Some(json!({ "text": text(&a.text), "option": b64(&a.option), "voters": voters, "chosen": chosen, "correct": correct }))
            }
            _ => None,
        })
        .collect();
    json!({
        "kind": "poll", "question": text(&poll.question), "answers": answers, "total": results.total_voters.unwrap_or(0),
        "closed": poll.closed, "quiz": poll.quiz, "multiple": poll.multiple_choice, "public": poll.public_voters,
        "voted": counted.values().any(|(_, chosen, _)| *chosen), "solution": results.solution,
    })
}

/// What a Telegram message carries, as the window shows it.
fn media_of(raw: &tl::types::Message) -> Option<Value> {
    if let Some(tl::enums::MessageMedia::Poll(p)) = &raw.media {
        let tl::enums::Poll::Poll(poll) = &p.poll;
        let tl::enums::PollResults::Results(results) = &p.results;
        return Some(poll_json(poll, results));
    }
    media_json(Media::from_raw(raw.media.clone()?)?)
}

/// What a photo, a document, a sticker, a contact or a place is, as the window shows it (a message's, a story's).
fn media_json(media: Media) -> Option<Value> {
    match media {
        Media::Photo(p) => {
            let (tiny, shown, full) = thumbs_of(&p.thumbs(), 1280);
            Some(json!({ "kind": "image", "mime": "image/jpeg", "size": p.size(), "width": full.map(|f| f.0), "height": full.map(|f| f.1), "thumb": tiny, "preview": shown }))
        }
        Media::Sticker(s) => {
            let d = &s.document;
            let mime = d.mime_type().unwrap_or("image/webp");
            let format = match mime {
                "application/x-tgsticker" => "tgs",
                "video/webm" => "webm",
                _ => "webp",
            };
            let (w, h) = d.resolution().unzip();
            let (tiny, _, _) = thumbs_of(&d.thumbs(), 320);
            Some(json!({ "kind": "sticker", "mime": mime, "size": d.size(), "emoji": s.emoji(), "animated": s.is_animated(), "format": format, "width": w, "height": h, "thumb": tiny }))
        }
        Media::Document(d) => {
            let attrs = attributes(&d);
            let mime = d.mime_type().unwrap_or_default().to_string();
            let (w, h) = d.resolution().unzip();
            let seconds = d.duration().map(|s| s.round() as u64);
            let (tiny, shown, _) = thumbs_of(&d.thumbs(), 320);
            for a in &attrs {
                if let tl::enums::DocumentAttribute::Audio(audio) = a {
                    if audio.voice {
                        return Some(json!({ "kind": "voice", "mime": mime, "size": d.size(), "seconds": audio.duration, "waveform": audio.waveform.as_deref().map(|w| b64(&waveform_out(w))) }));
                    }
                    let name = d.name().filter(|n| !n.is_empty()).map(str::to_string).or(audio.title.clone());
                    return Some(json!({ "kind": "audio", "mime": mime, "size": d.size(), "seconds": audio.duration, "name": name, "performer": audio.performer, "thumb": tiny, "preview": shown }));
                }
            }
            let gif = attrs.iter().any(|a| matches!(a, tl::enums::DocumentAttribute::Animated));
            let (round, streaming) = attrs
                .iter()
                .find_map(|a| match a {
                    tl::enums::DocumentAttribute::Video(v) => Some((v.round_message, v.supports_streaming)),
                    _ => None,
                })
                .unwrap_or((false, false));
            if gif || mime.starts_with("video/") {
                return Some(json!({
                    "kind": if gif { "gif" } else { "video" }, "mime": mime, "size": d.size(), "seconds": seconds, "width": w, "height": h,
                    "thumb": tiny, "preview": shown, "round": round, "streaming": streaming,
                }));
            }
            if mime.starts_with("image/") && !mime.contains("svg") {
                return Some(json!({ "kind": "image", "mime": mime, "size": d.size(), "width": w, "height": h, "name": d.name(), "thumb": tiny, "preview": shown }));
            }
            Some(json!({ "kind": "document", "mime": mime, "size": d.size(), "name": d.name().filter(|n| !n.is_empty()).unwrap_or("file"), "thumb": tiny, "preview": shown }))
        }
        Media::Contact(c) => Some(
            json!({ "kind": "contact", "name": format!("{} {}", c.first_name(), c.last_name()).trim(), "vcard": if c.vcard().is_empty() { format!("TEL:{}", c.phone_number()) } else { c.vcard().to_string() } }),
        ),
        Media::Geo(g) => Some(json!({ "kind": "location", "lat": g.latitue(), "lng": g.longitude() })),
        Media::GeoLive(g) => Some(json!({ "kind": "location", "lat": g.geo.as_ref().map(|x| x.latitue()), "lng": g.geo.as_ref().map(|x| x.longitude()), "live": true })),
        Media::Venue(v) => Some(json!({ "kind": "location", "lat": v.geo.as_ref().map(|x| x.latitue()), "lng": v.geo.as_ref().map(|x| x.longitude()), "name": v.title(), "address": v.address() })),
        _ => None,
    }
}

/// The words of a die, which carries none of its own.
fn words_of(raw: &tl::types::Message) -> String {
    match raw.media.clone().and_then(Media::from_raw) {
        Some(Media::Dice(d)) => format!("{} {}", d.emoji(), d.value()),
        Some(Media::Poll(_)) => String::new(),
        _ => raw.message.clone(),
    }
}

/// A message's formatting: bold, italic, links behind words, mentions, code, spoilers, quotes (UTF-16 units).
fn entities_of(entities: &[tl::enums::MessageEntity]) -> Vec<Value> {
    use tl::enums::MessageEntity as E;
    entities
        .iter()
        .filter_map(|e| {
            let (kind, offset, length, more) = match e {
                E::Bold(x) => ("bold", x.offset, x.length, json!({})),
                E::Italic(x) => ("italic", x.offset, x.length, json!({})),
                E::Underline(x) => ("underline", x.offset, x.length, json!({})),
                E::Strike(x) => ("strike", x.offset, x.length, json!({})),
                E::Code(x) => ("code", x.offset, x.length, json!({})),
                E::Pre(x) => ("pre", x.offset, x.length, json!({ "language": x.language })),
                E::Spoiler(x) => ("spoiler", x.offset, x.length, json!({})),
                E::Blockquote(x) => ("quote", x.offset, x.length, if x.collapsed { json!({ "folded": true }) } else { json!({}) }),
                E::TextUrl(x) => ("link", x.offset, x.length, json!({ "url": x.url })),
                E::Url(x) => ("url", x.offset, x.length, json!({})),
                E::Email(x) => ("email", x.offset, x.length, json!({})),
                E::Phone(x) => ("phone", x.offset, x.length, json!({})),
                E::Mention(x) => ("mention", x.offset, x.length, json!({})),
                E::MentionName(x) => ("mention", x.offset, x.length, json!({ "id": chat_id(PeerId::user_unchecked(x.user_id)) })),
                E::Hashtag(x) => ("hashtag", x.offset, x.length, json!({})),
                E::Cashtag(x) => ("hashtag", x.offset, x.length, json!({})),
                E::BotCommand(x) => ("command", x.offset, x.length, json!({})),
                // One of Telegram's custom emoji, drawn in place of the emoji its words hold (DECISIONS G51).
                E::CustomEmoji(x) => ("emoji", x.offset, x.length, json!({ "id": x.document_id.to_string() })),
                _ => return None,
            };
            let mut v = json!({ "kind": kind, "offset": offset, "length": length });
            for (k, x) in more.as_object().into_iter().flatten() {
                v[k] = x.clone();
            }
            Some(v)
        })
        .collect()
}

/// A message's formatting as the person gave it, for Telegram: what `entities_of` reads, the other way. A mention of
/// someone without a username is their account, behind their name. What Telegram finds by itself (an address, a username)
/// is not said.
fn entities_in(known: &Known, all: &Value) -> Option<Vec<tl::enums::MessageEntity>> {
    use tl::types as t;
    let out: Vec<tl::enums::MessageEntity> = all
        .as_array()?
        .iter()
        .filter_map(|e| {
            let at = |k: &str| e[k].as_i64().and_then(|n| i32::try_from(n).ok()).filter(|n| *n >= 0);
            let (offset, length) = (at("offset")?, at("length").filter(|l| *l > 0)?);
            Some(match e["kind"].as_str()? {
                "bold" => t::MessageEntityBold { offset, length }.into(),
                "italic" => t::MessageEntityItalic { offset, length }.into(),
                "underline" => t::MessageEntityUnderline { offset, length }.into(),
                "strike" => t::MessageEntityStrike { offset, length }.into(),
                "spoiler" => t::MessageEntitySpoiler { offset, length }.into(),
                "code" => t::MessageEntityCode { offset, length }.into(),
                "pre" => t::MessageEntityPre { offset, length, language: text(e, "language") }.into(),
                "quote" => t::MessageEntityBlockquote { collapsed: e["folded"] == true, offset, length }.into(),
                "link" => t::MessageEntityTextUrl { offset, length, url: text(e, "url") }.into(),
                "mention" => t::InputMessageEntityMentionName { offset, length, user_id: known.peer_opt(e["id"].as_str()?)?.into() }.into(),
                "emoji" => t::MessageEntityCustomEmoji { offset, length, document_id: e["id"].as_str()?.parse().ok()? }.into(),
                _ => return None,
            })
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

/// A bot's buttons under its message, row by row; and its reply keyboard, which stands in for the keyboard.
fn buttons_of(markup: &tl::enums::ReplyMarkup) -> (Option<Value>, Option<Value>) {
    use tl::enums::InlineButtonType as B;
    match markup {
        tl::enums::ReplyMarkup::ReplyInlineMarkup(m) => {
            let rows: Vec<Value> = m
                .rows
                .iter()
                .map(|tl::enums::KeyboardInlineButtonRow::Row(r)| {
                    Value::from(
                        r.buttons
                            .iter()
                            .map(|tl::enums::KeyboardInlineButton::Button(b)| match &b.r#type {
                                B::Url(u) => json!({ "text": b.text, "kind": "url", "url": u.url }),
                                B::UrlAuth(u) => json!({ "text": b.text, "kind": "url", "url": u.url }),
                                B::WebView(u) => json!({ "text": b.text, "kind": "url", "url": u.url }),
                                B::Callback(c) => json!({ "text": b.text, "kind": "callback", "data": b64(&c.data), "password": c.requires_password }),
                                B::Copy(c) => json!({ "text": b.text, "kind": "copy", "copy": c.copy_text }),
                                B::SwitchInline(s) => json!({ "text": b.text, "kind": "inline", "query": s.query }),
                                B::Disabled => json!({ "text": b.text, "kind": "disabled" }),
                                _ => json!({ "text": b.text, "kind": "app" }),
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .collect();
            (Some(Value::from(rows)), None)
        }
        tl::enums::ReplyMarkup::ReplyKeyboardMarkup(k) => {
            let rows: Vec<Value> = k
                .rows
                .iter()
                .map(|tl::enums::KeyboardButtonRow::Row(r)| Value::from(r.buttons.iter().map(|tl::enums::KeyboardButton::Button(b)| json!({ "text": b.text })).collect::<Vec<_>>()))
                .collect();
            (None, Some(json!({ "rows": rows, "once": k.single_use, "placeholder": k.placeholder })))
        }
        tl::enums::ReplyMarkup::ReplyKeyboardHide(_) => (None, Some(json!({ "hide": true }))),
        _ => (None, None),
    }
}

/// A link's preview, as the message shows it under its words.
fn link_of(media: &tl::enums::MessageMedia) -> Option<Value> {
    let tl::enums::MessageMedia::WebPage(w) = media else { return None };
    let tl::enums::WebPage::Page(p) = &w.webpage else { return None };
    let photo = p.photo.clone().map(grammers_client::media::Photo::from_raw);
    let (tiny, shown, full) = photo.as_ref().map(|ph| thumbs_of(&ph.thumbs(), 800)).unwrap_or((None, None, None));
    Some(json!({
        "url": p.url, "site": p.site_name, "title": p.title, "description": p.description, "kind": p.r#type,
        "thumb": tiny, "photo": shown, "width": full.map(|f| f.0), "height": full.map(|f| f.1), "large": p.has_large_media || w.force_large_media,
    }))
}

/// What a message holds beside its words and its file.
fn extra_of(raw: &tl::types::Message) -> Value {
    let mut extra = json!({});
    if let Some(e) = raw.entities.as_ref().map(|e| entities_of(e)).filter(|e| !e.is_empty()) {
        extra["entities"] = e.into();
    }
    if let Some(markup) = &raw.reply_markup {
        let (buttons, keyboard) = buttons_of(markup);
        if let Some(b) = buttons {
            extra["buttons"] = b;
        }
        if let Some(k) = keyboard {
            extra["keyboard"] = k;
        }
    }
    if let Some(link) = raw.media.as_ref().and_then(link_of) {
        extra["link"] = link;
    }
    if let Some(album) = raw.grouped_id {
        extra["album"] = album.to_string().into();
    }
    if let Some(views) = raw.views {
        extra["views"] = views.into();
    }
    if raw.mentioned && !raw.out {
        extra["for_me"] = true.into();
    }
    if raw.post {
        extra["post"] = true.into();
        if let Some(a) = &raw.post_author {
            extra["author"] = a.clone().into();
        }
    }
    if let Some(topic) = topic_of(raw.reply_to.as_ref()) {
        extra["topic"] = topic.to_string().into();
    }
    // A channel's post that others comment on, in the channel's discussion group (DECISIONS G39).
    if let Some(tl::enums::MessageReplies::Replies(r)) = &raw.replies
        && r.comments
        && let Some(group) = r.channel_id
    {
        extra["comments"] = json!({ "count": r.replies, "group": chat_id(PeerId::channel_unchecked(group)) });
    }
    extra
}

/// The topic a forum group's message is in (DECISIONS G39), by its id; none is the General topic.
fn topic_of(reply: Option<&tl::enums::MessageReplyHeader>) -> Option<i32> {
    match reply? {
        tl::enums::MessageReplyHeader::Header(h) if h.forum_topic => h.reply_to_top_id.or(h.reply_to_msg_id),
        _ => None,
    }
}

/// The message a message answers. In a forum, a message that "answers" its topic's first message only says its
/// topic: it answers nothing.
fn quote_of(reply: Option<&tl::enums::MessageReplyHeader>) -> Option<Value> {
    match reply? {
        tl::enums::MessageReplyHeader::Header(h) if h.forum_topic && h.reply_to_top_id.is_none() => None,
        tl::enums::MessageReplyHeader::Header(h) => h.reply_to_msg_id.map(|id| json!({ "id": id.to_string() })),
        tl::enums::MessageReplyHeader::MessageReplyStoryHeader(_) => None,
    }
}

/// What a service message says happened, as Telegram's apps say it.
fn service_text(who: &str, sender: Option<PeerId>, s: &tl::types::MessageService) -> String {
    use tl::enums::MessageAction as A;
    let me = |id: i64| sender.is_some_and(|p| p == PeerId::user_unchecked(id));
    let length = |d: Option<i32>| d.filter(|d| *d > 0).map(|d| format!(" ({}:{:02})", d / 60, d % 60)).unwrap_or_default();
    match &s.action {
        A::ChatCreate(a) => format!("{who} created the group “{}”", a.title),
        A::ChatEditTitle(a) => format!("{who} changed the group name to “{}”", a.title),
        A::ChatEditPhoto(_) => format!("{who} changed the group photo"),
        A::ChatDeletePhoto => format!("{who} removed the group photo"),
        A::ChatAddUser(a) if a.users.len() == 1 && me(a.users[0]) => format!("{who} joined the group"),
        A::ChatAddUser(a) => format!("{who} added {}", if a.users.len() == 1 { "someone".to_string() } else { format!("{} people", a.users.len()) }),
        A::ChatDeleteUser(a) if me(a.user_id) => format!("{who} left the group"),
        A::ChatDeleteUser(_) => format!("{who} removed someone"),
        A::ChatJoinedByLink(_) => format!("{who} joined the group by an invite link"),
        A::ChatJoinedByRequest => format!("{who} joined the group"),
        A::ChannelCreate(a) => format!("Channel “{}” created", a.title),
        A::ChatMigrateTo(_) | A::ChannelMigrateFrom(_) => "The group became a supergroup".into(),
        A::PinMessage => format!("{who} pinned a message"),
        A::HistoryClear => "The history was cleared".into(),
        A::PhoneCall(c) => {
            let kind = if c.video { "Video call" } else { "Call" };
            match &c.reason {
                Some(tl::enums::PhoneCallDiscardReason::Missed) => format!("Missed {}", kind.to_lowercase()),
                Some(tl::enums::PhoneCallDiscardReason::Busy) => format!("{kind}: busy"),
                _ => format!("{kind}{}", length(c.duration)),
            }
        }
        A::GroupCall(c) => format!("Voice chat{}", length(c.duration)),
        A::GroupCallScheduled(_) => "A voice chat was scheduled".into(),
        A::InviteToGroupCall(_) => format!("{who} invited someone to the voice chat"),
        A::ScreenshotTaken => format!("{who} took a screenshot"),
        A::ContactSignUp => format!("{who} joined Telegram"),
        A::SetMessagesTtl(t) if t.period == 0 => format!("{who} turned off disappearing messages"),
        A::SetMessagesTtl(t) => {
            format!("{who} set messages to disappear after {}", if t.period >= 86_400 { format!("{} days", t.period / 86_400) } else { format!("{} hours", (t.period / 3600).max(1)) })
        }
        A::CustomAction(a) => a.message.clone(),
        A::GameScore(g) => format!("{who} scored {}", g.score),
        A::TopicCreate(t) => format!("{who} created the topic “{}”", t.title),
        A::SetChatTheme(_) => format!("{who} changed the chat's theme"),
        A::SetChatWallPaper(_) => format!("{who} changed the chat's wallpaper"),
        A::BoostApply(_) => format!("{who} boosted the group"),
        _ => String::new(),
    }
}

/// A message's reactions: who reacted with what, where Telegram says who; and how many others there are of each emoji.
fn reactions_of(reactions: Option<&tl::enums::MessageReactions>, me: &str) -> Vec<Value> {
    let Some(tl::enums::MessageReactions::Reactions(r)) = reactions else { return Vec::new() };
    // A custom emoji is named by its document (`custom:<id>`), drawn as messages draw one (DECISIONS G51).
    let emoji = |x: &tl::enums::Reaction| match x {
        tl::enums::Reaction::Emoji(e) => Some(e.emoticon.clone()),
        tl::enums::Reaction::CustomEmoji(c) => Some(format!("custom:{}", c.document_id)),
        _ => None,
    };
    let mut out: Vec<Value> = Vec::new();
    for tl::enums::MessagePeerReaction::Reaction(p) in r.recent_reactions.iter().flatten() {
        if let Some(e) = emoji(&p.reaction) {
            let who = chat_id(PeerId::from(p.peer_id.clone()));
            out.push(json!({ "from_id": who, "mine": p.my || who == me, "emoji": e }));
        }
    }
    // Only the newest few are named, and in a channel nobody is: a post there may have a hundred thousand.
    for tl::enums::ReactionCount::Count(c) in &r.results {
        let Some(e) = emoji(&c.reaction) else { continue };
        if c.chosen_order.is_some() && !out.iter().any(|r| r["mine"] == true && r["emoji"] == e.as_str()) {
            out.push(json!({ "from_id": me, "mine": true, "emoji": e }));
        }
        let named = out.iter().filter(|r| r["emoji"] == e.as_str()).count();
        let others = usize::try_from(c.count).unwrap_or(0).saturating_sub(named);
        if others > 0 {
            out.push(json!({ "from_id": "", "from_name": "", "mine": false, "emoji": e, "count": others }));
        }
    }
    out
}

/// A Telegram message as Demido keeps one. `read_up_to`: the person's own up to it were read.
pub fn line_of(m: &grammers_client::message::Message, me: &str, read_up_to: i32) -> Line {
    let mine = m.outgoing();
    let (from_id, from_name) = match m.sender() {
        Some(p) => (chat_id(p.id()), p.name().unwrap_or("someone").to_string()),
        None => (chat_id(m.peer_id()), m.peer().and_then(Peer::name).unwrap_or("someone").to_string()),
    };
    let base = Line { chat: chat_id(m.peer_id()), id: m.id().to_string(), from_id, from_name, mine, at: m.date().as_millisecond(), ..Line::default() };
    match &m.raw {
        tl::enums::Message::Message(raw) => body_of(raw, base, me, read_up_to),
        tl::enums::Message::Service(s) => {
            let who = if mine { "You".to_string() } else { base.from_name.clone() };
            Line { text: service_text(&who, m.sender().map(Peer::id), s), extra: Some(service_extra(s)), ..base }
        }
        tl::enums::Message::Empty(_) => base,
    }
}

/// Whether what a message carries goes away once it was seen, or some seconds after: Telegram shows it on a phone only.
fn seen_once(raw: &tl::types::Message) -> bool {
    match &raw.media {
        Some(tl::enums::MessageMedia::Photo(p)) => p.ttl_seconds.is_some(),
        Some(tl::enums::MessageMedia::Document(d)) => d.ttl_seconds.is_some(),
        _ => false,
    }
}

/// What a message holds, beside who wrote it, where and when.
fn body_of(raw: &tl::types::Message, base: Line, me: &str, read_up_to: i32) -> Line {
    let (read, once) = (raw.id <= read_up_to, seen_once(raw));
    Line {
        // Its sender counts on it: it is not shown here, and not kept.
        text: if once { "View once: open it on your phone.".into() } else { words_of(raw) },
        media: if once { None } else { media_of(raw) },
        quote: quote_of(raw.reply_to.as_ref()),
        reactions: reactions_of(raw.reactions.as_ref(), me),
        edited: raw.edit_date.is_some() && !raw.edit_hide,
        forwarded: raw.fwd_from.is_some(),
        state: base.mine.then(|| if read { "read" } else { "sent" }.to_string()),
        extra: Some(extra_of(raw)),
        pinned: raw.pinned,
        expires: raw.ttl_period.map(|lasts| base.at + i64::from(lasts) * 1000),
        ..base
    }
}

fn service_extra(s: &tl::types::MessageService) -> Value {
    let mut extra = json!({ "service": true });
    if s.mentioned && !s.out {
        extra["for_me"] = true.into();
    }
    // A topic made is its topic's first message.
    let topic = if matches!(s.action, tl::enums::MessageAction::TopicCreate(_)) { Some(s.id) } else { topic_of(s.reply_to.as_ref()) };
    if let Some(topic) = topic {
        extra["topic"] = topic.to_string().into();
    }
    extra
}

/// A message from what Telegram answered and the names of the people and chats in its answer: for answers grammers
/// makes no messages of (a topic's history, a post's comments).
fn line_of_raw(m: &tl::enums::Message, names: &HashMap<String, String>, me: &str, read_up_to: i32) -> Option<Line> {
    let (id, peer, from, date, out) = match m {
        tl::enums::Message::Message(r) => (r.id, &r.peer_id, r.from_id.as_ref(), r.date, r.out),
        tl::enums::Message::Service(s) => (s.id, &s.peer_id, s.from_id.as_ref(), s.date, s.out),
        tl::enums::Message::Empty(_) => return None,
    };
    let chat = chat_id(PeerId::from(peer.clone()));
    // In a chat with one person Telegram does not say who wrote: the person's own are marked as sent.
    let own = out && matches!(peer, tl::enums::Peer::User(_));
    let from_id = from.map(|f| chat_id(PeerId::from(f.clone()))).unwrap_or_else(|| if own { me.to_string() } else { chat.clone() });
    let from_name = names.get(&from_id).cloned().unwrap_or_else(|| "someone".into());
    let base = Line { chat, id: id.to_string(), from_id, from_name, mine: out, at: i64::from(date) * 1000, ..Line::default() };
    Some(match m {
        tl::enums::Message::Message(raw) => body_of(raw, base, me, read_up_to),
        tl::enums::Message::Service(s) => {
            let who = if out { "You".to_string() } else { base.from_name.clone() };
            Line { text: service_text(&who, from.map(|f| PeerId::from(f.clone())), s), extra: Some(service_extra(s)), ..base }
        }
        tl::enums::Message::Empty(_) => return None,
    })
}

/// The messages Telegram made of what was sent, in the order of the ids it was sent with.
fn made(updates: tl::enums::Updates, random_ids: &[i64], me: &str) -> Vec<Option<Line>> {
    let (updates, users, chats) = match updates {
        tl::enums::Updates::Updates(u) => (u.updates, u.users, u.chats),
        tl::enums::Updates::Combined(u) => (u.updates, u.users, u.chats),
        _ => return vec![None; random_ids.len()],
    };
    let names = names_of(&users, &chats);
    let (mut ids, mut lines) = (HashMap::new(), HashMap::new());
    for update in &updates {
        let message = match update {
            tl::enums::Update::MessageId(u) => {
                ids.insert(u.random_id, u.id.to_string());
                continue;
            }
            tl::enums::Update::NewMessage(u) => &u.message,
            tl::enums::Update::NewChannelMessage(u) => &u.message,
            tl::enums::Update::NewScheduledMessage(u) => &u.message,
            _ => continue,
        };
        if let Some(line) = line_of_raw(message, &names, me, 0) {
            lines.insert(line.id.clone(), line);
        }
    }
    random_ids.iter().map(|r| ids.get(r).and_then(|id| lines.remove(id))).collect()
}

/// What goes to Telegram as a message. Built here and not by grammers, which gives every message an id of its own making:
/// one tried again would arrive twice.
#[derive(Default)]
struct Going {
    text: String,
    entities: Option<Vec<tl::enums::MessageEntity>>,
    media: Option<tl::enums::InputMedia>,
    /// The message it answers, or its topic's first.
    answers: Option<i32>,
    /// What it carries, as `Look` compares it with what a message in the chat does.
    carries: Option<Value>,
    /// The story it answers.
    story: Option<i32>,
    silent: bool,
    /// When Telegram is to send it (seconds since 1970).
    schedule: Option<i32>,
}

/// The id a sending is known by, the same at every try.
fn random_id(what: &Value) -> i64 {
    what["sid"].as_str().and_then(|s| s.parse().ok()).unwrap_or_else(super::secret::random_i64)
}

/// Sends a message, once: with its own id, begun only while it is still wanted.
async fn deliver(client: &Client, me: &str, peer: PeerRef, going: Going, what: &Value, done: &Reply<Value>) -> Result<Line> {
    let random_id = random_id(what);
    // A second try: the first is looked for before anything goes, as Telegram remembers a message's id only for a while.
    // (One Telegram keeps for later is in no chat yet: its id alone says so.)
    let look = going.look(what);
    if what["again"].is_i64()
        && going.schedule.is_none()
        && let Some(line) = sent_before(client, me, peer, &look).await?
    {
        return Ok(line);
    }
    let to = input_peer(peer);
    let reply_to = going.reply_to(&to);
    begin(done)?;
    let went = match going.media.clone() {
        Some(media) => {
            let send = tl::functions::messages::SendMedia {
                silent: going.silent,
                background: false,
                clear_draft: false,
                noforwards: false,
                update_stickersets_order: false,
                invert_media: false,
                allow_paid_floodskip: false,
                peer: to,
                reply_to,
                media,
                message: going.text.clone(),
                random_id,
                reply_markup: None,
                entities: going.entities.clone(),
                schedule_date: going.schedule,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                allow_paid_stars: None,
                suggested_post: None,
            };
            client.invoke(&send).await
        }
        None => {
            let send = tl::functions::messages::SendMessage {
                no_webpage: true,
                silent: going.silent,
                background: false,
                clear_draft: false,
                noforwards: false,
                update_stickersets_order: false,
                invert_media: false,
                allow_paid_floodskip: false,
                peer: to,
                reply_to,
                message: going.text.clone(),
                random_id,
                reply_markup: None,
                entities: going.entities.clone(),
                schedule_date: going.schedule,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                allow_paid_stars: None,
                suggested_post: None,
                rich_message: None,
            };
            client.invoke(&send).await
        }
    };
    match went {
        Ok(tl::enums::Updates::UpdateShortSentMessage(short)) => {
            let input = InputMessage::new().text(going.text).reply_to(going.answers);
            Ok(line_of(&grammers_client::message::Message::from_raw_short_updates(client, short, input, peer), me, 0))
        }
        Ok(updates) => made(updates, &[random_id], me).pop().flatten().ok_or_else(|| Error::Unsure("Telegram took the message, but did not say which one it is. Look in the chat.".into())),
        Err(e) if sent_already(&e) => {
            let found = if going.schedule.is_some() { None } else { sent_before(client, me, peer, &look).await? };
            found.ok_or_else(|| Error::Unsure("Telegram has this message already: it was sent the first time. Look in the chat.".into()))
        }
        Err(e) => Err(went_or_not(e)),
    }
}

impl Going {
    /// What it answers, as Telegram takes it.
    fn reply_to(&self, to: &tl::enums::InputPeer) -> Option<tl::enums::InputReplyTo> {
        match (self.story, self.answers) {
            (Some(story_id), _) => Some(tl::types::InputReplyToStory { peer: to.clone(), story_id }.into()),
            (None, Some(reply_to_msg_id)) => Some(
                tl::types::InputReplyToMessage {
                    reply_to_msg_id,
                    top_msg_id: None,
                    reply_to_peer_id: None,
                    quote_text: None,
                    quote_entities: None,
                    quote_offset: None,
                    monoforum_peer_id: None,
                    todo_item_id: None,
                    poll_option: None,
                    quote_rich: None,
                }
                .into(),
            ),
            (None, None) => None,
        }
    }

    fn look(&self, what: &Value) -> Look {
        let mut look = Look::of(what);
        // What goes, whichever way it was said: a comment answers its post, a topic's message its topic's first.
        let topic = look.topic.clone();
        look.quote = self.answers.map(|a| a.to_string()).filter(|a| Some(a) != topic.as_ref());
        (look.text, look.media) = (self.text.clone(), self.carries.clone());
        look
    }
}

/// How many of a chat's messages are looked through for a first try, at most.
const LOOKED_AT: usize = 1000;

/// The messages of a chat since a first try, the oldest first, each with the time of the message it was forwarded from;
/// and whether that is all of them.
async fn since(client: &Client, me: &str, peer: PeerRef, look: &Look) -> Result<(Vec<(Line, Option<i32>)>, bool)> {
    let mut messages = client.iter_messages(peer).limit(LOOKED_AT);
    let (mut lines, mut read) = (Vec::new(), 0);
    let mut all = false;
    while let Some(m) = messages.next().await.map_err(net)? {
        read += 1;
        let tl::enums::Message::Message(raw) = &m.raw else { continue };
        let mut line = line_of(&m, me, 0);
        if look.before(&line.id, line.at) {
            all = true;
            break;
        }
        // In Saved Messages there is nobody else.
        line.mine |= line.chat == me;
        lines.push((line, raw.fwd_from.as_ref().map(|tl::enums::MessageFwdHeader::Header(h)| h.date)));
    }
    lines.reverse();
    Ok((lines, all || read < LOOKED_AT))
}

/// The message of a first try, if it arrived: the first since then that is like it, as later ones may have been written on
/// the phone. `Unsure` where nobody can say.
async fn sent_before(client: &Client, me: &str, peer: PeerRef, look: &Look) -> Result<Option<Line>> {
    let (lines, all) = since(client, me, peer, look).await?;
    let like: Vec<Like> = lines.iter().map(|(line, _)| look.like(line)).collect();
    match like.iter().position(|l| *l == Like::Same) {
        Some(at) => Ok(lines.into_iter().nth(at).map(|(line, _)| line)),
        None if all && !like.contains(&Like::Maybe) => Ok(None),
        None => Err(not_found_again("Telegram")),
    }
}

/// The messages of an album's first try, if it arrived. `Unsure` where only some of them are there, or nobody can say.
async fn album_before(client: &Client, me: &str, peer: PeerRef, looks: &[Look]) -> Result<Option<Vec<Line>>> {
    let (lines, all) = since(client, me, peer, &looks[0]).await?;
    match found_of(looks, lines.into_iter().map(|(line, _)| line).collect()) {
        (found, _) if found.len() == looks.len() => Ok(Some(found)),
        (found, false) if found.is_empty() && all => Ok(None),
        _ => Err(not_found_again("Telegram")),
    }
}

/// Which messages of a chat are those of an album, each file's once; and whether another one may be.
fn found_of(looks: &[Look], lines: Vec<Line>) -> (Vec<Line>, bool) {
    let mut left: Vec<&Look> = looks.iter().collect();
    let (mut found, mut maybe) = (Vec::new(), false);
    for line in lines {
        match left.iter().position(|look| look.like(&line) == Like::Same) {
            Some(at) => {
                left.remove(at);
                found.push(line);
            }
            None => maybe |= left.iter().any(|look| look.like(&line) == Like::Maybe),
        }
    }
    (found, maybe)
}

/// Sends several files as one album, once: each is a message with an id of its own, made of the sending's, and the words
/// stand under the first.
async fn album(client: &Client, me: &str, peer: PeerRef, going: Going, files: &[&Value], what: &Value, done: &Reply<Value>) -> Result<Vec<Line>> {
    let sid = random_id(what).to_string();
    let random_ids: Vec<i64> = (0..files.len()).map(|n| nth_random_id(&sid, n)).collect();
    let looks: Vec<Look> = files
        .iter()
        .enumerate()
        .map(|(n, file)| {
            let look = going.look(what);
            Look { media: Some((*file).clone()), text: if n == 0 { look.text.clone() } else { String::new() }, more: 0, ..look }
        })
        .collect();
    if what["again"].is_i64()
        && let Some(lines) = album_before(client, me, peer, &looks).await?
    {
        return Ok(lines);
    }
    let mut multi_media = Vec::new();
    for (n, file) in files.iter().enumerate() {
        let media = upload(client, file.as_object().ok_or_else(|| Error::Invalid("no file".into()))?).await?;
        // An album takes only what Telegram has already.
        let media = client.upload_media(peer, media).await.map_err(net)?.and_then(|m| m.to_raw_input_media()).ok_or_else(|| Error::Net("Telegram did not take one of the files.".into()))?;
        let (message, entities) = if n == 0 { (going.text.clone(), going.entities.clone()) } else { (String::new(), None) };
        multi_media.push(tl::types::InputSingleMedia { media, random_id: random_ids[n], message, entities }.into());
    }
    let to = input_peer(peer);
    let reply_to = going.reply_to(&to);
    let send = tl::functions::messages::SendMultiMedia {
        silent: going.silent,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer: to,
        reply_to,
        multi_media,
        schedule_date: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        allow_paid_stars: None,
    };
    begin(done)?;
    let updates = match client.invoke(&send).await {
        Ok(updates) => updates,
        Err(e) if sent_already(&e) => {
            let found = album_before(client, me, peer, &looks).await?;
            return found.ok_or_else(|| Error::Unsure("Telegram has these files already: they were sent the first time. Look in the chat.".into()));
        }
        Err(e) => return Err(went_or_not(e)),
    };
    let lines: Vec<Line> = made(updates, &random_ids, me).into_iter().flatten().collect();
    if lines.is_empty() {
        return Err(Error::Unsure("Telegram took the files, but did not say which messages they are. Look in the chat.".into()));
    }
    Ok(lines)
}

/// The messages of a first forwarding, if it arrived: known by when each was first written, and by what it says. `Unsure`
/// where only some of them are there.
async fn forwarded_before(client: &Client, me: &str, from: PeerRef, ids: &[i32], to: PeerRef, look: &Look) -> Result<Option<Vec<Line>>> {
    let mut wanted: Vec<(i32, Look)> = Vec::new();
    for m in client.get_messages_by_id(from, ids).await.map_err(net)?.into_iter().flatten() {
        let tl::enums::Message::Message(raw) = &m.raw else { continue };
        // One that was itself forwarded keeps the time it was first written.
        let written = raw.fwd_from.as_ref().map_or(raw.date, |tl::enums::MessageFwdHeader::Header(h)| h.date);
        let line = line_of(&m, me, 0);
        wanted.push((written, Look { text: line.text, media: line.media, quote: None, topic: None, ..look.clone() }));
    }
    let many = wanted.len();
    let (lines, all) = since(client, me, to, look).await?;
    let mut found = Vec::new();
    for (mut line, written) in lines {
        // What a message answered stays behind when it is forwarded.
        line.quote = None;
        if let Some(at) = wanted.iter().position(|(w, look)| written == Some(*w) && look.like(&line) == Like::Same) {
            wanted.remove(at);
            found.push(line);
        }
    }
    match found.len() {
        n if n == many && n > 0 => Ok(Some(found)),
        0 if all => Ok(None),
        _ => Err(not_found_again("Telegram")),
    }
}

/// A file to send that is not a picture.
fn document(file: tl::enums::InputFile, mime: &str, attributes: Vec<tl::enums::DocumentAttribute>, silent_video: bool) -> tl::enums::InputMedia {
    tl::types::InputMediaUploadedDocument {
        nosound_video: silent_video,
        force_file: false,
        spoiler: false,
        file,
        thumb: None,
        mime_type: mime.into(),
        attributes,
        stickers: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    }
    .into()
}

/// The messages of an answer, the oldest first, in JSON.
fn lines_of_raw(got: tl::enums::messages::Messages, me: &str, read_up_to: i32) -> Vec<Value> {
    let (messages, users, chats) = match got {
        tl::enums::messages::Messages::Messages(m) => (m.messages, m.users, m.chats),
        tl::enums::messages::Messages::Slice(m) => (m.messages, m.users, m.chats),
        tl::enums::messages::Messages::ChannelMessages(m) => (m.messages, m.users, m.chats),
        tl::enums::messages::Messages::NotModified(_) => return Vec::new(),
    };
    let names = names_of(&users, &chats);
    let mut lines: Vec<Value> = messages.iter().filter_map(|m| line_of_raw(m, &names, me, read_up_to)).map(|l| super::more::line_json(&l)).collect();
    lines.reverse();
    lines
}

/// How many messages an answer holds, those that are no longer there too.
fn many_in(got: &tl::enums::messages::Messages) -> usize {
    match got {
        tl::enums::messages::Messages::Messages(m) => m.messages.len(),
        tl::enums::messages::Messages::Slice(m) => m.messages.len(),
        tl::enums::messages::Messages::ChannelMessages(m) => m.messages.len(),
        tl::enums::messages::Messages::NotModified(_) => 0,
    }
}

/// A forum's General topic: every other one has the number of the message it began with.
const GENERAL: i32 = 1;

/// Whether Telegram knows no thread by the number it was asked for.
fn no_thread(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(r) if matches!(r.name.as_str(), "MSG_ID_INVALID" | "MESSAGE_ID_INVALID" | "TOPIC_ID_INVALID"))
}

/// A page of a chat, the oldest first: its newest messages, or those before one; and whether there may be more before it.
/// With `general`, only those in no topic of the forum it is.
async fn page(client: &Client, me: &str, peer: PeerRef, before: i32, read_up_to: i32, general: bool) -> Result<Value> {
    // Most of a forum's messages may be in its topics: ten pages are read for one of the General topic, and more, up to a
    // hundred, while there is nothing of it at all: an empty page would be taken for the topic's end.
    let most = if general { PAGE * 10 } else { PAGE };
    let farthest = if general { PAGE * 100 } else { PAGE };
    let mut messages = client.iter_messages(peer).offset_id(before).limit(farthest);
    let (mut lines, mut read) = (Vec::new(), 0);
    while lines.len() < PAGE
        && (read < most || lines.is_empty())
        && let Some(m) = messages.next().await.map_err(net)?
    {
        read += 1;
        // One that is gone has no time, and is nothing to show.
        if matches!(m.raw, tl::enums::Message::Empty(_)) {
            continue;
        }
        let line = line_of(&m, me, read_up_to);
        if !general || line.extra.as_ref().is_none_or(|e| e["topic"].is_null()) {
            lines.push(super::more::line_json(&line));
        }
    }
    lines.reverse();
    let more = read >= most || lines.len() >= PAGE;
    Ok(json!({ "lines": lines, "more": more }))
}

/// So many messages of a chat, or of a forum's topic, from a place in it.
async fn beside(client: &Client, peer: PeerRef, topic: Option<&str>, offset_id: i32, add_offset: i32, limit: i32) -> Result<tl::enums::messages::Messages> {
    let peer = input_peer(peer);
    if let Some(topic) = topic.and_then(|t| t.parse::<i32>().ok()) {
        let ask = tl::functions::messages::GetReplies { peer: peer.clone(), msg_id: topic, offset_id, offset_date: 0, add_offset, limit, max_id: 0, min_id: 0, hash: 0 };
        match client.invoke(&ask).await {
            // The General topic, where it is the group's own history: what is of other topics is told apart by the store.
            Err(e) if topic == GENERAL && no_thread(&e) => {}
            got => return got.map_err(net),
        }
    }
    let ask = tl::functions::messages::GetHistory { peer, offset_id, offset_date: 0, add_offset, limit, max_id: 0, min_id: 0, hash: 0 };
    client.invoke(&ask).await.map_err(net)
}

/// How many messages a page holds.
const PAGE: usize = super::history::PAGE;

fn chats_in(got: &tl::enums::messages::Messages) -> Vec<tl::enums::Chat> {
    match got {
        tl::enums::messages::Messages::Messages(m) => m.chats.clone(),
        tl::enums::messages::Messages::Slice(m) => m.chats.clone(),
        tl::enums::messages::Messages::ChannelMessages(m) => m.chats.clone(),
        tl::enums::messages::Messages::NotModified(_) => Vec::new(),
    }
}

/// Chats an answer named, kept so that they can be reached (a discussion group the person is not in, to fetch a
/// comment's file or to comment).
async fn learn_chats(client: &Client, known: &Known, chats: Vec<tl::enums::Chat>) {
    for chat in chats {
        let peer = Peer::from_raw(client, chat);
        let id = chat_id(peer.id());
        if let Ok(Some(r)) = peer.to_ref().await {
            known.set_peer(id.clone(), r);
        }
        known.set_whole(id, peer);
    }
}

/* ───────── chats ───────── */

/// What Demido knows of the account's chats at Telegram: how to reach each, how far its own were read, and the
/// stickers and GIFs of the person's sets, to send and to show. Shared by every order, each running on its own
/// (DECISIONS G32): a lock is held only to read or to write, never while Telegram is asked.
#[derive(Clone, Default)]
pub struct Known {
    peers: Arc<Mutex<HashMap<String, PeerRef>>>,
    whole: Arc<Mutex<HashMap<String, Peer>>>,
    read_out: Arc<Mutex<HashMap<String, i32>>>,
    pub docs: Arc<Mutex<HashMap<i64, tl::types::Document>>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Known {
    pub fn peer(&self, chat: &str) -> Result<PeerRef> {
        self.peer_opt(chat).ok_or_else(|| Error::Invalid("Demido does not know this chat at Telegram yet.".into()))
    }
    pub fn peer_opt(&self, chat: &str) -> Option<PeerRef> {
        locked(&self.peers).get(chat).copied()
    }
    pub fn has_peer(&self, chat: &str) -> bool {
        locked(&self.peers).contains_key(chat)
    }
    pub fn set_peer(&self, chat: String, peer: PeerRef) {
        locked(&self.peers).insert(chat, peer);
    }
    pub fn whole(&self, who: &str) -> Option<Peer> {
        locked(&self.whole).get(who).cloned()
    }
    pub fn set_whole(&self, who: String, peer: Peer) {
        locked(&self.whole).insert(who, peer);
    }
    pub fn whole_if_absent(&self, who: String, peer: Peer) {
        locked(&self.whole).entry(who).or_insert(peer);
    }
    pub fn read_out(&self, chat: &str) -> i32 {
        locked(&self.read_out).get(chat).copied().unwrap_or(0)
    }
    pub fn set_read_out(&self, chat: String, upto: i32) {
        locked(&self.read_out).insert(chat, upto);
    }

    fn keep_docs(&self, docs: &[tl::enums::Document]) -> Vec<Value> {
        let mut kept = locked(&self.docs);
        docs.iter()
            .filter_map(|d| match d {
                tl::enums::Document::Document(d) => {
                    kept.insert(d.id, d.clone());
                    Some(document_json(d))
                }
                _ => None,
            })
            .collect()
    }
}

/// Someone's presence as Telegram says it: online now, or when they last were, or not said.
pub fn presence_of(peer: &Peer) -> Option<Heard> {
    let Peer::User(u) = peer else { return None };
    if u.is_bot() || u.is_self() {
        return None;
    }
    Some(presence(chat_id(u.id()), u.status()))
}

fn presence(who: String, status: &tl::enums::UserStatus) -> Heard {
    use tl::enums::UserStatus as S;
    let (online, last_seen) = match status {
        S::Online(o) => (i64::from(o.expires) * 1000 > crate::now_ms(), None),
        S::Offline(o) => (false, Some(i64::from(o.was_online) * 1000)),
        _ => (false, None),
    };
    Heard::Presence { who, online, last_seen }
}

/// A chat as Telegram names it, with what it says of it beside: a bot, a contact, the person's own.
pub fn chat_of(peer: &Peer) -> NewChat {
    let kind = match peer {
        Peer::User(_) => "direct",
        Peer::Group(_) => "group",
        _ => "channel",
    };
    let mut chat = NewChat { id: chat_id(peer.id()), name: peer.name().unwrap_or_default().to_string(), kind: kind.into(), ..NewChat::default() };
    // One that is open to all, looked at without being in it; and a forum: a group whose messages are in topics
    // (DECISIONS G39).
    let left = match peer {
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Channel(c) => Some((c.left, c.forum)),
            _ => None,
        },
        Peer::Channel(c) => Some((c.raw.left, false)),
        _ => None,
    };
    if let Some((left, forum)) = left {
        chat.extra = Some(if forum { json!({ "left": left, "forum": true }) } else { json!({ "left": left }) });
    }
    if let Peer::User(u) = peer {
        if u.is_self() {
            chat.name = "Saved Messages".into();
        }
        chat.extra = Some(json!({ "bot": u.is_bot(), "contact": u.contact(), "own": u.is_self(), "verified": u.verified(), "username": u.username() }));
    }
    chat
}

/// A chat as a dialog says it: its name, its kind, unread, pinned, archived, muted, marked unread.
pub fn chat_of_dialog(dialog: &grammers_client::peer::Dialog, known: &Known) -> NewChat {
    let peer = dialog.peer();
    let mut chat = chat_of(peer);
    if let tl::enums::Dialog::Dialog(d) = &dialog.raw {
        chat.unread = Some(i64::from(d.unread_count));
        chat.mentions = Some(i64::from(d.unread_mentions_count));
        chat.lasting = Some(i64::from(d.ttl_period.unwrap_or(0)));
        chat.newest = dialog.last_message.as_ref().map(|m| m.date().as_millisecond());
        chat.pinned = Some(d.pinned);
        chat.archived = Some(d.folder_id == Some(1));
        chat.marked = Some(d.unread_mark);
        let tl::enums::PeerNotifySettings::Settings(n) = &d.notify_settings;
        chat.muted_until = Some(muted_until(n.mute_until));
        known.set_read_out(chat.id.clone(), d.read_outbox_max_id);
    }
    known.set_peer(chat.id.clone(), dialog.peer_ref());
    known.set_whole(chat.id.clone(), peer.clone());
    chat
}

fn muted_until(until: Option<i32>) -> i64 {
    let until = until.unwrap_or(0);
    if until > 0 && i64::from(until) * 1000 > crate::now_ms() { if until >= i32::MAX - 1 { -1 } else { i64::from(until) * 1000 } } else { 0 }
}

/// Each of the first chats as Telegram counts them now: how many unread, and whether marked unread. Looked at again
/// every few minutes, so a read Telegram never told (an update lost while Demido was away or the link was slow) is
/// still seen.
pub async fn unread_counts(client: &grammers_client::Client, many: usize) -> Vec<Heard> {
    let asked = Some(crate::now_ms());
    let mut dialogs = client.iter_dialogs();
    let mut heard = Vec::new();
    while let Ok(Some(dialog)) = dialogs.next().await {
        if let tl::enums::Dialog::Dialog(d) = &dialog.raw {
            heard.push(Heard::UnreadAtMost {
                chat: chat_id(dialog.peer().id()),
                unread: i64::from(d.unread_count),
                mentions: Some(i64::from(d.unread_mentions_count)),
                marked: Some(d.unread_mark),
                asked,
            });
        }
        if heard.len() >= many {
            break;
        }
    }
    heard
}

/// A raw update as what the store hears: receipts, reactions, typing, presence, polls, pins, chats read
/// elsewhere, pinned, archived, muted, marked unread.
pub fn heard_raw(raw: &tl::enums::Update, known: &Known, me: &str) -> Vec<Heard> {
    use tl::enums::Update as U;
    let typing = |action: &tl::enums::SendMessageAction| match action {
        tl::enums::SendMessageAction::SendMessageTypingAction => "typing",
        tl::enums::SendMessageAction::SendMessageRecordAudioAction | tl::enums::SendMessageAction::SendMessageRecordRoundAction => "recording",
        tl::enums::SendMessageAction::SendMessageCancelAction => "paused",
        _ => "typing",
    };
    match raw {
        U::ReadHistoryOutbox(u) => {
            let chat = chat_id(PeerId::from(u.peer.clone()));
            known.set_read_out(chat.clone(), u.max_id);
            vec![Heard::ReadUpTo { chat, upto: i64::from(u.max_id) }]
        }
        U::ReadChannelOutbox(u) => {
            let chat = chat_id(PeerId::channel_unchecked(u.channel_id));
            known.set_read_out(chat.clone(), u.max_id);
            vec![Heard::ReadUpTo { chat, upto: i64::from(u.max_id) }]
        }
        // Read on the phone, all of it or part: Telegram says how many are still unread.
        U::ReadHistoryInbox(u) => vec![Heard::UnreadAtMost { chat: chat_id(PeerId::from(u.peer.clone())), unread: i64::from(u.still_unread_count), mentions: None, marked: None, asked: None }],
        U::ReadChannelInbox(u) => {
            vec![Heard::UnreadAtMost { chat: chat_id(PeerId::channel_unchecked(u.channel_id)), unread: i64::from(u.still_unread_count), mentions: None, marked: None, asked: None }]
        }
        U::UserTyping(u) => {
            let who = chat_id(PeerId::user_unchecked(u.user_id));
            vec![Heard::Typing { chat: who.clone(), from_id: who, state: typing(&u.action).into() }]
        }
        U::ChatUserTyping(u) => vec![Heard::Typing { chat: chat_id(PeerId::chat_unchecked(u.chat_id)), from_id: chat_id(PeerId::from(u.from_id.clone())), state: typing(&u.action).into() }],
        U::ChannelUserTyping(u) => vec![Heard::Typing { chat: chat_id(PeerId::channel_unchecked(u.channel_id)), from_id: chat_id(PeerId::from(u.from_id.clone())), state: typing(&u.action).into() }],
        U::UserStatus(u) => vec![presence(chat_id(PeerId::user_unchecked(u.user_id)), &u.status)],
        U::Story(u) => story_of_update(u).into_iter().collect(),
        U::MessageReactions(u) => {
            let chat = chat_id(PeerId::from(u.peer.clone()));
            vec![Heard::Reactions { chat, id: u.msg_id.to_string(), reactions: reactions_of(Some(&u.reactions), me) }]
        }
        // Secret chats (G45): their state, their messages (encrypted; the core decrypts them), typing, reading.
        U::Encryption(u) => vec![Heard::Secret(json!({ "chat": encrypted_chat_json(&u.chat) }))],
        U::NewEncryptedMessage(u) => vec![Heard::Secret(json!({ "message": encrypted_message_json(&u.message), "qts": u.qts }))],
        U::EncryptedChatTyping(u) => vec![Heard::Secret(json!({ "typing": u.chat_id }))],
        U::EncryptedMessagesRead(u) => vec![Heard::Secret(json!({ "read": u.chat_id, "max_date": u.max_date }))],
        // Calls (G49): their state, and the other side's signaling, both carried to the window that runs the call.
        U::PhoneCall(u) => vec![Heard::TgCall(phone_call_json(&u.phone_call))],
        U::PhoneCallSignalingData(u) => vec![Heard::CallSignal { call: u.phone_call_id.to_string(), data: u.data.clone() }],
        U::MessagePoll(u) => match (&u.peer, u.msg_id, &u.poll) {
            (Some(peer), Some(id), Some(tl::enums::Poll::Poll(poll))) => {
                let tl::enums::PollResults::Results(results) = &u.results;
                vec![Heard::Changed { chat: chat_id(PeerId::from(peer.clone())), id: id.to_string(), media: Some(poll_json(poll, results)), extra: None }]
            }
            _ => Vec::new(),
        },
        U::PinnedMessages(u) => vec![Heard::Pinned { chat: chat_id(PeerId::from(u.peer.clone())), ids: u.messages.iter().map(i32::to_string).collect(), pinned: u.pinned }],
        U::PinnedChannelMessages(u) => vec![Heard::Pinned { chat: chat_id(PeerId::channel_unchecked(u.channel_id)), ids: u.messages.iter().map(i32::to_string).collect(), pinned: u.pinned }],
        // How long new messages stay, changed by either side.
        U::PeerHistoryTtl(u) => vec![Heard::Chats(vec![NewChat { id: chat_id(PeerId::from(u.peer.clone())), lasting: Some(i64::from(u.ttl_period.unwrap_or(0))), ..NewChat::default() }])],
        U::DialogUnreadMark(u) => match &u.peer {
            tl::enums::DialogPeer::Peer(p) => vec![Heard::Chats(vec![NewChat { id: chat_id(PeerId::from(p.peer.clone())), marked: Some(u.unread), ..NewChat::default() }])],
            _ => Vec::new(),
        },
        U::DialogPinned(u) => match &u.peer {
            tl::enums::DialogPeer::Peer(p) => vec![Heard::Chats(vec![NewChat { id: chat_id(PeerId::from(p.peer.clone())), pinned: Some(u.pinned), ..NewChat::default() }])],
            _ => Vec::new(),
        },
        U::FolderPeers(u) => u
            .folder_peers
            .iter()
            .map(|tl::enums::FolderPeer::Peer(f)| Heard::Chats(vec![NewChat { id: chat_id(PeerId::from(f.peer.clone())), archived: Some(f.folder_id == 1), ..NewChat::default() }]))
            .collect(),
        U::NotifySettings(u) => match &u.peer {
            tl::enums::NotifyPeer::Peer(p) => {
                let tl::enums::PeerNotifySettings::Settings(n) = &u.notify_settings;
                vec![Heard::Chats(vec![NewChat { id: chat_id(PeerId::from(p.peer.clone())), muted_until: Some(muted_until(n.mute_until)), ..NewChat::default() }])]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn msg_id(v: &Value) -> Result<i32> {
    text(v, "id").parse().map_err(|_| Error::Invalid("no such message".into()))
}

fn input_peer(p: PeerRef) -> tl::enums::InputPeer {
    p.into()
}

/// A chat named by Telegram's own way of naming one in a folder.
fn input_peer_id(p: &tl::enums::InputPeer, me: &str) -> Option<String> {
    use tl::enums::InputPeer as I;
    Some(match p {
        I::PeerSelf => me.to_string(),
        I::User(u) => chat_id(PeerId::user_unchecked(u.user_id)),
        I::Chat(c) => chat_id(PeerId::chat_unchecked(c.chat_id)),
        I::Channel(c) => chat_id(PeerId::channel_unchecked(c.channel_id)),
        _ => return None,
    })
}

/// A document Demido was shown (a sticker of the person's sets, a GIF saved or found), as Telegram is given one back.
fn input_document(known: &Known, id: &str, what: &str) -> Result<tl::enums::InputDocument> {
    let id: i64 = id.parse().map_err(|_| Error::Invalid(format!("no such {what}")))?;
    let docs = locked(&known.docs);
    let d = docs.get(&id).ok_or_else(|| Error::Invalid(format!("Demido does not have this {what} any more: open the panel again.")))?;
    Ok(tl::types::InputDocument { id: d.id, access_hash: d.access_hash, file_reference: d.file_reference.clone() }.into())
}

/// A custom emoji Demido was shown: the emoji it stands for, and its document.
fn custom_emoji_of(known: &Known, id: &str) -> Result<(String, i64)> {
    let id: i64 = id.parse().map_err(|_| Error::Invalid("no such emoji".into()))?;
    let docs = locked(&known.docs);
    let d = docs.get(&id).ok_or_else(|| Error::Invalid("Demido does not have this emoji any more: open the panel again.".into()))?;
    let alt = d
        .attributes
        .iter()
        .find_map(|a| match a {
            tl::enums::DocumentAttribute::CustomEmoji(c) => Some(c.alt.clone()),
            _ => None,
        })
        .filter(|a| !a.is_empty())
        .ok_or_else(|| Error::Invalid("That is not one of Telegram's custom emoji.".into()))?;
    Ok((alt, d.id))
}

/// A document of the person's sets, to send.
fn sticker_media(known: &Known, id: &str) -> Result<tl::types::InputMediaDocument> {
    Ok(tl::types::InputMediaDocument { spoiler: false, id: input_document(known, id, "sticker")?, video_cover: None, video_timestamp: None, ttl_seconds: None, query: None })
}

/// What can be done beside the connection's own loop, so that nothing waits behind it: fetching files.
pub fn alone(what: &Value) -> bool {
    matches!(what["do"].as_str(), Some("download" | "thumb" | "picture" | "sticker_file" | "story_file" | "secret_file"))
}

/* ───────── stories ───────── */

/// The names of the people and chats an answer carries, by their ids.
fn names_of(users: &[tl::enums::User], chats: &[tl::enums::Chat]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for u in users {
        if let tl::enums::User::User(u) = u {
            let name = format!("{} {}", u.first_name.clone().unwrap_or_default(), u.last_name.clone().unwrap_or_default()).trim().to_string();
            out.insert(chat_id(PeerId::user_unchecked(u.id)), name);
        }
    }
    for c in chats {
        match c {
            tl::enums::Chat::Chat(c) => {
                out.insert(chat_id(PeerId::chat_unchecked(c.id)), c.title.clone());
            }
            tl::enums::Chat::Channel(c) => {
                out.insert(chat_id(PeerId::channel_unchecked(c.id)), c.title.clone());
            }
            _ => {}
        }
    }
    out
}

/// A story as Demido keeps one (`linked::Story`).
fn story_json(item: &tl::types::StoryItem, who: &str, who_name: &str, max_read: i32) -> Value {
    let entities = item.entities.as_ref().map(|e| entities_of(e)).filter(|e| !e.is_empty());
    let mut extra = json!({});
    if let Some(e) = entities {
        extra["entities"] = e.into();
    }
    // How many saw one's own, as Telegram counts them (DECISIONS G41).
    if let Some(tl::enums::StoryViews::Views(v)) = &item.views {
        extra["views"] = v.views_count.into();
        extra["reactions"] = v.reactions_count.unwrap_or(0).into();
    }
    json!({
        "who": who, "who_name": who_name, "id": item.id.to_string(), "at": i64::from(item.date) * 1000, "expires": i64::from(item.expire_date) * 1000,
        "text": item.caption.clone().unwrap_or_default(), "media": Media::from_raw(item.media.clone()).and_then(media_json),
        "extra": extra.as_object().is_some_and(|o| !o.is_empty()).then_some(extra), "seen": item.out || item.id <= max_read, "mine": item.out,
    })
}

/// Who a story is for, as Telegram's app offers it (DECISIONS G41): everyone, the person's contacts, their close
/// friends, some people only, or their contacts but some.
fn story_audience(known: &Known, what: &Value) -> Result<Vec<tl::enums::InputPrivacyRule>> {
    use tl::enums::InputPrivacyRule as R;
    // All of them, or no story: one who is left out of "except" would see what was to be kept from them.
    let people = || {
        what["people"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|p| known.peer(p).map(|p| (&p).into()))
            .collect::<Result<Vec<tl::enums::InputUser>>>()
            .map_err(|_| Error::Invalid("Demido does not know everybody you chose at Telegram yet. Open the chat with each of them once, then post it again.".into()))
    };
    Ok(match what["audience"].as_str().unwrap_or("contacts") {
        "everyone" => vec![R::InputPrivacyValueAllowAll],
        "close" => vec![R::InputPrivacyValueAllowCloseFriends],
        "only" => match people()? {
            users if users.is_empty() => return Err(Error::Invalid("Choose who sees it.".into())),
            users => vec![tl::types::InputPrivacyValueAllowUsers { users }.into()],
        },
        "except" => vec![R::InputPrivacyValueAllowContacts, tl::types::InputPrivacyValueDisallowUsers { users: people()? }.into()],
        _ => vec![R::InputPrivacyValueAllowContacts],
    })
}

/// A story's media fetched again by its id (a story's file reference is not kept).
async fn story_media(client: &Client, peer: PeerRef, id: i32) -> Result<Media> {
    let got = client.invoke(&tl::functions::stories::GetStoriesById { peer: input_peer(peer), id: vec![id] }).await.map_err(net)?;
    let tl::enums::stories::Stories::Stories(s) = got;
    s.stories
        .into_iter()
        .find_map(|i| match i {
            tl::enums::StoryItem::Item(i) => Media::from_raw(i.media),
            _ => None,
        })
        .ok_or_else(|| Error::NotFound("This story is gone.".into()))
}

/// What an update carries of a new story.
pub fn story_of_update(u: &tl::types::UpdateStory) -> Option<Heard> {
    let tl::enums::StoryItem::Item(item) = &u.story else { return None };
    let who = chat_id(PeerId::from(u.peer.clone()));
    serde_json::from_value(story_json(item, &who, "", 0)).ok().map(|s| Heard::Story(Box::new(s)))
}

/* ───────── groups, profile, privacy ───────── */

/// A basic group's own number, from its chat id (`-123`); `None` for a supergroup or a channel.
fn basic_group(chat: &str) -> Option<i64> {
    (!is_channel(chat)).then(|| chat.trim_start_matches('-').parse().ok()).flatten()
}

fn admin_rights(on: bool) -> tl::types::ChatAdminRights {
    tl::types::ChatAdminRights {
        change_info: on,
        post_messages: false,
        edit_messages: false,
        delete_messages: on,
        ban_users: on,
        invite_users: on,
        pin_messages: on,
        add_admins: false,
        anonymous: false,
        manage_call: on,
        other: on,
        manage_topics: false,
        post_stories: false,
        edit_stories: false,
        delete_stories: false,
        manage_direct_messages: false,
        manage_ranks: false,
        manage_linked_peers: false,
        manage_welcome_messages: false,
    }
}

fn banned() -> tl::types::ChatBannedRights {
    tl::types::ChatBannedRights {
        view_messages: true,
        send_messages: true,
        send_media: true,
        send_stickers: true,
        send_gifs: true,
        send_games: true,
        send_inline: true,
        embed_links: true,
        send_polls: true,
        change_info: true,
        invite_users: true,
        pin_messages: true,
        manage_topics: true,
        send_photos: true,
        send_videos: true,
        send_roundvideos: true,
        send_audios: true,
        send_voices: true,
        send_docs: true,
        send_plain: true,
        edit_rank: true,
        send_reactions: true,
        manage_linked_peers: true,
        until_date: 0,
    }
}

/// The privacy settings Demido shows, by the name the window uses.
fn privacy_key(key: &str) -> Option<tl::enums::InputPrivacyKey> {
    use tl::enums::InputPrivacyKey as K;
    Some(match key {
        "last" => K::StatusTimestamp,
        "profile" => K::ProfilePhoto,
        "about" => K::About,
        "phone" => K::PhoneNumber,
        "groupadd" => K::ChatInvite,
        "calls" => K::PhoneCall,
        "forwards" => K::Forwards,
        _ => return None,
    })
}

/// What a set of rules comes to: everybody, contacts or nobody, and whether there are exceptions.
fn privacy_value(rules: &[tl::enums::PrivacyRule]) -> (&'static str, bool) {
    use tl::enums::PrivacyRule as R;
    let exceptions =
        rules.iter().any(|r| matches!(r, R::PrivacyValueAllowUsers(_) | R::PrivacyValueDisallowUsers(_) | R::PrivacyValueAllowChatParticipants(_) | R::PrivacyValueDisallowChatParticipants(_)));
    let value = if rules.iter().any(|r| matches!(r, R::PrivacyValueAllowAll)) {
        "all"
    } else if rules.iter().any(|r| matches!(r, R::PrivacyValueAllowContacts)) {
        "contacts"
    } else {
        "none"
    };
    (value, exceptions)
}

/// Messages as Telegram gave them, of whichever answer.
fn raw_messages(m: tl::enums::messages::Messages) -> Vec<tl::enums::Message> {
    match m {
        tl::enums::messages::Messages::Messages(m) => m.messages,
        tl::enums::messages::Messages::Slice(m) => m.messages,
        tl::enums::messages::Messages::ChannelMessages(m) => m.messages,
        tl::enums::messages::Messages::NotModified(_) => Vec::new(),
    }
}

/// Fetches a file beside the connection's loop: a message's file or its thumbnail, a picture, a sticker.
pub async fn ask_alone(client: Client, peer: Option<PeerRef>, whole: Option<Peer>, docs: Arc<Mutex<HashMap<i64, tl::types::Document>>>, what: Value) -> Result<Value> {
    let path = text(&what, "path");
    match what["do"].as_str().unwrap_or_default() {
        "download" | "thumb" => {
            let peer = peer.ok_or_else(|| Error::Invalid("Demido does not know this chat at Telegram yet.".into()))?;
            let id = msg_id(&what)?;
            let m = client.get_messages_by_id(peer, &[id]).await.map_err(net)?.into_iter().flatten().next().ok_or_else(|| Error::NotFound("Telegram has no such message any more.".into()))?;
            if what["do"] == "download" {
                let media = m.media().ok_or_else(|| Error::NotFound("This message carries no file.".into()))?;
                let file = Located::of(&media).ok_or_else(|| Error::NotFound("This file cannot be fetched.".into()))?;
                let size = save(&client, &file, &path, true).await?;
                return Ok(json!({ "size": size }));
            }
            // A thumbnail: the bubble's photo, a video's or a document's picture, a link's preview's photo.
            let wanted = text(&what, "size");
            // A thumbnail is kept in its photo's or its document's own data centre, which grammers does not say.
            let (sizes, dc): (Vec<PhotoSize>, Option<i32>) = match (m.media(), &m.raw) {
                (Some(Media::Photo(p)), _) => (p.thumbs(), p.dc_id()),
                (Some(Media::Document(d)), _) => (d.thumbs(), d.dc_id()),
                (Some(Media::Sticker(s)), _) => (s.document.thumbs(), s.document.dc_id()),
                (_, tl::enums::Message::Message(raw)) => match &raw.media {
                    Some(tl::enums::MessageMedia::WebPage(w)) => match &w.webpage {
                        tl::enums::WebPage::Page(p) => p.photo.clone().map(grammers_client::media::Photo::from_raw).map(|ph| (ph.thumbs(), ph.dc_id())).unwrap_or_default(),
                        _ => (Vec::new(), None),
                    },
                    _ => (Vec::new(), None),
                },
                _ => (Vec::new(), None),
            };
            let size = sizes
                .iter()
                .find(|s| s.photo_type() == wanted && matches!(s, PhotoSize::Size(_) | PhotoSize::Progressive(_)))
                .or_else(|| sizes.iter().filter(|s| matches!(s, PhotoSize::Size(_) | PhotoSize::Progressive(_))).max_by_key(|s| s.size()))
                .ok_or_else(|| Error::NotFound("This message has no thumbnail.".into()))?;
            let mut file = Located::of(size).ok_or_else(|| Error::NotFound("This thumbnail cannot be fetched.".into()))?;
            file.dc = dc.or(file.dc);
            if let Err(e) = save(&client, &file, &path, what["patient"] == true).await {
                let kind = match m.media() {
                    Some(Media::Photo(_)) => "photo",
                    Some(Media::Document(_)) => "document",
                    Some(Media::Sticker(_)) => "sticker",
                    _ => "web page",
                };
                tracing::warn!("A Telegram thumbnail was not fetched: {kind}, size {}, {} bytes, data centre {:?}: {e}", size.photo_type(), size.size(), file.dc);
                return Err(e);
            }
            Ok(json!({}))
        }
        "picture" => {
            let Some(peer) = whole else { return Ok(json!({ "url": null })) };
            match peer.photo(false).await.map_err(net)? {
                Some(photo) => {
                    client.download_media(&photo, &path).await.map_err(net)?;
                    Ok(json!({ "saved": true }))
                }
                None => Ok(json!({ "url": null })),
            }
        }
        "story_file" => {
            let peer = peer.ok_or_else(|| Error::Invalid("Demido does not know who showed this story.".into()))?;
            let media = story_media(&client, peer, msg_id(&what)?).await?;
            let file = Located::of(&media).ok_or_else(|| Error::NotFound("This story's file cannot be fetched.".into()))?;
            save(&client, &file, &path, true).await?;
            Ok(json!({}))
        }
        // A secret chat's file, as Telegram keeps it: encrypted; the core decrypts it (`secrets.rs`, G45).
        "secret_file" => {
            let id: i64 = text(&what, "id").parse().map_err(|_| Error::Invalid("no such file".into()))?;
            let access_hash: i64 = text(&what, "access_hash").parse().map_err(|_| Error::Invalid("no such file".into()))?;
            let file =
                Located { location: tl::types::InputEncryptedFileLocation { id, access_hash }.into(), size: what["size"].as_u64().map(|s| s as usize), dc: what["dc"].as_i64().map(|d| d as i32) };
            let size = save(&client, &file, &path, true).await?;
            Ok(json!({ "size": size }))
        }
        "sticker_file" => {
            let id: i64 = text(&what, "doc").parse().map_err(|_| Error::Invalid("no such sticker".into()))?;
            let doc = docs.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned().ok_or_else(|| Error::NotFound("Demido does not have this sticker any more.".into()))?;
            save(&client, &Located::document(&doc, None), &path, true).await?;
            Ok(json!({ "mime": doc.mime_type }))
        }
        other => Err(Error::Invalid(format!("Telegram does not do \"{other}\" here."))),
    }
}

/* ───────── secret chats (G45): Telegram's side; the encryption is the core's (`secret.rs`) ───────── */

/// A secret chat as Telegram says it is.
fn encrypted_chat_json(c: &tl::enums::EncryptedChat) -> Value {
    use tl::enums::EncryptedChat as E;
    match c {
        E::Empty(x) => json!({ "kind": "empty", "id": x.id }),
        E::Waiting(x) => json!({ "kind": "waiting", "id": x.id, "access_hash": x.access_hash.to_string(), "admin": x.admin_id.to_string(), "participant": x.participant_id.to_string() }),
        E::Requested(x) => {
            json!({ "kind": "requested", "id": x.id, "access_hash": x.access_hash.to_string(), "admin": x.admin_id.to_string(), "participant": x.participant_id.to_string(), "g_a": b64(&x.g_a), "date": x.date })
        }
        E::Chat(x) => json!({
            "kind": "ready", "id": x.id, "access_hash": x.access_hash.to_string(), "admin": x.admin_id.to_string(), "participant": x.participant_id.to_string(),
            "g_a_or_b": b64(&x.g_a_or_b), "fingerprint": x.key_fingerprint.to_string(),
        }),
        E::Discarded(x) => json!({ "kind": "discarded", "id": x.id, "history_deleted": x.history_deleted }),
    }
}

fn encrypted_file_json(f: &tl::enums::EncryptedFile) -> Value {
    match f {
        tl::enums::EncryptedFile::File(f) => json!({ "id": f.id.to_string(), "access_hash": f.access_hash.to_string(), "size": f.size, "dc": f.dc_id, "fingerprint": f.key_fingerprint }),
        tl::enums::EncryptedFile::Empty => Value::Null,
    }
}

fn encrypted_message_json(m: &tl::enums::EncryptedMessage) -> Value {
    match m {
        tl::enums::EncryptedMessage::Message(m) => {
            json!({ "service": false, "random_id": m.random_id.to_string(), "chat": m.chat_id, "date": m.date, "bytes": b64(&m.bytes), "file": encrypted_file_json(&m.file) })
        }
        tl::enums::EncryptedMessage::Service(m) => json!({ "service": true, "random_id": m.random_id.to_string(), "chat": m.chat_id, "date": m.date, "bytes": b64(&m.bytes) }),
    }
}

fn input_encrypted(what: &Value) -> Result<tl::enums::InputEncryptedChat> {
    let chat_id = what["chat"].as_i64().ok_or_else(|| Error::Invalid("no such secret chat".into()))? as i32;
    let access_hash: i64 = what["access_hash"].as_str().and_then(|a| a.parse().ok()).ok_or_else(|| Error::Invalid("no such secret chat".into()))?;
    Ok(tl::types::InputEncryptedChat { chat_id, access_hash }.into())
}

fn bytes_of(what: &Value, key: &str) -> Result<Vec<u8>> {
    what[key].as_str().and_then(unb64).ok_or_else(|| Error::Invalid(format!("no {key}")))
}

/// What the core asks of Telegram for a secret chat.
async fn ask_secret(client: &Client, known: &Known, what: &Value, done: &Reply<Value>) -> Result<Value> {
    use tl::functions::messages as m;
    match what["do"].as_str().unwrap_or_default() {
        "secret_dh" => match client.invoke(&m::GetDhConfig { version: 0, random_length: 256 }).await.map_err(net)? {
            tl::enums::messages::DhConfig::Config(c) => Ok(json!({ "g": c.g, "p": b64(&c.p), "random": b64(&c.random) })),
            tl::enums::messages::DhConfig::NotModified(c) => Ok(json!({ "random": b64(&c.random) })),
        },
        "secret_request" => {
            let user: tl::enums::InputUser = (&known.peer(&text(what, "user"))?).into();
            let random_id = what["random_id"].as_i64().unwrap_or(1) as i32;
            let chat = client.invoke(&m::RequestEncryption { user_id: user, random_id, g_a: bytes_of(what, "g_a")? }).await.map_err(net)?;
            Ok(json!({ "chat": encrypted_chat_json(&chat) }))
        }
        "secret_accept" => {
            let fingerprint: i64 = text(what, "fingerprint").parse().map_err(|_| Error::Invalid("no fingerprint".into()))?;
            let chat = client.invoke(&m::AcceptEncryption { peer: input_encrypted(what)?, g_b: bytes_of(what, "g_b")?, key_fingerprint: fingerprint }).await.map_err(net)?;
            Ok(json!({ "chat": encrypted_chat_json(&chat) }))
        }
        "secret_discard" => {
            let chat_id = what["chat"].as_i64().unwrap_or(0) as i32;
            client.invoke(&m::DiscardEncryption { delete_history: what["delete"] == true, chat_id }).await.map_err(net)?;
            Ok(json!({}))
        }
        "secret_send" => {
            let peer = input_encrypted(what)?;
            let random_id: i64 = text(what, "random_id").parse().map_err(|_| Error::Invalid("no random id".into()))?;
            let data = bytes_of(what, "data")?;
            let silent = what["silent"] == true;
            let sent = if what["service"] == true {
                begin(done)?;
                client.invoke(&m::SendEncryptedService { peer, random_id, data }).await
            } else if let Some(path) = what["file"]["path"].as_str() {
                // The file is already encrypted by the core; Telegram is told its fingerprint, never its key.
                let uploaded = client.upload_file(path).await.map_err(|e| refused::not_uploaded("Telegram", &e))?;
                let key_fingerprint = what["file"]["fingerprint"].as_i64().unwrap_or(0) as i32;
                let file: tl::enums::InputEncryptedFile = match uploaded.raw {
                    tl::enums::InputFile::File(f) => tl::types::InputEncryptedFileUploaded { id: f.id, parts: f.parts, md5_checksum: f.md5_checksum, key_fingerprint }.into(),
                    tl::enums::InputFile::Big(f) => tl::types::InputEncryptedFileBigUploaded { id: f.id, parts: f.parts, key_fingerprint }.into(),
                    tl::enums::InputFile::StoryDocument(_) => return Err(Error::Invalid("not a file to send".into())),
                };
                begin(done)?;
                client.invoke(&m::SendEncryptedFile { silent, peer, random_id, data, file }).await
            } else {
                begin(done)?;
                client.invoke(&m::SendEncrypted { silent, peer, random_id, data }).await
            };
            let sent = match sent {
                Ok(sent) => sent,
                Err(e) if sent_already(&e) => return Ok(json!({})),
                Err(e) => return Err(went_or_not(e)),
            };
            Ok(match sent {
                tl::enums::messages::SentEncryptedMessage::Message(s) => json!({ "date": s.date }),
                tl::enums::messages::SentEncryptedMessage::SentEncryptedFile(s) => json!({ "date": s.date, "file": encrypted_file_json(&s.file) }),
            })
        }
        "secret_read" => {
            client.invoke(&m::ReadEncryptedHistory { peer: input_encrypted(what)?, max_date: what["max_date"].as_i64().unwrap_or(0) as i32 }).await.map_err(net)?;
            Ok(json!({}))
        }
        "secret_typing" => {
            client.invoke(&m::SetEncryptedTyping { peer: input_encrypted(what)?, typing: what["state"] != "paused" }).await.map_err(net)?;
            Ok(json!({}))
        }
        "secret_ack" => {
            client.invoke(&m::ReceivedQueue { max_qts: what["qts"].as_i64().unwrap_or(0) as i32 }).await.map_err(net)?;
            Ok(json!({}))
        }
        other => Err(Error::Invalid(format!("Telegram does not do \"{other}\" here."))),
    }
}

/// The protocol Demido's calls speak: Telegram Web A's (tgcalls 13.0.0 over WebRTC), with the layers Telegram's
/// documentation gives.
fn call_protocol() -> tl::enums::PhoneCallProtocol {
    tl::types::PhoneCallProtocol { udp_p2p: true, udp_reflector: true, min_layer: 65, max_layer: 92, library_versions: vec!["13.0.0".into()] }.into()
}

fn input_call(what: &Value) -> Result<tl::enums::InputPhoneCall> {
    let id: i64 = text(what, "call").parse().map_err(|_| Error::Invalid("no such call".into()))?;
    let access_hash: i64 = text(what, "access_hash").parse().map_err(|_| Error::Invalid("no such call".into()))?;
    Ok(tl::types::InputPhoneCall { id, access_hash }.into())
}

/// A call as Telegram says it, for the core and the window: its state, the key exchange's public values (the
/// private ones never leave the window), where to connect, and why it ended.
pub fn phone_call_json(call: &tl::enums::PhoneCall) -> Value {
    use tl::enums::PhoneCall as P;
    let protocol = |p: &tl::enums::PhoneCallProtocol| {
        let tl::enums::PhoneCallProtocol::Protocol(p) = p;
        p.library_versions.clone()
    };
    match call {
        P::Empty(c) => json!({ "id": c.id.to_string(), "state": "empty" }),
        P::Waiting(c) => {
            json!({ "id": c.id.to_string(), "state": "waiting", "access_hash": c.access_hash.to_string(), "admin": c.admin_id.to_string(), "participant": c.participant_id.to_string(), "video": c.video, "date": c.date, "protocol": protocol(&c.protocol), "received": c.receive_date })
        }
        P::Requested(c) => {
            json!({ "id": c.id.to_string(), "state": "requested", "access_hash": c.access_hash.to_string(), "admin": c.admin_id.to_string(), "participant": c.participant_id.to_string(), "video": c.video, "date": c.date, "protocol": protocol(&c.protocol), "g_a_hash": b64(&c.g_a_hash) })
        }
        P::Accepted(c) => {
            json!({ "id": c.id.to_string(), "state": "accepted", "access_hash": c.access_hash.to_string(), "admin": c.admin_id.to_string(), "participant": c.participant_id.to_string(), "video": c.video, "date": c.date, "protocol": protocol(&c.protocol), "g_b": b64(&c.g_b) })
        }
        P::Call(c) => {
            let connections: Vec<Value> = c
                .connections
                .iter()
                .filter_map(|k| match k {
                    tl::enums::PhoneConnection::Webrtc(w) => {
                        Some(json!({ "ip": w.ip, "ipv6": w.ipv6, "port": w.port, "username": w.username, "password": w.password, "turn": w.turn, "stun": w.stun }))
                    }
                    // Telegram's own reflectors speak tgcalls' UDP protocol, which a browser cannot.
                    tl::enums::PhoneConnection::Connection(_) => None,
                })
                .collect();
            let custom = c.custom_parameters.as_ref().map(|tl::enums::DataJson::Json(d)| d.data.clone());
            json!({ "id": c.id.to_string(), "state": "active", "access_hash": c.access_hash.to_string(), "admin": c.admin_id.to_string(), "participant": c.participant_id.to_string(), "video": c.video, "date": c.date, "protocol": protocol(&c.protocol), "g_a_or_b": b64(&c.g_a_or_b), "fingerprint": c.key_fingerprint.to_string(), "p2p": c.p2p_allowed, "connections": connections, "custom": custom, "started": c.start_date })
        }
        P::Discarded(c) => {
            let reason = match &c.reason {
                Some(tl::enums::PhoneCallDiscardReason::Missed) => "missed",
                Some(tl::enums::PhoneCallDiscardReason::Busy) => "busy",
                Some(tl::enums::PhoneCallDiscardReason::Hangup) => "hangup",
                Some(tl::enums::PhoneCallDiscardReason::MigrateConferenceCall(_)) => "conference",
                Some(tl::enums::PhoneCallDiscardReason::Disconnect) | None => "disconnect",
            };
            json!({ "id": c.id.to_string(), "state": "discarded", "video": c.video, "reason": reason, "duration": c.duration })
        }
    }
}

/// What the core asks of Telegram for a call (G49): the key exchange's steps as the window gives them, the
/// window's signaling, the end.
async fn ask_call(client: &Client, known: &Known, what: &Value) -> Result<Value> {
    use tl::functions::phone as p;
    let call_of = |got: tl::enums::phone::PhoneCall| {
        let tl::enums::phone::PhoneCall::Call(got) = got;
        json!({ "call": phone_call_json(&got.phone_call) })
    };
    match what["do"].as_str().unwrap_or_default() {
        "call_dh" => match client.invoke(&tl::functions::messages::GetDhConfig { version: 0, random_length: 256 }).await.map_err(net)? {
            tl::enums::messages::DhConfig::Config(c) => Ok(json!({ "g": c.g, "p": b64(&c.p), "random": b64(&c.random) })),
            tl::enums::messages::DhConfig::NotModified(_) => Err(Error::Net("Telegram gave no key exchange's numbers.".into())),
        },
        "call_config" => {
            let tl::enums::DataJson::Json(d) = client.invoke(&p::GetCallConfig {}).await.map_err(net)?;
            Ok(json!({ "data": d.data }))
        }
        "call_request" => {
            let user: tl::enums::InputUser = (&known.peer(&text(what, "user"))?).into();
            let random_id = what["random_id"].as_i64().unwrap_or_else(|| {
                let mut b = [0u8; 4];
                getrandom::fill(&mut b).expect("the system gives randomness");
                i32::from_le_bytes(b).into()
            }) as i32;
            let got = client.invoke(&p::RequestCall { video: what["video"] == true, user_id: user, random_id, g_a_hash: bytes_of(what, "g_a_hash")?, protocol: call_protocol() }).await.map_err(net)?;
            Ok(call_of(got))
        }
        "call_received" => {
            client.invoke(&p::ReceivedCall { peer: input_call(what)? }).await.map_err(net)?;
            Ok(json!({}))
        }
        "call_accept" => Ok(call_of(client.invoke(&p::AcceptCall { peer: input_call(what)?, g_b: bytes_of(what, "g_b")?, protocol: call_protocol() }).await.map_err(net)?)),
        "call_confirm" => {
            let key_fingerprint: i64 = text(what, "fingerprint").parse().map_err(|_| Error::Invalid("no fingerprint".into()))?;
            Ok(call_of(client.invoke(&p::ConfirmCall { peer: input_call(what)?, g_a: bytes_of(what, "g_a")?, key_fingerprint, protocol: call_protocol() }).await.map_err(net)?))
        }
        "call_discard" => {
            let reason = match what["reason"].as_str().unwrap_or_default() {
                "missed" => tl::enums::PhoneCallDiscardReason::Missed,
                "busy" => tl::enums::PhoneCallDiscardReason::Busy,
                "disconnect" => tl::enums::PhoneCallDiscardReason::Disconnect,
                _ => tl::enums::PhoneCallDiscardReason::Hangup,
            };
            let duration = what["duration"].as_i64().unwrap_or(0) as i32;
            client.invoke(&p::DiscardCall { video: what["video"] == true, peer: input_call(what)?, duration, reason, connection_id: 0 }).await.map_err(net)?;
            Ok(json!({}))
        }
        "call_signal" => {
            client.invoke(&p::SendSignalingData { peer: input_call(what)?, data: bytes_of(what, "data")? }).await.map_err(net)?;
            Ok(json!({}))
        }
        other => Err(Error::Invalid(format!("Telegram does not do \"{other}\" here."))),
    }
}

/// A file of this computer given to Telegram, as what it is sent as.
async fn upload(client: &Client, f: &serde_json::Map<String, Value>) -> Result<tl::enums::InputMedia> {
    let word = |key: &str| f.get(key).and_then(Value::as_str);
    let number = |key: &str| f.get(key).and_then(Value::as_i64).unwrap_or(0) as i32;
    let path = word("path").ok_or_else(|| Error::Invalid("no file".into()))?;
    let file = client.upload_file(path).await.map_err(|e| refused::not_uploaded("Telegram", &e))?.raw;
    let mime = word("mime").unwrap_or("application/octet-stream");
    let duration = Duration::from_secs(f.get("seconds").and_then(Value::as_u64).unwrap_or(0));
    let (w, h) = (number("width"), number("height"));
    let named = word("name").map(|n| Attribute::FileName(n.to_string()).into());
    let video = || tl::enums::DocumentAttribute::from(Attribute::Video { round_message: false, supports_streaming: true, duration, w, h });
    Ok(match word("kind").unwrap_or("document") {
        "image" => tl::types::InputMediaUploadedPhoto { spoiler: false, live_photo: false, file, stickers: None, ttl_seconds: None, video: None }.into(),
        // A picture made into a sticker: marked a sticker, of no set, so Telegram shows it as one.
        "sticker" => document(
            file,
            "image/webp",
            vec![
                tl::types::DocumentAttributeSticker { mask: false, alt: word("emoji").unwrap_or("🙂").into(), stickerset: tl::enums::InputStickerSet::Empty, mask_coords: None }.into(),
                tl::types::DocumentAttributeImageSize { w: if w > 0 { w } else { 512 }, h: if h > 0 { h } else { 512 } }.into(),
                tl::types::DocumentAttributeFilename { file_name: "sticker.webp".into() }.into(),
            ],
            false,
        ),
        "voice" => {
            let waveform = word("waveform").and_then(unb64).map(|w| waveform_in(&w));
            document(file, "audio/ogg", vec![Attribute::Voice { duration, waveform }.into()], false)
        }
        // A GIF is a silent video Telegram plays over and over: marked animated, which grammers' own attributes
        // cannot say.
        "gif" => document(file, mime, vec![video(), tl::enums::DocumentAttribute::Animated], true),
        "video" => document(file, mime, std::iter::once(video()).chain(named).collect(), false),
        "audio" => document(file, mime, std::iter::once(Attribute::Audio { duration, title: None, performer: None }.into()).chain(named).collect(), false),
        _ => document(file, mime, vec![named.unwrap_or_else(|| Attribute::FileName("file".into()).into())], false),
    })
}

/// Does what the window or a model asks, as WhatsApp's helper does; answers as it does. What sends something says so
/// itself, just before it goes (a file is uploaded first); everything else is begun here.
pub async fn ask(client: &Client, known: &Known, me: &str, what: &Value, done: &Reply<Value>) -> Result<Value> {
    if !matches!(what["do"].as_str(), Some("send" | "forward" | "comment" | "story_post" | "story_reply" | "secret_send")) {
        begin(done)?;
    }
    if what["do"].as_str().is_some_and(|d| d.starts_with("secret_")) {
        return ask_secret(client, known, what, done).await;
    }
    if what["do"].as_str().is_some_and(|d| d.starts_with("call_")) {
        return ask_call(client, known, what).await;
    }
    let chat = text(what, "chat");
    match what["do"].as_str().unwrap_or_default() {
        "send" => {
            let peer = known.peer(&chat)?;
            let mut going = Going {
                text: text(what, "text"),
                entities: entities_in(known, &what["entities"]),
                silent: what["silent"] == true,
                schedule: what["schedule"].as_i64().map(|at| at as i32),
                ..Going::default()
            };
            // Into a forum's topic: an answer to its first message (the General topic takes none).
            going.answers = what["quote"]["id"].as_str().and_then(|q| q.parse().ok()).or_else(|| what["topic"].as_str().and_then(|t| t.parse::<i32>().ok()).filter(|t| *t > 1));
            if let Some(p) = what["poll"].as_object() {
                let words = |t: &str| tl::enums::TextWithEntities::from(tl::types::TextWithEntities { text: t.trim().into(), entities: vec![] });
                let options: Vec<&str> = p.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter(|o| !o.trim().is_empty()).collect();
                let question = p.get("question").and_then(Value::as_str).unwrap_or_default();
                if question.trim().is_empty() || options.len() < 2 {
                    return Err(Error::Invalid("A poll needs a question and two answers at least.".into()));
                }
                let poll = tl::types::Poll {
                    id: crate::now_ms(),
                    closed: false,
                    public_voters: false,
                    multiple_choice: p.get("multiple") == Some(&Value::Bool(true)),
                    quiz: false,
                    open_answers: false,
                    revoting_disabled: false,
                    shuffle_answers: false,
                    hide_results_until_close: false,
                    creator: false,
                    subscribers_only: false,
                    question: words(question),
                    answers: options.iter().map(|o| tl::types::InputPollAnswer { text: words(o), media: None }.into()).collect(),
                    close_period: None,
                    close_date: None,
                    countries_iso2: None,
                    hash: 0,
                };
                going.carries = Some(json!({ "kind": "poll", "question": question }));
                going.media = Some(tl::types::InputMediaPoll { poll: poll.into(), correct_answers: None, attached_media: None, solution: None, solution_entities: None, solution_media: None }.into());
            } else if what["contact"].is_object() {
                let card = &what["contact"];
                going.media = Some(tl::types::InputMediaContact { phone_number: text(card, "phone"), first_name: text(card, "name"), last_name: String::new(), vcard: String::new() }.into());
                going.carries = Some(json!({ "kind": "contact", "name": card["name"] }));
            } else if let Some(sticker) = what["sticker"].as_str() {
                going.media = Some(sticker_media(known, sticker)?.into());
                let size = sticker.parse().ok().and_then(|id: i64| locked(&known.docs).get(&id).map(|d| d.size));
                going.carries = Some(json!({ "kind": "sticker", "size": size }));
            } else if let Some(doc) = what["emoji"].as_str() {
                // A custom emoji, sent on its own as Telegram's apps send one: its emoji, with the custom emoji over it.
                let (alt, document_id) = custom_emoji_of(known, doc)?;
                let length = alt.encode_utf16().count() as i32;
                going.text = alt;
                going.entities = Some(vec![tl::types::MessageEntityCustomEmoji { offset: 0, length, document_id }.into()]);
            } else if let Some(copy) = what["copy"].as_object() {
                // What another message carries (a sticker or a GIF seen in a chat), sent again as it is.
                let from = known.peer(copy.get("chat").and_then(Value::as_str).unwrap_or_default())?;
                let id: i32 = copy.get("id").and_then(Value::as_str).and_then(|i| i.parse().ok()).ok_or_else(|| Error::Invalid("no such message".into()))?;
                let m = client.get_messages_by_id(from, &[id]).await.map_err(net)?.into_iter().flatten().next().ok_or_else(|| Error::NotFound("Telegram has no such message any more.".into()))?;
                let media = m.media().and_then(|m| m.to_raw_input_media()).ok_or_else(|| Error::NotFound("That message carries nothing to send.".into()))?;
                (going.media, going.carries) = (Some(media), m.media().and_then(media_json));
            } else if let Some(more) = what["more"].as_array().filter(|m| !m.is_empty()) {
                let files: Vec<&Value> = std::iter::once(&what["file"]).chain(more).collect();
                let lines = album(client, me, peer, going, &files, what, done).await?;
                return Ok(json!({ "lines": lines.iter().map(super::more::line_json).collect::<Vec<_>>() }));
            } else if let Some(f) = what["file"].as_object() {
                going.media = Some(upload(client, f).await?);
                going.carries = Some(Value::Object(f.clone()));
            }
            Ok(json!({ "line": super::more::line_json(&deliver(client, me, peer, going, what, done).await?) }))
        }
        "forward" => {
            let from = known.peer(&chat)?;
            let to = known.peer(&text(what, "to"))?;
            let ids: Vec<i32> = what["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().and_then(|i| i.parse().ok())).collect();
            let sid = random_id(what).to_string();
            let random_ids: Vec<i64> = (0..ids.len()).map(|n| nth_random_id(&sid, n)).collect();
            let answered = |lines: Vec<Line>| json!({ "lines": lines.iter().map(super::more::line_json).collect::<Vec<_>>() });
            let look = Look::of(what);
            if what["again"].is_i64()
                && let Some(lines) = forwarded_before(client, me, from, &ids, to, &look).await?
            {
                return Ok(answered(lines));
            }
            let forward = tl::functions::messages::ForwardMessages {
                silent: false,
                background: false,
                with_my_score: false,
                drop_author: false,
                drop_media_captions: false,
                noforwards: false,
                from_ephemeral: false,
                allow_paid_floodskip: false,
                from_peer: input_peer(from),
                id: ids.clone(),
                random_id: random_ids.clone(),
                to_peer: input_peer(to),
                top_msg_id: None,
                reply_to: None,
                schedule_date: None,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                video_timestamp: None,
                allow_paid_stars: None,
                suggested_post: None,
            };
            begin(done)?;
            let updates = match client.invoke(&forward).await {
                Ok(updates) => updates,
                Err(e) if sent_already(&e) => {
                    let found = forwarded_before(client, me, from, &ids, to, &look).await?;
                    return found.map(answered).ok_or_else(|| Error::Unsure("Telegram has these messages already: they were forwarded the first time. Look in the chat.".into()));
                }
                Err(e) => return Err(went_or_not(e)),
            };
            let lines: Vec<Line> = made(updates, &random_ids, me).into_iter().flatten().collect();
            if lines.is_empty() {
                return Err(Error::Unsure("Telegram forwarded the messages, but did not say which they are now. Look in the chat.".into()));
            }
            Ok(answered(lines))
        }
        "react" => {
            let peer = known.peer(&chat)?;
            let id = msg_id(what)?;
            let emoji = text(what, "emoji");
            if emoji.is_empty() {
                client.send_reactions(peer, id, grammers_client::message::InputReactions::remove()).await.map_err(net)?;
            } else if let Some(doc) = emoji.strip_prefix("custom:") {
                // Someone's custom emoji reaction, given too: Telegram takes it from Premium accounts.
                let doc: i64 = doc.parse().map_err(|_| Error::Invalid("no such emoji".into()))?;
                client.send_reactions(peer, id, grammers_client::message::InputReactions::custom_emoji(doc)).await.map_err(net)?;
            } else {
                client.send_reactions(peer, id, emoji.as_str()).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        "vote" => {
            let peer = known.peer(&chat)?;
            let id = msg_id(what)?;
            let options: Vec<Vec<u8>> = what["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str().and_then(unb64)).collect();
            client.invoke(&tl::functions::messages::SendVote { peer: input_peer(peer), msg_id: id, options }).await.map_err(net)?;
            // The vote is given; the counts, if they cannot be read now, come by themselves.
            let m = client.get_messages_by_id(peer, &[id]).await.ok().into_iter().flatten().flatten().next();
            Ok(json!({ "line": m.map(|m| super::more::line_json(&line_of(&m, me, 0))) }))
        }
        "press" => {
            let peer = known.peer(&chat)?;
            let answer = client
                .invoke(&tl::functions::messages::GetBotCallbackAnswer { game: false, peer: input_peer(peer), msg_id: msg_id(what)?, data: what["data"].as_str().and_then(unb64), password: None })
                .await
                .map_err(net)?;
            let tl::enums::messages::BotCallbackAnswer::Answer(a) = answer;
            Ok(json!({ "message": a.message, "alert": a.alert, "url": a.url }))
        }
        // A forum's topic read up to a message, as Telegram's apps read one topic at a time (DECISIONS G39).
        "read" if what["topic"].is_string() => {
            let peer = known.peer(&chat)?;
            let topic: i32 = text(what, "topic").parse().map_err(|_| Error::Invalid("No such topic.".into()))?;
            let read = tl::functions::messages::ReadDiscussion { peer: input_peer(peer), msg_id: topic, read_max_id: text(what, "id").parse().unwrap_or(0) };
            match client.invoke(&read).await {
                Ok(_) => {}
                // Where Telegram has no thread for the General topic, only the whole group could be read, and what is new in
                // the other topics would be read with it, unseen: it stays unread there.
                Err(e) if topic == GENERAL && no_thread(&e) => {}
                Err(e) => return Err(net(e)),
            }
            Ok(json!({}))
        }
        "read" => {
            let peer = known.peer(&chat)?;
            client.mark_as_read(peer).await.map_err(net)?;
            // Those that name the person are counted apart, and read apart.
            if what["named"] == true {
                client.invoke(&tl::functions::messages::ReadMentions { peer: input_peer(peer), top_msg_id: None }).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        // A forum group's topics, as Telegram lists them, the latest active first (DECISIONS G39).
        "topics" => {
            let ask = tl::functions::messages::GetForumTopics { peer: input_peer(known.peer(&chat)?), q: None, offset_date: 0, offset_id: 0, offset_topic: 0, limit: 100 };
            let tl::enums::messages::ForumTopics::Topics(got) = client.invoke(&ask).await.map_err(net)?;
            let topics: Vec<Value> = got
                .topics
                .iter()
                .filter_map(|t| match t {
                    tl::enums::ForumTopic::Topic(t) => Some(json!({
                        "id": t.id.to_string(), "title": t.title, "color": t.icon_color, "emoji": t.icon_emoji_id.map(|e| e.to_string()), "closed": t.closed,
                        "pinned": t.pinned, "hidden": t.hidden, "unread": t.unread_count, "top": t.top_message.to_string(),
                    })),
                    tl::enums::ForumTopic::Deleted(_) => None,
                })
                .collect();
            Ok(json!({ "topics": topics }))
        }
        // A topic's newest messages, or the 50 before one.
        "older" if what["topic"].is_string() => {
            let peer = known.peer(&chat)?;
            let topic: i32 = text(what, "topic").parse().map_err(|_| Error::Invalid("No such topic.".into()))?;
            let before: i32 = text(what, "id").parse().unwrap_or(0);
            let up_to = known.read_out(&chat);
            let ask = tl::functions::messages::GetReplies { peer: input_peer(peer), msg_id: topic, offset_id: before, offset_date: 0, add_offset: 0, limit: 50, max_id: 0, min_id: 0, hash: 0 };
            match client.invoke(&ask).await {
                Ok(got) => {
                    let more = many_in(&got) >= PAGE;
                    Ok(json!({ "lines": lines_of_raw(got, me, up_to), "more": more }))
                }
                // The General topic, where Telegram keeps it as the group's own history: its messages are those in
                // no other topic.
                Err(e) if topic == GENERAL && no_thread(&e) => page(client, me, peer, before, up_to, true).await,
                Err(e) => Err(net(e)),
            }
        }
        // A channel post's comments, from its discussion group, the newest 50 or the 50 before one (DECISIONS G39).
        "comments" => {
            let peer = known.peer(&chat)?;
            let ask = tl::functions::messages::GetReplies {
                peer: input_peer(peer),
                msg_id: msg_id(what)?,
                offset_id: text(what, "before").parse().unwrap_or(0),
                offset_date: 0,
                add_offset: 0,
                limit: 50,
                max_id: 0,
                min_id: 0,
                hash: 0,
            };
            let got = client.invoke(&ask).await.map_err(net)?;
            learn_chats(client, known, chats_in(&got)).await;
            Ok(json!({ "lines": lines_of_raw(got, me, 0) }))
        }
        // A comment on a channel's post: an answer, in the discussion group, to the post's copy there, or to a comment.
        "comment" => {
            let peer = known.peer(&chat)?;
            let tl::enums::messages::DiscussionMessage::Message(d) =
                client.invoke(&tl::functions::messages::GetDiscussionMessage { peer: input_peer(peer), msg_id: msg_id(what)? }).await.map_err(net)?;
            learn_chats(client, known, d.chats.clone()).await;
            let first = d
                .messages
                .iter()
                .find_map(|m| match m {
                    tl::enums::Message::Message(m) => Some(m),
                    _ => None,
                })
                .ok_or_else(|| Error::NotFound("This post takes no comments now.".into()))?;
            let group = chat_id(PeerId::from(first.peer_id.clone()));
            let to = what["quote"]["id"].as_str().and_then(|q| q.parse::<i32>().ok()).unwrap_or(first.id);
            let going = Going { text: text(what, "text"), entities: entities_in(known, &what["entities"]), answers: Some(to), ..Going::default() };
            Ok(json!({ "line": super::more::line_json(&deliver(client, me, known.peer(&group)?, going, what, done).await?) }))
        }
        "typing" => {
            let action = match what["state"].as_str() {
                Some("recording") => tl::enums::SendMessageAction::SendMessageRecordAudioAction,
                Some("paused") => tl::enums::SendMessageAction::SendMessageCancelAction,
                _ => tl::enums::SendMessageAction::SendMessageTypingAction,
            };
            client.action(known.peer(&chat)?).oneshot(action).await.map_err(net)?;
            Ok(json!({}))
        }
        // A chat's newest messages, or the 50 before one.
        "history" => page(client, me, known.peer(&chat)?, 0, known.read_out(&chat), false).await,
        "older" => page(client, me, known.peer(&chat)?, text(what, "id").parse().unwrap_or(0), known.read_out(&chat), false).await,
        // The messages around one, or the 50 after one, in the chat or in one of a forum's topics.
        "around" | "newer" => {
            let (id, around) = (msg_id(what)?, what["do"] == "around");
            let limit = if around { 2 * PAGE as i32 } else { PAGE as i32 };
            // Counted from the first message that is newer than this one, so many places back.
            let (offset_id, add_offset) = if around { (id, -(limit / 2)) } else { (id + 1, -limit) };
            let got = beside(client, known.peer(&chat)?, what["topic"].as_str(), offset_id, add_offset, limit).await?;
            let mut lines = lines_of_raw(got, me, known.read_out(&chat));
            if !around {
                lines.retain(|l| l["id"].as_str().and_then(|i| i.parse::<i32>().ok()).is_some_and(|i| i > id));
            }
            let of = |newer: bool| lines.iter().filter_map(|l| l["id"].as_str()?.parse::<i32>().ok()).filter(|i| if newer { *i > id } else { *i < id }).count() as i32;
            let half = if around { limit / 2 - 1 } else { limit };
            Ok(json!({ "more": of(false) >= half, "newer": of(true) >= half, "lines": lines }))
        }
        // The first message of a day: Telegram counts from a time as well as from a message.
        "at" => {
            let peer = known.peer(&chat)?;
            let date = i32::try_from(what["at"].as_i64().unwrap_or(0) / 1000).unwrap_or(0);
            let ask = tl::functions::messages::GetHistory { peer: input_peer(peer), offset_id: 0, offset_date: date, add_offset: -1, limit: 1, max_id: 0, min_id: 0, hash: 0 };
            Ok(json!({ "lines": lines_of_raw(client.invoke(&ask).await.map_err(net)?, me, 0) }))
        }
        // Messages found by Telegram itself, in all there are of a chat: by words, or by what they carry.
        "find" => {
            use tl::enums::MessagesFilter as F;
            let filter = match what["kind"].as_str().unwrap_or_default() {
                "photos" => F::InputMessagesFilterPhotoVideo,
                "files" => F::InputMessagesFilterDocument,
                "links" => F::InputMessagesFilterUrl,
                "voice" => F::InputMessagesFilterRoundVoice,
                "music" => F::InputMessagesFilterMusic,
                "named" => F::InputMessagesFilterMyMentions,
                _ => F::InputMessagesFilterEmpty,
            };
            let ask = tl::functions::messages::Search {
                peer: input_peer(known.peer(&chat)?),
                q: text(what, "q"),
                from_id: None,
                saved_peer_id: None,
                saved_reaction: None,
                top_msg_id: what["topic"].as_str().and_then(|t| t.parse().ok()),
                filter,
                min_date: 0,
                max_date: 0,
                offset_id: text(what, "before").parse().unwrap_or(0),
                add_offset: 0,
                limit: PAGE as i32,
                max_id: 0,
                min_id: 0,
                hash: 0,
            };
            let got = client.invoke(&ask).await.map_err(net)?;
            let total = match &got {
                tl::enums::messages::Messages::Slice(m) => m.count as usize,
                tl::enums::messages::Messages::ChannelMessages(m) => m.count as usize,
                all => many_in(all),
            };
            let more = many_in(&got) >= PAGE;
            let mut lines = lines_of_raw(got, me, known.read_out(&chat));
            lines.reverse();
            Ok(json!({ "lines": lines, "more": more, "total": total }))
        }
        // Whom a message may name: a group's members by a part of their name, those who wrote last first.
        "people" => {
            let peer = known.peer(&chat)?;
            let mut people = Vec::new();
            let mut users = Vec::new();
            if basic_group(&chat).is_some() {
                let mut them = client.iter_participants(peer);
                while let Some(p) = them.next().await.map_err(net)? {
                    users.push(Peer::User(p.user));
                    if users.len() >= 200 {
                        break;
                    }
                }
            } else {
                let q = text(what, "q");
                let filter = tl::types::ChannelParticipantsMentions { q: Some(q).filter(|q| !q.trim().is_empty()), top_msg_id: what["topic"].as_str().and_then(|t| t.parse().ok()) };
                let ask = tl::functions::channels::GetParticipants { channel: peer.into(), filter: filter.into(), offset: 0, limit: 30, hash: 0 };
                if let tl::enums::channels::ChannelParticipants::Participants(got) = client.invoke(&ask).await.map_err(net)? {
                    users.extend(got.users.into_iter().map(|u| Peer::User(grammers_client::peer::User::from_raw(client, u))));
                }
            }
            for user in users {
                let Peer::User(u) = &user else { continue };
                let id = chat_id(u.id());
                if u.is_self() || u.deleted() {
                    continue;
                }
                people.push(json!({ "id": id, "name": u.full_name(), "username": u.username(), "kind": "person" }));
                if let Ok(Some(r)) = user.to_ref().await {
                    known.set_peer(id.clone(), r);
                }
                known.set_whole(id, user);
            }
            Ok(json!({ "people": people }))
        }
        // Who read one of the person's own messages, and when: Telegram says it for a week, in groups of a hundred at most;
        // of a chat with one person, only when it was read.
        "read_by" => {
            let (peer, id) = (known.peer(&chat)?, msg_id(what)?);
            if matches!(known.whole(&chat), Some(Peer::User(_))) {
                let tl::enums::OutboxReadDate::Date(d) = client.invoke(&tl::functions::messages::GetOutboxReadDate { peer: input_peer(peer), msg_id: id }).await.map_err(net)?;
                return Ok(json!({ "read": [{ "id": chat, "at": i64::from(d.date) * 1000 }] }));
            }
            let them = client.invoke(&tl::functions::messages::GetMessageReadParticipants { peer: input_peer(peer), msg_id: id }).await.map_err(net)?;
            let read: Vec<Value> = them
                .into_iter()
                .map(|tl::enums::ReadParticipantDate::Date(r)| {
                    let who = chat_id(PeerId::user_unchecked(r.user_id));
                    let name = known.whole(&who).and_then(|p| p.name().map(str::to_string));
                    json!({ "id": who, "name": name, "at": i64::from(r.date) * 1000 })
                })
                .collect();
            Ok(json!({ "read": read }))
        }
        "pinned" => {
            let peer = known.peer(&chat)?;
            let mut found = client.search_messages(peer).filter(tl::enums::MessagesFilter::InputMessagesFilterPinned).limit(20);
            let up_to = known.read_out(&chat);
            let mut lines = Vec::new();
            while let Some(m) = found.next().await.map_err(net)? {
                lines.push(super::more::line_json(&line_of(&m, me, up_to)));
            }
            Ok(json!({ "lines": lines }))
        }
        "pin" => {
            let peer = known.peer(&chat)?;
            client
                .invoke(&tl::functions::messages::UpdatePinnedMessage { silent: what["silent"] == true, unpin: what["pinned"] == false, pm_oneside: false, peer: input_peer(peer), id: msg_id(what)? })
                .await
                .map_err(net)?;
            Ok(json!({}))
        }
        "edit" => {
            client
                .edit_message(known.peer(&chat)?, msg_id(what)?, InputMessage::new().text(text(what, "text")).fmt_entities(entities_in(known, &what["entities"]).unwrap_or_default()))
                .await
                .map_err(net)?;
            Ok(json!({}))
        }
        "delete" => {
            let id = msg_id(what)?;
            if what["for_me"] == true {
                if is_channel(&chat) {
                    return Err(Error::Invalid("In a channel or a big group, Telegram deletes a message for everyone or not at all.".into()));
                }
                client.invoke(&tl::functions::messages::DeleteMessages { revoke: false, id: vec![id] }).await.map_err(net)?;
            } else {
                client.delete_messages(known.peer(&chat)?, &[id]).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        "clear" => {
            let peer = known.peer(&chat)?;
            if is_channel(&chat) {
                return Err(Error::Invalid("Telegram clears a channel's or a big group's history only for its admins.".into()));
            }
            client
                .invoke(&tl::functions::messages::DeleteHistory { just_clear: what["delete"] != true, revoke: false, peer: input_peer(peer), max_id: 0, min_date: None, max_date: None })
                .await
                .map_err(net)?;
            Ok(json!({}))
        }
        "block" => {
            let peer = input_peer(known.peer(&text(what, "id"))?);
            if what["blocked"] == false {
                client.invoke(&tl::functions::contacts::Unblock { my_stories_from: false, id: peer }).await.map_err(net)?;
            } else {
                client.invoke(&tl::functions::contacts::Block { my_stories_from: false, id: peer }).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        "chat_set" => {
            let peer = input_peer(known.peer(&chat)?);
            if let Some(pinned) = what["pinned"].as_bool() {
                client.invoke(&tl::functions::messages::ToggleDialogPin { pinned, peer: tl::types::InputDialogPeer { peer: peer.clone() }.into() }).await.map_err(net)?;
            }
            if let Some(archived) = what["archived"].as_bool() {
                client
                    .invoke(&tl::functions::folders::EditPeerFolders { folder_peers: vec![tl::types::InputFolderPeer { peer: peer.clone(), folder_id: i32::from(archived) }.into()] })
                    .await
                    .map_err(net)?;
            }
            if let Some(marked) = what["marked"].as_bool() {
                client.invoke(&tl::functions::messages::MarkDialogUnread { unread: marked, parent_peer: None, peer: tl::types::InputDialogPeer { peer: peer.clone() }.into() }).await.map_err(net)?;
            }
            // How long new messages stay for both sides: 0 is for good.
            if let Some(lasting) = what["lasting"].as_i64() {
                client.invoke(&tl::functions::messages::SetHistoryTtl { peer: peer.clone(), period: lasting.clamp(0, i64::from(i32::MAX)) as i32 }).await.map_err(net)?;
            }
            if let Some(until) = what["muted_until"].as_i64() {
                let settings = tl::types::InputPeerNotifySettings {
                    show_previews: None,
                    silent: None,
                    mute_until: Some(if until < 0 { i32::MAX } else { i32::try_from(until / 1000).unwrap_or(i32::MAX) }),
                    sound: None,
                    stories_muted: None,
                    stories_hide_sender: None,
                    stories_sound: None,
                };
                client.invoke(&tl::functions::account::UpdateNotifySettings { peer: tl::types::InputNotifyPeer { peer }.into(), settings: settings.into() }).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        // A chat to start: by a username, or by a number in the person's contacts.
        "resolve" => {
            let q = text(what, "q").trim().to_string();
            let peer = if q.starts_with('+') || q.chars().all(|c| c.is_ascii_digit() || c == ' ') {
                let phone: String = q.chars().filter(char::is_ascii_digit).collect();
                let found =
                    client.invoke(&tl::functions::contacts::ResolvePhone { phone }).await.map_err(|_| Error::NotFound("No one on Telegram has this number, or they do not let it be found.".into()))?;
                let tl::enums::contacts::ResolvedPeer::Peer(r) = found;
                r.users.into_iter().next().map(|u| Peer::User(grammers_client::peer::User::from_raw(client, u)))
            } else {
                client.resolve_username(q.trim_start_matches('@').trim_start_matches("https://t.me/")).await.map_err(net)?
            };
            let peer = peer.ok_or_else(|| Error::NotFound(format!("Telegram has no one called \"{q}\".")))?;
            let chat = chat_of(&peer);
            if let Ok(Some(r)) = peer.to_ref().await {
                known.set_peer(chat.id.clone(), r);
            }
            known.set_whole(chat.id.clone(), peer);
            Ok(json!({ "chat": { "id": chat.id, "name": chat.name, "kind": chat.kind, "extra": chat.extra } }))
        }
        // What an invite link, or the name of an open group or channel, leads to; and going in. Neither by itself.
        "group_about" => {
            let whole = |peer: &Peer| json!({ "id": chat_id(peer.id()), "name": peer.name(), "inside": chat_of(peer).extra.is_none_or(|e| e["left"] != true) });
            match text(what, "link").strip_prefix('@') {
                Some(name) => {
                    let peer = client.resolve_username(name).await.map_err(net)?.ok_or_else(|| Error::NotFound(format!("Telegram has nobody and nothing called \"{name}\".")))?;
                    if let Peer::User(u) = &peer {
                        return Ok(json!({ "id": format!("@{name}"), "name": u.full_name(), "person": true }));
                    }
                    let at = peer.to_ref().await.ok().flatten().ok_or_else(|| Error::NotFound("Telegram did not say how to reach it.".into()))?;
                    known.set_peer(chat_id(peer.id()), at);
                    let mut said = whole(&peer);
                    known.set_whole(chat_id(peer.id()), peer);
                    let tl::enums::messages::ChatFull::Full(f) = client.invoke(&tl::functions::channels::GetFullChannel { channel: at.into() }).await.map_err(net)?;
                    if let tl::enums::ChatFull::ChannelFull(c) = f.full_chat {
                        (said["about"], said["members"]) = (json!(c.about), json!(c.participants_count));
                    }
                    Ok(said)
                }
                None => match client.invoke(&tl::functions::messages::CheckChatInvite { hash: text(what, "link") }).await.map_err(net)? {
                    tl::enums::ChatInvite::Invite(i) => Ok(json!({ "name": i.title, "about": i.about, "members": i.participants_count, "asks": i.request_needed, "inside": false })),
                    tl::enums::ChatInvite::Already(a) => {
                        let peer = Peer::from_raw(client, a.chat.clone());
                        learn_chats(client, known, vec![a.chat]).await;
                        let mut said = whole(&peer);
                        said["inside"] = json!(true);
                        Ok(said)
                    }
                    tl::enums::ChatInvite::Peek(p) => Ok(whole(&Peer::from_raw(client, p.chat))),
                },
            }
        }
        "group_join" => {
            use tl::enums::messages::ChatInviteJoinResult as Joined;
            let link = text(what, "link");
            let got = match link.strip_prefix('@') {
                // One that is looked at already, by its number.
                None if link.is_empty() => client.invoke(&tl::functions::channels::JoinChannel { channel: known.peer(&chat)?.into() }).await,
                Some(name) => {
                    let peer = client.resolve_username(name).await.map_err(net)?.ok_or_else(|| Error::NotFound(format!("Telegram has no group or channel called \"{name}\".")))?;
                    let at = peer.to_ref().await.ok().flatten().ok_or_else(|| Error::NotFound("Telegram did not say how to reach it.".into()))?;
                    client.invoke(&tl::functions::channels::JoinChannel { channel: at.into() }).await
                }
                None => client.invoke(&tl::functions::messages::ImportChatInvite { hash: link }).await,
            };
            let updates = match got {
                Ok(Joined::Ok(r)) => r.updates,
                Ok(Joined::WebView(_)) => return Err(Error::Invalid("This one asks something before it lets anybody in, in a window of its own. Join it in Telegram's own app.".into())),
                // Its admins let people in one by one.
                Err(e) if e.is("INVITE_REQUEST_SENT") => return Ok(json!({ "waits": true })),
                Err(e) => return Err(net(e)),
            };
            let chats = match updates {
                tl::enums::Updates::Updates(u) => u.chats,
                tl::enums::Updates::Combined(u) => u.chats,
                _ => Vec::new(),
            };
            let joined = chats.first().map(|c| chat_of(&Peer::from_raw(client, c.clone())));
            learn_chats(client, known, chats).await;
            let joined = joined.ok_or_else(|| Error::Net("Telegram let you in, but did not say to which chat. It comes into the list by itself.".into()))?;
            Ok(json!({ "chat": joined.id, "whole": { "id": joined.id, "name": joined.name, "kind": joined.kind, "extra": joined.extra } }))
        }
        "contacts" => {
            let got = client.invoke(&tl::functions::contacts::GetContacts { hash: 0 }).await.map_err(net)?;
            let tl::enums::contacts::Contacts::Contacts(c) = got else { return Ok(json!({ "contacts": [] })) };
            let mut out = Vec::new();
            for u in c.users {
                let user = grammers_client::peer::User::from_raw(client, u);
                let peer = Peer::User(user.clone());
                let id = chat_id(user.id());
                if let Ok(Some(r)) = peer.to_ref().await {
                    known.set_peer(id.clone(), r);
                }
                known.set_whole(id.clone(), peer);
                out.push(json!({ "id": id, "name": user.full_name(), "phone": user.phone().map(|p| format!("+{p}")), "username": user.username() }));
            }
            Ok(json!({ "contacts": out }))
        }
        "folders" => {
            let got = client.invoke(&tl::functions::messages::GetDialogFilters {}).await.map_err(net)?;
            let tl::enums::messages::DialogFilters::Filters(f) = got;
            let ids = |peers: &[tl::enums::InputPeer]| peers.iter().filter_map(|p| input_peer_id(p, me)).collect::<Vec<_>>();
            let title = |t: &tl::enums::TextWithEntities| match t {
                tl::enums::TextWithEntities::Entities(t) => t.text.clone(),
            };
            let folders: Vec<Value> = f
                .filters
                .iter()
                .filter_map(|filter| match filter {
                    tl::enums::DialogFilter::Filter(f) => Some(json!({
                        "id": f.id, "title": title(&f.title), "emoji": f.emoticon, "include": ids(&f.include_peers), "pinned": ids(&f.pinned_peers), "exclude": ids(&f.exclude_peers),
                        "contacts": f.contacts, "non_contacts": f.non_contacts, "groups": f.groups, "channels": f.broadcasts, "bots": f.bots,
                        "exclude_muted": f.exclude_muted, "exclude_read": f.exclude_read, "exclude_archived": f.exclude_archived,
                    })),
                    tl::enums::DialogFilter::Chatlist(f) => {
                        Some(json!({ "id": f.id, "title": title(&f.title), "emoji": f.emoticon, "include": ids(&f.include_peers), "pinned": ids(&f.pinned_peers), "exclude": [] }))
                    }
                    tl::enums::DialogFilter::Default => None,
                })
                .collect();
            Ok(json!({ "folders": folders }))
        }
        // The person's stickers: recent, favourites, and their sets (each set's stickers on asking).
        "stickers" => {
            let recent = match client.invoke(&tl::functions::messages::GetRecentStickers { attached: false, hash: 0 }).await.map_err(net)? {
                tl::enums::messages::RecentStickers::Stickers(r) => known.keep_docs(&r.stickers),
                _ => Vec::new(),
            };
            let faved = match client.invoke(&tl::functions::messages::GetFavedStickers { hash: 0 }).await.map_err(net)? {
                tl::enums::messages::FavedStickers::Stickers(f) => known.keep_docs(&f.stickers),
                _ => Vec::new(),
            };
            let sets = match client.invoke(&tl::functions::messages::GetAllStickers { hash: 0 }).await.map_err(net)? {
                tl::enums::messages::AllStickers::Stickers(a) => a
                    .sets
                    .iter()
                    .map(|tl::enums::StickerSet::Set(s)| json!({ "id": s.id.to_string(), "hash": s.access_hash.to_string(), "title": s.title, "count": s.count, "cover": s.thumb_document_id.map(|d| d.to_string()) }))
                    .collect(),
                _ => Vec::new(),
            };
            Ok(json!({ "recent": recent, "faved": faved, "sets": sets }))
        }
        "sticker_set" => {
            let (id, hash): (i64, i64) = (text(what, "set").parse().unwrap_or(0), text(what, "hash").parse().unwrap_or(0));
            let got = client.invoke(&tl::functions::messages::GetStickerSet { stickerset: tl::types::InputStickerSetId { id, access_hash: hash }.into(), hash: 0 }).await.map_err(net)?;
            match got {
                tl::enums::messages::StickerSet::Set(s) => Ok(json!({ "stickers": known.keep_docs(&s.documents) })),
                _ => Ok(json!({ "stickers": [] })),
            }
        }
        // GIFs searched as Telegram's own apps search them: through the GIF bot Telegram names in its settings
        // (DECISIONS G40). An empty search is the bot's trending ones.
        "gif_search" => {
            let name = match client.invoke(&tl::functions::help::GetConfig {}).await {
                Ok(tl::enums::Config::Config(c)) => c.gif_search_username.unwrap_or_else(|| "gif".into()),
                Err(_) => "gif".into(),
            };
            let bot = client.resolve_username(&name).await.map_err(net)?.ok_or_else(|| Error::NotFound("Telegram's GIF search is not there now.".into()))?;
            let bot = bot.to_ref().await.map_err(|e| Error::Net(e.to_string()))?.ok_or_else(|| Error::NotFound("Telegram's GIF search is not there now.".into()))?;
            let ask = tl::functions::messages::GetInlineBotResults { bot: (&bot).into(), peer: tl::enums::InputPeer::PeerSelf, geo_point: None, query: text(what, "q"), offset: text(what, "next") };
            let tl::enums::messages::BotResults::Results(got) = client.invoke(&ask).await.map_err(net)?;
            let docs: Vec<tl::enums::Document> = got
                .results
                .into_iter()
                .filter_map(|r| match r {
                    tl::enums::BotInlineResult::BotInlineMediaResult(m) => m.document,
                    _ => None,
                })
                .collect();
            Ok(json!({ "gifs": known.keep_docs(&docs), "next": got.next_offset.filter(|n| !n.is_empty()) }))
        }
        // Telegram's sticker store: the sets it features, or the sets a search finds; each with its cover and
        // whether the person has it (DECISIONS G40).
        // The person's emoji packs (G51), and whether their account is Premium: Telegram sends custom emoji from
        // Premium accounts, and others' only to their Saved Messages.
        "emoji_sets" => {
            let sets = match client.invoke(&tl::functions::messages::GetEmojiStickers { hash: 0 }).await.map_err(net)? {
                tl::enums::messages::AllStickers::Stickers(a) => {
                    a.sets.iter().map(|tl::enums::StickerSet::Set(s)| json!({ "id": s.id.to_string(), "hash": s.access_hash.to_string(), "title": s.title, "count": s.count })).collect()
                }
                _ => Vec::new(),
            };
            let premium = match client.get_me().await.map_err(net)?.raw {
                tl::enums::User::User(u) => u.premium,
                _ => false,
            };
            Ok(json!({ "sets": sets, "premium": premium }))
        }
        // The sticker store, or the emoji store (`emoji`, G51): what Telegram features, or what a search finds.
        "sticker_store" => {
            let (q, emoji) = (text(what, "q"), what["emoji"] == true);
            let featured = |f: tl::enums::messages::FeaturedStickers| match f {
                tl::enums::messages::FeaturedStickers::Stickers(f) => f.sets,
                tl::enums::messages::FeaturedStickers::NotModified(_) => Vec::new(),
            };
            let found = |f: tl::enums::messages::FoundStickerSets| match f {
                tl::enums::messages::FoundStickerSets::Sets(f) => f.sets,
                tl::enums::messages::FoundStickerSets::NotModified => Vec::new(),
            };
            let covered = match (q.trim().is_empty(), emoji) {
                (true, false) => featured(client.invoke(&tl::functions::messages::GetFeaturedStickers { hash: 0 }).await.map_err(net)?),
                (true, true) => featured(client.invoke(&tl::functions::messages::GetFeaturedEmojiStickers { hash: 0 }).await.map_err(net)?),
                (false, false) => found(client.invoke(&tl::functions::messages::SearchStickerSets { exclude_featured: false, q, hash: 0 }).await.map_err(net)?),
                (false, true) => found(client.invoke(&tl::functions::messages::SearchEmojiStickerSets { exclude_featured: false, q, hash: 0 }).await.map_err(net)?),
            };
            let sets: Vec<Value> = covered
                .into_iter()
                .map(|c| {
                    let (set, covers) = match c {
                        tl::enums::StickerSetCovered::Covered(c) => (c.set, vec![c.cover]),
                        tl::enums::StickerSetCovered::StickerSetMultiCovered(c) => (c.set, c.covers),
                        tl::enums::StickerSetCovered::StickerSetFullCovered(c) => (c.set, c.documents.into_iter().take(5).collect()),
                        tl::enums::StickerSetCovered::StickerSetNoCovered(c) => (c.set, Vec::new()),
                    };
                    let tl::enums::StickerSet::Set(set) = set;
                    json!({ "id": set.id.to_string(), "hash": set.access_hash.to_string(), "title": set.title, "count": set.count, "installed": set.installed_date.is_some() && !set.archived, "covers": known.keep_docs(&covers) })
                })
                .collect();
            Ok(json!({ "sets": sets }))
        }
        // Who saw one of the person's stories, and how they reacted, those who reacted first (DECISIONS G41).
        "story_views" => {
            let ask = tl::functions::stories::GetStoryViewsList {
                just_contacts: false,
                reactions_first: true,
                forwards_first: false,
                peer: tl::enums::InputPeer::PeerSelf,
                q: None,
                id: msg_id(what)?,
                offset: text(what, "next"),
                limit: 100,
            };
            let tl::enums::stories::StoryViewsList::List(got) = client.invoke(&ask).await.map_err(net)?;
            let names = names_of(&got.users, &got.chats);
            let views: Vec<Value> = got
                .views
                .iter()
                .filter_map(|v| match v {
                    tl::enums::StoryView::View(v) => {
                        let who = chat_id(PeerId::user_unchecked(v.user_id));
                        let reaction = match &v.reaction {
                            Some(tl::enums::Reaction::Emoji(e)) => Some(e.emoticon.clone()),
                            _ => None,
                        };
                        Some(json!({ "who": who, "name": names.get(&who), "at": i64::from(v.date) * 1000, "reaction": reaction }))
                    }
                    _ => None,
                })
                .collect();
            Ok(json!({ "count": got.views_count, "reactions": got.reactions_count, "views": views, "next": got.next_offset }))
        }
        // A set added to the person's stickers, or taken away.
        "sticker_set_add" => {
            let (id, hash): (i64, i64) = (text(what, "set").parse().unwrap_or(0), text(what, "hash").parse().unwrap_or(0));
            let set: tl::enums::InputStickerSet = tl::types::InputStickerSetId { id, access_hash: hash }.into();
            if what["on"] == false {
                client.invoke(&tl::functions::messages::UninstallStickerSet { stickerset: set }).await.map_err(net)?;
            } else {
                client.invoke(&tl::functions::messages::InstallStickerSet { stickerset: set, archived: false }).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        // A sticker made one of the person's favourites, or no longer; a GIF saved to their GIFs, or taken away: on
        // all their devices, as Telegram's own apps do it.
        // Custom emoji by their documents, at most 200 at once as Telegram takes them; kept, so their files can be fetched.
        "emoji_docs" => {
            let ids: Vec<i64> = what["ids"].as_array().into_iter().flatten().filter_map(|i| i.as_str().and_then(|s| s.parse().ok())).take(200).collect();
            if ids.is_empty() {
                return Ok(json!({ "docs": [] }));
            }
            let docs = client.invoke(&tl::functions::messages::GetCustomEmojiDocuments { document_id: ids }).await.map_err(net)?;
            Ok(json!({ "docs": known.keep_docs(&docs) }))
        }
        "sticker_fave" => {
            let id = input_document(known, &text(what, "doc"), "sticker")?;
            client.invoke(&tl::functions::messages::FaveSticker { id, unfave: what["on"] == false }).await.map_err(net)?;
            Ok(json!({}))
        }
        "gif_save" => {
            let id = input_document(known, &text(what, "doc"), "GIF")?;
            client.invoke(&tl::functions::messages::SaveGif { id, unsave: what["on"] == false }).await.map_err(net)?;
            Ok(json!({}))
        }
        "gifs" => match client.invoke(&tl::functions::messages::GetSavedGifs { hash: 0 }).await.map_err(net)? {
            tl::enums::messages::SavedGifs::Gifs(g) => Ok(json!({ "gifs": known.keep_docs(&g.gifs) })),
            _ => Ok(json!({ "gifs": [] })),
        },
        "stories" => {
            let mut out = Vec::new();
            let mut keep = |users: &[tl::enums::User], chats: &[tl::enums::Chat], peers: &[tl::enums::PeerStories]| {
                let names = names_of(users, chats);
                for u in users {
                    let user = grammers_client::peer::User::from_raw(client, u.clone());
                    known.whole_if_absent(chat_id(user.id()), Peer::User(user));
                }
                for tl::enums::PeerStories::Stories(p) in peers {
                    let who = chat_id(PeerId::from(p.peer.clone()));
                    for item in &p.stories {
                        if let tl::enums::StoryItem::Item(i) = item {
                            out.push(story_json(i, &who, names.get(&who).map(String::as_str).unwrap_or(""), p.max_read_id.unwrap_or(0)));
                        }
                    }
                }
            };
            if let tl::enums::stories::AllStories::Stories(all) = client.invoke(&tl::functions::stories::GetAllStories { next: false, hidden: false, state: None }).await.map_err(net)? {
                keep(&all.users, &all.chats, &all.peer_stories);
            }
            let tl::enums::stories::PeerStories::Stories(own) = client.invoke(&tl::functions::stories::GetPeerStories { peer: tl::enums::InputPeer::PeerSelf }).await.map_err(net)?;
            keep(&own.users, &own.chats, std::slice::from_ref(&own.stories));
            // Who showed them, to reach them (to fetch a story, to say it was seen).
            let people: Vec<String> = out.iter().filter_map(|s| s["who"].as_str().map(str::to_string)).collect();
            for who in people {
                if !known.has_peer(&who)
                    && let Some(p) = known.whole(&who)
                    && let Ok(Some(r)) = p.to_ref().await
                {
                    known.set_peer(who, r);
                }
            }
            for s in out.iter_mut().filter(|s| s["mine"] == true) {
                s["who"] = json!(me);
            }
            Ok(json!({ "stories": out }))
        }
        "story_read" => {
            let who = text(what, "who");
            client.invoke(&tl::functions::stories::ReadStories { peer: input_peer(known.peer(&who)?), max_id: msg_id(what)? }).await.map_err(net)?;
            Ok(json!({}))
        }
        "story_post" => {
            let f = what["file"].as_object().ok_or_else(|| Error::Invalid("A Telegram story is a photo or a video.".into()))?;
            let path = f.get("path").and_then(Value::as_str).ok_or_else(|| Error::Invalid("no file".into()))?;
            let uploaded = client.upload_file(path).await.map_err(|e| refused::not_uploaded("Telegram", &e))?;
            let media: tl::enums::InputMedia = if f.get("kind").and_then(Value::as_str) == Some("video") {
                let (w, h) = (f.get("width").and_then(Value::as_i64).unwrap_or(0) as i32, f.get("height").and_then(Value::as_i64).unwrap_or(0) as i32);
                let duration = Duration::from_secs(f.get("seconds").and_then(Value::as_u64).unwrap_or(0));
                tl::types::InputMediaUploadedDocument {
                    nosound_video: false,
                    force_file: false,
                    spoiler: false,
                    file: uploaded.raw,
                    thumb: None,
                    mime_type: f.get("mime").and_then(Value::as_str).unwrap_or("video/mp4").into(),
                    attributes: vec![Attribute::Video { round_message: false, supports_streaming: true, duration, w, h }.into()],
                    stickers: None,
                    video_cover: None,
                    video_timestamp: None,
                    ttl_seconds: None,
                }
                .into()
            } else {
                tl::types::InputMediaUploadedPhoto { spoiler: false, live_photo: false, file: uploaded.raw, stickers: None, ttl_seconds: None, video: None }.into()
            };
            let caption = text(what, "text");
            let privacy_rules = story_audience(known, what)?;
            begin(done)?;
            let updates = client
                .invoke(&tl::functions::stories::SendStory {
                    pinned: false,
                    noforwards: false,
                    fwd_modified: false,
                    peer: tl::enums::InputPeer::PeerSelf,
                    media,
                    media_areas: None,
                    caption: (!caption.trim().is_empty()).then_some(caption),
                    entities: None,
                    privacy_rules,
                    random_id: random_id(what),
                    period: None,
                    fwd_from_id: None,
                    fwd_from_story: None,
                    albums: None,
                    music: None,
                })
                .await
                .map_err(|e| if sent_already(&e) { Error::Unsure("Telegram has this story already: it was posted the first time. Look at your stories.".into()) } else { went_or_not(e) })?;
            let story = match &updates {
                tl::enums::Updates::Updates(u) => u.updates.iter().find_map(|x| match x {
                    tl::enums::Update::Story(s) => match &s.story {
                        tl::enums::StoryItem::Item(i) => Some(story_json(i, me, "", 0)),
                        _ => None,
                    },
                    _ => None,
                }),
                _ => None,
            };
            Ok(json!({ "story": story.ok_or_else(|| Error::Unsure("The story was posted, but Telegram did not say which it is. Look at your stories.".into()))? }))
        }
        // An answer to someone's story: a message to them, in answer to it, as Telegram's apps send one.
        "story_reply" => {
            let peer = known.peer(&text(what, "who"))?;
            let going = Going { text: text(what, "text"), story: Some(msg_id(what)?), ..Going::default() };
            Ok(json!({ "line": super::more::line_json(&deliver(client, me, peer, going, what, done).await?) }))
        }
        "story_delete" => {
            client.invoke(&tl::functions::stories::DeleteStories { peer: tl::enums::InputPeer::PeerSelf, id: vec![msg_id(what)?] }).await.map_err(net)?;
            Ok(json!({}))
        }
        "group_new" => {
            let users: Vec<tl::enums::InputUser> = what["members"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|m| known.peer_opt(m)).map(Into::into).collect();
            if users.is_empty() {
                return Err(Error::Invalid("Demido does not know these people at Telegram yet: open a chat with them first.".into()));
            }
            let tl::enums::messages::InvitedUsers::Users(made) = client.invoke(&tl::functions::messages::CreateChat { users, title: text(what, "name"), ttl_period: None }).await.map_err(net)?;
            let chats = match made.updates {
                tl::enums::Updates::Updates(u) => u.chats,
                tl::enums::Updates::Combined(u) => u.chats,
                _ => Vec::new(),
            };
            let id = chats.iter().find_map(|c| match c {
                tl::enums::Chat::Chat(c) => Some(chat_id(PeerId::chat_unchecked(c.id))),
                _ => None,
            });
            Ok(json!({ "chat": id }))
        }
        "group_set" => {
            let peer = known.peer(&chat)?;
            let basic = basic_group(&chat);
            if what["leave"] == true {
                match basic {
                    Some(n) => client.invoke(&tl::functions::messages::DeleteChatUser { revoke_history: false, chat_id: n, user_id: tl::enums::InputUser::UserSelf }).await.map(|_| ()),
                    None => client.invoke(&tl::functions::channels::LeaveChannel { channel: peer.into() }).await.map(|_| ()),
                }
                .map_err(net)?;
                return Ok(json!({}));
            }
            let mut problems: Vec<String> = Vec::new();
            if let Some(name) = what["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
                let went = match basic {
                    Some(n) => client.invoke(&tl::functions::messages::EditChatTitle { chat_id: n, title: name.into() }).await.map(|_| ()),
                    None => client.invoke(&tl::functions::channels::EditTitle { channel: peer.into(), title: name.into() }).await.map(|_| ()),
                };
                if let Err(e) = went {
                    problems.push(format!("the name: {e}"));
                }
            }
            if let Some(about) = what["about"].as_str()
                && let Err(e) = client.invoke(&tl::functions::messages::EditChatAbout { peer: input_peer(peer), about: about.trim().into() }).await
            {
                problems.push(format!("the description: {e}"));
            }
            let them = |key: &str| what[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(|m| (m.to_string(), known.peer_opt(m))).collect::<Vec<_>>();
            for (who, user) in them("add") {
                let Some(user) = user else {
                    problems.push(format!("adding {who}: Demido does not know them at Telegram yet"));
                    continue;
                };
                let went = match basic {
                    Some(n) => client.invoke(&tl::functions::messages::AddChatUser { chat_id: n, user_id: user.into(), fwd_limit: 100 }).await.map(|_| ()),
                    None => client.invoke(&tl::functions::channels::InviteToChannel { channel: peer.into(), users: vec![user.into()] }).await.map(|_| ()),
                };
                if let Err(e) = went {
                    problems.push(format!("adding {who}: {e}"));
                }
            }
            for (who, user) in them("remove") {
                let Some(user) = user else { continue };
                let went = match basic {
                    Some(n) => client.invoke(&tl::functions::messages::DeleteChatUser { revoke_history: false, chat_id: n, user_id: user.into() }).await.map(|_| ()),
                    None => client.invoke(&tl::functions::channels::EditBanned { channel: peer.into(), participant: input_peer(user), banned_rights: banned().into() }).await.map(|_| ()),
                };
                if let Err(e) = went {
                    problems.push(format!("removing {who}: {e}"));
                }
            }
            for (key, on) in [("promote", true), ("demote", false)] {
                for (who, user) in them(key) {
                    let Some(user) = user else { continue };
                    let went = match basic {
                        Some(n) => client.invoke(&tl::functions::messages::EditChatAdmin { chat_id: n, user_id: user.into(), is_admin: on }).await.map(|_| ()),
                        None => client.invoke(&tl::functions::channels::EditAdmin { channel: peer.into(), user_id: user.into(), admin_rights: admin_rights(on).into(), rank: None }).await.map(|_| ()),
                    };
                    if let Err(e) = went {
                        problems.push(format!("{} {who}: {e}", if on { "making admin" } else { "taking admin from" }));
                    }
                }
            }
            Ok(json!({ "problems": problems }))
        }
        "group_link" => {
            let got = client
                .invoke(&tl::functions::messages::ExportChatInvite {
                    legacy_revoke_permanent: what["reset"] == true,
                    request_needed: false,
                    peer: input_peer(known.peer(&chat)?),
                    expire_date: None,
                    usage_limit: None,
                    title: None,
                    subscription_pricing: None,
                })
                .await
                .map_err(net)?;
            match got {
                tl::enums::ExportedChatInvite::ChatInviteExported(i) => Ok(json!({ "link": i.link })),
                _ => Err(Error::Net("Telegram gave no link.".into())),
            }
        }
        "profile" => {
            let full = client.invoke(&tl::functions::users::GetFullUser { id: tl::enums::InputUser::UserSelf }).await.map_err(net)?;
            let tl::enums::users::UserFull::Full(f) = full;
            let tl::enums::UserFull::Full(about) = &f.full_user;
            let user = f.users.iter().find_map(|u| match u {
                tl::enums::User::User(u) if u.is_self => Some(u.clone()),
                _ => None,
            });
            Ok(json!({
                "name": user.as_ref().and_then(|u| u.first_name.clone()), "last_name": user.as_ref().and_then(|u| u.last_name.clone()),
                "username": user.as_ref().and_then(|u| u.username.clone()), "phone": user.as_ref().and_then(|u| u.phone.clone()).map(|p| format!("+{p}")), "about": about.about,
            }))
        }
        "profile_set" => {
            if what["name"].is_string() || what["last_name"].is_string() || what["about"].is_string() {
                client
                    .invoke(&tl::functions::account::UpdateProfile {
                        first_name: what["name"].as_str().map(|n| n.trim().to_string()),
                        last_name: what["last_name"].as_str().map(|n| n.trim().to_string()),
                        about: what["about"].as_str().map(|n| n.trim().to_string()),
                    })
                    .await
                    .map_err(net)?;
            }
            if let Some(username) = what["username"].as_str() {
                match client.invoke(&tl::functions::account::UpdateUsername { username: username.trim().trim_start_matches('@').to_string() }).await {
                    Ok(_) => {}
                    Err(InvocationError::Rpc(e)) if e.is("USERNAME_NOT_MODIFIED") => {}
                    Err(InvocationError::Rpc(e)) if e.is("USERNAME_OCCUPIED") => return Err(Error::Busy("That username is taken. Try another.".into())),
                    Err(InvocationError::Rpc(e)) if e.is("USERNAME_PURCHASE_AVAILABLE") => {
                        return Err(Error::Busy("That username is for sale on Fragment, Telegram's auction: it is not free to take.".into()));
                    }
                    Err(InvocationError::Rpc(e)) if e.is("USERNAME_INVALID") => {
                        return Err(Error::Invalid("Telegram does not take that username: 5 to 32 letters, digits or underscores, starting with a letter.".into()));
                    }
                    Err(e) => return Err(net(e)),
                }
            }
            match what["picture"].as_str() {
                Some("") => {
                    client.invoke(&tl::functions::photos::UpdateProfilePhoto { fallback: false, bot: None, id: tl::enums::InputPhoto::Empty }).await.map_err(net)?;
                }
                Some(path) => {
                    let uploaded = client.upload_file(path).await.map_err(|e| refused::not_uploaded("Telegram", &e))?;
                    client
                        .invoke(&tl::functions::photos::UploadProfilePhoto { fallback: false, bot: None, file: Some(uploaded.raw), video: None, video_start_ts: None, video_emoji_markup: None })
                        .await
                        .map_err(net)?;
                }
                None => {}
            }
            Ok(json!({}))
        }
        "privacy" => {
            let mut settings = Vec::new();
            for key in ["last", "profile", "about", "phone", "groupadd", "calls", "forwards"] {
                let Some(k) = privacy_key(key) else { continue };
                let tl::enums::account::PrivacyRules::Rules(r) = client.invoke(&tl::functions::account::GetPrivacy { key: k }).await.map_err(net)?;
                let (value, exceptions) = privacy_value(&r.rules);
                settings.push(json!({ "key": key, "value": value, "exceptions": exceptions }));
            }
            Ok(json!({ "settings": settings }))
        }
        "privacy_set" => {
            let key = privacy_key(&text(what, "key")).ok_or_else(|| Error::Invalid("Telegram has no such setting here.".into()))?;
            // The exceptions the person made in Telegram (people, groups) are kept as they were.
            let tl::enums::account::PrivacyRules::Rules(now) = client.invoke(&tl::functions::account::GetPrivacy { key: key.clone() }).await.map_err(net)?;
            let hashes: HashMap<i64, i64> = now
                .users
                .iter()
                .filter_map(|u| match u {
                    tl::enums::User::User(u) => u.access_hash.map(|h| (u.id, h)),
                    _ => None,
                })
                .collect();
            let users = |ids: &[i64]| ids.iter().filter_map(|id| hashes.get(id).map(|h| tl::types::InputUser { user_id: *id, access_hash: *h }.into())).collect::<Vec<tl::enums::InputUser>>();
            use tl::enums::InputPrivacyRule as I;
            use tl::enums::PrivacyRule as R;
            let mut rules: Vec<I> = now
                .rules
                .iter()
                .filter_map(|r| match r {
                    R::PrivacyValueAllowUsers(u) => Some(I::InputPrivacyValueAllowUsers(tl::types::InputPrivacyValueAllowUsers { users: users(&u.users) })),
                    R::PrivacyValueDisallowUsers(u) => Some(I::InputPrivacyValueDisallowUsers(tl::types::InputPrivacyValueDisallowUsers { users: users(&u.users) })),
                    R::PrivacyValueAllowChatParticipants(c) => Some(I::InputPrivacyValueAllowChatParticipants(tl::types::InputPrivacyValueAllowChatParticipants { chats: c.chats.clone() })),
                    R::PrivacyValueDisallowChatParticipants(c) => Some(I::InputPrivacyValueDisallowChatParticipants(tl::types::InputPrivacyValueDisallowChatParticipants { chats: c.chats.clone() })),
                    _ => None,
                })
                .collect();
            match what["value"].as_str() {
                Some("all") => rules.push(I::InputPrivacyValueAllowAll),
                Some("contacts") => {
                    rules.push(I::InputPrivacyValueAllowContacts);
                    rules.push(I::InputPrivacyValueDisallowAll);
                }
                Some("none") => rules.push(I::InputPrivacyValueDisallowAll),
                _ => return Err(Error::Invalid("Say all, contacts or none.".into())),
            }
            client.invoke(&tl::functions::account::SetPrivacy { key, rules }).await.map_err(net)?;
            Ok(json!({}))
        }
        "scheduled" => {
            let got = client.invoke(&tl::functions::messages::GetScheduledHistory { peer: input_peer(known.peer(&chat)?), hash: 0 }).await.map_err(net)?;
            let lines: Vec<Value> = raw_messages(got)
                .into_iter()
                .filter_map(|m| match m {
                    tl::enums::Message::Message(m) => Some(json!({
                        "id": m.id.to_string(), "at": i64::from(m.date) * 1000, "text": m.message,
                        "media": m.media.as_ref().map(|x| json!({ "kind": match x { tl::enums::MessageMedia::Photo(_) => "image", tl::enums::MessageMedia::Document(_) => "document", _ => "other" } })),
                    })),
                    _ => None,
                })
                .collect();
            Ok(json!({ "lines": lines }))
        }
        "scheduled_send" | "scheduled_delete" => {
            let peer = input_peer(known.peer(&chat)?);
            let id = vec![msg_id(what)?];
            if what["do"] == "scheduled_send" {
                client.invoke(&tl::functions::messages::SendScheduledMessages { peer, id }).await.map_err(net)?;
            } else {
                client.invoke(&tl::functions::messages::DeleteScheduledMessages { peer, id }).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        "info" => {
            let who = text(what, "id");
            let peer = known.whole(&who);
            match peer {
                Some(Peer::User(u)) => {
                    let full = client.invoke(&tl::functions::users::GetFullUser { id: known.peer(&who)?.into() }).await.map_err(net)?;
                    let tl::enums::users::UserFull::Full(f) = full;
                    let tl::enums::UserFull::Full(f) = f.full_user;
                    Ok(json!({ "about": f.about, "phone": u.phone().map(|p| format!("+{p}")), "username": u.username().map(|n| format!("@{n}")), "blocked": f.blocked, "bot": u.is_bot() }))
                }
                Some(group) => {
                    let at = known.peer(&who)?;
                    // What it says of itself. Not read is `null`: it is not the same as saying nothing.
                    let full = match basic_group(&who) {
                        Some(n) => client.invoke(&tl::functions::messages::GetFullChat { chat_id: n }).await,
                        None => client.invoke(&tl::functions::channels::GetFullChannel { channel: at.into() }).await,
                    };
                    let about = full.ok().map(|tl::enums::messages::ChatFull::Full(f)| match f.full_chat {
                        tl::enums::ChatFull::Full(c) => c.about,
                        tl::enums::ChatFull::ChannelFull(c) => c.about,
                        tl::enums::ChatFull::CommunityFull(c) => c.about,
                    });
                    let mut members = Vec::new();
                    let mut them = client.iter_participants(at);
                    while let Some(p) = them.next().await.map_err(net)? {
                        let id = chat_id(p.user.id());
                        known.set_whole(id.clone(), Peer::User(p.user.clone()));
                        if let Ok(Some(r)) = Peer::User(p.user.clone()).to_ref().await {
                            known.set_peer(id.clone(), r);
                        }
                        let admin = !matches!(p.role, grammers_client::peer::Role::User { .. });
                        members.push(json!({ "id": id, "name": p.user.full_name(), "admin": admin }));
                        if members.len() >= 500 {
                            break;
                        }
                    }
                    Ok(json!({ "name": group.name(), "about": about, "members": members }))
                }
                None => Ok(json!({})),
            }
        }
        other => Err(Error::Invalid(format!("Telegram does not do \"{other}\" here."))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_is_a_wait_and_not_a_broken_connection() {
        let said = |code: i32, what: &str| InvocationError::Rpc(tl::types::RpcError { error_code: code, error_message: what.into() }.into());
        assert!(matches!(net(said(420, "FLOOD_WAIT_420")), Error::TooFast { wait, .. } if wait == Duration::from_secs(420)));
        assert!(matches!(went_or_not(said(420, "SLOWMODE_WAIT_30")), Error::TooFast { wait, .. } if wait == Duration::from_secs(30)));
        assert!(matches!(net(said(400, "PEER_ID_INVALID")), Error::Net(why) if why == "You are not in this chat any more, or it is gone."));
        assert!(matches!(net(InvocationError::Io(std::io::Error::from_raw_os_error(111))), Error::Net(why) if why.contains("could not be reached")));
        assert!(matches!(went_or_not(said(500, "RPC_CALL_FAIL")), Error::Unsure(_)));
    }

    #[test]
    fn a_waveform_goes_in_and_out_of_telegrams_five_bits() {
        let values = [0u8, 100, 50, 25, 75, 100, 0, 10];
        let packed = waveform_in(&values);
        assert_eq!(packed.len(), 5);
        let back = waveform_out(&packed);
        for (a, b) in values.iter().zip(back.iter()) {
            assert!(a.abs_diff(*b) <= 4, "{a} became {b}");
        }
    }

    #[test]
    fn a_custom_emoji_is_kept_in_words_and_reactions_by_its_document() {
        let e = entities_of(&[tl::types::MessageEntityCustomEmoji { offset: 3, length: 2, document_id: 905 }.into()]);
        assert_eq!(e[0], json!({ "kind": "emoji", "offset": 3, "length": 2, "id": "905" }));
        let count = |reaction: tl::enums::Reaction, chosen: bool| tl::enums::ReactionCount::Count(tl::types::ReactionCount { chosen_order: chosen.then_some(1), reaction, count: 1 });
        let reactions = tl::enums::MessageReactions::Reactions(tl::types::MessageReactions {
            min: false,
            can_see_list: false,
            reactions_as_tags: false,
            results: vec![
                count(tl::types::ReactionCustomEmoji { document_id: 906 }.into(), true),
                count(tl::types::ReactionEmoji { emoticon: "👍".into() }.into(), false),
                count(tl::enums::Reaction::Paid, false),
            ],
            recent_reactions: None,
            top_reactors: None,
        });
        let got = reactions_of(Some(&reactions), "42");
        assert_eq!(got.iter().map(|r| (r["emoji"].as_str().unwrap(), r["mine"] == true)).collect::<Vec<_>>(), [("custom:906", true), ("👍", false)]);
    }

    /// A channel's post may have a hundred thousand reactions: they are counted, and those Telegram names are named.
    #[test]
    fn a_great_many_reactions_are_a_count_and_not_a_line_for_each() {
        let count = |emoticon: &str, count: i32, chosen: bool| {
            tl::enums::ReactionCount::Count(tl::types::ReactionCount { chosen_order: chosen.then_some(1), reaction: tl::types::ReactionEmoji { emoticon: emoticon.into() }.into(), count })
        };
        let by = |user_id: i64, emoticon: &str| {
            tl::enums::MessagePeerReaction::Reaction(tl::types::MessagePeerReaction {
                big: false,
                unread: false,
                my: false,
                peer_id: tl::types::PeerUser { user_id }.into(),
                date: 1,
                reaction: tl::types::ReactionEmoji { emoticon: emoticon.into() }.into(),
            })
        };
        let of = |results, recent_reactions| {
            reactions_of(
                Some(&tl::enums::MessageReactions::Reactions(tl::types::MessageReactions { min: false, can_see_list: false, reactions_as_tags: false, results, recent_reactions, top_reactors: None })),
                "42",
            )
        };
        let many = |got: &[Value], emoji: &str| got.iter().filter(|r| r["emoji"] == emoji).map(|r| r["count"].as_u64().unwrap_or(1)).sum::<u64>();
        let got = of(vec![count("👍", 100_000, true), count("🔥", 3, false)], None);
        assert!(got.len() < 10, "{} entries", got.len());
        assert_eq!((many(&got, "👍"), many(&got, "🔥")), (100_000, 3));
        assert_eq!(got.iter().filter(|r| r["mine"] == true).map(|r| r["emoji"].as_str().unwrap()).collect::<Vec<_>>(), ["👍"]);
        // In a group the newest few are named; the others, and the person's own among them, count all the same.
        let got = of(vec![count("👍", 7, true)], Some(vec![by(9, "👍"), by(10, "👍")]));
        assert_eq!((many(&got, "👍"), got.iter().filter(|r| r["mine"] == true).count()), (7, 1), "{got:?}");
        assert!(got.iter().any(|r| r["from_id"] == "9"));
    }

    /// Who is chosen for a story by name must be found: one who is not would see what was kept from them.
    #[test]
    fn a_story_is_not_posted_when_somebody_chosen_for_it_is_not_known() {
        let known = Known::default();
        for audience in ["except", "only"] {
            assert!(story_audience(&known, &json!({ "audience": audience, "people": ["100"] })).is_err(), "{audience}");
        }
        assert_eq!(story_audience(&known, &json!({ "audience": "contacts" })).unwrap().len(), 1);
    }

    /// A photo that goes away once it was seen: its sender counts on that.
    #[test]
    fn what_is_to_be_seen_once_is_not_shown_or_kept_here() {
        use tl::{Deserializable, Serializable};
        let said = |ttl_seconds: Option<i32>| {
            let media: tl::enums::MessageMedia =
                tl::types::MessageMediaPhoto { spoiler: false, live_photo: false, photo: Some(tl::types::PhotoEmpty { id: 1 }.into()), ttl_seconds, video: None }.into();
            // A message as it comes: its flags say that it carries something.
            let mut bytes = 0x7600_b9d3_u32.to_le_bytes().to_vec();
            let mut into = |part: &[u8]| bytes.extend_from_slice(part);
            for n in [1_i32 << 9, 0, 7] {
                n.serialize(&mut into);
            }
            tl::enums::Peer::from(tl::types::PeerUser { user_id: 100 }).serialize(&mut into);
            1_790_000_000_i32.serialize(&mut into);
            String::new().serialize(&mut into);
            media.serialize(&mut into);
            line_of_raw(&tl::enums::Message::from_bytes(&bytes).unwrap(), &HashMap::new(), "42", 0).unwrap()
        };
        assert!(said(None).media.is_some());
        let once = said(Some(i32::MAX));
        assert!(once.media.is_none() && once.text.contains("open it on your phone"), "{once:?}");
    }

    #[test]
    fn a_messages_formatting_is_kept_with_its_links_and_mentions() {
        let e = entities_of(&[
            tl::types::MessageEntityBold { offset: 0, length: 4 }.into(),
            tl::types::MessageEntityTextUrl { offset: 5, length: 3, url: "https://example.org".into() }.into(),
            tl::types::MessageEntityMentionName { offset: 9, length: 2, user_id: 7 }.into(),
            tl::types::MessageEntityPre { offset: 12, length: 6, language: "rust".into() }.into(),
        ]);
        assert_eq!(e[0], json!({ "kind": "bold", "offset": 0, "length": 4 }));
        assert_eq!(e[1]["url"], "https://example.org");
        assert_eq!(e[2], json!({ "kind": "mention", "offset": 9, "length": 2, "id": "7" }));
        assert_eq!(e[3]["language"], "rust");
    }

    #[test]
    fn a_polls_answers_carry_their_votes() {
        let answer = |t: &str, o: u8| {
            tl::enums::PollAnswer::Answer(tl::types::PollAnswer {
                text: tl::types::TextWithEntities { text: t.into(), entities: vec![] }.into(),
                option: vec![o],
                media: None,
                added_by: None,
                date: None,
            })
        };
        let poll = tl::types::Poll {
            id: 1,
            closed: false,
            public_voters: false,
            multiple_choice: false,
            quiz: false,
            open_answers: false,
            revoting_disabled: false,
            shuffle_answers: false,
            hide_results_until_close: false,
            creator: false,
            subscribers_only: false,
            question: tl::types::TextWithEntities { text: "Tea or coffee?".into(), entities: vec![] }.into(),
            answers: vec![answer("Tea", 0), answer("Coffee", 1)],
            close_period: None,
            close_date: None,
            countries_iso2: None,
            hash: 0,
        };
        let results = tl::types::PollResults {
            min: false,
            has_unread_votes: false,
            can_view_stats: false,
            results: Some(vec![tl::types::PollAnswerVoters { chosen: true, correct: false, option: vec![1], voters: Some(3), recent_voters: None }.into()]),
            total_voters: Some(3),
            recent_voters: None,
            solution: None,
            solution_entities: None,
            solution_media: None,
        };
        let p = poll_json(&poll, &results);
        assert_eq!(p["question"], "Tea or coffee?");
        assert_eq!(p["answers"][1], json!({ "text": "Coffee", "option": b64(&[1]), "voters": 3, "chosen": true, "correct": false }));
        assert_eq!(p["answers"][0]["voters"], 0);
        assert_eq!(p["voted"], true);
    }
}
