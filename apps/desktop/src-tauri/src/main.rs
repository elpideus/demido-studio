//! Demido Studio's desktop shell (DECISIONS C1 to C3 and F1 to F8; research note 35): a window on the core this
//! computer runs, the core started when none is; a tray; notices on the desktop for what schedules did (J6) and for price alerts (M29).
//!
//! It holds no product logic and links nothing of the core. It speaks to the core through the `demido` program
//! beside it (`open --print` for a sign-in link, `serve` to start one, `events --follow` for its news, `stop`),
//! and the window shows the core's own page, as a browser would. No command of the shell can be called from
//! that page: no capability grants the core's address anything (F3). Updates are `updates.rs`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod updates;

use std::collections::HashMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PermissionKind, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

const MAIN: &str = "main";
/// How long a core that was just started has to answer.
const CORE_STARTS_WITHIN: Duration = Duration::from_secs(40);
/// How long to wait before listening again when the core's news stopped (it was restarted, or stopped).
const LISTEN_AGAIN_AFTER: Duration = Duration::from_secs(5);

/// Set on every page of the window, so that the page knows it is in the shell: the shell shows the desktop
/// notices (the page then does not offer its own), and WebRTC is off (IDEAS 142).
const IN_THE_SHELL: &str = r#"Object.defineProperty(window, "__DEMIDO_DESKTOP__", { value: Object.freeze({ notices: true, webrtc: "off" }), configurable: false });"#;

struct Shell {
    /// The `demido` program.
    core: PathBuf,
    /// `host:port` of the core the window shows, once it is joined.
    address: Mutex<Option<String>>,
    /// The session each notice opens when it is clicked.
    /// Each notice shown, and where its click goes in the window (`#/sessions/…`, `#/markets?symbol=…`).
    notices: Mutex<HashMap<i32, String>>,
    next_notice: AtomicI32,
    /// A newer version, once one is offered, and the tray's line for it.
    offered: Mutex<Option<tauri_plugin_updater::Update>>,
    update_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    /// `demido events --follow`, while it runs. Its input is a pipe held here: when the shell ends, however it ends,
    /// the pipe closes and so does it. Else it would outlive the shell until the core's next news (it ends on writing
    /// to a reader gone), one more each time the app was opened.
    follower: Mutex<Option<std::process::Child>>,
}

impl Shell {
    fn new(core: PathBuf) -> Self {
        Self { core, address: Mutex::default(), notices: Mutex::default(), next_notice: AtomicI32::new(1), offered: Mutex::default(), update_item: Mutex::default(), follower: Mutex::default() }
    }
}

/// The `demido` program: `DEMIDO_CORE` when set (a development build), else the one beside the shell (how an
/// installer lays them out), else whatever `demido` the system finds.
fn core_program() -> PathBuf {
    let name = if cfg!(windows) { "demido.exe" } else { "demido" };
    if let Some(given) = std::env::var_os("DEMIDO_CORE") {
        return given.into();
    }
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(name))).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(name))
}

/// The program, with no console window of its own on Windows and nothing to read.
pub(crate) fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A one-time sign-in link to the running core, or none when no core answers.
fn sign_in_link(core: &Path) -> Option<Url> {
    let out = command(core).args(["open", "--print"]).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).lines().find(|l| l.starts_with("http://") || l.starts_with("https://")).and_then(|l| Url::parse(l.trim()).ok())
}

/// The installer's copy of the window's files, if this is an installed app.
fn ui_folder(app: &AppHandle) -> Option<PathBuf> {
    app.path().resource_dir().ok().map(|d| d.join("ui")).filter(|d| d.join("index.html").is_file())
}

/// Starts a core that outlives the shell: schedules and bots go on when the window is closed (F5).
pub(crate) fn start_core(core: &Path, ui: Option<PathBuf>) -> std::io::Result<()> {
    let mut c = command(core);
    c.arg("serve");
    if let Some(ui) = ui {
        c.arg("--ui-dir").arg(ui);
    }
    c.stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group: a signal to the shell's is not one to the core.
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        c.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    let mut child = c.spawn()?;
    // Waited for, so that it leaves nothing behind if it ends while the shell runs.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn host_port(url: &Url) -> String {
    format!("{}:{}", url.host_str().unwrap_or_default(), url.port_or_known_default().unwrap_or(0))
}

/// Whether the window may go to this address: the shell's own page, and the core's pages, and nothing else.
/// Nothing is opened elsewhere from here: a page a model gave must not be able to send the person's own
/// browser somewhere (F4).
fn may_show(shell: &Shell, url: &Url) -> bool {
    match url.scheme() {
        "tauri" => true,
        "about" => matches!(url.path(), "blank" | "srcdoc"),
        "http" | "https" if url.host_str() == Some("tauri.localhost") => true,
        "http" | "https" => shell.address.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(host_port(url).as_str()),
        // A file the core's page made for itself (a download, a preview): its address names the core's.
        "blob" => Url::parse(url.path()).is_ok_and(|inner| may_show(shell, &inner)),
        _ => false,
    }
}

/// Says something on the shell's own page, while there is no core to show.
fn say(app: &AppHandle, text: &str) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.eval(format!("window.say && window.say({})", serde_json::to_string(text).unwrap_or_default()));
    }
}

/// Joins the core that runs, or starts one and joins it, then listens to its news. On a thread of its own.
fn join_the_core(app: AppHandle, shell: Arc<Shell>) {
    std::thread::spawn(move || {
        let link = match sign_in_link(&shell.core) {
            Some(link) => Ok(link),
            None => {
                say(&app, "Starting Demido…");
                match start_core(&shell.core, ui_folder(&app)) {
                    Err(e) => Err(format!("Demido's core could not be started ({}): {e}", shell.core.display())),
                    Ok(()) => {
                        let started = Instant::now();
                        loop {
                            std::thread::sleep(Duration::from_millis(400));
                            if let Some(link) = sign_in_link(&shell.core) {
                                break Ok(link);
                            }
                            if started.elapsed() > CORE_STARTS_WITHIN {
                                break Err("Demido's core was started and did not answer within 40 seconds. In a terminal, `demido serve` shows why.".to_string());
                            }
                        }
                    }
                }
            }
        };
        match link {
            Ok(url) => {
                *shell.address.lock().unwrap_or_else(|e| e.into_inner()) = Some(host_port(&url));
                if let Some(w) = app.get_webview_window(MAIN) {
                    let _ = w.navigate(url);
                }
                // The core answers: whether the app starts with the computer is its setting.
                start_with_computer(&app, &shell);
                follow_the_news(&app, &shell);
            }
            Err(why) => say(&app, &why),
        }
    });
}

/// The setting that has the app start with the computer (DECISIONS F19).
const START_WITH_COMPUTER: &str = "desktop.startWithComputer";

/// Puts the app among what the system starts at sign-in, or takes it out, as the setting says: when the app
/// starts, and when the setting is changed. Started that way, it opens only in the tray (`--hidden`).
fn start_with_computer(app: &AppHandle, shell: &Shell) {
    use tauri_plugin_autostart::ManagerExt;
    let Ok(out) = command(&shell.core).args(["settings", "get", START_WITH_COMPUTER, "--json"]).stderr(Stdio::null()).output() else { return };
    let wanted = String::from_utf8_lossy(&out.stdout).trim() == "true";
    let launch = app.autolaunch();
    match (wanted, launch.is_enabled().unwrap_or(false)) {
        (true, false) => {
            if let Err(e) = launch.enable() {
                eprintln!("demido-desktop: could not start with the computer: {e}");
            }
        }
        (false, true) => {
            if let Err(e) = launch.disable() {
                eprintln!("demido-desktop: could not stop starting with the computer: {e}");
            }
        }
        _ => {}
    }
}

/// The core's news, as `demido events --follow` prints it, for the notices. Listens again when it stops.
fn follow_the_news(app: &AppHandle, shell: &Arc<Shell>) {
    loop {
        if let Ok(mut child) = command(&shell.core).args(["events", "--follow", "--until-input-closes"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            let out = child.stdout.take();
            *shell.follower.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
            if let Some(out) = out {
                for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    if let Ok(event) = serde_json::from_str::<Value>(&line) {
                        if event["kind"] == "setting.changed" && event["subject"] == START_WITH_COMPUTER {
                            start_with_computer(app, shell);
                        }
                        notice(app, shell, &event);
                    }
                }
            }
            if let Some(mut child) = shell.follower.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = child.wait();
            }
        }
        std::thread::sleep(LISTEN_AGAIN_AFTER);
    }
}

/// What a run of a schedule says on the desktop, as the window says it (J6): what a task gave, a monitor that
/// spoke up, a run that failed or did not run, a schedule that paused itself. A monitor with nothing new says
/// nothing. Shown only while the window is not being looked at.
fn said_by_a_run(event: &Value) -> Option<(String, String, String)> {
    let d = &event["data"];
    let text = |k: &str| d[k].as_str().unwrap_or_default().to_string();
    // A price alert that fired (M29): what the core said of it, and its chart when the notice is clicked.
    if event["kind"] == "markets.alert" {
        let symbol = text("symbol");
        let said = text("said");
        if symbol.is_empty() || said.is_empty() {
            return None;
        }
        let query: String = symbol.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        return Some((format!("{symbol}: alert"), said, format!("#/markets?symbol={query}")));
    }
    if event["kind"] != "schedule.ran" {
        return None;
    }
    let name = [text("watch"), text("what")].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| "A schedule".into());
    let late = if d["late"] == true { " (late: the computer was asleep or Demido was not running at its time)" } else { "" };
    let note = text("note");
    // What the person wants told of this one (DECISIONS J22); that it paused itself is told in any case.
    let wanted = match d["tell"].as_str() {
        Some("never") => false,
        Some("trouble") => matches!(d["state"].as_str(), Some("failed" | "skipped")),
        _ => true,
    };
    if d["deleted"] == true || (d["paused"] != true && !wanted) {
        return None;
    }
    let body = if d["paused"] == true {
        format!("Paused itself. {}", d["paused_why"].as_str().unwrap_or(&note))
    } else {
        match d["state"].as_str()? {
            "told" => note.clone(),
            "done" => format!("{note}{late}"),
            "failed" => format!("Failed{late}. {note}"),
            "skipped" => format!("Did not run. {note}"),
            _ => return None,
        }
    };
    Some((name, body.trim().to_string(), format!("#/sessions/{}", text("session"))))
}

fn notice(app: &AppHandle, shell: &Shell, event: &Value) {
    let Some((title, body, route)) = said_by_a_run(event) else { return };
    let looked_at = app.get_webview_window(MAIN).is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    #[cfg(debug_assertions)]
    eprintln!("demido-desktop: a run said \"{title}: {body}\"; the window is {}looked at", if looked_at { "" } else { "not " });
    if looked_at {
        return;
    }
    let id = shell.next_notice.fetch_add(1, Ordering::Relaxed);
    shell.notices.lock().unwrap_or_else(|e| e.into_inner()).insert(id, route);
    let _ = app.notification().builder().id(id).title(title).body(body.chars().take(300).collect::<String>()).show();
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The place and size a window out of Demido asks for (DECISIONS I5): `about:blank#demido-out:left,top,width,height`,
/// in the screens' logical pixels. Nothing, or something else after the #, is no place: the system then chooses.
fn out_place(url: &tauri::Url) -> Option<(f64, f64, f64, f64)> {
    let numbers: Vec<f64> = url.fragment()?.strip_prefix("demido-out:")?.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
    match numbers.as_slice() {
        [left, top, width, height] if numbers.iter().all(|n| n.is_finite()) && *width >= 200.0 && *height >= 150.0 => Some((*left, *top, *width, *height)),
        _ => None,
    }
}

/// Opens what a notice was about in the window: a session, or a chart.
fn open_route(app: &AppHandle, route: &str) {
    #[cfg(debug_assertions)]
    eprintln!("demido-desktop: opened {route}");
    show_window(app);
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.eval(format!("window.location.hash = {}", serde_json::to_string(route).unwrap_or_default()));
    }
}

/// The settings of the window's webview that Tauri leaves to the system (F6).
fn set_up_the_webview(window: &WebviewWindow) {
    let _ = window.with_webview(|webview| {
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::{SettingsExt, WebViewExt};
            if let Some(settings) = WebViewExt::settings(&webview.inner()) {
                // WebRTC off for every page of the window, a page a model gave among them (IDEAS 142). It is off
                // by WebKitGTK's default too; said here so that no later default can turn it on. The microphone
                // is something else (MediaStream), and stays for voice mode.
                // A development build can turn it on (`DEMIDO_DESKTOP_WEBRTC=on`), only to show that the trial
                // that measures it would see it (core/dev/desktop-trial.sh). A release cannot.
                let on = cfg!(debug_assertions) && std::env::var("DEMIDO_DESKTOP_WEBRTC").as_deref() == Ok("on");
                settings.set_enable_webrtc(on);
                settings.set_enable_media_stream(true);
                // The page may open a window without a press just before (DECISIONS I5): its windows that were out
                // of Demido come back by themselves after a restart, where they were. The only window the shell
                // opens is an empty one of Demido's own (`on_new_window`): a link still goes to the person's browser.
                settings.set_javascript_can_open_windows_automatically(true);
                #[cfg(debug_assertions)]
                eprintln!("demido-desktop: WebRTC {}, MediaStream {}", settings.enables_webrtc(), settings.enables_media_stream());
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = webview;
    });
}

fn main() {
    let shell = Arc::new(Shell::new(core_program()));
    let mut app = tauri::Builder::default();
    if let Some(updater) = updates::plugin() {
        app = app.plugin(updater);
    }
    app
        // A second start shows the window that is there.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        // Started with the computer, it opens in the tray only (`--hidden`, as below).
        .plugin(tauri_plugin_autostart::Builder::new().args(["--hidden"]).build())
        .setup({
            let shell = shell.clone();
            move |app| {
                let handle = app.handle().clone();
                {
                    let (handle, shell) = (handle.clone(), shell.clone());
                    app.notification().on_action(move |done| {
                        if done.action_id() != "tap" {
                            return;
                        }
                        let route = done.notification().and_then(|n| shell.notices.lock().unwrap_or_else(|e| e.into_inner()).get(&n.id()).cloned());
                        match route {
                            Some(route) => open_route(&handle, &route),
                            None => show_window(&handle),
                        }
                    })?;
                }
                let (guard, opener, asks, out) = (shell.clone(), handle.clone(), shell.clone(), handle.clone());
                let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
                    .title("Demido Studio")
                    .inner_size(1280.0, 840.0)
                    .min_inner_size(720.0, 480.0)
                    .initialization_script(IN_THE_SHELL)
                    .on_navigation(move |url| may_show(&guard, url))
                    // A link to elsewhere opens in the person's own browser. The one window the shell opens is a
                    // window of Demido's own taken out of its desktop (DECISIONS I5): an empty one, tied to the page
                    // that asked for it (it shares the page's scripts, and the page draws into it), at the place and
                    // size the page asked for on the screens. Nothing else opens in a window of the shell.
                    .on_new_window(move |url, features| {
                        if url.scheme() == "about" && url.path() == "blank" {
                            static OUT: AtomicUsize = AtomicUsize::new(0);
                            let label = format!("out-{}", OUT.fetch_add(1, Ordering::Relaxed));
                            // Where on the screens, and how large: after the address's #, since WebKitGTK gives
                            // the shell no features when the page asks.
                            let place = out_place(&url);
                            let built = "about:blank".parse().map_err(|_| ()).and_then(|blank| {
                                let mut window = WebviewWindowBuilder::new(&out, label, WebviewUrl::External(blank)).window_features(features);
                                if let Some((left, top, width, height)) = place {
                                    window = window.position(left, top).inner_size(width, height);
                                }
                                window
                                    .title("Demido Studio")
                                    // Its title is the window's; and the page closes it by this one, as a page's
                                    // own close does not reach the shell on Linux.
                                    .on_document_title_changed(|window, title| {
                                        if title == "demido:close" {
                                            let _ = window.destroy();
                                        } else {
                                            let _ = window.set_title(&title);
                                        }
                                    })
                                    .build()
                                    .map_err(|_| ())
                            });
                            return match built {
                                Ok(window) => NewWindowResponse::Create { window },
                                Err(()) => NewWindowResponse::Deny,
                            };
                        }
                        if matches!(url.scheme(), "http" | "https") {
                            let _ = opener.opener().open_url(url.as_str(), None::<&str>);
                        }
                        NewWindowResponse::Deny
                    })
                    // The microphone and the camera for the core's own page (voice mode, dictation, calls; G46);
                    // nothing else, for nobody (F6).
                    .on_permission_request(move |webview, kind| {
                        let ours = webview.url().is_ok_and(|u| u.scheme() != "tauri" && may_show(&asks, &u));
                        match kind {
                            PermissionKind::Microphone | PermissionKind::Camera if ours => PermissionResponse::Allow,
                            _ => PermissionResponse::Deny,
                        }
                    });
                #[cfg(windows)]
                {
                    // WebView2 is Chromium: UDP only through a proxy, and the proxy one that is not there, so that
                    // WebRTC reaches nothing (F6). The core is on this computer, which no proxy is asked for.
                    builder = builder.additional_browser_args(
                        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --force-webrtc-ip-handling-policy=disable_non_proxied_udp --proxy-server=http://127.0.0.1:9",
                    );
                }
                // `--hidden`: only in the tray, as when started with the computer.
                builder = builder.visible(!std::env::args().any(|a| a == "--hidden"));
                let window = builder.build()?;
                set_up_the_webview(&window);

                let open = MenuItem::with_id(app, "open", "Open Demido", true, None::<&str>)?;
                let quit = MenuItem::with_id(app, "quit", "Close the app (Demido keeps working)", true, None::<&str>)?;
                let stop = MenuItem::with_id(app, "stop", "Stop Demido and close", true, None::<&str>)?;
                let update = MenuItem::with_id(app, "update", updates::tray_text(), false, None::<&str>)?;
                *shell.update_item.lock().unwrap_or_else(|e| e.into_inner()) = Some(update.clone());
                let menu = Menu::with_items(app, &[&open, &PredefinedMenuItem::separator(app)?, &update, &PredefinedMenuItem::separator(app)?, &quit, &stop])?;
                let (core, installs) = (shell.core.clone(), shell.clone());
                TrayIconBuilder::with_id("demido")
                    .icon(app.default_window_icon().cloned().ok_or("the app has no icon")?)
                    .tooltip("Demido Studio")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(move |app, event| match event.id().as_ref() {
                        "open" => show_window(app),
                        "update" => updates::install(app.clone(), installs.clone()),
                        "quit" => app.exit(0),
                        "stop" => {
                            let _ = command(&core).arg("stop").stdout(Stdio::null()).stderr(Stdio::null()).status();
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                            show_window(tray.app_handle());
                        }
                    })
                    .build(app)?;
                updates::look_from_time_to_time(handle.clone(), shell.clone());
                join_the_core(handle, shell.clone());
                Ok(())
            }
        })
        // Closing the window hides it: the app stays in the tray, and the core goes on (F5). A window out of Demido's
        // desktop closes for real: the page sees it gone and puts it back on the desktop (DECISIONS I5).
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == MAIN
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("the desktop shell could not start")
        .run(move |_, event| {
            // The core goes on (F5); what listened to it for the shell does not.
            if let tauri::RunEvent::Exit = event
                && let Some(mut follower) = shell.follower.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                let _ = follower.kill();
                let _ = follower.wait();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(address: Option<&str>) -> Shell {
        let s = Shell::new(PathBuf::new());
        *s.address.lock().unwrap() = address.map(str::to_string);
        s
    }

    #[test]
    fn a_window_out_of_demido_says_where_it_goes_after_its_addresss_hash() {
        let at = |u: &str| out_place(&Url::parse(u).unwrap());
        assert_eq!(at("about:blank#demido-out:2000,120,900,640"), Some((2000.0, 120.0, 900.0, 640.0)));
        assert_eq!(at("about:blank#demido-out:-1600,0,800.5,600"), Some((-1600.0, 0.0, 800.5, 600.0)), "a screen to the left");
        for none in ["about:blank", "about:blank#other", "about:blank#demido-out:1,2,3", "about:blank#demido-out:0,0,10,10", "about:blank#demido-out:0,0,NaN,600", "about:blank#demido-out:a,b,c,d"] {
            assert_eq!(at(none), None, "{none}");
        }
    }

    #[test]
    fn the_window_shows_the_shells_page_and_the_cores_and_nothing_else() {
        let s = shell(Some("127.0.0.1:7341"));
        let ok = |u: &str| may_show(&s, &Url::parse(u).unwrap());
        assert!(ok("tauri://localhost/index.html") && ok("http://tauri.localhost/index.html"));
        assert!(ok("http://127.0.0.1:7341/#/sessions") && ok("http://127.0.0.1:7341/page-frame") && ok("about:srcdoc") && ok("blob:http://127.0.0.1:7341/2c1f"));
        assert!(!ok("http://127.0.0.1:7342/") && !ok("https://example.com/?q=secret") && !ok("blob:https://example.com/2c1f") && !ok("file:///etc/passwd") && !ok("javascript:alert(1)"));
        // Before the core is joined, only the shell's own page.
        assert!(!may_show(&shell(None), &Url::parse("http://127.0.0.1:7341/").unwrap()));
    }

    #[test]
    fn a_run_says_on_the_desktop_what_it_says_in_the_window() {
        let ran = |data: Value| serde_json::json!({ "kind": "schedule.ran", "data": data });
        assert_eq!(
            said_by_a_run(&ran(serde_json::json!({ "state": "done", "what": "Morning report", "note": "3 new emails.", "session": "s1" }))),
            Some(("Morning report".into(), "3 new emails.".into(), "#/sessions/s1".into()))
        );
        assert_eq!(
            said_by_a_run(&ran(serde_json::json!({ "state": "failed", "watch": "Price of oats", "what": "x", "note": "No answer.", "late": true, "session": "s2" }))).unwrap().1,
            "Failed (late: the computer was asleep or Demido was not running at its time). No answer."
        );
        assert_eq!(
            said_by_a_run(&ran(serde_json::json!({ "state": "done", "paused": true, "paused_why": "It failed three times.", "session": "s3" }))).unwrap().1,
            "Paused itself. It failed three times."
        );
        // No more than the person wants of it, but always that it paused itself; and nothing of one that was deleted.
        let of = |state: &str, tell: &str, paused: bool| said_by_a_run(&ran(serde_json::json!({ "state": state, "note": "x", "tell": tell, "paused": paused, "session": "s5" }))).is_some();
        assert_eq!(
            [of("done", "all", false), of("done", "trouble", false), of("failed", "trouble", false), of("failed", "never", false), of("failed", "never", true)],
            [true, false, true, false, true]
        );
        assert_eq!(said_by_a_run(&ran(serde_json::json!({ "state": "failed", "deleted": true, "session": "s6" }))), None);
        // A monitor with nothing new, and other news, say nothing.
        assert_eq!(said_by_a_run(&ran(serde_json::json!({ "state": "quiet", "session": "s4" }))), None);
        assert_eq!(said_by_a_run(&serde_json::json!({ "kind": "session.message", "data": {} })), None);
        // A price alert: what the core said, and its chart.
        let fired = serde_json::json!({ "kind": "markets.alert", "data": { "symbol": "BTC/EUR", "said": "BTC/EUR crossing up 65000: now 65012.", "price": 65012.0 } });
        assert_eq!(said_by_a_run(&fired), Some(("BTC/EUR: alert".into(), "BTC/EUR crossing up 65000: now 65012.".into(), "#/markets?symbol=BTC%2FEUR".into())));
    }
}
