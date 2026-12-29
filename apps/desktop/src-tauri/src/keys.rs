//! One key for the whole computer that brings Demido up, ready for a question (DECISIONS F49). Off until the person chooses
//! one in Settings (`desktop.askKey`).
//!
//! Windows, macOS and X11 give such a key to the program that asks (`tauri-plugin-global-shortcut`). Under Wayland no
//! program may listen to keys that are not its own: the system keeps them, through its portal (GlobalShortcuts). It may
//! ask the person first, and may give another key than the one asked for; it says which.
//!
//! What became of it is told to the page, which says it under the setting, and once, plainly, when the system refuses.

use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// The setting: `off`, or a key as `Ctrl+Alt+J`.
pub const SETTING: &str = "desktop.askKey";

/// What the page is told when the key is pressed. It opens its place to ask, wherever that is in the layout in use.
const ASK: &str = r#"window.dispatchEvent(new CustomEvent("demido:ask"))"#;

/// How the key stands, as the page is told it: `state` is `off`, `asking`, `on` or `refused`.
static NOW: Mutex<Option<Value>> = Mutex::new(None);
/// The key that is asked for now, so that the same setting read again changes nothing.
static WANTED: Mutex<Option<String>> = Mutex::new(None);

/// Holds the key as the setting says: when the app starts, and when the setting is changed (`by_hand`).
pub fn keep_to(app: &AppHandle, setting: &str, by_hand: bool) {
    let key = Some(setting.trim()).filter(|k| !k.is_empty() && *k != "off").map(str::to_string);
    if std::mem::replace(&mut *WANTED.lock().unwrap_or_else(PoisonError::into_inner), key.clone()) == key {
        return;
    }
    #[cfg(target_os = "linux")]
    if portal::is_wayland() {
        return portal::keep(app, key, by_hand);
    }
    let _ = app.clone().run_on_main_thread({
        let app = app.clone();
        move || match key {
            None => {
                if let Some(keys) = app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>() {
                    let _ = keys.unregister_all();
                }
                tell(&app, json!({ "state": "off" }));
            }
            Some(key) => match hold(&app, &key) {
                Ok(()) => tell(&app, json!({ "state": "on", "key": key })),
                Err(why) => tell(&app, refused(&key, &why, by_hand)),
            },
        }
    });
}

/// Asks the system for the key, in place of the one held before. On the main thread, where the plugin makes what listens.
fn hold(app: &AppHandle, key: &str) -> Result<(), String> {
    // Only once a key is wanted: with none, nothing listens.
    if app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>().is_none() {
        let plugin = tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    pressed(app, None);
                }
            })
            .build();
        app.plugin(plugin).map_err(|e| e.to_string())?;
    }
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    keys.register(key).map_err(|e| e.to_string())
}

fn refused(key: &str, why: &str, by_hand: bool) -> Value {
    json!({ "state": "refused", "key": key, "why": why, "by_hand": by_hand })
}

/// Brings Demido up and opens the place to ask. `token`: the system's leave to come to the front, under Wayland.
fn pressed(app: &AppHandle, token: Option<String>) {
    let at = app.clone();
    let _ = app.run_on_main_thread(move || {
        crate::show_window(&at);
        let Some(window) = at.get_webview_window(crate::MAIN) else { return };
        #[cfg(target_os = "linux")]
        if let (Some(token), Ok(on_screen)) = (token, window.gtk_window()) {
            gtk::prelude::GtkWindowExt::set_startup_id(&on_screen, &token);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = token;
        let _ = window.eval(ASK);
    });
}

fn tell(app: &AppHandle, now: Value) {
    if now["state"] == "refused" {
        eprintln!("demido-desktop: no key for the whole computer: {}", now["why"].as_str().unwrap_or_default());
    }
    if let Some(window) = app.get_webview_window(crate::MAIN) {
        let _ = window.eval(said(&now));
    }
    // To a page loaded later it is no news.
    let mut kept = now;
    kept["by_hand"] = json!(false);
    *NOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(kept);
}

/// Tells a page that was just loaded how the key stands.
pub fn tell_again(window: &tauri::WebviewWindow) {
    if let Some(now) = &*NOW.lock().unwrap_or_else(PoisonError::into_inner) {
        let _ = window.eval(said(now));
    }
}

/// The page's own script for it: the words in it are data, whatever the system wrote.
fn said(now: &Value) -> String {
    format!(r#"window.dispatchEvent(new CustomEvent("demido:ask-key", {{ detail: window.__DEMIDO_ASK_KEY__ = {now} }}))"#)
}

#[cfg(target_os = "linux")]
mod portal {
    use ashpd::desktop::ResponseError;
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;
    use serde_json::json;
    use std::sync::{Mutex, PoisonError};
    use tauri::AppHandle;
    use tokio::sync::oneshot;

    /// The key's name for the system, which remembers by it what the person chose there.
    const ID: &str = "ask-demido";
    const STOPPED: &str = "the system stopped listening to it";
    /// Lets go of the key held now.
    static LET_GO: Mutex<Option<oneshot::Sender<()>>> = Mutex::new(None);

    pub fn is_wayland() -> bool {
        std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
    }

    /// A key as the "shortcuts" specification of freedesktop.org writes it: `CTRL+ALT+j`, `LOGO+space`.
    pub(super) fn trigger(key: &str) -> String {
        let part = |p: &str| match p.to_ascii_lowercase().as_str() {
            "ctrl" => "CTRL".to_string(),
            "alt" => "ALT".into(),
            "shift" => "SHIFT".into(),
            "super" => "LOGO".into(),
            other => other.to_string(),
        };
        key.split('+').map(|p| part(p.trim())).collect::<Vec<_>>().join("+")
    }

    pub fn keep(app: &AppHandle, key: Option<String>, by_hand: bool) {
        // Dropped, it lets go of the one before.
        drop(LET_GO.lock().unwrap_or_else(PoisonError::into_inner).take());
        let Some(key) = key else { return super::tell(app, json!({ "state": "off" })) };
        let (let_go, gone) = oneshot::channel();
        *LET_GO.lock().unwrap_or_else(PoisonError::into_inner) = Some(let_go);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(why) = hold(&app, &key, gone).await {
                super::tell(&app, super::refused(&key, &why, by_hand));
            }
        });
    }

    fn plainly(e: ashpd::Error) -> String {
        match e {
            ashpd::Error::PortalNotFound(_) => "this desktop has no way for a program to ask for one (the GlobalShortcuts portal)".into(),
            ashpd::Error::Response(ResponseError::Cancelled) => "the system asked, and the answer was no".into(),
            other => other.to_string(),
        }
    }

    /// Asks for the key and listens to it, until it is let go of.
    async fn hold(app: &AppHandle, key: &str, mut gone: oneshot::Receiver<()>) -> Result<(), String> {
        // The system knows an installed app by the name of its menu entry. Without one it may still know it by how it was
        // started; if it does not, it says so below.
        if let Ok(id) = app.config().identifier.parse() {
            let _ = ashpd::register_host_app(id).await;
        }
        let portal = GlobalShortcuts::new().await.map_err(plainly)?;
        let session = portal.create_session(Default::default()).await.map_err(plainly)?;
        let mut presses = std::pin::pin!(portal.receive_activated().await.map_err(plainly)?);
        let mut changes = std::pin::pin!(portal.receive_shortcuts_changed().await.map_err(plainly)?);
        super::tell(app, json!({ "state": "asking", "key": key }));
        let wanted = [NewShortcut::new(ID, "Ask Demido").preferred_trigger(Some(trigger(key).as_str()))];
        let asked = async { portal.bind_shortcuts(&session, &wanted, None, Default::default()).await?.response() };
        let given = tokio::select! {
            given = asked => given.map_err(plainly)?,
            // Changed or turned off while the system still asks the person.
            _ = &mut gone => { let _ = session.close().await; return Ok(()) }
        };
        // `by`: the system keeps it, and says itself which key it is.
        let on = |said: &str| json!({ "state": "on", "key": key, "by": said });
        match given.shortcuts().iter().find(|s| s.id() == ID) {
            Some(s) => super::tell(app, on(s.trigger_description())),
            None => {
                let _ = session.close().await;
                return Err("the system gave it no key".into());
            }
        }
        loop {
            tokio::select! {
                press = presses.next() => {
                    let Some(press) = press else { return Err(STOPPED.into()) };
                    if press.shortcut_id() == ID {
                        let token = press.options().get("activation_token").and_then(|t| <&str>::try_from(t).ok()).map(str::to_string);
                        super::pressed(app, token);
                    }
                }
                change = changes.next() => {
                    let Some(change) = change else { return Err(STOPPED.into()) };
                    if let Some(s) = change.shortcuts().iter().find(|s| s.id() == ID) {
                        super::tell(app, on(s.trigger_description()));
                    }
                }
                _ = &mut gone => break,
            }
        }
        let _ = session.close().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys Settings offers (`desktop.askKey`) are keys, for the plugin and for the portal.
    #[test]
    fn every_key_that_can_be_chosen_is_one() {
        for key in ["Ctrl+Alt+J", "Ctrl+Alt+Space", "Ctrl+Shift+Space", "Super+J"] {
            assert!(key.parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok(), "{key}");
        }
        #[cfg(target_os = "linux")]
        assert_eq!(["Ctrl+Alt+J", "Ctrl+Shift+Space", "Super+J"].map(portal::trigger), ["CTRL+ALT+j", "CTRL+SHIFT+space", "LOGO+j"]);
    }

    /// What the system wrote reaches the page as data: it cannot end the script and begin one of its own.
    #[test]
    fn what_the_system_says_is_no_script() {
        let script = said(&refused("Ctrl+Alt+J", "\"}); alert(1); (\n", true));
        assert!(script.contains(r#""why":"\"}); alert(1); (\n""#), "{script}");
        assert_eq!(script.lines().count(), 1);
    }
}
