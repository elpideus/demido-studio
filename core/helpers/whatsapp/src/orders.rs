//! What the core asks of the helper, one line each, answered by `{"event":"answer","n":…}` with what came of it
//! (`error` when it did not work, with `unknown` when it may have been done all the same). Each order runs on its own, so
//! a long download keeps nothing else waiting. It says how long there is to begin it (`within`, in milliseconds): it waits
//! for WhatsApp to be connected that long, and is not done later. A file is decrypted into its place as it downloads, so
//! the core can serve it as it comes (`linked/stream.rs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;
use whatsapp_rust::download::{DownloadLimits, DownloadParams, Downloadable, MediaType};
use whatsapp_rust::media::{AudioOptions, DocumentOptions, ImageOptions, VideoOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::protobuf::{Enumeration as _, MessageField};
use whatsapp_rust::upload::UploadOptions;
use whatsapp_rust::wacore_binary::JidExt as _;
use whatsapp_rust::{MessageId, MessageRef, NewsletterMessageRef, ServerMessageId};

use crate::acks::{self, ACKS, Answer, Fail, acted, failed};
use crate::describe::{describe, unb64, unraw};
use crate::say;

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn jid(v: &Value, key: &str) -> Result<Jid, String> {
    let text = v[key].as_str().unwrap_or_default();
    text.parse::<Jid>().map_err(|e| format!("{text} is not a chat or a person ({e})"))
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

/// A message as WhatsApp addresses one: its chat, its id, whether it is the person's, and who wrote it (which a
/// group's or a status's message needs; a direct chat's does not).
struct Addressed {
    chat: Jid,
    id: MessageId,
    by: Option<Jid>,
    mine: bool,
}

impl Addressed {
    /// The message an order names; `mine` when the order does not say (an edit or a deletion is of the person's own).
    fn of(v: &Value, mine: bool) -> Result<Self, String> {
        let mine = v["mine"].as_bool().unwrap_or(mine);
        let by = if mine { None } else { v["from_id"].as_str().filter(|s| !s.is_empty()).and_then(|s| s.parse::<Jid>().ok()) };
        Ok(Self { chat: jid(v, "chat")?, id: MessageId::new(text(v, "id")).map_err(|e| e.to_string())?, by, mine })
    }

    fn at(&self) -> Result<MessageRef<'_>, String> {
        MessageRef::new(&self.chat, self.id.clone(), self.by.as_ref(), self.mine).map_err(|e| e.to_string())
    }
}

/// The context of a reply: the message it answers, as the core kept it.
fn quote_context(client: &Client, q: &Value) -> Option<Box<wa::ContextInfo>> {
    // One that was to be seen once is kept without what it held: it is answered all the same.
    let quoted = q["raw"].as_str().and_then(unraw).unwrap_or_default();
    let from = if q["mine"].as_bool().unwrap_or(false) { client.pn().map(|p| p.to_string()).unwrap_or_default() } else { text(q, "from_id") };
    let mut ctx = whatsapp_rust::wacore::proto_helpers::build_quote_context(text(q, "id"), from, &quoted);
    // An answer to a status names where the status was.
    if q["status"] == true {
        ctx.remote_jid = Some("status@broadcast".into());
    }
    Some(Box::new(ctx))
}

/// Whether the person is at WhatsApp here. They are shown online then, to whom they let see it, as with WhatsApp's own
/// app; and no longer once they did nothing here for two minutes. Others say whether they are online only meanwhile.
#[derive(Default)]
pub struct AtIt {
    signs: AtomicU64,
    online: AtomicBool,
}

pub static AT_IT: AtIt = AtIt { signs: AtomicU64::new(0), online: AtomicBool::new(false) };
const AWAY_AFTER: Duration = Duration::from_secs(120);

impl AtIt {
    /// The person did something: which sign of them this was, and whether they were away until now.
    fn sign(&self) -> (u64, bool) {
        (self.signs.fetch_add(1, SeqCst) + 1, !self.online.swap(true, SeqCst))
    }

    /// Some time after that sign: whether nothing came since, and they are away from now on.
    fn over(&self, sign: u64) -> bool {
        self.signs.load(SeqCst) == sign && self.online.swap(false, SeqCst)
    }
}

/// The person opened a chat, read one or types.
async fn here(client: &Arc<Client>) {
    let (sign, was_away) = AT_IT.sign();
    if was_away && let Err(e) = client.presence().set_available().await {
        log::warn!("not shown as online: {e}");
    }
    let client = client.clone();
    tokio::spawn(async move {
        tokio::time::sleep(AWAY_AFTER).await;
        if AT_IT.over(sign) {
            away(&client).await;
        }
    });
}

/// The person is not here: said at each connection too, for it carries the name that others are shown.
pub async fn away(client: &Client) {
    AT_IT.online.store(false, SeqCst);
    if let Err(e) = client.presence().set_unavailable().await {
        log::warn!("not said to be away: {e}");
    }
}

/// The id a message is sent with: the core's own, the same at every try.
fn own_id(v: &Value) -> Result<MessageId, String> {
    MessageId::new(text(v, "sid")).map_err(|e| format!("it has no id to be sent with ({e})"))
}

/// A message of the person's as the core keeps it, once it was sent.
fn line_of(client: &Client, to: &Jid, id: &MessageId, message: &wa::Message) -> Value {
    let mut line = json!({ "chat": to.to_string(), "id": id.to_string(), "from_id": client.pn().map(|p| p.to_string()).unwrap_or_default(), "from_name": client.push_name(), "mine": true, "at": now_ms(), "state": "sent" });
    for (k, val) in describe(message).as_object().into_iter().flatten() {
        line[k] = val.clone();
    }
    line
}

/// Sends a message: words, a file with a caption, a voice message or a poll, perhaps in answer to another.
async fn send(client: &Client, v: &Value, until: Instant) -> Answer {
    let (to, id) = (jid(v, "chat")?, own_id(v)?);
    let mut message = written(client, v, &id).await?;
    in_context(&mut message, v);
    acks::send(client, &to, &message, &id, until).await?;
    Ok(json!({ "line": line_of(client, &to, &id, &message) }))
}

/// Whom the words name, who are told so, and how long the message stays where the chat's messages disappear: both are said
/// in the message itself.
fn in_context(message: &mut wa::Message, v: &Value) {
    let named: Vec<String> = v["mentions"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|m| *m != "everyone").map(str::to_string).collect();
    let everyone = v["mentions"].as_array().into_iter().flatten().any(|m| m == "everyone");
    let lasting = v["lasting"].as_u64().filter(|l| *l > 0).map(|l| l as u32);
    if named.is_empty() && !everyone && lasting.is_none() {
        return;
    }
    let Some(context) = crate::describe::context_of(message) else { return };
    if !named.is_empty() {
        context.mentioned_jid = named;
    }
    if everyone {
        context.non_jid_mentions = Some(1);
    }
    if lasting.is_some() {
        context.expiration = lasting;
    }
}

/// The message an order says, its file uploaded.
async fn written(client: &Client, v: &Value, id: &MessageId) -> Result<wa::Message, String> {
    let words = text(v, "text");
    let quote = if v["quote"].is_object() { quote_context(client, &v["quote"]) } else { None };
    if let Some(p) = v["poll"].as_object() {
        return poll(client, p, id);
    }
    if v["contact"].is_object() {
        let mut m = wa::Message::default();
        let mut card = contact(&v["contact"]);
        card.context_info = quote.map(|c| MessageField::some(*c)).unwrap_or_default();
        m.contact_message = MessageField::some(card);
        return Ok(m);
    }
    Ok(if let Some(again) = v["copy"]["raw"].as_str() {
        // What another message carries (a sticker, a GIF), sent again from the same file, as WhatsApp's own apps do.
        let old = unraw(again).ok_or("that message could not be read")?;
        let mut m = wa::Message::default();
        let base = old.get_base_message();
        if let Some(st) = base.sticker_message.as_option() {
            let mut st = st.clone();
            st.context_info = quote.clone().map(|c| MessageField::some(*c)).unwrap_or_default();
            m.sticker_message = MessageField::some(st);
        } else if let Some(vid) = base.video_message.as_option() {
            let mut vid = vid.clone();
            vid.caption = (!words.is_empty()).then(|| words.clone());
            vid.context_info = quote.clone().map(|c| MessageField::some(*c)).unwrap_or_default();
            m.video_message = MessageField::some(vid);
        } else {
            return Err("only a sticker or a GIF is sent again this way".into());
        }
        m
    } else {
        match v["file"].as_object() {
            None => match quote.clone() {
                Some(ctx) => wa::Message::text_with_context(words.as_str(), *ctx),
                None => wa::Message::text(words.as_str()),
            },
            Some(f) => {
                let path = f.get("path").and_then(Value::as_str).ok_or("no file")?;
                let data = std::fs::read(path).map_err(|e| format!("the file could not be read ({e})"))?;
                let mime = f.get("mime").and_then(Value::as_str).map(str::to_string);
                let kind = f.get("kind").and_then(Value::as_str).unwrap_or("document");
                let caption = (!words.is_empty()).then(|| words.clone());
                let thumb = f.get("thumb").and_then(Value::as_str).and_then(unb64);
                let seconds = f.get("seconds").and_then(Value::as_u64).map(|s| s as u32);
                let media_type = match kind {
                    "sticker" => MediaType::Sticker,
                    "image" => MediaType::Image,
                    "video" | "gif" => MediaType::Video,
                    "voice" | "audio" => MediaType::Audio,
                    _ => MediaType::Document,
                };
                let upload = client.upload(data, media_type, UploadOptions::default()).await.map_err(|e| format!("it could not be uploaded ({e})"))?;
                let mut m = match kind {
                    // A sticker made in the window: a WebP of 512 by 512.
                    "sticker" => {
                        let mut st = wa::message::StickerMessage::default();
                        st.url = Some(upload.url);
                        st.direct_path = Some(upload.direct_path);
                        st.media_key = Some(upload.media_key.to_vec());
                        st.file_sha256 = Some(upload.file_sha256.to_vec());
                        st.file_enc_sha256 = Some(upload.file_enc_sha256.to_vec());
                        st.file_length = Some(upload.file_length);
                        st.media_key_timestamp = Some(upload.media_key_timestamp);
                        st.mimetype = Some("image/webp".into());
                        st.width = Some(512);
                        st.height = Some(512);
                        st.is_animated = Some(false);
                        st.context_info = quote.clone().map(|c| MessageField::some(*c)).unwrap_or_default();
                        let mut m = wa::Message::default();
                        m.sticker_message = MessageField::some(st);
                        m
                    }
                    "image" => {
                        let mut o = ImageOptions::default();
                        (o.caption, o.mimetype, o.jpeg_thumbnail, o.context_info) = (caption, mime, thumb, quote.clone());
                        whatsapp_rust::media::image_message(upload, o)
                    }
                    "video" | "gif" => {
                        let mut o = VideoOptions::default();
                        (o.caption, o.mimetype, o.jpeg_thumbnail, o.duration_seconds) = (caption, mime, thumb, seconds);
                        (o.gif_playback, o.context_info) = (Some(kind == "gif"), quote.clone());
                        whatsapp_rust::media::video_message(upload, o)
                    }
                    "voice" | "audio" => {
                        let mut o = AudioOptions::default();
                        (o.mimetype, o.duration_seconds, o.ptt) = (mime, seconds, Some(kind == "voice"));
                        (o.waveform, o.context_info) = (f.get("waveform").and_then(Value::as_str).and_then(unb64), quote.clone());
                        whatsapp_rust::media::audio_message(upload, o)
                    }
                    _ => {
                        let name = f.get("name").and_then(Value::as_str).map(str::to_string);
                        let mut o = DocumentOptions::default();
                        (o.mimetype, o.file_name, o.title, o.caption) = (mime, name.clone(), name, caption);
                        (o.jpeg_thumbnail, o.context_info) = (thumb, quote.clone());
                        whatsapp_rust::media::document_message(upload, o)
                    }
                };
                if let Some(i) = m.image_message.as_option_mut() {
                    i.width = f.get("width").and_then(Value::as_u64).map(|w| w as u32);
                    i.height = f.get("height").and_then(Value::as_u64).map(|h| h as u32);
                }
                if let Some(i) = m.video_message.as_option_mut() {
                    i.width = f.get("width").and_then(Value::as_u64).map(|w| w as u32);
                    i.height = f.get("height").and_then(Value::as_u64).map(|h| h as u32);
                }
                m
            }
        }
    })
}

/// What fetching a message's file takes: where it is on WhatsApp's servers, its key and hashes, its size and kind.
struct Media<'a> {
    path: Option<String>,
    key: Option<&'a [u8]>,
    sha: Option<&'a [u8]>,
    enc: Option<&'a [u8]>,
    length: u64,
    kind: MediaType,
}

macro_rules! media_of {
    ($x:expr, $kind:expr) => {
        Media { path: $x.direct_path.clone(), key: $x.media_key.as_deref(), sha: $x.file_sha256.as_deref(), enc: $x.file_enc_sha256.as_deref(), length: $x.file_length.unwrap_or(0), kind: $kind }
    };
}

/// A sticker made one of the person's favourites, or no longer, on all their devices: WhatsApp's own app-state
/// action, as its apps set it (WA Web's `WAWebStickersFavoriteSyncAction`, in whatsapp-rust 0.9's schemas). Taking
/// one away is the same action with `isFavorite` false, not a removal.
async fn sticker_fave(client: &Client, v: &Value) -> Result<Value, String> {
    let message = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the sticker could not be read")?;
    let st = message.get_base_message().sticker_message.as_option().ok_or("that is not a sticker")?.clone();
    let hash = st.file_sha256.as_deref().filter(|h| !h.is_empty()).map(crate::describe::b64).ok_or("WhatsApp gave this sticker no hash")?;
    let mut act = wa::sync_action_value::StickerAction::default();
    act.url = st.url;
    act.file_enc_sha256 = st.file_enc_sha256;
    act.media_key = st.media_key;
    act.mimetype = st.mimetype;
    act.height = st.height;
    act.width = st.width;
    act.direct_path = st.direct_path;
    act.file_length = st.file_length;
    act.is_lottie = st.is_lottie;
    act.is_avatar_sticker = st.is_avatar;
    act.is_favorite = Some(v["on"] != false);
    let mut value = wa::SyncActionValue::default();
    value.sticker_action = MessageField::some(act);
    value.timestamp = Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64));
    client.send_app_state_action(&whatsapp_rust::schemas::FAVORITE_STICKER, &[hash.as_str()], &value).await.map_err(|e| e.to_string())?;
    Ok(json!({ "hash": hash }))
}

/// The file of a message, written where the core says. Media older than WhatsApp keeps is asked of the phone
/// again (a re-upload), as WhatsApp's own apps do.
async fn download(client: &Client, v: &Value) -> Result<Value, String> {
    let message = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the message could not be read")?;
    let path = text(v, "path");
    let m = message.get_base_message();
    let (media, item): (Media<'_>, &dyn Downloadable) = if let Some(x) = m.image_message.as_option() {
        (media_of!(x, MediaType::Image), x)
    } else if let Some(x) = m.video_message.as_option() {
        (media_of!(x, MediaType::Video), x)
    } else if let Some(x) = m.audio_message.as_option() {
        (media_of!(x, MediaType::Audio), x)
    } else if let Some(x) = m.document_message.as_option() {
        (media_of!(x, MediaType::Document), x)
    } else if let Some(x) = m.sticker_message.as_option() {
        (media_of!(x, MediaType::Sticker), x)
    } else {
        return Err("this message carries no file".into());
    };
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Decrypted into its place as it downloads: the core serves it as it comes.
    let open = || std::fs::OpenOptions::new().create(true).truncate(true).read(true).write(true).open(&path).map_err(|e| format!("it could not be kept ({e})"));
    let size = |f: std::fs::File| f.metadata().map(|m| m.len()).unwrap_or(0);
    // A channel's files are not encrypted: fetched as they are, from where WhatsApp says (G38).
    let Some(key) = media.key else {
        let f = client.download_to_writer(item, open()?, DownloadLimits::default()).await.map_err(|e| format!("it could not be fetched ({e})"))?;
        return Ok(json!({ "size": size(f) }));
    };
    let (Some(direct), Some(sha), Some(enc)) = (media.path.clone(), media.sha, media.enc) else {
        return Err("WhatsApp gave no way to fetch this file".into());
    };
    let params = DownloadParams::encrypted(direct, key, sha, enc, media.length, media.kind).map_err(|e| format!("it could not be fetched ({e})"))?;
    let first = match client.download_to_writer(&params, open()?, DownloadLimits::default()).await {
        Ok(f) => return Ok(json!({ "size": size(f) })),
        Err(first) => first,
    };
    // Gone from WhatsApp's servers: the phone is asked to put it back, and it is fetched again.
    let to = Addressed::of(v, false)?;
    let target = to.at().map_err(|e| format!("it could not be fetched ({first}), nor asked of the phone ({e})"))?;
    let media_key: &[u8; 32] = key.try_into().map_err(|_| format!("it could not be fetched ({first})"))?;
    let req = whatsapp_rust::MediaReuploadRequest { target, media_key };
    match client.media_reupload().request(&req).await {
        Ok(whatsapp_rust::MediaRetryResult::Success { direct_path, .. }) => {
            // Put back, the file may be encrypted anew: its own hash is checked, not the old upload's.
            let again = DownloadParams::reupload(direct_path, key, sha, media.length, media.kind).map_err(|e| format!("it could not be fetched ({e})"))?;
            let f = client.download_to_writer(&again, open()?, DownloadLimits::default()).await.map_err(|e| format!("it could not be fetched even after the phone put it back ({e})"))?;
            Ok(json!({ "size": size(f) }))
        }
        Ok(_) => Err("WhatsApp no longer has this file, and the phone could not put it back (it may have been deleted there).".into()),
        Err(e) => Err(format!("it could not be fetched ({first}), and the phone did not put it back ({e})")),
    }
}

/// Where someone's (or a group's) picture is, to fetch; none when they have none or show it to nobody.
async fn picture(client: &Client, v: &Value) -> Result<Value, String> {
    let who = jid(v, "id")?;
    let size = if v["full"] == true { whatsapp_rust::ProfilePictureType::Full } else { whatsapp_rust::ProfilePictureType::Preview };
    let target = if who.is_group() { whatsapp_rust::ProfilePictureTarget::Group(&who) } else { whatsapp_rust::ProfilePictureTarget::Contact(&who) };
    match client.pictures().lookup(whatsapp_rust::ProfilePictureRequest::new(target, size)).await {
        Ok(whatsapp_rust::ProfilePictureLookup::Found(p)) => Ok(json!({ "url": p.url, "picture": p.id })),
        // None, or shown to nobody the person is (unchanged is not asked: no picture id is given).
        Ok(_) => Ok(json!({ "url": null })),
        Err(e) => Err(e.to_string()),
    }
}

/// A group's name, its description and its members, or someone's about text.
async fn info(client: &Client, v: &Value) -> Result<Value, String> {
    let who = jid(v, "id")?;
    // A channel: what it says of itself, how many follow it, and the person's role there (G38).
    if who.is_newsletter() {
        let c = client.newsletter().get_metadata(&who).await.map_err(|e| e.to_string())?;
        let role = c.role.map(|r| format!("{r:?}").to_lowercase());
        return Ok(json!({ "name": c.name, "about": c.description, "followers": c.subscriber_count, "verified": format!("{:?}", c.verification) == "Verified", "role": role }));
    }
    if who.is_group() {
        let g = client.groups().fetch_metadata(&who).await.map_err(|e| e.to_string())?;
        let members: Vec<Value> = g
            .participants
            .iter()
            .map(|p| json!({ "id": p.jid.to_string(), "phone": p.phone_number.as_ref().map(|j| j.to_string()), "lid": p.lid.as_ref().map(|j| j.to_string()), "admin": format!("{:?}", p.participant_type) != "Member" }))
            .collect();
        let mut out = json!({ "name": g.subject, "about": g.description, "members": members, "lasting": crate::lasting(&g), "extra": {} });
        crate::rules(&g, &mut out["extra"]);
        return Ok(out);
    }
    let users = client.contacts().get_user_info(std::slice::from_ref(&who)).await.map_err(|e| e.to_string())?;
    let u = users.values().next();
    Ok(json!({ "about": u.and_then(|u| u.status.clone()), "business": u.is_some_and(|u| u.is_business), "phone": who.is_pn().then(|| format!("+{}", who.user)) }))
}

/// Somebody's name and number, as WhatsApp's apps write a card: they know the person by `waid`.
fn contact(v: &Value) -> wa::message::ContactMessage {
    let (name, phone) = (text(v, "name"), text(v, "phone"));
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    // What stands for something in a card is said to be only a sign.
    let said = name.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(['\n', '\r'], " ");
    let mut card = wa::message::ContactMessage::default();
    card.vcard = Some(format!("BEGIN:VCARD\nVERSION:3.0\nN:;{said};;;\nFN:{said}\nTEL;type=CELL;waid={digits}:+{digits}\nEND:VCARD"));
    card.display_name = Some(name);
    card
}

/// A poll: its question and answers, one answer or several to pick; kept with its secret, to count votes.
fn poll(client: &Client, p: &serde_json::Map<String, Value>, id: &MessageId) -> Result<wa::Message, String> {
    use sha2::{Digest, Sha256};
    let question = p.get("question").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let options: Vec<String> = p.get("options").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
    let different: std::collections::HashSet<&String> = options.iter().collect();
    if question.is_empty() || !(2..=12).contains(&options.len()) || different.len() != options.len() {
        return Err("a poll needs a question, and two to twelve answers that are not the same".into());
    }
    // None said: as many as one likes, as WhatsApp's apps say it.
    let count = if p.get("multiple") == Some(&Value::Bool(true)) { 0 } else { 1 };
    let mut poll = wa::message::PollCreationMessage::default();
    poll.name = Some(question);
    poll.options = options
        .into_iter()
        .map(|o| {
            let mut option = wa::message::poll_creation_message::Option::default();
            option.option_name = Some(o);
            option
        })
        .collect();
    poll.selectable_options_count = Some(count);
    poll.poll_content_type = Some(wa::message::PollContentType::TEXT);
    let mut message = wa::Message::default();
    if count == 1 {
        message.poll_creation_message_v3 = MessageField::some(poll);
    } else {
        message.poll_creation_message = MessageField::some(poll);
    }
    // The secret its votes are encrypted with. Made from the account's own secret and the poll's id, so that a second
    // try of a poll is the same poll: a vote in the first one, had it arrived after all, can be read too.
    let account = client.persistence_manager().get_device_snapshot();
    let secret = Sha256::new().chain_update(account.adv_secret_key).chain_update(b"poll").chain_update(id.as_str()).finalize();
    let mut context = wa::MessageContextInfo::default();
    context.message_secret = Some(secret.to_vec());
    message.message_context_info = MessageField::some(context);
    Ok(message)
}

/// The secret, the answers and who made a poll, from the poll the core kept.
fn poll_of(v: &Value) -> Result<(Vec<u8>, Vec<String>, String, Jid), String> {
    let poll = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the poll could not be read")?;
    let secret = poll.message_context_info.as_option().and_then(|c| c.message_secret.clone()).ok_or("this poll's key was not kept: vote on the phone")?;
    let base = poll.get_base_message();
    let p = base.poll_creation_message.as_option().or(base.poll_creation_message_v2.as_option()).or(base.poll_creation_message_v3.as_option()).ok_or("this is not a poll")?;
    let options: Vec<String> = p.options.iter().filter_map(|o| o.option_name.clone()).collect();
    let creator = jid(v, "creator")?;
    Ok((secret, options, text(v, "id"), creator))
}

/// Who voted for what in a poll: each vote the core kept, decrypted with the poll's secret; a later vote by the
/// same person replaces their earlier one.
async fn tally(client: &Client, v: &Value) -> Result<Value, String> {
    let (secret, options, id, creator) = poll_of(v)?;
    let votes: Vec<(Jid, Vec<u8>, Vec<u8>)> = v["votes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| Some((x["voter"].as_str()?.parse::<Jid>().ok()?, crate::describe::unb64(x["payload"].as_str()?)?, crate::describe::unb64(x["iv"].as_str()?)?)))
        .collect();
    let ciphers: Vec<(&Jid, whatsapp_rust::wacore::poll::PollVoteCiphertext<'_>)> =
        votes.iter().map(|(j, p, i)| (j, whatsapp_rust::wacore::poll::PollVoteCiphertext { enc_payload: p, enc_iv: i })).collect();
    let results = client.polls().aggregate_votes(&options, &ciphers, &secret, &id, &creator).await.map_err(|e| e.to_string())?;
    let answers: Vec<Value> = results.iter().map(|r| json!({ "text": r.name, "voters": r.voters.len(), "by": r.voters })).collect();
    Ok(json!({ "answers": answers }))
}

/// A status for the person's contacts: words on a colour, or a photo or a video with a caption.
async fn status_post(client: &Client, v: &Value, until: Instant) -> Answer {
    let id = own_id(v)?;
    let to: Vec<Jid> = v["to"].as_array().into_iter().flatten().filter_map(|j| j.as_str()?.parse().ok()).collect();
    let words = text(v, "text");
    let message = match v["file"].as_object() {
        Some(f) => {
            let path = f.get("path").and_then(Value::as_str).ok_or("no file")?;
            let data = std::fs::read(path).map_err(|e| format!("the file could not be read ({e})"))?;
            let video = f.get("kind").and_then(Value::as_str) == Some("video");
            let upload = client.upload(data, if video { MediaType::Video } else { MediaType::Image }, UploadOptions::default()).await.map_err(|e| format!("it could not be uploaded ({e})"))?;
            let caption = (!words.trim().is_empty()).then(|| words.clone());
            let thumb = f.get("thumb").and_then(Value::as_str).and_then(unb64);
            let mime = f.get("mime").and_then(Value::as_str).map(str::to_string);
            if video {
                let mut o = VideoOptions::default();
                (o.caption, o.mimetype, o.jpeg_thumbnail) = (caption, mime, thumb);
                o.duration_seconds = f.get("seconds").and_then(Value::as_u64).map(|s| s as u32);
                whatsapp_rust::media::video_message(upload, o)
            } else {
                let mut o = ImageOptions::default();
                (o.caption, o.mimetype, o.jpeg_thumbnail) = (caption, mime, thumb);
                whatsapp_rust::media::image_message(upload, o)
            }
        }
        None => {
            use wa::message::extended_text_message::FontType;
            let mut words_on_colour = wa::message::ExtendedTextMessage::default();
            words_on_colour.text = Some(words.clone());
            words_on_colour.background_argb = Some(v["background"].as_u64().map(|b| b as u32).unwrap_or(0xFF1E_6E4F));
            words_on_colour.font = Some(FontType::from_i32(v["font"].as_i64().unwrap_or(0) as i32).unwrap_or(FontType::SYSTEM));
            let mut m = wa::Message::default();
            m.extended_text_message = MessageField::some(words_on_colour);
            m
        }
    };
    let described = describe(&message);
    // Who it is for, as WhatsApp's app says it: the person's contacts, some of them only, or all but some (G41).
    let privacy = match v["audience"].as_str() {
        Some("only") => whatsapp_rust::StatusPrivacySetting::AllowList,
        Some("except") => whatsapp_rust::StatusPrivacySetting::DenyList,
        _ => whatsapp_rust::StatusPrivacySetting::Contacts,
    };
    let options = whatsapp_rust::StatusSendOptions::default().with_privacy(privacy).with_message_id(id.clone());
    let (message, options, to) = (&message, &options, &to);
    let ready = |left: Duration| async move { client.wait_for_session_ready(left).await.is_ok() };
    let go = || async move { client.status().send_raw(message.clone(), to, options.clone()).await.map(|_| ()) };
    acks::once(&ACKS, "status@broadcast", id.as_str(), until, ready, go).await?;
    let at = now_ms();
    Ok(
        json!({ "story": { "who": "", "who_name": client.push_name(), "id": id.to_string(), "at": at, "expires": at + 86_400_000, "text": described["text"], "media": described["media"], "extra": described["extra"], "seen": true, "mine": true, "raw": described["raw"] } }),
    )
}

/// Members, by their ids, for a group.
fn members(v: &Value, key: &str) -> Vec<Jid> {
    v[key].as_array().into_iter().flatten().filter_map(|j| j.as_str()?.parse().ok()).collect()
}

/// A group changed: its name, its description, its members and admins; or the person leaves it. Each change is
/// tried; what did not work is said.
async fn group_set(client: &Client, v: &Value) -> Answer {
    let chat = jid(v, "chat")?;
    let g = client.groups();
    if v["leave"] == true && chat.is_newsletter() {
        return client.newsletter().leave(&chat).await.map(|_| json!({})).map_err(failed);
    }
    if v["leave"] == true {
        return g.leave(chat).await.map(|_| json!({})).map_err(failed);
    }
    let mut problems = Vec::new();
    if let Some(name) = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
        match whatsapp_rust::GroupSubject::new(name) {
            Ok(subject) => {
                if let Err(e) = g.set_subject(chat.clone(), subject).await {
                    problems.push(format!("the name: {e}"));
                }
            }
            Err(e) => problems.push(format!("the name: {e}")),
        }
    }
    if let Some(about) = v["about"].as_str() {
        let about = about.trim();
        let description = if about.is_empty() { Ok(None) } else { whatsapp_rust::GroupDescription::new(about).map(Some) };
        match description {
            Ok(d) => {
                if let Err(e) = g.set_description(chat.clone(), d, whatsapp_rust::PreviousDescription::Resolve).await {
                    problems.push(format!("the description: {e}"));
                }
            }
            Err(e) => problems.push(format!("the description: {e}")),
        }
    }
    // What the group's admins decide: each on its own, and what did not work is said.
    let rule = |key: &str| v[key].as_bool();
    if let Some(on) = rule("only_admins_write")
        && let Err(e) = g.set_announce(chat.clone(), on).await
    {
        problems.push(format!("who may write: {e}"));
    }
    if let Some(on) = rule("only_admins_edit")
        && let Err(e) = g.set_locked(chat.clone(), on).await
    {
        problems.push(format!("who may change the group: {e}"));
    }
    if let Some(on) = rule("everyone_adds") {
        let mode = if on { whatsapp_rust::MemberAddMode::AllMemberAdd } else { whatsapp_rust::MemberAddMode::AdminAdd };
        if let Err(e) = g.set_member_add_mode(chat.clone(), mode).await {
            problems.push(format!("who may add people: {e}"));
        }
    }
    if let Some(on) = rule("asks_to_join") {
        let mode = if on { whatsapp_rust::MembershipApprovalMode::On } else { whatsapp_rust::MembershipApprovalMode::Off };
        if let Err(e) = g.set_membership_approval(chat.clone(), mode).await {
            problems.push(format!("who is let in: {e}"));
        }
    }
    if let Some(path) = v["picture"].as_str() {
        let went = match path {
            "" => g.remove_profile_picture(chat.clone()).await.map(|_| ()).map_err(|e| e.to_string()),
            path => match std::fs::read(path) {
                Ok(bytes) => g.set_profile_picture(chat.clone(), bytes).await.map(|_| ()).map_err(|e| e.to_string()),
                Err(e) => Err(format!("it could not be read ({e})")),
            },
        };
        if let Err(e) = went {
            problems.push(format!("the picture: {e}"));
        }
    }
    for (key, what) in [("add", "adding"), ("remove", "removing"), ("promote", "making admins"), ("demote", "taking admins away")] {
        let them = members(v, key);
        if them.is_empty() {
            continue;
        }
        let went = match key {
            "add" => g.add_participants(chat.clone(), &them).await,
            "remove" => g.remove_participants(chat.clone(), &them).await,
            "promote" => g.promote_participants(chat.clone(), &them).await,
            _ => g.demote_participants(chat.clone(), &them).await,
        };
        match went {
            Ok(answers) => {
                for a in answers.iter().filter(|a| a.status.as_deref().is_some_and(|s| s != "200")) {
                    problems.push(format!("{what} {}: WhatsApp said {}", a.jid, a.status.as_deref().unwrap_or("no")));
                }
            }
            Err(e) => problems.push(format!("{what}: {e}")),
        }
    }
    Ok(json!({ "problems": problems }))
}

/// The person's privacy, as WhatsApp's settings say it.
async fn privacy(client: &Client) -> Result<Value, String> {
    let got = client.fetch_privacy_settings().await.map_err(|e| e.to_string())?;
    let settings: Vec<Value> = got.settings.iter().map(|s| json!({ "key": s.category.as_str(), "value": s.value.as_str() })).collect();
    Ok(json!({ "settings": settings }))
}

/// A channel's posts as lines (G38): by their server ids, with what each carries, and their reactions as counts
/// (a channel's can be thousands; who reacted is not told).
async fn channel_posts(client: &Client, v: &Value, before: Option<u64>) -> Result<Value, String> {
    let chat = jid(v, "chat")?;
    let posts = client.newsletter().get_messages(chat.clone(), 50, before).await.map_err(|e| e.to_string())?;
    // Opened now: WhatsApp tells the reaction counts as they change, for a few minutes.
    if before.is_none() {
        let _ = client.newsletter().subscribe_live_updates(chat.clone()).await;
    }
    let lines: Vec<Value> = posts
        .iter()
        .filter_map(|p| {
            let mut d = crate::describe::describe(p.message.as_ref()?);
            if !crate::describe::shown(&d) {
                return None;
            }
            for (k, x) in [
                ("chat", json!(chat.to_string())),
                ("id", json!(p.server_id.to_string())),
                ("from_id", json!(chat.to_string())),
                ("mine", json!(p.is_sender)),
                ("at", json!(p.timestamp as i64 * 1000)),
            ] {
                d[k] = x;
            }
            if !p.reactions.is_empty() {
                if !d["extra"].is_object() {
                    d["extra"] = json!({});
                }
                d["extra"]["counts"] = json!(p.reactions.iter().map(|r| json!({ "emoji": r.code, "count": r.count })).collect::<Vec<_>>());
            }
            Some(d)
        })
        .collect();
    // Fewer than were asked for: there are none before these.
    Ok(json!({ "lines": lines, "more": posts.len() >= 50 }))
}

/// A channel post as WhatsApp has it, with the message id that edits and deletions name; its server id names it
/// everywhere else (G38).
async fn post(client: &Client, chat: &Jid, server_id: &str) -> Result<whatsapp_rust::features::NewsletterMessage, String> {
    let n: u64 = server_id.parse().map_err(|_| "that post has no server id")?;
    let got = client.newsletter().get_messages(chat.clone(), 1, Some(n + 1)).await.map_err(|e| e.to_string())?;
    got.into_iter().find(|p| p.server_id == n && p.message_id.is_some()).ok_or_else(|| "WhatsApp no longer has that post".into())
}

/// Words posted to a channel the person owns or runs (G38), kept by the server id WhatsApp gives the post.
async fn post_to_channel(client: &Client, v: &Value, until: Instant) -> Answer {
    if v["file"].is_object() || v["poll"].is_object() || v["copy"].is_object() {
        return Err("Demido posts words to a channel; a file, a poll or a sticker is not built for channels yet (post it from WhatsApp's app)".into());
    }
    let (chat, id) = (jid(v, "chat")?, own_id(v)?);
    let message = wa::Message::text(text(v, "text").as_str());
    let went = acks::send(client, &chat, &message, &id, until).await;
    if let Err(e @ Fail::Not(_)) = went {
        return Err(e);
    }
    let mut line = line_of(client, &chat, &id, &message);
    // Its place in the channel; and when WhatsApp gave no word on it, whether it is there.
    for wait in [300, 1200] {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        if let Ok(posts) = client.newsletter().get_messages(chat.clone(), 10, None).await
            && let Some(p) = posts.iter().find(|p| p.message_id.as_ref().is_some_and(|m| *m == id.as_str()))
        {
            line["id"] = json!(p.server_id.to_string());
            line["from_id"] = json!(chat.to_string());
            return Ok(json!({ "line": line }));
        }
    }
    went.map(|()| json!({ "line": line }))
}

/// A vote in a poll: the answers chosen by their words, encrypted with the poll's secret.
async fn vote(client: &Client, v: &Value, until: Instant) -> Answer {
    let (secret, _, _, creator) = poll_of(v)?;
    let secret = whatsapp_rust::MessageSecret::try_from(secret).map_err(|e| e.to_string())?;
    let chosen: Vec<String> = v["options"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let mut poll = Addressed::of(v, false)?;
    // The poll's own author, as the core names them, is who it is from.
    poll.by = (!poll.mine).then(|| creator.clone());
    let at = whatsapp_rust::PollRef::new(poll.at()?, &creator, &secret).map_err(|e| e.to_string())?;
    let breaks = ACKS.breaks();
    acted(client.polls().vote(&at, &chosen).await, breaks, until).await
}

/// A message sent on as WhatsApp's apps forward: marked forwarded, from the same file.
async fn forward(client: &Client, v: &Value, until: Instant) -> Answer {
    let (to, id) = (jid(v, "to")?, own_id(v)?);
    let mut message = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the message could not be read")?.get_base_message().prepare_for_forward();
    // In a chat whose messages disappear this one does too.
    in_context(&mut message, &json!({ "lasting": v["lasting"] }));
    acks::send(client, &to, &message, &id, until).await?;
    let mut line = line_of(client, &to, &id, &message);
    line["forwarded"] = json!(true);
    line.as_object_mut().map(|o| o.remove("quote"));
    Ok(json!({ "lines": [line] }))
}

/// A channel's post edited or deleted: WhatsApp's word on it comes by the post's own id.
async fn post_changed(client: &Client, v: &Value, until: Instant) -> Answer {
    let chat = jid(v, "chat")?;
    let post = post(client, &chat, &text(v, "id")).await?;
    let at = post.message_ref(&chat).map_err(|e| e.to_string())?;
    let id = at.require_message_id().map_err(|e| e.to_string())?.to_string();
    ACKS.forget(&id);
    let breaks = ACKS.breaks();
    if v["do"] == "edit" {
        client.newsletter().edit_message(&at, wa::Message::text(text(v, "text").as_str())).await.map_err(failed)?;
    } else {
        client.newsletter().revoke_message(&at).await.map_err(failed)?;
    }
    ACKS.taken(&id, breaks, until).await
}

/// The person's own name, about and picture, each changed on its own; what did not work is said.
async fn profile_set(client: &Client, v: &Value) -> Answer {
    let p = client.profile();
    let mut problems = Vec::new();
    if let Some(name) = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty())
        && let Err(e) = p.set_push_name(name).await
    {
        problems.push(format!("the name: {e}"));
    }
    if let Some(about) = v["about"].as_str()
        && let Err(e) = p.set_status_text(about.trim()).await
    {
        problems.push(format!("the about: {e}"));
    }
    match v["picture"].as_str() {
        Some("") => {
            if let Err(e) = p.remove_profile_picture().await {
                problems.push(format!("the picture: {e}"));
            }
        }
        Some(path) => match std::fs::read(path) {
            Ok(bytes) => {
                if let Err(e) = p.set_profile_picture(bytes).await {
                    problems.push(format!("the picture: {e}"));
                }
            }
            Err(e) => problems.push(format!("the picture could not be read ({e})")),
        },
        None => {}
    }
    if problems.is_empty() { Ok(json!({})) } else { Err(Fail::Not(problems.join("; "))) }
}

/// Read receipts to the people who wrote, and the chat read on the person's other devices.
async fn read(client: &Client, v: &Value) -> Answer {
    let chat = jid(v, "chat")?;
    let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for m in v["messages"].as_array().into_iter().flatten() {
        let who = if chat.is_group() { text(m, "from_id") } else { String::new() };
        by.entry(who).or_default().push(text(m, "id"));
    }
    let mut problem = None;
    for (who, ids) in &by {
        let sender = who.parse::<Jid>().ok();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        if let Err(e) = client.mark_as_read(&chat, sender.as_ref(), &ids).await {
            problem = Some(failed(e));
        }
    }
    let _ = client.chat_actions().mark_chat_as_read(&chat, true, None).await;
    problem.map_or(Ok(json!({})), Err)
}

/// A chat pinned, archived, muted or marked unread, or no longer: each is tried, whatever came of the one before.
async fn chat_set(client: &Client, v: &Value, until: Instant) -> Answer {
    let chat = jid(v, "chat")?;
    let a = client.chat_actions();
    let mut went = Ok(());
    if let Some(p) = v["pinned"].as_bool() {
        went = if p { a.pin_chat(&chat).await } else { a.unpin_chat(&chat).await };
    }
    if let Some(x) = v["archived"].as_bool() {
        went = went.and(if x { a.archive_chat(&chat, None).await } else { a.unarchive_chat(&chat, None).await });
    }
    if let Some(until) = v["muted_until"].as_i64() {
        went = went.and(match until {
            0 => a.unmute_chat(&chat).await,
            t if t > 0 => a.mute_chat_until(&chat, t).await,
            _ => a.mute_chat(&chat).await,
        });
    }
    if let Some(m) = v["marked"].as_bool() {
        went = went.and(a.mark_chat_as_read(&chat, !m, None).await);
    }
    went.map_err(failed)?;
    // How long new messages stay, for everyone in the chat: a group's is the group's, a person's is said to them.
    if let Some(lasting) = v["lasting"].as_u64() {
        let lasting = u32::try_from(lasting).map_err(|_| "that is too long")?;
        if chat.is_group() {
            client.groups().set_ephemeral(chat, lasting).await.map_err(failed)?;
        } else {
            let breaks = ACKS.breaks();
            return acted(client.set_chat_disappearing_timer(chat, lasting).await, breaks, until).await;
        }
    }
    Ok(json!({}))
}

/// The favourite chats: WhatsApp keeps them as one list, which goes whole each time (`schemas::FAVORITES`).
async fn favourites(client: &Client, v: &Value) -> Answer {
    let mut act = wa::sync_action_value::FavoritesAction::default();
    act.favorites = v["chats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|id| {
            let mut one = wa::sync_action_value::favorites_action::Favorite::default();
            one.id = Some(id.to_string());
            one
        })
        .collect();
    let mut value = wa::SyncActionValue::default();
    value.favorites_action = MessageField::some(act);
    value.timestamp = Some(now_ms());
    client.send_app_state_action(&whatsapp_rust::schemas::FAVORITES, &[], &value).await.map(|()| json!({})).map_err(failed)
}

/// Who asked to join a group; or the answer to them.
async fn group_requests(client: &Client, v: &Value) -> Answer {
    let (chat, g) = (jid(v, "chat")?, client.groups());
    let them = members(v, "who");
    if them.is_empty() {
        let all = g.get_membership_requests(chat).await.map_err(failed)?;
        return Ok(json!({ "requests": all.iter().map(|r| json!({ "id": r.jid.to_string(), "at": r.request_time.map(|t| t * 1000) })).collect::<Vec<_>>() }));
    }
    let went = if v["let_in"] == true { g.approve_membership_requests(chat, &them).await } else { g.reject_membership_requests(chat, &them).await }.map_err(failed)?;
    match went.iter().find(|a| a.status.as_deref().is_some_and(|s| s != "200")) {
        Some(a) => Err(Fail::Not(format!("WhatsApp said {} about {}", a.status.as_deref().unwrap_or("no"), a.jid))),
        None => Ok(json!({})),
    }
}

/// How long a message stays pinned: WhatsApp's apps offer a day, a week and a month.
fn pin_for(seconds: Option<i64>) -> whatsapp_rust::PinDuration {
    use whatsapp_rust::PinDuration as For;
    match seconds {
        Some(s) if s <= 86_400 => For::Hours24,
        Some(s) if s > 604_800 => For::Days30,
        _ => For::Days7,
    }
}

/// What needs nothing of WhatsApp now: counting votes, and a call that is going, which has a connection of its own.
const HERE: [&str; 5] = ["tally", "call_decline", "call_hangup", "call_mute", "call_camera"];

pub async fn handle(client: Arc<Client>, v: Value) {
    let until = Instant::now() + v["within"].as_u64().map_or(Duration::from_secs(60), Duration::from_millis);
    let n = v["n"].clone();
    match done(&client, &v, until).await {
        Ok(mut answer) => {
            answer["event"] = json!("answer");
            answer["n"] = n;
            say(answer)
        }
        Err(Fail::Not(e)) => say(json!({ "event": "answer", "n": n, "error": e })),
        Err(Fail::Unknown(e)) => say(json!({ "event": "answer", "n": n, "error": e, "unknown": true })),
    }
}

/// Does what an order says. Something done to a message or a chat is done when WhatsApp says it has it.
async fn done(client: &Arc<Client>, v: &Value, until: Instant) -> Answer {
    let what = v["do"].as_str().unwrap_or_default();
    let nothing = || json!({});
    let channel = text(v, "chat").ends_with("@newsletter");
    // The person asks for the connection now, not after the pause: one that is being made is left to it.
    if what == "connect" {
        if !client.is_socket_connected() {
            client.reconnect_immediately().await;
        }
        return Ok(nothing());
    }
    if !HERE.contains(&what) && client.wait_for_session_ready(until.saturating_duration_since(Instant::now())).await.is_err() {
        return Err("WhatsApp is not connected now".into());
    }
    let breaks = ACKS.breaks();
    match what {
        "send" if channel => post_to_channel(client, v, until).await,
        "send" => send(client, v, until).await,
        "forward" => forward(client, v, until).await,
        "download" => Ok(download(client, v).await?),
        "sticker_fave" => Ok(sticker_fave(client, v).await?),
        "picture" => Ok(picture(client, v).await?),
        "tally" => Ok(tally(client, v).await?),
        // A status seen: its poster is told, as WhatsApp's apps tell them.
        "status_seen" => client.mark_as_read(&Jid::status_broadcast(), Some(&jid(v, "who")?), &[text(v, "id").as_str()]).await.map(|_| nothing()).map_err(failed),
        "status_post" => status_post(client, v, until).await,
        "status_revoke" => {
            let id = MessageId::new(text(v, "id")).map_err(|e| e.to_string())?;
            acted(client.status().revoke(id, &members(v, "to"), whatsapp_rust::StatusSendOptions::default()).await, breaks, until).await
        }
        "group_new" => {
            let people: Vec<whatsapp_rust::GroupParticipantOptions> = members(v, "members").into_iter().map(whatsapp_rust::GroupParticipantOptions::new).collect();
            let options = whatsapp_rust::GroupCreateOptions::builder().subject(text(v, "name")).participants(people).build();
            client.groups().create_group(options).await.map(|g| json!({ "chat": g.metadata.id.to_string() })).map_err(failed)
        }
        "group_set" => group_set(client, v).await,
        "group_link" => {
            let link = client.groups().get_invite_link(jid(v, "chat")?, v["reset"] == true).await.map_err(failed)?;
            Ok(json!({ "link": if link.starts_with("http") { link } else { format!("https://chat.whatsapp.com/{link}") } }))
        }
        "profile" => {
            let me = client.pn();
            let about = match &me {
                Some(pn) => client.contacts().get_user_info(std::slice::from_ref(pn)).await.ok().and_then(|u| u.values().next().and_then(|u| u.status.clone())),
                None => None,
            };
            Ok(json!({ "name": client.push_name(), "about": about, "phone": me.map(|p| format!("+{}", p.user)) }))
        }
        "profile_set" => profile_set(client, v).await,
        "privacy" => Ok(privacy(client).await?),
        "privacy_set" => {
            let key = whatsapp_rust::wacore::iq::privacy::PrivacyCategory::from(text(v, "key").as_str());
            let value = whatsapp_rust::wacore::iq::privacy::PrivacyValue::from(text(v, "value").as_str());
            client.set_privacy_setting(key, value).await.map(|_| nothing()).map_err(failed)
        }
        "vote" => vote(client, v, until).await,
        "pin" => {
            let m = Addressed::of(v, false)?;
            let at = m.at()?;
            let went = if v["pinned"] == false { client.unpin_message(&at).await } else { client.pin_message(&at, pin_for(v["lasts"].as_i64())).await };
            acted(went, breaks, until).await
        }
        "star" => {
            let m = Addressed::of(v, false)?;
            let at = m.at()?;
            let a = client.chat_actions();
            let went = if v["starred"] == false { a.unstar_message(&at).await } else { a.star_message(&at).await };
            went.map(|()| nothing()).map_err(failed)
        }
        "delete_for_me" => {
            let m = Addressed::of(v, false)?;
            client.chat_actions().delete_message_for_me(&m.at()?, true, v["at"].as_i64().map(|t| t / 1000)).await.map(|()| nothing()).map_err(failed)
        }
        // Cleared keeps the starred messages and takes the files with it, as WhatsApp's apps clear by default.
        "clear" => {
            let chat = jid(v, "chat")?;
            let a = client.chat_actions();
            let went = if v["delete"] == true {
                a.delete_chat(&chat, true, None).await
            } else {
                a.clear_chat_with_options(&chat, whatsapp_rust::ClearChatOptions::default().with_media(whatsapp_rust::MediaDeletion::Delete), None).await
            };
            went.map(|()| nothing()).map_err(failed)
        }
        "block" => {
            let who = jid(v, "id")?;
            let b = client.blocking();
            let went = if v["blocked"] == false { b.unblock(&who).await } else { b.block(&who).await };
            went.map(|()| nothing()).map_err(failed)
        }
        // Whether someone is online, told as it changes, for a chat the person opened.
        "presence" => {
            here(client).await;
            client.presence().subscribe(jid(v, "id")?).await.map(|()| nothing()).map_err(failed)
        }
        // A number, to start a chat with: whether it is on WhatsApp, and by which id.
        "check" => {
            let number: String = text(v, "phone").chars().filter(char::is_ascii_digit).collect();
            let found = client.contacts().is_on_whatsapp(&[Jid::pn(number.clone())]).await.map_err(failed)?;
            match found.into_iter().find(|r| r.is_registered) {
                Some(r) => Ok(json!({ "id": r.pn_jid.unwrap_or(r.jid).to_string(), "business": r.is_business })),
                None => Err(Fail::Not(format!("+{number} is not on WhatsApp"))),
            }
        }
        "info" => Ok(info(client, v).await?),
        // Calls (G42).
        "call" => Ok(crate::calls::start(client, v).await?),
        "call_accept" => Ok(crate::calls::accept(client, v).await?),
        "call_decline" => Ok(crate::calls::decline(client, v).await?),
        "call_hangup" => Ok(crate::calls::hangup(client, v).await?),
        "call_mute" => Ok(crate::calls::mute(v).await?),
        "call_camera" => Ok(crate::calls::camera(v).await?),
        // A channel's post is reacted to by its server id (G38).
        "react" if channel => {
            let (chat, post) = (jid(v, "chat")?, text(v, "id").parse::<u64>().map_err(|_| "that post has no server id")?);
            let at = NewsletterMessageRef::new(&chat, None, Some(ServerMessageId::new(post))).map_err(|e| e.to_string())?;
            let id = client.newsletter().send_reaction(&at, &text(v, "emoji")).await.map_err(failed)?;
            ACKS.taken(id.as_str(), breaks, until).await
        }
        "react" => {
            let m = Addressed::of(v, false)?;
            acted(client.send_reaction(&m.at()?, &text(v, "emoji")).await, breaks, until).await
        }
        // A channel's newest posts, or the 50 before one (G38): asked of WhatsApp, not of the phone.
        "channel_posts" => Ok(channel_posts(client, v, None).await?),
        "older" if channel => Ok(channel_posts(client, v, text(v, "id").parse::<u64>().ok()).await?),
        // A channel's posts are not read by receipt here: WhatsApp counts a channel's views its own way.
        "read" | "typing" if channel => Ok(nothing()),
        "read" => {
            here(client).await;
            read(client, v).await
        }
        "typing" => {
            here(client).await;
            let (chat, c) = (jid(v, "chat")?, client.chatstate());
            let went = match v["state"].as_str() {
                Some("recording") => c.send_recording(&chat).await,
                Some("paused") => c.send_paused(&chat).await,
                _ => c.send_composing(&chat).await,
            };
            went.map(|()| nothing()).map_err(failed)
        }
        // Older messages come from the phone, as a history the helper passes on when it arrives.
        "older" => {
            let chat = jid(v, "chat")?;
            client.fetch_message_history(&chat, &text(v, "id"), v["mine"].as_bool().unwrap_or(false), v["at"].as_i64().unwrap_or(0), 50).await.map(|_| nothing()).map_err(failed)
        }
        // The person's own messages are changed or deleted for everyone, and as a group's admin those of others are deleted
        // (the core says so before it asks).
        "edit" | "delete" if channel => post_changed(client, v, until).await,
        "edit" => {
            let m = Addressed::of(v, true)?;
            let mut words = wa::Message::text(text(v, "text").as_str());
            in_context(&mut words, v);
            let edit = whatsapp_rust::EditRequest::new(m.at()?, words);
            acted(client.edit_message(edit).await, breaks, until).await
        }
        "delete" => {
            let m = Addressed::of(v, true)?;
            acted(client.revoke_message(&m.at()?).await, breaks, until).await
        }
        "chat_set" => chat_set(client, v, until).await,
        "favourites" => favourites(client, v).await,
        "group_requests" => group_requests(client, v).await,
        // A group's link: what it leads to, before the person joins; and joining.
        "group_about" => {
            let g = client.groups().get_invite_info(&text(v, "link")).await.map_err(failed)?;
            Ok(json!({ "id": g.id.to_string(), "name": g.subject, "about": g.description, "members": g.participant_count, "asks": g.membership_approval }))
        }
        "group_join" => {
            let went = client.groups().join_with_invite_code(&text(v, "link")).await.map_err(failed)?;
            Ok(json!({ "chat": went.group_jid().to_string(), "waits": matches!(went, whatsapp_rust::JoinGroupResult::PendingApproval(_)) }))
        }
        // One message of a chat whose messages disappear, kept in it for everyone, or no longer.
        "keep" => {
            let m = Addressed::of(v, false)?;
            acted(client.keep_message(&m.at()?, v["stays"] != false).await, breaks, until).await
        }
        other => Err(Fail::Not(format!("the helper does not know \"{other}\""))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_person_is_online_while_they_do_something_and_away_two_minutes_after() {
        let at_it = AtIt::default();
        let (first, was_away) = at_it.sign();
        assert!(was_away, "said once, when they come");
        let (second, was_away) = at_it.sign();
        assert!(!was_away);
        assert!(!at_it.over(first), "they did something since");
        assert!(at_it.over(second));
        assert!(!at_it.over(second), "said once, when they go");
        assert!(at_it.sign().1);
    }

    #[test]
    fn a_card_is_known_by_its_number_and_its_name_stays_a_name() {
        let card = contact(&json!({ "name": "Anning; Mary, \"M\"", "phone": "+447700900123" }));
        assert_eq!(card.display_name.as_deref(), Some("Anning; Mary, \"M\""));
        let vcard = card.vcard.unwrap();
        assert!(vcard.contains("FN:Anning\\; Mary\\, \"M\"\n") && vcard.contains("TEL;type=CELL;waid=447700900123:+447700900123\n"), "{vcard}");
        // A name cannot put a line of its own in the card.
        assert_eq!(contact(&json!({ "name": "Mary\nTEL:+1", "phone": "+447700900123" })).vcard.unwrap().lines().count(), 6);
    }
}
