//! What the person does in a chat app beyond writing (DECISIONS G30), as WhatsApp's and Telegram's own apps let
//! them: forward, pin, star and delete messages for themselves; vote in polls and press a bot's buttons; mark a
//! chat unread, clear or delete it; block someone; start a chat with a number or a username; their folders and
//! contacts; their stickers and GIFs; who is online. Each goes to the service, and what it changed is kept.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::OptionalExtension as _;
use serde_json::{Value, json};
use sha2::Digest as _;

use super::sends::Sending;
use super::{Chat, Faved, Heard, Line, Linked, NewChat};
use crate::{Error, Result};

/// A thumbnail to serve: its kept file, or the tiny one a message carries while it is not here.
pub enum Thumb {
    Kept(PathBuf),
    Tiny(Vec<u8>),
}

impl Linked {
    /// The service, where it is one of the two that have all of this: Discord has no stars, folders or deleting for oneself.
    fn full_service(&self, id: &str) -> Result<String> {
        let service = self.get(id)?.service;
        match service.as_str() {
            "whatsapp" | "telegram" => Ok(service),
            _ => Err(Error::Invalid("Discord does not have this.".into())),
        }
    }

    /// A message's thumbnail as its bubble shows it: Telegram's, fetched once and kept. WhatsApp's are in the
    /// message itself. Telegram is often slow to give one ("-503 Timeout"): it is then fetched behind, patiently,
    /// and the tiny one the message carries is served meanwhile, never an error; the window is told when the real
    /// one has come (`linked.thumb`, DECISIONS G33).
    pub async fn thumb(self: &Arc<Self>, id: &str, chat: &str, msg: &str) -> Result<Option<Thumb>> {
        let service = self.any_service(id)?;
        // Discord's is made by its own proxy and comes at once; it is kept as Telegram's is (G36).
        if service == "discord" {
            let (whole, part) = super::more::part_of(msg);
            let line = self.one(id, chat, whole)?;
            // A file's; or, where it carries none, the picture of a link or of a bot's frame (G64).
            let file = super::more::carried(&line, part).as_ref().and_then(|m| m["preview"].as_str()) == Some("discord");
            let shown = line.extra.as_ref().is_some_and(|e| e["link"]["photo"] == true || e["cards"].as_array().into_iter().flatten().any(|c| c["photo"] == true));
            if !file && !(shown && part == 0) {
                return Ok(None);
            }
            let path = self.folder(id).join("thumbs").join(format!("{}-{}.jpg", super::more::safe(chat), super::more::safe(msg)));
            if !path.is_file() {
                self.ask(id, json!({ "do": "thumb", "raw": line.raw, "part": part, "path": path }), Duration::from_secs(30)).await?;
                self.thumb_came(id, chat, whole)?;
            }
            return Ok(Some(Thumb::Kept(path)));
        }
        if service != "telegram" {
            return Ok(None);
        }
        let line = self.one(id, chat, msg)?;
        let size = line.media.as_ref().and_then(|m| m["preview"].as_str()).or_else(|| line.extra.as_ref().and_then(|e| e["link"]["photo"].as_str())).map(str::to_string);
        let Some(size) = size else { return Ok(None) };
        let dir = self.folder(id).join("thumbs");
        let path = dir.join(format!("{}-{}.jpg", super::more::safe(chat), super::more::safe(msg)));
        if path.is_file() {
            return Ok(Some(Thumb::Kept(path)));
        }
        use base64::Engine;
        let tiny = line
            .media
            .as_ref()
            .and_then(|m| m["thumb"].as_str())
            .or_else(|| line.extra.as_ref().and_then(|e| e["link"]["thumb"].as_str()))
            .and_then(|t| base64::engine::general_purpose::STANDARD.decode(t).ok())
            .filter(|t| !t.is_empty())
            .map(Thumb::Tiny);
        let photo = line.media.as_ref().is_some_and(|m| m["kind"] == "image");
        // One that did not come, however patiently asked for, is not asked for again for a day.
        let none = dir.join(format!("{}-{}.none", super::more::safe(chat), super::more::safe(msg)));
        if std::fs::metadata(&none).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(86_400)) {
            return Ok(tiny);
        }
        tokio::fs::create_dir_all(&dir).await?;
        let key = path.display().to_string();
        if self.thumbing.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone()) {
            let (me, id, chat, msg, path) = (self.clone(), id.to_string(), chat.to_string(), msg.to_string(), path.clone());
            tokio::spawn(async move {
                let went = me.ask(&id, json!({ "do": "thumb", "chat": chat, "id": msg, "size": size, "path": path, "patient": true }), Duration::from_secs(120)).await;
                let came = match went {
                    Ok(_) if path.is_file() => true,
                    // Telegram times out on some of a photo's smaller sizes while its largest comes at once.
                    Ok(_) | Err(_) if photo => match me.file(&id, &chat, &msg).await {
                        Ok((whole, _, _)) => std::fs::copy(&whole, &path).is_ok(),
                        Err(_) => false,
                    },
                    _ => false,
                };
                if !came {
                    let _ = std::fs::write(&none, b"");
                }
                // The message may have gone meanwhile, and its picture with it.
                match me.thumb_came(&id, &chat, &msg) {
                    Ok(()) if came => me.events.tell("linked.thumb", Some(&id), json!({ "chat": chat, "id": msg })),
                    Ok(()) => {}
                    Err(e) => tracing::info!("a message's small picture is not kept: {e}"),
                }
                me.thumbing.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            });
        }
        // Most come at once: a moment for it, then the tiny one in its place.
        for _ in 0..12 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if path.is_file() {
                return Ok(Some(Thumb::Kept(path)));
            }
        }
        Ok(tiny)
    }

    /// Sends messages on to other chats, as forwarded. How many arrived: all of them, or else the error says how many.
    /// `key`: the window's own id for this forwarding, the same when it is tried again: what arrived stays, and only the
    /// rest goes.
    pub async fn forward(&self, id: &str, chat: &str, msgs: &[String], to: &[String], key: Option<&str>) -> Result<usize> {
        let (account, me) = self.with_me(id)?;
        if msgs.is_empty() || to.is_empty() {
            return Err(Error::Invalid("Say what to forward, and to which chats.".into()));
        }
        // Telegram forwards several at once (an album stays one); WhatsApp and Discord send each on its own.
        let (telegram, discord) = (account.service == "telegram", account.service == "discord");
        let each: Vec<&[String]> = if telegram { vec![msgs] } else { msgs.chunks(1).collect() };
        let mut going = Vec::new();
        for to in to {
            for msgs in &each {
                let mut draft = None;
                let what = if telegram {
                    json!({ "do": "forward", "chat": chat, "ids": msgs, "to": to })
                } else {
                    let line = self.one(id, chat, &msgs[0])?;
                    let raw = line.raw.clone().ok_or_else(|| Error::Invalid("Demido kept no way to forward this message.".into()))?;
                    draft = Some(Line {
                        chat: to.clone(),
                        from_id: me.clone(),
                        from_name: String::new(),
                        mine: true,
                        at: crate::now_ms(),
                        forwarded: true,
                        state: Some("sent".into()),
                        quote: None,
                        reactions: Vec::new(),
                        edited: false,
                        starred: false,
                        pinned: false,
                        ..line
                    });
                    if discord {
                        // As Discord's own app sends one on: what it says and carries is Discord's to copy.
                        json!({ "do": "send", "chat": to, "on": { "chat": chat, "id": msgs[0] } })
                    } else {
                        json!({ "do": "forward", "raw": raw, "to": to, "lasting": self.lasting(id, to)? })
                    }
                };
                let account = id.to_string();
                // However many are forwarded, the key stays short.
                let key = key.map(|k| format!("{k}:{}", sha2::Sha256::digest(json!([msgs, to]).to_string().as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>()));
                let sending = Sending::new(to, key, Duration::from_secs(120), what, move |me, _, answer| {
                    let mut last = None;
                    // One in WhatsApp's and Telegram's answer to a forwarding, or Discord's to a message.
                    let sent = if answer["line"].is_object() { vec![super::whatsapp::line_from(&answer["line"])] } else { Self::lines_of(answer) };
                    for line in sent {
                        me.keep_line(&account, &line)?;
                        me.touch(&account, &line.chat, &line, false)?;
                        last = Some((line.chat, line.id));
                    }
                    last.ok_or_else(|| Error::Other("the service answered no message".into()))
                });
                going.push((
                    to,
                    msgs.len(),
                    match draft {
                        Some(line) => sending.draft(line),
                        None => sending.shown(),
                    },
                ));
            }
        }
        let all = msgs.len() * to.len();
        let (mut arrived, mut problem, mut unsure) = (0, None, false);
        for (to, count, sending) in going {
            match self.send_once(id, sending).await {
                Ok(_) => arrived += count,
                Err(e) => {
                    unsure |= matches!(e, Error::Unsure(_));
                    let stop = matches!(e, Error::Net(_) | Error::TooFast { .. });
                    problem.get_or_insert((to, e));
                    // Not connected, or too fast: the others would wait as long, and not go either.
                    if stop {
                        break;
                    }
                }
            }
        }
        if arrived > 0 {
            self.events.append("linked.forwarded", Some(id), json!({ "messages": msgs.len(), "chats": to.len() }))?;
        }
        let Some((to, e)) = problem else { return Ok(arrived) };
        if all == 1 {
            return Err(e);
        }
        let name = self.name_of(id, std::slice::from_ref(to))?.unwrap_or_else(|| "one of the chats".into());
        let said = format!("{arrived} of {all} arrived. {name}: {e}");
        Err(if unsure { Error::Unsure(said) } else { Error::Net(said) })
    }

    /// Pins a message in its chat for everyone, or unpins it.
    /// `lasts`: for how many seconds, where the service lets go of it by itself (WhatsApp: a day, a week, a month).
    pub async fn pin(&self, id: &str, chat: &str, msg: &str, pinned: bool, lasts: Option<i64>) -> Result<()> {
        self.any_service(id)?;
        let line = self.one(id, chat, msg)?;
        let then = vec![Heard::Pinned { chat: chat.into(), ids: vec![msg.into()], pinned }];
        self.act(id, json!({ "do": "pin", "chat": chat, "id": msg, "mine": line.mine, "from_id": line.from_id, "pinned": pinned, "lasts": lasts }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// A chat's pinned messages, the newest first: Telegram's asked for, WhatsApp's as they came.
    pub async fn pinned(&self, id: &str, chat: &str) -> Result<Vec<Line>> {
        if chat.starts_with("secret:") {
            return Ok(Vec::new());
        }
        // Telegram and Discord are asked; WhatsApp's are as they came.
        if self.any_service(id)? != "whatsapp" {
            let answer = self.ask(id, json!({ "do": "pinned", "chat": chat }), Duration::from_secs(30)).await?;
            let ids: Vec<String> = answer["lines"].as_array().into_iter().flatten().filter_map(|l| l["id"].as_str().map(str::to_string)).collect();
            for line in Self::lines_of(&answer) {
                self.keep_alone(id, &line)?;
            }
            self.db.with(|c| c.execute("UPDATE linked_messages SET pinned = 0 WHERE account = ?1 AND chat = ?2", [id, chat]))?;
            self.heard(id, Heard::Pinned { chat: chat.into(), ids, pinned: true })?;
        }
        self.db.with(|c| {
            c.prepare(&format!("SELECT {} FROM linked_messages WHERE account = ?1 AND chat = ?2 AND pinned = 1 AND deleted = 0 ORDER BY at DESC", super::LINE_COLUMNS))?
                .query_map([id, chat], super::line_row)?
                .collect()
        })
    }

    /// Stars a message, or no longer (WhatsApp: on all the person's devices; Telegram has no stars, but Saved
    /// Messages: a message is forwarded there).
    pub async fn star(&self, id: &str, chat: &str, msg: &str, starred: bool) -> Result<()> {
        let (account, me) = self.with_me(id)?;
        if account.service == "telegram" {
            if starred {
                self.forward(id, chat, &[msg.to_string()], &[me], None).await?;
            }
            return self.heard(id, Heard::Starred { chat: chat.into(), id: msg.into(), starred });
        }
        self.full_service(id)?;
        let line = self.one(id, chat, msg)?;
        let then = vec![Heard::Starred { chat: chat.into(), id: msg.into(), starred }];
        self.act(id, json!({ "do": "star", "chat": chat, "id": msg, "mine": line.mine, "from_id": line.from_id, "starred": starred }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// The person's starred messages, in every chat or in one, the newest first.
    pub fn starred(&self, id: &str, chat: Option<&str>) -> Result<Vec<Line>> {
        self.get(id)?;
        self.db.with(|c| {
            c.prepare(&format!("SELECT {} FROM linked_messages WHERE account = ?1 AND (?2 IS NULL OR chat = ?2) AND starred = 1 AND deleted = 0 ORDER BY at DESC LIMIT 500", super::LINE_COLUMNS))?
                .query_map(rusqlite::params![id, chat], super::line_row)?
                .collect()
        })
    }

    /// Deletes a message for the person only: it stays for the others.
    pub async fn delete_for_me(&self, id: &str, chat: &str, msg: &str) -> Result<()> {
        if chat.starts_with("secret:") {
            return self.secret_drop_lines(id, chat, &[msg.to_string()]);
        }
        let service = self.full_service(id)?;
        let line = self.one(id, chat, msg)?;
        let order = if service == "whatsapp" { "delete_for_me" } else { "delete" };
        let then = vec![Heard::Gone4Me { chat: chat.into(), id: msg.into() }];
        self.act(id, json!({ "do": order, "for_me": true, "chat": chat, "id": msg, "mine": line.mine, "from_id": line.from_id, "at": line.at }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// Votes in a poll: Telegram's answers by their option, WhatsApp's by their words. None takes the vote back.
    pub async fn vote(&self, id: &str, chat: &str, msg: &str, options: &[String]) -> Result<Line> {
        let (account, me) = self.with_me(id)?;
        let line = self.one(id, chat, msg)?;
        let media = line.media.clone().filter(|m| m["kind"] == "poll").ok_or_else(|| Error::Invalid("This message is not a poll.".into()))?;
        // Telegram and Discord answer with the poll as it is with this vote; their answers are named by their number.
        if account.service != "whatsapp" {
            let answer = self.act(id, json!({ "do": "vote", "chat": chat, "id": msg, "options": options }), Duration::from_secs(30), Vec::new()).await?;
            if answer["line"].is_object() {
                let now = super::whatsapp::line_from(&answer["line"]);
                self.heard(id, Heard::Changed { chat: chat.into(), id: msg.into(), media: now.media, extra: None })?;
            }
        } else {
            let creator = if line.mine { me } else { line.from_id.clone() };
            // The person's own vote, as it is now; the others' are counted as they come.
            let mut media = media;
            let mut answers = media["answers"].as_array().cloned().unwrap_or_default();
            for a in answers.iter_mut() {
                let was = a["chosen"] == true;
                let now = options.iter().any(|o| a["text"].as_str() == Some(o.as_str()));
                let voters = a["voters"].as_i64().unwrap_or(0) + i64::from(now) - i64::from(was);
                a["voters"] = json!(voters.max(0));
                a["chosen"] = json!(now);
            }
            media["answers"] = json!(answers);
            media["voted"] = json!(!options.is_empty());
            // The others' votes are not touched: one may come while this one goes.
            if let Some(media) = media.as_object_mut() {
                media.remove("votes");
            }
            let then = vec![Heard::Changed { chat: chat.into(), id: msg.into(), media: Some(media), extra: None }];
            let what = json!({ "do": "vote", "chat": chat, "id": msg, "raw": line.raw, "creator": creator, "mine": line.mine, "options": options });
            self.act(id, what, Duration::from_secs(30), then).await?;
        }
        self.events.append("linked.voted", Some(id), json!({ "chat": chat }))?;
        self.one(id, chat, msg)
    }

    /// Counts a WhatsApp poll's votes kept so far: the helper opens each with the poll's key.
    pub(crate) async fn tally(&self, id: &str, chat: &str, poll: &str) -> Result<()> {
        let (_, me) = self.with_me(id)?;
        let line = self.one(id, chat, poll)?;
        let Some(media) = line.media.clone() else { return Ok(()) };
        let votes: Vec<Value> = media["votes"].as_object().map(|v| v.values().cloned().collect()).unwrap_or_default();
        let creator = if line.mine { me } else { line.from_id.clone() };
        let answer = self.ask(id, json!({ "do": "tally", "raw": line.raw, "id": poll, "creator": creator, "votes": votes }), Duration::from_secs(30)).await?;
        let mine: Vec<String> = votes.iter().filter(|v| v["mine"] == true).filter_map(|v| v["voter"].as_str().map(str::to_string)).collect();
        let mut voters = std::collections::HashSet::new();
        let answers: Vec<Value> = answer["answers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                let by: Vec<String> = a["by"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
                voters.extend(by.iter().cloned());
                json!({ "text": a["text"], "voters": by.len(), "chosen": by.iter().any(|b| mine.contains(b)) })
            })
            .collect();
        // A vote that came while these were counted is not written over: its own count follows, with these in it.
        let Some(mut media) = self.one(id, chat, poll)?.media.filter(|now| now["votes"] == media["votes"]) else { return Ok(()) };
        media["voted"] = json!(answers.iter().any(|a| a["chosen"] == true));
        media["answers"] = json!(answers);
        media["total"] = json!(voters.len());
        self.db.with(|c| c.execute("UPDATE linked_messages SET media = ?4 WHERE account = ?1 AND chat = ?2 AND id = ?3 AND deleted = 0", rusqlite::params![id, chat, poll, media.to_string()]))?;
        self.events.tell("linked.message", Some(id), json!({ "chat": chat, "changed": poll }));
        Ok(())
    }

    /// Presses a bot's button under its message (Telegram): what the bot answered, to show.
    pub async fn press(&self, id: &str, chat: &str, msg: &str, data: &str) -> Result<Value> {
        if self.full_service(id)? != "telegram" {
            return Err(Error::Invalid("WhatsApp's messages have no bot buttons here.".into()));
        }
        self.act(id, json!({ "do": "press", "chat": chat, "id": msg, "data": data }), Duration::from_secs(30), Vec::new()).await.map(|mut a| {
            a.as_object_mut().map(|o| {
                o.remove("event");
                o.remove("n")
            });
            a
        })
    }

    /// Clears a chat's messages for the person, or deletes the chat.
    pub async fn clear(&self, id: &str, chat: &str, delete: bool) -> Result<()> {
        let whatsapp = self.full_service(id)? == "whatsapp";
        // A secret chat: cleared here only, or ended at Telegram and on both sides (G45).
        if chat.starts_with("secret:") {
            if delete {
                return self.secret_close(id, chat, true).await;
            }
            return self.heard(id, Heard::Cleared { chat: chat.into(), delete: false, upto: None, keep_starred: false });
        }
        // What is there now: one that comes while the service clears it stays. (This computer's clock may be behind.)
        let newest = self.end_of(id, chat, None, true)?.map_or(0, |l| l.at);
        let listed = self.chats(id)?.into_iter().find(|c| c.id == chat).and_then(|c| c.last_at).unwrap_or(0);
        let upto = crate::now_ms().max(newest).max(listed);
        let then = vec![Heard::Cleared { chat: chat.into(), delete, upto: Some(upto), keep_starred: whatsapp && !delete }];
        self.act(id, json!({ "do": "clear", "chat": chat, "delete": delete }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// Blocks someone, or unblocks them.
    pub async fn block(&self, id: &str, who: &str, blocked: bool) -> Result<()> {
        if self.get(id)?.service == "discord" {
            return self.block_on_discord(id, who, blocked).await;
        }
        self.full_service(id)?;
        let extra = self.chats(id)?.into_iter().find(|c| c.id == who).and_then(|c| c.extra).unwrap_or_else(|| json!({}));
        let mut extra = extra;
        extra["blocked"] = json!(blocked);
        let then = vec![Heard::Chats(vec![NewChat { id: who.into(), extra: Some(extra), ..NewChat::default() }])];
        self.act(id, json!({ "do": "block", "id": who, "blocked": blocked }), Duration::from_secs(30), then).await.map(|_| ())
    }

    /// A chat to start: WhatsApp by a phone number, Telegram by a username or a number. Kept, and given back.
    pub async fn start_chat(&self, id: &str, q: &str) -> Result<Chat> {
        let service = self.full_service(id)?;
        let q = q.trim();
        if q.is_empty() {
            return Err(Error::Invalid(if service == "whatsapp" { "Give a phone number, with its country code." } else { "Give a username or a phone number." }.into()));
        }
        let chat = if service == "whatsapp" {
            let answer = self.ask(id, json!({ "do": "check", "phone": q }), Duration::from_secs(30)).await?;
            let jid = answer["id"].as_str().ok_or_else(|| Error::NotFound("That number is not on WhatsApp.".into()))?.to_string();
            let digits: String = q.chars().filter(char::is_ascii_digit).collect();
            NewChat { id: jid, name: format!("+{digits}"), kind: "direct".into(), weak: true, ..NewChat::default() }
        } else {
            let answer = self.ask(id, json!({ "do": "resolve", "q": q }), Duration::from_secs(30)).await?;
            let c = &answer["chat"];
            NewChat {
                id: c["id"].as_str().unwrap_or_default().into(),
                name: c["name"].as_str().unwrap_or_default().into(),
                kind: c["kind"].as_str().unwrap_or("direct").into(),
                extra: Some(c["extra"].clone()).filter(|e| e.is_object()),
                ..NewChat::default()
            }
        };
        self.heard(id, Heard::Chats(vec![chat.clone()]))?;
        self.chats(id)?.into_iter().find(|c| c.id == chat.id).ok_or_else(|| Error::NotFound("The chat was not kept.".into()))
    }

    /// The people the person can start a chat with: Telegram's contacts; WhatsApp's direct chats, as named.
    pub async fn contacts(&self, id: &str) -> Result<Value> {
        if self.full_service(id)? == "telegram" {
            return self.ask(id, json!({ "do": "contacts" }), Duration::from_secs(30)).await.map(|a| a["contacts"].clone());
        }
        let people: Vec<Value> = self
            .chats(id)?
            .into_iter()
            .filter(|c| c.kind == "direct" && !super::is_placeholder(&c.name, &c.id))
            .map(|c| json!({ "id": c.id, "name": c.name, "phone": c.id.strip_suffix("@s.whatsapp.net").map(|n| format!("+{n}")) }))
            .collect();
        Ok(json!(people))
    }

    /// The person's folders of chats (Telegram's), each with the chats it holds and the kinds it takes.
    pub async fn folders(&self, id: &str) -> Result<Value> {
        if self.full_service(id)? != "telegram" {
            return Ok(json!([]));
        }
        self.ask(id, json!({ "do": "folders" }), Duration::from_secs(30)).await.map(|a| a["folders"].clone())
    }

    /// The person's stickers, as a panel lists them. Telegram: recent, favourites, and each of their sets (whose
    /// stickers come on asking). WhatsApp: the stickers sent and received in their chats, the newest first.
    pub async fn stickers(&self, id: &str) -> Result<Value> {
        if self.full_service(id)? == "telegram" {
            let a = self.ask(id, json!({ "do": "stickers" }), Duration::from_secs(30)).await?;
            let doc = |s: &Value| json!({ "doc": s["id"], "emoji": s["emoji"], "format": s["format"] });
            let list = |k: &str| a[k].as_array().into_iter().flatten().map(doc).collect::<Vec<_>>();
            let mut sets = vec![json!({ "id": "recent", "title": "Recent", "stickers": list("recent") }), json!({ "id": "faved", "title": "Favourites", "stickers": list("faved") })];
            sets.extend(a["sets"].as_array().into_iter().flatten().map(|s| json!({ "id": s["id"], "hash": s["hash"], "title": s["title"], "count": s["count"], "stickers": null })));
            return Ok(json!({ "sets": sets }));
        }
        Ok(json!({ "sets": [
            { "id": "faved", "title": "Favourites", "stickers": self.faved(id)? },
            { "id": "seen", "title": "In your chats", "stickers": self.seen(id, "sticker", 80)? },
        ] }))
    }

    /// WhatsApp's favourite stickers, the newest first. One drawn in Lottie (WhatsApp's own, rare) is left out: the
    /// window cannot show its file.
    fn faved(&self, id: &str) -> Result<Vec<Value>> {
        self.db.with(|c| {
            c.prepare("SELECT id, width, height FROM linked_faved_stickers WHERE account = ?1 AND lottie = 0 ORDER BY at DESC")?
                .query_map([id], |r| Ok(json!({ "doc": r.get::<_, String>(0)?, "format": "webp", "width": r.get::<_, Option<i64>>(1)?, "height": r.get::<_, Option<i64>>(2)? })))?
                .collect()
        })
    }

    /// A favourite sticker kept, or let go, as one of the person's devices or Demido said.
    pub(crate) fn keep_faved(&self, id: &str, f: &Faved) -> Result<()> {
        let Some(key) = faved_id(&f.hash) else { return Ok(()) };
        if f.on && !f.raw.is_empty() {
            self.db.with(|c| {
                c.execute(
                    "INSERT INTO linked_faved_stickers (account, id, raw, width, height, lottie, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT (account, id) DO UPDATE SET raw = ?3, width = ?4, height = ?5, lottie = ?6, at = max(at, ?7)",
                    rusqlite::params![id, key, f.raw, f.width, f.height, f.lottie as i64, f.at],
                )
            })?;
        } else {
            self.db.with(|c| c.execute("DELETE FROM linked_faved_stickers WHERE account = ?1 AND id = ?2", [id, &key]))?;
        }
        self.events.tell("linked.stickers", Some(id), json!({ "faved": f.on }));
        Ok(())
    }

    /// The sticker message that fetches a favourite of WhatsApp's and sends it again.
    pub(crate) fn faved_raw(&self, id: &str, doc: &str) -> Result<String> {
        self.db
            .with(|c| c.query_row("SELECT raw FROM linked_faved_stickers WHERE account = ?1 AND id = ?2", [id, doc], |r| r.get(0)).optional())?
            .ok_or_else(|| Error::NotFound("That sticker is not one of the favourites any more.".into()))
    }

    /// A sticker made one of the person's favourites, or no longer, on all their devices: Telegram's by its document
    /// (of a set, the recent ones or the favourites); WhatsApp's by its favourite, or by a message that carries it.
    pub async fn fave_sticker(&self, id: &str, doc: Option<&str>, message: Option<(&str, &str)>, on: bool) -> Result<()> {
        if self.full_service(id)? == "telegram" {
            let doc = doc.ok_or_else(|| Error::Invalid("Name the sticker by its document.".into()))?;
            self.ask(id, json!({ "do": "sticker_fave", "doc": doc, "on": on }), Duration::from_secs(30)).await?;
        } else {
            let (raw, width, height) = match (doc, message) {
                (Some(doc), _) => (self.faved_raw(id, doc)?, None, None),
                (None, Some((chat, msg))) => {
                    let line = self.one(id, chat, msg)?;
                    let media = line.media.unwrap_or_default();
                    if media["kind"] != "sticker" {
                        return Err(Error::Invalid("That message carries no sticker.".into()));
                    }
                    (line.raw.ok_or_else(|| Error::Invalid("Demido kept no way to fetch this sticker.".into()))?, media["width"].as_i64(), media["height"].as_i64())
                }
                _ => return Err(Error::Invalid("Name the sticker: a favourite, or a message that carries one.".into())),
            };
            let answer = self.ask(id, json!({ "do": "sticker_fave", "raw": raw, "on": on }), Duration::from_secs(30)).await?;
            let hash = answer["hash"].as_str().unwrap_or_default().to_string();
            self.keep_faved(id, &Faved { hash, on, raw, width, height, lottie: false, at: crate::now_ms() })?;
        }
        self.events.append("linked.sticker_faved", Some(id), json!({ "on": on }))?;
        Ok(())
    }

    /// Telegram's custom emoji by their documents, as messages name them: what each is drawn from (`format`), the emoji
    /// it stands for, and whether it takes the colour of the words around it. Their files come as stickers' do.
    pub async fn custom_emoji(&self, id: &str, ids: &[String]) -> Result<Value> {
        if self.get(id)?.service != "telegram" {
            return Err(Error::Invalid("Custom emoji are Telegram's.".into()));
        }
        let ids: Vec<&String> = ids.iter().filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit())).take(200).collect();
        if ids.is_empty() {
            return Ok(json!([]));
        }
        let a = self.ask(id, json!({ "do": "emoji_docs", "ids": ids }), Duration::from_secs(30)).await?;
        Ok(json!(a["docs"].as_array().into_iter().flatten().map(|d| json!({ "doc": d["id"], "emoji": d["emoji"], "format": d["format"], "tinted": d["tinted"] == true })).collect::<Vec<_>>()))
    }

    /// The person's custom emoji packs (each opened as a sticker set is), and whether their account is Premium.
    pub async fn emoji_sets(&self, id: &str) -> Result<Value> {
        if self.get(id)?.service != "telegram" {
            return Err(Error::Invalid("Custom emoji are Telegram's.".into()));
        }
        let a = self.ask(id, json!({ "do": "emoji_sets" }), Duration::from_secs(30)).await?;
        let sets: Vec<Value> = a["sets"].as_array().into_iter().flatten().map(|s| json!({ "id": s["id"], "hash": s["hash"], "title": s["title"], "count": s["count"], "stickers": null })).collect();
        Ok(json!({ "sets": sets, "premium": a["premium"] == true }))
    }

    /// A GIF saved to the person's GIFs on Telegram, or taken away, on all their devices: one of their saved GIFs, or
    /// one the GIF search found (DECISIONS G50).
    pub async fn save_gif(&self, id: &str, doc: &str, on: bool) -> Result<()> {
        if self.get(id)?.service != "telegram" {
            return Err(Error::Invalid("Saved GIFs are Telegram's.".into()));
        }
        self.ask(id, json!({ "do": "gif_save", "doc": doc, "on": on }), Duration::from_secs(30)).await?;
        self.events.append("linked.gif_saved", Some(id), json!({ "on": on }))?;
        Ok(())
    }

    /// The stickers of one of the person's Telegram sets.
    pub async fn sticker_set(&self, id: &str, set: &str, hash: &str) -> Result<Value> {
        let a = self.ask(id, json!({ "do": "sticker_set", "set": set, "hash": hash }), Duration::from_secs(30)).await?;
        Ok(json!(a["stickers"].as_array().into_iter().flatten().map(|s| json!({ "doc": s["id"], "emoji": s["emoji"], "format": s["format"] })).collect::<Vec<_>>()))
    }

    /// The person's GIFs: Telegram's saved ones; WhatsApp's sent and received in their chats.
    pub async fn gifs(&self, id: &str) -> Result<Value> {
        if self.full_service(id)? == "telegram" {
            let a = self.ask(id, json!({ "do": "gifs" }), Duration::from_secs(30)).await?;
            return Ok(json!(a["gifs"].as_array().into_iter().flatten().map(|g| json!({ "doc": g["id"], "format": g["format"], "width": g["width"], "height": g["height"] })).collect::<Vec<_>>()));
        }
        Ok(json!(self.seen(id, "gif", 60)?))
    }

    /// What was sent and received of a kind (stickers, GIFs), one of each file, the newest first.
    fn seen(&self, id: &str, kind: &str, most: usize) -> Result<Vec<Value>> {
        let rows: Vec<(String, String, String)> = self.db.with(|c| {
            c.prepare("SELECT chat, id, media FROM linked_messages WHERE account = ?1 AND deleted = 0 AND raw IS NOT NULL AND json_extract(media, '$.kind') = ?2 ORDER BY at DESC LIMIT 600")?
                .query_map([id, kind], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })?;
        let mut kept = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (chat, msg, media) in rows {
            let media: Value = serde_json::from_str(&media).unwrap_or_default();
            let same = media["sha"].as_str().map(str::to_string).unwrap_or_else(|| format!("{}-{}", media["size"], media["width"]));
            if kept.insert(same) {
                out.push(json!({ "chat": chat, "msg": msg, "format": media["format"].as_str().unwrap_or("webp"), "width": media["width"], "height": media["height"] }));
            }
            if out.len() >= most {
                break;
            }
        }
        Ok(out)
    }

    /// A sticker or a GIF of the person's Telegram sets, fetched once and kept.
    pub async fn sticker_file(&self, id: &str, doc: &str) -> Result<(PathBuf, String)> {
        let doc = super::more::safe(doc);
        let dir = self.folder(id).join("stickers");
        for (ext, mime) in [("webp", "image/webp"), ("tgs", "application/x-tgsticker"), ("webm", "video/webm"), ("mp4", "video/mp4")] {
            let path = dir.join(format!("{doc}.{ext}"));
            if path.is_file() {
                return Ok((path, mime.into()));
            }
        }
        tokio::fs::create_dir_all(&dir).await?;
        let part = dir.join(format!("{doc}.part"));
        // A favourite of WhatsApp's: fetched from what WhatsApp synced, as a sticker seen in a chat is.
        if self.full_service(id)? == "whatsapp" {
            let raw = self.faved_raw(id, &doc)?;
            self.ask(id, json!({ "do": "download", "raw": raw, "path": part }), Duration::from_secs(120)).await?;
            let path = dir.join(format!("{doc}.webp"));
            tokio::fs::rename(&part, &path).await?;
            return Ok((path, "image/webp".into()));
        }
        let answer = self.ask(id, json!({ "do": "sticker_file", "doc": doc, "path": part }), Duration::from_secs(60)).await?;
        let mime = answer["mime"].as_str().unwrap_or("image/webp").to_string();
        let path = dir.join(format!("{doc}.{}", super::more::ext_of(&mime)));
        tokio::fs::rename(&part, &path).await?;
        Ok((path, mime))
    }

    /// Whether someone is online, as the service last said; WhatsApp is asked to tell as it changes.
    pub async fn watch_presence(&self, id: &str, who: &str) -> Result<Option<Value>> {
        if self.full_service(id)? == "whatsapp" && (who.contains("@s.whatsapp.net") || who.contains("@lid")) {
            let _ = self.ask(id, json!({ "do": "presence", "id": who }), Duration::from_secs(15)).await;
        }
        Ok(self.presence(id, who))
    }
}

/// A favourite's name in Demido: the hex of its file's SHA-256, which WhatsApp gives in base64 (with "/" and "+",
/// which a path cannot carry). `None` for what is not a hash.
fn faved_id(hash: &str) -> Option<String> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(hash.trim()).ok().filter(|b| !b.is_empty())?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
