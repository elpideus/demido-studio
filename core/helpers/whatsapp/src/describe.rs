//! A WhatsApp message as the core keeps it: its words, what it carries (a picture, a video, a voice message, a
//! file, a sticker, a place, a contact, a poll), the message it answers, and the message itself, encoded, so that
//! the core can give it back to fetch its file, to answer it or to react to it.

use base64::Engine;
use serde_json::{Value, json};
use whatsapp_rust::prelude::*;

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

/// The message, encoded, as the core keeps it.
pub fn raw(m: &wa::Message) -> String {
    b64(&m.get_base_message().encode_to_vec())
}

/// A favourite sticker as WhatsApp syncs it from the person's devices (whatsapp-rust 0.9), made a sticker message:
/// the core keeps it, and Demido's download and sending again take it as they take one seen in a chat.
pub fn faved(u: &whatsapp_rust::wacore::types::events::FavoriteStickerUpdate) -> Value {
    let a = &u.action;
    let mut st = wa::message::StickerMessage::default();
    st.url = a.url.clone();
    st.file_sha256 = unb64(&u.filehash);
    st.file_enc_sha256 = a.file_enc_sha256.clone();
    st.media_key = a.media_key.clone();
    st.mimetype = a.mimetype.clone();
    st.height = a.height;
    st.width = a.width;
    st.direct_path = a.direct_path.clone();
    st.file_length = a.file_length;
    st.is_lottie = a.is_lottie;
    st.is_avatar = a.is_avatar_sticker;
    let mut m = wa::Message::default();
    m.sticker_message = whatsapp_rust::protobuf::MessageField::some(st);
    json!({
        "event": "sticker_faved", "hash": u.filehash, "on": a.is_favorite == Some(true), "raw": raw(&m),
        "width": a.width, "height": a.height, "lottie": a.is_lottie == Some(true), "at": u.timestamp.as_millis(),
    })
}

/// A message the core gave back.
pub fn unraw(text: &str) -> Option<wa::Message> {
    wa::Message::decode_from_slice(&unb64(text)?).ok()
}

fn some_b64(bytes: &Option<Vec<u8>>) -> Value {
    bytes.as_ref().filter(|b| !b.is_empty()).map_or(Value::Null, |b| Value::String(b64(b)))
}

/// What a message carries, and its own words when it has a caption.
fn media(m: &wa::Message) -> Option<Value> {
    if let Some(i) = m.image_message.as_option() {
        return Some(json!({ "kind": "image", "mime": i.mimetype, "size": i.file_length, "width": i.width, "height": i.height, "thumb": some_b64(&i.jpeg_thumbnail) }));
    }
    if let Some(v) = m.video_message.as_option() {
        let kind = if v.gif_playback.unwrap_or(false) { "gif" } else { "video" };
        return Some(json!({ "kind": kind, "mime": v.mimetype, "size": v.file_length, "seconds": v.seconds, "width": v.width, "height": v.height, "thumb": some_b64(&v.jpeg_thumbnail) }));
    }
    // A round video, as WhatsApp records one in a chat.
    if let Some(v) = m.ptv_message.as_option() {
        return Some(
            json!({ "kind": "video", "round": true, "mime": v.mimetype, "size": v.file_length, "seconds": v.seconds, "width": v.width, "height": v.height, "thumb": some_b64(&v.jpeg_thumbnail) }),
        );
    }
    if let Some(a) = m.audio_message.as_option() {
        let kind = if a.ptt.unwrap_or(false) { "voice" } else { "audio" };
        return Some(json!({ "kind": kind, "mime": a.mimetype, "size": a.file_length, "seconds": a.seconds, "waveform": some_b64(&a.waveform) }));
    }
    if let Some(d) = m.document_message.as_option() {
        let name = d.file_name.clone().or_else(|| d.title.clone()).unwrap_or_else(|| "file".into());
        return Some(json!({ "kind": "document", "mime": d.mimetype, "size": d.file_length, "name": name, "pages": d.page_count, "thumb": some_b64(&d.jpeg_thumbnail) }));
    }
    if let Some(s) = m.sticker_message.as_option() {
        return Some(
            json!({ "kind": "sticker", "mime": s.mimetype, "size": s.file_length, "width": s.width, "height": s.height, "animated": s.is_animated, "format": "webp", "sha": some_b64(&s.file_sha256) }),
        );
    }
    if let Some(p) = m.poll_creation_message.as_option().or(m.poll_creation_message_v2.as_option()).or(m.poll_creation_message_v3.as_option()) {
        let answers: Vec<Value> = p.options.iter().filter_map(|o| o.option_name.clone()).map(|o| json!({ "text": o, "voters": 0 })).collect();
        return Some(json!({ "kind": "poll", "question": p.name, "answers": answers, "multiple": p.selectable_options_count.unwrap_or(0) != 1, "total": 0 }));
    }
    if let Some(l) = m.location_message.as_option() {
        return Some(json!({ "kind": "location", "lat": l.degrees_latitude, "lng": l.degrees_longitude, "name": l.name, "address": l.address }));
    }
    if let Some(l) = m.live_location_message.as_option() {
        return Some(json!({ "kind": "location", "lat": l.degrees_latitude, "lng": l.degrees_longitude, "live": true }));
    }
    if let Some(c) = m.contact_message.as_option() {
        return Some(json!({ "kind": "contact", "name": c.display_name, "vcard": c.vcard }));
    }
    None
}

/// The words of a message: its text, a caption, or what it is.
fn words(m: &wa::Message) -> String {
    if let Some(t) = m.text_content().filter(|t| !t.is_empty()) {
        return t.to_string();
    }
    if let Some(c) = m.get_caption().filter(|c| !c.is_empty()) {
        return c.to_string();
    }
    if let Some(l) = m.location_message.as_option() {
        return [l.name.clone(), l.address.clone()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    }
    if let Some(c) = m.contact_message.as_option() {
        return c.display_name.clone().unwrap_or_default();
    }
    String::new()
}

/// The context of a message: what it answers, and whether it was forwarded.
fn context(m: &wa::Message) -> Option<&wa::ContextInfo> {
    m.extended_text_message
        .as_option()
        .and_then(|x| x.context_info.as_option())
        .or_else(|| m.image_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.video_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.ptv_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.audio_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.document_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.sticker_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.location_message.as_option().and_then(|x| x.context_info.as_option()))
        .or_else(|| m.contact_message.as_option().and_then(|x| x.context_info.as_option()))
}

/// What the core keeps of a message (beside who, where and when): words, what it carries, what it answers.
pub fn describe(message: &wa::Message) -> Value {
    let m = message.get_base_message();
    let mut out = json!({ "text": words(m), "raw": raw(m), "forwarded": m.is_forwarded() });
    if m.is_view_once() || message.is_view_once() {
        out["text"] = json!("View once: open it on your phone.");
        // Nor what it is fetched, and could be passed on, by.
        out["raw"] = Value::Null;
        out["view_once"] = json!(true);
        return out;
    }
    if let Some(media) = media(m) {
        out["media"] = media;
    }
    // A link's preview, and who is mentioned: what the message holds beside its words.
    let mut extra = json!({});
    if let Some(x) = m.extended_text_message.as_option() {
        let url = x.matched_text.clone().filter(|u| u.starts_with("http"));
        if let Some(url) = url.filter(|_| x.title.as_deref().is_some_and(|t| !t.is_empty()) || x.description.as_deref().is_some_and(|d| !d.is_empty())) {
            extra["link"] = json!({ "url": url, "title": x.title, "description": x.description, "thumb": some_b64(&x.jpeg_thumbnail) });
        }
    }
    // A text status: its colour and its font.
    if let Some(x) = m.extended_text_message.as_option()
        && let Some(bg) = x.background_argb
    {
        extra["background"] = json!(bg);
        extra["font"] = json!(x.font.map(|f| f as i32));
    }
    if let Some(c) = context(m).filter(|c| !c.mentioned_jid.is_empty()) {
        extra["mentions"] = json!(c.mentioned_jid);
    }
    // Everyone in the group is named (`@all`), which is no one's id.
    if context(m).is_some_and(|c| c.non_jid_mentions.unwrap_or(0) > 0) {
        extra["everyone"] = json!(true);
    }
    if extra.as_object().is_some_and(|o| !o.is_empty()) {
        out["extra"] = extra;
    }
    // How long it stays before it disappears, in seconds.
    if let Some(lasts) = context(m).and_then(|c| c.expiration).filter(|s| *s > 0) {
        out["lasts"] = json!(lasts);
    }
    if let Some(c) = context(m)
        && let Some(id) = c.stanza_id.clone().filter(|i| !i.is_empty())
    {
        let quoted = c.quoted_message.as_option();
        let text = quoted.map(|q| {
            let w = words(q.get_base_message());
            if !w.is_empty() { w } else { media(q.get_base_message()).and_then(|v| v["kind"].as_str().map(str::to_string)).map(|k| format!("[{k}]")).unwrap_or_default() }
        });
        out["quote"] = json!({ "id": id, "from_id": c.participant, "text": text.unwrap_or_default() });
    }
    out
}

/// The context a message is given, whatever it carries: whom it names is said there, and how long it stays.
pub fn context_of(m: &mut wa::Message) -> Option<&mut wa::ContextInfo> {
    use whatsapp_rust::protobuf::MessageField;
    // Bare words have no context: they become the words that have one.
    if let Some(words) = m.conversation.take() {
        let mut text = wa::message::ExtendedTextMessage::default();
        text.text = Some(words);
        m.extended_text_message = MessageField::some(text);
    }
    macro_rules! first_of {
        ($($kind:ident),+) => {
            $(if m.$kind.is_set() {
                return m.$kind.as_option_mut().map(|x| x.context_info.get_or_insert_default());
            })+
        };
    }
    first_of!(extended_text_message, image_message, video_message, audio_message, document_message, sticker_message, location_message, contact_message);
    None
}

/// Whether a message is one to show: it has words, or carries something.
pub fn shown(d: &Value) -> bool {
    d["text"].as_str().is_some_and(|t| !t.is_empty()) || !d["media"].is_null()
}
