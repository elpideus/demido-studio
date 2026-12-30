//! The person's view of a session's browser, and their hands on it (DECISIONS Z12 to Z16).
//!
//! Over one WebSocket: the tab in front is drawn as the browser draws it (Chromium's screencast, a JPEG
//! picture each time the page changes, sent on only when the window took the one before, so a slow window is
//! never flooded); the tabs and their addresses and titles as they change. From the window: the mouse, the
//! keys, text pasted, an address, back, forward, reload, the tabs, and a point or a box to describe for the
//! person's marks. What the person does goes to the same tab the model's tools use; the person can go anywhere a
//! model's page can (the public internet, through Demido's proxy), with no robots.txt to keep to, since it is the
//! person browsing.
//!
//! What happens in the tabs is gone after elsewhere, view or not (`follow`): the view is woken when something of its
//! place changed, and tells the window what is other than it last told.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use serde_json::{Value, json};

use super::Browser;
use super::cdp::{Cdp, News};
use super::follow::answer_box;
use super::tabs::Front;

/// Describes the element at a point, or the smallest one that holds a box, in words for a model: its kind, its
/// words, where it leads, and a selector to find it again. Run in Demido's own world on the page.
pub const DESCRIBE: &str = r#"(x, y, w, h) => {
  let el = document.elementFromPoint(w ? x + w / 2 : x, h ? y + h / 2 : y);
  if (!el) return null;
  // A drawing's insides are the drawing.
  if (el.closest('svg')) el = el.closest('svg');
  // A box: the smallest element that covers most of it (a box drawn by hand is never exact).
  const cover = (e) => {
    const r = e.getBoundingClientRect();
    const ix = Math.max(0, Math.min(r.right, x + w) - Math.max(r.left, x));
    const iy = Math.max(0, Math.min(r.bottom, y + h) - Math.max(r.top, y));
    return (ix * iy) / (w * h);
  };
  if (w && h) while (el.parentElement && cover(el) < 0.7) el = el.parentElement;
  const tidy = (s) => (s || '').replace(/\s+/g, ' ').trim();
  // A box's words are those inside it; a point's, those of what is there.
  const within = () => {
    const parts = [];
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    for (let n = walk.nextNode(); n && parts.join(' ').length < 400; n = walk.nextNode()) {
      if (!n.textContent.trim()) continue;
      range.selectNodeContents(n);
      const r = range.getBoundingClientRect();
      const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
      if (cx >= x && cx <= x + w && cy >= y && cy <= y + h) parts.push(n.textContent);
    }
    return tidy(parts.join(' '));
  };
  const path = (e) => {
    const parts = [];
    while (e && e.nodeType === 1 && e !== document.body && parts.length < 4) {
      let p = e.tagName.toLowerCase();
      if (e.id) { parts.unshift(p + '#' + CSS.escape(e.id)); break; }
      p += [...e.classList].slice(0, 2).map((c) => '.' + CSS.escape(c)).join('');
      const same = e.parentElement ? [...e.parentElement.children].filter((c) => c.tagName === e.tagName) : [];
      if (same.length > 1) p += ':nth-of-type(' + (same.indexOf(e) + 1) + ')';
      parts.unshift(p);
      e = e.parentElement;
    }
    return parts.join(' > ');
  };
  const r = el.getBoundingClientRect();
  const link = el.closest('a[href]');
  return {
    tag: el.tagName.toLowerCase(),
    role: el.getAttribute('role'),
    label: el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('alt') || (el.tagName.toLowerCase() === 'svg' ? tidy(el.querySelector('title')?.textContent) || null : null),
    text: (w && h ? within() : tidy(el.innerText || el.value || el.textContent)).slice(0, 300),
    href: link ? link.href : null,
    selector: path(el),
    box: [r.left, r.top, r.width, r.height],
  };
}"#;

/// The cursor a browser shows at a point: the page's own, else the text bar over words and fields, the pointer
/// over a link, the arrow elsewhere. Run in Demido's own world on the page.
pub const CURSOR: &str = r#"(x, y) => {
  const el = document.elementFromPoint(x, y);
  if (!el) return 'default';
  const own = getComputedStyle(el).cursor;
  if (own && own !== 'auto') return own.split(',').pop().trim();
  if (el.closest('a[href]')) return 'pointer';
  if (el.isContentEditable || el.matches('textarea, input:not([type=button], [type=submit], [type=reset], [type=checkbox], [type=radio], [type=range], [type=color], [type=file], [type=image])')) return 'text';
  const at = document.caretRangeFromPoint ? document.caretRangeFromPoint(x, y) : null;
  if (at && at.startContainer.nodeType === 3 && at.startContainer.textContent.trim()) {
    const words = document.createRange();
    words.selectNodeContents(at.startContainer);
    for (const r of words.getClientRects()) if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return 'text';
  }
  return 'default';
}"#;

/// What is at a point, for Demido's own menu on a right-click the page left to the browser (Z23): a link, a
/// picture, the words chosen, a box to write in. `null` when the page answered with a menu of its own. Run in
/// Demido's own world on the page.
pub const MENU: &str = r#"(x, y) => {
  const heard = window.__demidoMenu;
  if (!heard || Date.now() - heard.at > 3000 || heard.prevented) return null;
  window.__demidoMenu = null;
  const el = document.elementFromPoint(x, y);
  const link = el && el.closest('a[href]');
  const picture = el && el.closest('img');
  const field = el && el.closest('textarea, input, [contenteditable=""], [contenteditable="true"]');
  const active = document.activeElement;
  let chosen = String(getSelection());
  if (!chosen && active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA') && active.type !== 'password') {
    try { chosen = active.value.substring(active.selectionStart, active.selectionEnd); } catch (_) {}
  }
  return {
    link: link ? link.href : null,
    linkWords: link ? (link.innerText || '').trim().slice(0, 80) : null,
    picture: picture ? (picture.currentSrc || picture.src) : null,
    chosen: chosen.slice(0, 2000),
    editable: Boolean(field) && !(field.tagName === 'INPUT' && field.type === 'password'),
  };
}"#;

/// What the person copied (Z23): what the page put on the clipboard when it heard the copy, or else the words
/// chosen, as a browser copies them; nothing when the page refused it. Run in Demido's own world on the page.
pub const COPIED: &str = r#"(() => {
  const heard = window.__demidoCopied;
  window.__demidoCopied = null;
  if (heard && heard.set) return heard.set;
  if (heard && heard.prevented) return '';
  const active = document.activeElement;
  if (active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA')) {
    if (active.type === 'password') return '';
    try { return active.value.substring(active.selectionStart, active.selectionEnd); } catch (_) { return ''; }
  }
  return String(getSelection());
})()"#;

/// How many times words are on the page, as finding counts them (Z23).
const COUNT: &str = r#"(words) => {
  const all = (document.body ? document.body.innerText : '').toLowerCase();
  const w = words.toLowerCase();
  let n = 0;
  for (let at = all.indexOf(w); at >= 0 && n < 10000; at = all.indexOf(w, at + w.length)) n++;
  return n;
}"#;

/// The cursors the window shows: CSS's own names, never a picture from the page.
const CURSORS: &[&str] = &[
    "default",
    "pointer",
    "text",
    "vertical-text",
    "crosshair",
    "move",
    "grab",
    "grabbing",
    "not-allowed",
    "no-drop",
    "help",
    "wait",
    "progress",
    "copy",
    "alias",
    "cell",
    "context-menu",
    "zoom-in",
    "zoom-out",
    "col-resize",
    "row-resize",
    "ew-resize",
    "ns-resize",
    "nesw-resize",
    "nwse-resize",
    "n-resize",
    "s-resize",
    "e-resize",
    "w-resize",
    "ne-resize",
    "nw-resize",
    "se-resize",
    "sw-resize",
    "all-scroll",
    "none",
];

/// How long a page is waited for that is asked something small. One whose site has not answered yet says nothing until it
/// has, and what the person does next is not to wait for that, least of all their "stop".
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);
/// And one that did not answer the last time: what the person does is still sent to it, but they are not to wait for each.
const STUCK_ANSWERS_WITHIN: Duration = Duration::from_millis(300);
/// How long without a word from the window before its view counts as gone.
const QUIET_AT_MOST: Duration = Duration::from_secs(120);

fn said(kind: &str, data: Value) -> Message {
    let mut v = data;
    v["type"] = json!(kind);
    Message::Text(v.to_string().into())
}

/// The screencast of one tab, at the size the window shows it, begun anew: its first picture is of the page as it is now.
async fn watch(cdp: &Cdp, page: &str, size: (u32, u32), scale: f64) {
    let _ = soon(cdp.call("Page.stopScreencast", json!({}), Some(page))).await;
    let asked = json!({ "format": "jpeg", "quality": 70, "maxWidth": (f64::from(size.0) * scale) as u32, "maxHeight": (f64::from(size.1) * scale) as u32, "everyNthFrame": 1 });
    let _ = soon(cdp.call("Page.startScreencast", asked, Some(page))).await;
}

/// Whether the pictures that come are of the page as it is laid out for the window. When that changes, the browser
/// sometimes draws nothing until something moves on the page, and while a picture of all of a page is taken, it draws the
/// page as high as it is. A picture of another size is not shown: what is pressed on it would land somewhere else. The
/// right one is asked for until it comes.
#[derive(Default)]
struct Drawing {
    /// When the screencast is begun anew, unless the right picture came before.
    again: Option<Instant>,
    tries: u32,
}

/// How long the right picture is waited for at first; twice as long each time after that.
const DRAWN_WITHIN: Duration = Duration::from_millis(150);
/// After so many times (nearly ten seconds) what comes is shown as it is: better than nothing.
const TRIES: u32 = 6;

impl Drawing {
    /// The page is laid out otherwise, or another is shown: its picture is due.
    fn begins(&mut self, now: Instant) {
        (self.again, self.tries) = (Some(now + DRAWN_WITHIN), 0);
    }

    /// The screencast was begun once more, as nothing right had come.
    fn asked_again(&mut self, now: Instant) {
        self.tries += 1;
        self.again = (self.tries < TRIES).then(|| now + DRAWN_WITHIN * 2u32.pow(self.tries));
    }

    /// A picture came of a page so wide and high. Whether it is to be shown.
    fn came(&mut self, wide_and_high: (f64, f64), laid_out: (u32, u32), now: Instant) -> bool {
        let near = |a: f64, b: u32| (a - f64::from(b)).abs() <= 1.0;
        if near(wide_and_high.0, laid_out.0) && near(wide_and_high.1, laid_out.1) {
            *self = Self::default();
            return true;
        }
        if self.again.is_none() && self.tries < TRIES {
            self.begins(now);
        }
        self.again.is_none()
    }
}

/// Copies out of the page as a browser's Ctrl+C (or Ctrl+X) does, and gives back what was copied (Z23): the page
/// hears it as a copy, and what it put on the clipboard, or else the words chosen, come back.
pub(super) async fn copy(cdp: &Cdp, page: &str, cut: bool) -> String {
    let (key, code, n) = if cut { ("x", "KeyX", 88) } else { ("c", "KeyC", 67) };
    let _ = Browser::in_our_world(cdp, page, "window.__demidoCopied = null").await;
    for kind in ["rawKeyDown", "keyUp"] {
        let mut k = json!({ "type": kind, "key": key, "code": code, "modifiers": 2, "windowsVirtualKeyCode": n, "nativeVirtualKeyCode": n });
        if kind == "rawKeyDown" {
            k["commands"] = json!([if cut { "cut" } else { "copy" }]);
        }
        let _ = cdp.call("Input.dispatchKeyEvent", k, Some(page)).await;
    }
    Browser::in_our_world(cdp, page, COPIED).await.ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// Finds words in the page, the next or the one before, as a browser's find bar does (Z23). `finding`: the words
/// found last, which of them is chosen (from 1; 0 when none is), and how many there are.
pub(super) async fn find(cdp: &Cdp, page: &str, finding: &mut (String, u64, u64), words: &str, back: bool) {
    let quoted = serde_json::to_string(words).unwrap_or_default();
    if words != finding.0 {
        let _ = Browser::in_our_world(cdp, page, "getSelection().removeAllRanges()").await;
        let count = Browser::in_our_world(cdp, page, &format!("({COUNT})({quoted})")).await.ok().and_then(|v| v.as_u64()).unwrap_or(0);
        *finding = (words.to_string(), 0, count);
    }
    let found = Browser::in_our_world(cdp, page, &format!("window.find({quoted}, false, {back}, true, false, false, false)")).await.ok() == Some(Value::Bool(true));
    let (_, at, count) = finding;
    *at = match (found, *count) {
        (false, _) | (_, 0) => 0,
        (true, c) if back => {
            if *at <= 1 {
                c
            } else {
                *at - 1
            }
        }
        (true, c) => *at % c + 1,
    };
}

/// The editing command a key with Ctrl (or Cmd, on a Mac) means, as a browser runs it: select all, undo, redo.
/// Copying and cutting go through `copy`, which also brings back what was copied.
fn editing(key: &str, modifiers: i64) -> Option<&'static str> {
    // The protocol's modifiers: Alt 1, Ctrl 2, Meta 4, Shift 8.
    let (ctrl, shift, alt) = (modifiers & 2 != 0 || modifiers & 4 != 0, modifiers & 8 != 0, modifiers & 1 != 0);
    if !ctrl || alt {
        return None;
    }
    match (key.to_lowercase().as_str(), shift) {
        ("a", false) => Some("selectAll"),
        ("z", false) => Some("undo"),
        ("z", true) | ("y", false) => Some("redo"),
        _ => None,
    }
}

/// Back or forward in the tab's history. The empty page a tab starts on is no page of it.
async fn step(cdp: &Cdp, page: &str, by: i64) -> Result<(), String> {
    let history = cdp.call("Page.getNavigationHistory", json!({}), Some(page)).await?;
    let at = history.get("currentIndex").and_then(Value::as_i64).unwrap_or(0) + by;
    let entries = history.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();
    if let Some(entry) = usize::try_from(at).ok().and_then(|i| entries.get(i)).filter(|e| e.get("url").and_then(Value::as_str) != Some("about:blank")) {
        cdp.call("Page.navigateToHistoryEntry", json!({ "entryId": entry.get("id") }), Some(page)).await?;
    }
    Ok(())
}

/// What a page says to something small, if it answers soon.
async fn soon(asked: impl Future<Output = Result<Value, String>>) -> Option<Value> {
    tokio::time::timeout(ANSWERS_WITHIN, asked).await.ok()?.ok()
}

/// Does something of the person's on a page, and waits until the page took it: not for one that takes longer than this, nor
/// for one that put a box up at it, which takes nothing more until the box is answered. Whether it did either.
async fn put(front: &Front, method: &str, params: Value, within: Duration) -> bool {
    let boxed = async {
        loop {
            tokio::time::sleep(Duration::from_millis(40)).await;
            if front.has_a_box() {
                break;
            }
        }
    };
    tokio::select! {
        _ = front.cdp.call(method, params, Some(&front.page)) => true,
        () = boxed => true,
        () = tokio::time::sleep(within) => false,
    }
}

/// Whether a page did not answer only just now, so that asking it again tells nothing.
fn just_silent(stuck: Option<Instant>) -> bool {
    stuck.is_some_and(|since| since.elapsed() < ANSWERS_WITHIN)
}

/// Something of the page that takes it a little longer to say, if it says anything.
async fn if_it_says<T>(stuck: &mut Option<Instant>, asked: impl Future<Output = T>) -> Option<T> {
    if just_silent(*stuck) {
        return None;
    }
    let got = tokio::time::timeout(ANSWERS_WITHIN * 3, asked).await.ok();
    *stuck = got.is_none().then(Instant::now);
    got
}

impl Front {
    fn has_a_box(&self) -> bool {
        self.record.with(&self.page, |j| j.boxes.open().is_some())
    }

    /// The person sends the page away themselves: what comes there may ask them anew (Z31).
    fn person_went(&self) {
        self.record.with(&self.page, |j| j.boxes.person_went());
    }
}

/// A window's view of a place.
struct View {
    browser: Arc<Browser>,
    owner: String,
    front: Front,
    news: tokio::sync::broadcast::Receiver<News>,
    /// The size the window shows the page at, once it said so, and how fine.
    size: (u32, u32),
    scale: f64,
    watching: bool,
    drawing: Drawing,
    /// When the page in front last did not answer in time, until it does.
    stuck: Option<Instant>,
    /// What the window was last told of each thing.
    told: HashMap<&'static str, Value>,
    began: Instant,
    /// Whether the window is on the computer Demido runs on.
    here: bool,
}

impl View {
    /// Tells the window something that is other than it was last told.
    async fn tell(&mut self, socket: &mut WebSocket, kind: &'static str, data: Value) {
        if self.told.get(kind) != Some(&data) {
            let _ = socket.send(said(kind, data.clone())).await;
            self.told.insert(kind, data);
        }
    }

    /// Tells the window how the place stands: its tabs first, then what the page in front asks.
    async fn tell_all(&mut self, socket: &mut WebSocket) {
        let (tabs, front) = self.browser.tabs(&self.owner).await;
        self.tell(socket, "tabs", json!({ "tabs": tabs, "front": front })).await;
        let zoom = self.browser.zoom_of(&self.owner).await;
        self.tell(socket, "zoomed", json!({ "zoom": zoom })).await;
        let (files, asks, other) = self.front.record.with(&self.front.page, |j| (j.chooser.as_ref().map(|(mode, _)| mode.clone()), j.boxes.open().cloned(), j.not_opened.clone()));
        self.tell(socket, "files", json!({ "mode": files })).await;
        self.tell(socket, "box", json!({ "box": asks })).await;
        self.tell(socket, "notOpened", json!({ "address": other })).await;
        let sound = self.browser.sound_of(&self.owner, self.here).await;
        self.tell(socket, "sound", json!({ "sound": sound })).await;
        // What a server's page here wants to load, for the window to ask the person about (T34).
        let wants = self.browser.wants(&self.owner).await;
        self.tell(socket, "wants", json!({ "hosts": wants })).await;
    }

    /// Does something of the person's on the page in front.
    async fn put(&mut self, method: &str, params: Value) {
        let within = if self.stuck.is_some() { STUCK_ANSWERS_WITHIN } else { ANSWERS_WITHIN };
        self.stuck = (!put(&self.front, method, params, within).await).then(Instant::now);
    }

    /// Draws the page in front from now on.
    async fn watch(&mut self) {
        watch(&self.front.cdp, &self.front.page, self.size, self.scale).await;
        self.drawing.begins(Instant::now());
    }

    /// The place was laid out otherwise by this window itself.
    async fn is_laid_out(&mut self) {
        if let Some(now) = self.browser.front_if_any(&self.owner).await.filter(|now| now.page == self.front.page) {
            self.front.laid_out = now.laid_out;
        }
        if self.watching {
            self.watch().await;
        }
    }

    /// Something of the place changed. `Err`: there is nothing to look at any more.
    async fn catch_up(&mut self, socket: &mut WebSocket) -> Result<(), ()> {
        match self.browser.front_if_any(&self.owner).await {
            // The person chose another tab, a model's tool did, or the one before was closed: that one is watched.
            Some(now) if now.page != self.front.page => {
                let _ = soon(self.front.cdp.call("Page.stopScreencast", json!({}), Some(&self.front.page))).await;
                self.shows(now);
                if self.watching {
                    self.watch().await;
                }
            }
            // Another window shows it at another size, or its site is drawn larger or smaller.
            Some(now) if now.laid_out != self.front.laid_out => {
                self.front.laid_out = now.laid_out;
                if self.watching {
                    self.watch().await;
                }
            }
            Some(_) => {}
            // Closed, or the browser ended: again, on a fresh tab.
            None => {
                let ended = !self.front.cdp.running();
                let by_itself = ended && !self.front.cdp.was_ended();
                let front =
                    if by_itself && self.began.elapsed() < Duration::from_secs(10) { Err("Demido's browser ended as soon as it had begun".into()) } else { self.browser.front(&self.owner).await };
                match front {
                    Ok(front) => {
                        if ended {
                            self.began = Instant::now();
                        }
                        self.shows(front);
                        self.browser.resize(&self.owner, self.size.0, self.size.1).await;
                        self.is_laid_out().await;
                    }
                    Err(why) => {
                        let _ = socket.send(said("problem", json!({ "message": why }))).await;
                        return Err(());
                    }
                }
            }
        }
        self.tell_all(socket).await;
        Ok(())
    }

    fn shows(&mut self, front: Front) {
        if !Arc::ptr_eq(&self.front.cdp, &front.cdp) {
            self.news = front.cdp.listen();
        }
        self.front = front;
        self.stuck = None;
        // Each of these is of the page in front.
        for kind in ["zoomed", "files", "box", "notOpened"] {
            self.told.remove(kind);
        }
    }
}

/// The window's view of a session's browser, until it closes. `here`: the window is on the computer Demido runs on.
pub async fn serve(socket: WebSocket, browser: Arc<Browser>, session: String, here: bool) {
    // Known before the browser is started, which has sound only for a window here (Z34).
    browser.looks(&session, here, true).await;
    show(socket, browser.clone(), session.clone(), here).await;
    browser.looks(&session, here, false).await;
}

async fn show(mut socket: WebSocket, browser: Arc<Browser>, session: String, here: bool) {
    let mut changes = browser.changes();
    let front = match browser.front(&session).await {
        Ok(front) => front,
        Err(why) => {
            let _ = socket.send(said("problem", json!({ "message": why }))).await;
            return;
        }
    };
    let mut view = View {
        browser: browser.clone(),
        owner: session.clone(),
        news: front.cdp.listen(),
        front,
        size: (1280, 800),
        scale: 1.0,
        watching: false,
        drawing: Drawing::default(),
        stuck: None,
        told: HashMap::new(),
        began: Instant::now(),
        here,
    };
    // Who has the browser (Z23), as it changes.
    let mut turns = browser.turns().listen();
    view.tell_all(&mut socket).await;
    let _ = socket.send(said("turn", json!({ "turn": browser.turns().of(&session) }))).await;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let mut last_word = Instant::now();
    // Where the mouse last was, to say which cursor the page wants there, a few times a second at most.
    let mut hovering: Option<(f64, f64)> = None;
    let mut shown_cursor = String::from("default");
    let mut look = tokio::time::interval(Duration::from_millis(90));
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // What is being found in the page: the words, which of them is chosen, and how many there are.
    let mut finding: (String, u64, u64) = (String::new(), 0, 0);
    loop {
        tokio::select! {
            got = socket.recv() => {
                let Some(Ok(message)) = got else { break };
                last_word = Instant::now();
                let Message::Text(text) = message else { continue };
                let Ok(asked) = serde_json::from_str::<Value>(&text) else { continue };
                let num = |k: &str| asked.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                let text_of = |k: &str| asked.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                let is = |k: &str| asked.get(k).and_then(Value::as_bool).unwrap_or(false);
                let what = text_of("type");
                // A page with a box open takes nothing until it is answered; and nothing meant for the page answers it.
                if matches!(what.as_str(), "mouse" | "key" | "text" | "ime" | "touch" | "copy" | "find" | "describe") && view.front.has_a_box() { continue }
                let touches = |front: &Front| { browser.turns().touched(&session); front.record.with(&front.page, |j| j.touch()); };
                match what.as_str() {
                    "size" => {
                        view.size = ((num("width") as u32).max(320), (num("height") as u32).max(240));
                        view.scale = num("scale").clamp(1.0, 2.0);
                        view.watching = true;
                        browser.resize(&session, view.size.0, view.size.1).await;
                        view.is_laid_out().await;
                    }
                    "mouse" => {
                        let kind = text_of("event");
                        match kind.as_str() {
                            "mousePressed" | "mouseReleased" => touches(&view.front),
                            "mouseWheel" => browser.turns().touched(&session),
                            "mouseMoved" => {}
                            _ => continue,
                        }
                        // Told sixty times a second: a page that answers nothing is asked now and then whether it does again.
                        if matches!(kind.as_str(), "mouseMoved" | "mouseWheel") && just_silent(view.stuck) { continue }
                        view.put("Input.dispatchMouseEvent", json!({
                            "type": kind, "x": num("x"), "y": num("y"), "button": asked.get("button").cloned().unwrap_or(json!("none")),
                            "buttons": num("buttons") as i64, "clickCount": num("clickCount") as i64, "modifiers": num("modifiers") as i64,
                            "deltaX": num("deltaX"), "deltaY": num("deltaY"),
                        })).await;
                        if view.front.has_a_box() || view.stuck.is_some() { continue }
                        if kind == "mouseMoved" || kind == "mouseReleased" { hovering = Some((num("x"), num("y"))); }
                        let (cdp, page) = (&view.front.cdp, &view.front.page);
                        // A right-click the page left to the browser: Demido's own menu, of what is there (Z23).
                        if kind == "mouseReleased" && asked.get("button").and_then(Value::as_str) == Some("right") {
                            let there = soon(Browser::in_our_world(cdp, page, &format!("({MENU})({}, {})", num("x"), num("y")))).await.filter(|t| !t.is_null());
                            if let Some(there) = there { let _ = socket.send(said("menu", json!({ "there": there }))).await; }
                        }
                        // Whether the person is in a password box: the window says what the model can then use.
                        if kind == "mouseReleased" {
                            let focus = soon(cdp.call("Runtime.evaluate", json!({ "expression": "document.activeElement ? document.activeElement.type === 'password' : false", "returnByValue": true }), Some(page))).await;
                            let password = focus.and_then(|f| f.pointer("/result/value").and_then(Value::as_bool)).unwrap_or(false);
                            let _ = socket.send(said("focus", json!({ "password": password }))).await;
                        }
                    }
                    "key" => {
                        let kind = text_of("event");
                        match kind.as_str() {
                            "keyDown" | "rawKeyDown" | "char" => touches(&view.front),
                            "keyUp" => browser.turns().touched(&session),
                            _ => continue,
                        }
                        let mut key = json!({ "type": kind, "key": text_of("key"), "code": text_of("code"), "modifiers": num("modifiers") as i64,
                            "windowsVirtualKeyCode": num("keyCode") as i64, "nativeVirtualKeyCode": num("keyCode") as i64 });
                        let typed = text_of("text");
                        if !typed.is_empty() { key["text"] = json!(typed); key["unmodifiedText"] = json!(typed); }
                        // The editing keys a browser knows, said as its commands, as on every system.
                        if kind != "keyUp" && let Some(command) = editing(&text_of("key"), num("modifiers") as i64) { key["commands"] = json!([command]); }
                        view.put("Input.dispatchKeyEvent", key).await;
                    }
                    "text" => { touches(&view.front); view.put("Input.insertText", json!({ "text": text_of("text") })).await; }
                    // Words being put together with an input method (IME), not yet written (Z23).
                    "ime" => {
                        touches(&view.front);
                        view.put("Input.imeSetComposition", json!({ "text": text_of("text"), "selectionStart": num("start") as i64, "selectionEnd": num("end") as i64 })).await;
                    }
                    "touch" => {
                        let kind = text_of("event");
                        if !matches!(kind.as_str(), "touchStart" | "touchMove" | "touchEnd" | "touchCancel") { continue }
                        touches(&view.front);
                        let points: Vec<Value> = asked.get("points").and_then(Value::as_array).map(|all| all.iter().take(10).map(|p| json!({
                            "x": p.get("x").and_then(Value::as_f64).unwrap_or(0.0), "y": p.get("y").and_then(Value::as_f64).unwrap_or(0.0), "id": p.get("id").and_then(Value::as_f64).unwrap_or(0.0),
                        })).collect()).unwrap_or_default();
                        view.put("Input.dispatchTouchEvent", json!({ "type": kind, "touchPoints": points, "modifiers": num("modifiers") as i64 })).await;
                    }
                    // Copying out of the page onto the person's own clipboard (Z23): the page hears it as a copy, and
                    // what it gave, or the words chosen, go to the window, which puts them on the clipboard.
                    "copy" => {
                        let copied = if_it_says(&mut view.stuck, copy(&view.front.cdp, &view.front.page, is("cut"))).await.unwrap_or_default();
                        let _ = socket.send(said("copied", json!({ "text": copied }))).await;
                    }
                    "zoom" => {
                        let zoom = browser.zoom(&session, num("by") as i32).await;
                        view.tell(&mut socket, "zoomed", json!({ "zoom": zoom })).await;
                        view.is_laid_out().await;
                    }
                    // Finding words in the page, as a browser's find bar does (Z23): the next, or the one before.
                    "find" => {
                        let words = text_of("text");
                        if words.trim().is_empty() {
                            finding = (String::new(), 0, 0);
                            let _ = soon(Browser::in_our_world(&view.front.cdp, &view.front.page, "getSelection().removeAllRanges()")).await;
                            let _ = socket.send(said("found", json!({ "count": 0, "at": 0 }))).await;
                            continue;
                        }
                        let _ = if_it_says(&mut view.stuck, find(&view.front.cdp, &view.front.page, &mut finding, &words, is("back"))).await;
                        let _ = socket.send(said("found", json!({ "count": finding.2, "at": finding.1 }))).await;
                    }
                    "history" => {
                        if let Some(h) = soon(view.front.cdp.call("Page.getNavigationHistory", json!({}), Some(&view.front.page))).await {
                            let entries: Vec<Value> = h.get("entries").and_then(Value::as_array).into_iter().flatten()
                                .map(|e| json!({ "id": e.get("id"), "title": e.get("title"), "address": e.get("url") })).collect();
                            let _ = socket.send(said("history", json!({ "entries": entries, "at": h.get("currentIndex") }))).await;
                        }
                    }
                    // The person takes the browser from the model, or gives it back (Z23).
                    "hold" => browser.turns().hold(&session, is("on")),
                    // Files the person chose for what the page asked, or dropped on it, kept by the core already.
                    "giveFiles" => {
                        let ids: Vec<String> = asked.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                        let at = asked.get("x").and_then(Value::as_f64).zip(asked.get("y").and_then(Value::as_f64));
                        view.front.record.with(&view.front.page, |j| j.touch());
                        if let Err(why) = browser.give_files(&session, &ids, at).await {
                            let _ = socket.send(said("problem", json!({ "message": why }))).await;
                        }
                    }
                    "noFiles" => browser.no_files(&session).await,
                    // The person's answer to the box a page has open (Z31), if it is still the one they were shown.
                    "answer" => {
                        let (id, yes) = (num("id") as u64, is("yes"));
                        if let Some(b) = view.front.record.tell(&view.front.page, |j| j.boxes.answer(id, is("noMore"))) {
                            let written = text_of("text");
                            answer_box(&view.front.cdp, &view.front.page, yes || b.kind == "alert", (yes && b.kind == "prompt").then_some(written.as_str())).await;
                        }
                    }
                    // A window a page was not let open by itself: the person opens it, or does not want it.
                    "openOther" => {
                        let address = view.front.record.tell(&view.front.page, |j| j.not_opened.take());
                        if is("yes") && let Some(address) = address && let Err(why) = browser.open_tab(&session, Some(&address)).await {
                            let _ = socket.send(said("problem", json!({ "message": why, "address": address }))).await;
                        }
                    }
                    "go" | "newTab" => {
                        browser.turns().touched(&session);
                        let address = Some(text_of("address")).filter(|a| !a.trim().is_empty());
                        let went = match &address {
                            Some(a) if what == "go" => browser.go_to(&session, a).await,
                            None if what == "go" => Ok(()),
                            a => browser.open_tab(&session, a.as_deref()).await,
                        };
                        if let Err(why) = went { let _ = socket.send(said("problem", json!({ "message": why, "address": address }))).await; }
                    }
                    "back" | "forward" => {
                        browser.turns().touched(&session);
                        view.front.person_went();
                        let _ = soon(async { step(&view.front.cdp, &view.front.page, if what == "back" { -1 } else { 1 }).await.map(|()| Value::Null) }).await;
                    }
                    "goTo" => {
                        browser.turns().touched(&session);
                        view.front.person_went();
                        view.put("Page.navigateToHistoryEntry", json!({ "entryId": num("id") as i64 })).await;
                    }
                    "reload" => {
                        browser.turns().touched(&session);
                        view.front.person_went();
                        browser.ask_again(&session).await;
                        view.put("Page.reload", json!({ "ignoreCache": is("fresh") })).await;
                    }
                    // What the person said of the hosts a server's page wants to load from (T34).
                    "mayLoad" => {
                        let hosts: Vec<String> = asked.get("hosts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                        browser.may_load(&session, &hosts, is("yes")).await;
                        if is("yes") { view.put("Page.reload", json!({})).await; }
                        view.tell_all(&mut socket).await;
                    }
                    "stop" => {
                        let _ = soon(view.front.cdp.call("Page.stopLoading", json!({}), Some(&view.front.page))).await;
                        view.front.record.tell(&view.front.page, |j| j.loading.is_as(true));
                    }
                    "activate" => { browser.activate(&session, &text_of("id")).await; }
                    "pin" => { browser.pin(&session, &text_of("id"), is("on")).await; }
                    // Only what the person hears here is theirs to mute or to have sound (Z34).
                    "mute" if here => { browser.mute(&session, &text_of("id"), is("on")).await; }
                    "withSound" if here => browser.open_with_sound(&session).await,
                    "move" => { browser.move_tab(&session, &text_of("id"), asked.get("before").and_then(Value::as_str)).await; }
                    // It may ask the person first, and take its time to: this view goes on meanwhile.
                    "closeTab" => {
                        let (browser, session, id) = (browser.clone(), session.clone(), text_of("id"));
                        tokio::spawn(async move { browser.person_closes(&session, &id).await });
                    }
                    "describe" => {
                        let described = if_it_says(&mut view.stuck, Browser::describe(&view.front.cdp, &view.front.page, num("x"), num("y"), num("w"), num("h"))).await;
                        let described = described.and_then(Result::ok).unwrap_or(Value::Null);
                        let _ = socket.send(said("described", json!({ "ask": asked.get("ask"), "element": described }))).await;
                    }
                    // "here": the window is still watching, which the word itself says.
                    _ => {}
                }
            }
            heard = view.news.recv() => {
                match heard {
                    Ok(heard) if heard.method == "Page.screencastFrame" && heard.session.as_deref() == Some(view.front.page.as_str()) => {
                        let frame = &heard.params;
                        let is = |k: &str| frame.pointer(&format!("/metadata/{k}")).and_then(Value::as_f64).unwrap_or(0.0);
                        let sent = if view.drawing.came((is("deviceWidth"), is("deviceHeight")), view.front.laid_out, Instant::now()) {
                            socket.send(said("frame", json!({ "data": frame.get("data"), "meta": frame.get("metadata") }))).await
                        } else {
                            Ok(())
                        };
                        // Taken by the window: the browser may send the next.
                        let _ = view.front.cdp.call("Page.screencastFrameAck", json!({ "sessionId": frame.get("sessionId") }), Some(&view.front.page)).await;
                        if sent.is_err() { break }
                    }
                    // A picture may have been among what was missed, and no other comes until it is taken.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) if view.watching => view.watch().await,
                    _ => {}
                }
            }
            changed = changes.recv() => {
                let ours = matches!(changed, Ok(ref owner) if owner.is_empty() || *owner == session) || matches!(changed, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)));
                if ours && view.catch_up(&mut socket).await.is_err() { break }
            }
            changed = turns.recv() => {
                if matches!(changed, Ok(ref owner) if *owner == session) || matches!(changed, Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) {
                    let _ = socket.send(said("turn", json!({ "turn": browser.turns().of(&session) }))).await;
                }
            }
            () = tokio::time::sleep_until(view.drawing.again.unwrap_or_else(Instant::now).into()), if view.watching && view.drawing.again.is_some() => {
                // Behind a box nothing is drawn, and nothing has to be.
                if view.front.has_a_box() {
                    view.drawing.begins(Instant::now());
                    continue
                }
                watch(&view.front.cdp, &view.front.page, view.size, view.scale).await;
                view.drawing.asked_again(Instant::now());
            }
            _ = look.tick(), if hovering.is_some() => {
                let (x, y) = hovering.take().expect("just looked");
                if view.front.has_a_box() || view.stuck.is_some() { continue }
                let wanted = soon(Browser::in_our_world(&view.front.cdp, &view.front.page, &format!("({CURSOR})({x}, {y})"))).await;
                let wanted = wanted.as_ref().and_then(Value::as_str).filter(|c| CURSORS.contains(c)).unwrap_or("default");
                if wanted != shown_cursor {
                    shown_cursor = wanted.to_string();
                    let _ = socket.send(said("cursor", json!({ "cursor": wanted }))).await;
                }
            }
            _ = tick.tick() => {
                if last_word.elapsed() > QUIET_AT_MOST { break }
                if view.catch_up(&mut socket).await.is_err() { break }
            }
        }
    }
    let _ = soon(view.front.cdp.call("Page.stopScreencast", json!({}), Some(&view.front.page))).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::laid_out;

    #[test]
    fn only_a_picture_of_the_page_as_it_is_laid_out_is_shown_and_it_is_asked_for_until_it_comes() {
        let (mut d, start) = (Drawing::default(), Instant::now());
        let laid_out = laid_out((689, 600), 1.1);
        assert_eq!(laid_out, (626, 545));
        assert!(d.came((626.0, 545.0), laid_out, start) && d.again.is_none(), "nothing is due");
        // All of the page, for a picture of it: not shown, and the right one is asked for unless it comes by itself.
        assert!(!d.came((626.0, 4702.0), laid_out, start));
        assert_eq!(d.again, Some(start + DRAWN_WITHIN));
        assert!(d.came((626.0, 545.0), laid_out, start) && d.again.is_none());
        // Drawn larger, and the browser draws nothing: asked for again, each time a little later.
        d.begins(start);
        let mut before = start;
        for _ in 1..TRIES {
            let due = d.again.expect("it is asked for");
            assert!(due > before && !d.came((689.0, 600.0), laid_out, due));
            before = due;
            d.asked_again(due);
        }
        d.asked_again(before);
        assert!(before - start < Duration::from_secs(10));
        // It never came: what does is better than nothing, until the page is laid out anew.
        assert!(d.again.is_none() && d.came((689.0, 600.0), laid_out, before));
        d.begins(before);
        assert!(!d.came((689.0, 600.0), laid_out, before));
    }
}
