//! Discord's member list (DECISIONS G48), from what Discord documents for a person's account (discord-userdoccers,
//! docs.discord.food, Gateway events, read 2026-12-20). Discord's own app fills its list by a subscription whose
//! payload is not documented (op 37, `GUILD_MEMBER_LIST_UPDATE`: G37), so Demido does not use it. It asks instead:
//!
//! - **Request Guild Members** (op 8) with an empty query and no limit: every member, for a person who may manage
//!   roles, kick or ban there (Discord's own rule), with their presences;
//! - **Search Recent Members** (op 35) for everyone else: the 10,000 who joined most recently, 1,000 at a time;
//! - op 8 with a name typed: up to 100 whose name or nickname starts with it, with their presences.
//!
//! Each answer comes as Guild Members Chunks, told apart by a nonce of Demido's own. The list is laid out as
//! Discord's is: the roles shown apart (hoisted), highest first, then Online, then Offline; a person's name is
//! their nickname there, else their display name. Who is online is what Discord said: in the chunks, at READY and
//! as it changes (a person's account is told of its friends and of those it shares a server with as they speak).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{Error, Result};

/// Discord's permission bits that let a person's account ask for a server's whole list.
pub(super) const ADMINISTRATOR: u64 = 1 << 3;
const LIST_ALL: u64 = (1 << 1) | (1 << 2) | (1 << 28) | ADMINISTRATOR;
/// The most kept of one answer: Discord's own cap for Search Recent Members, used for the whole list too.
pub const MOST: usize = 10_000;
/// How many people seen speaking are remembered per server.
const SEEN: usize = 200;

#[derive(Clone, Debug, Default)]
pub(crate) struct Role {
    pub id: String,
    pub name: String,
    pub position: i64,
    pub hoist: bool,
    pub color: u64,
    pub permissions: u64,
    /// Whether anyone may name it in a message.
    pub mentionable: bool,
}

impl Role {
    pub fn of(r: &Value) -> Option<Role> {
        Some(Role {
            id: r["id"].as_str()?.to_string(),
            name: r["name"].as_str().unwrap_or_default().to_string(),
            position: r["position"].as_i64().unwrap_or(0),
            hoist: r["hoist"].as_bool().unwrap_or(false),
            color: r["colors"]["primary_color"].as_u64().or_else(|| r["color"].as_u64()).unwrap_or(0),
            permissions: bits(&r["permissions"]),
            mentionable: r["mentionable"].as_bool().unwrap_or(false),
        })
    }
}

/// A server as READY tells it, with what Demido saw since.
#[derive(Clone, Debug, Default)]
pub(crate) struct Guild {
    pub name: String,
    pub owner: String,
    pub roles: Vec<Role>,
    /// The person's own roles there.
    pub mine: Vec<String>,
    pub count: Option<u64>,
    /// Its channels, its groups of them and its threads, as Discord says them.
    pub channels: HashMap<String, Value>,
    /// The threads the person is in.
    pub joined: HashSet<String>,
    pub icon: Option<String>,
    pub emoji: Vec<Value>,
    /// What the person muted there, and what they are told of.
    pub settings: Value,
    /// Where it stands among the person's servers, and in which folder.
    pub position: i64,
    pub folder: Value,
    /// What the store was last told of it and of its channels.
    pub said: Option<super::Place>,
    pub told: HashMap<String, super::NewChat>,
}

/// What is known of an account's servers, kept from one connection to the next: one that goes on where the last broke
/// is not told it again.
#[derive(Clone, Default)]
pub(crate) struct Servers(Arc<Mutex<State>>);

#[derive(Default)]
pub(super) struct State {
    pub(super) guilds: HashMap<String, Guild>,
    /// The person's own chats: direct messages and groups.
    pub(super) own: HashSet<String>,
    pub(super) nitro: bool,
    /// The person's friends and the like (DECISIONS G71); none until Discord has said them.
    pub(super) friends: Option<HashMap<String, super::friends::Friend>>,
    /// Who is online, by user id: Discord's status (online, idle, dnd, offline).
    status: HashMap<String, String>,
    /// Chunks awaited, by nonce.
    waiting: HashMap<String, mpsc::UnboundedSender<Value>>,
    seen: HashMap<String, Vec<String>>,
    nonce: u64,
}

impl State {
    /// Whether somebody is online, as Discord last said.
    pub(super) fn status_of(&self, who: &str) -> Option<&str> {
        self.status.get(who).map(String::as_str)
    }
}

/// What the Gateway's listener and the account's REST side share: the servers, who is online, and the way to
/// send the Gateway an op and get its chunks back.
#[derive(Clone)]
pub(crate) struct Shared {
    state: Arc<Mutex<State>>,
    gateway: mpsc::UnboundedSender<Value>,
}

pub(super) fn bits(v: &Value) -> u64 {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_u64()).unwrap_or(0)
}

/// A member's name as the server shows it: their nickname there, their display name, or their username.
pub(crate) fn member_name(m: &Value) -> String {
    m["nick"].as_str().filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| super::discord::name_of(&m["user"]))
}

/// The servers in READY (both of its shapes: the guild's own fields, or under `properties`), with the person's
/// own roles from its `members` or from `merged_members`.
pub(crate) fn guilds_of(ready: &Value, me: &str) -> HashMap<String, Guild> {
    let mut out = HashMap::new();
    for (i, g) in ready["guilds"].as_array().into_iter().flatten().enumerate() {
        let Some(id) = g["id"].as_str() else { continue };
        let field = |k: &str| if g[k].is_null() { g["properties"][k].clone() } else { g[k].clone() };
        let roles = g["roles"].as_array().into_iter().flatten().filter_map(Role::of).collect();
        let own = |list: &Value| {
            list.as_array()
                .into_iter()
                .flatten()
                .find(|m| m["user"]["id"].as_str().or_else(|| m["user_id"].as_str()) == Some(me))
                .map(|m| m["roles"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>())
        };
        let mine = own(&g["members"]).or_else(|| own(&ready["merged_members"][i])).unwrap_or_default();
        let mut guild = Guild {
            name: field("name").as_str().unwrap_or("A server").to_string(),
            owner: field("owner_id").as_str().unwrap_or_default().to_string(),
            roles,
            mine,
            count: g["member_count"].as_u64(),
            channels: ["channels", "threads"].into_iter().flat_map(|k| g[k].as_array().into_iter().flatten()).filter_map(|c| Some((c["id"].as_str()?.to_string(), c.clone()))).collect(),
            ..Guild::default()
        };
        guild.furnish(g, ready);
        out.insert(id.to_string(), guild);
    }
    out
}

impl Guild {
    /// Whether Discord lets the person ask for every member: the owner, or a role that manages roles, kicks, bans
    /// or administers (the @everyone role is the server's own id).
    pub fn may_list_all(&self, id: &str, me: &str) -> bool {
        if !self.owner.is_empty() && self.owner == me {
            return true;
        }
        let perms = self.roles.iter().filter(|r| r.id == id || self.mine.contains(&r.id)).fold(0, |p, r| p | r.permissions);
        perms & LIST_ALL != 0
    }
}

/// Presences in a chunk or in READY: each user's status.
fn statuses(list: &Value) -> impl Iterator<Item = (String, String)> + '_ {
    list.as_array().into_iter().flatten().filter_map(|p| Some((p["user"]["id"].as_str().or_else(|| p["user_id"].as_str())?.to_string(), p["status"].as_str()?.to_string())))
}

/// Members laid out as Discord's list is: the hoisted roles, highest first; then Online; then Offline. Each says
/// its name, its username, its roles' names, its colour (its highest coloured role's), its status and whether it is
/// a bot.
pub(crate) fn groups(guild: &Guild, members: &[Value], status: &HashMap<String, String>) -> Value {
    let mut roles: Vec<&Role> = guild.roles.iter().collect();
    roles.sort_by_key(|r| std::cmp::Reverse(r.position));
    let mut by_group: Vec<(String, u64, Vec<Value>)> = roles.iter().filter(|r| r.hoist).map(|r| (r.name.clone(), r.color, Vec::new())).collect();
    let (mut online, mut offline) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    for m in members {
        let Some(id) = m["user"]["id"].as_str() else { continue };
        if !seen.insert(id.to_string()) {
            continue;
        }
        let theirs: Vec<&Role> = roles.iter().copied().filter(|r| m["roles"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(r.id.as_str())))).collect();
        let st = status.get(id).cloned().unwrap_or_else(|| "offline".into());
        let color = theirs.iter().find(|r| r.color != 0).map(|r| r.color).unwrap_or(0);
        let shown = json!({
            "id": id,
            "name": member_name(m),
            "username": m["user"]["username"],
            "bot": m["user"]["bot"].as_bool().unwrap_or(false),
            "status": st,
            "color": color,
            "roles": theirs.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
        });
        if st == "offline" || st == "invisible" {
            offline.push(shown);
        } else if let Some(top) = theirs.iter().find(|r| r.hoist) {
            if let Some(g) = by_group.iter_mut().find(|(n, _, _)| *n == top.name) {
                g.2.push(shown);
            }
        } else {
            online.push(shown);
        }
    }
    by_group.push(("Online".into(), 0, online));
    by_group.push(("Offline".into(), 0, offline));
    let name = |m: &Value| m["name"].as_str().unwrap_or_default().to_lowercase();
    json!(
        by_group
            .into_iter()
            .filter(|(_, _, m)| !m.is_empty())
            .map(|(n, c, mut m)| {
                m.sort_by_key(name);
                json!({ "name": n, "color": c, "members": m })
            })
            .collect::<Vec<_>>()
    )
}

impl Shared {
    pub fn new(servers: &Servers) -> (Self, mpsc::UnboundedReceiver<Value>) {
        let (gateway, rx) = mpsc::unbounded_channel();
        (Shared { state: servers.0.clone(), gateway }, rx)
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A server the account came to be in since READY, or one that can be reached again: what was known of its place and
    /// of what the person muted there stays.
    pub fn joined(&self, one: &Value, me: &str) {
        let mut s = self.lock();
        for (id, mut new) in guilds_of(one, me) {
            let old = s.guilds.get(&id);
            new.position = old.map_or(-1, |o| o.position);
            new.folder = old.map(|o| o.folder.clone()).unwrap_or_default();
            if new.settings.is_null() {
                new.settings = old.map(|o| o.settings.clone()).unwrap_or_default();
            }
            s.guilds.insert(id, new);
        }
    }

    /// A server's name, where it is known.
    pub fn place(&self, guild: &str) -> Option<String> {
        self.lock().guilds.get(guild).map(|g| g.name.clone())
    }

    /// READY came: the servers, and who is online.
    pub fn ready(&self, d: &Value, me: &str) {
        let mut s = self.lock();
        s.guilds = guilds_of(d, me);
        let mut status: HashMap<String, String> = statuses(&d["presences"]).collect();
        for g in d["guilds"].as_array().into_iter().flatten() {
            status.extend(statuses(&g["presences"]));
        }
        for list in d["merged_presences"]["guilds"].as_array().into_iter().flatten() {
            status.extend(statuses(list));
        }
        status.extend(statuses(&d["merged_presences"]["friends"]));
        s.status = status;
        drop(s);
        self.furnished(d);
        self.befriended(d);
    }

    pub fn presence(&self, who: &str, status: &str) {
        self.lock().status.insert(who.into(), status.into());
    }

    /// Someone spoke in a server: remembered, the newest last.
    pub fn saw(&self, guild: &str, who: &str) {
        let mut s = self.lock();
        let list = s.seen.entry(guild.into()).or_default();
        list.retain(|x| x != who);
        list.push(who.into());
        if list.len() > SEEN {
            list.remove(0);
        }
    }

    /// A chunk came: to whoever waits for its nonce.
    pub fn chunk(&self, d: &Value) {
        let mut s = self.lock();
        s.status.extend(statuses(&d["presences"]));
        if let Some(n) = d["nonce"].as_str()
            && let Some(tx) = s.waiting.get(n)
            && tx.send(d.clone()).is_err()
        {
            s.waiting.remove(n);
        }
    }

    /// The server a chat is in, by the chat's id or the server's own.
    fn guild_of(&self, chat: &str) -> Option<(String, Guild)> {
        let s = self.lock();
        s.guilds.get(chat).map(|g| (chat.to_string(), g.clone())).or_else(|| s.guilds.iter().find(|(_, g)| g.channels.contains_key(chat)).map(|(id, g)| (id.clone(), g.clone())))
    }

    /// Sends an op whose answer is chunks, and gathers them: until the last one, `most` members, or 20 seconds.
    async fn gather(&self, op: u64, mut d: Value, most: usize) -> Result<(Vec<Value>, usize)> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let nonce = {
            let mut s = self.lock();
            s.nonce += 1;
            let n = format!("demido-{}", s.nonce);
            s.waiting.insert(n.clone(), tx);
            n
        };
        d["nonce"] = json!(nonce);
        self.gateway.send(json!({ "op": op, "d": d })).map_err(|_| Error::Net("Discord's Gateway is not connected.".into()))?;
        let mut members = Vec::new();
        let mut chunks = 0;
        let end = tokio::time::Instant::now() + Duration::from_secs(20);
        let result = loop {
            match tokio::time::timeout_at(end, rx.recv()).await {
                Ok(Some(c)) => {
                    chunks += 1;
                    members.extend(c["members"].as_array().cloned().unwrap_or_default());
                    let last = c["chunk_index"].as_u64().unwrap_or(0) + 1 >= c["chunk_count"].as_u64().unwrap_or(1);
                    if last || members.len() >= most {
                        break Ok(());
                    }
                }
                Ok(None) => break Ok(()),
                Err(_) if chunks > 0 => break Ok(()),
                Err(_) => break Err(Error::Net("Discord did not answer for the members in 20 seconds.".into())),
            }
        };
        self.lock().waiting.remove(&nonce);
        result.map(|()| {
            members.truncate(most);
            (members, chunks)
        })
    }

    /// A server's members, as the window lays them out; `q` finds by name, `after` goes on from a page of recent
    /// members (the earliest-joined member's id of the page before).
    pub async fn members(&self, chat: &str, me: &str, q: &str, after: Option<&str>) -> Result<Value> {
        let (guild_id, guild) = self.guild_of(chat).ok_or_else(|| Error::NotFound("This is not a server's channel.".into()))?;
        let q = q.trim();
        let whole = guild.may_list_all(&guild_id, me);
        let (members, how, next) = if !q.is_empty() {
            let (m, _) = self.gather(8, json!({ "guild_id": [guild_id], "query": q, "limit": 100, "presences": true }), 100).await?;
            (m, "search", None)
        } else if whole {
            let (m, _) = self.gather(8, json!({ "guild_id": [guild_id], "query": "", "limit": 0, "presences": true }), MOST).await?;
            (m, "all", None)
        } else {
            match self.gather(35, json!({ "guild_id": guild_id, "query": "", "continuation_token": after }), 1_000).await {
                Ok((m, _)) => {
                    // The next page goes on from the one who joined earliest here.
                    let next = if m.len() >= 1_000 {
                        m.iter().min_by_key(|x| x["joined_at"].as_str().unwrap_or_default().to_string()).and_then(|x| x["user"]["id"].as_str()).map(str::to_string)
                    } else {
                        None
                    };
                    (m, "recent", next)
                }
                // Not answered: those seen speaking there, asked by their ids (op 8 takes up to 100).
                Err(e) => {
                    let seen: Vec<String> = self.seen_in(&guild_id).into_iter().take(100).collect();
                    if seen.is_empty() || after.is_some() {
                        return Err(e);
                    }
                    let (m, _) = self.gather(8, json!({ "guild_id": [guild_id], "user_ids": seen, "presences": true }), 100).await?;
                    (m, "seen", None)
                }
            }
        };
        let status = self.lock().status.clone();
        Ok(json!({
            "server": guild.name,
            "count": guild.count,
            "how": how,
            "shown": members.len(),
            "next": next,
            "groups": groups(&guild, &members, &status),
        }))
    }

    /// Whom a message in a server's channel may name (DECISIONS G65): people whose name begins with some letters, or, with
    /// none, those who spoke there last; then the roles, and everyone, where Discord lets the person name them.
    pub async fn people(&self, chat: &str, me: &str, q: &str) -> Result<Value> {
        let (guild_id, _) = self.guild_of(chat).ok_or_else(|| Error::NotFound("This is not a server's channel.".into()))?;
        let q = q.trim().to_lowercase();
        let ask = if q.is_empty() {
            let seen: Vec<String> = self.seen_in(&guild_id).into_iter().take(20).collect();
            (!seen.is_empty()).then(|| json!({ "guild_id": [guild_id], "user_ids": seen, "presences": false }))
        } else {
            Some(json!({ "guild_id": [guild_id], "query": q, "limit": 20, "presences": false }))
        };
        let found = match ask {
            Some(ask) => self.gather(8, ask, 20).await?.0,
            None => Vec::new(),
        };
        let mut people: Vec<Value> =
            found.iter().filter(|m| m["user"]["id"] != me).map(|m| json!({ "id": m["user"]["id"], "name": member_name(m), "username": m["user"]["username"], "kind": "person" })).collect();
        people.extend(self.nameable(chat, me).into_iter().filter(|r| r["name"].as_str().is_some_and(|n| n.to_lowercase().contains(&q))));
        Ok(json!({ "people": people }))
    }

    /// The people Demido saw speak in a server, newest first (for a model, and when Discord answers nothing).
    pub fn seen_in(&self, guild: &str) -> Vec<String> {
        self.lock().seen.get(guild).map(|l| l.iter().rev().cloned().collect()).unwrap_or_default()
    }
}

impl super::Linked {
    fn discord_only(&self, id: &str) -> Result<()> {
        match self.get(id)?.service.as_str() {
            "discord" => Ok(()),
            _ => Err(Error::Invalid("The member list is Discord's; a group's members are in its details.".into())),
        }
    }

    /// A Discord server's members, laid out as Discord's list is (G48): by a channel of the server or the server.
    pub async fn members(&self, id: &str, chat: &str, q: &str, after: Option<&str>) -> Result<Value> {
        self.discord_only(id)?;
        self.ask(id, json!({ "do": "members", "chat": chat, "q": q, "after": after }), Duration::from_secs(40)).await
    }

    /// A direct message with someone on Discord, opened from the member list, kept and given back.
    pub async fn open_direct(&self, id: &str, user: &str) -> Result<super::Chat> {
        self.discord_only(id)?;
        let answer = self.ask(id, json!({ "do": "open_direct", "id": user }), Duration::from_secs(30)).await?;
        let c = &answer["chat"];
        let chat = super::NewChat { id: c["id"].as_str().unwrap_or_default().into(), name: c["name"].as_str().unwrap_or_default().into(), kind: "direct".into(), ..super::NewChat::default() };
        self.heard(id, super::Heard::Chats(vec![chat.clone()]))?;
        self.chats(id)?.into_iter().find(|c| c.id == chat.id).ok_or_else(|| Error::NotFound("The chat was not kept.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Value {
        json!({
            "guilds": [{
                "id": "g1", "name": "Heron Watch", "owner_id": "1", "member_count": 4,
                "channels": [{ "id": "c-gen" }],
                "roles": [
                    { "id": "g1", "name": "@everyone", "position": 0, "permissions": "1024" },
                    { "id": "r-mod", "name": "Wardens", "position": 2, "hoist": true, "color": 3447003, "permissions": "268435456" },
                    { "id": "r-fan", "name": "Fans", "position": 1, "color": 15844367, "permissions": "0" },
                ],
                "members": [{ "user": { "id": "7" }, "roles": ["r-fan"] }],
            }, {
                "id": "g2", "properties": { "name": "Marsh", "owner_id": "7" }, "roles": [], "members": [],
            }]
        })
    }

    #[test]
    fn who_may_ask_for_every_member_is_discords_rule() {
        let g = guilds_of(&ready(), "7");
        assert_eq!(g["g1"].name, "Heron Watch");
        assert_eq!(g["g2"].name, "Marsh", "the shape with properties is read too");
        assert!(!g["g1"].may_list_all("g1", "7"), "a fan only");
        assert!(g["g2"].may_list_all("g2", "7"), "the owner");
        let mut warden = g["g1"].clone();
        warden.mine = vec!["r-mod".into()];
        assert!(warden.may_list_all("g1", "7"), "manages roles");
        let mut everyone_bans = g["g1"].clone();
        everyone_bans.roles[0].permissions = 4;
        assert!(everyone_bans.may_list_all("g1", "7"), "@everyone's permissions count");
    }

    #[test]
    fn members_are_laid_out_as_discords_list_hoisted_roles_then_online_then_offline() {
        let g = &guilds_of(&ready(), "7")["g1"];
        let members = [
            json!({ "user": { "id": "2", "username": "mary" }, "nick": "Warden Mary", "roles": ["r-mod", "r-fan"] }),
            json!({ "user": { "id": "3", "username": "percy", "global_name": "Percy" }, "roles": ["r-fan"] }),
            json!({ "user": { "id": "4", "username": "ada" }, "roles": [] }),
            json!({ "user": { "id": "5", "username": "heronbot", "bot": true }, "roles": ["r-mod"] }),
            json!({ "user": { "id": "3", "username": "percy" }, "roles": [] }),
        ];
        let status: HashMap<String, String> = [("2", "online"), ("3", "idle"), ("5", "offline")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        let out = groups(g, &members, &status);
        let laid: Vec<(&str, Vec<&str>)> =
            out.as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap(), x["members"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect())).collect();
        assert_eq!(laid, [("Wardens", vec!["Warden Mary"]), ("Online", vec!["Percy"]), ("Offline", vec!["ada", "heronbot"])]);
        assert_eq!(out[0]["members"][0]["color"], 3447003, "the highest coloured role's colour");
        assert_eq!(out[1]["members"][0]["color"], 15844367);
        assert_eq!(out[2]["members"][1]["bot"], true);
    }

    #[tokio::test]
    async fn chunks_are_gathered_by_their_nonce_until_the_last() {
        let (shared, mut gw) = Shared::new(&Servers::default());
        shared.ready(&ready(), "7");
        let s2 = shared.clone();
        let answering = tokio::spawn(async move {
            let op = gw.recv().await.unwrap();
            assert_eq!(op["op"], 35, "a fan asks for the recent members");
            let nonce = op["d"]["nonce"].as_str().unwrap().to_string();
            s2.chunk(&json!({ "nonce": "someone-else", "members": [{ "user": { "id": "99" } }], "chunk_index": 0, "chunk_count": 1 }));
            s2.chunk(&json!({ "nonce": nonce, "members": [{ "user": { "id": "3", "username": "percy" }, "roles": [] }], "chunk_index": 0, "chunk_count": 1, "presences": [{ "user": { "id": "3" }, "status": "online" }] }));
            let op = gw.recv().await.unwrap();
            assert_eq!((op["op"].as_u64(), op["d"]["query"].as_str(), op["d"]["limit"].as_u64()), (Some(8), Some("pe"), Some(100)));
            let nonce = op["d"]["nonce"].as_str().unwrap().to_string();
            for i in 0..2 {
                s2.chunk(&json!({ "nonce": nonce, "members": [{ "user": { "id": format!("p{i}"), "username": format!("pe{i}") } }], "chunk_index": i, "chunk_count": 2 }));
            }
        });
        let got = shared.members("c-gen", "7", "", None).await.unwrap();
        assert_eq!((got["how"].as_str(), got["shown"].as_u64(), got["server"].as_str()), (Some("recent"), Some(1), Some("Heron Watch")));
        assert_eq!(got["groups"][0]["name"], "Online", "its presence came in the chunk");
        let found = shared.members("g1", "7", "pe", None).await.unwrap();
        assert_eq!((found["how"].as_str(), found["shown"].as_u64()), (Some("search"), Some(2)));
        answering.await.unwrap();
        assert!(shared.members("dm-1", "7", "", None).await.unwrap_err().to_string().contains("not a server"));
    }
}
