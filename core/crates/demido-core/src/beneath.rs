//! Files opened beneath one folder, and nowhere else.
//!
//! A path is checked and then used, and between the two a program that runs in the folder (a server a model started,
//! a command) can put a link where a folder was: the check then holds for one place, and the write goes to another.
//! So what is used here is not a path but the folder itself, held open: [`Beneath`] holds the session's folder, a
//! [`Dir`] one inside it, reached from the first without following a single link, and everything is done by a name in
//! it. On Linux the system itself keeps to that (`openat2` with `RESOLVE_BENEATH`; on a kernel without it, each
//! folder on the way is opened from the one before). Elsewhere the folder's real path is looked at again right before
//! each use, which leaves the moment between the two, and no more.
//!
//! Links inside the folder still work for the person and for models: [`crate::tools::files::placed`] follows them
//! first and gives the real place, which is what is opened here.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

#[cfg(target_os = "linux")]
use std::os::fd::{AsRawFd, OwnedFd};

/// How the name of a file begins that is being written beside its place.
const BESIDE: &str = ".demido-";

/// Such a name, for a new one.
pub(crate) fn half_written_name() -> OsString {
    OsString::from(format!("{BESIDE}{}.new", uuid::Uuid::new_v4().simple()))
}

/// Whether a name is one that Demido gives a file while it writes it: left behind only when Demido, or the computer,
/// ended in the middle of it.
pub fn is_half_written(name: &OsStr) -> bool {
    name.to_str().and_then(|n| n.strip_prefix(BESIDE)?.strip_suffix(".new")).is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A folder everything is opened beneath.
pub struct Beneath {
    dir: Dir,
}

/// A folder inside it (or itself), held open.
pub struct Dir {
    #[cfg(target_os = "linux")]
    held: OwnedFd,
    /// Its real path when it was opened: for messages, and on other systems to be looked at again.
    path: PathBuf,
}

/// Said when a link is where a folder or a file was.
fn moved() -> io::Error {
    io::Error::other("it is a link, or became one while it was being opened, and is not followed")
}

/// The parts of a path from the folder: plain names only, so that no part of it can lead up or away.
fn names(rel: &Path) -> io::Result<Vec<&OsStr>> {
    rel.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| match c {
            Component::Normal(name) => Ok(name),
            _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "that is not a path inside the folder")),
        })
        .collect()
}

impl Beneath {
    /// Holds a folder open, as it really is.
    pub fn of(folder: &Path) -> io::Result<Self> {
        let path = folder.canonicalize()?;
        #[cfg(target_os = "linux")]
        let held = sys::folder(&path)?;
        #[cfg(not(target_os = "linux"))]
        if !path.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotADirectory, "that is not a folder"));
        }
        Ok(Self {
            dir: Dir {
                #[cfg(target_os = "linux")]
                held,
                path,
            },
        })
    }

    /// The folder's real path.
    pub fn path(&self) -> &Path {
        &self.dir.path
    }

    /// The folder at `rel`, held open. No part of the way to it may be a link.
    pub fn dir(&self, rel: &Path) -> io::Result<Dir> {
        let parts = names(rel)?;
        #[cfg(target_os = "linux")]
        {
            let plain: PathBuf = parts.iter().collect();
            Ok(Dir { held: sys::beneath(&self.dir.held, &plain)?, path: self.dir.path.join(plain) })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let mut at = Dir { path: self.dir.path.clone() };
            for part in parts {
                at = at.dir(part)?;
            }
            Ok(at)
        }
    }

    /// The same, made when it is not there, with the folders on the way.
    pub fn make_dir(&self, rel: &Path) -> io::Result<Dir> {
        let mut at = self.dir(Path::new(""))?;
        for part in names(rel)? {
            at = at.make_dir(part)?;
        }
        Ok(at)
    }

    /// The folder a path is in, held open, and its name there.
    pub fn place<'a>(&self, rel: &'a Path) -> io::Result<(Dir, &'a OsStr)> {
        let name = rel.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "that is the folder itself"))?;
        Ok((self.dir(rel.parent().unwrap_or(Path::new("")))?, name))
    }

    /// The same, the folders on the way made.
    pub fn make_place<'a>(&self, rel: &'a Path) -> io::Result<(Dir, &'a OsStr)> {
        let name = rel.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "that is the folder itself"))?;
        Ok((self.make_dir(rel.parent().unwrap_or(Path::new("")))?, name))
    }

    /// What is at a path: the thing itself, a link as a link. The folder itself for an empty path.
    pub fn look(&self, rel: &Path) -> io::Result<Metadata> {
        if names(rel)?.is_empty() {
            return fs::metadata(self.dir.itself()?);
        }
        let (dir, name) = self.place(rel)?;
        dir.look(name)
    }

    /// A file, opened to be read.
    pub fn open(&self, rel: &Path) -> io::Result<File> {
        let (dir, name) = self.place(rel)?;
        dir.open(name)
    }

    /// All a file holds.
    pub fn read(&self, rel: &Path) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.open(rel)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Writes a file whole, the folders on the way made: see [`Dir::write`].
    pub fn write(&self, rel: &Path, bytes: &[u8]) -> io::Result<()> {
        let (dir, name) = self.make_place(rel)?;
        dir.write(name, bytes)
    }
}

impl Dir {
    /// The folder, as a path that is this very folder whatever its name leads to by now.
    fn itself(&self) -> io::Result<PathBuf> {
        #[cfg(target_os = "linux")]
        return Ok(PathBuf::from(format!("/proc/self/fd/{}", self.held.as_raw_fd())));
        #[cfg(not(target_os = "linux"))]
        if self.path.canonicalize()? == self.path { Ok(self.path.clone()) } else { Err(moved()) }
    }

    /// Its real path when it was opened: for messages, and for asking whether it is one Demido leaves alone.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where a name in it is. What is done there must not follow a link at its end.
    fn at(&self, name: &OsStr) -> io::Result<PathBuf> {
        match names(Path::new(name))?.as_slice() {
            [only] if *only == name => Ok(self.itself()?.join(name)),
            _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "that is not a name")),
        }
    }

    /// What is in it. An entry's kind and its `metadata` are of the thing itself, a link as a link; its `path` is not
    /// to be used.
    pub fn entries(&self) -> io::Result<Vec<fs::DirEntry>> {
        Ok(fs::read_dir(self.itself()?)?.filter_map(|e| e.ok()).collect())
    }

    /// A folder in it, held open. Not a link to one.
    pub fn dir(&self, name: &OsStr) -> io::Result<Dir> {
        #[cfg(target_os = "linux")]
        {
            self.at(name)?;
            Ok(Dir { held: sys::beneath(&self.held, Path::new(name))?, path: self.path.join(name) })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let meta = fs::symlink_metadata(self.at(name)?)?;
            if !meta.is_dir() {
                return Err(if meta.file_type().is_symlink() { moved() } else { io::Error::new(io::ErrorKind::NotADirectory, "that is not a folder") });
            }
            Ok(Dir { path: self.path.join(name) })
        }
    }

    /// The same, made when it is not there.
    pub fn make_dir(&self, name: &OsStr) -> io::Result<Dir> {
        match fs::create_dir(self.at(name)?) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e),
            _ => self.dir(name),
        }
    }

    /// What is there by a name: the thing itself, a link as a link.
    pub fn look(&self, name: &OsStr) -> io::Result<Metadata> {
        fs::symlink_metadata(self.at(name)?)
    }

    /// A file in it, opened to be read. Not a link, and nothing that is no file: a pipe a program made there would be
    /// waited on for ever.
    pub fn open(&self, name: &OsStr) -> io::Result<File> {
        let at = self.at(name)?;
        let mut how = fs::OpenOptions::new();
        how.read(true);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            how.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(not(target_os = "linux"))]
        if !fs::symlink_metadata(&at)?.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "that is not a file"));
        }
        let file = how.open(at)?;
        let meta = file.metadata()?;
        match () {
            _ if meta.is_dir() => Err(io::Error::new(io::ErrorKind::IsADirectory, "that is a folder")),
            _ if !meta.is_file() => Err(io::Error::new(io::ErrorKind::InvalidInput, "that is not a file")),
            _ => Ok(file),
        }
    }

    /// Writes a file whole: beside its place, then moved into it, so that it is never left half written. One that is
    /// there keeps its permissions; one marked read-only, a folder and a link are not written over.
    pub fn write(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        self.put(name, None, true, |out| out.write_all(bytes))
    }

    /// The same with the permissions it is to have, over any that is there: something put back as it was.
    pub fn write_like(&self, name: &OsStr, bytes: &[u8], permissions: fs::Permissions) -> io::Result<()> {
        self.put(name, Some(permissions), false, |out| out.write_all(bytes))
    }

    /// Copies an open file into it, whole, with its permissions. Where the disk can share blocks, this shares them. A
    /// copy is of something that is there: a folder of thousands is not waited for, file by file.
    pub fn copy_in(&self, name: &OsStr, from: &mut File) -> io::Result<()> {
        self.copied(name, from, false, &mut |_| Ok(()))
    }

    /// The same, and on the disk when it returns: for a copy whose original may go after. `each` is told of every piece
    /// that is copied, and ends it with an error: nothing of it is left then.
    pub fn copy_in_for_good(&self, name: &OsStr, from: &mut File, each: &mut dyn FnMut(u64) -> io::Result<()>) -> io::Result<()> {
        self.copied(name, from, true, each)
    }

    fn copied(&self, name: &OsStr, from: &mut File, for_good: bool, each: &mut dyn FnMut(u64) -> io::Result<()>) -> io::Result<()> {
        /// A piece: large enough that a disk which shares blocks shares them, small enough to be stopped after.
        const PIECE: u64 = 64 << 20;
        let meta = from.metadata()?;
        // On macOS only this call shares them; on Linux the copy below does.
        #[cfg(target_os = "macos")]
        if self.shared_in(name, from)? {
            each(meta.len())?;
            return if for_good { self.open(name)?.sync_all() } else { Ok(()) };
        }
        self.put(name, Some(meta.permissions()), for_good, |out| {
            loop {
                let copied = io::copy(&mut Read::take(&mut *from, PIECE), out)?;
                each(copied)?;
                if copied < PIECE {
                    return Ok(());
                }
            }
        })
    }

    /// A new file in it, never one that is there (`AlreadyExists`).
    pub fn create(&self, name: &OsStr) -> io::Result<File> {
        fs::OpenOptions::new().write(true).create_new(true).open(self.at(name)?)
    }

    /// A new file beside the others, to be written as its content arrives and then given its name ([`Dir::settle`]).
    pub fn beside(&self) -> io::Result<(OsString, File)> {
        let name = half_written_name();
        let file = fs::OpenOptions::new().write(true).create_new(true).open(self.at(&name)?)?;
        Ok((name, file))
    }

    /// Gives such a file its name, where nothing has it (`AlreadyExists` otherwise).
    pub fn settle(&self, beside: &OsStr, name: &OsStr) -> io::Result<()> {
        self.rename_new(beside, self, name)?;
        #[cfg(unix)]
        let _ = File::open(self.itself()?).and_then(|folder| folder.sync_all());
        Ok(())
    }

    /// A copy that shares its blocks with the file it is of. False where the disk cannot, or something else is there by
    /// that name than a file.
    #[cfg(target_os = "macos")]
    fn shared_in(&self, name: &OsStr, from: &File) -> io::Result<bool> {
        use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
        if self.look(name).is_ok_and(|m| !m.is_file()) {
            return Ok(false);
        }
        let beside = half_written_name();
        let Ok(at) = std::ffi::CString::new(self.at(&beside)?.as_os_str().as_bytes()) else { return Ok(false) };
        // SAFETY: the file is open and `at` is a C string that lives through the call.
        if unsafe { libc::fclonefileat(from.as_raw_fd(), libc::AT_FDCWD, at.as_ptr(), 0) } != 0 {
            return Ok(false);
        }
        fs::rename(self.at(&beside)?, self.at(name)?).inspect_err(|_| {
            let _ = self.remove_file(&beside);
        })?;
        Ok(true)
    }

    /// `for_good`: on the disk when it returns.
    fn put(&self, name: &OsStr, permissions: Option<fs::Permissions>, for_good: bool, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        let there = match self.look(name) {
            Ok(meta) if meta.is_dir() => return Err(io::Error::new(io::ErrorKind::IsADirectory, "there is a folder of that name")),
            Ok(meta) if meta.file_type().is_symlink() => return Err(moved()),
            // The move into place would not ask. A copy put back over it is another matter.
            Ok(meta) if permissions.is_none() && meta.permissions().readonly() => return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is marked read-only")),
            Ok(meta) => {
                // Nor one that is somebody else's.
                if permissions.is_none() {
                    self.may_write(name)?;
                }
                Some(meta.permissions())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let beside = half_written_name();
        let written = (|| {
            // A new file, never one that is there: so no link at its name is followed.
            let keep = permissions.or(there);
            let mut how = fs::OpenOptions::new();
            how.write(true).create_new(true);
            // Never open to more people than it will be in the end.
            #[cfg(unix)]
            if let Some(keep) = &keep {
                use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
                how.mode(keep.mode() & 0o777 | 0o200);
            }
            let mut out = how.open(self.at(&beside)?)?;
            fill(&mut out)?;
            if let Some(keep) = keep {
                out.set_permissions(keep)?;
            }
            if for_good {
                out.sync_all()?;
            }
            drop(out);
            crate::files::replace(&self.at(&beside)?, &self.at(name)?)?;
            // The move itself outlives a power cut only once the folder is on the disk. Not every file system can.
            #[cfg(unix)]
            if for_good {
                let _ = File::open(self.itself()?).and_then(|folder| folder.sync_all());
            }
            Ok(())
        })();
        if written.is_err() {
            let _ = fs::remove_file(self.at(&beside)?);
        }
        written
    }

    /// Whether a file that is there lets this user write it.
    fn may_write(&self, name: &OsStr) -> io::Result<()> {
        let mut how = fs::OpenOptions::new();
        how.write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            how.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        match how.open(self.at(name)?) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Err(e),
            _ => Ok(()),
        }
    }

    /// Makes a link in it, over one that is there.
    #[cfg(unix)]
    pub fn link(&self, name: &OsStr, target: &Path) -> io::Result<()> {
        if self.look(name).is_ok_and(|m| !m.is_dir()) {
            self.remove_file(name)?;
        }
        std::os::unix::fs::symlink(target, self.at(name)?)
    }

    /// Makes a link that is a copy of another, whose `like` this is.
    pub fn link_like(&self, name: &OsStr, target: &Path, like: &Metadata) -> io::Result<()> {
        #[cfg(unix)]
        {
            let _ = like;
            self.link(name, target)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTypeExt;
            let at = self.at(name)?;
            if like.file_type().is_symlink_dir() { std::os::windows::fs::symlink_dir(target, at) } else { std::os::windows::fs::symlink_file(target, at) }
        }
    }

    /// Where a link in it leads.
    pub fn read_link(&self, name: &OsStr) -> io::Result<PathBuf> {
        fs::read_link(self.at(name)?)
    }

    /// Removes a file or a link: the link, not what it leads to.
    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        // Windows has links of two kinds, and one to a folder goes as a folder does.
        #[cfg(windows)]
        if std::os::windows::fs::FileTypeExt::is_symlink_dir(&self.look(name)?.file_type()) {
            return fs::remove_dir(self.at(name)?);
        }
        fs::remove_file(self.at(name)?)
    }

    /// Removes a folder with nothing in it.
    pub fn remove_dir(&self, name: &OsStr) -> io::Result<()> {
        fs::remove_dir(self.at(name)?)
    }

    /// Removes a file, a link, or a folder with all it holds; no link is followed.
    pub fn remove(&self, name: &OsStr) -> io::Result<()> {
        if self.look(name)?.is_dir() { fs::remove_dir_all(self.at(name)?) } else { self.remove_file(name) }
    }

    /// Moves what is there by a name into a folder, under a name. Fails across disks.
    pub fn rename(&self, name: &OsStr, to: &Dir, as_name: &OsStr) -> io::Result<()> {
        fs::rename(self.at(name)?, to.at(as_name)?)
    }

    /// The same, and never over something that has the name there (`AlreadyExists`): the system itself keeps to that where
    /// it can, so that nothing is lost to a file that came a moment ago.
    pub fn rename_new(&self, name: &OsStr, to: &Dir, as_name: &OsStr) -> io::Result<()> {
        let (from, onto) = (self.at(name)?, to.at(as_name)?);
        match renamed_new(&from, &onto) {
            // A file system, or a system, that cannot: looked at first, then moved.
            Err(e) if matches!(e.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput) => match fs::symlink_metadata(&onto) {
                Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, onto),
                Err(e) => Err(e),
            },
            done => done,
        }
    }

    /// Whether a name is in it letter for letter. A disk that takes large letters and small for the same finds "a.txt" as
    /// "A.txt" too.
    pub fn has_exactly(&self, name: &OsStr) -> io::Result<bool> {
        Ok(fs::read_dir(self.itself()?)?.filter_map(|e| e.ok()).any(|e| e.file_name() == name))
    }

    /// Sets the time a file or a folder in it last changed, and a folder's permissions.
    pub fn set_like(&self, name: &OsStr, like: &Metadata) -> io::Result<()> {
        if like.is_dir() {
            fs::set_permissions(self.dir(name)?.itself()?, like.permissions())?;
        }
        // The time is a nicety: a file system that will not take it does not stop what is being kept.
        // Windows sets it only through a file opened for that, and opens no folder as one.
        #[cfg(windows)]
        if let (Ok(at), Ok(when)) = (self.at(name), like.modified()) {
            let _ = fs::set_times(at, fs::FileTimes::new().set_modified(when));
        }
        #[cfg(not(windows))]
        if let (Ok(file), Ok(at)) = (if like.is_dir() { self.dir(name).and_then(|d| File::open(d.itself()?)) } else { self.open(name) }, like.modified()) {
            let _ = file.set_times(fs::FileTimes::new().set_modified(at));
        }
        Ok(())
    }
}

/// Moves something to a name nothing has, in one step. `Unsupported` where the system has no such step.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn renamed_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let text = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidFilename, "that is not a name"));
    let (from, to) = (text(from)?, text(to)?);
    // SAFETY: both are C strings that live through the call.
    #[cfg(target_os = "linux")]
    let done = unsafe { libc::renameat2(libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) };
    // SAFETY: the same.
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if done == 0 {
        return Ok(());
    }
    Err(match io::Error::last_os_error() {
        e if matches!(e.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOSYS)) => io::ErrorKind::Unsupported.into(),
        e => e,
    })
}
#[cfg(windows)]
fn renamed_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let text = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (text(from), text(to));
    // SAFETY: both end with a 0 and live through the call. Without a flag it never takes the place of something.
    let done = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if done != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn renamed_new(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Linux's own way of opening beneath a folder.
#[cfg(target_os = "linux")]
mod sys {
    use super::*;
    use std::ffi::CString;
    use std::os::fd::FromRawFd;
    use std::os::unix::ffi::OsStrExt;

    const FOLDER: i32 = libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC;

    fn name_of(path: &Path) -> io::Result<CString> {
        CString::new(path.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "that is not a name"))
    }

    fn opened(fd: i64) -> io::Result<OwnedFd> {
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the kernel just gave this number to this process, and nothing else holds it.
        Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
    }

    /// A folder by its path.
    pub fn folder(path: &Path) -> io::Result<OwnedFd> {
        let path = name_of(path)?;
        // SAFETY: `path` is a C string that lives through the call.
        opened(i64::from(unsafe { libc::open(path.as_ptr(), FOLDER) }))
    }

    /// The folder at `rel` beneath one held open, no link followed. An empty path is that folder again.
    pub fn beneath(from: &OwnedFd, rel: &Path) -> io::Result<OwnedFd> {
        if rel.as_os_str().is_empty() {
            return from.try_clone();
        }
        let path = name_of(rel)?;
        // SAFETY: all zero is a valid `open_how`: it holds three numbers.
        let mut how: libc::open_how = unsafe { std::mem::zeroed() };
        how.flags = FOLDER as u64;
        how.resolve = libc::RESOLVE_BENEATH | libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_MAGICLINKS;
        // SAFETY: the handle is open, `path` and `how` live through the call, and the size is that of `how`.
        let got = opened(unsafe { libc::syscall(libc::SYS_openat2, from.as_raw_fd(), path.as_ptr(), &how, size_of::<libc::open_how>()) });
        match got {
            // A kernel before 5.6, or one told not to allow the call: folder by folder, each from the one before.
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) => step_by_step(from, rel),
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => Err(moved()),
            other => other,
        }
    }

    pub(super) fn step_by_step(from: &OwnedFd, rel: &Path) -> io::Result<OwnedFd> {
        let mut at = from.try_clone()?;
        for part in names(rel)? {
            let name = name_of(Path::new(part))?;
            // SAFETY: the handle is open and `name` lives through the call.
            at = opened(i64::from(unsafe { libc::openat(at.as_raw_fd(), name.as_ptr(), FOLDER | libc::O_NOFOLLOW) })).map_err(|e| match e.raw_os_error() {
                // A link where a folder was: with these flags the kernel says it is not a folder.
                Some(libc::ELOOP | libc::ENOTDIR) if fs::symlink_metadata(format!("/proc/self/fd/{}/{}", at.as_raw_fd(), Path::new(part).display())).is_ok_and(|m| m.file_type().is_symlink()) => {
                    moved()
                }
                _ => e,
            })?;
        }
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn folder() -> TempDir {
        let dir = TempDir::new("demido-beneath");
        fs::create_dir_all(dir.join("work/src/deep")).unwrap();
        fs::create_dir_all(dir.join("outside")).unwrap();
        fs::write(dir.join("work/src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(dir.join("outside/key"), "the key").unwrap();
        dir
    }

    #[test]
    fn files_are_read_written_moved_and_removed_by_names_beneath_the_folder() {
        let dir = folder();
        let work = Beneath::of(&dir.join("work")).unwrap();
        assert_eq!(work.read(Path::new("src/main.rs")).unwrap(), b"fn main() {}\n");
        work.write(Path::new("new/deep/a.txt"), b"one").unwrap();
        work.write(Path::new("new/deep/a.txt"), b"two").unwrap();
        assert_eq!(fs::read(dir.join("work/new/deep/a.txt")).unwrap(), b"two");
        assert_eq!(fs::read_dir(dir.join("work/new/deep")).unwrap().count(), 1, "nothing is left beside it");
        let deep = work.dir(Path::new("new/deep")).unwrap();
        deep.rename(OsStr::new("a.txt"), &work.dir(Path::new("src")).unwrap(), OsStr::new("b.txt")).unwrap();
        assert_eq!(work.read(Path::new("src/b.txt")).unwrap(), b"two");
        work.dir(Path::new("")).unwrap().remove(OsStr::new("new")).unwrap();
        assert!(!dir.join("work/new").exists());
        assert!(work.look(Path::new("")).unwrap().is_dir());
        // A folder is not a file, and what is not there is said to be so.
        assert!(work.open(Path::new("src")).is_err() && work.write(Path::new("src"), b"x").is_err());
        assert_eq!(work.open(Path::new("nope")).unwrap_err().kind(), io::ErrorKind::NotFound);
        // No name leads up or away.
        for out in ["../outside/key", "src/../../outside/key", "/etc/hostname"] {
            assert!(work.read(Path::new(out)).is_err(), "{out}");
            assert!(work.write(Path::new(out), b"x").is_err(), "{out}");
        }
        assert!(deep.look(OsStr::new("..")).is_err() && deep.look(OsStr::new("a/b")).is_err());
        assert_eq!(fs::read(dir.join("outside/key")).unwrap(), b"the key");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_where_a_folder_was_is_never_followed() {
        let dir = folder();
        let work = Beneath::of(&dir.join("work")).unwrap();
        // The link a program puts there after the path was checked.
        fs::rename(dir.join("work/src"), dir.join("work/moved")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("work/src")).unwrap();
        assert!(work.read(Path::new("src/key")).is_err());
        assert!(work.write(Path::new("src/planted"), b"x").is_err());
        assert!(work.make_dir(Path::new("src/made")).is_err());
        assert_eq!(fs::read_dir(dir.join("outside")).unwrap().count(), 1, "nothing was made out there");
        // Nor one at the end of the path, leading to a file, or to one that is not there yet.
        std::os::unix::fs::symlink(dir.join("outside/key"), dir.join("work/key")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside/new"), dir.join("work/new")).unwrap();
        for name in ["key", "new"] {
            assert!(work.open(Path::new(name)).is_err() && work.write(Path::new(name), b"x").is_err(), "{name}");
        }
        assert!(!dir.join("outside/new").exists());
        assert_eq!(fs::read(dir.join("outside/key")).unwrap(), b"the key");
        // Removing a link removes the link.
        let top = work.dir(Path::new("")).unwrap();
        top.remove(OsStr::new("src")).unwrap();
        assert!(dir.join("outside/key").exists() && !dir.join("work/src").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_held_open_stays_the_same_one_when_a_link_takes_its_name() {
        let dir = folder();
        let work = Beneath::of(&dir.join("work")).unwrap();
        let src = work.dir(Path::new("src")).unwrap();
        fs::rename(dir.join("work/src"), dir.join("work/moved")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("work/src")).unwrap();
        src.write(OsStr::new("late.txt"), b"x").unwrap();
        assert!(dir.join("work/moved/late.txt").exists() && !dir.join("outside/late.txt").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_kernel_without_openat2_is_kept_to_the_same() {
        let dir = folder();
        let held = sys::folder(&dir.join("work").canonicalize().unwrap()).unwrap();
        assert!(sys::step_by_step(&held, Path::new("src/deep")).is_ok());
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("work/src/away")).unwrap();
        assert!(sys::step_by_step(&held, Path::new("src/away")).is_err());
        assert!(sys::beneath(&held, Path::new("src/away")).unwrap_err().to_string().contains("is a link"));
        assert!(sys::step_by_step(&held, Path::new("src/away")).unwrap_err().to_string().contains("is a link"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pipe_is_not_waited_on() {
        let dir = folder();
        let name = std::ffi::CString::new(dir.join("work/pipe").to_str().unwrap()).unwrap();
        // SAFETY: a C string that lives through the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let work = Beneath::of(&dir.join("work")).unwrap();
        assert!(work.open(Path::new("pipe")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_keeps_its_permissions_and_one_marked_read_only_is_let_be() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder();
        let work = Beneath::of(&dir.join("work")).unwrap();
        let at = dir.join("work/run.sh");
        fs::write(&at, "a").unwrap();
        fs::set_permissions(&at, fs::Permissions::from_mode(0o750)).unwrap();
        work.write(Path::new("run.sh"), b"b").unwrap();
        assert_eq!(fs::metadata(&at).unwrap().permissions().mode() & 0o777, 0o750);
        fs::set_permissions(&at, fs::Permissions::from_mode(0o440)).unwrap();
        assert!(work.write(Path::new("run.sh"), b"c").is_err());
        assert_eq!(fs::read(&at).unwrap(), b"b");
    }
}
