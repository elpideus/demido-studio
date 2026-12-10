//! `demido start-with-computer` (DECISIONS F20): the entry that starts the server when the person signs in, put in a
//! stand-in folder (`DEMIDO_START_DIR`), so that nothing of the person's own is touched; on every system, as each
//! system keeps it (a unit of systemd or the desktop's autostart on Linux, a launch agent on macOS, the Run key's
//! line on Windows). With `DEMIDO_TRY_START_WITH_COMPUTER=1`, which only the checks' machines set (they are thrown
//! away after), in the system's own place too: the registry on Windows, `~/Library/LaunchAgents` on macOS.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn demido(home: &Path, places: Option<&Path>, args: &[&str]) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_demido"));
    c.args(args).env("DEMIDO_HOME", home).env("DEMIDO_VAULT", "file").env_remove("DEMIDO_START_DIR");
    if let Some(places) = places {
        c.env("DEMIDO_START_DIR", places);
    }
    let out = c.output().expect("demido runs");
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

fn status(home: &Path, places: Option<&Path>) -> Value {
    let (ok, said) = demido(home, places, &["start-with-computer", "--json"]);
    assert!(ok, "{said}");
    serde_json::from_str(&said).unwrap_or_else(|e| panic!("{e}: {said}"))
}

fn setting(home: &Path) -> String {
    demido(home, None, &["settings", "get", "server.startWithComputer", "--json"]).1.trim().to_string()
}

fn on_and_off(places: Option<&Path>) {
    let scratch = Scratch(std::env::temp_dir().join(format!("demido-start-with-computer-{}-{}", std::process::id(), places.is_some())));
    let home = scratch.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let before = status(&home, places);
    assert_eq!(before["on"], false, "{before}");

    let (ok, said) = demido(&home, places, &["start-with-computer", "on"]);
    assert!(ok, "{said}");
    assert!(said.contains("The server starts with the computer"), "{said}");
    let now = status(&home, places);
    assert_eq!(now["on"], true, "{now}");
    assert!(now["starts"].as_str().unwrap().contains("serve --if-not-running"), "{now}");
    assert!(now["problem"].is_null(), "the program it starts is there: {now}");
    assert_eq!(setting(&home), "true");
    // What is written names this Demido folder (on Windows, the line the Run key holds, with `--home`).
    let place = PathBuf::from(now["place"].as_str().unwrap());
    let folder = home.canonicalize().unwrap().display().to_string();
    let folder = folder.strip_prefix(r"\\?\").unwrap_or(&folder).to_string();
    let written = if place.is_file() { std::fs::read_to_string(&place).unwrap() } else { now["starts"].as_str().unwrap().to_string() };
    assert!(written.contains(&folder), "{folder} in {written}");

    // A Demido of another folder neither writes over it nor takes it out.
    let other = scratch.0.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let (ok, said) = demido(&other, places, &["start-with-computer", "on"]);
    assert!(!ok && said.contains("starts with the computer already"), "{said}");
    assert!(demido(&other, places, &["start-with-computer", "off"]).0);
    assert_eq!(status(&home, places)["on"], true, "left as it was");

    let (ok, said) = demido(&home, places, &["start-with-computer", "off"]);
    assert!(ok, "{said}");
    assert_eq!(status(&home, places)["on"], false);
    assert!(!place.exists() || now["how"] == "run-key", "taken out: {}", place.display());
    assert_eq!(setting(&home), "false");
}

#[test]
fn the_server_is_put_among_what_starts_at_sign_in_and_taken_out_again() {
    let scratch = Scratch(std::env::temp_dir().join(format!("demido-start-places-{}", std::process::id())));
    on_and_off(Some(&scratch.0));
}

#[test]
fn serve_if_not_running_ends_quietly_when_a_server_answers() {
    let scratch = Scratch(std::env::temp_dir().join(format!("demido-start-serve-{}", std::process::id())));
    let home = scratch.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    // A server of this folder is said to run: the file a server writes, pointing at a listener of the test's own.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            use std::io::{Read, Write};
            let mut stream = stream;
            // The whole request, before answering: a socket closed with some of it unread is reset, not ended.
            let mut seen = Vec::new();
            let mut buffer = [0u8; 2048];
            while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => seen.extend_from_slice(&buffer[..n]),
                }
            }
            let body = format!("{{\"status\":\"ok\",\"version\":\"{}\",\"uptime_s\":1}}", env!("CARGO_PKG_VERSION"));
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    std::fs::write(home.join("running.json"), format!("{{\"address\":\"{address}\",\"pid\":{},\"started_at\":0,\"version\":\"x\"}}", std::process::id())).unwrap();
    std::fs::write(home.join("key"), "a-key-of-the-test").unwrap();
    let running = demido(&home, None, &["status"]);
    assert!(running.1.contains("is running"), "{}", running.1);
    // On the stand-in's own address: were the server not found, listening there fails at once, so the test never
    // starts a server of its own, nor reaches for anyone else's port.
    let here = address.to_string();
    let (ok, said) = demido(&home, None, &["serve", "--if-not-running", "--listen", &here]);
    assert!(ok && said.contains("nothing to start"), "{said}");
    let (ok, said) = demido(&home, None, &["serve", "--listen", &here]);
    assert!(!ok && said.contains("already running"), "{said}");
}

/// In the system's own place, on the checks' machines only.
#[test]
fn on_the_checks_machine_in_the_systems_own_place() {
    if std::env::var("DEMIDO_TRY_START_WITH_COMPUTER").as_deref() != Ok("1") {
        return;
    }
    on_and_off(None);
}
