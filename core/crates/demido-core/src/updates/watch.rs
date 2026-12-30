//! The version before follows the new one until it has answered (DECISIONS F42), where nobody else starts the server
//! again when it ends: with systemd or launchd, that is their work.
//!
//! It runs as a program of its own, the one kept in `.demido-before` (`demido update --watch`), and holds nothing of
//! Demido's open: it waits for the old server to end, starts the new one, and when that one ends or stays silent, puts
//! the version before back and starts it.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::change::Place;
use crate::{Error, Result};

const LOOK_EVERY: Duration = Duration::from_millis(250);
/// How long the old server may take to stop. Longer than it needs for its answers, its browser and its models.
pub const OLD_ENDS_WITHIN: Duration = Duration::from_secs(120);
/// How long going back waits for whoever still has the database open.
const DATABASE_FREE_WITHIN: Duration = Duration::from_secs(60);

/// When a process that runs was started. `None`: there is none by that number, or it has ended and is only not cleared away.
fn since(pid: u32) -> Option<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    system.process(pid).filter(|p| !matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead)).map(sysinfo::Process::start_time)
}

/// Whether the server a running note names still runs: a process by its number that was there when the note was written.
pub fn runs(pid: u32, noted_at_ms: i64) -> bool {
    since(pid).is_some_and(|s| s as i64 <= noted_at_ms / 1000 + 2)
}

/// Waits for a process to end. Whether it has: a new one that was given its number since is not it.
pub fn ended(pid: u32, within: Duration) -> bool {
    let Some(it) = since(pid) else { return true };
    let asked = Instant::now();
    loop {
        // Told in seconds since the computer started, added to when that was, which may move by one as its clock is set.
        if since(pid).is_none_or(|now| now.abs_diff(it) > 2) {
            return true;
        }
        if asked.elapsed() > within {
            return false;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Ends a process that did not end by itself.
fn end(pid: u32) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    if let Ok(mut system) = System::new() {
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
        if let Some(process) = system.process(pid) {
            process.kill();
        }
    }
}

/// A server started on its own, that outlives whoever starts it.
pub fn on_its_own(program: &Path, args: &[String]) -> Command {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW. Not DETACHED_PROCESS: with no console at all, Windows would open a
        // window for each program the server starts (the model runtime, the voice engine). They share this hidden one.
        command.creation_flags(0x0000_0200 | 0x0800_0000);
    }
    command
}

/// Waits for the old server to end, starts the new version and follows it. When it does not come up, the version before
/// is put back and started. Whether the new one came up.
pub fn watch(place: &Place, old: u32, start: impl Fn(&Path) -> std::io::Result<Child>) -> Result<bool> {
    // Two Demidos never run side by side on one database: one that does not stop is ended.
    if !ended(old, OLD_ENDS_WITHIN) {
        end(old);
        if !ended(old, Duration::from_secs(10)) {
            return Err(Error::Busy(format!("The server before (process {old}) does not end, so the new version was not started.")));
        }
    }
    let Some(note) = place.note().filter(|n| !n.back) else { return Ok(true) };
    // The new one gives up by itself when its time is over, and says why: it gets a little more.
    let within = Duration::from_secs(note.within_s) + Duration::from_secs(30);
    let why = match start(&place.program()) {
        Err(e) => format!("It could not be started: {}.", crate::error::of_a_file(&e)),
        Ok(mut new) => match follow(place, &mut new, within)? {
            None => return Ok(true),
            Some(why) => why,
        },
    };
    let Some(note) = place.note() else { return Ok(true) };
    if note.why.is_none() {
        place.failed(&why);
    }
    let asked = Instant::now();
    while let Some(note) = place.note() {
        match place.go_back(&note) {
            Err(Error::Busy(_)) if asked.elapsed() < DATABASE_FREE_WITHIN => std::thread::sleep(LOOK_EVERY),
            done => {
                done?;
                break;
            }
        }
    }
    start(&place.program())?;
    Ok(false)
}

/// Follows the new version until its note is gone, which it takes away once it has answered. Else why it did not.
fn follow(place: &Place, new: &mut Child, within: Duration) -> Result<Option<String>> {
    let started = Instant::now();
    loop {
        // Asked before the note is: one that took it away and then ended had come up.
        let ended = new.try_wait()?;
        if place.note().is_none() {
            return Ok(None);
        }
        if let Some(how) = ended {
            return Ok(Some(format!("It ended before it answered ({how}).")));
        }
        if started.elapsed() > within {
            let _ = new.kill();
            let _ = new.wait();
            return Ok(Some(format!("It did not answer within {} seconds.", within.as_secs())));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::change::{AtStart, STAGED};
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A server's folder with version 1 in it, and version 2 put in its place: each program a script that says which it
    /// is in `started`, the new one then doing `does`.
    fn changed(name: &str, does: &str) -> (crate::testing::TempDir, Place) {
        let dir = crate::testing::TempDir::new(name);
        let (app, home) = (dir.join("app"), dir.join("data"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let place = Place::new(&app.join("demido"), &home).unwrap();
        let new = app.join(STAGED).join("demido-studio-2");
        for (folder, version, does) in [(&app, 1, ""), (&new, 2, does)] {
            std::fs::create_dir_all(folder.join("ui")).unwrap();
            std::fs::write(folder.join("ui/index.html"), format!("window {version}")).unwrap();
            let program = folder.join("demido");
            std::fs::write(&program, format!("#!/bin/sh\necho {version} >> \"{}\"\n{does}\n", dir.join("started").display())).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        place.put(&new, "1", "2", 1).unwrap();
        (dir, place)
    }

    fn run(program: &Path) -> std::io::Result<Child> {
        crate::spawn::when_free(&mut on_its_own(program, &[]))
    }

    fn started(dir: &crate::testing::TempDir) -> String {
        // The last one was only just started.
        std::thread::sleep(Duration::from_millis(400));
        std::fs::read_to_string(dir.join("started")).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// A process that has ended: nobody has its number.
    fn nobody() -> u32 {
        let mut child = Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        child.id()
    }

    #[test]
    fn a_new_version_that_crashes_is_followed_by_the_one_before() {
        let (dir, place) = changed("demido-watch-crash", "exit 3");
        assert!(!watch(&place, nobody(), run).unwrap());
        assert_eq!(started(&dir), "2 1");
        let problem = place.last().unwrap().problem.unwrap();
        assert!(problem.starts_with("Version 2 did not come up, so version 1 is back") && problem.contains("It ended before it answered"), "{problem}");
        assert_eq!(std::fs::read_to_string(place.folder.join("ui/index.html")).unwrap(), "window 1");
        assert_eq!(place.at_start("1").unwrap(), AtStart::Usual);
    }

    #[test]
    fn what_the_new_version_says_of_itself_goes_before_how_it_ended() {
        let (dir, place) = changed("demido-watch-says", "sleep 0.5; exit 1");
        let says = place.clone();
        let saying = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            says.failed("Could not listen on 127.0.0.1:7341.");
        });
        assert!(!watch(&place, nobody(), run).unwrap());
        saying.join().unwrap();
        assert_eq!(started(&dir), "2 1");
        assert!(place.last().unwrap().problem.unwrap().ends_with("Could not listen on 127.0.0.1:7341."));
    }

    #[test]
    fn a_new_version_that_answers_is_left_alone() {
        let (dir, place) = changed("demido-watch-up", "sleep 2");
        let up = place.clone();
        let answering = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            up.came_up();
        });
        assert!(watch(&place, nobody(), run).unwrap());
        answering.join().unwrap();
        assert_eq!((started(&dir).as_str(), place.last()), ("2", None));
        assert!(place.before().is_some(), "and the one before stays to go back to");
    }

    #[test]
    fn a_number_given_to_another_process_since_is_not_the_server() {
        let now = crate::now_ms();
        assert!(runs(std::process::id(), now));
        assert!(!runs(std::process::id(), now - 24 * 60 * 60 * 1000), "it was started after the note was written");
        assert!(!runs(nobody(), now));
    }

    #[test]
    fn the_new_version_waits_for_the_old_server_to_end() {
        let (dir, place) = changed("demido-watch-old", "sleep 2");
        let mut old = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = old.id();
        let (at, up) = (dir.join("started"), place.clone());
        let ending = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            let early = at.exists();
            old.kill().unwrap();
            old.wait().unwrap();
            std::thread::sleep(Duration::from_millis(900));
            up.came_up();
            early
        });
        assert!(!ended(pid, Duration::from_millis(300)), "it runs");
        assert!(watch(&place, pid, run).unwrap());
        assert!(!ending.join().unwrap(), "the new one was not started beside it");
        assert_eq!(started(&dir), "2");
    }
}
