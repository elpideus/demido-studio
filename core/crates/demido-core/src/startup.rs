//! Starting the server with the computer (DECISIONS F20; research note 52). The desktop app has its own way
//! (F19); this is for the server on its own: a computer with no desktop app, a server reached from elsewhere, or a
//! `demido serve` someone starts by hand.
//!
//! One entry, in the place each system starts things from when the person signs in: a user service of systemd on
//! Linux (the desktop's autostart where there is no systemd), a launch agent on macOS, the Run key on Windows. It
//! starts exactly the server that made it (its program by its whole path, the window it serves, its Demido folder)
//! with `serve --if-not-running`, so it never fights a server already started by hand or by the desktop app. The
//! entry is only ever changed for the Demido folder it starts: a server on a scratch folder neither takes out nor
//! overwrites the person's own.
//!
//! `DEMIDO_START_DIR` puts the entry in that folder instead of the person's own places, and asks nothing of the
//! system's service manager or registry: for tests and trials.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{Error, Result};

/// The name of macOS's launch agent (Linux's and Windows's are with their code below).
pub(crate) const LABEL: &str = "studio.demido.server";
/// Written into a unit when Demido turned lingering on for it, so that turning it off turns that off too.
const LINGERING_MARK: &str = "# Demido turned lingering on for this (loginctl enable-linger).";

/// What an entry starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start {
    /// This program, by its whole path.
    pub program: PathBuf,
    /// The window's folder, when it is not the one beside the program (a server started from the repository).
    pub ui_dir: Option<PathBuf>,
    /// Demido's folder and vault, when they are set (`DEMIDO_HOME`, `DEMIDO_VAULT`).
    pub env: Vec<(String, String)>,
    /// The name of systemd's credential that unlocks the vault's locked file (DECISIONS U42): a unit asks for it, and
    /// starts all the same when there is none.
    pub credential: Option<String>,
}

impl Start {
    /// The server this process is: `program` as it was when it started (`current_exe`), `ui_dir` as it found its window.
    pub fn of(program: &Path, ui_dir: Option<&Path>) -> Self {
        let whole = |p: &Path| plain(std::path::absolute(p).map(|a| a.canonicalize().unwrap_or(a)).unwrap_or_else(|_| p.to_path_buf()));
        let program = whole(program);
        // A window beside the program is found by the program itself (`ui::Ui::find`): not named, so an update that
        // moves both keeps them together.
        let beside: Vec<PathBuf> = program.parent().map(|d| vec![d.join("ui"), d.join("../lib/Demido Studio/ui"), d.join("../Resources/ui")]).unwrap_or_default();
        let ui_dir = ui_dir.map(whole).filter(|d| !beside.iter().any(|b| b.canonicalize().ok().map(plain).as_ref() == Some(d)));
        let env = ["DEMIDO_HOME", "DEMIDO_VAULT"]
            .iter()
            .filter_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()).map(|v| (k.to_string(), if *k == "DEMIDO_HOME" { whole(Path::new(&v)).display().to_string() } else { v })))
            .collect();
        Self { program, ui_dir, env, credential: None }
    }

    /// The same, asking systemd for the credential that unlocks this Demido's vault.
    pub fn with_credential(mut self, name: String) -> Self {
        self.credential = Some(name);
        self
    }

    /// The arguments after the program.
    pub fn args(&self) -> Vec<String> {
        let mut a = vec!["serve".to_string(), "--if-not-running".to_string()];
        if let Some(ui) = &self.ui_dir {
            a.push("--ui-dir".into());
            a.push(ui.display().to_string());
        }
        a
    }

    /// The Demido folder it starts the server of: `None` for the person's own (no `DEMIDO_HOME`).
    fn home(&self) -> Option<&str> {
        self.env.iter().find(|(k, _)| k == "DEMIDO_HOME").map(|(_, v)| v.as_str())
    }
}

/// A whole path as people write it: on Windows without the `\\?\` that `canonicalize` puts before a drive.
fn plain(p: PathBuf) -> PathBuf {
    let text = p.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    }
}

/// Where the entry is, and what it starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = StartupStatus)]
pub struct Status {
    /// There is an entry, and the system will start it.
    pub on: bool,
    /// How: "systemd" (a user service), "autostart" (the desktop's), "launchd" (a launch agent), "run-key" (Windows).
    pub how: String,
    /// Where it is: a file, or the registry key and value.
    pub place: String,
    /// The command it starts, as it is written there.
    pub starts: Option<String>,
    /// Linux: it starts when the computer starts, before anyone signs in (the user lingers).
    pub before_sign_in: bool,
    /// Something wrong with it: a program that is no longer there.
    pub problem: Option<String>,
}

// ───────── what is written, for each system ─────────

/// One argument as systemd reads `ExecStart=` and `Environment=`: in double quotes when it has to be, `%` doubled
/// (its specifiers) and, where variables are expanded (`ExecStart=`), `$` doubled.
fn systemd_word(s: &str, dollar: bool) -> String {
    let mut out = s.replace('%', "%%");
    if dollar {
        out = out.replace('$', "$$");
    }
    if out.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | ';')) {
        out = format!("\"{}\"", out.replace('\\', "\\\\").replace('"', "\\\""));
    }
    out
}

/// A user service of systemd that starts the server at sign-in, and again if it fails.
pub fn systemd_unit(s: &Start, lingering: bool) -> String {
    let mut exec = vec![systemd_word(&s.program.display().to_string(), true)];
    exec.extend(s.args().iter().map(|a| systemd_word(a, true)));
    let env: String = s.env.iter().map(|(k, v)| format!("Environment={}\n", systemd_word(&format!("{k}={v}"), false))).collect();
    let mark = if lingering { format!("{LINGERING_MARK}\n") } else { String::new() };
    // With no path, a missing credential is not an error: the server starts, and its vault waits for its passphrase.
    let credential = s.credential.as_ref().map(|c| format!("LoadCredentialEncrypted={c}\n")).unwrap_or_default();
    format!(
        "# Made by Demido Studio: \"Start the server with the computer\" (DECISIONS F20). Turned off with\n# `demido start-with-computer off`, or in Settings, it is taken out.\n{mark}[Unit]\nDescription=Demido Studio's server\nDocumentation=https://github.com/elpideus/demido-studio\n\n[Service]\nType=exec\nExecStart={}\n{env}{credential}Restart=on-failure\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
        exec.join(" ")
    )
}

/// One argument of a desktop entry's `Exec=` (the Desktop Entry Specification): in double quotes when it has to
/// be, with `"`, `` ` ``, `$` and `\` escaped inside them, and `%` doubled (its field codes).
fn desktop_word(s: &str) -> String {
    let out = s.replace('%', "%%");
    if out.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '>' | '<' | '~' | '|' | '&' | ';' | '$' | '*' | '?' | '#' | '(' | ')' | '`')) {
        let mut q = String::from("\"");
        for c in out.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                q.push('\\');
            }
            q.push(c);
        }
        q.push('"');
        return q;
    }
    out
}

/// The desktop's autostart (XDG Autostart), where there is no systemd: started with the graphical session.
pub fn desktop_entry(s: &Start) -> String {
    let mut exec: Vec<String> = Vec::new();
    if !s.env.is_empty() {
        exec.push("env".into());
        exec.extend(s.env.iter().map(|(k, v)| desktop_word(&format!("{k}={v}"))));
    }
    exec.push(desktop_word(&s.program.display().to_string()));
    exec.extend(s.args().iter().map(|a| desktop_word(a)));
    format!(
        "# Made by Demido Studio: \"Start the server with the computer\" (DECISIONS F20).\n[Desktop Entry]\nType=Application\nName=Demido Studio's server\nComment=Starts Demido's server when you sign in\nExec={}\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        exec.join(" ")
    )
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A launch agent for macOS: loaded at sign-in, started again if it fails.
pub fn launch_agent(s: &Start, logs: &Path) -> String {
    let mut args = format!("    <string>{}</string>\n", xml(&s.program.display().to_string()));
    for a in s.args() {
        args.push_str(&format!("    <string>{}</string>\n", xml(&a)));
    }
    let env = if s.env.is_empty() {
        String::new()
    } else {
        let pairs: String = s.env.iter().map(|(k, v)| format!("    <key>{}</key>\n    <string>{}</string>\n", xml(k), xml(v))).collect();
        format!("  <key>EnvironmentVariables</key>\n  <dict>\n{pairs}  </dict>\n")
    };
    let log = xml(&logs.display().to_string());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<!-- Made by Demido Studio: \"Start the server with the computer\" (DECISIONS F20). -->\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array>\n{args}  </array>\n{env}  <key>RunAtLoad</key>\n  <true/>\n  <key>KeepAlive</key>\n  <dict>\n    <key>SuccessfulExit</key>\n    <false/>\n  </dict>\n  <key>ProcessType</key>\n  <string>Background</string>\n  <key>StandardOutPath</key>\n  <string>{log}</string>\n  <key>StandardErrorPath</key>\n  <string>{log}</string>\n</dict>\n</plist>\n"
    )
}

/// One argument of a Windows command line, as programs built with Microsoft's runtime read it.
fn windows_word(s: &str) -> String {
    if !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '"') {
        return s.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in s.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// The words of a Windows command line, read as programs built with Microsoft's runtime read them (`windows_word`
/// written back).
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            return out;
        }
        let (mut word, mut quoted, mut slashes) = (String::new(), false, 0usize);
        while let Some(&c) = chars.peek() {
            match c {
                '\\' => {
                    slashes += 1;
                    chars.next();
                }
                '"' => {
                    word.push_str(&"\\".repeat(slashes / 2));
                    if slashes % 2 == 1 {
                        word.push('"');
                    } else {
                        quoted = !quoted;
                    }
                    slashes = 0;
                    chars.next();
                }
                c if c.is_whitespace() && !quoted => break,
                c => {
                    word.push_str(&"\\".repeat(slashes));
                    slashes = 0;
                    word.push(c);
                    chars.next();
                }
            }
        }
        word.push_str(&"\\".repeat(slashes));
        out.push(word);
    }
}

/// The Run key's value: the server inside a console nobody sees (`conhost.exe --headless`), since `demido.exe` is a
/// console program and would otherwise open a window at every sign-in. The Run key carries no environment: Demido's
/// folder, when one is set, goes as `--home`.
pub fn run_value(s: &Start, system_root: &str) -> String {
    let mut words = vec![windows_word(&format!("{}\\System32\\conhost.exe", system_root.trim_end_matches('\\'))), "--headless".to_string(), windows_word(&s.program.display().to_string())];
    words.extend(s.args().iter().map(|a| windows_word(a)));
    if let Some(home) = s.home() {
        words.push("--home".into());
        words.push(windows_word(home));
    }
    words.join(" ")
}

// ───────── where it goes, and turning it on and off ─────────

/// A folder standing in for the person's own places (tests, trials), or `None`.
fn stand_in() -> Option<PathBuf> {
    std::env::var_os("DEMIDO_START_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg_attr(windows, allow(dead_code))]
fn home_dir() -> Result<PathBuf> {
    directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()).ok_or_else(|| Error::Other("Your home folder could not be found.".into()))
}

/// Linux: whether systemd runs this computer (its own test, `sd_booted`).
#[cfg(target_os = "linux")]
fn systemd_runs() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// Linux: the folder of the person's own configuration (`$XDG_CONFIG_HOME`, else `~/.config`).
#[cfg(target_os = "linux")]
fn config_dir() -> Result<PathBuf> {
    if let Some(dir) = stand_in() {
        return Ok(dir);
    }
    match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(home_dir()?.join(".config")),
    }
}

/// Linux: the user lingers (its services start when the computer starts).
#[cfg(target_os = "linux")]
fn lingering() -> bool {
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default();
    !user.is_empty() && Path::new("/var/lib/systemd/linger").join(user).exists()
}

/// Asks the system's own tool, and says what went wrong in its words. Not with a stand-in folder.
#[cfg(target_os = "linux")]
fn run_tool(program: &str, args: &[&str]) -> Result<()> {
    if stand_in().is_some() {
        return Ok(());
    }
    let out = std::process::Command::new(program).args(args).output().map_err(|e| Error::Other(format!("{program} could not be run: {e}")))?;
    if out.status.success() { Ok(()) } else { Err(Error::Other(format!("{program} {} said: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))) }
}

/// The words of a command line as a unit or a desktop entry writes it: in double quotes with backslashes, or bare.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = String::new();
        if c == '"' {
            chars.next();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => word.extend(chars.next()),
                    '"' => break,
                    _ => word.push(c),
                }
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
        }
        out.push(word.replace("%%", "%").replace("$$", "$"));
    }
    out
}

/// The Demido folder a unit or a desktop entry starts the server of: `None` for the person's own.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn read_home(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("DEMIDO_HOME="))?;
    let line = line.strip_prefix("Environment=").or_else(|| line.strip_prefix("Exec=")).unwrap_or(line);
    words(line).into_iter().find_map(|w| w.strip_prefix("DEMIDO_HOME=").map(str::to_string))
}

/// The entry, as it is now.
pub fn status() -> Status {
    imp::status()
}

/// Writes the entry for `s` (or writes it again, so that it starts this program), and has the system start it at
/// sign-in. `before_sign_in` (Linux): at the computer's start, before anyone signs in; `None` keeps what the entry
/// there says.
pub fn turn_on(s: &Start, before_sign_in: Option<bool>) -> Result<Status> {
    let now = imp::status();
    if let Some(theirs) = imp::existing_home()
        && theirs != s.home().map(str::to_string)
    {
        let whose = theirs.map_or("your own Demido folder".to_string(), |h| format!("the Demido folder {h}"));
        return Err(Error::Invalid(format!("The server of {whose} starts with the computer already ({}). Turn that off first.", now.place)));
    }
    let before_sign_in = before_sign_in.unwrap_or_else(imp::marked_lingering);
    imp::turn_on(s, before_sign_in)?;
    Ok(imp::status())
}

/// Takes the entry out, when it starts the server of `s`'s Demido folder; another's is left as it is.
pub fn turn_off(s: &Start) -> Result<Status> {
    if imp::existing_home().is_some_and(|theirs| theirs != s.home().map(str::to_string)) {
        return Ok(imp::status());
    }
    imp::turn_off()?;
    Ok(imp::status())
}

/// Brings the entry in line with the setting, as a server starts: on, it is written again for this program (which
/// may have moved, or been updated); off, one this Demido folder made is taken out.
pub fn keep_to(s: &Start, wanted: bool) -> Result<Status> {
    let mine = imp::existing_home().map(|theirs| theirs == s.home().map(str::to_string));
    match (wanted, mine) {
        (true, Some(false)) => Ok(imp::status()),
        (true, _) => {
            let lingering = imp::marked_lingering();
            imp::turn_on(s, lingering)?;
            Ok(imp::status())
        }
        (false, Some(true)) => {
            imp::turn_off()?;
            Ok(imp::status())
        }
        (false, _) => Ok(imp::status()),
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    const UNIT: &str = "demido.service";
    const AUTOSTART: &str = "demido-server.desktop";

    fn unit_path() -> Result<PathBuf> {
        Ok(config_dir()?.join("systemd/user").join(UNIT))
    }
    fn wanted_link() -> Result<PathBuf> {
        Ok(config_dir()?.join("systemd/user/default.target.wants").join(UNIT))
    }
    fn autostart_path() -> Result<PathBuf> {
        Ok(config_dir()?.join("autostart").join(AUTOSTART))
    }

    /// The file there is, by how it is started.
    fn written() -> Option<(&'static str, PathBuf, String)> {
        if let Ok(p) = unit_path()
            && let Ok(text) = std::fs::read_to_string(&p)
        {
            return Some(("systemd", p, text));
        }
        if let Ok(p) = autostart_path()
            && let Ok(text) = std::fs::read_to_string(&p)
        {
            return Some(("autostart", p, text));
        }
        None
    }

    pub(super) fn existing_home() -> Option<Option<String>> {
        written().map(|(_, _, text)| read_home(&text))
    }

    pub(super) fn marked_lingering() -> bool {
        written().is_some_and(|(_, _, text)| text.contains(LINGERING_MARK))
    }

    pub(super) fn status() -> Status {
        let Some((how, place, text)) = written() else {
            let (how, place) = if systemd_runs() { ("systemd", unit_path()) } else { ("autostart", autostart_path()) };
            return Status { how: how.into(), place: place.map(|p| p.display().to_string()).unwrap_or_default(), ..Status::default() };
        };
        let starts = text.lines().find_map(|l| l.strip_prefix("ExecStart=").or_else(|| l.strip_prefix("Exec="))).map(str::to_string);
        let on = how != "systemd" || wanted_link().is_ok_and(|l| l.symlink_metadata().is_ok());
        // The program: the first word that is not `env` or one of its `KEY=value`s.
        let program = starts.as_deref().and_then(|s| words(s).into_iter().find(|w| w != "env" && !(w.contains('=') && !w.starts_with('/'))));
        let problem = program.filter(|p| !Path::new(p).is_file()).map(|p| format!("It starts {p}, which is not there any more. Turn it on again from the Demido you use."));
        Status { on, how: how.into(), place: place.display().to_string(), starts, before_sign_in: how == "systemd" && lingering(), problem }
    }

    pub(super) fn turn_on(s: &Start, before_sign_in: bool) -> Result<()> {
        if systemd_runs() {
            let unit = unit_path()?;
            let wants = wanted_link()?;
            std::fs::create_dir_all(wants.parent().unwrap_or(Path::new(".")))?;
            if before_sign_in && !lingering() {
                run_tool("loginctl", &["enable-linger"])?;
            }
            crate::files::write(&unit, systemd_unit(s, before_sign_in))?;
            // What `systemctl --user enable` makes for `WantedBy=default.target`.
            if wants.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(format!("../{UNIT}"), &wants)?;
            }
            // So that `systemctl --user status demido` knows it before the next sign-in. Not started now: a server runs.
            let _ = run_tool("systemctl", &["--user", "daemon-reload"]);
        } else {
            let file = autostart_path()?;
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
            crate::files::write(&file, desktop_entry(s))?;
        }
        Ok(())
    }

    pub(super) fn turn_off() -> Result<()> {
        let lingered = marked_lingering();
        for p in [wanted_link()?, unit_path()?, autostart_path()?] {
            match std::fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        if systemd_runs() {
            let _ = run_tool("systemctl", &["--user", "daemon-reload"]);
        }
        if lingered && lingering() {
            run_tool("loginctl", &["disable-linger"])?;
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    fn agent_path() -> Result<PathBuf> {
        Ok(match stand_in() {
            Some(dir) => dir.join("LaunchAgents"),
            None => home_dir()?.join("Library/LaunchAgents"),
        }
        .join(format!("{LABEL}.plist")))
    }

    pub(super) fn existing_home() -> Option<Option<String>> {
        let text = std::fs::read_to_string(agent_path().ok()?).ok()?;
        Some(text.find("<key>DEMIDO_HOME</key>").and_then(|at| {
            let rest = &text[at..];
            let start = rest.find("<string>")? + "<string>".len();
            let end = rest[start..].find("</string>")?;
            Some(rest[start..start + end].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&"))
        }))
    }

    pub(super) fn marked_lingering() -> bool {
        false
    }

    pub(super) fn status() -> Status {
        let place = agent_path().map(|p| p.display().to_string()).unwrap_or_default();
        let Ok(text) = std::fs::read_to_string(&place) else {
            return Status { how: "launchd".into(), place, ..Status::default() };
        };
        // ProgramArguments' strings: the program first.
        let unescape = |w: &str| w.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
        let arguments: Vec<String> = text
            .split("<key>ProgramArguments</key>")
            .nth(1)
            .and_then(|rest| rest.split("</array>").next())
            .map(|array| array.split("<string>").skip(1).map(|w| unescape(w.split("</string>").next().unwrap_or_default())).collect())
            .unwrap_or_default();
        let program = arguments.first().cloned();
        let starts = (!arguments.is_empty()).then(|| arguments.join(" "));
        let problem = program.filter(|p| !Path::new(p).is_file()).map(|p| format!("It starts {p}, which is not there any more. Turn it on again from the Demido you use."));
        Status { on: true, how: "launchd".into(), place, starts, before_sign_in: false, problem }
    }

    pub(super) fn turn_on(s: &Start, _before_sign_in: bool) -> Result<()> {
        let path = agent_path()?;
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        let logs = match stand_in() {
            Some(dir) => dir.join("server.log"),
            None => home_dir()?.join("Library/Logs/Demido Studio/server.log"),
        };
        if let Some(dir) = logs.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Loaded by launchd at the next sign-in; not started now: a server runs.
        crate::files::write(&path, launch_agent(s, &logs))?;
        Ok(())
    }

    pub(super) fn turn_off() -> Result<()> {
        match std::fs::remove_file(agent_path()?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE: &str = "Demido Studio server";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn system_root() -> String {
        std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
    }

    /// The value as it is now, from the registry (or the stand-in folder's file).
    fn value() -> Option<String> {
        if let Some(dir) = stand_in() {
            return std::fs::read_to_string(dir.join("run-key.txt")).ok();
        }
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
        let (key, name) = (wide(KEY), wide(RUN_VALUE));
        let mut size: u32 = 0;
        // SAFETY: the names are NUL-terminated, the size is read first and the buffer made that large.
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
                return None;
            }
            let mut buffer = vec![0u16; size as usize / 2 + 1];
            if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size) != 0 {
                return None;
            }
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..len]))
        }
    }

    pub(super) fn existing_home() -> Option<Option<String>> {
        let words = windows_words(&value()?);
        Some(words.iter().position(|w| w == "--home").and_then(|at| words.get(at + 1)).cloned())
    }

    pub(super) fn marked_lingering() -> bool {
        false
    }

    pub(super) fn status() -> Status {
        let place = match stand_in() {
            Some(dir) => dir.join("run-key.txt").display().to_string(),
            None => format!(r"HKEY_CURRENT_USER\{KEY}, “{RUN_VALUE}”"),
        };
        let starts = value();
        // conhost.exe, --headless, then the program.
        let program = starts.as_deref().and_then(|v| windows_words(v).into_iter().nth(2));
        let problem = program.filter(|p| !Path::new(p).is_file()).map(|p| format!("It starts {p}, which is not there any more. Turn it on again from the Demido you use."));
        Status { on: starts.is_some(), how: "run-key".into(), place, starts, before_sign_in: false, problem }
    }

    pub(super) fn turn_on(s: &Start, _before_sign_in: bool) -> Result<()> {
        let line = run_value(s, &system_root());
        if let Some(dir) = stand_in() {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("run-key.txt"), line)?;
            return Ok(());
        }
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
        let (key, name, data) = (wide(KEY), wide(RUN_VALUE), wide(&line));
        // SAFETY: NUL-terminated names; the data's length in bytes, its NUL included.
        let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
        if done != 0 {
            return Err(Error::Other(format!("The Run key could not be written (Windows error {done}).")));
        }
        Ok(())
    }

    pub(super) fn turn_off() -> Result<()> {
        if let Some(dir) = stand_in() {
            let _ = std::fs::remove_file(dir.join("run-key.txt"));
            return Ok(());
        }
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};
        let (key, name) = (wide(KEY), wide(RUN_VALUE));
        // SAFETY: NUL-terminated names.
        let done = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        // 2: there was none.
        if done != 0 && done != 2 {
            return Err(Error::Other(format!("The Run key could not be changed (Windows error {done}).")));
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    use super::*;
    pub(super) fn existing_home() -> Option<Option<String>> {
        None
    }
    pub(super) fn marked_lingering() -> bool {
        false
    }
    pub(super) fn status() -> Status {
        Status { problem: Some("Starting with the computer is not built for this system.".into()), ..Status::default() }
    }
    pub(super) fn turn_on(_: &Start, _: bool) -> Result<()> {
        Err(Error::Invalid("Starting with the computer is not built for this system.".into()))
    }
    pub(super) fn turn_off() -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(program: &str, ui: Option<&str>, home: Option<&str>) -> Start {
        Start {
            program: program.into(),
            ui_dir: ui.map(PathBuf::from),
            env: home.map(|h| vec![("DEMIDO_HOME".to_string(), h.to_string()), ("DEMIDO_VAULT".to_string(), "file".to_string())]).unwrap_or_default(),
            credential: None,
        }
    }

    #[test]
    fn a_unit_quotes_what_systemd_would_read_otherwise() {
        let s = start("/mnt/Storage/Development/Demido Studio/core/target/debug/demido", Some("/mnt/Storage/Development/Demido Studio/apps/web/dist"), Some("/tmp/a 100% home"));
        let unit = systemd_unit(&s, false);
        assert!(
            unit.contains("ExecStart=\"/mnt/Storage/Development/Demido Studio/core/target/debug/demido\" serve --if-not-running --ui-dir \"/mnt/Storage/Development/Demido Studio/apps/web/dist\"\n"),
            "{unit}"
        );
        assert!(unit.contains("Environment=\"DEMIDO_HOME=/tmp/a 100%% home\"\nEnvironment=DEMIDO_VAULT=file\n"), "{unit}");
        assert!(unit.contains("WantedBy=default.target") && unit.contains("Restart=on-failure") && !unit.contains(LINGERING_MARK));
        assert!(systemd_unit(&s, true).contains(LINGERING_MARK));
        // The vault's credential (U42), asked for by its name only: missing, it stops nothing.
        assert!(!unit.contains("LoadCredential"));
        assert!(systemd_unit(&s.clone().with_credential("demido-vault-1a2b3c4d".into()), false).contains("Environment=DEMIDO_VAULT=file\nLoadCredentialEncrypted=demido-vault-1a2b3c4d\nRestart="));
        assert_eq!(systemd_word("$HOME/a", true), "$$HOME/a");
        assert_eq!(read_home(&unit).as_deref(), Some("/tmp/a 100% home"));
        assert_eq!(read_home(&systemd_unit(&start("/usr/bin/demido", None, None), false)), None);
    }

    #[test]
    fn a_desktop_entry_quotes_as_its_specification_says() {
        let entry = desktop_entry(&start("/opt/Demido Studio/demido", None, Some("/home/a/$odd")));
        assert!(entry.contains("Exec=env \"DEMIDO_HOME=/home/a/\\$odd\" DEMIDO_VAULT=file \"/opt/Demido Studio/demido\" serve --if-not-running\n"), "{entry}");
        assert_eq!(read_home(&entry).as_deref(), Some("/home/a/$odd"));
        assert_eq!(words("env \"DEMIDO_HOME=/a b\" \"/opt/x y/demido\" serve"), ["env", "DEMIDO_HOME=/a b", "/opt/x y/demido", "serve"]);
    }

    #[test]
    fn a_launch_agent_is_a_property_list_with_its_words_escaped() {
        let agent = launch_agent(
            &start("/Applications/Demido Studio.app/Contents/MacOS/demido", Some("/Users/a/R&D/dist"), Some("/Users/a/demido")),
            Path::new("/Users/a/Library/Logs/Demido Studio/server.log"),
        );
        assert!(agent.contains("<string>/Applications/Demido Studio.app/Contents/MacOS/demido</string>\n    <string>serve</string>\n    <string>--if-not-running</string>\n    <string>--ui-dir</string>\n    <string>/Users/a/R&amp;D/dist</string>"), "{agent}");
        assert!(agent.contains("<key>DEMIDO_HOME</key>\n    <string>/Users/a/demido</string>") && agent.contains("<key>RunAtLoad</key>\n  <true/>"));
    }

    #[test]
    fn the_run_key_starts_the_server_in_a_console_nobody_sees() {
        let s = start(r"C:\Program Files\Demido Studio\demido.exe", Some(r"C:\my work\dist\"), None);
        // A trailing backslash inside quotes is doubled, or it would end them; a word with no space needs none.
        assert_eq!(run_value(&s, r"C:\Windows"), r#"C:\Windows\System32\conhost.exe --headless "C:\Program Files\Demido Studio\demido.exe" serve --if-not-running --ui-dir "C:\my work\dist\\""#);
        assert_eq!(windows_word(r"C:\work\dist\"), r"C:\work\dist\");
        // Read back as it was written, Demido's folder with it.
        let with_home = start(r"C:\Program Files\Demido Studio\demido.exe", Some(r"C:\my work\dist\"), Some(r"C:\Users\a\a home"));
        let words = windows_words(&run_value(&with_home, r"C:\Windows"));
        assert_eq!(
            words,
            [
                r"C:\Windows\System32\conhost.exe",
                "--headless",
                r"C:\Program Files\Demido Studio\demido.exe",
                "serve",
                "--if-not-running",
                "--ui-dir",
                r"C:\my work\dist\",
                "--home",
                r"C:\Users\a\a home"
            ]
        );
        assert_eq!(windows_words(r#"a\\\"b "c d""#), [r#"a\"b"#, "c d"]);
        assert_eq!(windows_word(r#"a "b""#), r#""a \"b\"""#);
    }

    #[test]
    fn a_window_beside_the_program_is_not_named_and_one_elsewhere_is() {
        let dir = std::env::temp_dir().join(format!("demido-start-beside-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
        std::fs::write(dir.join("demido"), "").unwrap();
        assert_eq!(Start::of(&dir.join("demido"), Some(&dir.join("ui"))).ui_dir, None);
        assert_eq!(Start::of(&dir.join("demido"), Some(&dir.join("elsewhere"))).ui_dir, Some(plain(dir.join("elsewhere").canonicalize().unwrap())));
        assert_eq!(plain(PathBuf::from(r"\\?\C:\a")), PathBuf::from(r"C:\a"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\server\a")), PathBuf::from(r"\\?\UNC\server\a"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
