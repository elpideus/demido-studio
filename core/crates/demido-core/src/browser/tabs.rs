//! A place's tabs, as the person has them (DECISIONS Z28, Z30): what the window is told of each, their order, which are
//! pinned, how one is closed, and how the person's own come back after Demido was started again.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::follow::{answer_box, is_kept};
use super::journal::Record;
use super::{Browser, Going, Page, Place, Running, Tab, TabFacts, blank_address, cdp, laid_out};

/// How long a page is waited for that is asked whether it may be closed.
const CLOSES_WITHIN: Duration = Duration::from_millis(1500);
/// The most tabs of a place that come back.
const COME_BACK_AT_MOST: usize = 2000;

/// A tab as it is kept between restarts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct KeptTab {
    address: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    pinned: bool,
}

/// A place's tabs as they are kept, and which was in front.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct KeptPlace {
    tabs: Vec<KeptTab>,
    #[serde(default)]
    front: usize,
}

impl KeptPlace {
    /// Reads one, or what was kept before there were pins and titles: the addresses alone.
    fn read(v: &Value) -> KeptPlace {
        if let Some(addresses) = v.as_array() {
            let tabs = addresses.iter().filter_map(Value::as_str).map(|a| KeptTab { address: a.to_string(), ..KeptTab::default() }).collect();
            return KeptPlace { tabs, front: usize::MAX };
        }
        serde_json::from_value(v.clone()).unwrap_or_default()
    }

    fn of(place: &Place) -> KeptPlace {
        let kept: Vec<(usize, &Tab)> = place.tabs.iter().enumerate().filter(|(_, t)| !blank_address(&t.address)).collect();
        KeptPlace {
            front: kept.iter().position(|(at, _)| *at == place.active).unwrap_or(usize::MAX),
            tabs: kept.into_iter().map(|(_, t)| KeptTab { address: t.address.clone(), title: t.title.clone(), pinned: t.pinned }).collect(),
        }
    }
}

/// The tab in front of a place, for a view of it: what is done with it is done with the lock on every browser let go.
pub(super) struct Front {
    pub(super) cdp: Arc<cdp::Cdp>,
    pub(super) record: Arc<Record>,
    pub(super) page: String,
    /// How wide and high the page is laid out.
    pub(super) laid_out: (u32, u32),
}

/// What the window is told of a tab.
fn facts(record: &Record, t: &Tab) -> TabFacts {
    let (loading, to, failed, asks, (plays, muted)) =
        record.with(&t.session, |j| (j.loading.now(), j.loading.to().map(str::to_string), j.loading.failed().cloned(), j.boxes.open().is_some(), j.sound.told()));
    TabFacts { id: t.target.clone(), address: t.address.clone(), title: t.title.clone(), loading, to, failed, icon: t.icon.clone(), pinned: t.pinned, waiting: t.waiting.is_some(), asks, plays, muted }
}

/// Moves a tab before another, or to the end. Those that are pinned stay before the others. Whether anything moved.
fn moved(tabs: &mut Vec<Tab>, target: &str, before: Option<&str>) -> bool {
    let Some(from) = tabs.iter().position(|t| t.target == target) else { return false };
    let tab = tabs.remove(from);
    let pinned = tabs.iter().filter(|t| t.pinned).count();
    let wanted = before.and_then(|b| tabs.iter().position(|t| t.target == b)).unwrap_or(tabs.len());
    let to = if tab.pinned { wanted.min(pinned) } else { wanted.max(pinned) };
    tabs.insert(to, tab);
    to != from
}

impl Place {
    /// Changes the tabs, and leaves the one in front in front.
    fn keeping_front<T>(&mut self, change: impl FnOnce(&mut Vec<Tab>) -> T) -> T {
        let front = self.front().map(|t| t.target.clone());
        let got = change(&mut self.tabs);
        if let Some(at) = front.and_then(|f| self.tabs.iter().position(|t| t.target == f)) {
            self.active = at;
        }
        got
    }
}

impl Browser {
    /// Where the person's own tabs are kept between restarts, by place.
    fn kept_tabs_file(&self) -> std::path::PathBuf {
        self.copy.profiles_dir().join("your-tabs.json")
    }

    /// Keeps the person's own tabs, so that they come back after a restart. Never those in Private.
    pub(super) fn keep_tabs(&self, all: &HashMap<String, Option<Running>>) {
        let file = self.kept_tabs_file();
        // From what is kept already: the tabs of a set of sign-ins that is not open now stay kept.
        let before: serde_json::Map<String, Value> = crate::files::read_json_or_aside(&file).unwrap_or_default();
        let mut kept: serde_json::Map<String, Value> = before.clone().into_iter().filter(|(owner, _)| is_kept(owner)).collect();
        for (owner, place) in all.values().flatten().flat_map(|r| r.places.iter()).filter(|(o, _)| is_kept(o)) {
            kept.insert(owner.clone(), json!(KeptPlace::of(place)));
        }
        if kept == before {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::files::write(&file, Value::Object(kept).to_string());
    }

    /// The person's own tabs in a place that was just made: as they were left, in their order. Each stays empty until it
    /// is looked at, so that Demido starting does not load, all at once, everything the person ever left open. `Err`: the
    /// browser ended over it. The place is to be made anew then: with some of its tabs only, the others would be lost.
    pub(super) async fn bring_back(&self, r: &mut Running, owner: &str) -> Result<(), String> {
        if !is_kept(owner) {
            return Ok(());
        }
        let all: Value = std::fs::read_to_string(self.kept_tabs_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let kept = all.get(owner).map(KeptPlace::read).unwrap_or_default();
        let (mut front, mut came) = (None, 0);
        for (at, t) in kept.tabs.into_iter().take(COME_BACK_AT_MOST).enumerate() {
            let Ok(url) = self.person_may_go(&t.address) else { continue };
            let of_servers = self.servers.session_at(&url);
            if blank_address(&t.address) {
                continue;
            }
            match self.new_tab(r, owner, of_servers).await {
                Err(why) if why == super::cdp::STOPPED || !r.cdp.running() => return Err(why),
                Err(_) => continue,
                Ok(()) => {}
            }
            let Some(tab) = r.places.get_mut(owner).and_then(|p| p.tabs.last_mut()) else { continue };
            (tab.address, tab.title, tab.pinned, tab.waiting) = (url.to_string(), t.title, t.pinned, Some(url));
            // Coming back to it is no new visit.
            tab.counted.clone_from(&tab.address);
            tab.site = super::kept::page_of(&tab.address).map(|u| super::kept::site_of(&u)).unwrap_or_default();
            let (site, session) = (tab.site.clone(), tab.session.clone());
            let icon = self.icon_of(&site).map(|i| i.id);
            if let Some(place) = r.places.get_mut(owner) {
                let (zoom, size) = (self.zoom_for(place, owner, &site), place.size);
                if let Some(tab) = place.tabs.last_mut() {
                    (tab.icon, tab.zoom) = (icon, zoom);
                }
                if (zoom - 1.0).abs() > 0.001 {
                    let _ = r.cdp.call("Emulation.setDeviceMetricsOverride", super::metrics(size, zoom), Some(&session)).await;
                }
            }
            if at == kept.front {
                front = Some(came);
            }
            came += 1;
        }
        if let (Some(at), Some(place)) = (front, r.places.get_mut(owner)) {
            place.active = at;
        }
        Ok(())
    }

    /// The tab in front that waits since Demido was started again goes where it was.
    pub(super) fn wake(r: &mut Running, owner: &str) {
        let (cdp, record) = (r.cdp.clone(), r.record.clone());
        if let Some(t) = r.places.get_mut(owner).and_then(Place::front)
            && let Some(url) = t.waiting.take()
        {
            Going { page: Page { cdp, record, id: t.session.clone(), of_servers: t.of_servers.is_some() }, url }.on_its_own();
        }
    }

    fn front_in(r: &mut Running, owner: &str) -> Option<Front> {
        Self::wake(r, owner);
        let (cdp, record) = (r.cdp.clone(), r.record.clone());
        let place = r.places.get_mut(owner)?;
        place.used = Instant::now();
        let size = place.size;
        let t = place.front()?;
        Some(Front { cdp, record, page: t.session.clone(), laid_out: laid_out(size, t.zoom) })
    }

    /// The tab in front of a place, for the window to show. Started, and the place made, when there is none. The window's
    /// view counts as use.
    pub(super) async fn front(&self, owner: &str) -> Result<Front, String> {
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        let running = all.entry(key.clone()).or_default();
        self.place(running, &key, owner).await?;
        running.as_mut().and_then(|r| Self::front_in(r, owner)).ok_or_else(|| "the session has no tab".to_string())
    }

    /// The tab in front, if the place is there: without starting anything.
    pub(super) async fn front_if_any(&self, owner: &str) -> Option<Front> {
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        Self::front_in(all.get_mut(&key)?.as_mut()?, owner)
    }

    /// The tabs of a place, and which is in front.
    pub async fn tabs(&self, owner: &str) -> (Vec<TabFacts>, Option<String>) {
        let key = self.runs_in(owner);
        let mut all = self.running.lock().await;
        let Some(r) = all.get_mut(&key).and_then(Option::as_mut) else { return (Vec::new(), None) };
        Self::listed_in(r, owner).unwrap_or_default()
    }

    pub(super) fn listed_in(r: &mut Running, owner: &str) -> Option<(Vec<TabFacts>, Option<String>)> {
        let place = r.places.get_mut(owner)?;
        let front = place.front().map(|t| t.target.clone());
        Some((place.tabs.iter().map(|t| facts(&r.record, t)).collect(), front))
    }

    /// Puts a tab in front.
    pub async fn activate(&self, owner: &str, target: &str) -> bool {
        let key = self.runs_in(owner);
        let found = {
            let mut all = self.running.lock().await;
            let Some(r) = all.get_mut(&key).and_then(Option::as_mut) else { return false };
            let Some(place) = r.places.get_mut(owner) else { return false };
            let at = place.tabs.iter().position(|t| t.target == target);
            if let Some(at) = at {
                (place.active, place.used) = (at, Instant::now());
                Self::wake(r, owner);
            }
            at.is_some()
        };
        self.changed(owner);
        found
    }

    /// Moves a tab before another of its place, or to the end.
    pub async fn move_tab(&self, owner: &str, target: &str, before: Option<&str>) -> bool {
        self.arrange(owner, |tabs| moved(tabs, target, before)).await
    }

    /// Pins a tab, which puts it behind those that are, or lets it go, which puts it before the others.
    pub async fn pin(&self, owner: &str, target: &str, on: bool) -> bool {
        self.arrange(owner, |tabs| {
            let first = tabs.iter().find(|t| !t.pinned && t.target != target).map(|t| t.target.clone());
            let Some(t) = tabs.iter_mut().find(|t| t.target == target).filter(|t| t.pinned != on) else { return false };
            t.pinned = on;
            moved(tabs, target, first.as_deref());
            true
        })
        .await
    }

    async fn arrange(&self, owner: &str, change: impl FnOnce(&mut Vec<Tab>) -> bool) -> bool {
        let key = self.runs_in(owner);
        let changed = {
            let mut all = self.running.lock().await;
            let Some(place) = all.get_mut(&key).and_then(Option::as_mut).and_then(|r| r.places.get_mut(owner)) else { return false };
            let changed = place.keeping_front(change);
            if changed && is_kept(owner) {
                self.keep_tabs(&all);
            }
            changed
        };
        if changed {
            self.changed(owner);
        }
        changed
    }

    /// Takes a tab out of its place's list, and forgets what it did. Whether it was the last; `None` when it is not there.
    pub(super) fn take_out(r: &mut Running, owner: &str, target: &str) -> Option<bool> {
        let place = r.places.get_mut(owner)?;
        let at = place.tabs.iter().position(|t| t.target == target)?;
        let gone = place.tabs.remove(at);
        r.record.forget(&gone.session, &gone.target);
        if place.active >= at && place.active > 0 {
            place.active -= 1;
        }
        Some(place.tabs.is_empty())
    }

    /// Closes one tab; the last one closed closes the place (in Private, with its cookies).
    pub async fn close_tab(&self, owner: &str, target: &str) {
        self.takes_out(owner, target, true).await;
    }

    /// Whether a page is an empty one, with nothing in it. One that does not answer is not.
    pub(super) async fn shows_nothing(cdp: &cdp::Cdp, page: &str) -> bool {
        let empty = "['', 'about:blank'].includes(location.href) && !document.body?.hasChildNodes()";
        let asked = cdp.call("Runtime.evaluate", json!({ "expression": empty, "returnByValue": true }), Some(page));
        matches!(tokio::time::timeout(CLOSES_WITHIN, asked).await, Ok(Ok(said)) if said.pointer("/result/value") == Some(&json!(true)))
    }

    /// A tab that was opened for a file is closed again once that comes, as browsers have it, and the tab it was opened
    /// from is in front again. Not one with anything in it, nor a place's only tab.
    pub(super) async fn close_if_it_only_gave_a_file(&self, owner: &str, target: &str) {
        let key = self.runs_in(owner);
        let (cdp, page, from, in_front) = {
            let all = self.running.lock().await;
            let Some(r) = all.get(&key).and_then(Option::as_ref) else { return };
            let Some(place) = r.places.get(owner).filter(|p| p.tabs.len() > 1) else { return };
            // One that is not taken in yet is looked at again when it is.
            let (Some(at), Some(from)) = (place.tabs.iter().position(|t| t.target == target), r.record.only_gave_a_file(target)) else { return };
            (r.cdp.clone(), place.tabs[at].session.clone(), from, place.active == at)
        };
        if !Self::shows_nothing(&cdp, &page).await {
            return;
        }
        self.close_tab(owner, target).await;
        if in_front {
            self.activate(owner, &from).await;
        }
    }

    /// A tab whose page closed itself, or ended.
    pub(super) async fn tab_is_gone(&self, owner: &str, target: &str) {
        self.takes_out(owner, target, false).await;
    }

    async fn takes_out(&self, owner: &str, target: &str, close: bool) {
        let key = self.runs_in(owner);
        let last = {
            let mut all = self.running.lock().await;
            let Some(r) = all.get_mut(&key).and_then(Option::as_mut) else { return };
            let Some(last) = Self::take_out(r, owner, target) else { return };
            if close {
                let _ = r.cdp.call("Target.closeTarget", json!({ "targetId": target }), None).await;
            }
            if is_kept(owner) {
                self.keep_tabs(&all);
            }
            last
        };
        if last {
            self.close(owner).await;
        }
        self.changed(owner);
    }

    /// The person closes a tab. A page they did something on may ask them first whether they want to leave it; then it
    /// stays open, with its box over it, until they say. Whether it is closed.
    pub async fn person_closes(&self, owner: &str, target: &str) -> bool {
        let key = self.runs_in(owner);
        let there = {
            let all = self.running.lock().await;
            all.get(&key).and_then(Option::as_ref).and_then(|r| {
                let t = r.places.get(owner)?.tabs.iter().find(|t| t.target == target && t.waiting.is_none())?;
                Some((r.cdp.clone(), r.record.clone(), t.session.clone()))
            })
        };
        if let Some((cdp, record, page)) = there.filter(|(_, record, page)| record.with(page, |j| j.used)) {
            // What it asks now is not what they want to know any more.
            if record.tell(&page, |j| {
                j.boxes.person_went();
                let open = j.boxes.open().is_some();
                j.boxes.gone();
                open
            }) {
                answer_box(&cdp, &page, false, None).await;
            }
            let _ = tokio::time::timeout(CLOSES_WITHIN, cdp.call("Page.close", json!({}), Some(&page))).await;
            let asked = Instant::now();
            while asked.elapsed() < CLOSES_WITHIN {
                if record.owner_of(target).is_none() {
                    return true;
                }
                if record.with(&page, |j| j.boxes.open().is_some()) {
                    // In front, where its box is seen.
                    self.activate(owner, target).await;
                    return false;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        }
        self.close_tab(owner, target).await;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(name: &str, pinned: bool) -> Tab {
        Tab { pinned, address: format!("https://{name}.example/"), title: name.to_uppercase(), ..Tab::empty(name, name, None) }
    }

    fn place(tabs: Vec<Tab>, active: usize) -> Place {
        Place { context: None, served: HashMap::new(), tabs, active, used: Instant::now(), size: (1280, 800), zooms: HashMap::new() }
    }

    fn names(p: &Place) -> String {
        p.tabs.iter().map(|t| t.target.as_str()).collect()
    }

    #[test]
    fn tabs_are_moved_and_pinned_and_the_one_in_front_stays_in_front() {
        let mut p = place(vec![tab("a", true), tab("b", false), tab("c", false), tab("d", false)], 2);
        assert!(p.keeping_front(|t| moved(t, "d", Some("b"))));
        assert_eq!((names(&p).as_str(), p.active), ("adbc", 3), "c is still in front");
        // Never before one that is pinned, nor a pinned one behind the others.
        p.keeping_front(|t| moved(t, "c", Some("a")));
        p.keeping_front(|t| moved(t, "a", None));
        assert_eq!((names(&p).as_str(), p.active), ("acdb", 1));
        assert!(!p.keeping_front(|t| moved(t, "b", None)), "it is there already");
        assert!(!p.keeping_front(|t| moved(t, "gone", None)));
    }

    #[test]
    fn what_is_kept_of_tabs_is_read_again_and_so_is_what_was_kept_before() {
        let p = place(vec![tab("a", true), Tab::empty("e", "e", None), tab("b", false)], 2);
        let kept = KeptPlace::of(&p);
        assert_eq!((kept.tabs.len(), kept.front, kept.tabs[0].pinned), (2, 1, true), "an empty tab is not kept");
        assert_eq!(KeptPlace::read(&json!(kept)), kept);
        let old = KeptPlace::read(&json!(["https://a.example/", "https://b.example/"]));
        assert_eq!(old.tabs.iter().map(|t| t.address.as_str()).collect::<Vec<_>>(), ["https://a.example/", "https://b.example/"]);
        assert_eq!(KeptPlace::read(&json!({ "tabs": 7 })), KeptPlace::default());
    }
}
