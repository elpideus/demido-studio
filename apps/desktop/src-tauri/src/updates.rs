//! The updater (DECISIONS F10 to F13; research note 35): Tauri's, checked against the project's release key
//! before anything is replaced.
//!
//! - **What it asks, and when:** the project's own releases on GitHub (`latest.json` of the newest release), a
//!   minute after the app starts and then once a day, while the core's `updates.check` is on. That request tells
//!   GitHub this computer's address and that it runs Demido; nothing else is sent.
//! - **Which releases:** the core's `updates.channel` (F22): Stable, the newest release; Beta, the newest of every
//!   release, pre-releases too. The core says which announcement that is (`demido update --announcement`).
//! - **What it installs:** a newer version is offered in the tray and as a notice; the person installs it, or, when
//!   they turned on `updates.auto` (F23), the app installs it by itself once no session is being answered. Before
//!   anything is replaced the download is checked against the public half of the project's
//!   key, built into the app (minisign, as Tauri signs), and the version it was signed for must be the one
//!   announced, so that an older release cannot be passed off as a newer one (`requireSignedVersion`).
//! - **How:** Tauri's updater puts the new AppImage, Windows setup or macOS app in place. A `.deb` or `.rpm` belongs to the
//!   system, and is installed by it with an administrator's leave (`packaged`, F54).
//! - **A build without the key** (`DEMIDO_UPDATE_KEY` at build time, the owner's to make) cannot update itself,
//!   and says so in the tray.

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Url};
use tauri_plugin_updater::UpdaterExt;

use crate::joining::{done, lock, tell};
use crate::{Shell, command};

/// The public half of the project's release key, given when the release is built.
pub const KEY: Option<&str> = option_env!("DEMIDO_UPDATE_KEY");
/// Where the newest release says what it is.
const AT: &str = "https://github.com/elpideus/demido-studio/releases/latest/download/latest.json";
const FIRST_LOOK_AFTER: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often it is asked whether a session is still being answered, while an update waits for that.
const ASK_EVERY: Duration = Duration::from_secs(3);

fn key() -> Option<&'static str> {
    KEY.map(str::trim).filter(|k| !k.is_empty())
}

/// Tauri's updater, when this build has the key.
pub fn plugin() -> Option<tauri::plugin::TauriPlugin<tauri::Wry, tauri_plugin_updater::Config>> {
    key().map(|k| tauri_plugin_updater::Builder::new().pubkey(k).build())
}

/// What the tray says about updates before one is offered.
pub fn tray_text() -> &'static str {
    if key().is_some() { "No update offered" } else { "This build cannot update itself" }
}

/// Whether an update can be tried with this build: a development build (core/dev/updates-trial.sh), and one of a rehearsal of
/// the release (scripts/update-trial.mjs), which holds a key made for it and thrown away. Never a release.
const TRIES: bool = cfg!(debug_assertions) || option_env!("DEMIDO_REHEARSAL").is_some();

/// The settings of such a trial. A release reads none of them.
fn trial(name: &str) -> Option<String> {
    if TRIES { std::env::var(name).ok() } else { None }
}

fn said(text: &str) {
    if TRIES {
        eprintln!("demido-desktop: {text}");
    }
}

/// Whether the person lets Demido look: the core's `updates.check`, on unless turned off.
fn wanted(shell: &Shell) -> bool {
    command(&shell.core).args(["settings", "get", "updates.check", "--json"]).stderr(Stdio::null()).output().map_or(true, |o| String::from_utf8_lossy(&o.stdout).trim() != "false")
}

pub fn look_from_time_to_time(app: AppHandle, shell: Arc<Shell>) {
    if key().is_none() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let first = trial("DEMIDO_DESKTOP_UPDATE_AFTER").and_then(|s| s.parse().ok()).map_or(FIRST_LOOK_AFTER, Duration::from_secs);
        tokio::time::sleep(first).await;
        loop {
            if wanted(&shell) {
                look(&app, &shell).await;
            } else {
                said("updates.check is off: not looking");
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}

/// The announcement of the person's channel, as the core says it; the newest release's when it cannot say.
fn announcement(shell: &Shell) -> String {
    command(&shell.core)
        .args(["update", "--announcement"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|a| a.starts_with("https://") || (TRIES && a.starts_with("http://127.0.0.1")))
        .unwrap_or_else(|| AT.to_string())
}

/// How updates stand in the core, asking nobody: whether the person lets the app install by itself, and whether a
/// session is being answered.
fn standing(shell: &Shell) -> Option<(bool, bool)> {
    let out = command(&shell.core).args(["update", "--now"]).stderr(Stdio::null()).output().ok()?;
    let now: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some((now["auto"] == true, now["answering"] == true))
}

async fn look(app: &AppHandle, shell: &Arc<Shell>) {
    let at = trial("DEMIDO_DESKTOP_UPDATES_AT").unwrap_or_else(|| announcement(shell));
    let found = async {
        let url = Url::parse(&at).map_err(|e| e.to_string())?;
        app.updater_builder().endpoints(vec![url]).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())
    }
    .await;
    match found {
        Ok(Some(update)) => offer(app, shell, update).await,
        Ok(None) => said("no newer version"),
        Err(e) => said(&format!("could not look for updates: {e}")),
    }
}

async fn offer(app: &AppHandle, shell: &Arc<Shell>, update: tauri_plugin_updater::Update) {
    let version = update.version.clone();
    said(&format!("version {version} is offered"));
    if trial("DEMIDO_DESKTOP_UPDATE_TRIAL").is_some() {
        // The trial fetches it and checks it as an install would, and replaces nothing.
        match update.download(|_, _| {}, || {}).await {
            Ok(bytes) => said(&format!("version {version}: signed with the key this build holds, for this version; {} bytes; not installed (a trial)", bytes.len())),
            Err(e) => said(&format!("version {version}: refused: {e}")),
        }
        return;
    }
    in_the_tray(shell, &format!("Install Demido Studio {version} and restart"), true);
    *lock(&shell.offered) = Some(update);
    // Installed by itself when the person said so (F23): once no session is being answered, looking every few
    // minutes for a day; otherwise offered, as before.
    if standing(shell).is_some_and(|(auto, _)| auto) && !asks_for_a_password() {
        let (app, shell) = (app.clone(), shell.clone());
        tauri::async_runtime::spawn(async move {
            for _ in 0..(24 * 12) {
                match standing(&shell) {
                    Some((true, false)) => return install(app, shell),
                    Some((false, _)) => break,
                    _ => {}
                }
                tokio::time::sleep(Duration::from_secs(5 * 60)).await;
            }
            tell(&app, &format!("Demido Studio {version} can be installed"), "From the tray: Install. It is checked against the project's key before anything is replaced.");
        });
        return;
    }
    tell(app, &format!("Demido Studio {version} can be installed"), "From the tray: Install. It is checked against the project's key before anything is replaced.");
}

/// Where it was installed as a package of the system's, an administrator gives leave for each update. Such a question that
/// comes up by itself, while the person does something else, is not to be told from one of a program that means harm: there
/// an update is always offered, also to those who let the others install themselves.
fn asks_for_a_password() -> bool {
    #[cfg(target_os = "linux")]
    return crate::packaged::kind().is_some();
    #[cfg(not(target_os = "linux"))]
    false
}

fn in_the_tray(shell: &Shell, text: &str, enabled: bool) {
    if let Some(item) = lock(&shell.update_item).clone() {
        let _ = item.set_text(text);
        let _ = item.set_enabled(enabled);
    }
}

/// Installs the update offered, from the tray: downloaded, checked, the core stopped (it is inside the app and
/// is replaced with it), installed, and the app started again, which starts the new core. An answer begun while it was
/// downloaded is let finish; pressed again meanwhile, it is not. What fails leaves Demido as it was, and the update offered.
pub fn install(app: AppHandle, shell: Arc<Shell>) {
    if shell.installing.swap(true, Ordering::SeqCst) {
        shell.hurry.store(true, Ordering::SeqCst);
        return;
    }
    let Some(update) = lock(&shell.offered).clone() else { return shell.installing.store(false, Ordering::SeqCst) };
    tauri::async_runtime::spawn(async move {
        let version = update.version.clone();
        if let Err(why) = install_steps(&app, &shell, update).await {
            said(&format!("version {version} was not installed: {why}"));
            tell(&app, "The update was not installed", &format!("Demido Studio {version}: {why}"));
        }
        in_the_tray(&shell, &format!("Install Demido Studio {version} and restart"), true);
        shell.hurry.store(false, Ordering::SeqCst);
        shell.installing.store(false, Ordering::SeqCst);
    });
}

/// Ends the app and starts it anew. Tauri would start an AppImage with the environment of the one that ends, which puts
/// that one's libraries before the system's: on Ubuntu 26.04 not even `readlink` starts with them, and the new image,
/// which begins with a script that needs it, never came. So the shell starts that one itself, once it has ended (`main.rs`).
fn start_again(app: &AppHandle, shell: &Shell) -> ! {
    if std::env::var_os("APPIMAGE").is_none() {
        app.restart()
    }
    shell.again.store(true, Ordering::SeqCst);
    app.exit(0);
    loop {
        std::thread::sleep(Duration::MAX);
    }
}

/// Ends only when it was not installed: the app starts again otherwise.
async fn install_steps(app: &AppHandle, shell: &Shell, update: tauri_plugin_updater::Update) -> Result<(), String> {
    let version = &update.version;
    in_the_tray(shell, &format!("Downloading {version}…"), false);
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| format!("{e}. Nothing was replaced."))?;
    while !shell.hurry.load(Ordering::SeqCst) && standing(shell).is_some_and(|(_, answering)| answering) {
        in_the_tray(shell, &format!("Demido is answering. Install {version} now all the same"), true);
        tokio::time::sleep(ASK_EVERY).await;
    }
    #[cfg(target_os = "linux")]
    if let Some(kind) = crate::packaged::kind() {
        in_the_tray(shell, "Waiting for the administrator's password…", false);
        let (version, signature, core) = (version.clone(), update.signature.clone(), shell.core.clone());
        // It waits as long as the person looks for the password.
        let ended = tauri::async_runtime::spawn_blocking(move || crate::packaged::install(kind, &version, &signature, &bytes, || done(command(&core).arg("stop")))).await;
        return match ended.map_err(|e| format!("{e}. Nothing was replaced."))? {
            Ok(()) => start_again(app, shell),
            Err(e) if e.stopped => {
                shell.joining.start();
                Err(format!("{} Demido is started again as it was.", e.why))
            }
            Err(e) => Err(format!("{} Nothing was replaced.", e.why)),
        };
    }
    in_the_tray(shell, &format!("Installing {version}…"), false);
    // A core that goes on running would have its files replaced under it, or keep them from being replaced.
    done(command(&shell.core).arg("stop")).map_err(|e| format!("Demido could not be stopped for it: {e} Nothing was replaced."))?;
    match update.install(bytes) {
        Ok(()) => start_again(app, shell),
        Err(e) => {
            shell.joining.start();
            Err(format!("{e}. Demido is started again as it was."))
        }
    }
}
