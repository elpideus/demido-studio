//! The person's view of a session's browser, and their hands on it (DECISIONS Z12 to Z16).
//!
//! Over one WebSocket: the tab in front is drawn as the browser draws it (Chromium's screencast, a JPEG
//! picture each time the page changes, sent on only when the window took the one before, so a slow window is
//! never flooded); the tabs and their addresses and titles as they change. From the window: the mouse, the
//! keys, text pasted, an address, back, forward, reload, the tabs, and a point or a box to describe for the
//! person's marks. What the person does goes to the same tab the model's tools use; the person can go anywhere a
//! model's page can (the public internet, through Demido's proxy), with no robots.txt to keep to, since it is the
//! person browsing.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use serde_json::{Value, json};

use super::Browser;
use super::cdp::Cdp;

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
/// How long without a word from the window before its view counts as gone.
const QUIET_AT_MOST: Duration = Duration::from_secs(120);

fn said(kind: &str, data: Value) -> Message {
    let mut v = data;
    v["type"] = json!(kind);
    Message::Text(v.to_string().into())
}

/// The screencast of one tab, at the size the window shows it.
async fn watch(cdp: &Cdp, page: &str, size: (u32, u32), scale: f64) {
    let _ = cdp
        .call(
            "Page.startScreencast",
            json!({ "format": "jpeg", "quality": 70, "maxWidth": (f64::from(size.0) * scale) as u32, "maxHeight": (f64::from(size.1) * scale) as u32, "everyNthFrame": 1 }),
            Some(page),
        )
        .await;
}

/// The tabs, as the window lists them.
async fn tabs_said(browser: &Browser, session: &str) -> Message {
    let (tabs, front) = browser.tabs(session).await;
    said("tabs", json!({ "tabs": tabs, "front": front }))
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

/// Asks a page where it is and what it is called, for its tab. Whether it said.
async fn where_it_is(browser: &Browser, cdp: &Cdp, page: &str, target: &str) -> bool {
    let asked = cdp.call("Runtime.evaluate", json!({ "expression": "[location.href, document.title]", "returnByValue": true }), Some(page));
    let Some(v) = soon(asked).await else { return false };
    let (address, title) = (v.pointer("/result/value/0").and_then(Value::as_str).unwrap_or_default(), v.pointer("/result/value/1").and_then(Value::as_str).unwrap_or_default());
    browser.heard(target, address, title).await
}

/// The window's view of a session's browser, until it closes.
pub async fn serve(mut socket: WebSocket, browser: Arc<Browser>, session: String) {
    let (mut cdp, mut page, mut target) = match browser.front(&session).await {
        Ok(front) => front,
        Err(why) => {
            let _ = socket.send(said("problem", json!({ "message": why }))).await;
            return;
        }
    };
    let mut news = cdp.listen();
    let (mut size, mut scale) = ((1280u32, 800u32), 1.0f64);
    let mut watching = false;
    // The page in front may have loaded while no view was open: what it is is asked now.
    where_it_is(&browser, &cdp, &page, &target).await;
    let _ = socket.send(tabs_said(&browser, &session).await).await;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let mut last_word = std::time::Instant::now();
    // Where the mouse last was, to say which cursor the page wants there, a few times a second at most.
    let mut hovering: Option<(f64, f64)> = None;
    let mut shown_cursor = String::from("default");
    let mut look = tokio::time::interval(Duration::from_millis(90));
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // What is being found in the page: the words, which of them is chosen, and how many there are.
    let mut finding: (String, u64, u64) = (String::new(), 0, 0);
    let mut wants: Vec<String> = Vec::new();
    // Tabs on their way to an address, and tabs a page opened: what came of each, once its site answered. This view goes
    // on meanwhile.
    let (came, mut arrivals) = tokio::sync::mpsc::unbounded_channel::<Result<(), String>>();
    // Who has the browser (Z23), as it changes; and whether the page in front is asking for a file.
    let mut turns = browser.turns().listen();
    let _ = socket.send(said("turn", json!({ "turn": browser.turns().of(&session) }))).await;
    let _ = socket.send(said("zoomed", json!({ "zoom": browser.zoom_of(&session).await }))).await;
    if let Some(mode) = browser.asks_for_files(&session).await {
        let _ = socket.send(said("files", json!({ "mode": mode }))).await;
    }
    loop {
        tokio::select! {
            got = socket.recv() => {
                let Some(Ok(message)) = got else { break };
                last_word = std::time::Instant::now();
                let Message::Text(text) = message else { continue };
                let Ok(asked) = serde_json::from_str::<Value>(&text) else { continue };
                let num = |k: &str| asked.get(k).and_then(Value::as_f64).unwrap_or(0.0);
                let text_of = |k: &str| asked.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                match asked.get("type").and_then(Value::as_str).unwrap_or_default() {
                    "size" => {
                        size = ((num("width") as u32).max(320), (num("height") as u32).max(240));
                        scale = num("scale").clamp(1.0, 2.0);
                        browser.resize(&session, size.0, size.1).await;
                        let _ = cdp.call("Page.stopScreencast", json!({}), Some(&page)).await;
                        watch(&cdp, &page, size, scale).await;
                        watching = true;
                    }
                    "mouse" => {
                        let kind = text_of("event");
                        if !matches!(kind.as_str(), "mousePressed" | "mouseReleased" | "mouseMoved" | "mouseWheel") { continue }
                        if kind != "mouseMoved" { browser.turns().touched(&session); }
                        let _ = cdp.call("Input.dispatchMouseEvent", json!({
                            "type": kind, "x": num("x"), "y": num("y"), "button": asked.get("button").cloned().unwrap_or(json!("none")),
                            "buttons": num("buttons") as i64, "clickCount": num("clickCount") as i64, "modifiers": num("modifiers") as i64,
                            "deltaX": num("deltaX"), "deltaY": num("deltaY"),
                        }), Some(&page)).await;
                        if kind == "mouseMoved" || kind == "mouseReleased" { hovering = Some((num("x"), num("y"))); }
                        // A right-click the page left to the browser: Demido's own menu, of what is there (Z23).
                        if kind == "mouseReleased" && asked.get("button").and_then(Value::as_str) == Some("right") {
                            let there = soon(Browser::in_our_world(&cdp, &page, &format!("({MENU})({}, {})", num("x"), num("y")))).await.filter(|t| !t.is_null());
                            if let Some(there) = there { let _ = socket.send(said("menu", json!({ "there": there }))).await; }
                        }
                        // Whether the person is in a password box: the window says what the model can then use.
                        if kind == "mouseReleased" {
                            let focus = soon(cdp.call("Runtime.evaluate", json!({ "expression": "document.activeElement ? document.activeElement.type === 'password' : false", "returnByValue": true }), Some(&page))).await;
                            let password = focus.and_then(|f| f.pointer("/result/value").and_then(Value::as_bool)).unwrap_or(false);
                            let _ = socket.send(said("focus", json!({ "password": password }))).await;
                        }
                    }
                    "key" => {
                        browser.turns().touched(&session);
                        let kind = text_of("event");
                        if !matches!(kind.as_str(), "keyDown" | "keyUp" | "rawKeyDown" | "char") { continue }
                        let mut key = json!({ "type": kind, "key": text_of("key"), "code": text_of("code"), "modifiers": num("modifiers") as i64,
                            "windowsVirtualKeyCode": num("keyCode") as i64, "nativeVirtualKeyCode": num("keyCode") as i64 });
                        let typed = text_of("text");
                        if !typed.is_empty() { key["text"] = json!(typed); key["unmodifiedText"] = json!(typed); }
                        // The editing keys a browser knows, said as its commands, as on every system.
                        if kind != "keyUp" && let Some(command) = editing(&text_of("key"), num("modifiers") as i64) { key["commands"] = json!([command]); }
                        let _ = cdp.call("Input.dispatchKeyEvent", key, Some(&page)).await;
                    }
                    "text" => { browser.turns().touched(&session); let _ = cdp.call("Input.insertText", json!({ "text": text_of("text") }), Some(&page)).await; }
                    // Words being put together with an input method (IME), not yet written (Z23).
                    "ime" => {
                        browser.turns().touched(&session);
                        let _ = cdp.call("Input.imeSetComposition", json!({ "text": text_of("text"), "selectionStart": num("start") as i64, "selectionEnd": num("end") as i64 }), Some(&page)).await;
                    }
                    "touch" => {
                        browser.turns().touched(&session);
                        let kind = text_of("event");
                        if !matches!(kind.as_str(), "touchStart" | "touchMove" | "touchEnd" | "touchCancel") { continue }
                        let points: Vec<Value> = asked.get("points").and_then(Value::as_array).map(|all| all.iter().take(10).map(|p| json!({
                            "x": p.get("x").and_then(Value::as_f64).unwrap_or(0.0), "y": p.get("y").and_then(Value::as_f64).unwrap_or(0.0), "id": p.get("id").and_then(Value::as_f64).unwrap_or(0.0),
                        })).collect()).unwrap_or_default();
                        let _ = cdp.call("Input.dispatchTouchEvent", json!({ "type": kind, "touchPoints": points, "modifiers": num("modifiers") as i64 }), Some(&page)).await;
                    }
                    // Copying out of the page onto the person's own clipboard (Z23): the page hears it as a copy, and
                    // what it gave, or the words chosen, go to the window, which puts them on the clipboard.
                    "copy" => {
                        let copied = copy(&cdp, &page, asked.get("cut").and_then(Value::as_bool).unwrap_or(false)).await;
                        let _ = socket.send(said("copied", json!({ "text": copied }))).await;
                    }
                    "zoom" => {
                        let zoom = browser.zoom(&session, num("by") as i32).await;
                        let _ = socket.send(said("zoomed", json!({ "zoom": zoom }))).await;
                    }
                    // Finding words in the page, as a browser's find bar does (Z23): the next, or the one before.
                    "find" => {
                        let words = text_of("text");
                        let back = asked.get("back").and_then(Value::as_bool).unwrap_or(false);
                        if words.trim().is_empty() {
                            finding = (String::new(), 0, 0);
                            let _ = Browser::in_our_world(&cdp, &page, "getSelection().removeAllRanges()").await;
                            let _ = socket.send(said("found", json!({ "count": 0, "at": 0 }))).await;
                            continue;
                        }
                        find(&cdp, &page, &mut finding, &words, back).await;
                        let _ = socket.send(said("found", json!({ "count": finding.2, "at": finding.1 }))).await;
                    }
                    "history" => {
                        if let Ok(h) = cdp.call("Page.getNavigationHistory", json!({}), Some(&page)).await {
                            let entries: Vec<Value> = h.get("entries").and_then(Value::as_array).into_iter().flatten()
                                .map(|e| json!({ "id": e.get("id"), "title": e.get("title"), "address": e.get("url") })).collect();
                            let _ = socket.send(said("history", json!({ "entries": entries, "at": h.get("currentIndex") }))).await;
                        }
                    }
                    "goTo" => { browser.turns().touched(&session); let _ = cdp.call("Page.navigateToHistoryEntry", json!({ "entryId": num("id") as i64 }), Some(&page)).await; }
                    // The person takes the browser from the model, or gives it back (Z23).
                    "hold" => browser.turns().hold(&session, asked.get("on").and_then(Value::as_bool).unwrap_or(false)),
                    // Files the person chose for what the page asked, or dropped on it, kept by the core already.
                    "giveFiles" => {
                        let ids: Vec<String> = asked.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                        let at = asked.get("x").and_then(Value::as_f64).zip(asked.get("y").and_then(Value::as_f64));
                        if let Err(why) = browser.give_files(&session, &ids, at).await {
                            let _ = socket.send(said("problem", json!({ "message": why }))).await;
                        }
                    }
                    "noFiles" => browser.no_files(&session).await,
                    "go" => {
                        browser.turns().touched(&session);
                        match browser.go_to(&session, &text_of("address")).await {
                            Ok(going) => { let came = came.clone(); tokio::spawn(async move { let _ = came.send(going.arrives().await); }); }
                            Err(why) => { let _ = socket.send(said("problem", json!({ "message": why }))).await; }
                        }
                        // It may be another tab that went there.
                        tick.reset_immediately();
                    }
                    "back" => { browser.turns().touched(&session); let _ = step(&cdp, &page, -1).await; }
                    "forward" => { browser.turns().touched(&session); let _ = step(&cdp, &page, 1).await; }
                    "reload" => { browser.turns().touched(&session); browser.ask_again(&session).await; let _ = cdp.call("Page.reload", json!({}), Some(&page)).await; }
                    // What the person said of the hosts a server's page wants to load from (T34).
                    "mayLoad" => {
                        let hosts: Vec<String> = asked.get("hosts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                        let yes = asked.get("yes").and_then(Value::as_bool).unwrap_or(false);
                        browser.may_load(&session, &hosts, yes).await;
                        if yes { let _ = cdp.call("Page.reload", json!({}), Some(&page)).await; }
                        tick.reset_immediately();
                    }
                    "stop" => { let _ = cdp.call("Page.stopLoading", json!({}), Some(&page)).await; }
                    "newTab" => {
                        let address = Some(text_of("address")).filter(|a| !a.trim().is_empty());
                        match browser.open_tab_to(&session, address.as_deref()).await {
                            Ok(Some(going)) => { let came = came.clone(); tokio::spawn(async move { let _ = came.send(going.arrives().await); }); }
                            Ok(None) => {}
                            Err(why) => { let _ = socket.send(said("problem", json!({ "message": why }))).await; }
                        }
                        tick.reset_immediately();
                    }
                    "activate" => { browser.activate(&session, &text_of("id")).await; tick.reset_immediately(); }
                    "closeTab" => { browser.close_tab(&session, &text_of("id")).await; tick.reset_immediately(); }
                    "describe" => {
                        let described = Browser::describe(&cdp, &page, num("x"), num("y"), num("w"), num("h")).await.unwrap_or(Value::Null);
                        let _ = socket.send(said("described", json!({ "ask": asked.get("ask"), "element": described }))).await;
                    }
                    // "here": the window is still watching, which the word itself says.
                    _ => {}
                }
            }
            heard = news.recv() => {
                let Ok(heard) = heard else { continue };
                match heard.method.as_str() {
                    "Page.screencastFrame" if heard.session.as_deref() == Some(page.as_str()) => {
                        let frame = &heard.params;
                        let sent = socket.send(said("frame", json!({ "data": frame.get("data"), "meta": frame.get("metadata") }))).await;
                        // Taken by the window: the browser may send the next.
                        let _ = cdp.call("Page.screencastFrameAck", json!({ "sessionId": frame.get("sessionId") }), Some(&page)).await;
                        if sent.is_err() { break }
                    }
                    "Target.targetInfoChanged" => {
                        let info = &heard.params["targetInfo"];
                        let id = info.get("targetId").and_then(Value::as_str).unwrap_or_default();
                        if browser.knows(&session, id, None, None).await.0 {
                            let (address, title) = (info.get("url").and_then(Value::as_str).unwrap_or_default(), info.get("title").and_then(Value::as_str).unwrap_or_default());
                            browser.heard(id, address, title).await;
                            let _ = socket.send(tabs_said(&browser, &session).await).await;
                        }
                    }
                    "Target.targetCreated" => {
                        let info = &heard.params["targetInfo"];
                        let (id, kind) = (info.get("targetId").and_then(Value::as_str).unwrap_or_default(), info.get("type").and_then(Value::as_str).unwrap_or_default());
                        let (opener, context) = (info.get("openerId").and_then(Value::as_str), info.get("browserContextId").and_then(Value::as_str));
                        if kind == "page" && browser.knows(&session, id, opener, context).await.1 {
                            let (browser, session, id, context, came) = (browser.clone(), session.clone(), id.to_string(), context.map(str::to_string), came.clone());
                            tokio::spawn(async move { if browser.adopt(&session, &id, context.as_deref()).await.is_ok() { let _ = came.send(Ok(())); } });
                        }
                    }
                    "Target.targetDestroyed" => { let _ = socket.send(tabs_said(&browser, &session).await).await; }
                    // A page that loaded says its title then, which its tab's news does not always carry.
                    "Page.domContentEventFired" | "Page.loadEventFired" if heard.session.as_deref() == Some(page.as_str()) => {
                        if where_it_is(&browser, &cdp, &page, &target).await {
                            let _ = socket.send(tabs_said(&browser, &session).await).await;
                        }
                    }
                    // The page asks for a file: only the person chooses one (Z23).
                    "Page.fileChooserOpened" if heard.session.as_deref() == Some(page.as_str()) => {
                        let _ = socket.send(said("files", json!({ "mode": heard.params.get("mode") }))).await;
                    }
                    // A page's own dialog would hold the tab: it is dismissed, and the person told what it said.
                    "Page.javascriptDialogOpening" if heard.session.as_deref() == Some(page.as_str()) => {
                        let _ = cdp.call("Page.handleJavaScriptDialog", json!({ "accept": false }), Some(&page)).await;
                        let _ = socket.send(said("dialog", json!({ "message": heard.params.get("message") }))).await;
                    }
                    _ => {}
                }
            }
            Some(how) = arrivals.recv() => {
                if let Err(why) = how { let _ = socket.send(said("problem", json!({ "message": why }))).await; }
                tick.reset_immediately();
            }
            changed = turns.recv() => {
                if matches!(changed, Ok(ref owner) if *owner == session) || matches!(changed, Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) {
                    let _ = socket.send(said("turn", json!({ "turn": browser.turns().of(&session) }))).await;
                }
            }
            _ = look.tick(), if hovering.is_some() => {
                let (x, y) = hovering.take().expect("just looked");
                let wanted = soon(Browser::in_our_world(&cdp, &page, &format!("({CURSOR})({x}, {y})"))).await;
                let wanted = wanted.as_ref().and_then(Value::as_str).filter(|c| CURSORS.contains(c)).unwrap_or("default");
                if wanted != shown_cursor {
                    shown_cursor = wanted.to_string();
                    let _ = socket.send(said("cursor", json!({ "cursor": wanted }))).await;
                }
            }
            _ = tick.tick() => {
                if last_word.elapsed() > QUIET_AT_MOST { break }
                // What a server's page here wants to load, for the window to ask the person about (T34).
                let wants_now = browser.wants(&session).await;
                if wants_now != wants {
                    wants = wants_now;
                    let _ = socket.send(said("wants", json!({ "hosts": wants }))).await;
                }
                // The tab in front changed (the person chose another, a model's tool, a closed tab): watch that one.
                match browser.front_if_any(&session).await {
                    Some((now_page, now_target)) if now_target != target => {
                        let _ = cdp.call("Page.stopScreencast", json!({}), Some(&page)).await;
                        (page, target) = (now_page, now_target);
                        if watching { watch(&cdp, &page, size, scale).await; }
                        let _ = socket.send(tabs_said(&browser, &session).await).await;
                        if where_it_is(&browser, &cdp, &page, &target).await { let _ = socket.send(tabs_said(&browser, &session).await).await; }
                    }
                    Some(_) => {}
                    // Closed, or the browser stopped: start again on a fresh tab.
                    None => match browser.front(&session).await {
                        Ok(front) => {
                            if !Arc::ptr_eq(&cdp, &front.0) { news = front.0.listen(); }
                            (cdp, page, target) = front;
                            browser.resize(&session, size.0, size.1).await;
                            if watching { watch(&cdp, &page, size, scale).await; }
                            let _ = socket.send(tabs_said(&browser, &session).await).await;
                        }
                        Err(why) => { let _ = socket.send(said("problem", json!({ "message": why }))).await; break }
                    },
                }
            }
        }
    }
    let _ = cdp.call("Page.stopScreencast", json!({}), Some(&page)).await;
}
