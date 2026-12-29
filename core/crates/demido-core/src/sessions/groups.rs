//! The person's groups of sessions (DECISIONS S1), and a session's tags (S13).
//!
//! A group has a name, a place in the list, and is open or folded; a session is in one or in none. One level.
//! A tag is a word or two, in lower case. The model gives a session its first ones (`chat::naming`); the person's
//! replace them and are never touched again.

use serde::Serialize;
use utoipa::ToSchema;

use super::find::fold;
use super::{Session, Sessions};
use crate::{Error, Result, now_ms};

const NAME_AT_MOST: usize = 60;
pub const TAGS_AT_MOST: usize = 8;
pub const TAG_AT_MOST: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = SessionGroup)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Its sessions are shown under it. Folded, only its name is.
    pub open: bool,
    /// Its place among the groups, from 1.
    pub position: u32,
}

/// A tag as it is kept: lower case, one space between its words, without its `#`. `None`: nothing is left of it.
pub fn tag_from(text: &str) -> Option<String> {
    let kept: String =
        text.trim().trim_start_matches('#').chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '.' | '+' | '#' | '\'' | '&' | '/') { c } else { ' ' }).flat_map(char::to_lowercase).collect();
    let tag = kept.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(['-', '.', '/', '&', '\'']).trim().to_string();
    (!tag.is_empty()).then_some(tag)
}

/// What two tags are compared by: without accents, hyphens or a plural's ending, so that "Recipes" is "recipe".
pub fn tag_key(tag: &str) -> String {
    /// Words whose last letter is not a plural's, beside a word that would be taken for theirs.
    const AS_THEY_ARE: [&str; 2] = ["https", "windows"];
    let mut key = fold(tag).replace('-', " ");
    if AS_THEY_ARE.contains(&key.as_str()) {
        return key;
    }
    if key.len() > 5 && key.ends_with("ies") {
        key.truncate(key.len() - 3);
        key.push('y');
    } else if key.len() > 4 && ["xes", "ches", "shes", "sses"].iter().any(|e| key.ends_with(e)) {
        key.truncate(key.len() - 2);
    } else if key.len() > 3 && key.ends_with('s') && !key.ends_with("ss") {
        key.pop();
    }
    key
}

fn group_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Error::Invalid("A group needs a name.".into()));
    }
    if name.chars().count() > NAME_AT_MOST {
        return Err(Error::Invalid(format!("A group's name is {NAME_AT_MOST} characters at most.")));
    }
    Ok(name)
}

impl Sessions {
    /// The groups, in the person's order.
    pub fn groups(&self) -> Result<Vec<Group>> {
        self.db.with(|c| {
            c.prepare_cached("SELECT id, name, open, position FROM session_groups ORDER BY position, created_at")?
                .query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)?, open: r.get(2)?, position: r.get(3)? }))?
                .collect()
        })
    }

    pub fn group(&self, id: &str) -> Result<Group> {
        self.groups()?.into_iter().find(|g| g.id == id).ok_or_else(|| Error::NotFound(format!("There is no group \"{id}\".")))
    }

    /// Makes a group, after the others. Two may not have one name: a session is put in one by it.
    pub fn new_group(&self, name: &str) -> Result<Group> {
        let name = group_name(name)?;
        self.no_other(&name, None)?;
        let id = uuid::Uuid::now_v7().to_string();
        self.db.with(|c| {
            c.execute(
                "INSERT INTO session_groups (id, name, position, created_at) VALUES (?1, ?2, (SELECT coalesce(max(position), 0) + 1 FROM session_groups), ?3)",
                rusqlite::params![id, name, now_ms()],
            )
        })?;
        self.group(&id)
    }

    fn no_other(&self, name: &str, but: Option<&str>) -> Result<()> {
        match self.groups()?.into_iter().find(|g| Some(g.id.as_str()) != but && fold(&g.name) == fold(name)) {
            Some(g) => Err(Error::Invalid(format!("There is a group \"{}\" already.", g.name))),
            None => Ok(()),
        }
    }

    /// Changes what is given: its name, whether it is open, its place from 1 (the others make room).
    pub fn change_group(&self, id: &str, name: Option<&str>, open: Option<bool>, position: Option<u32>) -> Result<Group> {
        self.group(id)?;
        let name = name.map(group_name).transpose()?;
        if let Some(name) = &name {
            self.no_other(name, Some(id))?;
        }
        let order = position.map(|to| -> Result<Vec<String>> {
            let mut ids: Vec<String> = self.groups()?.into_iter().map(|g| g.id).filter(|g| g != id).collect();
            ids.insert((to.max(1) as usize - 1).min(ids.len()), id.to_string());
            Ok(ids)
        });
        let order = order.transpose()?;
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            if let Some(name) = &name {
                tx.execute("UPDATE session_groups SET name = ?2 WHERE id = ?1", rusqlite::params![id, name])?;
            }
            if let Some(open) = open {
                tx.execute("UPDATE session_groups SET open = ?2 WHERE id = ?1", rusqlite::params![id, open])?;
            }
            for (i, g) in order.iter().flatten().enumerate() {
                tx.execute("UPDATE session_groups SET position = ?2 WHERE id = ?1", rusqlite::params![g, i as i64 + 1])?;
            }
            tx.commit()
        })?;
        self.group(id)
    }

    /// Deletes a group. Its sessions stay, in no group.
    pub fn delete_group(&self, id: &str) -> Result<Group> {
        let gone = self.group(id)?;
        self.db.with(|c| c.execute("DELETE FROM session_groups WHERE id = ?1", [id]))?;
        Ok(gone)
    }

    /// Puts a session in a group, or (`None`) in none.
    pub fn set_group(&self, id: &str, group: Option<&str>) -> Result<Session> {
        self.get(id)?;
        if let Some(group) = group {
            self.group(group)?;
        }
        self.db.with(|c| c.execute("UPDATE sessions SET group_id = ?2 WHERE id = ?1", rusqlite::params![id, group]))?;
        self.get(id)
    }

    /// Pins a session, or takes the pin out. Its place by time stays what it is.
    pub fn pin_session(&self, id: &str, pinned: bool) -> Result<Session> {
        self.get(id)?;
        self.db.with(|c| c.execute("UPDATE sessions SET pinned = ?2 WHERE id = ?1", rusqlite::params![id, pinned]))?;
        self.get(id)
    }

    /// Every tag in use, the most used first.
    pub fn tags(&self) -> Result<Vec<(String, u32)>> {
        self.db.with(|c| c.prepare_cached("SELECT tag, count(*) AS n FROM session_tags GROUP BY tag ORDER BY n DESC, tag")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
    }

    /// Gives a session its tags, in place of those it has. `by`: `person`, whose tags are never changed by a model
    /// after, or `model`.
    pub fn set_tags(&self, id: &str, tags: &[String], by: &str) -> Result<Session> {
        self.get(id)?;
        let mut kept: Vec<String> = Vec::new();
        for tag in tags.iter().filter_map(|t| tag_from(t)) {
            if tag.chars().count() > TAG_AT_MOST {
                return Err(Error::Invalid(format!("A tag is {TAG_AT_MOST} characters at most: \"{tag}\" is longer.")));
            }
            if !kept.contains(&tag) {
                kept.push(tag);
            }
        }
        if kept.len() > TAGS_AT_MOST {
            return Err(Error::Invalid(format!("A session has at most {TAGS_AT_MOST} tags.")));
        }
        self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute("DELETE FROM session_tags WHERE session_id = ?1", [id])?;
            for (i, tag) in kept.iter().enumerate() {
                tx.execute("INSERT INTO session_tags (session_id, tag, n) VALUES (?1, ?2, ?3)", rusqlite::params![id, tag, i as i64 + 1])?;
            }
            tx.execute("UPDATE sessions SET tags_by = ?2 WHERE id = ?1", rusqlite::params![id, by])?;
            tx.commit()
        })?;
        self.get(id)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::db::Db;

    #[test]
    fn tags_are_kept_one_way_and_compared_by_what_they_mean() {
        assert_eq!(tag_from("  #Home_Repair ").as_deref(), Some("home repair"));
        assert_eq!(tag_from("C++").as_deref(), Some("c++"));
        assert_eq!(tag_from("node.js").as_deref(), Some("node.js"));
        assert_eq!(tag_from("\"Città\"!").as_deref(), Some("città"));
        assert_eq!(tag_from(" #-. "), None);
        for (a, b) in [("recipes", "recipe"), ("taxes", "tax"), ("web-server", "web servers"), ("città", "citta"), ("activities", "activity")] {
            assert_eq!(tag_key(a), tag_key(b), "{a} and {b}");
        }
        for (a, b) in [("https", "http"), ("windows", "window"), ("glass", "glas"), ("news", "new car")] {
            assert_ne!(tag_key(a), tag_key(b), "{a} and {b}");
        }
    }

    #[test]
    fn groups_are_named_moved_folded_and_tags_replaced() {
        let s = Sessions::new(Arc::new(Db::memory().unwrap()));
        let (a, b, c) = (s.new_group("Work").unwrap(), s.new_group("  Home   things ").unwrap(), s.new_group("Italy").unwrap());
        assert_eq!((b.name.as_str(), b.position, b.open), ("Home things", 2, true));
        assert!(s.new_group("WORK").is_err(), "one name, one group");
        assert!(s.new_group("  ").is_err());
        s.change_group(&c.id, None, Some(false), Some(1)).unwrap();
        assert_eq!(s.groups().unwrap().iter().map(|g| (g.name.as_str(), g.position, g.open)).collect::<Vec<_>>(), [("Italy", 1, false), ("Work", 2, true), ("Home things", 3, true)]);
        s.change_group(&a.id, Some("Work!"), None, Some(99)).unwrap();
        assert_eq!(s.groups().unwrap().last().unwrap().name, "Work!");
        let one = s.create(None, "small").unwrap();
        assert!(s.set_group(&one.id, Some("nothing")).is_err());
        assert_eq!(s.set_group(&one.id, Some(&a.id)).unwrap().group_id.as_deref(), Some(a.id.as_str()));
        assert!(!one.pinned && s.pin_session(&one.id, true).unwrap().pinned && s.get(&one.id).unwrap().pinned && !s.pin_session(&one.id, false).unwrap().pinned);
        assert_eq!(s.set_tags(&one.id, &["Food".into(), "food".into(), "#Rome".into()], "person").unwrap().tags, ["food", "rome"]);
        assert_eq!(s.set_tags(&one.id, &["rome".into()], "person").unwrap().tags, ["rome"]);
        assert_eq!(s.tags().unwrap(), [("rome".to_string(), 1)]);
        assert!(
            s.set_tags(&one.id, &vec!["x".into(); 3].iter().enumerate().map(|(i, x): (usize, &String)| format!("{x}{i}")).chain((0..7).map(|i| format!("y{i}"))).collect::<Vec<_>>(), "person")
                .is_err()
        );
        assert!(s.set_tags(&one.id, &["a tag that is far too long to be of any use".into()], "person").is_err());
        s.delete(&one.id).unwrap();
        assert!(s.tags().unwrap().is_empty(), "they go with the session");
    }
}
