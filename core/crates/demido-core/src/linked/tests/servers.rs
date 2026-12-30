//! Discord's servers as the list shows them (DECISIONS G64): in the person's order, with their groups of channels, what of
//! them is unread and names the person, forums and threads whose posts are chats, muting and reading a whole server, and
//! searching at Discord, which has all of it.

use super::*;
use crate::linked::look::{Look, NewPost};
use axum::http::{Method, Uri};

/// An id as Discord makes them, so many minutes ago.
fn ago(minutes: i64) -> String {
    (((crate::now_ms() - minutes * 60_000 - 1_420_070_400_000) as u64) << 22).to_string()
}
fn said(id: &str, channel: &str, text: &str) -> Value {
    json!({ "id": id, "channel_id": channel, "content": text, "timestamp": jiff::Timestamp::now().to_string(), "author": { "id": "9", "username": "charles", "global_name": "Charles" } })
}
const VIEW: u64 = 1 << 10;
const USUAL: u64 = VIEW | (1 << 11) | (1 << 38);

/// The questions asked of it, in their order: what was asked, and with what.
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// One server the person is in and another they put above it, with a forum, a channel they cannot see and one they may not
/// write in; what is said to `say` afterwards comes on the Gateway.
async fn servers_stand_in() -> (String, String, Asked, tokio::sync::mpsc::UnboundedSender<(&'static str, Value)>) {
    let asked: Asked = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let door = listener.local_addr().unwrap();
    let post = ago(90);
    let (kept, thread) = (
        asked.clone(),
        json!({ "id": post, "type": 11, "guild_id": "1001", "parent_id": "2104", "name": "Pair at the north pond", "owner_id": "9", "message_count": 3, "applied_tags": ["301"], "thread_metadata": { "archived": false } }),
    );
    let api = move |method: Method, uri: Uri, body: axum::body::Bytes| {
        let (asked, thread) = (kept.clone(), thread.clone());
        async move {
            let path = uri.path().trim_start_matches("/api").to_string();
            let body: Value = serde_json::from_slice(&body).unwrap_or_default();
            asked.lock().unwrap().push((format!("{method} {path}?{}", uri.query().unwrap_or_default()), body.clone()));
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            let answer = match (method.as_str(), parts.as_slice()) {
                ("GET", ["users", "@me"]) => json!({ "id": "7", "username": "ada", "global_name": "Ada" }),
                ("GET", ["channels", _, "threads", "search"]) => {
                    json!({ "threads": [thread], "members": [], "has_more": false, "total_results": 1, "first_messages": [said(thread["id"].as_str().unwrap(), thread["id"].as_str().unwrap(), "Two adults, standing apart.")] })
                }
                ("POST", ["channels", parent, "threads"]) => json!({ "id": ago(0), "type": 11, "guild_id": "1001", "parent_id": parent, "name": body["name"], "owner_id": "7" }),
                ("GET", ["guilds", _, "messages", "search"]) => {
                    json!({ "total_results": 41, "messages": [[{ "id": ago(9000), "channel_id": "2001", "content": "Before.", "author": { "id": "9" } }, { "hit": true, "id": ago(8990), "channel_id": "2001", "content": "A heron, long ago", "timestamp": "2026-12-01T09:00:00+00:00", "author": { "id": "9", "global_name": "Charles" } }]] })
                }
                ("GET", ["channels", _, "messages"]) => json!([]),
                // An address that is signed for a time, which is over; and how it is had anew.
                ("GET", ["attachments", _]) if uri.query().is_some_and(|q| q.contains("hm=old")) => return axum::http::StatusCode::NOT_FOUND.into_response(),
                ("POST", ["attachments", "refresh-urls"]) => {
                    let old = body["attachment_urls"][0].as_str().unwrap_or_default().to_string();
                    json!({ "refreshed_urls": [{ "original": old, "refreshed": format!("{}?ex=7fffffff&hm=new", old.split('?').next().unwrap()) }] })
                }
                ("GET", ["attachments" | "avatars" | "elsewhere", ..]) => return ([("content-type", "image/jpeg")], "a small picture").into_response(),
                _ => return axum::http::StatusCode::NO_CONTENT.into_response(),
            };
            axum::Json(answer).into_response()
        }
    };
    let (say, heard) = tokio::sync::mpsc::unbounded_channel::<(&'static str, Value)>();
    let heard = Arc::new(tokio::sync::Mutex::new(heard));
    let gateway = get(move |ws: WebSocketUpgrade| async move {
        ws.on_upgrade(move |mut socket| async move {
            let say = |t: &str, d: Value| WsMessage::Text(json!({ "op": 0, "s": 1, "t": t, "d": d }).to_string().into());
            let _ = socket.send(WsMessage::Text(json!({ "op": 10, "d": { "heartbeat_interval": 45000 } }).to_string().into())).await;
            let _ = socket.recv().await;
            let everyone = |id: &str| json!([{ "id": id, "name": "@everyone", "position": 0, "permissions": USUAL.to_string() }, { "id": "201", "name": "Wardens", "position": 1, "permissions": "0", "mentionable": true }]);
            let deny = |bits: u64| json!([{ "id": "1001", "type": 0, "allow": "0", "deny": bits.to_string() }]);
            let ready = json!({
                "user": { "id": "7" }, "private_channels": [],
                "relationships": [
                    { "id": "9", "type": 1, "nickname": null, "user": { "id": "9", "username": "mary", "global_name": "Mary" } },
                    { "id": "12", "type": 1, "nickname": "Al from the weir", "user": { "id": "12", "username": "alan" } },
                    { "id": "13", "type": 3, "user": { "id": "13", "username": "vera", "global_name": "Vera" } },
                    { "id": "14", "type": 6, "user": { "id": "14", "username": "suggested" } },
                ],
                "presences": [{ "user": { "id": "9" }, "status": "idle" }],
                "guilds": [
                    { "id": "1001", "name": "Heron Watch", "icon": "abc", "owner_id": "9", "roles": everyone("1001"), "members": [{ "user": { "id": "7" }, "roles": ["201"] }], "threads": [],
                      "emojis": [{ "id": "9001", "name": "heron", "available": true, "roles": [] }, { "id": "9002", "name": "splash", "animated": true, "available": true, "roles": [] }],
                      "channels": [
                        { "id": "2100", "type": 4, "name": "In the field", "position": 1 },
                        { "id": "2001", "type": 0, "name": "general", "position": 0, "last_message_id": ago(5) },
                        { "id": "2003", "type": 5, "name": "news", "position": 2, "parent_id": "2100", "permission_overwrites": deny(1 << 11), "last_message_id": ago(50) },
                        { "id": "2104", "type": 15, "name": "sightings", "position": 0, "parent_id": "2100", "available_tags": [{ "id": "301", "name": "Heron" }, { "id": "304", "name": "Confirmed", "moderated": true }] },
                        { "id": "2006", "type": 0, "name": "nest-places", "position": 1, "parent_id": "2100", "permission_overwrites": deny(VIEW) },
                    ] },
                    { "id": "1002", "name": "Marsh Makers", "owner_id": "9", "roles": everyone("1002"), "members": [{ "user": { "id": "7" }, "roles": [] }], "threads": [], "emojis": [], "channels": [{ "id": "2201", "type": 0, "name": "bench", "position": 0 }] },
                ],
                "read_state": { "entries": [{ "id": "2001", "last_message_id": ago(200), "mention_count": 2 }, { "id": "2003", "last_message_id": ago(49), "mention_count": 0 }] },
                "user_guild_settings": { "entries": [{ "guild_id": "1002", "muted": true, "channel_overrides": [] }] },
                "user_settings": { "guild_folders": [{ "id": null, "guild_ids": ["1002"] }, { "id": null, "guild_ids": ["1001"] }] },
            });
            let _ = socket.send(say("READY", ready)).await;
            let mut heard = heard.lock().await;
            loop {
                tokio::select! {
                    told = heard.recv() => match told {
                        Some((t, d)) => { let _ = socket.send(say(t, d)).await; }
                        None => break,
                    },
                    got = socket.recv() => if !matches!(got, Some(Ok(_))) { break },
                }
            }
        })
    });
    let app = axum::Router::new().route("/gateway", gateway).fallback(api);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{door}/api"), format!("ws://{door}/gateway"), asked, say)
}

#[tokio::test]
async fn discords_servers_stand_as_the_person_put_them_and_are_read_muted_and_searched_as_a_whole() {
    let mut w = world("demido-linked-servers");
    let (api, gateway, asked, say) = servers_stand_in().await;
    (w.linked.discord_at, w.linked.discord_gateway, w.linked.pace_scale) = (api, gateway, 0.01);
    let linked = Arc::new(w.linked);
    let id = linked.link(NewLink { service: "discord".into(), understood: true, token: Some("person-token".into()), ..NewLink::default() }).await.unwrap().id;
    let chat = |c: &str| linked.chats(&id).unwrap().into_iter().find(|x| x.id == c).unwrap_or_else(|| panic!("no chat {c}"));
    until(|| linked.chats(&id).ok().filter(|c| c.iter().any(|c| c.id == "2001") && c.iter().any(|c| c.id == "2201"))).await;
    let last = |what: &str| asked.lock().unwrap().iter().rev().find(|(a, _)| a.starts_with(what)).cloned().unwrap_or_else(|| panic!("never asked {what}"));

    // In the order the person gave them, with what they are made of.
    let servers = linked.places(&id).unwrap();
    assert_eq!(servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Marsh Makers", "Heron Watch"]);
    let heron = &servers[1].said;
    assert_eq!((heron["groups"][0]["name"].as_str(), heron["roles"]["201"]["name"].as_str()), (Some("In the field"), Some("Wardens")), "{heron}");
    assert!(heron["emoji"].as_array().unwrap().iter().any(|e| e["id"] == "9001" && e["usable"] == true));
    assert!(heron["emoji"].as_array().unwrap().iter().any(|e| e["id"] == "9002" && e["usable"] == false), "a moving one is for those who pay Discord");

    // Channels: their group, what is hidden, where one may not write, and a server muted for all of them.
    let of = |c: &str| chat(c).extra.unwrap();
    assert_eq!((of("2104")["group"].as_str(), chat("2104").kind.as_str()), (Some("2100"), "forum"));
    assert!(of("2006")["hidden"] == true && of("2003")["closed"] == true && of("2001")["closed"] != true);
    assert_eq!((chat("2201").muted_until, of("2201")["muted_with"].as_str()), (-1, Some("server")));
    assert_eq!((chat("2001").unread > 0, chat("2001").mentions, chat("2003").unread), (true, 2, 0), "what was read elsewhere is read here");

    // A role of the person's is named; somebody else's is not theirs.
    let mut m = said(&ago(1), "2001", "<@&201> the gate is open");
    m["guild_id"] = json!("1001");
    m["mention_roles"] = json!(["201"]);
    say.send(("MESSAGE_CREATE", m)).unwrap();
    until(|| (chat("2001").mentions == 3).then_some(())).await;
    assert!(linked.kept(&id, "2001", None).unwrap().last().unwrap().extra.as_ref().unwrap()["for_me"].as_bool().unwrap());

    // The posts of a forum are chats of their own, and a new one is made with its first message.
    let got = linked.posts(&id, "2104", "", &["301".into()], 0).await.unwrap();
    let post = got["posts"][0].clone();
    assert_eq!((post["by_name"].as_str(), post["first"]["text"].as_str(), post["count"].as_u64()), (Some("Charles"), Some("Two adults, standing apart."), Some(3)), "{got}");
    assert!(last("GET /channels/2104/threads/search").0.contains("tag=301"));
    assert_eq!(of(post["id"].as_str().unwrap())["parent"], "2104");
    let guarded = NewPost { name: "Mine".into(), text: "Seen.".into(), tags: vec!["304".into()], mentions: vec![] };
    assert!(matches!(linked.new_post(&id, "2104", guarded).await, Err(Error::Invalid(_))), "a tag for moderators");
    let made = linked.new_post(&id, "2104", NewPost { name: " An egret ".into(), text: "By the sluice. @everyone".into(), tags: vec!["301".into()], mentions: vec![] }).await.unwrap();
    let body = last("POST /channels/2104/threads").1;
    assert_eq!((made.name.as_str(), body["name"].as_str(), &body["applied_tags"]), ("An egret", Some("An egret"), &json!(["301"])));
    assert_eq!(body["message"]["allowed_mentions"]["parse"], json!([]), "words alone never call everyone");

    // A search at Discord: the one that was found of those around it, and how many there are in all.
    let found = linked.find(&id, "2001", Look { q: Some("heron".into()), everywhere: true, ..Look::default() }).await.unwrap();
    assert!(found.lines.iter().any(|l| l.text == "A heron, long ago") && !found.lines.iter().any(|l| l.text == "Before."), "{:?}", found.lines);
    assert_eq!(found.total, Some(41));
    assert!(last("GET /guilds/1001/messages/search").0.contains("content=heron"));

    // Muted for a time, one group of channels alone; and never until a moment that is over.
    let until_when = crate::now_ms() + 3_600_000;
    linked.mute_server(&id, "1001", Some("2100"), until_when).await.unwrap();
    let body = last("PATCH /users/@me/guilds/1001/settings").1;
    assert_eq!(body["channel_overrides"]["2100"]["muted"], true);
    assert!(body["channel_overrides"]["2100"]["mute_config"]["end_time"].is_string(), "{body}");
    assert!(matches!(linked.mute_server(&id, "1001", None, 5).await, Err(Error::Invalid(_))));

    // Read as a whole: Discord is told of each channel that had something new, in one question.
    let before = chat("2001").read_to.expect("Discord said how far it was read");
    linked.read_server(&id, "1001").await.unwrap();
    assert_eq!((chat("2001").unread, chat("2001").mentions), (0, 0));
    let after = chat("2001").read_to.unwrap();
    assert!((after.len(), &after) > (before.len(), &before), "read up to its newest: {before} {after}");
    let read = last("POST /read-states/ack-bulk").1;
    assert_eq!(read["read_states"].as_array().unwrap().iter().filter(|r| r["channel_id"] == "2001").count(), 1, "{read}");
    // And there is nothing to say of a server that is read already.
    let before = asked.lock().unwrap().len();
    linked.read_server(&id, "1001").await.unwrap();
    assert_eq!(asked.lock().unwrap().len(), before);

    // Unread again from a message on: here, or on another device.
    let msg = linked.kept(&id, "2001", None).unwrap().into_iter().find(|l| l.text.contains("the gate is open")).unwrap();
    linked.unread_from(&id, "2001", &msg.id).await.unwrap();
    assert_eq!((chat("2001").unread, chat("2001").mentions), (1, 1));
    assert_eq!(last("POST /channels/2001/messages/").1["manual"], true);
    linked.read(&id, "2001").await.unwrap();
    assert_eq!(chat("2001").unread, 0);
    say.send(("MESSAGE_ACK", json!({ "channel_id": "2001", "message_id": "5", "manual": true }))).unwrap();
    until(|| (chat("2001").unread > 0).then_some(())).await;
}

#[tokio::test]
async fn discords_friends_are_known_without_asking_and_those_who_ask_are_answered() {
    let mut w = world("demido-linked-friends");
    let (api, gateway, asked, say) = servers_stand_in().await;
    (w.linked.discord_at, w.linked.discord_gateway, w.linked.pace_scale) = (api, gateway, 0.01);
    let linked = Arc::new(w.linked);
    let id = linked.link(NewLink { service: "discord".into(), understood: true, token: Some("person-token".into()), ..NewLink::default() }).await.unwrap().id;
    until(|| linked.places(&id).ok().filter(|p| p.len() == 2)).await;
    let states = |all: Vec<super::super::friends::Friend>| all.into_iter().map(|f| (f.name, f.state, f.status)).collect::<Vec<_>>();
    let of = |name: &str, state: &str, status: Option<&str>| (name.to_string(), state.to_string(), status.map(str::to_string));

    // By name, a friend's own nickname before it; what Discord only suggests is nobody's friend.
    assert_eq!(states(linked.friends(&id).await.unwrap()), [of("Al from the weir", "friend", Some("offline")), of("Mary", "friend", Some("idle")), of("Vera", "asks", None)]);
    assert!(!asked.lock().unwrap().iter().any(|(what, _)| what.contains("relationships")), "nothing is asked for them");

    // One who asks is answered; to ask somebody new is left to Discord's own app, and nothing of it is sent.
    linked.befriend(&id, "13", true).await.unwrap();
    assert_eq!(asked.lock().unwrap().last().unwrap().0, "PUT /users/@me/relationships/13?");
    assert!(states(linked.friends(&id).await.unwrap()).contains(&of("Vera", "friend", Some("offline"))));
    let before = asked.lock().unwrap().len();
    linked.befriend(&id, "13", true).await.unwrap();
    assert!(matches!(linked.befriend(&id, "99", true).await, Err(Error::Invalid(_))));
    assert_eq!(asked.lock().unwrap().len(), before, "neither one who is a friend already nor a stranger is asked");

    // Blocked, and what comes from another device.
    linked.block(&id, "12", true).await.unwrap();
    assert_eq!(asked.lock().unwrap().last().unwrap().1["type"], 2);
    assert!(states(linked.friends(&id).await.unwrap()).contains(&of("Al from the weir", "blocked", None)));
    assert!(matches!(linked.befriend(&id, "12", false).await, Err(Error::Invalid(_))), "a block is taken back as a block");
    say.send(("RELATIONSHIP_ADD", json!({ "id": "15", "type": 3, "user": { "id": "15", "username": "ken", "global_name": "Ken" } }))).unwrap();
    say.send(("RELATIONSHIP_REMOVE", json!({ "id": "9", "type": 1 }))).unwrap();
    let mut now = Vec::new();
    for _ in 0..200 {
        now = states(linked.friends(&id).await.unwrap());
        if now.contains(&of("Ken", "asks", None)) && !now.iter().any(|(n, ..)| n == "Mary") {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("not told: {now:?}");
}

#[tokio::test]
async fn a_bots_frame_shows_its_picture_as_discords_own_proxy_gives_it_and_no_others() {
    let mut w = world("demido-linked-frame");
    let (api, gateway, asked, say) = servers_stand_in().await;
    (w.linked.discord_at, w.linked.discord_gateway, w.linked.pace_scale) = (api.clone(), gateway, 0.01);
    let linked = Arc::new(w.linked);
    let id = linked.link(NewLink { service: "discord".into(), understood: true, token: Some("person-token".into()), ..NewLink::default() }).await.unwrap().id;
    until(|| linked.places(&id).ok().filter(|p| p.len() == 2)).await;
    let (ours, elsewhere) = (ago(2), ago(1));
    for (msg, proxy) in [(&ours, format!("{}/attachments/level.png", api.trim_end_matches("/api"))), (&elsewhere, "https://example.org/watching.png".to_string())] {
        let mut m = said(msg, "2001", "");
        m["guild_id"] = json!("1001");
        m["embeds"] = json!([{ "type": "rich", "title": "Water level", "image": { "url": "https://example.org/level.png", "proxy_url": proxy } }]);
        say.send(("MESSAGE_CREATE", m)).unwrap();
        until(|| linked.one(&id, "2001", msg).ok()).await;
    }
    let Some(crate::linked::act::Thumb::Kept(path)) = linked.thumb(&id, "2001", &ours).await.unwrap() else { panic!("no picture") };
    assert_eq!(std::fs::read_to_string(path).unwrap(), "a small picture");
    assert!(asked.lock().unwrap().iter().any(|(what, _)| what.starts_with("GET /attachments/level.png?format=jpeg")));
    assert!(linked.thumb(&id, "2001", &elsewhere).await.is_err(), "another site's address is never asked");
}

#[tokio::test]
async fn a_channel_and_a_server_are_read_up_to_what_discord_has_and_not_up_to_what_is_kept_here() {
    // Demido was closed while these were written: Discord names each channel's newest, and none of them is kept here.
    for whole in [true, false] {
        let mut w = world("demido-linked-read-up-to");
        let (api, gateway, asked, _say) = servers_stand_in().await;
        (w.linked.discord_at, w.linked.discord_gateway, w.linked.pace_scale) = (api, gateway, 0.01);
        let linked = Arc::new(w.linked);
        let id = linked.link(NewLink { service: "discord".into(), understood: true, token: Some("person-token".into()), ..NewLink::default() }).await.unwrap().id;
        until(|| linked.chats(&id).ok().and_then(|c| c.into_iter().find(|c| c.id == "2001" && c.unread > 0)).filter(|_| linked.connected(&id))).await;
        let before = linked.chats(&id).unwrap().into_iter().find(|c| c.id == "2001").unwrap().read_to.unwrap();
        // The newest that is kept is older than what was read on the phone.
        let old = Line { chat: "2001".into(), id: ago(9000), from_id: "9".into(), from_name: "Charles".into(), text: "Long ago".into(), at: crate::now_ms() - 9000 * 60_000, ..Line::default() };
        linked.heard(&id, Heard::Said { chat: NewChat { id: "2001".into(), ..NewChat::default() }, line: Box::new(old), count: false }).unwrap();
        if whole {
            linked.read_server(&id, "1001").await.unwrap()
        } else {
            linked.read(&id, "2001").await.unwrap()
        }
        let asked = asked.lock().unwrap().clone();
        let upto = match whole {
            true => asked.iter().find(|(a, _)| a.starts_with("POST /read-states/ack-bulk")).and_then(|(_, b)| b["read_states"][0]["message_id"].as_str().map(str::to_string)),
            false => asked.iter().find_map(|(a, _)| Some(a.strip_prefix("POST /channels/2001/messages/")?.split('/').next()?.to_string())),
        };
        let upto = upto.unwrap_or_else(|| panic!("Discord was not told: {asked:?}"));
        assert!(upto.parse::<u64>().unwrap() > before.parse::<u64>().unwrap(), "never back to before what was read on the phone: {before} {upto}");
    }
}

#[tokio::test]
async fn a_file_whose_address_is_over_is_asked_for_anew_and_somebodys_picture_is_fetched_by_what_is_known() {
    let mut w = world("demido-linked-old-files");
    let (api, gateway, asked, say) = servers_stand_in().await;
    (w.linked.discord_at, w.linked.discord_gateway, w.linked.pace_scale) = (api.clone(), gateway, 0.01);
    let linked = Arc::new(w.linked);
    let id = linked.link(NewLink { service: "discord".into(), understood: true, token: Some("person-token".into()), ..NewLink::default() }).await.unwrap().id;
    until(|| linked.places(&id).ok().filter(|p| p.len() == 2)).await;
    let door = api.trim_end_matches("/api");
    let (photo, clip) = (ago(3), ago(2));
    let mut m = said(&photo, "2001", "The pond");
    m["guild_id"] = json!("1001");
    m["author"]["avatar"] = json!("face1");
    // `ex` is until when, in seconds and hexadecimal: long ago.
    let url = format!("{door}/attachments/pond.png?ex=60000000&hm=old");
    m["attachments"] = json!([{ "id": "1", "filename": "pond.png", "content_type": "image/png", "size": 15, "width": 10, "height": 10, "url": url, "proxy_url": url }]);
    say.send(("MESSAGE_CREATE", m)).unwrap();
    until(|| linked.one(&id, "2001", &photo).ok()).await;
    let Some(crate::linked::act::Thumb::Kept(small)) = linked.thumb(&id, "2001", &photo).await.unwrap() else { panic!("no picture") };
    assert_eq!(std::fs::read_to_string(small).unwrap(), "a small picture");
    let (whole, _, _) = linked.file(&id, "2001", &photo).await.unwrap();
    assert_eq!(std::fs::read_to_string(whole).unwrap(), "a small picture");

    // Whoever wrote is shown with their picture, and Discord is not asked who each of them is.
    let before = asked.lock().unwrap().len();
    let face = linked.picture(&id, "9").await.unwrap().expect("their picture");
    assert_eq!(std::fs::read_to_string(face).unwrap(), "a small picture");
    let since: Vec<String> = asked.lock().unwrap()[before..].iter().map(|(a, _)| a.clone()).collect();
    assert_eq!(since, ["GET /avatars/9/face1.png?size=128"], "one question, to where Discord keeps pictures");

    // A GIF of another site's comes from Discord's proxy; that site would learn the person's address.
    let mut m = said(&clip, "2001", "");
    m["guild_id"] = json!("1001");
    m["embeds"] =
        json!([{ "type": "gifv", "url": "https://example.org/clip", "video": { "url": "http://localhost:1/clip.mp4", "proxy_url": format!("{door}/elsewhere/clip.mp4"), "width": 10, "height": 10 } }]);
    say.send(("MESSAGE_CREATE", m)).unwrap();
    until(|| linked.one(&id, "2001", &clip).ok()).await;
    linked.file(&id, "2001", &clip).await.unwrap();
    assert!(asked.lock().unwrap().iter().any(|(a, _)| a.starts_with("GET /elsewhere/clip.mp4")));
}

/// Discord's first word holds every channel, role and emoji of all of a person's servers: with a hundred big ones, more than
/// 16 MB. One who was refused for that would sign in anew each time, and never be connected.
#[tokio::test]
async fn what_discord_says_first_is_heard_however_many_servers_there_are() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        use futures_util::{SinkExt, StreamExt};
        let mut socket = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
        socket.send(json!({ "op": 10, "d": { "heartbeat_interval": 45000 } }).to_string().into()).await.unwrap();
        socket.next().await.unwrap().unwrap();
        let ready = json!({ "session_id": "s", "guilds": [{ "id": "1", "name": "x".repeat(20 << 20) }] });
        socket.send(json!({ "op": 0, "s": 1, "t": "READY", "d": ready }).to_string().into()).await.unwrap();
        socket.next().await;
    });
    let mut gateway = crate::bots::discord::Gateway::open(&at, "person-token", json!({ "op": 2 }), Default::default()).await.unwrap();
    let (name, d) = gateway.next().await.unwrap();
    assert_eq!((name.as_str(), d["guilds"][0]["name"].as_str().map(str::len)), ("READY", Some(20 << 20)));
}
