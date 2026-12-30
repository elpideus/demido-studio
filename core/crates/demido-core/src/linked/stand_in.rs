//! What the window's trial shows beside what the tests need (`DEMIDO_DEV_LINKED=stand-in`, development builds only): a
//! long Telegram group, so that a page can be asked for anywhere in it, and a WhatsApp group whose messages disappear,
//! with members, mentions, ticks by person and people who ask to join. Everything in it is made up, and dated back from
//! the moment the trial began.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::Line;
use super::more::line_json;

const MINUTE: i64 = 60_000;
/// Telegram's long group: a big one, whose messages are numbered by themselves.
pub const SURVEY: &str = "-1000000000600";
/// WhatsApp's group whose messages disappear after a week.
pub const CREW: &str = "120363000000000300@g.us";

const PEOPLE: [(&str, &str, &str); 6] =
    [("100", "Charles", "charles"), ("300", "Grace", "grace_h"), ("301", "Mary", "mary"), ("302", "Alan", ""), ("303", "Barbara", "barbara_l"), ("304", "Edsger", "")];
const TALK: [&str; 12] = [
    "Two on the island this morning.",
    "The reeds are very low this year.",
    "Has anyone seen the grey one since Sunday?",
    "I left the logbook in the hide.",
    "Fog until ten, then clear.",
    "The gate squeaks again.",
    "Counting starts at seven.",
    "Bring the long lens, the light is good.",
    "Three nests in the alders, all quiet.",
    "The path by the weir is under water.",
    "Nothing at the south pool.",
    "Somebody has mended the bench. Thank you!",
];

/// A made-up time of the tests, small numbers all, as so long before the trial began.
pub fn dated(since: i64, at: i64) -> i64 {
    if since == 0 || at > 1_000_000 { at } else { since - (2_000 - at) * MINUTE }
}

/// Telegram's long group: 420 messages in five weeks, the oldest first.
pub fn survey(since: i64) -> Vec<Line> {
    const MANY: i64 = 420;
    let mut lines: Vec<Line> = (1..=MANY)
        .map(|i| {
            let (who, name, _) = PEOPLE[(i * 5 % 6) as usize];
            let mine = i % 9 == 4;
            Line {
                chat: SURVEY.into(),
                id: i.to_string(),
                from_id: if mine { "42".into() } else { who.into() },
                from_name: if mine { "Ada".into() } else { name.into() },
                mine,
                state: mine.then(|| "read".to_string()),
                text: TALK[(i * 7 % 12) as usize].into(),
                at: since - (MANY - i) * 120 * MINUTE - 5 * MINUTE,
                ..Line::default()
            }
        })
        .collect();
    let mut change = |id: i64, with: &dyn Fn(&mut Line)| with(&mut lines[id as usize - 1]);
    change(3, &|l| {
        l.text = "We count on the first Saturday of each month. Meet at the north gate at seven.".into();
        l.pinned = true;
    });
    for (n, id) in [40, 41, 120, 260, 330, 405].into_iter().enumerate() {
        change(id, &|l| l.media = Some(json!({ "kind": "image", "mime": "image/jpeg", "size": 48_000, "width": 1200, "height": if n % 2 == 0 { 800 } else { 1500 }, "preview": "m" })));
    }
    change(90, &|l| l.media = Some(json!({ "kind": "document", "mime": "application/pdf", "size": 182_000, "name": "count-in-october.pdf" })));
    change(210, &|l| l.media = Some(json!({ "kind": "voice", "mime": "audio/ogg", "size": 9_000, "seconds": 11 })));
    change(150, &|l| l.text = "The tide tables: https://example.org/tides".into());
    change(412, &|l| {
        l.text = "Is this still the plan?".into();
        l.quote = Some(json!({ "id": "3", "from_id": "100", "text": "We count on the first Saturday of each month. Meet at the north gate at seven." }));
        (l.mine, l.from_id, l.from_name, l.state) = (false, "300".into(), "Grace".into(), None);
    });
    change(415, &|l| {
        l.text = "@ada could you bring the scope? It is the only good one we have.".into();
        l.extra = Some(json!({ "for_me": true, "entities": [{ "kind": "mention", "offset": 0, "length": 4 }] }));
        (l.mine, l.from_id, l.from_name, l.state) = (false, "301".into(), "Mary".into(), None);
    });
    change(419, &|l| {
        l.text = "I can.".into();
        (l.mine, l.from_id, l.from_name, l.state) = (true, "42".into(), "Ada".into(), Some("read".into()));
    });
    change(420, &|l| {
        l.text = "Thank you, that saves the day.".into();
        (l.mine, l.from_id, l.from_name, l.state) = (false, "301".into(), "Mary".into(), None);
    });
    lines
}

/// Whom the long group holds, as Telegram lists its members.
pub fn members() -> Value {
    let them = PEOPLE.iter().enumerate().map(|(i, (id, name, _))| json!({ "id": id, "name": name, "admin": i == 0 }));
    them.chain([json!({ "id": "42", "name": "Ada", "admin": false })]).collect()
}

/// What Telegram answers about any place of a chat: the messages around one, after one, the first of a day; those found;
/// whom one may name; who read one. `None`: it is not asked here.
pub fn telegram(history: &HashMap<String, Vec<Line>>, what: &Value) -> Option<Value> {
    let all = history.get(what["chat"].as_str()?)?;
    let id = |k: &str| what[k].as_str().and_then(|i| i.parse::<i64>().ok());
    let of = |l: &Line| l.id.parse::<i64>().unwrap_or(0);
    let page = super::history::PAGE;
    let said = |some: &[&Line]| some.iter().map(|l| line_json(l)).collect::<Vec<_>>();
    match what["do"].as_str()? {
        "around" => {
            let at = id("id")?;
            let (before, after): (Vec<&Line>, Vec<&Line>) = all.iter().partition(|l| of(l) < at);
            let some: Vec<&Line> = before.iter().skip(before.len().saturating_sub(page)).chain(after.iter().take(page)).copied().collect();
            Some(json!({ "lines": said(&some), "more": before.len() > page, "newer": after.len() > page }))
        }
        "newer" => {
            let after: Vec<&Line> = all.iter().filter(|l| of(l) > id("id").unwrap_or(0)).collect();
            Some(json!({ "lines": said(&after[..after.len().min(page)]), "more": true, "newer": after.len() > page }))
        }
        "at" => Some(json!({ "lines": all.iter().find(|l| l.at >= what["at"].as_i64().unwrap_or(0)).map(line_json).into_iter().collect::<Vec<_>>() })),
        "find" => {
            let q = what["q"].as_str().unwrap_or_default().to_lowercase();
            let kind = |l: &Line| l.media.as_ref().and_then(|m| m["kind"].as_str()).unwrap_or_default().to_string();
            let is = |l: &&Line| match what["kind"].as_str().unwrap_or_default() {
                "photos" => ["image", "video"].contains(&kind(l).as_str()),
                "files" => kind(l) == "document",
                "voice" => kind(l) == "voice",
                "music" => kind(l) == "audio",
                "links" => l.text.contains("https://"),
                "named" => l.extra.as_ref().is_some_and(|e| e["for_me"] == true),
                _ => true,
            };
            let found: Vec<&Line> = all.iter().rev().filter(is).filter(|l| l.text.to_lowercase().contains(&q)).collect();
            let older: Vec<&Line> = found.iter().filter(|l| id("before").is_none_or(|b| of(l) < b)).copied().collect();
            Some(json!({ "lines": said(&older[..older.len().min(page)]), "more": older.len() > page, "total": found.len() }))
        }
        "people" => {
            let q = what["q"].as_str().unwrap_or_default().to_lowercase();
            let them = PEOPLE.iter().filter(|(_, name, user)| name.to_lowercase().starts_with(&q) || user.starts_with(&q));
            Some(json!({ "people": them.map(|(id, name, user)| json!({ "id": id, "name": name, "username": Some(user).filter(|u| !u.is_empty()), "kind": "person" })).collect::<Vec<_>>() }))
        }
        "read_by" => {
            let at = all.iter().find(|l| Some(of(l)) == id("id"))?.at;
            Some(json!({ "read": [{ "id": "300", "name": "Grace", "at": at + 4 * MINUTE }, { "id": "301", "name": "Mary", "at": at + 9 * MINUTE }] }))
        }
        _ => None,
    }
}

/// WhatsApp's group whose messages disappear, a chat muted for a while, and the favourites, as the helper says them.
pub fn crew(since: i64) -> Vec<Value> {
    let jid = |n: &str| format!("1555000{n}@s.whatsapp.net");
    let (ada, charles, mary) = (jid("1"), jid("2"), jid("3"));
    let said = |id: &str, from: &str, name: &str, minutes: i64, text: &str, more: Value| {
        let mut v = json!({
            "event": "message", "chat": CREW, "chat_name": "Saturday crew", "kind": "group", "id": id, "from_id": from, "from_name": name, "mine": from == ada,
            "text": text, "at": since - minutes * MINUTE, "raw": "cmF3", "lasts": 604_800,
        });
        for (k, x) in more.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        v
    };
    let receipt = |state: &str, who: &str, minutes: i64| json!({ "event": "receipt", "chat": CREW, "ids": ["c3"], "state": state, "who": who, "at": since - minutes * MINUTE });
    vec![
        json!({ "event": "chat", "id": CREW, "name": "Saturday crew", "kind": "group", "about": "Gloves, boots, and a flask.", "lasting": 604_800,
                "members": [{ "id": ada, "name": "Ada", "admin": true }, { "id": charles, "name": "Charles", "admin": true }, { "id": mary, "name": "Mary", "admin": false }],
                "extra": { "only_admins_write": false, "only_admins_edit": true, "everyone_adds": false, "asks_to_join": true } }),
        said("c1", &charles, "Charles", 400, "The key is under the blue pot.", json!({ "stays": true, "lasts": null })),
        said("c2", &mary, "Mary", 395, "Found it, thank you.", json!({})),
        said("c3", &ada, "Ada", 390, "I bring the scope and the long ladder.", json!({ "state": "sent" })),
        receipt("delivered", &charles, 389),
        receipt("delivered", &mary, 380),
        receipt("read", &charles, 370),
        said("c4", &mary, "Mary", 30, "@15550001 could you also bring rope? @15550002 has none.", json!({ "extra": { "mentions": [ada, charles], "for_me": true } })),
        said("c5", &charles, "Charles", 12, "_Seven_ at the *north gate*, then.", json!({})),
        json!({ "event": "chat_state", "id": "120363000000000102@g.us", "muted_until": since + 480 * MINUTE }),
        json!({ "event": "favourites", "chats": [["15550002@s.whatsapp.net", "999@lid"], [CREW]] }),
    ]
}

/// Those who ask to join it.
pub fn requests(since: i64) -> Value {
    json!([{ "id": "15550021@s.whatsapp.net", "at": since - 90 * MINUTE }, { "id": "15550022@s.whatsapp.net", "at": since - 20 * MINUTE }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tests_own_times_stay_and_a_trials_are_of_today() {
        assert_eq!(dated(0, 1_300), 1_300);
        let now = crate::now_ms();
        let at = dated(now, 1_300);
        assert!(at < now && now - at < 24 * 60 * MINUTE, "within the day before");
        // A time of its own is left.
        assert_eq!(dated(now, now - 5), now - 5);
        assert!(survey(now).windows(2).all(|w| w[0].at < w[1].at) && survey(now).last().unwrap().at < now);
    }
}
