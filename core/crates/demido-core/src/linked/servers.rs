//! Discord's servers as its own list shows them (DECISIONS G64), from what the Gateway says of them (discord-userdoccers,
//! docs.discord.food, read 2026-12-29): the person's order and folders, each server's picture, channel groups, roles and
//! own emoji, which channels the person may see and write in, and what they muted. All of it is kept as it was said and
//! worked out again when a part changes, as Discord's app does.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::members::{ADMINISTRATOR, Guild, Role, Shared, bits};
use super::{NewChat, Place};

/// Discord's permission bits that say what the person may do in a channel.
const VIEW: u64 = 1 << 10;
const SEND: u64 = 1 << 11;
const NAME_EVERYONE: u64 = 1 << 17;
const SEND_IN_THREADS: u64 = 1 << 38;

fn is_thread(c: &Value) -> bool {
    matches!(c["type"].as_u64(), Some(10..=12))
}

/// Until when something is muted, as Demido keeps it: 0 is not at all, -1 until the person says otherwise.
pub(super) fn muted_until(said: &Value) -> i64 {
    if said["muted"] != true {
        return 0;
    }
    said["mute_config"]["end_time"].as_str().and_then(|t| t.parse::<jiff::Timestamp>().ok()).map_or(-1, |t| t.as_millisecond())
}

/// The settings of one server (or, with none named, of the person's own chats) in READY: a list, or a list in an object.
fn settings_in<'a>(ready: &'a Value, server: Option<&str>) -> Option<&'a Value> {
    let all = &ready["user_guild_settings"];
    all.as_array().or_else(|| all["entries"].as_array())?.iter().find(|s| s["guild_id"].as_str() == server)
}

/// What was muted of one channel, or of a group of them.
fn over<'a>(settings: &'a Value, channel: &str) -> &'a Value {
    let list = &settings["channel_overrides"];
    list.as_array().and_then(|l| l.iter().find(|o| o["channel_id"] == channel)).or_else(|| list.get(channel)).unwrap_or(&Value::Null)
}

/// The person's own chats that they muted, in what Discord says of their settings.
pub(super) fn own_mutes(settings: &Value) -> Vec<(String, i64)> {
    settings["channel_overrides"].as_array().into_iter().flatten().filter_map(|o| Some((o["channel_id"].as_str()?.to_string(), muted_until(o)))).collect()
}

/// What every new state of a server is worked out from, besides the server itself.
pub(super) struct Who<'a> {
    pub id: &'a str,
    /// Nitro: emoji of any server, everywhere, and moving ones.
    pub nitro: bool,
}

impl Guild {
    /// The parts of a server beside its members, from READY or from the event that brings one later.
    pub(super) fn furnish(&mut self, g: &Value, ready: &Value) {
        let field = |k: &str| if g[k].is_null() { g["properties"][k].clone() } else { g[k].clone() };
        self.icon = field("icon").as_str().map(str::to_string);
        self.emoji = g["emojis"].as_array().cloned().unwrap_or_default();
        if let Some(settings) = settings_in(ready, g["id"].as_str()) {
            self.settings = settings.clone();
        }
        // Those the person joined, and (in a server's first list) those they may see.
        self.joined = g["threads"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_str()).map(str::to_string).collect();
    }

    /// What the person may do in a channel: their roles' permissions, then the channel's own rules for everyone, for
    /// their roles and for themselves, in Discord's order. A thread goes by its channel. Where Discord did not say the
    /// server's roles, nothing is held against them.
    fn allowed(&self, server: &str, me: &str, channel: &Value) -> u64 {
        let mine = |role: &str| role == server || self.mine.iter().any(|m| m == role);
        if self.owner == me || !self.roles.iter().any(|r| r.id == server) {
            return u64::MAX;
        }
        let base = self.roles.iter().filter(|r| mine(&r.id)).fold(0, |p, r| p | r.permissions);
        if base & ADMINISTRATOR != 0 {
            return u64::MAX;
        }
        let of = if is_thread(channel) { channel["parent_id"].as_str().and_then(|p| self.channels.get(p)).unwrap_or(channel) } else { channel };
        let rules: Vec<(&str, u64, u64)> = of["permission_overwrites"].as_array().into_iter().flatten().filter_map(|o| Some((o["id"].as_str()?, bits(&o["allow"]), bits(&o["deny"])))).collect();
        let all = |is: &dyn Fn(&str) -> bool| rules.iter().filter(|(id, ..)| is(id)).fold((0, 0), |(a, d), (_, allow, deny)| (a | allow, d | deny));
        [all(&|id| id == server), all(&|id| id != server && mine(id)), all(&|id| id == me)].into_iter().fold(base, |p, (allow, deny)| p & !deny | allow)
    }

    /// Whether the person may name everyone, or any role, in a channel.
    pub(super) fn may_name_everyone(&self, server: &str, me: &str, channel: &str) -> bool {
        self.channels.get(channel).is_some_and(|c| self.allowed(server, me, c) & NAME_EVERYONE != 0)
    }

    /// One of its channels, its forums or its threads, as a chat of the list; none for a group of channels, and for what
    /// is no chat.
    pub(super) fn chat_of(&self, server: &str, who: &Who<'_>, c: &Value) -> Option<NewChat> {
        let (id, name) = (c["id"].as_str()?, c["name"].as_str().unwrap_or("channel"));
        let (name, kind) = match c["type"].as_u64()? {
            0 | 5 => (format!("#{name}"), "channel"),
            2 | 13 => (name.to_string(), "voice"),
            // A forum, or one for pictures and videos: a list of posts.
            15 | 16 => (name.to_string(), "forum"),
            // A thread, or a forum's post, has a name of its own, in words.
            10..=12 => (name.to_string(), "channel"),
            _ => return None,
        };
        let thread = is_thread(c);
        let parent = c["parent_id"].as_str();
        let group = if thread { parent.and_then(|p| self.channels.get(p)).and_then(|p| p["parent_id"].as_str()) } else { parent };
        let may = self.allowed(server, who.id, c);
        let mut extra = json!({ "server": server, "order": c["position"].as_i64().unwrap_or(0) });
        let mut say = |k: &str, v: Value| extra[k] = v;
        if let Some(group) = group {
            say("group", json!(group));
        }
        if may & VIEW == 0 {
            say("hidden", json!(true));
        }
        let shut = c["thread_metadata"]["locked"] == true && may & (1 << 34) == 0;
        if shut || may & (if thread { SEND_IN_THREADS } else { SEND }) == 0 {
            say("closed", json!(true));
        }
        if thread {
            say("parent", json!(parent));
            say("joined", json!(self.joined.contains(id)));
            if c["thread_metadata"]["archived"] == true {
                say("over", json!(true));
            }
        }
        if kind == "forum" {
            say("tags", tags_of(c));
        }
        // Muted by itself, or with its channel, its group, or the whole server.
        let above = [thread.then_some(parent).flatten(), group].into_iter().flatten().map(|p| muted_until(over(&self.settings, p))).find(|m| *m != 0);
        let own = muted_until(over(&self.settings, id));
        let muted = if own != 0 { own } else { above.unwrap_or_else(|| muted_until(&self.settings)) };
        if own == 0 && muted != 0 {
            say("muted_with", json!(if above.is_some() { "group" } else { "server" }));
        }
        Some(NewChat {
            id: id.into(),
            name,
            kind: kind.into(),
            place: Some(self.name.clone()),
            about: c["topic"].as_str().map(str::to_string),
            muted_until: Some(muted),
            extra: Some(extra),
            ..NewChat::default()
        })
    }

    /// The server as the window's list of servers has it.
    pub(super) fn place(&self, server: &str, who: &Who<'_>) -> Place {
        let mut groups: Vec<&Value> = self.channels.values().filter(|c| c["type"].as_u64() == Some(4)).collect();
        groups.sort_by_key(|c| c["position"].as_i64().unwrap_or(0));
        let groups: Vec<Value> = groups.iter().map(|c| json!({ "id": c["id"], "name": c["name"], "muted_until": muted_until(over(&self.settings, c["id"].as_str().unwrap_or_default())) })).collect();
        let roles: serde_json::Map<String, Value> = self.roles.iter().filter(|r| r.id != server).map(|r| (r.id.clone(), json!({ "name": r.name, "color": r.color, "named": r.mentionable }))).collect();
        let emoji: Vec<Value> = self
            .emoji
            .iter()
            .filter_map(|e| {
                let moving = e["animated"] == true;
                let roles = e["roles"].as_array().filter(|r| !r.is_empty());
                let theirs = roles.is_none_or(|r| r.iter().filter_map(Value::as_str).any(|r| self.mine.iter().any(|m| m == r)));
                Some(json!({ "id": e["id"].as_str()?, "name": e["name"].as_str()?, "moving": moving, "usable": e["available"] != false && theirs && (!moving || who.nitro) }))
            })
            .collect();
        Place {
            id: server.into(),
            name: self.name.clone(),
            position: self.position,
            said: json!({
                "icon": self.icon, "folder": self.folder, "groups": groups, "roles": roles, "mine": self.mine, "emoji": emoji, "anywhere": who.nitro,
                "muted_until": muted_until(&self.settings), "owner": self.owner == who.id,
            }),
        }
    }
}

/// A forum's tags, which its posts are sorted by.
fn tags_of(c: &Value) -> Value {
    c["available_tags"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let emoji = match (t["emoji_id"].as_str(), t["emoji_name"].as_str()) {
                (Some(id), name) => json!(format!("<:{}:{id}>", name.unwrap_or("tag"))),
                (None, name) => json!(name),
            };
            json!({ "id": t["id"], "name": t["name"], "emoji": emoji, "guarded": t["moderated"] == true })
        })
        .collect()
}

/// Where each server stands, and the folder it is in: the person's order; those they never moved come first, as in
/// Discord, where a server just joined stands at the top.
fn order_of(settings: &Value) -> HashMap<String, (i64, Value)> {
    let mut out = HashMap::new();
    let mut place = 0;
    for f in settings["guild_folders"].as_array().into_iter().flatten() {
        let folder = if f["id"].is_null() { Value::Null } else { json!({ "id": f["id"].to_string().trim_matches('"'), "name": f["name"], "color": f["color"] }) };
        for id in f["guild_ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            out.insert(id.to_string(), (place, folder.clone()));
            place += 1;
        }
    }
    if out.is_empty() {
        out.extend(settings["guild_positions"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate().map(|(i, id)| (id.to_string(), (i as i64, Value::Null))));
    }
    out
}

/// What one of the Gateway's events changed, for the store.
#[derive(Default)]
pub(super) struct Changes {
    pub places: Vec<Place>,
    pub chats: Vec<NewChat>,
}

impl Shared {
    /// The servers' order and whether the person has Nitro, from READY.
    pub(super) fn furnished(&self, ready: &Value) {
        let mut s = self.lock();
        s.nitro = ready["user"]["premium_type"].as_u64().unwrap_or(0) > 0;
        s.own = ready["private_channels"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str()).map(str::to_string).collect();
        put_in_order(&mut s.guilds, &ready["user_settings"]);
    }

    /// Every server and every channel of theirs, as they are known now.
    pub(super) fn all(&self, me: &str) -> Changes {
        let ids: Vec<String> = self.lock().guilds.keys().cloned().collect();
        let mut out = Changes::default();
        for id in ids {
            let one = self.worked_out(&id, me);
            out.places.extend(one.places);
            out.chats.extend(one.chats);
        }
        out.places.sort_by_key(|p| p.position);
        out
    }

    /// A server and those of its channels that are not as they were last told.
    pub(super) fn worked_out(&self, server: &str, me: &str) -> Changes {
        let mut s = self.lock();
        let who = Who { id: me, nitro: s.nitro };
        let Some(g) = s.guilds.get_mut(server) else { return Changes::default() };
        let mut all: Vec<NewChat> = g.channels.values().filter_map(|c| g.chat_of(server, &who, c)).collect();
        // The channels first: a thread's is there before it.
        all.sort_by_key(|c| (c.extra.as_ref().is_some_and(|e| e["parent"].is_string()), c.kind == "voice", c.extra.as_ref().and_then(|e| e["order"].as_i64())));
        all.retain(|c| g.told.get(&c.id) != Some(c));
        for c in &all {
            g.told.insert(c.id.clone(), c.clone());
        }
        let place = g.place(server, &who);
        let places = if g.said.as_ref() == Some(&place) { Vec::new() } else { vec![place.clone()] };
        g.said = Some(place);
        Changes { places, chats: all }
    }

    /// Every channel of a server that is no thread: another one that was kept is no more.
    pub(super) fn channels(&self) -> Vec<(String, Vec<String>)> {
        self.lock().guilds.iter().filter(|(_, g)| !g.channels.is_empty()).map(|(id, g)| (id.clone(), g.channels.iter().filter(|(_, c)| !is_thread(c)).map(|(id, _)| id.clone()).collect())).collect()
    }

    /// The newest message of a channel that Discord named.
    pub(super) fn newest(&self, channel: &str) -> Option<u64> {
        self.lock().guilds.values().find_map(|g| g.channels.get(channel))?["last_message_id"].as_str()?.parse().ok()
    }

    /// The person's roles in every server: a message that names one names them.
    pub(super) fn my_roles(&self) -> HashSet<String> {
        self.lock().guilds.values().flat_map(|g| g.mine.iter().cloned()).collect()
    }

    /// Whether the person asked Discord to leave out what names everyone, or a role, in a server.
    pub(super) fn left_out(&self, server: &str) -> (bool, bool) {
        self.lock().guilds.get(server).map_or((false, false), |g| (g.settings["suppress_everyone"] == true, g.settings["suppress_roles"] == true))
    }

    /// A channel as a chat, where its server is known.
    pub(super) fn chat(&self, channel: &str, me: &str) -> Option<NewChat> {
        let s = self.lock();
        let (server, g) = s.guilds.iter().find(|(_, g)| g.channels.contains_key(channel))?;
        g.chat_of(server, &Who { id: me, nitro: s.nitro }, &g.channels[channel])
    }

    /// A thread or a post that was found or made, which no event told of: known from now on, and as the store is told of it.
    pub(super) fn learnt(&self, channel: &Value, joined: bool, me: &str) -> Option<Value> {
        let mut s = self.lock();
        let who = Who { id: me, nitro: s.nitro };
        let id = channel["id"].as_str()?.to_string();
        let parent = channel["parent_id"].as_str().unwrap_or_default();
        let server = match channel["guild_id"].as_str() {
            Some(server) => server.to_string(),
            None => s.guilds.iter().find(|(_, g)| g.channels.contains_key(parent))?.0.clone(),
        };
        let g = s.guilds.get_mut(&server)?;
        if joined {
            g.joined.insert(id.clone());
        }
        g.channels.insert(id.clone(), channel.clone());
        let chat = g.chat_of(&server, &who, channel)?;
        g.told.insert(id, chat.clone());
        Some(super::look::said_of(&chat))
    }

    /// Takes in what an event says of a server, its channels, its roles or the person's settings. Answers the server it
    /// changed; none where it says nothing of one.
    pub(super) fn take(&self, name: &str, d: &Value, me: &str) -> Option<String> {
        let mut s = self.lock();
        if name == "USER_SETTINGS_UPDATE" {
            if d["guild_folders"].is_array() || d["guild_positions"].is_array() {
                put_in_order(&mut s.guilds, d);
            }
            return None;
        }
        let server = d["guild_id"].as_str().or_else(|| d["id"].as_str().filter(|_| name == "GUILD_UPDATE"))?.to_string();
        let g = s.guilds.get_mut(&server)?;
        match name {
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                let id = d["id"].as_str()?.to_string();
                // One the person began, or was added to, is among theirs.
                if name == "THREAD_CREATE" && (d["member"].is_object() || d["owner_id"] == me) {
                    g.joined.insert(id.clone());
                }
                g.channels.insert(id, d.clone());
            }
            "CHANNEL_DELETE" | "THREAD_DELETE" => {
                let id = d["id"].as_str()?;
                g.channels.remove(id);
                g.told.remove(id);
            }
            "THREAD_LIST_SYNC" => {
                for t in d["threads"].as_array().into_iter().flatten() {
                    let Some(id) = t["id"].as_str() else { continue };
                    g.channels.insert(id.to_string(), t.clone());
                }
                g.joined.extend(d["members"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).map(str::to_string));
            }
            "THREAD_MEMBER_UPDATE" => {
                g.joined.insert(d["id"].as_str()?.to_string());
            }
            "THREAD_MEMBERS_UPDATE" => {
                let id = d["id"].as_str()?;
                if d["added_members"].as_array().into_iter().flatten().any(|m| m["user_id"] == me) {
                    g.joined.insert(id.to_string());
                }
                if d["removed_member_ids"].as_array().into_iter().flatten().any(|m| m == me) {
                    g.joined.remove(id);
                }
            }
            "GUILD_UPDATE" => {
                if let Some(name) = d["name"].as_str() {
                    g.name = name.to_string();
                }
                if d.get("icon").is_some() {
                    g.icon = d["icon"].as_str().map(str::to_string);
                }
                if let Some(owner) = d["owner_id"].as_str() {
                    g.owner = owner.to_string();
                }
                if let Some(roles) = d["roles"].as_array() {
                    g.roles = roles.iter().filter_map(Role::of).collect();
                }
            }
            "GUILD_EMOJIS_UPDATE" => g.emoji = d["emojis"].as_array().cloned().unwrap_or_default(),
            "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE" => {
                let role = Role::of(&d["role"])?;
                g.roles.retain(|r| r.id != role.id);
                g.roles.push(role);
            }
            "GUILD_ROLE_DELETE" => g.roles.retain(|r| d["role_id"] != r.id.as_str()),
            "GUILD_MEMBER_UPDATE" if d["user"]["id"] == me => {
                g.mine = d["roles"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            }
            "USER_GUILD_SETTINGS_UPDATE" => g.settings = d.clone(),
            _ => return None,
        }
        Some(server)
    }

    /// A server the person is no longer in.
    pub(super) fn left(&self, server: &str) {
        self.lock().guilds.remove(server);
    }

    /// Whether this is one of the person's own chats, a direct message or a group.
    pub(super) fn is_own(&self, chat: &str) -> bool {
        self.lock().own.contains(chat)
    }
    pub(super) fn own(&self, chat: &str) {
        self.lock().own.insert(chat.to_string());
    }

    /// The roles, and everyone, that a message in a channel may name: those Discord lets anyone name, or all of them for
    /// one who may name everyone.
    pub(super) fn nameable(&self, channel: &str, me: &str) -> Vec<Value> {
        let s = self.lock();
        let Some((server, g)) = s.guilds.iter().find(|(_, g)| g.channels.contains_key(channel)) else { return Vec::new() };
        let all = g.may_name_everyone(server, me, channel);
        let mut roles: Vec<&Role> = g.roles.iter().filter(|r| r.id != *server && (all || r.mentionable)).collect();
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        let mut out: Vec<Value> = roles.iter().map(|r| json!({ "id": r.id, "name": r.name, "kind": "role", "color": r.color })).collect();
        if all {
            out.push(json!({ "id": "everyone", "name": "everyone", "kind": "all" }));
            out.push(json!({ "id": "here", "name": "here", "kind": "all" }));
        }
        out
    }
}

fn put_in_order(guilds: &mut HashMap<String, Guild>, settings: &Value) {
    let order = order_of(settings);
    for (id, g) in guilds.iter_mut() {
        let (position, folder) = order.get(id).cloned().unwrap_or((-1, Value::Null));
        g.position = position;
        g.folder = folder;
    }
}

#[cfg(test)]
mod tests {
    use super::super::members::{Servers, guilds_of};
    use super::*;

    fn ready() -> Value {
        json!({
            "user": { "id": "7", "premium_type": 0 },
            "user_settings": { "guild_folders": [{ "id": 5, "name": "Birds", "color": 3447003, "guild_ids": ["2", "1"] }, { "id": null, "guild_ids": ["3"] }] },
            "user_guild_settings": { "entries": [
                { "guild_id": "1", "muted": false, "channel_overrides": [{ "channel_id": "10", "muted": true, "mute_config": { "end_time": null } }] },
                { "guild_id": "2", "muted": true, "mute_config": { "end_time": "2030-01-01T00:00:00Z" } },
            ] },
            "guilds": [
                { "id": "1", "name": "Heron Watch", "owner_id": "9", "icon": "abc",
                  "roles": [
                    { "id": "1", "name": "@everyone", "permissions": "3072" },
                    { "id": "20", "name": "Wardens", "permissions": "0", "position": 2, "mentionable": true },
                    { "id": "21", "name": "Keepers", "permissions": "131072", "position": 3 },
                  ],
                  "members": [{ "user": { "id": "7" }, "roles": ["20"] }],
                  "emojis": [{ "id": "55", "name": "heron" }, { "id": "56", "name": "flap", "animated": true }, { "id": "57", "name": "keys", "roles": ["21"] }],
                  "channels": [
                    { "id": "10", "type": 4, "name": "Sightings", "position": 1 },
                    { "id": "11", "type": 0, "name": "ponds", "parent_id": "10", "position": 2, "topic": "Seen at the ponds" },
                    { "id": "12", "type": 0, "name": "news", "position": 0, "permission_overwrites": [{ "id": "1", "deny": "2048", "allow": "0" }] },
                    { "id": "13", "type": 0, "name": "staff", "permission_overwrites": [{ "id": "1", "deny": "1024" }] },
                    { "id": "14", "type": 0, "name": "wardens", "permission_overwrites": [{ "id": "1", "deny": "1024" }, { "id": "20", "allow": "1024" }] },
                    { "id": "15", "type": 15, "name": "questions", "available_tags": [{ "id": "90", "name": "Nests", "emoji_name": "🪺" }] },
                  ],
                  "threads": [{ "id": "16", "type": 11, "name": "Two at the north pond", "parent_id": "11" }],
                },
                { "id": "2", "properties": { "name": "Marsh", "owner_id": "7" }, "roles": [], "channels": [{ "id": "30", "type": 0, "name": "all" }] },
                { "id": "3", "name": "Alone", "channels": [] },
                { "id": "4", "name": "Just joined", "channels": [] },
            ],
        })
    }

    fn shared() -> Shared {
        let (shared, _ops) = Shared::new(&Servers::default());
        shared.ready(&ready(), "7");
        shared
    }

    #[test]
    fn servers_stand_in_the_persons_order_with_their_folders_groups_roles_and_emoji() {
        let shared = shared();
        let all = shared.all("7");
        assert_eq!(all.places.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Just joined", "Marsh", "Heron Watch", "Alone"]);
        let heron = &all.places[2].said;
        assert_eq!((heron["folder"]["name"].as_str(), heron["icon"].as_str()), (Some("Birds"), Some("abc")));
        assert_eq!(heron["groups"][0]["name"], "Sightings");
        assert_eq!(heron["roles"]["20"]["name"], "Wardens");
        assert!(heron["roles"].get("1").is_none(), "everyone is no role to show");
        assert_eq!(heron["emoji"].as_array().unwrap().iter().map(|e| e["usable"] == true).collect::<Vec<_>>(), [true, false, false], "a moving one needs Nitro, another a role");
        assert!(all.places[3].said["folder"].is_null());

        let of = |id: &str| all.chats.iter().find(|c| c.id == id).cloned().unwrap();
        let extra = |id: &str| of(id).extra.unwrap();
        assert!(all.chats.iter().all(|c| c.id != "10"), "a group is no chat");
        assert_eq!((of("11").name.as_str(), of("11").about.as_deref(), of("11").place.as_deref()), ("#ponds", Some("Seen at the ponds"), Some("Heron Watch")));
        assert_eq!((extra("11")["group"].as_str(), extra("11")["order"].as_i64()), (Some("10"), Some(2)));
        assert_eq!((of("11").muted_until, extra("11")["muted_with"].as_str()), (Some(-1), Some("group")));
        assert_eq!((extra("12")["closed"].as_bool(), extra("11")["closed"].as_bool()), (Some(true), None), "only the first is for reading alone");
        assert_eq!((extra("13")["hidden"].as_bool(), extra("14")["hidden"].as_bool()), (Some(true), None), "a role lets the person see one of the two");
        assert_eq!((of("15").kind.as_str(), extra("15")["tags"][0]["name"].as_str()), ("forum", Some("Nests")));
        assert_eq!((extra("16")["parent"].as_str(), extra("16")["group"].as_str(), extra("16")["joined"].as_bool()), (Some("11"), Some("10"), Some(true)));
        assert_eq!((of("30").muted_until, extra("30")["muted_with"].as_str()), (Some(1_893_456_000_000), Some("server")));
    }

    #[test]
    fn a_change_is_worked_out_and_only_what_changed_is_told() {
        let shared = shared();
        shared.all("7");
        assert!(shared.worked_out("1", "7").chats.is_empty(), "nothing changed");
        // The person is made a keeper of the staff channel.
        let role = json!({ "guild_id": "1", "role": { "id": "20", "name": "Wardens", "permissions": "8" } });
        assert_eq!(shared.take("GUILD_ROLE_UPDATE", &role, "7").as_deref(), Some("1"));
        let now = shared.worked_out("1", "7");
        assert!(now.chats.iter().any(|c| c.id == "13" && c.extra.as_ref().unwrap()["hidden"].is_null()));
        assert!(now.chats.iter().all(|c| c.id != "14"), "one that is as it was is not told again");
        // A channel is muted, on the phone.
        let settings = json!({ "guild_id": "1", "muted": false, "channel_overrides": [{ "channel_id": "12", "muted": true, "mute_config": null }] });
        shared.take("USER_GUILD_SETTINGS_UPDATE", &settings, "7");
        let now = shared.worked_out("1", "7");
        assert_eq!(now.chats.iter().map(|c| (c.id.as_str(), c.muted_until)).collect::<HashMap<_, _>>(), [("12", Some(-1)), ("11", Some(0)), ("16", Some(0))].into());
        // The servers are put in another order.
        assert!(shared.take("USER_SETTINGS_UPDATE", &json!({ "guild_folders": [{ "id": null, "guild_ids": ["1"] }] }), "7").is_none());
        assert_eq!(shared.all("7").places.iter().find(|p| p.id == "1").map(|p| (p.position, p.said["folder"].is_null())), Some((0, true)));
        shared.take("CHANNEL_DELETE", &json!({ "guild_id": "1", "id": "12", "type": 0 }), "7");
        assert!(!shared.channels().iter().find(|(id, _)| id == "1").unwrap().1.contains(&"12".to_string()));
    }

    #[test]
    fn who_may_be_named_is_what_discord_lets_the_person_name() {
        let shared = shared();
        assert_eq!(shared.nameable("11", "7").iter().map(|n| n["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Wardens"]);
        let keeper = json!({ "guild_id": "1", "user": { "id": "7" }, "roles": ["21"] });
        shared.take("GUILD_MEMBER_UPDATE", &keeper, "7");
        assert_eq!(shared.nameable("11", "7").iter().map(|n| n["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Keepers", "Wardens", "everyone", "here"]);
        assert_eq!(guilds_of(&ready(), "7")["1"].mine, ["20"]);
    }
}
