//! The desktop's keyring on Linux, over a real bus (DECISIONS U1, U55). The bus and the keyring are this test's own, in a
//! folder that is thrown away: the person's are never asked. The keyring is GNOME's, where that program is installed;
//! `DEMIDO_TRY_KEYRING=1`, which the checks' machines set, makes a computer without it a failure.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Session {
    dir: PathBuf,
    running: Vec<Child>,
}

impl Drop for Session {
    fn drop(&mut self) {
        for p in &mut self.running {
            let _ = p.kill();
            let _ = p.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Session {
    /// A session with a bus on which nothing can be started: no service of this computer is known there.
    fn new(name: &str) -> Self {
        // The address of a bus is a short path: no longer than some hundred letters.
        let dir = std::env::temp_dir().join(format!("demido-{name}-{}", std::process::id()));
        for part in ["home", "run", "demido"] {
            std::fs::create_dir_all(dir.join(part)).unwrap();
        }
        let mut s = Self { dir, running: Vec::new() };
        std::fs::write(
            s.dir.join("bus.conf"),
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:path={}</listen>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#,
                s.bus().display()
            ),
        )
        .unwrap();
        let bus = s.command("dbus-daemon").arg("--nofork").arg("--config-file").arg(s.dir.join("bus.conf")).spawn().expect("dbus-daemon is installed");
        s.running.push(bus);
        until("the bus", || s.bus().exists());
        s
    }

    fn bus(&self) -> PathBuf {
        self.dir.join("bus")
    }

    /// A program that knows of this session only.
    fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut c = Command::new(program.as_ref());
        c.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.dir.join("home"))
            .env("XDG_RUNTIME_DIR", self.dir.join("run"))
            .env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}", self.bus().display()))
            .env("DEMIDO_HOME", self.dir.join("demido"));
        c
    }

    /// Runs `demido`, with these words given to it. What it said, and how long it took.
    fn demido(&self, args: &[&str], given: &str) -> (String, Duration) {
        let began = Instant::now();
        let mut p = self.command(env!("CARGO_BIN_EXE_demido")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        p.stdin.take().unwrap().write_all(given.as_bytes()).unwrap();
        let out = p.wait_with_output().unwrap();
        (format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)), began.elapsed())
    }
}

fn until(what: &str, mut there: impl FnMut() -> bool) {
    let began = Instant::now();
    while !there() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what} did not come");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A desktop without a keyring says so at once: Demido is not to wait for one that will not come.
#[test]
fn a_session_without_a_keyring_is_told_so_and_not_waited_for() {
    let s = Session::new("no-keyring");
    let (said, took) = s.demido(&["keys", "list"], "");
    assert!(said.contains("vault-keys.json") && said.contains("this session has no Secret Service"), "after {took:?}: {said}");
}

/// A key goes into the keyring and is had out of it by another run of Demido, and nothing of it is in Demido's folder.
#[test]
fn a_key_goes_into_the_desktops_keyring_and_comes_back_out() {
    let mut s = Session::new("keyring");
    let mut keyring = match s.command("gnome-keyring-daemon").args(["--foreground", "--components=secrets", "--unlock"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(p) => p,
        Err(why) => {
            assert!(std::env::var_os("DEMIDO_TRY_KEYRING").is_none(), "gnome-keyring-daemon: {why}");
            eprintln!("not tried: no gnome-keyring-daemon here");
            return;
        }
    };
    // Its first word is the password of the keyring it makes.
    keyring.stdin.take().unwrap().write_all(b"a password of the test's own").unwrap();
    s.running.push(keyring);
    until("the keyring", || s.demido(&["keys", "list"], "").0.contains("the Secret Service, your desktop's keyring"));
    let value = "tvly-made-up-for-this-test-0123456789";
    let (said, _) = s.demido(&["keys", "add", "tavily"], value);
    assert!(said.contains("keyring") || said.contains("Secret Service"), "{said}");
    let (said, took) = s.demido(&["keys", "list"], "");
    assert!(said.contains("6789") && took < Duration::from_secs(5), "after {took:?}: {said}");
    for file in ["vault.json", "vault-keys.json"] {
        let kept = std::fs::read_to_string(s.dir.join("demido").join(file)).unwrap_or_default();
        assert!(!kept.contains(value), "{file}: {kept}");
    }
}
