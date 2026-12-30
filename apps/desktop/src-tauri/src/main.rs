//! Demido Studio's desktop shell (DECISIONS C1 to C3 and F1 to F8; research note 35): a window on the core this
//! computer runs, the core started when none is; a tray; notices on the desktop for what the core has to tell (I48); one key
//! for the whole computer (`keys.rs`).
//!
//! It holds no product logic and links nothing of the core. It speaks to the core through the `demido` program
//! beside it (`open --print` for a sign-in link, `serve` to start one, `events --follow` for its news, `log`, `stop`),
//! and the window shows the core's own page, as a browser would. No command of the shell can be called from
//! that page: no capability grants the core's address anything (F3). Reaching the core, and what comes when it goes, is
//! `joining.rs`; updates are `updates.rs`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod joining;
mod keys;
#[cfg(target_os = "linux")]
mod packaged;
mod place;
mod updates;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

const MAIN: &str = "main";

/// Set on every page of the window, so that the page knows it is in the shell: the shell shows the desktop
/// notices (the page then does not offer its own), and WebRTC is off (IDEAS 142).
const IN_THE_SHELL: &str = r#"Object.defineProperty(window, "__DEMIDO_DESKTOP__", { value: Object.freeze({ notices: true, webrtc: "off" }), configurable: false });"#;

struct Shell {
    /// The `demido` program.
    core: PathBuf,
    /// `host:port` of the core the window shows, once it is joined.
    address: Mutex<Option<String>>,
    /// Each notice shown, and where its click goes in the window (`#/sessions/…`, `#/markets?symbol=…`).
    notices: Mutex<HashMap<i32, String>>,
    next_notice: AtomicI32,
    /// A newer version, once one is offered, and the tray's line for it.
    offered: Mutex<Option<tauri_plugin_updater::Update>>,
    update_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    /// An update is being installed; and it is to be now, whoever is being answered.
    installing: AtomicBool,
    hurry: AtomicBool,
    /// The app was replaced by its update and is to start again as an AppImage does (`updates::start_again`).
    again: AtomicBool,
    joining: joining::Joining,
    /// `demido events --follow`, while it runs. Its input is a pipe held here: when the shell ends, however it ends,
    /// the pipe closes and so does it. Else it would outlive the shell until the core's next news (it ends on writing
    /// to a reader gone), one more each time the app was opened.
    follower: Mutex<Option<std::process::Child>>,
}

impl Shell {
    fn new(core: PathBuf) -> Self {
        Self {
            core,
            address: Mutex::default(),
            notices: Mutex::default(),
            next_notice: AtomicI32::new(1),
            offered: Mutex::default(),
            update_item: Mutex::default(),
            installing: AtomicBool::default(),
            hurry: AtomicBool::default(),
            again: AtomicBool::default(),
            joining: joining::Joining::default(),
            follower: Mutex::default(),
        }
    }
}

/// The `demido` program: `DEMIDO_CORE` when set (a development build), else the one beside the shell (how an
/// installer lays them out), else whatever `demido` the system finds.
fn core_program() -> PathBuf {
    let name = if cfg!(windows) { "demido.exe" } else { "demido" };
    if let Some(given) = std::env::var_os("DEMIDO_CORE") {
        return given.into();
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(name))).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(name));
    // An AppImage is there only while this window is; the core goes on (F5). It keeps itself in Demido's folder and is
    // started from there. When it cannot, there is no room for it to work either: it says so itself when it is started.
    if std::env::var_os("APPIMAGE").is_none() {
        return beside;
    }
    let kept = command(&beside).arg("keep-in-folder").stderr(Stdio::null()).output().ok().filter(|out| out.status.success());
    kept.map(|out| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())).filter(|p| p.is_file()).unwrap_or(beside)
}

/// What starting an AppImage put in the environment for the window's sake names the image's own folder, which is gone when
/// the window is closed. The core, and all it starts, gets the rest only.
#[cfg(any(target_os = "linux", test))]
fn without_the_image(image: &str, value: &str) -> Option<String> {
    let left: Vec<&str> = value.split(':').filter(|part| !part.starts_with(image)).collect();
    (left.iter().any(|part| !part.is_empty())).then(|| left.join(":"))
}

/// The program, with no console window of its own on Windows and nothing to read.
pub(crate) fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null());
    #[cfg(target_os = "linux")]
    if let Some(image) = std::env::var("APPDIR").ok().filter(|dir| dir.len() > 1 && std::env::var_os("APPIMAGE").is_some()) {
        for (name, value) in std::env::vars().filter(|(_, value)| value.contains(&image)) {
            match without_the_image(&image, &value) {
                Some(left) => c.env(name, left),
                None => c.env_remove(name),
            };
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Opens a page in the person's own browser. From an AppImage without the image's folders in the environment: with its
/// libraries before the system's, `xdg-open` or the browser itself may not start.
fn open_outside(app: &AppHandle, url: &Url) {
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_some()
        && let Ok(mut opens) = command(Path::new("xdg-open")).arg(url.as_str()).spawn()
    {
        std::thread::spawn(move || opens.wait());
        return;
    }
    let _ = app.opener().open_url(url.as_str(), None::<&str>);
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The installer's copy of the window's files, if this is an installed app. A core kept in Demido's folder has its own.
fn ui_folder(app: &AppHandle) -> Option<PathBuf> {
    if std::env::var_os("APPIMAGE").is_some() {
        return None;
    }
    app.path().resource_dir().ok().map(|d| d.join("ui")).filter(|d| d.join("index.html").is_file())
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

/// A setting of the core's, as its text. Empty when the core does not say.
fn setting(shell: &Shell, id: &str) -> String {
    let said = command(&shell.core).args(["settings", "get", id, "--json"]).stderr(Stdio::null()).output();
    said.ok().and_then(|out| serde_json::from_slice::<String>(&out.stdout).ok()).unwrap_or_default()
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

/// What the core has to tell (DECISIONS I48), as a notice: its title, its words, and where a click goes in the window.
/// Nothing while the person silenced them, nor for any other news.
fn told(event: &Value) -> Option<(String, String, String)> {
    let d = &event["data"];
    if event["kind"] != "notice.new" || d["quiet"] == true {
        return None;
    }
    let text = |k: &str| d[k].as_str().unwrap_or_default().to_string();
    // A place in Demido, and nothing else.
    let path = Some(text("path")).filter(|p| p.starts_with('/'))?;
    let title = Some(text("title")).filter(|t| !t.is_empty()).unwrap_or_else(|| "Demido".into());
    Some((title, text("text"), format!("#{path}")))
}

fn notice(app: &AppHandle, shell: &Shell, event: &Value) {
    let Some((title, body, route)) = told(event) else { return };
    let looked_at = app.get_webview_window(MAIN).is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    #[cfg(debug_assertions)]
    eprintln!("demido-desktop: told \"{title}: {body}\"; the window is {}looked at", if looked_at { "" } else { "not " });
    if looked_at {
        return;
    }
    let id = shell.next_notice.fetch_add(1, Ordering::Relaxed);
    shell.notices.lock().unwrap_or_else(|e| e.into_inner()).insert(id, route);
    let _ = app.notification().builder().id(id).title(title).body(body.chars().take(300).collect::<String>()).show();
}

/// The person opens Demido: the window, and a core when none runs.
fn open_demido(app: &AppHandle, shell: &Shell) {
    show_window(app);
    shell.joining.start_if_down();
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        if let Some(keeper) = app.try_state::<Arc<place::Keeper>>() {
            keeper.before_it_shows(&w);
        }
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
        .plugin(tauri_plugin_single_instance::init({
            let shell = shell.clone();
            move |app, _, _| open_demido(app, &shell)
        }))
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
                let (page, loaded) = (handle.clone(), shell.clone());
                let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
                    .title("Demido Studio")
                    .inner_size(place::SIZE.0, place::SIZE.1)
                    .min_inner_size(place::LEAST.0, place::LEAST.1)
                    // Shown once it has its place (`place`).
                    .visible(false)
                    .initialization_script(IN_THE_SHELL)
                    .on_navigation(move |url| {
                        if url.scheme() == joining::SCHEME {
                            joining::asked_by_the_page(&page, &guard, url.path());
                            return false;
                        }
                        may_show(&guard, url)
                    })
                    .on_page_load(move |window, load| {
                        if load.event() == PageLoadEvent::Finished {
                            joining::say_again(window.app_handle(), &loaded);
                            keys::tell_again(&window);
                        }
                    })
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
                            open_outside(&opener, &url);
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
                // WebView2 is Chromium: UDP only through a proxy, and the proxy one that is not there, so that WebRTC reaches
                // nothing (F6). The core is on this computer, which no proxy is asked for.
                #[cfg(windows)]
                let builder = builder.additional_browser_args(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --force-webrtc-ip-handling-policy=disable_non_proxied_udp --proxy-server=http://127.0.0.1:9",
                );
                let window = builder.build()?;
                set_up_the_webview(&window);
                app.manage(place::Keeper::settle(&window));
                // `--hidden`: only in the tray, as when started with the computer.
                if !std::env::args().any(|a| a == "--hidden") {
                    show_window(app.handle());
                }

                let open = MenuItem::with_id(app, "open", "Open Demido", true, None::<&str>)?;
                let quit = MenuItem::with_id(app, "quit", "Close the app (Demido keeps working)", true, None::<&str>)?;
                let stop = MenuItem::with_id(app, "stop", "Stop Demido and close", true, None::<&str>)?;
                let update = MenuItem::with_id(app, "update", updates::tray_text(), false, None::<&str>)?;
                *shell.update_item.lock().unwrap_or_else(|e| e.into_inner()) = Some(update.clone());
                let menu = Menu::with_items(app, &[&open, &PredefinedMenuItem::separator(app)?, &update, &PredefinedMenuItem::separator(app)?, &quit, &stop])?;
                let (of_the_tray, clicked) = (shell.clone(), shell.clone());
                TrayIconBuilder::with_id("demido")
                    .icon(app.default_window_icon().cloned().ok_or("the app has no icon")?)
                    .tooltip("Demido Studio")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(move |app, event| match event.id().as_ref() {
                        "open" => open_demido(app, &of_the_tray),
                        "update" => updates::install(app.clone(), of_the_tray.clone()),
                        "quit" => app.exit(0),
                        "stop" => {
                            let (app, core) = (app.clone(), of_the_tray.core.clone());
                            std::thread::spawn(move || match joining::done(command(&core).arg("stop")) {
                                Ok(()) => app.exit(0),
                                Err(why) => joining::tell(&app, "Demido was not stopped", &why),
                            });
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(move |tray, event| {
                        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                            open_demido(tray.app_handle(), &clicked);
                        }
                    })
                    .build(app)?;
                updates::look_from_time_to_time(handle.clone(), shell.clone());
                joining::join_the_core(handle, shell.clone());
                Ok(())
            }
        })
        // Closing the window hides it: the app stays in the tray, and the core goes on (F5). A window out of Demido's
        // desktop closes for real: the page sees it gone and puts it back on the desktop (DECISIONS I5).
        .on_window_event(|window, event| {
            if window.label() != MAIN {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                    if let (Some(keeper), Some(it)) = (window.try_state::<Arc<place::Keeper>>(), window.app_handle().get_webview_window(MAIN)) {
                        keeper.moved(it);
                    }
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("the desktop shell could not start")
        .run(move |app, event| {
            // The core goes on (F5); what listened to it for the shell does not.
            if let tauri::RunEvent::Exit = event
                && let Some(mut follower) = shell.follower.lock().unwrap_or_else(|e| e.into_inner()).take()
            {
                let _ = follower.kill();
                let _ = follower.wait();
            }
            // The new AppImage after an update (`updates::start_again`). This one lets go of being the only one first: the
            // new one would hand over to it and end.
            if let tauri::RunEvent::Exit = event
                && shell.again.load(Ordering::SeqCst)
                && let Some(image) = std::env::var_os("APPIMAGE")
            {
                tauri_plugin_single_instance::destroy(app);
                if let Err(e) = command(Path::new(&image)).args(std::env::args_os().skip(1)).spawn() {
                    eprintln!("Demido was updated, and could not be started again: {e}");
                }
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

    /// The core outlives an AppImage's folder: nothing it is given may name it.
    #[test]
    fn the_core_is_given_nothing_that_names_the_images_folder() {
        let image = "/tmp/.mount_DemidoX";
        assert_eq!(without_the_image(image, "/tmp/.mount_DemidoX/usr/bin:/usr/local/bin:/usr/bin").as_deref(), Some("/usr/local/bin:/usr/bin"));
        assert_eq!(without_the_image(image, "/tmp/.mount_DemidoX/usr/lib/gtk-3.0"), None);
        assert_eq!(without_the_image(image, "/tmp/.mount_DemidoX/usr/share:"), None);
        assert_eq!(without_the_image(image, "/home/me/bin").as_deref(), Some("/home/me/bin"));
        // As the image's own starter sets it: with these before the system's, the image after an update did not start.
        let libraries = ["usr/lib/", "usr/lib/x86_64-linux-gnu/", "usr/lib64/", "lib/"].map(|at| format!("{image}/{at}")).join(":");
        assert_eq!(without_the_image(image, &format!("{libraries}:")), None);
        assert_eq!(without_the_image(image, &format!("{libraries}:/opt/own/lib")).as_deref(), Some("/opt/own/lib"));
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
        // An address of the shell's own asks something of it, and is never gone to.
        assert!(!ok("demido-shell:again"));
        assert!(!ok("http://127.0.0.1:7342/") && !ok("https://example.com/?q=secret") && !ok("blob:https://example.com/2c1f") && !ok("file:///etc/passwd") && !ok("javascript:alert(1)"));
        // Before the core is joined, only the shell's own page.
        assert!(!may_show(&shell(None), &Url::parse("http://127.0.0.1:7341/").unwrap()));
    }

    #[test]
    fn what_the_core_tells_is_a_notice_that_leads_to_a_place_in_demido() {
        let new = |data: Value| told(&serde_json::json!({ "kind": "notice.new", "data": data }));
        let asked = serde_json::json!({ "kind": "question", "title": "Trip to Lisbon", "text": "Delete old.md", "path": "/sessions/s1", "quiet": false });
        assert_eq!(new(asked.clone()), Some(("Trip to Lisbon".into(), "Delete old.md".into(), "#/sessions/s1".into())));
        // Silenced, elsewhere than in Demido, or other news: nothing.
        let mut quiet = asked.clone();
        quiet["quiet"] = true.into();
        assert_eq!(new(quiet), None);
        let mut away = asked.clone();
        away["path"] = "https://evil.example/?d=1".into();
        assert_eq!(new(away), None);
        assert_eq!(told(&serde_json::json!({ "kind": "schedule.ran", "data": asked })), None);
    }
}
