//! Going after what happens in a browser's tabs, whether a window looks at them or not (DECISIONS Z28): their addresses
//! and titles, which are gone, the windows their pages open, the boxes they put up, their sites' pictures, and the pages
//! the person was on.
//!
//! `journal::hear` writes down what happened as fast as it is told, each thing once; this goes through it, a moment
//! later and all of it together. So a page that does something without end is given no more of Demido's time than one
//! that does it now and then, and what is written down is never more than there are tabs.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::journal::{Changes, Opened, Record, TITLES, TOLD};
use super::{Browser, LAID_OUT_WITHIN, PERSON, Page, Running, WORLD, blank_address, cdp, icons, is_reading, kept, metrics, profiles};
use crate::now_ms;

/// What happens within this is gone through together.
const TOGETHER: Duration = Duration::from_millis(80);
/// How soon the person's tabs are written down once they changed.
const KEPT_WITHIN: Duration = Duration::from_secs(2);
/// How long a page is waited for that is asked where it is.
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);
/// How long the person stays on a page before it counts as one they were on: an address that only sends on is not.
const STAYED: Duration = Duration::from_millis(1500);
/// A site's picture is looked for again when it was fetched longer ago.
const AN_ICON_LASTS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Whether what a place's pages are is kept between restarts: the person's own, and not in Private.
pub(super) fn is_kept(owner: &str) -> bool {
    owner.strip_prefix(PERSON).is_some_and(|set| set != profiles::PRIVATE)
}

/// Whether a place is the person's own in Private: what they do there is written down nowhere.
pub(super) fn is_private(owner: &str) -> bool {
    owner.strip_prefix(PERSON) == Some(profiles::PRIVATE)
}

/// Closes, or leaves to itself, the box a page has open: `yes` presses its OK.
pub(super) async fn answer_box(cdp: &cdp::Cdp, page: &str, yes: bool, written: Option<&str>) {
    let mut asked = json!({ "accept": yes });
    if let Some(w) = written {
        asked["promptText"] = json!(w);
    }
    let _ = cdp.call("Page.handleJavaScriptDialog", asked, Some(page)).await;
}

impl Browser {
    /// Goes after one running browser until it ends.
    pub(super) async fn follow(me: Weak<Browser>, key: String, cdp: Weak<cdp::Cdp>, record: Arc<Record>) {
        let mut keep: Option<Instant> = None;
        loop {
            let due = async {
                match keep {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            let changed = tokio::select! {
                () = record.wake.notified() => true,
                () = due => false,
            };
            let Some(browser) = me.upgrade() else { return };
            if !changed {
                keep = None;
                browser.keep_tabs(&*browser.running.lock().await);
                continue;
            }
            let changes = record.take_changes();
            if changes.ended {
                return browser.ended(&key, &cdp).await;
            }
            let Some(cdp) = cdp.upgrade() else { return };
            if browser.go_through(&key, &cdp, &record, changes).await && keep.is_none() {
                keep = Some(Instant::now() + KEPT_WITHIN);
            }
            drop((browser, cdp));
            tokio::time::sleep(TOGETHER).await;
        }
    }

    /// The browser ended by itself: its tabs are there no more. The person's come back as they were, when they are
    /// looked at again.
    async fn ended(&self, key: &str, cdp: &Weak<cdp::Cdp>) {
        let mut all = self.running.lock().await;
        // One that Demido ended is gone from here already, and another may be in its place.
        if !all.get(key).and_then(Option::as_ref).is_some_and(|r| std::ptr::eq(Arc::as_ptr(&r.cdp), cdp.as_ptr())) {
            return;
        }
        self.keep_tabs(&all);
        all.remove(key);
        let _ = self.events.append("browser.stopped", None, json!({ "profile": Self::profile_in(key), "by_itself": true }));
        self.changed("");
    }

    /// Goes through what happened. Whether the person's tabs are others than were written down.
    async fn go_through(&self, key: &str, cdp: &Arc<cdp::Cdp>, record: &Arc<Record>, mut c: Changes) -> bool {
        if c.missed {
            self.look_at_all(key, cdp, record, &mut c).await;
        }
        let mut owners: BTreeSet<String> = BTreeSet::new();
        for target in std::mem::take(&mut c.gone) {
            if let Some(owner) = record.owner_of(&target) {
                self.tab_is_gone(&owner, &target).await;
                owners.insert(owner);
            }
        }
        for o in std::mem::take(&mut c.opened) {
            self.window_opened(cdp, record, o).await;
        }
        for window in std::mem::take(&mut c.gave) {
            if let (Some(owner), Some(me)) = (record.owner_of(&window), self.me.upgrade()) {
                tokio::spawn(async move { me.close_if_it_only_gave_a_file(&owner, &window).await });
            }
        }
        for (page, wanted) in std::mem::take(&mut c.boxes) {
            let Some(owner) = record.owner_of(&page) else { continue };
            // A model's use of the page is told that nobody answered; what is only read, and what the person wants no more
            // of, is closed. The rest is theirs to answer, however long they take.
            let acting = self.turns.of(&owner).acting.is_some();
            if acting || is_reading(&owner) || !wanted {
                let there = record.with(&page, |j| {
                    let there = j.boxes.left_unanswered();
                    if !acting {
                        j.boxes.told();
                    }
                    there
                });
                if let Some(b) = there {
                    // A page that may ask nothing more cannot keep the person on it either.
                    answer_box(cdp, &page, !acting && b.kind == "beforeunload", None).await;
                }
            }
            owners.insert(owner);
        }
        for page in std::mem::take(&mut c.sounds) {
            self.sound_changed(page, cdp, record);
        }
        for page in c.told.iter().chain(&c.came) {
            owners.extend(record.owner_of(page));
        }
        let (mut again, mut kept) = (Vec::new(), false);
        {
            let mut all = self.running.lock().await;
            let Some(r) = all.get_mut(key).and_then(Option::as_mut) else { return false };
            for (target, (address, title)) in &c.named {
                let Some(owner) = record.owner_of(target) else { continue };
                if self.is_at(r, &owner, target, address, title, &mut again) {
                    kept |= is_kept(&owner);
                    owners.insert(owner);
                }
            }
            for owner in owners.iter().filter(|o| is_kept(o)) {
                self.count_visits(r, key, owner);
            }
        }
        // Another site may be drawn at another size.
        for (page, laid_out) in again {
            let _ = tokio::time::timeout(LAID_OUT_WITHIN, cdp.call("Emulation.setDeviceMetricsOverride", laid_out, Some(&page))).await;
        }
        for page in std::mem::take(&mut c.came) {
            if let Some(owner) = record.owner_of(&page)
                && let Some(me) = self.me.upgrade()
            {
                tokio::spawn(me.ask_where(key.to_string(), owner, page, cdp.clone(), record.clone()));
            }
        }
        for owner in owners {
            self.changed(&owner);
        }
        kept
    }

    /// News was missed: every tab is looked at as it is now, and what a missed box or window left is cleared up.
    async fn look_at_all(&self, key: &str, cdp: &Arc<cdp::Cdp>, record: &Arc<Record>, c: &mut Changes) {
        let Ok(got) = cdp.call("Target.getTargets", json!({}), None).await else { return };
        let there: Vec<&Value> = got.get("targetInfos").and_then(Value::as_array).into_iter().flatten().filter(|t| t.get("type").and_then(Value::as_str) == Some("page")).collect();
        let text = |t: &Value, k: &str| t.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let mut tabs: HashMap<String, String> = {
            let all = self.running.lock().await;
            let places = all.get(key).and_then(Option::as_ref).into_iter().flat_map(|r| r.places.values());
            places.flat_map(|p| p.tabs.iter().map(|t| (t.target.clone(), t.session.clone()))).collect()
        };
        for t in there {
            let target = text(t, "targetId");
            if let Some(page) = tabs.remove(&target) {
                c.named.insert(target, (text(t, "url"), text(t, "title")));
                record.with(&page, |j| j.unsure = true);
                // One that stands still has a box open that nobody was told of. The others say that there is none.
                if record.with(&page, |j| j.boxes.open().is_none()) {
                    answer_box(cdp, &page, false, None).await;
                }
                c.came.insert(page);
            } else if !text(t, "openerId").is_empty() && record.owner_of(&target).is_none() && !c.opened.iter().any(|o| o.target == target) {
                c.opened.push(Opened { target, by: text(t, "openerId"), context: t.get("browserContextId").and_then(Value::as_str).map(str::to_string) });
            }
        }
        c.gone.extend(tabs.into_keys());
    }

    /// A page opened a window. It becomes a tab of its place when the person, or a model, just did something on the page,
    /// one for each thing done, as browsers have it. Any other is closed, and the person may open it from the word they
    /// get of it. So no page fills the screen, or the computer, with windows.
    async fn window_opened(&self, cdp: &Arc<cdp::Cdp>, record: &Arc<Record>, o: Opened) {
        let owner = record.owner_of(&o.by);
        let by = record.page_of(&o.by);
        let may = owner.as_deref().is_some_and(|w| !is_reading(w)) && by.as_deref().is_some_and(|p| record.with(p, |j| j.may_open_a_window()));
        if let (true, Some(owner), Some(me)) = (may, owner, self.me.upgrade()) {
            // It may open one itself before it is taken in.
            record.belongs(&[&o.target], &owner);
            tokio::spawn(async move {
                let _ = me.adopt(&owner, &o.target, o.context.as_deref()).await;
            });
            return;
        }
        let _ = cdp.call("Target.closeTarget", json!({ "targetId": o.target }), None).await;
        if let Some(page) = by {
            record.tell(&page, |j| j.kept_from_opening());
        }
    }

    /// A tab is at an address, and called something. Whether that is new. A tab on its way to an address is empty until
    /// the site answers, and stays known by where it goes. `again`: the pages to be laid out again, for their site's size.
    fn is_at(&self, r: &mut Running, owner: &str, target: &str, address: &str, title: &str, again: &mut Vec<(String, Value)>) -> bool {
        let Some(place) = r.places.get_mut(owner) else { return false };
        let size = place.size;
        let Some(at) = place.tabs.iter().position(|t| t.target == target) else { return false };
        let before = &place.tabs[at];
        if blank_address(address) && !blank_address(&before.address) {
            return false;
        }
        // Another site: its own size, and its own picture. A tab the person sent somewhere is known by that address before
        // it is there, so that its address tells nothing of it.
        let site = kept::page_of(address).map(|u| kept::site_of(&u)).unwrap_or_default();
        let another = site != before.site;
        if !another && before.address == address && before.title == title {
            return false;
        }
        if another {
            let zoom = self.zoom_for(place, owner, &site);
            let icon = self.icon_of(&site).map(|i| i.id);
            let t = &mut place.tabs[at];
            if (t.zoom - zoom).abs() > 0.001 {
                t.zoom = zoom;
                again.push((t.session.clone(), metrics(size, zoom)));
            }
            (t.site, t.icon) = (site, icon);
        }
        let t = &mut place.tabs[at];
        (t.address, t.title) = (address.to_string(), title.to_string());
        // What the page is called often comes after it.
        if is_kept(owner)
            && t.counted == address
            && let Some(kept) = &self.kept
        {
            let _ = kept.is_called(address, title);
        }
        true
    }

    /// Pages the person is on now, in a place whose pages are kept: each is counted once they stayed.
    fn count_visits(&self, r: &mut Running, key: &str, owner: &str) {
        let (Some(_), Some(me)) = (&self.kept, self.me.upgrade()) else { return };
        let record = r.record.clone();
        let Some(place) = r.places.get_mut(owner) else { return };
        for t in place.tabs.iter_mut().filter(|t| t.waiting.is_none() && t.counted != t.address && t.counting != t.address) {
            if kept::page_of(&t.address).is_none() || record.with(&t.session, |j| j.loading.now() || j.loading.failed().is_some()) {
                continue;
            }
            t.counting = t.address.clone();
            let (me, key, owner, target, address) = (me.clone(), key.to_string(), owner.to_string(), t.target.clone(), t.address.clone());
            tokio::spawn(async move {
                tokio::time::sleep(STAYED).await;
                me.stayed(&key, &owner, &target, &address).await;
            });
        }
    }

    /// The person was on a page for a while: if they still are, it is one they were on.
    async fn stayed(&self, key: &str, owner: &str, target: &str, address: &str) {
        let title = {
            let mut all = self.running.lock().await;
            let Some(r) = all.get_mut(key).and_then(Option::as_mut) else { return };
            let record = r.record.clone();
            let Some(t) = r.places.get_mut(owner).and_then(|p| p.tabs.iter_mut().find(|t| t.target == target)) else { return };
            if t.counting == address {
                t.counting.clear();
            }
            if t.address != address || record.with(&t.session, |j| j.loading.now() || j.loading.failed().is_some()) {
                return;
            }
            // A part of the same page is the same page.
            let same = kept::page_of(&t.counted) == kept::page_of(address);
            t.counted = address.to_string();
            if same {
                return;
            }
            t.title.clone()
        };
        if let (Some(kept), Some(set)) = (&self.kept, owner.strip_prefix(PERSON)) {
            let _ = kept.visit(set, address, &title, now_ms());
        }
    }

    /// Asks a page where it is, what it is called and whether all of it came; and, once it did, for its site's picture.
    async fn ask_where(self: Arc<Self>, key: String, owner: String, page: String, cdp: Arc<cdp::Cdp>, record: Arc<Record>) {
        // From now on it says itself when it is called something else. Known only to the worlds that are there, and so said
        // again for each page.
        if !record.with(&page, |j| std::mem::replace(&mut j.titled, true)) {
            let watched = async {
                cdp.call("Runtime.addBinding", json!({ "name": TOLD, "executionContextName": WORLD }), Some(&page)).await?;
                Self::in_our_world(&cdp, &page, TITLES).await
            };
            if !matches!(tokio::time::timeout(ANSWERS_WITHIN, watched).await, Ok(Ok(_))) {
                record.with(&page, |j| j.titled = false);
            }
        }
        let asked = cdp.call("Runtime.evaluate", json!({ "expression": "[location.href, document.title, document.readyState]", "returnByValue": true }), Some(&page));
        let Ok(Ok(v)) = tokio::time::timeout(ANSWERS_WITHIN, asked).await else { return };
        let text = |n: usize| v.pointer(&format!("/result/value/{n}")).and_then(Value::as_str).unwrap_or_default();
        let complete = text(2) == "complete";
        let Some(target) = record.with(&page, |j| {
            if std::mem::take(&mut j.unsure) && complete {
                j.loading.is_as(true);
            }
            j.own_frame()
        }) else {
            return;
        };
        if !blank_address(text(0)) {
            record.shows_a_page(&target);
        }
        let (address, title) = (text(0).to_string(), text(1).chars().take(super::journal::TITLE_AT_MOST).collect());
        record.change(|c| {
            c.named.insert(target, (address.clone(), title));
        });
        if !complete || is_reading(&owner) {
            return;
        }
        let Some(site) = kept::page_of(&address).map(|u| kept::site_of(&u)) else { return };
        if self.icons.of(&site).is_some() || (!is_kept(&owner) && self.icon_of(&site).is_some()) {
            return;
        }
        // Two tabs of a site do not both ask for it.
        self.icons.keep(&site, None);
        let old = self.kept.as_ref().and_then(|k| k.icon_of(&site)).filter(|(_, at)| *at > now_ms() - AN_ICON_LASTS).map(|(icon, _)| icon);
        let Some(icon) = (match old {
            Some(icon) => Some(icon),
            None => icons::fetch(&cdp, &page).await,
        }) else {
            return;
        };
        self.icons.keep(&site, Some(icon.clone()));
        if is_kept(&owner)
            && let Some(kept) = &self.kept
        {
            let _ = kept.keep_icon(&site, &icon);
        }
        if let Some(r) = self.running.lock().await.get_mut(&key).and_then(Option::as_mut) {
            for t in r.places.values_mut().flat_map(|p| p.tabs.iter_mut()).filter(|t| t.site == site) {
                t.icon = Some(icon.id.clone());
            }
        }
        self.changed(&owner);
    }

    /// A site's picture, if it was seen.
    pub(super) fn icon_of(&self, site: &str) -> Option<icons::Icon> {
        if site.is_empty() {
            return None;
        }
        self.icons.of(site).flatten().or_else(|| self.kept.as_ref()?.icon_of(site).map(|(icon, _)| icon))
    }

    /// A site's picture by its name, for the window.
    pub fn icon(&self, id: &str) -> Option<icons::Icon> {
        self.icons.by_id(id).or_else(|| self.kept.as_ref()?.icon(id))
    }

    /// What is known of the sites' pictures is forgotten, but for what is kept with a bookmark or a page: nothing is to tell
    /// of a site that was forgotten.
    pub fn forget_pictures_of_sites(&self) {
        self.icons.forget();
    }

    /// How large a site is drawn in a place: as the person last had it, for their own tabs; in Private and for a session,
    /// as it was since the place was opened.
    pub(super) fn zoom_for(&self, place: &super::Place, owner: &str, site: &str) -> f64 {
        match (owner.strip_prefix(PERSON).filter(|_| is_kept(owner)), &self.kept) {
            (Some(set), Some(kept)) => kept.zoom(set, site),
            _ => place.zooms.get(site).copied().unwrap_or(1.0),
        }
    }

    /// Before a model uses the page in front: a box that waits for the person there is closed, and the model told of it.
    pub(super) async fn put_box_aside(&self, page: &Page) {
        if page.record.tell(&page.id, |j| j.boxes.left_unanswered()).is_some() {
            answer_box(&page.cdp, &page.id, false, None).await;
        }
    }

    /// The tabs of a place are others than before, or stand otherwise (`owner` empty: of every place).
    pub(super) fn changed(&self, owner: &str) {
        let _ = self.views.send(owner.to_string());
        self.events.tell("browser.tabs", None, json!({}));
    }

    /// The places whose tabs changed, from now on.
    pub(super) fn changes(&self) -> tokio::sync::broadcast::Receiver<String> {
        self.views.subscribe()
    }
}
