//! Sound (DECISIONS Z34): the person hears their own tabs when their window is on the computer Demido runs on, in a set of
//! sign-ins that is theirs alone, and in their own Private. Each of those is a browser process of its own that no
//! session is in; every other is started without any sound at all, so that no page a model opened is ever heard.
//!
//! The browser itself says when a page plays something (its `Media` and `WebAudio` news, which a page cannot notice); what
//! can be heard of it is asked in Demido's own world. The headless shell has no switch for the sound of one tab: a tab is
//! muted by muting what plays in it, again whenever something begins.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Notify;

use super::journal::Record;
use super::{Browser, PERSON, WORLD, YOUR_PRIVATE, cdp, is_person, profiles};

/// How often what plays is asked whether it can be heard: a page may turn it down, or up, by itself.
const LOOKS_EVERY: Duration = Duration::from_secs(3);
/// What begins within this is looked at together.
const TOGETHER: Duration = Duration::from_millis(150);
/// How long a page is waited for that is asked about its sound.
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
/// The most frames of a page that are asked, its own first.
const FRAMES_AT_MOST: usize = 40;
/// The most players, and the most contexts, that are kept track of in a page.
const PLAYERS_AT_MOST: usize = 500;
/// The browser's name for what Demido holds of a page while it asks; and for what it muted there.
const ASKED: &str = "demido-sound";
const HUSHED: &str = "demido-hushed";

/// Mutes what plays in a frame, and what begins to: in Demido's own world, and before the page's own scripts in the pages
/// that come after.
const HUSH: &str = r#"(() => {
  if (window.__demidoHush) { window.__demidoHush.on = true; window.__demidoHush.all(); return; }
  const h = {
    on: true,
    did: new WeakSet(),
    one(m) { if (h.on && !m.muted) { h.did.add(m); m.muted = true; } },
    all() { document.querySelectorAll('audio, video').forEach(h.one); },
  };
  window.__demidoHush = h;
  for (const what of ['loadedmetadata', 'play', 'playing', 'volumechange'])
    window.addEventListener(what, (e) => { if (e.target instanceof HTMLMediaElement) h.one(e.target); }, true);
  h.all();
})()"#;

/// Lets what Demido muted in a frame be heard again. What the page muted itself stays so.
const UNHUSH: &str = r#"(() => {
  const h = window.__demidoHush;
  if (!h || !h.on) return;
  h.on = false;
  document.querySelectorAll('audio, video').forEach((m) => { if (h.did.has(m)) m.muted = false; });
  h.did = new WeakSet();
})()"#;

/// How many things play in a frame's document, and how many of them can be heard.
const LISTEN: &str = r#"(() => {
  let plays = 0, heard = 0;
  for (const m of document.querySelectorAll('audio, video')) {
    if (m.paused || m.ended) continue;
    plays++;
    if (!m.muted && m.volume > 0 && m.webkitAudioDecodedByteCount > 0) heard++;
  }
  return [plays, heard];
})()"#;

/// The same for players a page's scripts keep outside its document (`new Audio()`); `hush` mutes them, and gives back those
/// it muted. Run on all there are, in the page's own world: what is only its scripts' is nowhere else.
const LOOSE: &str = r#"function (hush) {
  let plays = 0, heard = 0;
  const did = [];
  for (const m of this) {
    try {
      if (m.getRootNode() === m.ownerDocument) continue;
      if (hush && !m.muted) { m.muted = true; did.push(m); }
      if (m.paused || m.ended) continue;
      plays++;
      if (!m.muted && m.volume > 0 && m.webkitAudioDecodedByteCount > 0) heard++;
    } catch (_) {}
  }
  return hush ? did : [plays, heard];
}"#;

/// Holds the sound that scripts make themselves, and gives back what was held.
const HOLD: &str = r#"function () {
  const did = [];
  for (const c of this) {
    try { if (c.state === 'running') { c.suspend(); did.push(c); } } catch (_) {}
  }
  return did;
}"#;

/// Lets go of what was muted or held in the page's own world.
const LET_GO: &str = r#"function () {
  for (const it of this) {
    try { if ('resume' in it) it.resume(); else it.muted = false; } catch (_) {}
  }
}"#;

/// What a tab sounds like, and whether it is to be heard.
#[derive(Default)]
pub(super) struct Sound {
    /// The players that play now; how many of them went with their frame, which nobody said; and whether those outside the
    /// document could be heard when they were last asked.
    playing: HashSet<String>,
    lost: usize,
    loose: bool,
    /// The sound scripts make themselves: the way out of each context, those that something leads to it in, and those that run.
    ways_out: HashMap<String, String>,
    led: HashSet<String>,
    running: HashSet<String>,
    /// The person muted the tab.
    muted: bool,
    /// Something can be heard of it, or could if the tab were not muted.
    heard: bool,
    /// Something began since it was last looked at, or it is to be muted or heard again.
    began: bool,
    /// Whether it is muted in the page as it is now, the script that sees to it in the pages after, and what was muted
    /// beside the document.
    hushed: bool,
    script: Option<String>,
    held: Vec<String>,
    /// Someone goes after it already, and is woken with this.
    followed: bool,
    wake: Arc<Notify>,
}

impl Sound {
    /// Whether anything plays, heard or not.
    fn goes_on(&self) -> bool {
        !self.playing.is_empty() || self.scripts_play()
    }

    fn scripts_play(&self) -> bool {
        self.running.iter().any(|c| self.led.contains(c))
    }

    /// Something the browser said of the page's sound. Whether that is to be gone after.
    pub(super) fn hears(&mut self, method: &str, p: &Value) -> bool {
        let text = |at: &str| p.pointer(at).and_then(Value::as_str).unwrap_or_default().to_string();
        let before = self.goes_on();
        match method {
            "Media.playerEventsAdded" => {
                let id = text("/playerId");
                for e in p.get("events").and_then(Value::as_array).into_iter().flatten() {
                    let said: Value = e.get("value").and_then(Value::as_str).and_then(|v| serde_json::from_str(v).ok()).unwrap_or(Value::Null);
                    match said.get("event").and_then(Value::as_str) {
                        Some("kPlay") if self.playing.len() < PLAYERS_AT_MOST => {
                            self.playing.insert(id.clone());
                            self.began = true;
                        }
                        Some("kPause" | "kEnded" | "kWebMediaPlayerDestroyed") => {
                            self.playing.remove(&id);
                        }
                        _ => {}
                    }
                }
            }
            "WebAudio.contextCreated" | "WebAudio.contextChanged" => {
                let id = text("/context/contextId");
                if text("/context/contextState") == "running" && text("/context/contextType") == "realtime" && self.running.len() < PLAYERS_AT_MOST {
                    self.running.insert(id);
                    self.began |= self.scripts_play();
                } else {
                    self.running.remove(&id);
                }
            }
            "WebAudio.contextWillBeDestroyed" => {
                let id = text("/contextId");
                self.running.remove(&id);
                self.led.remove(&id);
                self.ways_out.retain(|_, c| *c != id);
            }
            "WebAudio.audioNodeCreated" if text("/node/nodeType") == "AudioDestination" && self.ways_out.len() < PLAYERS_AT_MOST => {
                self.ways_out.insert(text("/node/nodeId"), text("/node/contextId"));
            }
            "WebAudio.nodesConnected" => {
                if let Some(context) = self.ways_out.get(&text("/destinationId"))
                    && self.led.insert(context.clone())
                {
                    self.began |= self.scripts_play();
                }
            }
            _ => {}
        }
        self.began || before != self.goes_on()
    }

    /// A frame of the page is another now: what played in it does not, and nobody says so.
    pub(super) fn a_frame_went(&mut self) -> bool {
        self.began |= !self.playing.is_empty();
        self.began
    }

    /// Another page is in the tab. What the person said of the tab holds for it.
    pub(super) fn another_page(&mut self) {
        for all in [&mut self.playing, &mut self.led, &mut self.running] {
            all.clear();
        }
        self.ways_out.clear();
        self.held.clear();
        self.lost = 0;
        (self.loose, self.heard, self.hushed) = (false, false, false);
        // It may have to be quiet from the start.
        self.began = true;
    }

    /// For the window: whether it plays something that can be heard, and whether the person muted it.
    pub(super) fn told(&self) -> (bool, bool) {
        (self.heard, self.muted)
    }
}

/// How many views of a place are open, on this computer and on others.
#[derive(Default)]
pub(super) struct Looking {
    here: usize,
    elsewhere: usize,
    /// Where the last of them was.
    was_here: bool,
}

impl Looking {
    /// Whether the person is at this computer, as far as this place tells: a view here counts before one elsewhere.
    fn is_here(&self) -> bool {
        self.here > 0 || (self.elsewhere == 0 && self.was_here)
    }

    fn comes(&mut self, here: bool) {
        if here { self.here += 1 } else { self.elsewhere += 1 }
    }

    fn goes(&mut self, here: bool) {
        self.was_here = self.is_here();
        let n = if here { &mut self.here } else { &mut self.elsewhere };
        *n = n.saturating_sub(1);
    }
}

/// A page that is asked about its sound.
struct Asked<'a> {
    cdp: &'a cdp::Cdp,
    page: &'a str,
}

impl Asked<'_> {
    async fn call(&self, method: &str, params: Value) -> Option<Value> {
        self.cdp.call(method, params, Some(self.page)).await.ok()
    }

    /// Demido's own world in each frame of the page.
    async fn worlds(&self) -> Vec<Value> {
        let tree = self.call("Page.getFrameTree", json!({})).await.unwrap_or(Value::Null);
        let (mut left, mut frames) = (vec![&tree["frameTree"]], Vec::new());
        while let Some(f) = left.pop() {
            if frames.len() >= FRAMES_AT_MOST {
                break;
            }
            frames.extend(f.pointer("/frame/id").and_then(Value::as_str));
            left.extend(f.get("childFrames").and_then(Value::as_array).into_iter().flatten());
        }
        let mut worlds = Vec::new();
        for frame in frames {
            let made = self.call("Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": WORLD })).await;
            worlds.extend(made.and_then(|w| w.get("executionContextId").cloned()));
        }
        worlds
    }

    async fn run(&self, world: &Value, script: &str) -> Option<Value> {
        self.call("Runtime.evaluate", json!({ "expression": script, "contextId": world, "returnByValue": true })).await?.pointer("/result/value").cloned()
    }

    /// Everything of a kind that a frame's scripts have, in the page's own world.
    async fn all_of(&self, world: &Value, kind: &str) -> Option<String> {
        let id = |v: &Value, at: &str| v.pointer(at).and_then(Value::as_str).map(str::to_string);
        let document = self.call("Runtime.evaluate", json!({ "expression": "document", "contextId": world, "objectGroup": ASKED })).await?;
        let node = self.call("DOM.describeNode", json!({ "objectId": id(&document, "/result/objectId")? })).await?;
        let theirs = self.call("DOM.resolveNode", json!({ "backendNodeId": node.pointer("/node/backendNodeId")?, "objectGroup": ASKED })).await?;
        let script = format!("function () {{ return this.defaultView.{kind}.prototype; }}");
        let made = self.call("Runtime.callFunctionOn", json!({ "objectId": id(&theirs, "/object/objectId")?, "functionDeclaration": script, "objectGroup": ASKED })).await?;
        let all = self.call("Runtime.queryObjects", json!({ "prototypeObjectId": id(&made, "/result/objectId")?, "objectGroup": ASKED })).await?;
        id(&all, "/objects/objectId")
    }

    /// Runs one of the scripts on those. `keep`: what it gives back is held in the page, and its name returned.
    async fn on(&self, all: &str, script: &str, hush: bool, keep: bool) -> Option<Value> {
        let asked = json!({ "objectId": all, "functionDeclaration": script, "arguments": [{ "value": hush }], "returnByValue": !keep, "objectGroup": if keep { HUSHED } else { ASKED } });
        let got = self.call("Runtime.callFunctionOn", asked).await?;
        // Nothing was muted: nothing to hold.
        if keep && got.pointer("/result/description").and_then(Value::as_str) == Some("Array(0)") {
            return None;
        }
        got.pointer(if keep { "/result/objectId" } else { "/result/value" }).cloned()
    }
}

/// The two numbers one of the scripts gives.
fn two(v: Option<Value>) -> (usize, usize) {
    let n = |at: usize| v.as_ref().and_then(|v| v.get(at)).and_then(Value::as_u64).unwrap_or(0) as usize;
    (n(0), n(1))
}

/// Mutes a page, or lets it be heard again, and looks whether it can be heard: `true` when it can, or could if it were not
/// muted.
async fn look(cdp: &cdp::Cdp, record: &Record, page: &str, quiet: bool, began: bool) -> bool {
    let asked = Asked { cdp, page };
    let (hushed, script) = record.with(page, |j| (std::mem::replace(&mut j.sound.hushed, quiet), j.sound.script.take()));
    // For the pages that come after: there before anything of theirs plays.
    let script = match (quiet, script) {
        (true, None) => {
            asked.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": HUSH, "worldName": WORLD })).await.and_then(|made| made.get("identifier").and_then(Value::as_str).map(str::to_string))
        }
        (false, Some(id)) => {
            asked.call("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": id })).await;
            None
        }
        (_, script) => script,
    };
    record.with(page, |j| j.sound.script = script);
    if hushed && !quiet {
        for held in record.with(page, |j| std::mem::take(&mut j.sound.held)) {
            asked.on(&held, LET_GO, false, false).await;
        }
        asked.call("Runtime.releaseObjectGroup", json!({ "objectGroup": HUSHED })).await;
    }
    let worlds = asked.worlds().await;
    let (mut plays, mut heard) = (0, 0);
    for world in &worlds {
        // Asked before it is muted, to say what could be heard of it.
        let (p, h) = two(asked.run(world, LISTEN).await);
        (plays, heard) = (plays + p, heard + h);
        if quiet {
            asked.run(world, HUSH).await;
        } else if hushed {
            asked.run(world, UNHUSH).await;
        }
    }
    let (players, lost, scripts) = record.with(page, |j| (j.sound.playing.len(), j.sound.lost, j.sound.scripts_play()));
    let beyond = players.saturating_sub(plays + lost);
    if beyond > 0 && (began || quiet) {
        let (mut theirs, mut loud, mut held) = (0, 0, Vec::new());
        for world in &worlds {
            let Some(all) = asked.all_of(world, "HTMLMediaElement").await else { continue };
            let (p, h) = two(asked.on(&all, LOOSE, false, false).await);
            (theirs, loud) = (theirs + p, loud + h);
            if quiet {
                held.extend(asked.on(&all, LOOSE, true, true).await.as_ref().and_then(Value::as_str).map(str::to_string));
            }
        }
        record.with(page, |j| {
            j.sound.lost += beyond.saturating_sub(theirs);
            j.sound.loose = loud > 0;
            j.sound.held.extend(held);
        });
        heard += loud;
    } else if beyond > 0 {
        // As it was when it was last asked: to ask is no small thing for a large page.
        heard += usize::from(record.with(page, |j| j.sound.loose));
    }
    if scripts {
        heard += 1;
        if quiet {
            let mut held = Vec::new();
            for world in &worlds {
                let Some(all) = asked.all_of(world, "AudioContext").await else { continue };
                held.extend(asked.on(&all, HOLD, false, true).await.as_ref().and_then(Value::as_str).map(str::to_string));
            }
            record.with(page, |j| j.sound.held.extend(held));
        }
    }
    asked.call("Runtime.releaseObjectGroup", json!({ "objectGroup": ASKED })).await;
    heard > 0
}

impl Browser {
    /// Whether a browser may be heard at all: no session is in it.
    fn may_be_heard(&self, key: &str) -> bool {
        key == YOUR_PRIVATE || self.profiles.as_ref().is_some_and(|p| p.is_alone(key))
    }

    fn is_here(&self, owner: &str) -> bool {
        self.looking.lock().unwrap_or_else(|e| e.into_inner()).get(owner).is_some_and(Looking::is_here)
    }

    /// Whether a browser that is started now has sound: the person looks at it on this computer.
    pub(super) fn starts_with_sound(&self, key: &str) -> bool {
        self.may_be_heard(key) && self.is_here(&format!("{PERSON}{}", Self::profile_in(key)))
    }

    /// A view of a place comes or goes, on this computer or on another.
    pub(super) async fn looks(&self, owner: &str, here: bool, comes: bool) {
        if !is_person(owner) {
            return;
        }
        let changed = {
            let mut all = self.looking.lock().unwrap_or_else(|e| e.into_inner());
            let l = all.entry(owner.to_string()).or_default();
            let before = l.is_here();
            if comes {
                l.comes(here)
            } else {
                l.goes(here)
            }
            before != l.is_here()
        };
        if changed {
            let key = self.runs_in(owner);
            let all = self.running.lock().await;
            let Some(r) = all.get(&key).and_then(Option::as_ref) else { return };
            for t in r.places.get(owner).into_iter().flat_map(|p| &p.tabs) {
                r.record.with(&t.session, |j| j.sound.began = true);
                r.record.change(|c| {
                    c.sounds.insert(t.session.clone());
                });
            }
        }
    }

    /// How a place stands with sound, for the window on it: `on`; `elsewhere`, for one on another computer; `again`, when
    /// it was opened from another and is to be opened anew to be heard; `shared`, where sessions are too; `none`, for a
    /// session's.
    pub(super) async fn sound_of(&self, owner: &str, here: bool) -> &'static str {
        if !is_person(owner) {
            return "none";
        }
        if !here {
            return "elsewhere";
        }
        let key = self.runs_in(owner);
        if !self.may_be_heard(&key) {
            return "shared";
        }
        let loud = self.running.lock().await.get(&key).and_then(Option::as_ref).is_none_or(|r| r.record.loud);
        if loud { "on" } else { "again" }
    }

    /// The person mutes a tab of theirs, or lets it be heard.
    pub async fn mute(&self, owner: &str, target: &str, on: bool) -> bool {
        let key = self.runs_in(owner);
        let all = self.running.lock().await;
        let Some(r) = all.get(&key).and_then(Option::as_ref).filter(|r| r.record.loud) else { return false };
        let Some(t) = r.places.get(owner).and_then(|p| p.tabs.iter().find(|t| t.target == target)) else { return false };
        r.record.tell(&t.session, |j| (j.sound.muted, j.sound.began) = (on, true));
        r.record.change(|c| {
            c.sounds.insert(t.session.clone());
        });
        true
    }

    /// Makes a set of sign-ins the person's alone, or lets sessions use it again. Its browser is closed, and opened anew when
    /// it is next looked at: the person's tabs come back as they were left, and the sessions' in it are closed.
    pub async fn set_alone(&self, profile: &str, on: bool) -> crate::Result<profiles::Profile> {
        let profiles = self.profiles.as_ref().ok_or_else(|| crate::Error::NotFound("There are no sets of sign-ins here.".into()))?;
        let before = profiles.get(profile)?;
        // First, so that no session comes into it any more.
        let now = profiles.set_alone(profile, on)?;
        if before.alone != now.alone {
            self.close_browser(profile).await;
            self.events.append("browser.profile", None, json!({ "profile": profile, "alone": on }))?;
        }
        Ok(now)
    }

    /// Opens the person's tabs anew, in a browser with sound: it was started from another computer, without. Those in Private
    /// are closed, as it forgets everything.
    pub(super) async fn open_with_sound(&self, owner: &str) {
        let key = self.runs_in(owner);
        if is_person(owner) && self.may_be_heard(&key) {
            self.close_browser(&key).await;
        }
    }

    /// Closes one browser, for it to be started anew. The lock is held until it ended: two on one folder do not go together.
    async fn close_browser(&self, key: &str) {
        {
            let mut all = self.running.lock().await;
            self.keep_tabs(&all);
            if let Some(r) = all.remove(key).flatten() {
                r.cdp.end().await;
                r.places.keys().for_each(|owner| self.private_forgets(owner));
            }
        }
        self.changed("");
    }

    /// What is heard of the sound of a new tab of the person's: never of a session's, which has none.
    pub(super) async fn hear_sound(cdp: &cdp::Cdp, record: &Record, owner: &str, page: &str) {
        if !is_person(owner) {
            return;
        }
        for domain in ["Media.enable", "WebAudio.enable"] {
            let _ = cdp.call(domain, json!({}), Some(page)).await;
        }
        // It may be one that is to be quiet from the start.
        if record.loud {
            record.with(page, |j| j.sound.began = true);
            record.change(|c| {
                c.sounds.insert(page.to_string());
            });
        }
    }

    /// Something of a page's sound changed: whoever goes after it is woken, or someone begins to.
    pub(super) fn sound_changed(&self, page: String, cdp: &Arc<cdp::Cdp>, record: &Arc<Record>) {
        let (Some(me), Some(_)) = (self.me.upgrade(), record.owner_of(&page)) else { return };
        let begins = record.with(&page, |j| {
            j.sound.wake.notify_one();
            !std::mem::replace(&mut j.sound.followed, true)
        });
        if begins {
            tokio::spawn(me.follow_sound(page, cdp.clone(), record.clone()));
        }
    }

    /// Goes after the sound of one page for as long as anything plays in it.
    async fn follow_sound(self: Arc<Self>, page: String, cdp: Arc<cdp::Cdp>, record: Arc<Record>) {
        let wake = record.with(&page, |j| j.sound.wake.clone());
        while let Some(owner) = record.owner_of(&page).filter(|_| cdp.running()) {
            let elsewhere = !self.is_here(&owner);
            let (quiet, began, goes_on, hushed) = record.with(&page, |j| (record.loud && (j.sound.muted || elsewhere), std::mem::take(&mut j.sound.began), j.sound.goes_on(), j.sound.hushed));
            let looked = if goes_on || quiet != hushed { tokio::time::timeout(ANSWERS_WITHIN, look(&cdp, &record, &page, quiet, began)).await } else { Ok(false) };
            if record.owner_of(&page).is_none() {
                return;
            }
            let changed = record.with(&page, |j| {
                let before = j.sound.heard;
                j.sound.heard = match looked {
                    // What Demido muted plays on: there is still something that could be heard.
                    Ok(heard) => heard || (quiet && before && j.sound.goes_on()),
                    // It did not answer, as one with a box open does not: it is asked again.
                    Err(_) => {
                        (j.sound.hushed, j.sound.began) = (hushed, true);
                        before
                    }
                };
                j.sound.heard != before
            });
            if changed {
                record.tell(&page, |_| ());
            }
            let over = record.with(&page, |j| {
                let over = !j.sound.goes_on() && !j.sound.began;
                j.sound.followed = !over;
                over
            });
            if over {
                return;
            }
            tokio::select! {
                () = wake.notified() => tokio::time::sleep(TOGETHER).await,
                () = tokio::time::sleep(LOOKS_EVERY) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(event: &str) -> Value {
        json!({ "playerId": "p", "events": [{ "timestamp": 1.0, "value": json!({ "event": event }).to_string() }] })
    }

    #[test]
    fn what_plays_is_known_from_what_the_browser_says() {
        let mut s = Sound::default();
        assert!(!s.hears("Media.playerEventsAdded", &player("kLoad")) && !s.goes_on());
        assert!(s.hears("Media.playerEventsAdded", &player("kPlay")) && s.goes_on());
        s.began = false;
        assert!(s.hears("Media.playerEventsAdded", &player("kPause")) && !s.goes_on(), "that it ended is news too");
        assert!(!s.hears("Media.playerEventsAdded", &player("kPause")));
        // What scripts make plays once something leads out of it, and it runs.
        let context = |state: &str| json!({ "context": { "contextId": "c", "contextType": "realtime", "contextState": state } });
        assert!(!s.hears("WebAudio.contextCreated", &context("suspended")));
        assert!(!s.hears("WebAudio.audioNodeCreated", &json!({ "node": { "nodeId": "out", "contextId": "c", "nodeType": "AudioDestination" } })));
        assert!(!s.hears("WebAudio.contextChanged", &context("running")) && !s.goes_on(), "a context that nothing leads out of is silent");
        assert!(!s.hears("WebAudio.nodesConnected", &json!({ "contextId": "c", "sourceId": "a", "destinationId": "gain" })));
        assert!(s.hears("WebAudio.nodesConnected", &json!({ "contextId": "c", "sourceId": "gain", "destinationId": "out" })) && s.goes_on());
        assert!(s.hears("WebAudio.contextChanged", &context("suspended")) && !s.goes_on());
        // The person's word is of the tab, not of the page.
        s.muted = true;
        s.hears("Media.playerEventsAdded", &player("kPlay"));
        s.another_page();
        assert!(!s.goes_on() && s.told() == (false, true));
    }

    #[test]
    fn a_page_without_end_of_players_is_not_kept_without_end() {
        let mut s = Sound::default();
        for n in 0..2 * PLAYERS_AT_MOST {
            s.hears("Media.playerEventsAdded", &json!({ "playerId": n.to_string(), "events": [{ "value": "{\"event\":\"kPlay\"}" }] }));
        }
        assert_eq!(s.playing.len(), PLAYERS_AT_MOST);
    }

    #[test]
    fn a_view_on_this_computer_counts_before_one_elsewhere() {
        let mut l = Looking::default();
        assert!(!l.is_here(), "nobody looked yet");
        l.comes(false);
        assert!(!l.is_here());
        l.comes(true);
        assert!(l.is_here());
        l.goes(true);
        assert!(!l.is_here(), "only the one elsewhere is left");
        l.goes(false);
        assert!(!l.is_here());
        l.comes(true);
        l.goes(true);
        assert!(l.is_here(), "music goes on when the person looks at something else of Demido");
    }
}
