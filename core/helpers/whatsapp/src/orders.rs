//! What the core asks of the helper, one line each, answered by `{"event":"answer","n":…}` with what came of it
//! (`error` when it did not work). Each order runs on its own, so a long download keeps nothing else waiting.

use std::sync::Arc;

use serde_json::{Value, json};
use whatsapp_rust::download::{DownloadParams, MediaType};
use whatsapp_rust::media::{AudioOptions, DocumentOptions, ImageOptions, VideoOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::upload::UploadOptions;
use whatsapp_rust::wacore_binary::JidExt as _;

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

/// The key of a message, as WhatsApp names one: its chat, whether it is the person's, its id, and in a group
/// who wrote it.
fn key(v: &Value) -> wa::MessageKey {
    let chat = text(v, "chat");
    let group = chat.ends_with("@g.us");
    wa::MessageKey {
        remote_jid: Some(chat),
        from_me: Some(v["mine"].as_bool().unwrap_or(false)),
        id: Some(text(v, "id")),
        participant: if group && !v["mine"].as_bool().unwrap_or(false) { v["from_id"].as_str().map(str::to_string) } else { None },
    }
}

/// The context of a reply: the message it answers, as the core kept it.
fn quote_context(client: &Client, q: &Value) -> Option<Box<wa::ContextInfo>> {
    let quoted = unraw(q["raw"].as_str()?)?;
    let from = if q["mine"].as_bool().unwrap_or(false) { client.pn().map(|p| p.to_string()).unwrap_or_default() } else { text(q, "from_id") };
    Some(Box::new(whatsapp_rust::wacore::proto_helpers::build_quote_context(text(q, "id"), from, &quoted)))
}

/// Sends a message: words, a file with a caption, or a voice message, perhaps in answer to another.
async fn send(client: &Client, v: &Value) -> Result<Value, String> {
    let to = jid(v, "chat")?;
    let words = text(v, "text");
    let quote = if v["quote"].is_object() { quote_context(client, &v["quote"]) } else { None };
    let message = match v["file"].as_object() {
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
                "image" => MediaType::Image,
                "video" | "gif" => MediaType::Video,
                "voice" | "audio" => MediaType::Audio,
                _ => MediaType::Document,
            };
            let upload = client.upload(data, media_type, UploadOptions::default()).await.map_err(|e| format!("it could not be uploaded ({e})"))?;
            let mut m = match kind {
                "image" => whatsapp_rust::media::image_message(upload, ImageOptions { caption, mimetype: mime, jpeg_thumbnail: thumb, context_info: quote.clone() }),
                "video" | "gif" => whatsapp_rust::media::video_message(
                    upload,
                    VideoOptions { caption, mimetype: mime, jpeg_thumbnail: thumb, duration_seconds: seconds, gif_playback: Some(kind == "gif"), context_info: quote.clone() },
                ),
                "voice" | "audio" => whatsapp_rust::media::audio_message(
                    upload,
                    AudioOptions {
                        mimetype: mime,
                        duration_seconds: seconds,
                        ptt: Some(kind == "voice"),
                        waveform: f.get("waveform").and_then(Value::as_str).and_then(unb64),
                        context_info: quote.clone(),
                    },
                ),
                _ => whatsapp_rust::media::document_message(
                    upload,
                    DocumentOptions {
                        mimetype: mime,
                        file_name: f.get("name").and_then(Value::as_str).map(str::to_string),
                        title: f.get("name").and_then(Value::as_str).map(str::to_string),
                        caption,
                        page_count: None,
                        jpeg_thumbnail: thumb,
                        context_info: quote.clone(),
                    },
                ),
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
    };
    let described = describe(&message);
    let sent = client.send_message(to.clone(), message).await.map_err(|e| e.to_string())?;
    let mut line = json!({ "chat": to.to_string(), "id": sent.message_id.to_string(), "from_id": client.pn().map(|p| p.to_string()).unwrap_or_default(), "from_name": client.push_name(), "mine": true, "at": now_ms(), "state": "sent" });
    for (k, val) in described.as_object().into_iter().flatten() {
        line[k] = val.clone();
    }
    Ok(json!({ "line": line }))
}

/// The file of a message, written where the core says. Media older than WhatsApp keeps is asked of the phone
/// again (a re-upload), as WhatsApp's own apps do.
async fn download(client: &Client, v: &Value) -> Result<Value, String> {
    let message = unraw(v["raw"].as_str().unwrap_or_default()).ok_or("the message could not be read")?;
    let path = text(v, "path");
    let m = message.get_base_message();
    let (params, media_key) = if let Some(x) = m.image_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Image), x.media_key.clone())
    } else if let Some(x) = m.video_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Video), x.media_key.clone())
    } else if let Some(x) = m.audio_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Audio), x.media_key.clone())
    } else if let Some(x) = m.document_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Document), x.media_key.clone())
    } else if let Some(x) = m.sticker_message.as_option() {
        (params_of(x.direct_path.clone(), &x.media_key, &x.file_sha256, &x.file_enc_sha256, x.file_length, MediaType::Sticker), x.media_key.clone())
    } else {
        return Err("this message carries no file".into());
    };
    let mut params = params.ok_or("WhatsApp gave no way to fetch this file")?;
    let bytes = match client.download_from_params(&params).await {
        Ok(b) => b,
        Err(first) => {
            // Gone from WhatsApp's servers: the phone is asked to put it back, and it is fetched again.
            let chat = jid(v, "chat")?;
            let sender = if v["from_id"].as_str().is_some_and(|s| !s.is_empty()) && text(v, "chat").ends_with("@g.us") { jid(v, "from_id").ok() } else { None };
            let key = media_key.ok_or(format!("it could not be fetched ({first})"))?;
            let id = text(v, "id");
            let req = whatsapp_rust::MediaReuploadRequest { msg_id: &id, chat_jid: &chat, media_key: &key, is_from_me: v["mine"].as_bool().unwrap_or(false), participant: sender.as_ref() };
            match client.media_reupload().request(&req).await {
                Ok(whatsapp_rust::MediaRetryResult::Success { direct_path }) => {
                    params.direct_path = direct_path;
                    client.download_from_params(&params).await.map_err(|e| format!("it could not be fetched even after the phone put it back ({e})"))?
                }
                Ok(_) => return Err("WhatsApp no longer has this file, and the phone could not put it back (it may have been deleted there).".into()),
                Err(e) => return Err(format!("it could not be fetched ({first}), and the phone did not put it back ({e})")),
            }
        }
    };
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&path, &bytes).map_err(|e| format!("it could not be kept ({e})"))?;
    Ok(json!({ "size": bytes.len() }))
}

fn params_of(direct_path: Option<String>, key: &Option<Vec<u8>>, sha: &Option<Vec<u8>>, enc: &Option<Vec<u8>>, length: Option<u64>, kind: MediaType) -> Option<DownloadParams> {
    Some(DownloadParams::encrypted(direct_path?, key.as_ref()?, sha.as_ref()?, enc.as_ref()?, length.unwrap_or(0), kind))
}

/// Where someone's (or a group's) picture is, to fetch; none when they have none or show it to nobody.
async fn picture(client: &Client, v: &Value) -> Result<Value, String> {
    let who = jid(v, "id")?;
    let preview = v["full"] != true;
    match client.contacts().get_profile_picture(&who, preview).await {
        Ok(Some(p)) => Ok(json!({ "url": p.url, "picture": p.id })),
        Ok(None) => Ok(json!({ "url": null })),
        Err(e) => Err(e.to_string()),
    }
}

/// A group's name, its description and its members, or someone's about text.
async fn info(client: &Client, v: &Value) -> Result<Value, String> {
    let who = jid(v, "id")?;
    if who.is_group() {
        let g = client.groups().get_metadata(&who).await.map_err(|e| e.to_string())?;
        let members: Vec<Value> = g
            .participants
            .iter()
            .map(|p| json!({ "id": p.jid.to_string(), "phone": p.phone_number.as_ref().map(|j| j.to_string()), "lid": p.lid.as_ref().map(|j| j.to_string()), "admin": format!("{:?}", p.participant_type) != "Member" }))
            .collect();
        return Ok(json!({ "name": g.subject, "about": g.description, "members": members }));
    }
    let users = client.contacts().get_user_info(std::slice::from_ref(&who)).await.map_err(|e| e.to_string())?;
    let u = users.values().next();
    Ok(json!({ "about": u.and_then(|u| u.status.clone()), "business": u.is_some_and(|u| u.is_business), "phone": who.is_pn().then(|| format!("+{}", who.user)) }))
}

pub async fn handle(client: Arc<Client>, v: Value) {
    let n = v["n"].clone();
    let went: Result<Value, String> = match v["do"].as_str().unwrap_or_default() {
        "send" => send(&client, &v).await,
        "download" => download(&client, &v).await,
        "picture" => picture(&client, &v).await,
        "info" => info(&client, &v).await,
        "react" => match jid(&v, "chat") {
            Ok(chat) => client.send_reaction(chat, key(&v), &text(&v, "emoji")).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        // Read receipts to the people who wrote, and the chat read on the person's other devices.
        "read" => match jid(&v, "chat") {
            Ok(chat) => {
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
                        problem = Some(e.to_string());
                    }
                }
                let _ = client.chat_actions().mark_chat_as_read(&chat, true, None).await;
                problem.map_or(Ok(json!({})), Err)
            }
            Err(e) => Err(e),
        },
        "typing" => match jid(&v, "chat") {
            Ok(chat) => {
                let c = client.chatstate();
                match v["state"].as_str() {
                    Some("recording") => c.send_recording(&chat).await,
                    Some("paused") => c.send_paused(&chat).await,
                    _ => c.send_composing(&chat).await,
                }
                .map(|_| json!({}))
                .map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        // Older messages come from the phone, as a history the helper passes on when it arrives.
        "older" => match jid(&v, "chat") {
            Ok(chat) => {
                client.fetch_message_history(&chat, &text(&v, "id"), v["mine"].as_bool().unwrap_or(false), v["at"].as_i64().unwrap_or(0), 50).await.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        "edit" => match jid(&v, "chat") {
            Ok(chat) => client.edit_message(chat, text(&v, "id"), wa::Message::text(text(&v, "text").as_str())).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "delete" => match jid(&v, "chat") {
            Ok(chat) => client.revoke_message(chat, text(&v, "id"), whatsapp_rust::send::RevokeType::Sender).await.map(|_| json!({})).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        "chat_set" => match jid(&v, "chat") {
            Ok(chat) => {
                let a = client.chat_actions();
                let mut went = Ok(());
                if let Some(p) = v["pinned"].as_bool() {
                    went = if p { a.pin_chat(&chat).await } else { a.unpin_chat(&chat).await };
                }
                if let Some(x) = v["archived"].as_bool() {
                    went = went.and(if x { a.archive_chat(&chat, None).await } else { a.unarchive_chat(&chat, None).await });
                }
                if let Some(m) = v["muted"].as_bool() {
                    went = went.and(if m { a.mute_chat(&chat).await } else { a.unmute_chat(&chat).await });
                }
                went.map(|_| json!({})).map_err(|e| e.to_string())
            }
            Err(e) => Err(e),
        },
        other => Err(format!("the helper does not know \"{other}\"")),
    };
    match went {
        Ok(mut answer) => {
            answer["event"] = json!("answer");
            answer["n"] = n;
            say(answer)
        }
        Err(e) => say(json!({ "event": "answer", "n": n, "error": e })),
    }
}
