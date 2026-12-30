//! The desktop app's own `.deb` or `.rpm`, put in place of the one before (DECISIONS F54): what `demido install-update`
//! does when an administrator has given leave for it. The app downloads and checks an update as every other; this program,
//! which came with the installed package and which only an administrator can change, is given it on its standard input and
//! checks it once more, so that nothing else of the person's can put a package of its own in its place meanwhile.
//!
//! What goes in: one line of JSON ([`Given`]), then the package. It answers `ready`, and only installs once it is told `go`:
//! Demido is stopped between the two, not while somebody still looks for their password.
//!
//! The package is handed to the system's own programs. An `.rpm` goes to `rpm` with `--nosignature`: rpm 6 (Fedora since 43)
//! refuses a package without a signature of its own kind, and the project's was just checked. What only a package manager can
//! do, fetching something a new version needs that the one before did not, is asked of `dnf` or `zypper` when `rpm` misses it.

use std::io::{BufRead, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde::{Deserialize, Serialize};

use super::{PACKAGE_AT_MOST, newer, signed};
use crate::VERSION;

/// What the app says of the package that follows.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Given {
    pub version: String,
    /// The project's signature of it, as the release announces it.
    pub signature: String,
    pub kind: Kind,
    /// How many bytes follow.
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Deb,
    Rpm,
}

impl Kind {
    /// How a file of this kind begins.
    fn begins(self) -> &'static [u8] {
        match self {
            Kind::Deb => b"!<arch>\ndebian",
            Kind::Rpm => &[0xed, 0xab, 0xee, 0xdb],
        }
    }

    fn named(self) -> &'static str {
        match self {
            Kind::Deb => "demido-studio.deb",
            Kind::Rpm => "demido-studio.rpm",
        }
    }
}

/// Whether this process may change what belongs to the system.
pub fn is_administrator() -> bool {
    // SAFETY: geteuid cannot fail.
    unsafe { libc::geteuid() == 0 }
}

/// The line before the package is a few hundred letters.
const LINE_AT_MOST: u64 = 64 * 1024;

/// Takes the package from `from`, checks it, answers `ready` at `to`, and installs it once told `go`. `run` starts the
/// system's programs. What goes wrong is said in words for the person; unless it says otherwise, nothing was replaced.
pub fn install(mut from: impl BufRead, mut to: impl Write, key: Option<&str>, mut run: impl FnMut(&mut Command) -> std::io::Result<Output>) -> Result<(), String> {
    let mut line = String::new();
    (&mut from).take(LINE_AT_MOST).read_line(&mut line).map_err(|e| e.to_string())?;
    let given: Given = serde_json::from_str(&line).map_err(|_| "This is a step of the desktop app's own update: install one from the tray.".to_string())?;
    if given.bytes > PACKAGE_AT_MOST {
        return Err(format!("The package is larger than any of Demido's: {} bytes.", given.bytes));
    }
    let mut package = Vec::new();
    (&mut from).take(given.bytes).read_to_end(&mut package).map_err(|e| e.to_string())?;
    if package.len() as u64 != given.bytes {
        return Err("The package did not come whole.".into());
    }
    signed(key, &package, &given.signature, &given.version).map_err(|e| e.to_string())?;
    if !newer(&given.version, VERSION) {
        return Err(format!("Version {} is not newer than {VERSION}, which is installed.", given.version));
    }
    if !package.starts_with(given.kind.begins()) {
        return Err("What was signed is not a package of this kind.".into());
    }
    let folder = Folder::new().map_err(|e| format!("There is no place to put the package: {e}"))?;
    let file = folder.0.join(given.kind.named());
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file).and_then(|mut f| f.write_all(&package)).map_err(|e| format!("The package could not be written: {e}"))?;
    drop(package);

    writeln!(to, "ready").and_then(|()| to.flush()).map_err(|e| e.to_string())?;
    let mut word = String::new();
    (&mut from).take(16).read_line(&mut word).map_err(|e| e.to_string())?;
    if word.trim() != "go" {
        return Err("Demido did not ask for it any more.".into());
    }
    match given.kind {
        Kind::Deb => deb(&file, &mut run),
        Kind::Rpm => rpm(&file, &mut run),
    }
}

fn deb(file: &Path, run: &mut impl FnMut(&mut Command) -> std::io::Result<Output>) -> Result<(), String> {
    // apt and not dpkg: dpkg takes a package whose needs are not there apart, and leaves it so. Another apt that is at work
    // is waited for. A file of the system's the person changed stays as they changed it: nobody can be asked here.
    let mut apt = system("apt-get");
    apt.args(["-y", "-q", "-o", "DPkg::Lock::Timeout=120", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold", "install"])
        .arg(file)
        .env("DEBIAN_FRONTEND", "noninteractive");
    ended(run(&mut apt), "apt")
}

fn rpm(file: &Path, run: &mut impl FnMut(&mut Command) -> std::io::Result<Output>) -> Result<(), String> {
    let first = run(system("rpm").args(["-U", "--nosignature"]).arg(file));
    if !first.as_ref().is_ok_and(|o| !o.status.success() && String::from_utf8_lossy(&o.stderr).contains("Failed dependencies")) {
        return ended(first, "rpm");
    }
    // rpm replaces nothing when something is missing. Whoever fetches packages here can get it.
    for (program, args) in [("dnf", &["-y", "install"][..]), ("zypper", &["--non-interactive", "--no-gpg-checks", "install", "--allow-unsigned-rpm"])] {
        match run(system(program).args(args).arg(file)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            asked => return ended(asked, program),
        }
    }
    ended(first, "rpm")
}

/// One of the system's own programs, found where the system keeps them, whatever this process was started with.
fn system(program: &str) -> Command {
    let mut c = Command::new(program);
    c.env_clear().env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").env("LC_ALL", "C.UTF-8").env("HOME", "/root").stdin(std::process::Stdio::null());
    c
}

fn ended(out: std::io::Result<Output>, program: &str) -> Result<(), String> {
    let out = out.map_err(|e| format!("{program} could not be started: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    // What it ends with is why; what comes before is what it was doing.
    let said = String::from_utf8_lossy(&out.stderr);
    let last: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let why = last[last.len().saturating_sub(3)..].join(" ");
    Err(format!("The system's package manager ({program}) did not take it: {}", if why.is_empty() { out.status.to_string() } else { why }))
}

/// A folder that only this process's user can look into, gone when it is dropped.
struct Folder(PathBuf);

impl Folder {
    fn new() -> std::io::Result<Self> {
        // Not where TMPDIR says: that is a word of whoever asked. Made anew or not at all, so nobody can have it ready.
        let at = Path::new("/var/tmp").join(format!("demido-update-{}", uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new().mode(0o700).create(&at)?;
        Ok(Folder(at))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Cursor};
    use std::os::unix::process::ExitStatusExt;

    use super::super::tests::{key_of, signature};
    use super::*;

    const NEXT: &str = "99.0.0";

    fn said(code: i32, stderr: &str) -> std::io::Result<Output> {
        Ok(Output { status: std::process::ExitStatus::from_raw(code << 8), stdout: Vec::new(), stderr: stderr.into() })
    }

    /// A package as the app hands it over, and what it says after `ready`.
    fn handed(pair: &minisign::KeyPair, kind: Kind, package: &[u8], version: &str, then: &str) -> BufReader<Cursor<Vec<u8>>> {
        let given = Given { version: version.into(), signature: signature(pair, package, version), kind, bytes: package.len() as u64 };
        let mut all = serde_json::to_vec(&given).unwrap();
        all.push(b'\n');
        all.extend_from_slice(package);
        all.extend_from_slice(then.as_bytes());
        BufReader::new(Cursor::new(all))
    }

    fn package(kind: Kind) -> Vec<u8> {
        [kind.begins(), b" and the rest\nof it"].concat()
    }

    /// What was run, each as its words, and what it answered.
    fn tried(from: BufReader<Cursor<Vec<u8>>>, key: &str, answers: &[(i32, &str)]) -> (Result<(), String>, String, Vec<Vec<String>>) {
        let mut answers = answers.iter();
        let (mut told, mut ran) = (Vec::new(), Vec::new());
        let done = install(from, &mut told, Some(key), |c| {
            let words: Vec<String> = std::iter::once(c.get_program()).chain(c.get_args()).map(|w| w.to_string_lossy().into_owned()).collect();
            let file = words.last().unwrap().clone();
            assert!(std::fs::read(&file).unwrap().ends_with(b"of it"), "the package is there for it");
            ran.push(words);
            let (code, stderr) = answers.next().expect("not more programs than expected");
            if *code < 0 { Err(std::io::ErrorKind::NotFound.into()) } else { said(*code, stderr) }
        });
        for words in &ran {
            assert!(!Path::new(words.last().unwrap()).exists(), "nothing of it stays");
        }
        (done, String::from_utf8(told).unwrap(), ran)
    }

    #[test]
    fn a_package_signed_for_a_newer_version_is_installed_once_told_to() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let (done, told, ran) = tried(handed(&pair, Kind::Rpm, &package(Kind::Rpm), NEXT, "go\n"), &key_of(&pair), &[(0, "")]);
        assert_eq!((done, told.as_str()), (Ok(()), "ready\n"));
        assert_eq!(ran[0][..3], ["rpm", "-U", "--nosignature"]);
        let (done, _, ran) = tried(handed(&pair, Kind::Deb, &package(Kind::Deb), NEXT, "go\n"), &key_of(&pair), &[(0, "")]);
        assert_eq!((done, ran[0][0].as_str(), ran.len()), (Ok(()), "apt-get", 1));
    }

    #[test]
    fn nothing_is_run_for_a_package_that_is_not_the_projects_or_not_newer_or_not_asked_for_any_more() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let other = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let rpm = package(Kind::Rpm);
        let mut changed = handed(&pair, Kind::Rpm, &rpm, NEXT, "go\n").into_inner().into_inner();
        let at = changed.len() - 5;
        changed[at] ^= 1;
        let mut short = handed(&pair, Kind::Rpm, &rpm, NEXT, "").into_inner().into_inner();
        short.pop();
        for (from, why) in [
            (handed(&other, Kind::Rpm, &rpm, NEXT, "go\n"), "not signed with the project's key"),
            (BufReader::new(Cursor::new(changed)), "changed after"),
            (BufReader::new(Cursor::new(short)), "did not come whole"),
            (handed(&pair, Kind::Rpm, &rpm, VERSION, "go\n"), "not newer"),
            (handed(&pair, Kind::Rpm, &rpm, "0.0.1", "go\n"), "not newer"),
            (handed(&pair, Kind::Deb, &rpm, NEXT, "go\n"), "not a package of this kind"),
            (BufReader::new(Cursor::new(b"hello\n".to_vec())), "from the tray"),
        ] {
            let (done, told, ran) = tried(from, &key_of(&pair), &[]);
            assert!(done.as_ref().is_err_and(|e| e.contains(why)), "{why}: {done:?}");
            assert_eq!((told.as_str(), ran.len()), ("", 0), "{why}");
        }
        for then in ["", "no\n"] {
            let (done, told, ran) = tried(handed(&pair, Kind::Rpm, &rpm, NEXT, then), &key_of(&pair), &[]);
            assert!(done.is_err());
            assert_eq!((told.as_str(), ran.len()), ("ready\n", 0));
        }
        let from = handed(&pair, Kind::Rpm, &rpm, NEXT, "go\n");
        assert!(install(from, Vec::new(), None, |_| unreachable!()).is_err_and(|e| e.contains("no release key")));
    }

    #[test]
    fn what_a_new_version_needs_is_fetched_and_what_a_program_refuses_is_said() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let rpm = || handed(&pair, Kind::Rpm, &package(Kind::Rpm), NEXT, "go\n");
        let missing = (1, "error: Failed dependencies:\n\tnew-thing is needed by demido-studio");
        let (done, _, ran) = tried(rpm(), &key_of(&pair), &[missing, (0, "")]);
        assert_eq!((done, ran[1][0].as_str()), (Ok(()), "dnf"));
        let (done, _, ran) = tried(rpm(), &key_of(&pair), &[missing, (-1, ""), (0, "")]);
        assert_eq!((done, ran[2][0].as_str()), (Ok(()), "zypper"));
        let (done, ..) = tried(rpm(), &key_of(&pair), &[missing, (-1, ""), (-1, "")]);
        assert!(done.is_err_and(|e| e.contains("new-thing is needed")));
        let (done, _, ran) = tried(rpm(), &key_of(&pair), &[(1, "doing\nthis\n\nerror: no room\n")]);
        assert_eq!((done, ran.len()), (Err("The system's package manager (rpm) did not take it: doing this error: no room".into()), 1));
    }
}
