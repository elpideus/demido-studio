//! Telegram in full (DECISIONS G27): what Telegram's own apps do, through `grammers`, answering the same orders
//! WhatsApp's helper answers (`linked/whatsapp.rs`), so the window and the models use one way for both.
//!
//! A message is read with what it carries (photos, videos, GIFs, voice messages with their waveform, audio,
//! documents, stickers, places, contacts, polls), what it answers, its reactions, and whether it was edited or
//! forwarded; the person's own say whether they were read. Its file is fetched again by its chat and its id, when
//! it is asked for. What is done for the person: words, replies, photos, videos and files with a caption, voice
//! messages, reactions, editing, deleting for everyone, marking a chat read, typing and recording, pinning,
//! archiving and muting a chat, a chat's older messages, a group's members, someone's about text and picture.

use std::collections::HashMap;
use std::time::Duration;

use grammers_client::Client;
use grammers_client::media::{Attribute, Media};
use grammers_client::message::InputMessage;
use grammers_client::peer::Peer;
use grammers_client::tl;
use grammers_session::types::{PeerId, PeerRef};
use serde_json::{Value, json};

use super::{Heard, Line, NewChat};
use crate::{Error, Result};

pub fn chat_id(peer: PeerId) -> String {
    peer.bot_api_dialog_id_unchecked().to_string()
}

fn net(e: impl std::fmt::Display) -> Error {
    Error::Net(format!("Telegram said no ({e})."))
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
fn waveform_out(packed: &[u8]) -> Vec<u8> {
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
fn waveform_in(values: &[u8]) -> Vec<u8> {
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

/// What a Telegram message carries, as the window shows it.
fn media_of(m: &grammers_client::message::Message) -> Option<Value> {
    match m.media()? {
        Media::Photo(p) => Some(json!({ "kind": "image", "mime": "image/jpeg", "size": p.size() })),
        Media::Sticker(s) => {
            let d = &s.document;
            Some(json!({ "kind": "sticker", "mime": d.mime_type(), "size": d.size(), "emoji": s.emoji(), "animated": s.is_animated() }))
        }
        Media::Document(d) => {
            let raw: Option<&tl::types::Document> = match &d.raw.document {
                Some(tl::enums::Document::Document(doc)) => Some(doc),
                _ => None,
            };
            let attrs: Vec<&tl::enums::DocumentAttribute> = raw.map(|r| r.attributes.iter().collect()).unwrap_or_default();
            let mime = d.mime_type().unwrap_or_default().to_string();
            let (w, h) = d.resolution().unzip();
            let seconds = d.duration().map(|s| s.round() as u64);
            for a in &attrs {
                if let tl::enums::DocumentAttribute::Audio(audio) = a {
                    if audio.voice {
                        return Some(json!({ "kind": "voice", "mime": mime, "size": d.size(), "seconds": audio.duration, "waveform": audio.waveform.as_deref().map(|w| b64(&waveform_out(w))) }));
                    }
                    return Some(
                        json!({ "kind": "audio", "mime": mime, "size": d.size(), "seconds": audio.duration, "name": d.name().filter(|n| !n.is_empty()).map(str::to_string).or(audio.title.clone()) }),
                    );
                }
            }
            let gif = attrs.iter().any(|a| matches!(a, tl::enums::DocumentAttribute::Animated));
            if gif || mime.starts_with("video/") {
                return Some(json!({ "kind": if gif { "gif" } else { "video" }, "mime": mime, "size": d.size(), "seconds": seconds, "width": w, "height": h }));
            }
            if mime.starts_with("image/") && !mime.contains("svg") {
                return Some(json!({ "kind": "image", "mime": mime, "size": d.size(), "width": w, "height": h, "name": d.name() }));
            }
            Some(json!({ "kind": "document", "mime": mime, "size": d.size(), "name": d.name().filter(|n| !n.is_empty()).unwrap_or("file") }))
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

/// The words of a poll or a die, which carry none of their own.
fn words_of(m: &grammers_client::message::Message) -> String {
    let text = m.text().to_string();
    match m.media() {
        Some(Media::Poll(p)) => {
            let question = match p.question() {
                tl::enums::TextWithEntities::Entities(t) => t.text.clone(),
            };
            let answers: Vec<String> = p
                .iter_answers()
                .map(|a| match a {
                    tl::enums::PollAnswer::Answer(a) => match &a.text {
                        tl::enums::TextWithEntities::Entities(t) => format!("• {}", t.text),
                    },
                    _ => String::new(),
                })
                .collect();
            format!("📊 {question}\n{}", answers.join("\n"))
        }
        Some(Media::Dice(d)) => format!("{} {}", d.emoji(), d.value()),
        _ => text,
    }
}

/// A message's reactions: who reacted with what, where Telegram says who; otherwise each emoji with its count.
fn reactions_of(reactions: Option<&tl::enums::MessageReactions>, me: &str) -> Vec<Value> {
    let Some(tl::enums::MessageReactions::Reactions(r)) = reactions else { return Vec::new() };
    let emoji = |x: &tl::enums::Reaction| match x {
        tl::enums::Reaction::Emoji(e) => Some(e.emoticon.clone()),
        _ => None,
    };
    let mut out = Vec::new();
    if let Some(recent) = &r.recent_reactions {
        for tl::enums::MessagePeerReaction::Reaction(p) in recent {
            if let Some(e) = emoji(&p.reaction) {
                let who = chat_id(PeerId::from(p.peer_id.clone()));
                out.push(json!({ "from_id": who, "mine": p.my || who == me, "emoji": e }));
            }
        }
    }
    if out.is_empty() {
        for tl::enums::ReactionCount::Count(c) in &r.results {
            if let Some(e) = emoji(&c.reaction) {
                for i in 0..c.count.max(1) {
                    out.push(json!({ "from_id": format!("someone-{i}"), "mine": i == 0 && c.chosen_order.is_some(), "emoji": e }));
                }
            }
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
    let tl::enums::Message::Message(raw) = &m.raw else {
        return Line { chat: chat_id(m.peer_id()), id: m.id().to_string(), from_id, from_name, mine, at: m.date().as_millisecond(), ..Line::default() };
    };
    Line {
        chat: chat_id(m.peer_id()),
        id: m.id().to_string(),
        from_id,
        from_name,
        mine,
        text: words_of(m),
        at: m.date().as_millisecond(),
        media: media_of(m),
        quote: m.reply_to_message_id().map(|id| json!({ "id": id.to_string() })),
        reactions: reactions_of(raw.reactions.as_ref(), me),
        edited: raw.edit_date.is_some() && !raw.edit_hide,
        forwarded: raw.fwd_from.is_some(),
        state: mine.then(|| if m.id() <= read_up_to { "read" } else { "sent" }.to_string()),
        ..Line::default()
    }
}

/// What Demido knows of the account's chats at Telegram: how to reach each, and how far its own were read.
#[derive(Default)]
pub struct Known {
    pub peers: HashMap<String, PeerRef>,
    pub whole: HashMap<String, Peer>,
    pub read_out: HashMap<String, i32>,
}

impl Known {
    fn peer(&self, chat: &str) -> Result<PeerRef> {
        self.peers.get(chat).copied().ok_or_else(|| Error::Invalid("Demido does not know this chat at Telegram yet.".into()))
    }
}

/// A chat as a dialog says it: its name, its kind, unread, pinned, archived, muted.
pub fn chat_of_dialog(dialog: &grammers_client::peer::Dialog, known: &mut Known) -> NewChat {
    let peer = dialog.peer();
    let mut chat = super::telegram::chat_of(peer);
    if let tl::enums::Dialog::Dialog(d) = &dialog.raw {
        chat.unread = Some(i64::from(d.unread_count));
        chat.pinned = Some(d.pinned);
        chat.archived = Some(d.folder_id == Some(1));
        let tl::enums::PeerNotifySettings::Settings(n) = &d.notify_settings;
        let until = n.mute_until.unwrap_or(0);
        chat.muted_until = Some(if until > 0 && i64::from(until) * 1000 > crate::now_ms() { if until >= i32::MAX - 1 { -1 } else { i64::from(until) * 1000 } } else { 0 });
        known.read_out.insert(chat.id.clone(), d.read_outbox_max_id);
    }
    known.peers.insert(chat.id.clone(), dialog.peer_ref());
    known.whole.insert(chat.id.clone(), peer.clone());
    chat
}

/// A raw update as what the store hears: receipts, reactions, typing, chats read elsewhere, pinned, archived, muted.
pub fn heard_raw(raw: &tl::enums::Update, known: &mut Known, me: &str) -> Vec<Heard> {
    use tl::enums::Update as U;
    let typing = |action: &tl::enums::SendMessageAction| match action {
        tl::enums::SendMessageAction::SendMessageTypingAction => "typing",
        tl::enums::SendMessageAction::SendMessageRecordAudioAction => "recording",
        tl::enums::SendMessageAction::SendMessageCancelAction => "paused",
        _ => "typing",
    };
    match raw {
        U::ReadHistoryOutbox(u) => {
            let chat = chat_id(PeerId::from(u.peer.clone()));
            known.read_out.insert(chat.clone(), u.max_id);
            vec![Heard::ReadUpTo { chat, upto: i64::from(u.max_id) }]
        }
        U::ReadChannelOutbox(u) => {
            let chat = chat_id(PeerId::channel_unchecked(u.channel_id));
            known.read_out.insert(chat.clone(), u.max_id);
            vec![Heard::ReadUpTo { chat, upto: i64::from(u.max_id) }]
        }
        U::ReadHistoryInbox(u) if u.still_unread_count == 0 => vec![Heard::ReadElsewhere { chat: chat_id(PeerId::from(u.peer.clone())) }],
        U::ReadChannelInbox(u) if u.still_unread_count == 0 => vec![Heard::ReadElsewhere { chat: chat_id(PeerId::channel_unchecked(u.channel_id)) }],
        U::UserTyping(u) => {
            let who = chat_id(PeerId::user_unchecked(u.user_id));
            vec![Heard::Typing { chat: who.clone(), from_id: who, state: typing(&u.action).into() }]
        }
        U::ChatUserTyping(u) => vec![Heard::Typing { chat: chat_id(PeerId::chat_unchecked(u.chat_id)), from_id: chat_id(PeerId::from(u.from_id.clone())), state: typing(&u.action).into() }],
        U::ChannelUserTyping(u) => vec![Heard::Typing { chat: chat_id(PeerId::channel_unchecked(u.channel_id)), from_id: chat_id(PeerId::from(u.from_id.clone())), state: typing(&u.action).into() }],
        U::MessageReactions(u) => {
            let chat = chat_id(PeerId::from(u.peer.clone()));
            vec![Heard::Reactions { chat, id: u.msg_id.to_string(), reactions: reactions_of(Some(&u.reactions), me) }]
        }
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
                let until = n.mute_until.unwrap_or(0);
                let muted = if until > 0 && i64::from(until) * 1000 > crate::now_ms() { if until >= i32::MAX - 1 { -1 } else { i64::from(until) * 1000 } } else { 0 };
                vec![Heard::Chats(vec![NewChat { id: chat_id(PeerId::from(p.peer.clone())), muted_until: Some(muted), ..NewChat::default() }])]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn input_peer(p: PeerRef) -> tl::enums::InputPeer {
    p.into()
}

/// Does what the window or a model asks, as WhatsApp's helper does; answers as it does.
pub async fn ask(client: &Client, known: &mut Known, me: &str, what: &Value) -> Result<Value> {
    let chat = text(what, "chat");
    match what["do"].as_str().unwrap_or_default() {
        "send" => {
            let peer = known.peer(&chat)?;
            let mut message = InputMessage::new().text(text(what, "text"));
            if let Some(q) = what["quote"]["id"].as_str().and_then(|q| q.parse::<i32>().ok()) {
                message = message.reply_to(Some(q));
            }
            if let Some(f) = what["file"].as_object() {
                let path = f.get("path").and_then(Value::as_str).ok_or_else(|| Error::Invalid("no file".into()))?;
                let uploaded = client.upload_file(path).await.map_err(|e| Error::Net(format!("The file could not be uploaded ({e}).")))?;
                let kind = f.get("kind").and_then(Value::as_str).unwrap_or("document");
                let mime = f.get("mime").and_then(Value::as_str).unwrap_or("application/octet-stream");
                let seconds = Duration::from_secs(f.get("seconds").and_then(Value::as_u64).unwrap_or(0));
                message = match kind {
                    "image" => message.photo(uploaded),
                    "voice" => {
                        let wave = f.get("waveform").and_then(Value::as_str).and_then(unb64).map(|w| waveform_in(&w));
                        message.document(uploaded).mime_type("audio/ogg").attribute(Attribute::Voice { duration: seconds, waveform: wave })
                    }
                    "video" | "gif" => {
                        let (w, h) = (f.get("width").and_then(Value::as_i64).unwrap_or(0) as i32, f.get("height").and_then(Value::as_i64).unwrap_or(0) as i32);
                        message.document(uploaded).mime_type(mime).attribute(Attribute::Video { round_message: false, supports_streaming: true, duration: seconds, w, h })
                    }
                    "audio" => message.document(uploaded).mime_type(mime).attribute(Attribute::Audio { duration: seconds, title: None, performer: None }),
                    _ => message.document(uploaded).mime_type(mime).attribute(Attribute::FileName(f.get("name").and_then(Value::as_str).unwrap_or("file").to_string())),
                };
            }
            let sent = client.send_message(peer, message).await.map_err(net)?;
            let line = line_of(&sent, me, 0);
            Ok(json!({ "line": super::more::line_json(&line) }))
        }
        "download" => {
            let peer = known.peer(&chat)?;
            let id: i32 = text(what, "id").parse().map_err(|_| Error::Invalid("no such message".into()))?;
            let found = client.get_messages_by_id(peer, &[id]).await.map_err(net)?;
            let m = found.into_iter().flatten().next().ok_or_else(|| Error::NotFound("Telegram has no such message any more.".into()))?;
            let media = m.media().ok_or_else(|| Error::NotFound("This message carries no file.".into()))?;
            let path = text(what, "path");
            client.download_media(&media, &path).await.map_err(net)?;
            Ok(json!({}))
        }
        "picture" => {
            let who = text(what, "id");
            let Some(peer) = known.whole.get(&who).cloned() else { return Ok(json!({ "url": null })) };
            match peer.photo(false).await.map_err(net)? {
                Some(photo) => {
                    client.download_media(&photo, text(what, "path")).await.map_err(net)?;
                    Ok(json!({ "saved": true }))
                }
                None => Ok(json!({ "url": null })),
            }
        }
        "react" => {
            let peer = known.peer(&chat)?;
            let id: i32 = text(what, "id").parse().map_err(|_| Error::Invalid("no such message".into()))?;
            let emoji = text(what, "emoji");
            if emoji.is_empty() {
                client.send_reactions(peer, id, grammers_client::message::InputReactions::remove()).await.map_err(net)?;
            } else {
                client.send_reactions(peer, id, emoji.as_str()).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        "read" => {
            client.mark_as_read(known.peer(&chat)?).await.map_err(net)?;
            Ok(json!({}))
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
        "older" => {
            let peer = known.peer(&chat)?;
            let before: i32 = text(what, "id").parse().unwrap_or(0);
            let mut messages = client.iter_messages(peer).offset_id(before).limit(50);
            let up_to = known.read_out.get(&chat).copied().unwrap_or(0);
            let mut lines = Vec::new();
            while let Some(m) = messages.next().await.map_err(net)? {
                lines.push(super::more::line_json(&line_of(&m, me, up_to)));
            }
            lines.reverse();
            Ok(json!({ "lines": lines }))
        }
        "edit" => {
            let id: i32 = text(what, "id").parse().map_err(|_| Error::Invalid("no such message".into()))?;
            client.edit_message(known.peer(&chat)?, id, InputMessage::new().text(text(what, "text"))).await.map_err(net)?;
            Ok(json!({}))
        }
        "delete" => {
            let id: i32 = text(what, "id").parse().map_err(|_| Error::Invalid("no such message".into()))?;
            client.delete_messages(known.peer(&chat)?, &[id]).await.map_err(net)?;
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
            if let Some(muted) = what["muted"].as_bool() {
                let settings = tl::types::InputPeerNotifySettings {
                    show_previews: None,
                    silent: None,
                    mute_until: Some(if muted { i32::MAX } else { 0 }),
                    sound: None,
                    stories_muted: None,
                    stories_hide_sender: None,
                    stories_sound: None,
                };
                client.invoke(&tl::functions::account::UpdateNotifySettings { peer: tl::types::InputNotifyPeer { peer }.into(), settings: settings.into() }).await.map_err(net)?;
            }
            Ok(json!({}))
        }
        "info" => {
            let who = text(what, "id");
            let peer = known.whole.get(&who).cloned();
            match peer {
                Some(Peer::User(u)) => {
                    let full = client.invoke(&tl::functions::users::GetFullUser { id: known.peer(&who)?.into() }).await.map_err(net)?;
                    let tl::enums::users::UserFull::Full(f) = full;
                    let tl::enums::UserFull::Full(f) = f.full_user;
                    Ok(json!({ "about": f.about, "phone": u.phone().map(|p| format!("+{p}")), "username": u.username().map(|n| format!("@{n}")) }))
                }
                Some(group) => {
                    let mut members = Vec::new();
                    let mut them = client.iter_participants(known.peer(&who)?);
                    while let Some(p) = them.next().await.map_err(net)? {
                        let id = chat_id(p.user.id());
                        known.whole.insert(id.clone(), Peer::User(p.user.clone()));
                        if let Ok(Some(r)) = Peer::User(p.user.clone()).to_ref().await {
                            known.peers.insert(id.clone(), r);
                        }
                        let admin = !matches!(p.role, grammers_client::peer::Role::User { .. });
                        members.push(json!({ "id": id, "name": p.user.full_name(), "admin": admin }));
                        if members.len() >= 500 {
                            break;
                        }
                    }
                    Ok(json!({ "name": group.name(), "members": members }))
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
    fn a_waveform_goes_in_and_out_of_telegrams_five_bits() {
        let values = [0u8, 100, 50, 25, 75, 100, 0, 10];
        let packed = waveform_in(&values);
        assert_eq!(packed.len(), 5);
        let back = waveform_out(&packed);
        for (a, b) in values.iter().zip(back.iter()) {
            assert!(a.abs_diff(*b) <= 4, "{a} became {b}");
        }
    }
}
