//! What pages download (DECISIONS Z23, Z36): kept in Demido's own folder until the person saves or forgets each. A page
//! begins ten by itself; the rest wait for the person's word. None fills the disk.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::Browser;
use super::cdp::Cdp;
use super::follow::is_private;
use super::journal::{AN_ADDRESS_AT_MOST, Record, kept_address};
use crate::events::EventLog;
use crate::tools::files::sized;

/// The largest file a page may download: past it the download is stopped.
const AT_MOST: u64 = 2 * 1024 * 1024 * 1024;
/// How many a page may begin without the person, or a model, doing anything on it.
pub(super) const BY_ITSELF: u32 = 10;
/// How many of those it was not let begin are kept to be let; more of them are only stopped.
const WAIT_AT_MOST: usize = 100;
/// What is left free on the disk, whatever is downloaded.
const LEFT_FREE: u64 = 1024 * 1024 * 1024;
/// How often the disk is looked at while something is downloaded.
const LOOKS_EVERY: Duration = Duration::from_millis(500);
/// Within this, no more than `BY_ITSELF` are let begin of which it is not known from what page they come.
const A_WHILE: Duration = Duration::from_secs(60);

/// A file a page downloaded, or is downloading.
#[derive(Clone, Debug, Default, Serialize, ToSchema)]
#[schema(as = PageDownload)]
pub struct Download {
    /// The browser's own name for it.
    pub id: String,
    /// Whose tab it came from: a session's id, or `person:` and a profile; empty when that is not known.
    pub owner: String,
    /// The name the site gave it.
    pub name: String,
    pub address: String,
    pub received: u64,
    /// Its size, when the site says it.
    pub total: u64,
    /// `downloading`, `done` or `stopped`.
    pub state: String,
    /// Why it stopped, when it did.
    pub why: Option<String>,
    /// When it started, in milliseconds since 1970.
    pub at: i64,
    /// It was stopped because its page began many at once: the person may let it.
    pub many: bool,
    /// The person saved it.
    pub saved: bool,
    /// The tenth of it the window was last told of.
    #[serde(skip)]
    told: u64,
    /// Where it comes from, whole, to begin it again.
    #[serde(skip)]
    whole: Option<String>,
    /// The page that began it.
    #[serde(skip)]
    page: Option<String>,
    /// It was let: the same one begun again takes its place.
    #[serde(skip)]
    again: bool,
    /// The browser that downloads it.
    #[serde(skip)]
    cdp: Weak<Cdp>,
}

impl Download {
    fn comes(&self) -> bool {
        self.state == "downloading"
    }
}

/// All of them, of every browser.
pub(super) struct Downloads {
    all: Mutex<Vec<Download>>,
    dir: PathBuf,
    /// The disk is being looked at.
    watched: AtomicBool,
    /// When those began of which the page is not known.
    strays: Mutex<VecDeque<Instant>>,
    /// The room there is on the disk, for a test.
    #[cfg(test)]
    pub(super) free: Mutex<Option<u64>>,
}

/// The file of a download. A name that is not the browser's own (a GUID) is refused.
fn file_in(dir: &std::path::Path, id: &str) -> Option<PathBuf> {
    (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| dir.join(id))
}

impl Downloads {
    pub(super) fn into(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            all: Mutex::default(),
            dir,
            watched: AtomicBool::new(false),
            strays: Mutex::default(),
            #[cfg(test)]
            free: Mutex::default(),
        })
    }

    pub(super) fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    fn all(&self) -> MutexGuard<'_, Vec<Download>> {
        self.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell(events: &EventLog, d: &Download, instead_of: Option<&str>) {
        events.tell("browser.page_download", Some(&d.owner), json!({ "download": d, "instead_of": instead_of }));
    }

    fn cancel(cdp: &Weak<Cdp>, id: &str) {
        if let Some(cdp) = cdp.upgrade() {
            let id = id.to_string();
            tokio::spawn(async move { cdp.call("Browser.cancelDownload", json!({ "guid": id }), None).await });
        }
    }

    fn remove_file(&self, id: &str) {
        if let Some(file) = file_in(&self.dir, id) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Whether one may begin of which it is not known from what page it comes.
    fn may_stray(&self) -> bool {
        let mut began = self.strays.lock().unwrap_or_else(|e| e.into_inner());
        began.retain(|at| at.elapsed() < A_WHILE);
        let may = began.len() < BY_ITSELF as usize;
        if may {
            began.push_back(Instant::now());
        }
        may
    }

    /// `Browser.downloadWillBegin`.
    pub(super) fn begins(self: &Arc<Self>, p: &Value, record: &Record, events: &Arc<EventLog>, cdp: &Weak<Cdp>) {
        let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let (frame, address, name) = (text("frameId"), text("url"), text("suggestedFilename"));
        // A link that opens a window for its file: that window shows nothing, and the file is the page's with the link.
        let (page, owner) = record.opener_of(&frame).map_or_else(|| (record.page_with(&frame), record.owner_of(&frame)), |(page, owner)| (Some(page), Some(owner)));
        let may = match &page {
            Some(page) => record.with(page, |j| j.may_download()),
            None => self.may_stray(),
        };
        let mut d = Download {
            id: text("guid"),
            owner: owner.unwrap_or_default(),
            name: if name.trim().is_empty() { "download".into() } else { name },
            address: kept_address(&address),
            state: "downloading".into(),
            at: crate::now_ms(),
            whole: Some(address).filter(|a| a.len() <= AN_ADDRESS_AT_MOST),
            page,
            cdp: cdp.clone(),
            ..Download::default()
        };
        let mut all = self.all();
        if !may {
            Self::cancel(cdp, &d.id);
            if all.iter().filter(|x| x.many && x.page == d.page && x.owner == d.owner).count() >= WAIT_AT_MOST {
                return;
            }
            (d.state, d.many, d.why) = ("stopped".into(), true, Some("its page began many at once".into()));
        }
        let before = all.iter().position(|x| x.again && x.page == d.page && x.whole.is_some() && x.whole == d.whole).filter(|_| may).map(|at| all.remove(at).id);
        Self::tell(events, &d, before.as_deref());
        // One that is nobody's may be Private's: nothing of it is written down.
        if may && !d.owner.is_empty() && !is_private(&d.owner) {
            let _ = events.append("browser.page_downloaded", Some(d.owner.as_str()), json!({ "name": d.name, "address": d.address }));
        }
        all.push(d);
        if may && !self.watched.swap(true, Ordering::SeqCst) {
            tokio::spawn(self.clone().watch_the_disk(events.clone()));
        }
    }

    /// `Browser.downloadProgress`. Each change goes to the window, but not a word for each piece of a large file: every
    /// tenth of it, and the end.
    pub(super) fn goes_on(&self, p: &Value, events: &EventLog) {
        let number = |k: &str| p.get(k).and_then(Value::as_f64).unwrap_or(0.0) as u64;
        let (id, state) = (p.get("guid").and_then(Value::as_str).unwrap_or_default(), p.get("state").and_then(Value::as_str).unwrap_or_default());
        let mut all = self.all();
        let Some(d) = all.iter_mut().find(|d| d.id == id).filter(|d| d.state != "stopped") else {
            // One that was stopped or forgotten, and was all there before the browser heard of it.
            if state == "completed" {
                self.remove_file(id);
            }
            return;
        };
        if !d.comes() {
            return;
        }
        (d.received, d.total) = (number("receivedBytes"), number("totalBytes"));
        match state {
            "completed" => d.state = "done".into(),
            "canceled" => (d.state, d.why) = ("stopped".into(), Some("it was stopped".into())),
            _ if d.received > AT_MOST => Self::stop(d, format!("it was larger than Demido keeps ({})", sized(AT_MOST))),
            _ => {}
        }
        let tenth = (d.received * 10).checked_div(d.total).unwrap_or(d.received / (10 * 1024 * 1024));
        if !d.comes() || tenth != d.told {
            d.told = tenth;
            Self::tell(events, d, None);
        }
    }

    fn stop(d: &mut Download, why: String) {
        (d.state, d.why) = ("stopped".into(), Some(why));
        Self::cancel(&d.cdp, &d.id);
    }

    /// Looks at the disk for as long as something is downloaded.
    async fn watch_the_disk(self: Arc<Self>, events: Arc<EventLog>) {
        loop {
            let me = self.clone();
            // A disk of another computer may take long to answer.
            let free = tokio::task::spawn_blocking(move || me.free()).await.ok().flatten();
            {
                let mut all = self.all();
                if let Some(free) = free {
                    for d in Self::fit(&mut all, free) {
                        Self::tell(&events, &d, None);
                    }
                }
                if !all.iter().any(Download::comes) {
                    return self.watched.store(false, Ordering::SeqCst);
                }
            }
            tokio::time::sleep(LOOKS_EVERY).await;
        }
    }

    fn free(&self) -> Option<u64> {
        #[cfg(test)]
        if let Some(free) = *self.free.lock().unwrap() {
            return Some(free);
        }
        crate::system::free_bytes(&self.dir)
    }

    /// Stops those there is no room for: all when the disk is nearly full, and one whose rest does not fit with the rest of
    /// those before it. Which.
    fn fit(all: &mut [Download], free: u64) -> Vec<Download> {
        let mut room = free.saturating_sub(LEFT_FREE);
        let mut out = Vec::new();
        for d in all.iter_mut().filter(|d| d.comes()) {
            let rest = d.total.saturating_sub(d.received);
            if free < LEFT_FREE {
                Self::stop(d, format!("the disk is nearly full: {} is free", sized(free)));
            } else if rest > room {
                Self::stop(d, format!("there is no room for it: {} more, and {} is free", sized(rest), sized(free)));
            } else {
                room -= rest;
                continue;
            }
            out.push(d.clone());
        }
        out
    }

    /// Those of a place, newest first, or every one.
    fn of(&self, owner: Option<&str>) -> Vec<Download> {
        self.all().iter().rev().filter(|d| owner.is_none_or(|o| d.owner == o)).cloned().collect()
    }

    /// Forgets some, with their files; those still coming are stopped. How many.
    fn forget(&self, which: impl Fn(&Download) -> bool) -> usize {
        let gone: Vec<Download> = self.all().extract_if(.., |d| which(d)).collect();
        for d in &gone {
            if d.comes() {
                Self::cancel(&d.cdp, &d.id);
            }
            self.remove_file(&d.id);
        }
        gone.len()
    }
}

/// Begins downloads again in the page they were of, one after the other: a browser takes ten in a second from a page. What
/// is of another site goes through a frame that is not seen, which leaves the page where it is.
const BEGIN_AGAIN: &str = r#"(async (list) => {
  const ours = (address) => { try { const u = new URL(address, location.href); return u.origin === location.origin || u.protocol === 'blob:' || u.protocol === 'data:' } catch { return false } };
  const begin = ([address, name]) => {
    const e = document.createElement(ours(address) ? 'a' : 'iframe');
    e.style.display = 'none';
    if (e.localName === 'a') { e.href = address; e.download = name } else e.src = address;
    document.documentElement.append(e);
    if (e.localName === 'a') { e.click(); e.remove() } else setTimeout(() => e.remove(), 60000);
  };
  list.forEach((one, at) => setTimeout(() => begin(one), at * 150));
})"#;

impl Browser {
    /// What pages downloaded, newest first: an owner's, or every one.
    pub fn downloads(&self, owner: Option<&str>) -> Vec<Download> {
        self.downloads.of(owner)
    }

    /// A download that finished, and its file.
    pub fn download(&self, id: &str) -> Option<(Download, PathBuf)> {
        let d = self.downloads.all().iter().find(|d| d.id == id && d.state == "done").cloned()?;
        let file = file_in(self.downloads.dir(), id)?;
        file.is_file().then_some((d, file))
    }

    /// The person saves a download.
    pub fn download_is_saved(&self, id: &str) {
        let mut all = self.downloads.all();
        if let Some(d) = all.iter_mut().find(|d| d.id == id && !d.saved) {
            d.saved = true;
            Downloads::tell(&self.events, d, None);
        }
    }

    /// Forgets a download, and deletes its file; one still coming is stopped first.
    pub fn forget_download(&self, id: &str) -> bool {
        self.downloads.forget(|d| d.id == id) > 0
    }

    /// Those that a place's pages began at once and that were stopped: `yes` has the pages begin them again, and any more
    /// they like until another page is there; no forgets them. How many.
    pub async fn let_downloads(&self, owner: &str, yes: bool) -> Result<usize, String> {
        if !yes {
            return Ok(self.downloads.forget(|d| d.many && d.owner == owner));
        }
        let asked: Vec<Download> = {
            let mut all = self.downloads.all();
            all.iter_mut()
                .filter(|d| d.many && d.owner == owner)
                .map(|d| {
                    (d.many, d.again) = (false, true);
                    Downloads::tell(&self.events, d, None);
                    d.clone()
                })
                .collect()
        };
        let mut by_page: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for d in &asked {
            let (Some(page), Some(whole)) = (&d.page, &d.whole) else { continue };
            match by_page.iter_mut().find(|(p, _)| p == page) {
                Some((_, list)) => list.push((whole.clone(), d.name.clone())),
                None => by_page.push((page.clone(), vec![(whole.clone(), d.name.clone())])),
            }
        }
        let key = self.runs_in(owner);
        let there = {
            let running = self.running.lock().await;
            running.get(&key).and_then(Option::as_ref).and_then(|r| {
                let tabs: Vec<String> = r.places.get(owner)?.tabs.iter().map(|t| t.session.clone()).collect();
                Some((r.cdp.clone(), r.record.clone(), tabs))
            })
        };
        let mut begun = 0;
        if let Some((cdp, record, tabs)) = there {
            for (page, list) in by_page.into_iter().filter(|(p, _)| tabs.contains(p)) {
                record.with(&page, |j| j.lets_downloads = true);
                if Self::in_our_world(&cdp, &page, &format!("{BEGIN_AGAIN}({})", json!(list))).await.is_ok() {
                    begun += list.len();
                }
            }
        }
        if begun == 0 && !asked.is_empty() {
            return Err("the page that began them is not there any more: open it again, and download them there".into());
        }
        Ok(begun)
    }

    /// Private forgets what was downloaded in it once it is closed.
    pub(super) fn private_forgets(&self, owner: &str) {
        if is_private(owner) && self.downloads.forget(|d| d.owner == owner) > 0 {
            self.events.tell("browser.downloads_gone", Some(owner), json!({}));
        }
    }

    /// A download that finished, for a test.
    #[cfg(test)]
    pub(crate) fn has_downloaded(&self, name: &str, bytes: &[u8]) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        std::fs::create_dir_all(self.downloads.dir()).unwrap();
        std::fs::write(file_in(self.downloads.dir(), &id).unwrap(), bytes).unwrap();
        let size = bytes.len() as u64;
        self.downloads.all().push(Download { id: id.clone(), name: name.into(), received: size, total: size, state: "done".into(), at: crate::now_ms(), ..Download::default() });
        id
    }

    /// The room there is on the disk, for a test.
    #[cfg(test)]
    pub(super) fn has_free(&self, bytes: u64) {
        *self.downloads.free.lock().unwrap() = Some(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coming(id: &str, received: u64, total: u64) -> Download {
        Download { id: id.into(), received, total, state: "downloading".into(), ..Download::default() }
    }

    #[test]
    fn what_the_disk_has_no_room_for_is_stopped() {
        let gb = 1024 * 1024 * 1024;
        let mut all = vec![coming("a", gb, 2 * gb), coming("b", 0, 2 * gb), coming("c", 5, 0), Download { state: "done".into(), ..coming("d", 9 * gb, 9 * gb) }];
        assert!(Downloads::fit(&mut all, 10 * gb).is_empty(), "there is room for all");
        // Three free: one is left so, one is the rest of the first, and the second needs two.
        let stopped = Downloads::fit(&mut all, 3 * gb);
        assert_eq!(stopped.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(stopped[0].why.as_deref().unwrap().starts_with("there is no room for it: 2"), "{:?}", stopped[0].why);
        // Nearly full: what comes is stopped, what is there stays.
        let stopped = Downloads::fit(&mut all, gb - 1);
        assert_eq!(stopped.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert!(stopped[0].why.as_deref().unwrap().starts_with("the disk is nearly full"), "{:?}", stopped[0].why);
        assert_eq!(all[3].state, "done");
    }

    #[test]
    fn a_file_has_no_name_but_the_browsers_own() {
        let dir = std::path::Path::new("/x");
        assert_eq!(file_in(dir, "a1-b2"), Some(dir.join("a1-b2")));
        for id in ["", "../a", "a/b", "g", &"a".repeat(65)] {
            assert_eq!(file_in(dir, id), None, "{id}");
        }
    }
}
