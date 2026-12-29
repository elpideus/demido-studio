//! A folder saved before a program runs in it, so that what the program did can be undone as a whole.
//!
//! A file tool changes one file, and what the file held before is kept with the change. A program can do
//! anything inside the folder: one press of Undo has to cover all of it. So the folder is copied first.
//! On a disk that can share blocks between copies (btrfs, XFS, APFS) the copy costs nothing; elsewhere it
//! costs the folder's size, and so there is a limit: a folder too large to save is not saved, Demido says
//! so, and the session's level then decides whether the program needs the person's yes.
//!
//! What programs make and can make again is left alone both ways: a build folder is neither copied nor put back.
//! One is known by its name (`NOT_SAVED`), by what made it lying beside it or in it, and by git keeping nothing of it;
//! a folder that only has such a name is saved like any other. What was left out is told ([`Saved::left_out`]), and is
//! kept with the copy, so that putting back leaves out the same. Everything else is saved, `.git` included.
//!
//! A server a model started may be running in the folder all the while, so everything in it is opened beneath the
//! folder, held open (`crate::beneath`), and no link in it is followed.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::beneath::{Beneath, Dir};
use crate::tools::diff::{Content, Differs};

/// A folder with more than this is not saved.
pub const MOST_FILES: usize = 20_000;
pub const MOST_BYTES: u64 = 300_000_000;
/// Names of folders that programs fill and can fill again.
pub const NOT_SAVED: [&str; 7] = ["node_modules", "target", ".venv", "venv", "__pycache__", "dist", ".cache"];
/// In a copy: what was left out of it.
const LEFT_OUT: &str = ".demido-left-out-of-this-copy";

/// What is in a folder, as paths from it: its files and links, its folders, and the folders left out.
struct Held {
    files: BTreeSet<PathBuf>,
    folders: BTreeSet<PathBuf>,
    left_out: BTreeSet<PathBuf>,
    bytes: u64,
}

/// Whether a folder with one of the names in `NOT_SAVED` was filled by a program: what fills it is beside it, or left
/// its mark in it.
pub(crate) fn was_made(parent: &Dir, name: &str) -> bool {
    let beside = |file: &str| parent.look(OsStr::new(file)).is_ok_and(|m| m.is_file());
    let own = parent.dir(OsStr::new(name));
    let in_it = |file: &str| own.as_ref().is_ok_and(|dir| dir.look(OsStr::new(file)).is_ok_and(|m| m.is_file()));
    match name {
        "node_modules" => beside("package.json") || in_it(".package-lock.json") || in_it(".modules.yaml") || in_it(".yarn-state.yml"),
        "target" => beside("Cargo.toml") || beside("pom.xml") || in_it("CACHEDIR.TAG"),
        ".venv" | "venv" => in_it("pyvenv.cfg"),
        "dist" => beside("package.json") || beside("pyproject.toml") || beside("setup.py"),
        ".cache" => beside("package.json") || in_it("CACHEDIR.TAG"),
        "__pycache__" => own.as_ref().is_ok_and(|dir| dir.entries().is_ok_and(|all| all.iter().all(|e| e.path().extension().is_some_and(|x| x == "pyc")))),
        _ => false,
    }
}

/// Which files git keeps, by repository: read from its own list (`.git/index`), without running git, which would run
/// what the repository's settings say.
#[derive(Default)]
struct Kept(HashMap<PathBuf, Option<BTreeSet<Vec<u8>>>>);

impl Kept {
    /// Whether git keeps something of the folder at `rel`, or may: a list that cannot be read keeps everything.
    fn keeps(&mut self, root: &Beneath, rel: &Path) -> bool {
        // The nearest repository, from the folder it is in and up; above the session's folder too.
        for up in rel.ancestors().skip(1) {
            if root.look(&up.join(".git")).is_ok() {
                let list = self.0.entry(root.path().join(up)).or_insert_with(|| {
                    let git = root.look(&up.join(".git")).ok()?;
                    if git.is_dir() {
                        return listed(root.dir(&up.join(".git")).ok()?.path(), &|name| root.read(&up.join(".git").join(name)));
                    }
                    elsewhere(&root.path().join(up), &root.read(&up.join(".git")).ok()?)
                });
                return holds(list, rel.strip_prefix(up).unwrap_or(rel));
            }
        }
        for up in root.path().ancestors().skip(1) {
            let git = up.join(".git");
            if git.exists() {
                let list = self.0.entry(up.to_path_buf()).or_insert_with(|| if git.is_dir() { listed(&git, &|name| fs::read(git.join(name))) } else { elsewhere(up, &fs::read(&git).ok()?) });
                return holds(list, root.path().strip_prefix(up).unwrap_or(Path::new("")).join(rel).as_path());
            }
        }
        false
    }
}

/// A `.git` that is a file says where the repository's own folder is: a copy that git keeps for work beside it.
fn elsewhere(from: &Path, said: &[u8]) -> Option<BTreeSet<Vec<u8>>> {
    let at = from.join(std::str::from_utf8(said).ok()?.trim().strip_prefix("gitdir:")?.trim());
    listed(&at, &|name| {
        let file = at.join(name);
        if fs::metadata(&file)?.is_file() { fs::read(file) } else { Err(std::io::ErrorKind::InvalidInput.into()) }
    })
}

/// The files in a repository's list. `None` when it cannot be read whole.
fn listed(git: &Path, read: &dyn Fn(&str) -> std::io::Result<Vec<u8>>) -> Option<BTreeSet<Vec<u8>>> {
    // A list kept in two parts is not read.
    if fs::read_dir(git).ok()?.filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().starts_with("sharedindex.")) {
        return None;
    }
    match read("index") {
        Ok(bytes) => names_in(&bytes, 20).or_else(|| names_in(&bytes, 32)),
        // A repository nothing was added to yet.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(BTreeSet::new()),
        Err(_) => None,
    }
}

/// The names in a list of git's (its index, version 2 to 4), with marks of `mark` bytes: 20, or 32 in a repository
/// made with SHA-256. `None` when it does not read as one.
fn names_in(bytes: &[u8], mark: usize) -> Option<BTreeSet<Vec<u8>>> {
    let number = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if bytes.get(..4)? != b"DIRC" {
        return None;
    }
    let (version, count) = (number(4)?, number(8)?);
    if !(2..=4).contains(&version) {
        return None;
    }
    let (mut names, mut at, mut before) = (BTreeSet::new(), 12usize, Vec::new());
    for _ in 0..count {
        let start = at;
        // Its times, numbers and size (40 bytes), its mark, and its flags; more flags where one says so.
        at += 40 + mark;
        let flags = bytes.get(at..at + 2)?;
        at += if version >= 3 && flags[0] & 0x40 != 0 { 4 } else { 2 };
        let mut name = Vec::new();
        if version == 4 {
            // Only what differs from the name before it: how much of that one's end goes, then the rest.
            let mut goes = 0usize;
            loop {
                let byte = *bytes.get(at)?;
                at += 1;
                goes = (goes << 7) | usize::from(byte & 0x7f);
                if byte & 0x80 == 0 {
                    break;
                }
                goes += 1;
            }
            name = Vec::from(before.get(..before.len().checked_sub(goes)?)?);
        }
        let ends = at + bytes.get(at..)?.iter().position(|b| *b == 0)?;
        name.extend_from_slice(&bytes[at..ends]);
        at = if version == 4 { ends + 1 } else { start + (ends - start) / 8 * 8 + 8 };
        // The flags hold how long the name is: read as another kind of list, they would not.
        if name.is_empty() || usize::from(u16::from_be_bytes([flags[0], flags[1]]) & 0xfff) != name.len().min(0xfff) {
            return None;
        }
        before.clone_from(&name);
        names.insert(name);
    }
    // What follows is a part with a name of four letters, or the list's own mark at its end.
    (at <= bytes.len() && bytes.len() - at >= mark).then_some(names)
}

fn holds(list: &Option<BTreeSet<Vec<u8>>>, folder: &Path) -> bool {
    let Some(names) = list else { return true };
    let mut start: Vec<u8> = folder.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/").into_bytes();
    start.push(b'/');
    names.range(start.clone()..).next().is_some_and(|name| name.starts_with(&start))
}

/// Which of the folders with a name of `NOT_SAVED` are left out.
enum Leave<'a> {
    /// Those a program made.
    Made,
    /// Those left out of a copy, and those a program made since: what is not in the copy.
    AsIn { copy: &'a Held },
    /// None: this is a copy, and all of it is meant.
    None,
}

/// Walks a folder without following links and without going into what programs make. `Err` when it holds
/// more than may be saved (only checked when `limited`).
fn held(root: &Beneath, limited: bool, leave: Leave) -> Result<Held, String> {
    let mut found = Held { files: BTreeSet::new(), folders: BTreeSet::new(), left_out: BTreeSet::new(), bytes: 0 };
    let mut kept = Kept::default();
    let mut waiting = vec![PathBuf::new()];
    while let Some(at) = waiting.pop() {
        let unread = |e: std::io::Error| format!("{} cannot be read: {e}", root.path().join(&at).display());
        let dir = root.dir(&at).map_err(unread)?;
        for entry in dir.entries().map_err(unread)? {
            let (name, within) = (entry.file_name(), at.join(entry.file_name()));
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                // Demido's own folder is never opened from another that holds it.
                let demidos = crate::places::is_demidos_own_from(&dir, &name);
                let by_name = name.to_str().filter(|n| NOT_SAVED.contains(n));
                let left = demidos
                    || match (&leave, by_name) {
                        (Leave::None, _) | (_, None) => false,
                        (Leave::Made, Some(n)) => within.to_str().is_some() && was_made(&dir, n) && !kept.keeps(root, &within),
                        (Leave::AsIn { copy }, Some(n)) => copy.left_out.contains(&within) || (!copy.folders.contains(&within) && was_made(&dir, n) && !kept.keeps(root, &within)),
                    };
                if left {
                    found.left_out.insert(within);
                    continue;
                }
                found.folders.insert(within.clone());
                waiting.push(within);
            } else if (kind.is_file() || kind.is_symlink()) && name != LEFT_OUT {
                // Neither a pipe nor a socket: there is nothing in one to save.
                found.bytes += if kind.is_file() { entry.metadata().map_or(0, |m| m.len()) } else { 0 };
                found.files.insert(within);
                if limited && (found.files.len() > MOST_FILES || found.bytes > MOST_BYTES) {
                    return Err(format!("the folder holds more than {MOST_FILES} files or {} MB, which is more than is saved before a command", MOST_BYTES / 1_000_000));
                }
            }
        }
    }
    Ok(found)
}

/// Opens a copy, and what is in it. One saved before Demido kept what it left out left out every folder of such a name.
fn copy_at(saved: &Path) -> Result<(Beneath, Held), String> {
    let copy = Beneath::of(saved).map_err(|e| format!("the copy saved before is not there: {e}"))?;
    let mut was = held(&copy, false, Leave::None)?;
    if let Ok(list) = copy.read(Path::new(LEFT_OUT)) {
        let list: Vec<String> = serde_json::from_slice(&list).map_err(|e| format!("the copy saved before cannot be read: {e}"))?;
        was.left_out = list.into_iter().map(PathBuf::from).collect();
    }
    Ok((copy, was))
}

/// Copies one file or link, making the folder it goes into. A link is kept as a link, never followed: it may lead
/// anywhere. A file that is in the way as a folder or a link, or the other way round, goes first.
fn copy(from: &Beneath, to: &Beneath, rel: &Path) -> Result<(), String> {
    let (there, here) = (from.path().join(rel), to.path().join(rel));
    let cannot = |e: std::io::Error| format!("{} cannot be copied: {e}", there.display());
    let (source, name) = from.place(rel).map_err(cannot)?;
    let meta = source.look(name).map_err(cannot)?;
    let (target, name) = to.make_place(rel).map_err(|e| format!("the folder for {} cannot be made: {e}", here.display()))?;
    if target.look(name).is_ok_and(|m| !m.is_file()) {
        target.remove(name).map_err(|e| format!("{} cannot be replaced: {e}", here.display()))?;
    }
    if meta.file_type().is_symlink() {
        // On Windows a link takes a right that few accounts have: one that cannot be made is let be.
        return source.read_link(name).and_then(|leads| target.link_like(name, &leads, &meta)).or_else(|e| if cfg!(windows) { Ok(()) } else { Err(e) }).map_err(cannot);
    }
    source.open(name).and_then(|mut file| target.copy_in(name, &mut file)).map_err(cannot)
}

/// How much was saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub files: usize,
    pub bytes: u64,
    /// The folders that were not: what programs made and can make again. From the folder, with `/`.
    pub left_out: Vec<String>,
}

/// Saves a folder into `into`, which is made. `Err` says why it was not saved; nothing is left half done.
pub fn save(folder: &Path, into: &Path) -> Result<Saved, String> {
    let root = Beneath::of(folder).map_err(|e| format!("{} cannot be opened: {e}", folder.display()))?;
    let now = held(&root, true, Leave::Made)?;
    let done = (|| {
        fs::create_dir_all(into).map_err(|e| format!("{} cannot be made: {e}", into.display()))?;
        let copied = Beneath::of(into).map_err(|e| format!("{} cannot be opened: {e}", into.display()))?;
        for dir in &now.folders {
            copied.make_dir(dir).map_err(|e| format!("{} cannot be made: {e}", into.join(dir).display()))?;
        }
        for file in &now.files {
            copy(&root, &copied, file)?;
        }
        let left_out: Vec<String> = now.left_out.iter().map(|p| slashed(p)).collect();
        let list = serde_json::to_vec(&left_out).map_err(|e| e.to_string())?;
        copied.write(Path::new(LEFT_OUT), &list).map_err(|e| format!("{} cannot be written: {e}", into.display()))?;
        Ok(Saved { files: now.files.len(), bytes: now.bytes, left_out })
    })();
    if done.is_err() {
        let _ = fs::remove_dir_all(into);
    }
    done
}

/// A path with `/` between its parts on every system, as a diff names its files.
fn slashed(path: &Path) -> String {
    path.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// What putting a folder back did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PutBack {
    /// Files that were brought back, or brought back to what they held.
    pub restored: usize,
    /// Files that were made after the folder was saved, and are gone again.
    pub removed: usize,
}

/// Puts a folder back as it was saved: what changed is as it was, what was removed is there again, what
/// was made since is gone. What programs make, left out when it was saved, is left as it is.
pub fn restore(folder: &Path, from: &Path) -> Result<PutBack, String> {
    let root = Beneath::of(folder).map_err(|e| format!("{} cannot be opened: {e}", folder.display()))?;
    let (copy_of_it, was) = copy_at(from)?;
    let now = held(&root, false, Leave::AsIn { copy: &was })?;
    let mut done = PutBack::default();
    for made_since in now.files.difference(&was.files) {
        if root.place(made_since).and_then(|(dir, name)| dir.remove_file(name)).is_ok() {
            done.removed += 1;
        }
    }
    // Folders made since, deepest first, when nothing is left in them.
    for dir in now.folders.iter().rev().filter(|dir| !was.folders.contains(*dir)) {
        let _ = root.place(dir).and_then(|(parent, name)| parent.remove_dir(name));
    }
    for dir in &was.folders {
        root.make_dir(dir).map_err(|e| format!("{} cannot be made: {e}", root.path().join(dir).display()))?;
    }
    for file in &was.files {
        // A file that is as it was is not written again.
        let plain = |side: &Beneath| side.look(file).is_ok_and(|m| m.is_file());
        let same = plain(&copy_of_it) && plain(&root) && copy_of_it.read(file).ok() == root.read(file).ok();
        if !same {
            copy(&copy_of_it, &root, file)?;
            done.restored += 1;
        }
    }
    Ok(done)
}

/// What differs between a folder and the copy saved before a program ran in it: each file that was changed,
/// made or removed, with what it held before and after. A file larger than `diff::MOST_COMPARED` is compared
/// by its size only, and is then given without its contents. What was left out of the copy is left out here.
pub fn compared(folder: &Path, saved: &Path) -> Result<Vec<Differs>, String> {
    let root = Beneath::of(folder).map_err(|e| format!("{} cannot be opened: {e}", folder.display()))?;
    let (copy_of_it, was) = copy_at(saved)?;
    let now = held(&root, false, Leave::AsIn { copy: &was })?;
    let contents = |side: &Beneath, file: &Path| -> Option<Content> {
        let meta = side.look(file).ok()?;
        if !meta.is_file() {
            // A link is shown as where it leads.
            let leads = side.place(file).and_then(|(dir, name)| dir.read_link(name)).ok()?;
            return Some(Content::Bytes(format!("(a link to {})\n", leads.display()).into_bytes()));
        }
        if meta.len() > crate::tools::diff::MOST_COMPARED as u64 { Some(Content::Large(meta.len())) } else { side.read(file).ok().map(Content::Bytes) }
    };
    let mut out = Vec::new();
    for file in was.files.union(&now.files) {
        let (before, after) = (was.files.contains(file).then(|| contents(&copy_of_it, file)).flatten(), now.files.contains(file).then(|| contents(&root, file)).flatten());
        if before != after {
            out.push((slashed(file), before, after));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("demido-checkpoint-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("src/deep")).unwrap();
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::create_dir_all(dir.join("target/debug")).unwrap();
        fs::write(dir.join("README.md"), "# A project\n").unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(dir.join("src/deep/data.bin"), [0u8, 1, 2, 255]).unwrap();
        fs::write(dir.join("target/debug/built"), "old build").unwrap();
        dir
    }

    /// Every file under a folder with what it holds, for comparing two states.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let held = held(&Beneath::of(dir).unwrap(), false, Leave::Made).unwrap();
        held.files.iter().map(|f| (f.clone(), fs::read(dir.join(f)).unwrap_or_default())).chain(held.folders.iter().map(|d| (d.clone(), b"<folder>".to_vec()))).collect()
    }

    #[test]
    fn a_folder_is_saved_and_put_back_whatever_was_done_to_it() {
        let (dir, kept) = (folder("roundtrip"), std::env::temp_dir().join(format!("demido-checkpoint-kept-{}", uuid::Uuid::new_v4())));
        let before = snapshot(&dir);
        let saved = save(&dir, &kept).unwrap();
        assert_eq!(saved, Saved { files: 4, bytes: 12 + 10 + 13 + 4, left_out: vec!["target".into()] }, "what programs make is not saved");
        assert!(!kept.join("target").exists() && kept.join("empty").is_dir());

        // What a program might do: change, remove, make, replace a file by a folder and a folder by a file.
        fs::write(dir.join("README.md"), "wiped").unwrap();
        fs::remove_file(dir.join("src/main.rs")).unwrap();
        fs::remove_dir_all(dir.join("src/deep")).unwrap();
        fs::write(dir.join("src/deep"), "now a file").unwrap();
        fs::remove_dir(dir.join("empty")).unwrap();
        fs::create_dir_all(dir.join("new/inner")).unwrap();
        fs::write(dir.join("new/inner/made.txt"), "made").unwrap();
        fs::write(dir.join("stray.log"), "noise").unwrap();
        fs::write(dir.join("target/debug/built"), "new build").unwrap();
        assert_ne!(snapshot(&dir), before);

        let done = restore(&dir, &kept).unwrap();
        assert_eq!(snapshot(&dir), before, "the folder is as it was");
        assert_eq!((done.restored, done.removed), (3, 3), "three files brought back; three made since are gone (a file where a folder was, a new file, a stray one)");
        assert!(!dir.join("new").exists() && !dir.join("stray.log").exists());
        assert_eq!(fs::read_to_string(dir.join("target/debug/built")).unwrap(), "new build", "what programs make is left as it is");
        // Putting back what is already as it was writes nothing.
        assert_eq!(restore(&dir, &kept).unwrap(), PutBack::default());
        fs::remove_dir_all(dir).ok();
        fs::remove_dir_all(kept).ok();
    }

    /// A list as git writes it: version 2, or 4 (whose names give only what differs from the one before).
    fn a_list_of_gits(names: &[&str], version: u32) -> Vec<u8> {
        let mut out = [b"DIRC".as_slice(), &version.to_be_bytes(), &(names.len() as u32).to_be_bytes()].concat();
        let mut before = "";
        for name in names {
            let start = out.len();
            out.extend([7u8; 60]);
            out.extend((name.len() as u16).to_be_bytes());
            if version == 4 {
                let same = before.bytes().zip(name.bytes()).take_while(|(a, b)| a == b).count();
                out.push((before.len() - same) as u8);
                out.extend(name[same..].bytes().chain([0]));
            } else {
                out.extend(name.bytes().chain([0]));
                while (out.len() - start) % 8 != 0 {
                    out.push(0);
                }
            }
            before = name;
        }
        out.extend([9u8; 20]);
        out
    }

    #[test]
    fn only_what_a_program_made_and_git_does_not_keep_is_left_out() {
        let dir = std::env::temp_dir().join(format!("demido-checkpoint-made-{}", uuid::Uuid::new_v4()));
        let kept = std::env::temp_dir().join(format!("demido-checkpoint-kept-{}", uuid::Uuid::new_v4()));
        for (at, text) in [
            ("web/package.json", "{}"),
            ("web/dist/app.js", "built"),
            ("web/node_modules/x/index.js", "x"),
            ("site/dist/index.html", "written by hand"),
            ("lib/package.json", "{}"),
            ("lib/dist/kept.js", "kept in git"),
            ("target/audience.md", "who it is for"),
            ("py/venv/pyvenv.cfg", ""),
            ("venv/notes.md", "a name, no more"),
        ] {
            fs::create_dir_all(dir.join(at).parent().unwrap()).unwrap();
            fs::write(dir.join(at), text).unwrap();
        }
        fs::create_dir_all(dir.join(".git")).unwrap();
        for version in [2, 4] {
            fs::write(dir.join(".git/index"), a_list_of_gits(&["README.md", "lib/dirt.js", "lib/dist/kept.js", "lib/package.json"], version)).unwrap();
            let saved = save(&dir, &kept).unwrap();
            assert_eq!(saved.left_out, ["py/venv", "web/dist", "web/node_modules"], "version {version}");
            assert!(kept.join("site/dist/index.html").exists() && kept.join("lib/dist/kept.js").exists() && kept.join("target/audience.md").exists());

            // A command takes away what was written by hand, and what said that the rest was made.
            fs::remove_dir_all(dir.join("site/dist")).unwrap();
            fs::remove_dir_all(dir.join("target")).unwrap();
            fs::remove_file(dir.join("web/package.json")).unwrap();
            fs::remove_file(dir.join("py/venv/pyvenv.cfg")).unwrap();
            fs::write(dir.join("lib/dist/kept.js"), "broken").unwrap();
            restore(&dir, &kept).unwrap();
            assert_eq!(fs::read_to_string(dir.join("site/dist/index.html")).unwrap(), "written by hand");
            assert_eq!(fs::read_to_string(dir.join("target/audience.md")).unwrap(), "who it is for");
            assert_eq!(fs::read_to_string(dir.join("lib/dist/kept.js")).unwrap(), "kept in git");
            assert!(dir.join("web/dist/app.js").exists() && dir.join("web/node_modules/x/index.js").exists(), "what was left out is left as it is, whatever is beside it now");
            assert!(!dir.join(LEFT_OUT).exists(), "the copy's own list stays in the copy");
            fs::write(dir.join("py/venv/pyvenv.cfg"), "").unwrap();
            fs::remove_dir_all(&kept).unwrap();
        }
        // A list that does not read as one keeps everything.
        fs::write(dir.join(".git/index"), "DIRC?").unwrap();
        assert_eq!(save(&dir, &kept).unwrap().left_out, Vec::<String>::new());
        fs::remove_dir_all(dir).ok();
        fs::remove_dir_all(kept).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_where_a_folder_was_is_taken_away_and_never_written_through() {
        let (dir, kept) = (folder("swapped"), std::env::temp_dir().join(format!("demido-checkpoint-kept-{}", uuid::Uuid::new_v4())));
        let outside = std::env::temp_dir().join(format!("demido-checkpoint-outside-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("main.rs"), "the person's own").unwrap();
        save(&dir, &kept).unwrap();
        fs::remove_dir_all(dir.join("src")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("src")).unwrap();
        fs::remove_file(dir.join("README.md")).unwrap();
        std::os::unix::fs::symlink(outside.join("main.rs"), dir.join("README.md")).unwrap();
        restore(&dir, &kept).unwrap();
        assert_eq!(fs::read_to_string(outside.join("main.rs")).unwrap(), "the person's own");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(dir.join("src/main.rs")).unwrap(), "fn main() {}\n");
        assert!(fs::symlink_metadata(dir.join("README.md")).unwrap().is_file() && fs::symlink_metadata(dir.join("src")).unwrap().is_dir());
        for d in [dir, kept, outside] {
            fs::remove_dir_all(d).ok();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_kept_as_a_link_and_never_followed() {
        let (dir, kept) = (folder("links"), std::env::temp_dir().join(format!("demido-checkpoint-kept-{}", uuid::Uuid::new_v4())));
        let outside = std::env::temp_dir().join(format!("demido-checkpoint-outside-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("big.txt"), "not part of the folder").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("way-out")).unwrap();
        save(&dir, &kept).unwrap();
        assert!(fs::symlink_metadata(kept.join("way-out")).unwrap().file_type().is_symlink());
        assert!(
            !kept.join("way-out").join("big.txt").symlink_metadata().is_ok_and(|m| m.is_file()) || fs::read_link(kept.join("way-out")).unwrap() == outside,
            "the link was copied, not what it leads to"
        );
        fs::remove_file(dir.join("way-out")).unwrap();
        restore(&dir, &kept).unwrap();
        assert_eq!(fs::read_link(dir.join("way-out")).unwrap(), outside);
        assert_eq!(fs::read_to_string(outside.join("big.txt")).unwrap(), "not part of the folder");
        for d in [dir, kept, outside] {
            fs::remove_dir_all(d).ok();
        }
    }

    #[test]
    fn what_a_program_changed_made_and_removed_is_found() {
        let (dir, kept) = (folder("compared"), std::env::temp_dir().join(format!("demido-checkpoint-kept-{}", uuid::Uuid::new_v4())));
        save(&dir, &kept).unwrap();
        assert!(compared(&dir, &kept).unwrap().is_empty(), "nothing done, nothing found");
        fs::write(dir.join("README.md"), "# A project, renamed\n").unwrap();
        fs::remove_file(dir.join("src/main.rs")).unwrap();
        fs::write(dir.join("made.txt"), "new\n").unwrap();
        fs::write(dir.join("target/debug/built"), "a new build").unwrap();
        let found = compared(&dir, &kept).unwrap();
        let what: Vec<(&str, bool, bool)> = found.iter().map(|(path, before, after)| (path.as_str(), before.is_some(), after.is_some())).collect();
        assert_eq!(what, [("README.md", true, true), ("made.txt", false, true), ("src/main.rs", true, false)], "what programs make is left out");
        assert_eq!(found[0].2, Some(Content::Bytes(b"# A project, renamed\n".to_vec())));
        fs::remove_dir_all(dir).ok();
        fs::remove_dir_all(kept).ok();
    }

    #[test]
    fn a_folder_that_is_too_large_is_not_saved_and_nothing_is_left_half_done() {
        let (dir, kept) = (folder("large"), std::env::temp_dir().join(format!("demido-checkpoint-kept-{}", uuid::Uuid::new_v4())));
        for i in 0..=MOST_FILES {
            fs::write(dir.join("src").join(format!("f{i}")), "").unwrap();
        }
        let why = save(&dir, &kept).unwrap_err();
        assert!(why.contains("more than 20000 files"), "{why}");
        assert!(!kept.exists());
        fs::remove_dir_all(dir).ok();
    }
}
