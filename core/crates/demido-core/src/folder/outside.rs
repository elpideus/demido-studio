//! A file opened with another program of this computer, or shown in its file manager. Only for who sits at it: the API
//! asks that first (`on_this_computer`), for a window elsewhere would open programs on somebody else's screen.
//!
//! What is opened is a file of a place, never a program and never by a path that came from a page or a model: the request
//! names a place and a path in it, as every other of Files. And a file that is itself a program, or that a system would
//! run (a script, a shortcut, a document with macros), is not opened: it is shown in its folder, and the person decides
//! there. Which those are is not listed, for such a list is never whole; listed is what is opened.

use std::path::Path;

use super::kinds::ending;
use super::{looked_at, resolved};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// With the program its kind opens with.
    Open,
    /// With one the person chooses.
    Choose,
    /// In the file manager, with it chosen there.
    Show,
}

/// Files that a program opens and nothing runs.
const OPENED: &[&str] = &[
    // Documents.
    "pdf", "txt", "text", "md", "markdown", "log", "rtf", "doc", "docx", "odt", "pages", "epub", "mobi", "csv", "tsv", "xls", "xlsx", "ods", "numbers", "ppt", "pptx", "odp", "key", "tex", "bib",
    "json", "jsonl", "yaml", "yml", "toml", "xml", "ini", "canvas", "ics", "vcf", "eml", // Pictures and drawings.
    "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico", "tif", "tiff", "svg", "heic", "heif", "jxl", "psd", "xcf", "kra", "ai", "eps", "raw", "dng", "cr2", "cr3", "nef", "arw", "orf", "rw2",
    "raf", "blend", "stl", "obj", "3mf", "glb", "gltf", "step", "stp", // Sound and video.
    "mp3", "wav", "ogg", "oga", "opus", "flac", "m4a", "aac", "mid", "mp4", "m4v", "mov", "webm", "mkv", "avi", "ogv", "mpg", "mpeg", "3gp", "srt", "vtt", // Archives, and what they are made of.
    "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz", "tbz2", "zst", "tzst", // Pages of the web, which open in the browser.
    "html", "htm",
];

/// Whether another program may be given it: by its ending, and by how it begins, for a program may have any name.
fn is_opened(name: &str, begins: &[u8]) -> bool {
    let program = begins.starts_with(b"\x7fELF")
        || begins.starts_with(b"MZ")
        || begins.starts_with(b"#!")
        || begins.starts_with(b"[Desktop Entry]")
        || [b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"].iter().any(|m| begins.starts_with(*m));
    !program && OPENED.contains(&ending(name).as_str())
}

/// Opens a file of a place with another program, or shows it. A folder is shown opened.
pub async fn open(root: &Path, path: &str, how: How) -> Result<()> {
    let place = resolved(root, path)?;
    let meta = looked_at(&place, path, "")?;
    let real = place.path();
    if how != How::Show && !meta.is_dir() {
        let name = real.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut begins = [0; 32];
        let read = std::io::Read::read(&mut place.folder.open(&place.at)?, &mut begins)?;
        if !is_opened(&name, &begins[..read]) {
            return Err(Error::Invalid(format!("Demido does not start \"{}\": it may be a program, or a script. Show it in its folder, and open it from there.", super::said(&name))));
        }
    }
    system::open(&real, how, meta.is_dir()).await
}

/// A folder that a Mac takes for one thing, and may start: a program is a folder there. It is only ever shown.
#[cfg(any(target_os = "macos", test))]
fn is_package(folder: &Path) -> bool {
    folder.extension().is_some() || folder.join("Contents").exists()
}

fn no_program(said: &dyn std::fmt::Display) -> Error {
    Error::Invalid(crate::refused::logged("No program of this computer took it. Is Demido running on a desktop?", said))
}

#[cfg(target_os = "linux")]
mod system {
    //! Linux: through the desktop portal, which every desktop has now, and which asks the person where there is a choice. It
    //! is given the open file, not a path. Without one, as before it: the file manager's own address on the bus, and
    //! `xdg-open`.

    use std::collections::HashMap;
    use std::fs::File;
    use std::path::Path;
    use std::time::Duration;

    use zbus::{Fd, OwnedObjectPath, Variant};

    use super::{How, no_program};
    use crate::Result;

    /// A portal that does not answer is none.
    const FOR: Duration = Duration::from_secs(20);

    pub async fn open(path: &Path, how: How, folder: bool) -> Result<()> {
        let said = match tokio::time::timeout(FOR, over_the_bus(path, how, folder)).await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(e)) => e.to_string(),
            Err(_) => "the desktop portal did not answer".to_string(),
        };
        // A window server has to be there: `xdg-open` would start a browser in a terminal.
        let screen = ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
        if !screen {
            return Err(no_program(&said));
        }
        tracing::info!("The desktop portal did not open a file: {said}");
        let shown = if how == How::Show && !folder { path.parent().unwrap_or(path) } else { path };
        let mut child = tokio::process::Command::new("xdg-open")
            .arg(shown)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| no_program(&e))?;
        // It ends once the program is started; some wait for that to be closed.
        match tokio::time::timeout(Duration::from_secs(5), child.wait()).await {
            Ok(Ok(status)) if !status.success() => Err(no_program(&status)),
            _ => Ok(()),
        }
    }

    async fn over_the_bus(path: &Path, how: How, folder: bool) -> zbus::Result<()> {
        let bus = zbus::Connection::session().await?;
        asked(&bus, path, how, folder).await
    }

    pub(super) async fn asked(bus: &zbus::Connection, path: &Path, how: How, folder: bool) -> zbus::Result<()> {
        if how == How::Show || folder {
            // The file manager itself shows a file chosen, and a folder opened; the portal's own way comes after it, for it
            // shows a folder in the one it is in, and not each of them shows a file chosen.
            let uri = url::Url::from_file_path(path).map(String::from).unwrap_or_default();
            let method = if folder { "ShowFolders" } else { "ShowItems" };
            let shown = bus.call_method(Some("org.freedesktop.FileManager1"), "/org/freedesktop/FileManager1", Some("org.freedesktop.FileManager1"), method, &(vec![uri], "")).await;
            if shown.is_ok() {
                return Ok(());
            }
        }
        let file = File::open(path).map_err(|e| zbus::Error::InputOutput(e.into()))?;
        let mut options: HashMap<&str, Variant> = HashMap::new();
        if how == How::Choose {
            options.insert("ask", true.into());
        }
        let method = if how == How::Show || folder { "OpenDirectory" } else { "OpenFile" };
        let reply = bus.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.OpenURI"), method, &("", Fd::from(&file), options)).await?;
        // What came of it is told later, when the person chose or closed the question: nobody waits for that.
        reply.body().deserialize::<OwnedObjectPath>().map(|_| ())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::Path;

    use super::{How, no_program};
    use crate::Result;

    /// macOS has no question of its own for "which program": the Finder, with the file chosen in it, has "Open With".
    pub async fn open(path: &Path, how: How, folder: bool) -> Result<()> {
        let mut open = tokio::process::Command::new("/usr/bin/open");
        if if folder { super::is_package(path) } else { how != How::Open } {
            open.arg("-R");
        }
        let done = open.arg(path).output().await.map_err(|e| no_program(&e))?;
        if done.status.success() { Ok(()) } else { Err(no_program(&String::from_utf8_lossy(&done.stderr))) }
    }
}

#[cfg(windows)]
mod system {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, OAIF_EXEC, OAIF_HIDE_REGISTRATION, OPENASINFO, SHOpenFolderAndSelectItems, SHOpenWithDialog, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    use super::{How, no_program};
    use crate::Result;

    pub async fn open(path: &Path, how: How, folder: bool) -> Result<()> {
        let mut wide = for_the_shell(path);
        if folder {
            // With its line at the end it is the folder, never a program of the same name beside it.
            wide.splice(wide.len() - 1.., [u16::from(b'\\'), 0]);
        }
        // On a thread of its own: the question which program waits for the person, and COM is of one thread.
        let (told, heard) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            // SAFETY: a thread of its own, and undone below where it was done.
            let com = unsafe { CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
            let done = match how {
                // The person may take their time: that the question is asked is all that is waited for.
                How::Choose if !folder => {
                    let _ = told.send(Ok(()));
                    choose(&wide);
                    if com >= 0 {
                        // SAFETY: as it was begun above.
                        unsafe { CoUninitialize() };
                    }
                    return;
                }
                How::Show if !folder => show(&wide),
                _ => run(&wide),
            };
            if com >= 0 {
                // SAFETY: as it was begun above.
                unsafe { CoUninitialize() };
            }
            let _ = told.send(done);
        });
        heard.await.map_err(|e| no_program(&e))?.map_err(|said| no_program(&said))
    }

    /// The shell does not take the `\\?\` that Windows's own full paths begin with.
    fn for_the_shell(path: &Path) -> Vec<u16> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let whole: Vec<u16> = r"\\?\".encode_utf16().collect();
        let network: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
        match (wide.strip_prefix(network.as_slice()), wide.strip_prefix(whole.as_slice())) {
            (Some(rest), _) => r"\\".encode_utf16().chain(rest.iter().copied()).collect(),
            (None, Some(rest)) => rest.to_vec(),
            (None, None) => wide,
        }
    }

    fn run(path: &[u16]) -> std::result::Result<(), String> {
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        // SAFETY: both texts end with a 0 and live through the call.
        let done = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL) } as isize;
        if done > 32 { Ok(()) } else { Err(format!("the shell said {done}")) }
    }

    fn show(path: &[u16]) -> std::result::Result<(), String> {
        // SAFETY: the path ends with a 0; the list is freed after its use.
        unsafe {
            let item = ILCreateFromPathW(path.as_ptr());
            if item.is_null() {
                return Err("the shell does not know the path".into());
            }
            let done = SHOpenFolderAndSelectItems(item, 0, null(), 0);
            ILFree(item);
            if done >= 0 { Ok(()) } else { Err(format!("the shell said {done:#x}")) }
        }
    }

    fn choose(path: &[u16]) {
        let asked = OPENASINFO { pcszFile: path.as_ptr(), pcszClass: null(), oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION };
        // SAFETY: the path ends with a 0 and lives through the call.
        let done = unsafe { SHOpenWithDialog(null_mut(), &asked) };
        if done < 0 {
            tracing::info!("The question which program opens a file ended with {done:#x}");
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod system {
    use std::path::Path;

    pub async fn open(_: &Path, _: super::How, _: bool) -> crate::Result<()> {
        Err(super::no_program(&"this system is not known"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn documents_are_opened_and_what_a_system_would_run_is_not() {
        for name in ["a.pdf", "A.DOCX", "photo.jpeg", "film.mkv", "page.html", "x.tar.gz", "notes.md"] {
            assert!(is_opened(name, b"plain"), "{name}");
        }
        for name in [
            "a.exe",
            "a.sh",
            "a.py",
            "a.js",
            "a.desktop",
            "a.bat",
            "a.lnk",
            "a.url",
            "a.docm",
            "a.jar",
            "a.AppImage",
            "a.ps1",
            "a.hta",
            "a.scr",
            "a",
            ".pdf",
            "a.pdf.exe",
            "a.reg",
            "a.command",
            "a.app",
            "a.vbs",
            "a.msi",
            "a.chm",
        ] {
            assert!(!is_opened(name, b"plain"), "{name}");
        }
        for begins in [&b"\x7fELF\x02"[..], b"MZ\x90", b"#!/bin/sh", b"[Desktop Entry]\nExec=x"] {
            assert!(!is_opened("letter.pdf", begins), "{begins:?}");
        }
        let mut twice = OPENED.to_vec();
        twice.sort();
        twice.dedup();
        assert_eq!(twice.len(), OPENED.len());
    }

    #[test]
    fn a_folder_that_is_a_program_on_a_mac_is_known() {
        let dir = TempDir::new("demido-outside-package");
        std::fs::create_dir_all(dir.join("Odd/Contents")).unwrap();
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        assert!(is_package(&dir.join("Game.app")) && is_package(&dir.join("Odd")));
        assert!(!is_package(&dir.join("photos")));
    }

    #[tokio::test]
    async fn a_script_is_not_started_and_nothing_outside_the_place_is_opened() {
        let dir = TempDir::new("demido-outside");
        std::fs::write(dir.join("run.txt"), "#!/bin/sh\necho hi").unwrap();
        std::fs::write(dir.join("a.sh"), "echo hi").unwrap();
        for path in ["run.txt", "a.sh", "../x.pdf", "gone.pdf"] {
            for how in [How::Open, How::Choose] {
                assert!(open(&dir, path, how).await.is_err(), "{path}");
            }
        }
    }

    /// A desktop of the test's own, at the other end of a pair of sockets: nothing is opened on anybody's screen.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn the_desktop_is_asked_with_the_open_file() {
        use std::sync::{Arc, Mutex};
        use zbus::{OwnedFd, OwnedObjectPath, OwnedVariant};
        type Heard = Arc<Mutex<Vec<String>>>;
        struct Portal(Heard);
        fn said(name: &str, fd: &OwnedFd, options: &std::collections::HashMap<String, OwnedVariant>) -> String {
            let path = std::fs::read_link(format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(fd))).unwrap();
            format!("{name} {} ask={}", path.file_name().unwrap().display(), options.contains_key("ask"))
        }
        #[zbus::interface(name = "org.freedesktop.portal.OpenURI")]
        impl Portal {
            fn open_file(&self, _parent: String, fd: OwnedFd, options: std::collections::HashMap<String, OwnedVariant>) -> OwnedObjectPath {
                self.0.lock().unwrap().push(said("file", &fd, &options));
                OwnedObjectPath::try_from("/a/request").unwrap()
            }
            fn open_directory(&self, _parent: String, fd: OwnedFd, options: std::collections::HashMap<String, OwnedVariant>) -> OwnedObjectPath {
                self.0.lock().unwrap().push(said("folder", &fd, &options));
                OwnedObjectPath::try_from("/a/request").unwrap()
            }
        }
        let dir = TempDir::new("demido-outside-bus");
        std::fs::write(dir.join("a letter.pdf"), "x").unwrap();
        std::fs::create_dir(dir.join("photos")).unwrap();
        let heard = Heard::default();
        let (one, other) = std::os::unix::net::UnixStream::pair().unwrap();
        one.set_nonblocking(true).unwrap();
        other.set_nonblocking(true).unwrap();
        let desktop = zbus::connection::Builder::unix_stream(one).server(zbus::Guid::generate()).p2p().serve_at("/org/freedesktop/portal/desktop", Portal(heard.clone())).build();
        let (desktop, bus) = tokio::join!(desktop, zbus::connection::Builder::unix_stream(other).p2p().build());
        let (desktop, bus) = (desktop.unwrap(), bus.unwrap());
        let file = dir.join("a letter.pdf");
        for (path, how, folder) in [(&file, How::Open, false), (&file, How::Choose, false), (&file, How::Show, false), (&dir.join("photos"), How::Show, true)] {
            system::asked(&bus, path, how, folder).await.unwrap();
        }
        assert_eq!(*heard.lock().unwrap(), ["file a letter.pdf ask=false", "file a letter.pdf ask=true", "folder a letter.pdf ask=false", "folder photos ask=false"]);

        // With a file manager that answers for itself, it is the one that is asked.
        struct Manager(Heard);
        #[zbus::interface(name = "org.freedesktop.FileManager1")]
        impl Manager {
            fn show_items(&self, uris: Vec<String>, _startup: String) {
                self.0.lock().unwrap().push(format!("chosen {}", uris[0].rsplit('/').next().unwrap()));
            }
            fn show_folders(&self, uris: Vec<String>, _startup: String) {
                self.0.lock().unwrap().push(format!("opened {}", uris[0].rsplit('/').next().unwrap()));
            }
        }
        heard.lock().unwrap().clear();
        desktop.object_server().at("/org/freedesktop/FileManager1", Manager(heard.clone())).await.unwrap();
        for (path, folder) in [(&file, false), (&dir.join("photos"), true)] {
            system::asked(&bus, path, How::Show, folder).await.unwrap();
        }
        assert_eq!(*heard.lock().unwrap(), ["chosen a%20letter.pdf", "opened photos"]);
    }
}
