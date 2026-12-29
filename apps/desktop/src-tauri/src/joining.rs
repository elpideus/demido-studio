//! Reaching the core, and what comes when it goes (DECISIONS F46).
//!
//! - **The core that runs is joined**, or one is started and waited for. One that ends as it starts is noticed at once.
//! - **When it goes**, it has said why (`server.stopping`): one that starts again is waited for, one that was stopped
//!   stays stopped until the person starts it, and one that said nothing fell: it is started again, a few times.
//! - **When there is none**, the shell's own page says why in plain words, with the end of the log and two buttons. They
//!   go to addresses of the shell's own (`demido-shell:again`, `demido-shell:log`), which open nothing: the page can call
//!   nothing in the shell (F3), and all these two can do is start a Demido that does not run, and show its log's folder.
//! - **A core older than the app** goes on running when the app's files are replaced under it: once it answers nobody, the
//!   app's own takes its place.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

use crate::{MAIN, Shell, command, host_port, keys, notice, setting, start_with_computer};

/// The scheme of the two addresses the shell's page asks something with.
pub const SCHEME: &str = "demido-shell";
/// The shell's own page (`apps/desktop/starting`), as Tauri serves it.
const OWN_PAGE: &str = if cfg!(windows) { "http://tauri.localhost/index.html" } else { "tauri://localhost/index.html" };

/// A core that was started is usually there in a second or two. After this long it is said that it takes longer.
const STARTS_WITHIN: Duration = Duration::from_secs(40);
/// One that still runs then may be changing a large database for a new version. After this long the person is asked.
const WAITED_FOR: Duration = Duration::from_secs(5 * 60);
/// One that starts again: an update that does not come up needs a while to go back to the version before.
const COMES_BACK_WITHIN: Duration = Duration::from_secs(5 * 60);
/// One that fell may be started again by what started it: a service manager does so after five seconds.
const STARTED_BY_OTHERS_WITHIN: Duration = Duration::from_secs(10);
/// Started again by the shell this often in ten minutes, and no more.
const FALLS: usize = 3;
const FALLS_WITHIN: Duration = Duration::from_secs(10 * 60);
/// How often it is looked whether somebody else has started one.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How much of the log the shell's page shows.
const LINES: &str = "14";

pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[derive(Default)]
pub struct Joining {
    /// What the shell's own page says, also when it is loaded later.
    said: Mutex<Value>,
    /// The window shows the core's page, not the shell's.
    shows_core: AtomicBool,
    /// No core runs, and none is being started.
    down: AtomicBool,
    wanted: Mutex<bool>,
    asked: Condvar,
    log: Mutex<Option<PathBuf>>,
    started: Mutex<Option<Started>>,
    /// The core that runs was asked to stop for the app's own, which is newer.
    exchanging: AtomicBool,
    exchanged: AtomicBool,
}

impl Joining {
    /// Has a core started, once none runs.
    pub fn start(&self) {
        *lock(&self.wanted) = true;
        self.asked.notify_all();
    }

    /// The same for what the person opens or presses: only while none runs.
    pub fn start_if_down(&self) {
        if self.down.load(Ordering::SeqCst) {
            self.start();
        }
    }
}

/// A core this app started, and how it ended, once it has.
#[derive(Clone)]
struct Started {
    at: i64,
    ended: Arc<Mutex<Option<String>>>,
}

/// Starts a core that outlives the shell: schedules and bots go on when the window is closed (F5). What it says is in its
/// log (F45): a pipe to the shell would break when the shell ends.
fn start_core(core: &Path, ui: Option<PathBuf>) -> std::io::Result<Started> {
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
        c.creation_flags(crate::CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    let started = Started { at: now_ms(), ended: Arc::default() };
    let mut child = c.spawn()?;
    let ended = started.ended.clone();
    std::thread::spawn(move || {
        let how = child.wait().map_or_else(|e| e.to_string(), |how| how.to_string());
        *lock(&ended) = Some(how);
    });
    Ok(started)
}

/// What the `demido` program says as JSON, when it says something.
fn asked(core: &Path, args: &[&str]) -> Option<Value> {
    let out = command(core).args(args).stderr(Stdio::null()).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// A one-time sign-in link to the running core, or none when no core answers.
fn sign_in_link(core: &Path) -> Option<Url> {
    let out = command(core).args(["open", "--print", "--app"]).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).lines().find(|l| l.starts_with("http://") || l.starts_with("https://")).and_then(|l| Url::parse(l.trim()).ok())
}

/// Why no core runs: in words, with the end of its log.
#[derive(Debug, PartialEq)]
struct Trouble {
    why: String,
    lines: Vec<String>,
    log: Option<PathBuf>,
}

impl Trouble {
    /// What the core wrote down about its end since `since`, or `otherwise`.
    fn of(core: &Path, since: i64, otherwise: String) -> Self {
        let kept = asked(core, &["log", "--json", "--lines", LINES]).unwrap_or_default();
        let why = kept["problem"].as_str().filter(|_| kept["at"].as_i64().is_some_and(|at| at >= since)).map_or(otherwise, str::to_string);
        Self { why, lines: kept["lines"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string)).collect(), log: kept["folder"].as_str().map(PathBuf::from) }
    }
}

/// A sign-in link to the core that runs, or to one started now; or why there is none.
fn reach(core: &Path, ui: Option<PathBuf>, kept: &Mutex<Option<Started>>, say: &dyn Fn(&str)) -> Result<Url, Trouble> {
    if let Some(link) = sign_in_link(core) {
        return Ok(link);
    }
    say("Starting Demido…");
    // One that is still at it is waited for further: a second one beside it would only be in its way.
    let going = lock(kept).clone().filter(|s| lock(&s.ended).is_none());
    let started = match going {
        Some(started) => started,
        None => {
            let started = start_core(core, ui).map_err(|e| Trouble::of(core, now_ms(), format!("Demido's core could not be started ({}): {e}", core.display())))?;
            *lock(kept) = Some(started.clone());
            started
        }
    };
    let since = Instant::now();
    let mut long = false;
    loop {
        std::thread::sleep(Duration::from_millis(400));
        // How it ended first, then once more whether one answers: another may have been quicker to start.
        let ended = lock(&started.ended).clone();
        if let Some(link) = sign_in_link(core) {
            return Ok(link);
        }
        if let Some(how) = ended {
            return Err(Trouble::of(core, started.at, format!("Demido's core ended as it started ({how}), and did not say why.")));
        }
        if !long && since.elapsed() > STARTS_WITHIN {
            long = true;
            say("Demido takes longer to start than usual. After an update it may be changing a large database…");
        }
        if since.elapsed() > WAITED_FOR {
            return Err(Trouble::of(core, started.at, "Demido's core was started, still runs, and does not answer. Try again to wait for it longer.".into()));
        }
    }
}

/// A link to the core once it is there again.
fn comes_back(core: &Path, within: Duration) -> Option<Url> {
    let since = Instant::now();
    loop {
        // It may have only just gone, and still answer.
        std::thread::sleep(Duration::from_secs(1));
        if let Some(link) = sign_in_link(core) {
            return Some(link);
        }
        if since.elapsed() > within {
            return None;
        }
    }
}

#[derive(Debug, PartialEq)]
enum Then {
    ComesBack,
    StaysAway,
    Fell,
}

/// What to expect of a core that went, by why it said it did (`server.stopping`, F44).
fn then(why: Option<&str>) -> Then {
    match why {
        Some("restart" | "update" | "back") => Then::ComesBack,
        Some(_) => Then::StaysAway,
        None => Then::Fell,
    }
}

/// When the core fell, to know when to leave it.
#[derive(Default)]
struct Falls(Vec<Instant>);

impl Falls {
    /// One more. Whether it is too often to start it again.
    fn again(&mut self, now: Instant) -> bool {
        self.0.retain(|at| now.duration_since(*at) < FALLS_WITHIN);
        self.0.push(now);
        self.0.len() > FALLS
    }
}

/// Joins the core that runs, or starts one and joins it, and follows it for as long as the shell runs.
pub fn join_the_core(app: AppHandle, shell: Arc<Shell>) {
    std::thread::spawn(move || {
        let mut falls = Falls::default();
        let mut next = start_or_join(&app, &shell);
        loop {
            next = match next {
                Ok(link) => {
                    let since = now_ms();
                    joined(&app, &shell, link);
                    let why = follow_the_news(&app, &shell);
                    lost(&app, &shell, why.as_deref(), since, &mut falls)
                }
                Err(trouble) => {
                    show_trouble(&app, &shell, trouble);
                    until_wanted(&app, &shell)
                }
            };
        }
    });
}

fn start_or_join(app: &AppHandle, shell: &Shell) -> Result<Url, Trouble> {
    *lock(&shell.joining.wanted) = false;
    reach(&shell.core, crate::ui_folder(app), &shell.joining.started, &|text| say(app, shell, json!({ "text": text })))
}

fn lost(app: &AppHandle, shell: &Shell, why: Option<&str>, since: i64, falls: &mut Falls) -> Result<Url, Trouble> {
    if shell.joining.exchanging.swap(false, Ordering::SeqCst) {
        return start_or_join(app, shell);
    }
    match then(why) {
        Then::ComesBack => comes_back(&shell.core, COMES_BACK_WITHIN).ok_or_else(|| Trouble::of(&shell.core, since, "Demido was starting again, and has not come back.".into())),
        Then::StaysAway => until_wanted(app, shell),
        Then::Fell => {
            if let Some(link) = comes_back(&shell.core, STARTED_BY_OTHERS_WITHIN) {
                return Ok(link);
            }
            if falls.again(Instant::now()) {
                let why = Trouble::of(&shell.core, since, "It did not say why.".into());
                return Err(Trouble { why: format!("Demido ended by itself again and again, so it is not started again until you say so. {}", why.why), ..why });
            }
            start_or_join(app, shell)
        }
    }
}

/// Waits until the person wants a core, or somebody else has started one.
fn until_wanted(app: &AppHandle, shell: &Shell) -> Result<Url, Trouble> {
    let joining = &shell.joining;
    joining.down.store(true, Ordering::SeqCst);
    let found = loop {
        let (mut wanted, _) = joining.asked.wait_timeout_while(lock(&joining.wanted), LOOK_EVERY, |wanted| !*wanted).unwrap_or_else(|e| e.into_inner());
        if std::mem::take(&mut *wanted) {
            break None;
        }
        drop(wanted);
        // While an update takes the app's files away, its program is left alone.
        if !shell.installing.load(Ordering::SeqCst)
            && let Some(link) = sign_in_link(&shell.core)
        {
            break Some(link);
        }
    };
    joining.down.store(false, Ordering::SeqCst);
    found.map_or_else(|| start_or_join(app, shell), Ok)
}

/// A core answers: the window shows it, unless it does already. A page that is there goes on by itself, and loading it
/// again would lose what is typed in it.
fn joined(app: &AppHandle, shell: &Arc<Shell>, link: Url) {
    let at = host_port(&link);
    let same = lock(&shell.address).replace(at.clone()).as_ref() == Some(&at);
    if !(shell.joining.shows_core.swap(true, Ordering::SeqCst) && same)
        && let Some(w) = app.get_webview_window(MAIN)
    {
        let _ = w.navigate(link);
    }
    // The core answers: whether the app starts with the computer is its setting.
    start_with_computer(app, shell);
    keys::keep_to(app, &setting(shell, keys::SETTING), false);
    exchange_if_older(app, shell);
}

/// Asks a core older than this app to give its place to the app's own, once it answers nobody. Tried once: one that cannot
/// be exchanged is said, and works as it is.
fn exchange_if_older(app: &AppHandle, shell: &Arc<Shell>) {
    if shell.joining.exchanged.swap(true, Ordering::SeqCst) {
        return;
    }
    let (app, shell) = (app.clone(), shell.clone());
    std::thread::spawn(move || {
        let Some(now) = asked(&shell.core, &["status", "--json"]).filter(|now| now["older"] == true) else { return };
        let (old, new) = (now["version"].as_str().unwrap_or("before"), now["program_version"].as_str().unwrap_or("this one"));
        tell(&app, &format!("Demido is changing to version {new}"), &format!("Version {old} still runs. The new one takes its place as soon as nothing is being answered."));
        // The same program, replaced where it is: started again by whatever started it, the system's service manager too.
        // Another one is stopped, and the app's own started.
        let in_place = now["from_here"] == true;
        shell.joining.exchanging.store(!in_place, Ordering::SeqCst);
        let how: &[&str] = if in_place { &["restart"] } else { &["stop", "--when-idle"] };
        if let Err(why) = done(command(&shell.core).args(how)) {
            shell.joining.exchanging.store(false, Ordering::SeqCst);
            tell(&app, &format!("Demido still runs as version {old}"), &format!("It could not be exchanged for version {new}: {why}"));
        }
    });
}

/// Runs a command of the `demido` program. Why it failed, in its own words.
pub fn done(what: &mut Command) -> Result<(), String> {
    let out = what.stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("demido: ").to_string();
    Err(if said.is_empty() { out.status.to_string() } else { said })
}

pub fn tell(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Says something on the shell's own page. Kept for when that page is loaded later.
fn say(app: &AppHandle, shell: &Shell, what: Value) {
    *lock(&shell.joining.said) = what;
    say_again(app, shell);
}

/// Called when the shell's own page was loaded, too.
pub fn say_again(app: &AppHandle, shell: &Shell) {
    if shell.joining.shows_core.load(Ordering::SeqCst) {
        return;
    }
    let said = lock(&shell.joining.said).clone();
    if let Some(w) = app.get_webview_window(MAIN).filter(|_| !said.is_null()) {
        // JSON is JavaScript, and the page writes it as text.
        let _ = w.eval(format!("window.say && window.say({said})"));
    }
}

fn show_trouble(app: &AppHandle, shell: &Shell, trouble: Trouble) {
    let words = json!({ "text": trouble.why, "lines": trouble.lines, "again": true, "log": trouble.log.is_some() });
    *lock(&shell.joining.log) = trouble.log;
    if shell.joining.shows_core.swap(false, Ordering::SeqCst)
        && let Some(w) = app.get_webview_window(MAIN)
        && let Ok(own) = Url::parse(OWN_PAGE)
    {
        let _ = w.navigate(own);
    }
    say(app, shell, words);
    if !app.get_webview_window(MAIN).is_some_and(|w| w.is_visible().unwrap_or(false)) {
        tell(app, "Demido does not run", &trouble.why);
    }
}

/// One of the two addresses was gone to. A core that was stopped is started from the core's own page too (`away.tsx`).
pub fn asked_by_the_page(app: &AppHandle, shell: &Shell, what: &str) {
    match what {
        "again" => shell.joining.start_if_down(),
        "log" if !shell.joining.shows_core.load(Ordering::SeqCst) => {
            if let Some(folder) = lock(&shell.joining.log).clone().filter(|f| f.is_dir()) {
                let _ = app.opener().open_path(folder.to_string_lossy(), None::<&str>);
            }
        }
        _ => {}
    }
}

/// Follows the core's news, as `demido events --follow` prints it, for the notices, until it goes. Why it went, if it said.
fn follow_the_news(app: &AppHandle, shell: &Shell) -> Option<String> {
    let mut child: Child = command(&shell.core).args(["events", "--follow", "--until-input-closes"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    *lock(&shell.follower) = Some(child);
    let mut why = None;
    for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
        let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
        if event["kind"] == "server.stopping" {
            why = Some(event["data"]["kind"].as_str().unwrap_or("asked").to_string());
        }
        if event["kind"] == "setting.changed" && event["subject"] == crate::START_WITH_COMPUTER {
            start_with_computer(app, shell);
        }
        if event["kind"] == "setting.changed" && event["subject"] == keys::SETTING {
            keys::keep_to(app, &setting(shell, keys::SETTING), true);
        }
        notice(app, shell, &event);
    }
    if let Some(mut child) = lock(&shell.follower).take() {
        let _ = child.wait();
    }
    why
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_after_a_stop_is_what_the_core_said() {
        for why in ["restart", "update", "back"] {
            assert_eq!(then(Some(why)), Then::ComesBack);
        }
        assert_eq!((then(Some("asked")), then(Some("system"))), (Then::StaysAway, Then::StaysAway), "one that was stopped is not started against the person's will");
        assert_eq!(then(None), Then::Fell);
    }

    #[test]
    fn a_core_that_falls_again_and_again_is_left() {
        let (mut falls, start) = (Falls::default(), Instant::now());
        for n in 0..FALLS as u64 {
            assert!(!falls.again(start + Duration::from_secs(n)));
        }
        assert!(falls.again(start + Duration::from_secs(10)));
        assert!(!falls.again(start + FALLS_WITHIN + Duration::from_secs(60)), "what was long ago does not count");
    }

    /// A stand-in for the `demido` program: a script.
    #[cfg(unix)]
    fn stand_in(name: &str, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("demido-desktop-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("demido");
        std::fs::write(&program, format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n{script}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Another test that starts a program at this moment holds the file open for writing: it does not start then.
        while Command::new(&program).arg("nothing").output().is_err() {
            std::thread::sleep(Duration::from_millis(20));
        }
        program
    }

    #[cfg(unix)]
    #[test]
    fn a_core_that_ends_as_it_starts_is_noticed_at_once_with_its_reason_and_its_log() {
        let far = i64::MAX;
        let core = stand_in(
            "ends",
            &format!(
                r#"case "$1" in serve) echo x >> starts; exit 1 ;; log) echo '{{"problem":"Another program uses the address.","at":{far},"lines":["one","two"],"folder":"/logs"}}' ;; *) exit 1 ;; esac"#
            ),
        );
        let (kept, said) = (Mutex::new(None), Mutex::new(Vec::new()));
        let since = Instant::now();
        let trouble = reach(&core, None, &kept, &|text| said.lock().unwrap().push(text.to_string())).unwrap_err();
        assert!(since.elapsed() < Duration::from_secs(20), "not after the time it has to start");
        assert_eq!(trouble, Trouble { why: "Another program uses the address.".into(), lines: vec!["one".into(), "two".into()], log: Some("/logs".into()) });
        assert_eq!(*said.lock().unwrap(), ["Starting Demido…"]);
        // Tried again, another one is started: the first is gone.
        reach(&core, None, &kept, &|_| {}).unwrap_err();
        assert_eq!(std::fs::read_to_string(core.with_file_name("starts")).unwrap().lines().count(), 2);
        // What it wrote down before this start is about another time.
        let old = stand_in("old", r#"echo '{"problem":"Long ago.","at":5,"lines":[]}'"#);
        assert_eq!(Trouble::of(&old, 6, "It did not say.".into()).why, "It did not say.");
        for program in [core, old] {
            std::fs::remove_dir_all(program.parent().unwrap()).ok();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_core_that_is_still_starting_is_waited_for_and_not_started_twice() {
        // It answers from the third time on that it is asked.
        let core = stand_in("slow", r#"case "$1" in serve) echo x >> starts; sleep 5 ;; open) echo x >> asks; [ "$(wc -l < asks)" -ge 3 ] && echo "http://127.0.0.1:7341/enter?code=1" ;; esac"#);
        let kept = Mutex::new(Some(start_core(&core, None).unwrap()));
        assert_eq!(host_port(&reach(&core, None, &kept, &|_| {}).unwrap()), "127.0.0.1:7341");
        assert_eq!(std::fs::read_to_string(core.with_file_name("starts")).unwrap().lines().count(), 1);
        std::fs::remove_dir_all(core.parent().unwrap()).ok();
    }

    #[cfg(unix)]
    #[test]
    fn why_a_command_failed_is_said_in_its_own_words() {
        let core = stand_in("fails", r#"[ "$1" = stop ] && { echo "demido: It still answers." >&2; exit 1; }; exit 0"#);
        assert_eq!(done(command(&core).arg("stop")), Err("It still answers.".into()));
        assert_eq!(done(command(&core).arg("open")), Ok(()));
        std::fs::remove_dir_all(core.parent().unwrap()).ok();
    }
}
