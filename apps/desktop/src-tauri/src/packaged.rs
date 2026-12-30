//! An update of the app where it was installed as a `.deb` or an `.rpm` (DECISIONS F54). Its files belong to the system, so
//! an administrator gives leave for it: `pkexec` shows the desktop's own question for the password, once, and runs the
//! installed Demido (`demido install-update`), which checks the package again and has the system's package manager take it.
//!
//! Tauri's updater has a way of its own, which this replaces. It runs `rpm -U`, which rpm 6 (Fedora since 43) refuses for a
//! package without a signature of rpm's own kind, so that no Demido there could ever be updated; `dpkg -i`, which leaves a
//! package half installed when a new version needs something more; and it asks for the password a second and a third time,
//! in other windows, when a person has said no.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;

use tauri::utils::config::BundleType;

/// Where the package puts the core.
const CORE: &str = "/usr/bin/demido";
const RELEASES: &str = "https://github.com/elpideus/demido-studio/releases";

/// What this app was installed as, when that is a package of the system's.
pub fn kind() -> Option<&'static str> {
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::Deb) => Some("deb"),
        Some(BundleType::Rpm) => Some("rpm"),
        _ => None,
    }
}

/// Why it was not installed, and whether Demido was stopped for it.
#[derive(Debug, PartialEq)]
pub struct NotInstalled {
    pub why: String,
    pub stopped: bool,
}

/// Asks for leave and installs. `stop` stops Demido, once the password was given and the package is found good.
pub fn install(kind: &str, version: &str, signature: &str, package: &[u8], stop: impl FnOnce() -> Result<(), String>) -> Result<(), NotInstalled> {
    through(Path::new("pkexec"), kind, version, signature, package, stop)
}

fn through(pkexec: &Path, kind: &str, version: &str, signature: &str, package: &[u8], stop: impl FnOnce() -> Result<(), String>) -> Result<(), NotInstalled> {
    let not = |why: String, stopped| NotInstalled { why, stopped };
    let mut asked = crate::command(pkexec)
        .args([CORE, "install-update"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| not(if e.kind() == std::io::ErrorKind::NotFound { by_hand() } else { format!("The administrator's password could not be asked for: {e}.") }, false))?;
    let (mut to, from) = (asked.stdin.take().expect("piped"), asked.stdout.take().expect("piped"));
    let given = serde_json::json!({ "version": version, "signature": signature, "kind": kind, "bytes": package.len() });
    // Ends early when the password is not given: how it ended says why.
    let _ = writeln!(to, "{given}").and_then(|()| to.write_all(package)).and_then(|()| to.flush());
    let mut word = String::new();
    let _ = BufReader::new(from).read_line(&mut word);
    let mut stopped = false;
    if word.trim() == "ready" {
        if let Err(why) = stop() {
            // Told nothing more, it ends and installs nothing.
            drop(to);
            let _ = asked.wait();
            return Err(not(format!("Demido could not be stopped for it: {why}"), false));
        }
        stopped = true;
        let _ = to.write_all(b"go\n").and_then(|()| to.flush());
    }
    drop(to);
    let ended = asked.wait_with_output().map_err(|e| not(e.to_string(), stopped))?;
    match ended.status.code() {
        Some(0) => Ok(()),
        // pkexec's own two: the person closed the question; there is nothing that asks, or it was not allowed.
        Some(126) if !stopped => Err(not("The administrator's password was not given.".into(), stopped)),
        Some(127) if !stopped => Err(not(by_hand(), stopped)),
        _ => {
            let said = String::from_utf8_lossy(&ended.stderr).trim().trim_start_matches("demido: ").to_string();
            Err(not(if said.is_empty() { format!("It ended early ({}).", ended.status) } else { said }, stopped))
        }
    }
}

/// For a desktop where nothing asks for the password, and a person who may not give it.
fn by_hand() -> String {
    format!("This needs an administrator's leave, and this desktop did not ask for it or did not get it. The package is at {RELEASES}: install it as you did the first time.")
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;

    /// Stands in for pkexec and what it runs.
    fn stand_in(name: &str, script: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("demido-packaged-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("pkexec");
        std::fs::write(&file, format!("#!/bin/sh\ncd '{}'\n{script}\n", folder.display())).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    fn ask(name: &str, script: &str, stops: Result<(), String>) -> (Result<(), NotInstalled>, bool, PathBuf) {
        let file = stand_in(name, script);
        let was_stopped = Cell::new(false);
        let done = through(&file, "rpm", "0.2.0", "c2ln", &[7; 200_000], || {
            was_stopped.set(true);
            stops
        });
        (done, was_stopped.get(), file.parent().unwrap().to_path_buf())
    }

    #[test]
    fn demido_is_stopped_once_the_password_was_given_and_the_package_goes_whole() {
        let (done, stopped, at) = ask("good", "echo \"$1 $2\" > asked; read -r line; echo \"$line\" > given; head -c 200000 | wc -c > came; echo ready; read -r word; echo \"$word\" > word", Ok(()));
        assert_eq!((done, stopped), (Ok(()), true));
        let read = |name: &str| std::fs::read_to_string(at.join(name)).unwrap().trim().to_string();
        assert_eq!((read("asked").as_str(), read("came").as_str(), read("word").as_str()), ("/usr/bin/demido install-update", "200000", "go"));
        let given: serde_json::Value = serde_json::from_str(&read("given")).unwrap();
        assert_eq!(given, serde_json::json!({ "version": "0.2.0", "signature": "c2ln", "kind": "rpm", "bytes": 200_000 }));
        std::fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn who_says_no_is_asked_once_and_demido_goes_on() {
        for (name, code, words) in [("no", 126, "was not given"), ("nobody", 127, "releases")] {
            let (done, stopped, at) = ask(name, &format!("echo x >> times; exit {code}"), Ok(()));
            assert!(done.is_err_and(|e| e.why.contains(words) && !e.stopped));
            assert!(!stopped);
            assert_eq!(std::fs::read_to_string(at.join("times")).unwrap(), "x\n");
            std::fs::remove_dir_all(at).unwrap();
        }
    }

    #[test]
    fn what_goes_wrong_is_said_and_whether_demido_has_to_be_started_again() {
        // Refused before Demido was stopped; refused by the package manager after; and Demido that does not stop.
        let (done, stopped, a) = ask("refused", "cat > /dev/null & echo 'demido: The signature does not match.' >&2; exit 1", Ok(()));
        assert_eq!((done, stopped), (Err(NotInstalled { why: "The signature does not match.".into(), stopped: false }), false));
        let (done, _, b) = ask("late", "read -r l; head -c 200000 > /dev/null; echo ready; read -r w; echo 'demido: no room' >&2; exit 1", Ok(()));
        assert_eq!(done, Err(NotInstalled { why: "no room".into(), stopped: true }));
        let (done, _, c) = ask("goes-on", "read -r l; head -c 200000 > /dev/null; echo ready; read -r w; echo \"[$w]\" > word", Err("it hangs".into()));
        assert!(done.is_err_and(|e| e.why.contains("it hangs") && !e.stopped));
        assert_eq!(std::fs::read_to_string(c.join("word")).unwrap(), "[]\n", "it is not told to go on");
        for at in [a, b, c] {
            std::fs::remove_dir_all(at).unwrap();
        }
    }
}
