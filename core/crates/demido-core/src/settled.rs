//! The core of a desktop app that is there only while it runs. An AppImage is a folder the system shows while the app is open;
//! the core goes on when the window is closed (F5), and may start with the computer. So it is kept in Demido's own folder, with
//! WhatsApp's helper and the window's files, and started from there.

use std::path::{Path, PathBuf};

use crate::error::Result;

/// Where it is kept, inside Demido's folder.
const FOLDER: &str = "desktop-app";

/// Keeps the program `program`, what is beside it, and the window's files `ui` in `home`, and gives back the kept program.
/// Done again only for another version.
pub fn keep(home: &Path, program: &Path, ui: &Path) -> Result<PathBuf> {
    let (at, fresh, before) = (home.join(FOLDER), home.join(format!("{FOLDER}.new")), home.join(format!("{FOLDER}.old")));
    let name = program.file_name().unwrap_or_default();
    let helper = crate::linked::whatsapp::helper_beside(Some(program.to_path_buf()));
    // Which build it is: two of one version may differ.
    let mut mark = crate::VERSION.to_string();
    for file in std::iter::once(program).chain(helper.as_deref()) {
        let is = std::fs::metadata(file)?;
        mark += &format!(" {} {:?}", is.len(), is.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map(|at| at.as_secs()));
    }
    if at.join(name).is_file() && std::fs::read_to_string(at.join(crate::updates::OF_THE_APP)).is_ok_and(|kept| kept == mark) {
        return Ok(at.join(name));
    }
    for left in [&fresh, &before] {
        if left.exists() {
            std::fs::remove_dir_all(left)?;
        }
    }
    std::fs::create_dir_all(&fresh)?;
    std::fs::copy(program, fresh.join(name))?;
    if let Some(helper) = &helper {
        std::fs::copy(helper, fresh.join(helper.file_name().unwrap_or_default()))?;
    }
    copy_folder(ui, &fresh.join("ui"))?;
    std::fs::write(fresh.join(crate::updates::OF_THE_APP), mark)?;
    // Moved aside, not written over: the one from before may still run.
    if at.exists() {
        std::fs::rename(&at, &before)?;
    }
    std::fs::rename(&fresh, &at)?;
    let _ = std::fs::remove_dir_all(&before);
    Ok(at.join(name))
}

fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let into = to.join(entry.file_name());
        if entry.file_type()?.is_dir() { copy_folder(&entry.path(), &into)? } else { std::fs::copy(entry.path(), into).map(|_| ())? }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_core_is_kept_with_all_it_needs_and_again_for_another_version_only() {
        let root = crate::testing::TempDir::new("settled");
        let (image, home) = (root.join("mount"), root.join("home"));
        std::fs::create_dir_all(image.join("ui/assets")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(image.join("demido"), "one").unwrap();
        std::fs::write(image.join(crate::linked::whatsapp::NAME), "helper").unwrap();
        std::fs::write(image.join("ui/index.html"), "window").unwrap();
        std::fs::write(image.join("ui/assets/a.js"), "a").unwrap();
        let read = |name: &str| std::fs::read_to_string(home.join(FOLDER).join(name)).unwrap();
        let kept = keep(&home, &image.join("demido"), &image.join("ui")).unwrap();
        assert_eq!(kept, home.join("desktop-app/demido"));
        assert_eq!([read("demido"), read(crate::linked::whatsapp::NAME), read("ui/index.html"), read("ui/assets/a.js")], ["one", "helper", "window", "a"]);
        // The same one again: nothing is written.
        std::fs::write(home.join("desktop-app/ui/index.html"), "as it was left").unwrap();
        keep(&home, &image.join("demido"), &image.join("ui")).unwrap();
        assert_eq!(read("ui/index.html"), "as it was left");
        // Another one takes its place, whole.
        std::fs::write(image.join("demido"), "another").unwrap();
        keep(&home, &image.join("demido"), &image.join("ui")).unwrap();
        assert_eq!([read("demido"), read("ui/index.html")], ["another", "window"]);
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 1, "nothing is left beside it");
    }
}
