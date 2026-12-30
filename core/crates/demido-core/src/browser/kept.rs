//! What the browser keeps for the person (DECISIONS Z29, Z30, Z32): their bookmarks, in folders and in the order they
//! want; the pages their own tabs were on; how large each site is drawn; and the sites' little pictures.
//!
//! Only of the person's own tabs, and nothing of Private: a session's pages are in its own steps. Only addresses of the
//! web are kept. No model is given any of it. What of a site is kept beside (its picture, its size) goes with the last
//! page and the last bookmark of it, so that nothing tells of a site that was forgotten.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;
use utoipa::ToSchema;

use super::journal::{AN_ADDRESS_AT_MOST, TITLE_AT_MOST};
use crate::db::Db;
use crate::events::EventLog;
use crate::{Error, Result, now_ms};

/// How long a page that is not visited again is remembered.
const REMEMBERED: i64 = 365 * 24 * 60 * 60 * 1000;
/// The most bookmarks and folders there are, and how deep folders go.
pub(super) const BOOKMARKS_AT_MOST: usize = 20_000;
pub(super) const DEEPEST: usize = 20;
/// The most pages a window's own list may bring.
const TAKEN_AT_MOST: usize = 5000;

/// A bookmark, or a folder of them. They come in their order: a folder's own one after the other.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
pub struct Bookmark {
    pub id: String,
    /// The folder it is in; `null` at the top.
    pub folder: Option<String>,
    /// `null` for a folder.
    pub address: Option<String>,
    pub title: String,
    /// The site's own picture, by its name (`/browser/icons/{icon}`), once it was seen.
    pub icon: Option<String>,
    pub at: i64,
}

/// A page the person was on.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = VisitedPage)]
pub struct Visited {
    pub address: String,
    pub title: String,
    /// When they were on it last, and how often in all.
    pub at: i64,
    pub times: i64,
    pub icon: Option<String>,
}

/// A bookmark to add, or a folder when there is no address.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct NewBookmark {
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub title: String,
    /// The folder it goes in, as its last. Left out: at the top.
    #[serde(default)]
    pub folder: Option<String>,
}

/// What is to be other about a bookmark or a folder. What is left out stays.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct BookmarkChange {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    /// The folder it goes to; an empty one is the top.
    #[serde(default)]
    pub folder: Option<String>,
    /// It goes before this one, in the folder that one is in; an empty one: to the end of its folder.
    #[serde(default)]
    pub before: Option<String>,
}

/// Which of the pages the person was on are forgotten: those of a time, of a site, or one. All of these hold at once.
#[derive(Clone, Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Forget {
    /// From this moment on, in milliseconds since 1970.
    #[serde(default)]
    pub since: Option<i64>,
    /// Until this moment, not itself.
    #[serde(default)]
    pub until: Option<i64>,
    /// A site, by its host, without `www.`.
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    /// All of them. Without this and all of the above nothing is forgotten.
    #[serde(default)]
    pub all: bool,
}

/// What a window kept by itself before the core did, handed over once.
#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
pub struct WindowKept {
    #[serde(default)]
    pub bookmarks: Vec<OldBookmark>,
    #[serde(default)]
    pub visits: Vec<OldVisit>,
}
#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct OldBookmark {
    pub address: String,
    #[serde(default)]
    pub title: String,
}
#[derive(Clone, Debug, Deserialize, ToSchema)]
pub struct OldVisit {
    pub address: String,
    #[serde(default)]
    pub title: String,
    pub at: i64,
    #[serde(default)]
    pub times: i64,
}

/// A page's address as it is kept: of the web, without the part of the page (`#…`).
pub(super) fn page_of(address: &str) -> Option<Url> {
    if address.len() > AN_ADDRESS_AT_MOST {
        return None;
    }
    let mut url = Url::parse(address).ok().filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())?;
    url.set_fragment(None);
    // A name and a password written in an address are not kept.
    let _ = url.set_username("");
    let _ = url.set_password(None);
    Some(url)
}

/// The site of an address: its host, without the `www.` in front.
pub(super) fn site_of(url: &Url) -> String {
    url.host_str().unwrap_or_default().trim_start_matches("www.").to_ascii_lowercase()
}

/// A title as it is kept: one line of what is drawn.
fn titled(title: &str) -> String {
    let words: Vec<&str> = title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(TITLE_AT_MOST).collect()
}

/// A folder's own, in their order.
fn in_folder(c: &Connection, folder: Option<&str>) -> rusqlite::Result<Vec<String>> {
    c.prepare_cached("SELECT id FROM browser_bookmarks WHERE folder IS ?1 ORDER BY place, rowid")?.query_map([folder], |r| r.get(0))?.collect()
}

/// The folder something is in, and whether it is one itself. `None`: there is no such thing.
fn where_is(c: &Connection, id: &str) -> rusqlite::Result<Option<(Option<String>, bool)>> {
    c.query_row("SELECT folder, address IS NULL FROM browser_bookmarks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

/// How deep a folder lies: 1 at the top. Also whether `one` is it, or around it.
fn depth(c: &Connection, folder: &str, one: Option<&str>) -> rusqlite::Result<(usize, bool)> {
    let (mut at, mut deep, mut around) = (Some(folder.to_string()), 0, false);
    while let Some(id) = at.take_if(|_| deep <= DEEPEST * 2) {
        around |= one == Some(id.as_str());
        deep += 1;
        at = where_is(c, &id)?.and_then(|(up, _)| up);
    }
    Ok((deep, around))
}

/// Why something cannot be done with bookmarks, for the person.
type Refused = std::result::Result<Bookmark, &'static str>;
const NO_SUCH: &str = "That bookmark is not there any more.";
const NO_FOLDER: &str = "That folder is not there any more.";
const NOT_OF_THE_WEB: &str = "Only addresses of the web can be a bookmark: they begin with https:// or http://.";
const TOO_DEEP: &str = "Folders do not go deeper than this.";

pub struct Kept {
    db: Arc<Db>,
    events: Arc<EventLog>,
}

impl Kept {
    pub fn new(db: Arc<Db>, events: Arc<EventLog>) -> Self {
        Self { db, events }
    }

    // ───────── bookmarks ─────────

    fn bookmarks_changed(&self) {
        self.events.tell("browser.bookmarks", None, json!({}));
    }

    /// Every bookmark and folder, each folder's own in their order.
    pub fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        let rows = self.db.reading(|c| {
            c.prepare("SELECT b.id, b.folder, b.address, b.title, i.id, b.at FROM browser_bookmarks b LEFT JOIN browser_icons i ON i.site = b.site ORDER BY b.place, b.rowid")?
                .query_map([], |r| Ok(Bookmark { id: r.get(0)?, folder: r.get(1)?, address: r.get(2)?, title: r.get(3)?, icon: r.get(4)?, at: r.get(5)? }))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })?;
        Ok(rows)
    }

    fn bookmark(c: &Connection, id: &str) -> rusqlite::Result<Option<Bookmark>> {
        c.query_row("SELECT b.id, b.folder, b.address, b.title, i.id, b.at FROM browser_bookmarks b LEFT JOIN browser_icons i ON i.site = b.site WHERE b.id = ?1", [id], |r| {
            Ok(Bookmark { id: r.get(0)?, folder: r.get(1)?, address: r.get(2)?, title: r.get(3)?, icon: r.get(4)?, at: r.get(5)? })
        })
        .optional()
    }

    /// Adds one, as the last of its folder. A page that is a bookmark already stays as it is.
    pub fn add(&self, new: &NewBookmark) -> Result<Bookmark> {
        let page = match new.address.as_deref() {
            Some(a) => Some(page_of(a).ok_or_else(|| Error::Invalid(NOT_OF_THE_WEB.into()))?),
            None => None,
        };
        let title = titled(&new.title);
        if page.is_none() && title.is_empty() {
            return Err(Error::Invalid("Name the folder.".into()));
        }
        let made: Refused = self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            if let Some(p) = &page
                && let Some(id) = tx.query_row("SELECT id FROM browser_bookmarks WHERE address = ?1", [p.as_str()], |r| r.get::<_, String>(0)).optional()?
            {
                return Ok(Self::bookmark(&tx, &id)?.ok_or(NO_SUCH));
            }
            if tx.query_row("SELECT COUNT(*) FROM browser_bookmarks", [], |r| r.get::<_, i64>(0))? as usize >= BOOKMARKS_AT_MOST {
                return Ok(Err("There are as many bookmarks as Demido keeps."));
            }
            let folder = new.folder.as_deref().filter(|f| !f.is_empty());
            if let Some(f) = folder {
                if !where_is(&tx, f)?.is_some_and(|(_, is)| is) {
                    return Ok(Err(NO_FOLDER));
                }
                if page.is_none() && depth(&tx, f, None)?.0 >= DEEPEST {
                    return Ok(Err(TOO_DEEP));
                }
            }
            let id = uuid::Uuid::now_v7().simple().to_string();
            Self::put(&tx, &id, folder, page.as_ref(), &title, now_ms())?;
            let made = Self::bookmark(&tx, &id)?;
            tx.commit()?;
            Ok(made.ok_or(NO_SUCH))
        })?;
        let made = made.map_err(|why| Error::Invalid(why.into()))?;
        self.bookmarks_changed();
        Ok(made)
    }

    fn put(c: &Connection, id: &str, folder: Option<&str>, page: Option<&Url>, title: &str, at: i64) -> rusqlite::Result<usize> {
        c.prepare_cached(
            "INSERT INTO browser_bookmarks (id, folder, place, address, site, title, at) VALUES (?1, ?2, (SELECT COALESCE(MAX(place), 0) + 1 FROM browser_bookmarks WHERE folder IS ?2), ?3, ?4, ?5, ?6)",
        )?
        .execute(params![id, folder, page.map(Url::as_str), page.map(site_of), title, at])
    }

    /// Renames one, gives it another address, or moves it: to a folder, or before another.
    pub fn change(&self, id: &str, change: &BookmarkChange) -> Result<Bookmark> {
        let page = change.address.as_deref().map(|a| page_of(a).ok_or_else(|| Error::Invalid(NOT_OF_THE_WEB.into()))).transpose()?;
        let title = change.title.as_deref().map(titled);
        let changed: Refused = self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            let Some((folder, is_folder)) = where_is(&tx, id)? else { return Ok(Err(NO_SUCH)) };
            if let Some(t) = &title {
                if is_folder && t.is_empty() {
                    return Ok(Err("Name the folder."));
                }
                tx.execute("UPDATE browser_bookmarks SET title = ?2 WHERE id = ?1", params![id, t])?;
            }
            if let Some(p) = page.as_ref().filter(|_| !is_folder) {
                tx.execute("UPDATE browser_bookmarks SET address = ?2, site = ?3 WHERE id = ?1", params![id, p.as_str(), site_of(p)])?;
            }
            if change.folder.is_some() || change.before.is_some() {
                let before = change.before.as_deref().filter(|b| !b.is_empty() && *b != id);
                let to = match before {
                    Some(b) => match where_is(&tx, b)? {
                        Some((of, _)) => of,
                        None => return Ok(Err(NO_SUCH)),
                    },
                    None => change.folder.as_deref().map_or(folder.clone(), |f| Some(f.to_string()).filter(|f| !f.is_empty())),
                };
                if let Some(f) = &to {
                    if !where_is(&tx, f)?.is_some_and(|(_, is)| is) {
                        return Ok(Err(NO_FOLDER));
                    }
                    let (deep, around) = depth(&tx, f, Some(id))?;
                    if around {
                        return Ok(Err("A folder cannot go into itself."));
                    }
                    if is_folder && deep >= DEEPEST {
                        return Ok(Err(TOO_DEEP));
                    }
                }
                let mut order: Vec<String> = in_folder(&tx, to.as_deref())?.into_iter().filter(|x| x != id).collect();
                let at = before.and_then(|b| order.iter().position(|x| x == b)).unwrap_or(order.len());
                order.insert(at, id.to_string());
                tx.execute("UPDATE browser_bookmarks SET folder = ?2 WHERE id = ?1", params![id, to])?;
                let mut place = tx.prepare("UPDATE browser_bookmarks SET place = ?2 WHERE id = ?1 AND place <> ?2")?;
                for (n, one) in order.iter().enumerate() {
                    place.execute(params![one, n as i64 + 1])?;
                }
            }
            let now = Self::bookmark(&tx, id)?;
            tx.commit()?;
            Ok(now.ok_or(NO_SUCH))
        })?;
        let changed = changed.map_err(|why| if why == NO_SUCH { Error::NotFound(why.into()) } else { Error::Invalid(why.into()) })?;
        self.bookmarks_changed();
        Ok(changed)
    }

    /// Takes a bookmark off, or a folder with all that is in it.
    pub fn remove(&self, id: &str) -> Result<()> {
        let gone = self.db.with(|c| c.execute("DELETE FROM browser_bookmarks WHERE id = ?1", [id]))?;
        if gone == 0 {
            return Err(Error::NotFound(NO_SUCH.into()));
        }
        self.sweep()?;
        self.bookmarks_changed();
        Ok(())
    }

    /// Puts what a bookmark file has into a new folder, `named`: how many bookmarks and folders came. A page that is a
    /// bookmark already comes once more, in its own place there, as the file has it.
    pub fn bring_in(&self, named: &str, all: &[super::bookmark_file::Line]) -> Result<(usize, usize)> {
        use super::bookmark_file::Line;
        if all.is_empty() {
            return Ok((0, 0));
        }
        let came = self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            let there = tx.query_row("SELECT COUNT(*) FROM browser_bookmarks", [], |r| r.get::<_, i64>(0))? as usize;
            if there + all.len() + 1 > BOOKMARKS_AT_MOST {
                return Ok(None);
            }
            let new = || uuid::Uuid::now_v7().simple().to_string();
            let mut open = vec![new()];
            Self::put(&tx, &open[0], None, None, &titled(named), now_ms())?;
            let (mut bookmarks, mut folders) = (0, 0);
            for line in all {
                let folder = open.last().cloned();
                match line {
                    Line::Page { address, title, at } => {
                        let Some(page) = page_of(address) else { continue };
                        Self::put(&tx, &new(), folder.as_deref(), Some(&page), &titled(title), at.unwrap_or_else(now_ms))?;
                        bookmarks += 1;
                    }
                    Line::Folder { title } => {
                        let id = new();
                        let title = titled(title);
                        Self::put(&tx, &id, folder.as_deref(), None, if title.is_empty() { "Folder" } else { &title }, now_ms())?;
                        open.push(id);
                        folders += 1;
                    }
                    Line::End => {
                        if open.len() > 1 {
                            open.pop();
                        }
                    }
                }
            }
            tx.commit()?;
            Ok(Some((bookmarks, folders)))
        })?;
        let came = came.ok_or_else(|| Error::Invalid(format!("Demido keeps at most {BOOKMARKS_AT_MOST} bookmarks, and with these there would be more.")))?;
        self.bookmarks_changed();
        Ok(came)
    }

    // ───────── the pages the person was on ─────────

    fn history_changed(&self) {
        self.events.tell("browser.history", None, json!({}));
    }

    /// The person is on a page, in a tab of their own.
    pub fn visit(&self, profile: &str, address: &str, title: &str, at: i64) -> Result<()> {
        let Some(page) = page_of(address) else { return Ok(()) };
        self.db.with(|c| Self::was_on(c, profile, &page, title, at, 1))?;
        self.history_changed();
        Ok(())
    }

    fn was_on(c: &Connection, profile: &str, page: &Url, title: &str, at: i64, times: i64) -> rusqlite::Result<bool> {
        let id: i64 = c
            .prepare_cached(
                "INSERT INTO browser_pages (address, site, title) VALUES (?1, ?2, ?3) ON CONFLICT (address) DO UPDATE SET title = CASE WHEN excluded.title = '' THEN title ELSE excluded.title END RETURNING id",
            )?
            .query_row(params![page.as_str(), site_of(page), titled(title)], |r| r.get(0))?;
        Ok(c.prepare_cached("INSERT OR IGNORE INTO browser_visits (page, at, profile, times) VALUES (?1, ?2, ?3, ?4)")?.execute(params![id, at, profile, times])? > 0)
    }

    /// The page the person is on has another title now: only one they are remembered to have been on.
    pub fn is_called(&self, address: &str, title: &str) -> Result<()> {
        let title = titled(title);
        let Some(page) = page_of(address).filter(|_| !title.is_empty()) else { return Ok(()) };
        let changed = self.db.with(|c| c.execute("UPDATE browser_pages SET title = ?2 WHERE address = ?1 AND title <> ?2", params![page.as_str(), title]))?;
        if changed > 0 {
            self.history_changed();
        }
        Ok(())
    }

    /// The pages the person was on, each once, the last first. `before`: only those they were on last before then.
    pub fn visited(&self, before: Option<i64>, most: usize) -> Result<Vec<Visited>> {
        let rows = self.db.reading(|c| {
            c.prepare(
                "SELECT p.address, p.title, MAX(v.at) AS last, SUM(v.times), i.id FROM browser_visits v JOIN browser_pages p ON p.id = v.page LEFT JOIN browser_icons i ON i.site = p.site
                 GROUP BY v.page HAVING last < ?1 ORDER BY last DESC, p.id DESC LIMIT ?2",
            )?
            .query_map(params![before.unwrap_or(i64::MAX), most as i64], |r| Ok(Visited { address: r.get(0)?, title: r.get(1)?, at: r.get(2)?, times: r.get(3)?, icon: r.get(4)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()
        })?;
        Ok(rows)
    }

    /// How many pages of a site the person was on.
    pub fn visits_of(&self, site: &str) -> Result<i64> {
        self.db.reading(|c| c.query_row("SELECT COUNT(*) FROM browser_pages WHERE site = ?1", [site], |r| r.get(0)))
    }

    /// Forgets pages the person was on, for good: how many visits. What they were on at another time stays.
    pub fn forget(&self, what: &Forget) -> Result<usize> {
        if !what.all && what.since.is_none() && what.until.is_none() && what.site.is_none() && what.address.is_none() {
            return Err(Error::Invalid("Say which pages are to be forgotten: of a time, of a site, or all of them.".into()));
        }
        let address = what.address.as_deref().map(|a| page_of(a).map_or_else(|| a.to_string(), String::from));
        let site = what.site.as_deref().map(|s| s.trim().trim_start_matches("www.").to_ascii_lowercase());
        let gone = self.db.with(|c| {
            c.execute(
                "DELETE FROM browser_visits WHERE at >= ?1 AND at < ?2 AND page IN (SELECT id FROM browser_pages WHERE (?3 IS NULL OR site = ?3) AND (?4 IS NULL OR address = ?4))",
                params![what.since.unwrap_or(i64::MIN), what.until.unwrap_or(i64::MAX), site, address],
            )
        })?;
        self.sweep()?;
        self.history_changed();
        Ok(gone)
    }

    /// Forgets what a deleted set of sign-ins leaves.
    pub fn forget_profile(&self, profile: &str) -> Result<()> {
        self.db.with(|c| {
            c.execute("DELETE FROM browser_visits WHERE profile = ?1", [profile])?;
            c.execute("DELETE FROM browser_zooms WHERE profile = ?1", [profile])
        })?;
        self.sweep()?;
        self.history_changed();
        Ok(())
    }

    /// Deletes what tells of a site that is in none of the lists any more, and visits from long ago.
    pub fn sweep(&self) -> Result<()> {
        self.db.with(|c| {
            c.execute("DELETE FROM browser_visits WHERE at < ?1", [now_ms() - REMEMBERED])?;
            c.execute("DELETE FROM browser_pages WHERE id NOT IN (SELECT page FROM browser_visits)", [])?;
            for of in ["browser_icons", "browser_zooms"] {
                c.execute(&format!("DELETE FROM {of} WHERE site NOT IN (SELECT site FROM browser_pages) AND site NOT IN (SELECT site FROM browser_bookmarks WHERE site IS NOT NULL)"), [])?;
            }
            Ok(())
        })
    }

    /// Takes over what a window kept by itself. Handed over twice, it comes once.
    pub fn take_over(&self, from: &WindowKept) -> Result<(usize, usize)> {
        let (oldest, now) = (now_ms() - REMEMBERED, now_ms());
        let came = self.db.with(|c| {
            let tx = c.unchecked_transaction()?;
            let (mut marks, mut visits) = (0, 0);
            let mut there: HashSet<String> = tx.prepare("SELECT address FROM browser_bookmarks WHERE address IS NOT NULL")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            let room = BOOKMARKS_AT_MOST.saturating_sub(tx.query_row("SELECT COUNT(*) FROM browser_bookmarks", [], |r| r.get::<_, i64>(0))? as usize);
            for b in from.bookmarks.iter().take(TAKEN_AT_MOST.min(room)) {
                let Some(page) = page_of(&b.address) else { continue };
                if there.insert(page.to_string()) {
                    Self::put(&tx, &uuid::Uuid::now_v7().simple().to_string(), None, Some(&page), &titled(&b.title), now)?;
                    marks += 1;
                }
            }
            for v in from.visits.iter().take(TAKEN_AT_MOST).filter(|v| v.at > oldest && v.at <= now) {
                let Some(page) = page_of(&v.address) else { continue };
                visits += usize::from(Self::was_on(&tx, super::profiles::MINE, &page, &v.title, v.at, v.times.clamp(1, 100_000))?);
            }
            tx.commit()?;
            Ok((marks, visits))
        })?;
        self.bookmarks_changed();
        self.history_changed();
        Ok(came)
    }

    // ───────── a site: how large it is drawn, and its picture ─────────

    pub fn zoom(&self, profile: &str, site: &str) -> f64 {
        self.db.reading(|c| c.query_row("SELECT zoom FROM browser_zooms WHERE profile = ?1 AND site = ?2", [profile, site], |r| r.get::<_, f64>(0)).optional()).ok().flatten().unwrap_or(1.0)
    }

    pub fn set_zoom(&self, profile: &str, site: &str, zoom: f64) -> Result<()> {
        self.db.with(|c| {
            if (zoom - 1.0).abs() < 0.01 {
                c.execute("DELETE FROM browser_zooms WHERE profile = ?1 AND site = ?2", params![profile, site])
            } else {
                c.execute("INSERT INTO browser_zooms (profile, site, zoom) VALUES (?1, ?2, ?3) ON CONFLICT (profile, site) DO UPDATE SET zoom = ?3", params![profile, site, zoom])
            }
        })?;
        Ok(())
    }

    pub(super) fn keep_icon(&self, site: &str, icon: &super::icons::Icon) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "INSERT INTO browser_icons (site, id, kind, bytes, at) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (site) DO UPDATE SET id = ?2, kind = ?3, bytes = ?4, at = ?5",
                params![site, icon.id, icon.kind, icon.bytes.as_slice(), now_ms()],
            )
        })?;
        Ok(())
    }

    /// A site's picture, and when it was fetched.
    pub(super) fn icon_of(&self, site: &str) -> Option<(super::icons::Icon, i64)> {
        let read = |c: &Connection| {
            c.query_row("SELECT id, kind, bytes, at FROM browser_icons WHERE site = ?1", [site], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?, r.get::<_, i64>(3)?)))
                .optional()
        };
        let (id, kind, bytes, at) = self.db.reading(read).ok().flatten()?;
        Some((super::icons::Icon { id, kind: super::icons::KINDS.into_iter().find(|k| *k == kind)?, bytes: Arc::new(bytes) }, at))
    }

    pub(super) fn icon(&self, id: &str) -> Option<super::icons::Icon> {
        self.db
            .reading(|c| {
                c.query_row("SELECT id, kind, bytes FROM browser_icons WHERE id = ?1 LIMIT 1", [id], |r| {
                    let kind: String = r.get(1)?;
                    Ok((r.get::<_, String>(0)?, kind, r.get::<_, Vec<u8>>(2)?))
                })
                .optional()
            })
            .ok()
            .flatten()
            .and_then(|(id, kind, bytes)| Some(super::icons::Icon { id, kind: super::icons::KINDS.into_iter().find(|k| *k == kind)?, bytes: Arc::new(bytes) }))
    }
}

/// A folder's own, by the folder they are in: for what goes through all of them in their order.
pub(super) fn by_folder(all: &[Bookmark]) -> HashMap<Option<&str>, Vec<&Bookmark>> {
    let mut out: HashMap<Option<&str>, Vec<&Bookmark>> = HashMap::new();
    for b in all {
        out.entry(b.folder.as_deref()).or_default().push(b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> Kept {
        let db = Arc::new(Db::memory().unwrap());
        Kept::new(db.clone(), Arc::new(EventLog::new(db)))
    }

    fn page(k: &Kept, address: &str, folder: Option<&str>) -> Bookmark {
        k.add(&NewBookmark { address: Some(address.into()), title: address.rsplit('/').next().unwrap_or_default().into(), folder: folder.map(str::to_string) }).unwrap()
    }

    fn folder(k: &Kept, title: &str, inside: Option<&str>) -> Result<Bookmark> {
        k.add(&NewBookmark { address: None, title: title.into(), folder: inside.map(str::to_string) })
    }

    fn order(k: &Kept, folder: Option<&str>) -> Vec<String> {
        k.bookmarks().unwrap().into_iter().filter(|b| b.folder.as_deref() == folder).map(|b| b.title).collect()
    }

    #[test]
    fn bookmarks_have_folders_and_the_order_the_person_gives_them() {
        let k = kept();
        let (a, b, c) = (page(&k, "https://example.org/a", None), page(&k, "https://example.org/b", None), page(&k, "https://example.org/c", None));
        assert_eq!(order(&k, None), ["a", "b", "c"]);
        k.change(&c.id, &BookmarkChange { before: Some(a.id.clone()), ..Default::default() }).unwrap();
        assert_eq!(order(&k, None), ["c", "a", "b"]);
        let birds = folder(&k, "Birds", None).unwrap();
        k.change(&a.id, &BookmarkChange { folder: Some(birds.id.clone()), ..Default::default() }).unwrap();
        k.change(&b.id, &BookmarkChange { before: Some(a.id.clone()), title: Some("heron".into()), ..Default::default() }).unwrap();
        assert_eq!((order(&k, None), order(&k, Some(&birds.id))), (vec!["c".to_string(), "Birds".into()], vec!["heron".to_string(), "a".into()]));
        // Back to the top, as the last.
        k.change(&a.id, &BookmarkChange { folder: Some(String::new()), ..Default::default() }).unwrap();
        assert_eq!(order(&k, None), ["c", "Birds", "a"]);
        // The same page again, whatever part of it: it is a bookmark already.
        assert_eq!(page(&k, "https://example.org/c#part", None).id, c.id);
        // A folder goes with all that is in it.
        k.remove(&birds.id).unwrap();
        assert_eq!(order(&k, None), ["c", "a"]);
        assert!(k.bookmarks().unwrap().iter().all(|x| x.id != b.id));
        assert!(matches!(k.remove(&birds.id), Err(Error::NotFound(_))));
    }

    #[test]
    fn a_folder_never_goes_into_itself_nor_deeper_than_can_be_shown() {
        let k = kept();
        let outer = folder(&k, "Outer", None).unwrap();
        let inner = folder(&k, "Inner", Some(&outer.id)).unwrap();
        for into in [&inner.id, &outer.id] {
            let said = k.change(&outer.id, &BookmarkChange { folder: Some(into.clone()), ..Default::default() }).unwrap_err().to_string();
            assert!(said.contains("into itself"), "{said}");
        }
        let mut at = inner.id;
        for _ in 2..DEEPEST {
            at = folder(&k, "Deeper", Some(&at)).unwrap().id;
        }
        assert!(folder(&k, "Too deep", Some(&at)).is_err());
        assert!(folder(&k, " \n ", None).is_err());
        let leaf = page(&k, "https://example.org/leaf", None);
        assert!(folder(&k, "In a page", Some(&leaf.id)).is_err(), "a bookmark is no folder");
    }

    #[test]
    fn only_addresses_of_the_web_are_kept_and_no_password_in_them() {
        let k = kept();
        for address in ["javascript:alert(1)", "data:text/html,<script>1</script>", "file:///etc/passwd", "about:blank", "chrome://settings", ""] {
            assert!(k.add(&NewBookmark { address: Some(address.into()), title: "x".into(), folder: None }).is_err(), "{address}");
            k.visit("mine", address, "x", now_ms()).unwrap();
        }
        assert!(k.visited(None, 10).unwrap().is_empty());
        assert_eq!(page(&k, "https://ada:secret@example.org/a", None).address.as_deref(), Some("https://example.org/a"));
    }

    #[test]
    fn pages_are_forgotten_by_time_and_by_site_and_nothing_is_left_that_tells_of_them() {
        let k = kept();
        let now = now_ms();
        const HOUR: i64 = 60 * 60 * 1000;
        k.visit("mine", "https://www.example.org/a", "A", now - 5 * HOUR).unwrap();
        k.visit("mine", "https://www.example.org/a#two", "", now - 1000).unwrap();
        k.visit("mine", "https://heron.example/", "Heron", now - 2000).unwrap();
        k.visit("work", "https://office.example/", "Office", now - 3000).unwrap();
        let seen = |k: &Kept| k.visited(None, 10).unwrap().into_iter().map(|v| (v.title, v.times)).collect::<Vec<_>>();
        assert_eq!(seen(&k), [("A".to_string(), 2), ("Heron".into(), 1), ("Office".into(), 1)], "each once, the last first");
        assert_eq!(k.visited(Some(now - 2500), 10).unwrap().len(), 1, "what was before");
        for site in ["heron.example", "example.org"] {
            k.set_zoom("mine", site, 1.5).unwrap();
        }

        assert!(k.forget(&Forget::default()).is_err(), "not everything by mistake");
        // The last hour: what they were on before it too stays, once less.
        k.forget(&Forget { since: Some(now - HOUR), ..Default::default() }).unwrap();
        assert_eq!(seen(&k), [("A".to_string(), 1)]);
        assert_eq!((k.zoom("mine", "heron.example"), k.zoom("mine", "example.org")), (1.0, 1.5), "what was kept of a forgotten site is gone too");
        k.visit("work", "https://office.example/", "Office", now).unwrap();
        k.forget(&Forget { site: Some("www.example.org".into()), ..Default::default() }).unwrap();
        assert_eq!(seen(&k), [("Office".to_string(), 1)]);
        k.forget_profile("work").unwrap();
        assert!(seen(&k).is_empty());
    }

    #[test]
    fn what_a_window_kept_is_taken_over_once() {
        let k = kept();
        let now = now_ms();
        let there = page(&k, "https://example.org/a", None);
        let from = WindowKept {
            bookmarks: vec![
                OldBookmark { address: "https://example.org/a".into(), title: "Old".into() },
                OldBookmark { address: "https://example.org/b".into(), title: "B".into() },
                OldBookmark { address: "javascript:1".into(), title: "J".into() },
            ],
            visits: vec![
                OldVisit { address: "https://example.org/a".into(), title: "A".into(), at: now - 10, times: 7 },
                OldVisit { address: "https://example.org/".into(), title: "".into(), at: now + 999_999, times: 1 },
            ],
        };
        assert_eq!(k.take_over(&from).unwrap(), (1, 1));
        assert_eq!(k.take_over(&from).unwrap(), (0, 0), "handed over again by another window of the same");
        assert_eq!(k.bookmarks().unwrap()[0], there, "what is here already stays as it is");
        assert_eq!(k.visited(None, 10).unwrap()[0].times, 7);
    }
}
