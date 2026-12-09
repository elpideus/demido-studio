//! The wallpaper of the computer the core runs on (DECISIONS I13; research note 48). A browser cannot read it; the
//! core can. Read when asked, from where each desktop keeps it:
//!
//! - **KDE Plasma** has no call that gives it (KDE bug 506083). It is in `plasma-org.kde.plasma.desktop-appletsrc`:
//!   for each desktop (one per screen and activity) its plugin and, for a picture, `Image=` (a path, a `file://`
//!   address, or a wallpaper package's folder with `contents/images/` and `contents/images_dark/`). The desktop of the
//!   current activity on the first screen is the one read; a plain colour (`org.kde.color`) is read too.
//! - **GNOME** and the desktops made from it keep `picture-uri` and `picture-uri-dark` (`gsettings`); a timed
//!   wallpaper is an XML file naming its pictures, and the first is taken.
//! - **macOS** gives the picture of the main screen (`NSWorkspace.desktopImageURLForScreen`), asked through
//!   `osascript`'s JavaScript, as the accent is.
//! - **Windows** keeps it under `HKCU\Control Panel\Desktop` (`WallPaper`), and a copy it made
//!   (`Themes\TranscodedWallpaper`) when that file is gone.
//!
//! A JPEG XL or HEIC picture is found and said, not shown: browsers do not draw them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use utoipa::ToSchema;

/// What was found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub picture: Option<PathBuf>,
    /// The picture for a dark desktop, when the system has one apart.
    pub dark: Option<PathBuf>,
    /// A plain colour, `#rrggbb`, when the wallpaper is one.
    pub colour: Option<String>,
    /// Where it was read: `plasma`, `gnome`, `cinnamon`, `mate`, `macos`, `windows`.
    pub source: &'static str,
}

/// What the window is told of the system's wallpaper.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct SystemWallpaper {
    /// False where reading it is not built (a desktop Demido does not know).
    pub supported: bool,
    pub found: bool,
    /// `plasma`, `gnome`, `cinnamon`, `mate`, `macos` or `windows`.
    pub source: Option<String>,
    /// A plain colour, when the wallpaper is one.
    pub colour: Option<String>,
    /// The picture's type (`image/jpeg`), and whether browsers show it.
    pub kind: Option<String>,
    pub shown_by_browsers: bool,
    pub has_dark: bool,
    /// Changes when the wallpaper does: the window asks for the picture again.
    pub version: Option<String>,
    /// Why there is none, in words.
    pub why: Option<String>,
}

impl SystemWallpaper {
    fn not(supported: bool, why: String) -> Self {
        Self { supported, found: false, source: None, colour: None, kind: None, shown_by_browsers: false, has_dark: false, version: None, why: Some(why) }
    }
}

/// Reads it, and says what it is. Can take a moment (a program asked): call it off the request threads.
pub fn facts() -> SystemWallpaper {
    match read() {
        Err((supported, why)) => SystemWallpaper::not(supported, why),
        Ok(found) => {
            if let Some(colour) = &found.colour {
                return SystemWallpaper {
                    supported: true,
                    found: true,
                    source: Some(found.source.into()),
                    colour: Some(colour.clone()),
                    kind: None,
                    shown_by_browsers: true,
                    has_dark: false,
                    version: Some(colour.clone()),
                    why: None,
                };
            }
            let Some(picture) = found.picture.as_ref().filter(|p| p.is_file()) else {
                return SystemWallpaper::not(true, "The system names a wallpaper whose file is not there.".into());
            };
            let head = read_head(picture);
            let (kind, shown) = super::sniff(&head).map(|(k, _, s)| (Some(k.to_string()), s)).unwrap_or((None, false));
            let stamp = |p: &Path| {
                std::fs::metadata(p)
                    .ok()
                    .map(|m| format!("{}:{}:{}", p.display(), m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)))
            };
            let version = [stamp(picture), found.dark.as_deref().and_then(stamp)].into_iter().flatten().collect::<Vec<_>>().join("|");
            let version = format!("{:016x}", fnv(version.as_bytes()));
            let why = match (&kind, shown) {
                (Some(k), false) => Some(format!("The system's wallpaper is a {} picture, which browsers do not draw.", k.trim_start_matches("image/").to_uppercase())),
                (None, _) => Some("The system's wallpaper is not a picture Demido knows.".into()),
                _ => None,
            };
            SystemWallpaper {
                supported: true,
                found: true,
                source: Some(found.source.into()),
                colour: None,
                kind,
                shown_by_browsers: shown,
                has_dark: found.dark.as_ref().is_some_and(|d| d.is_file()),
                version: Some(version),
                why,
            }
        }
    }
}

/// The picture itself, for a dark desktop or a light one.
pub fn picture(dark: bool) -> std::result::Result<PathBuf, String> {
    let found = read().map_err(|(_, why)| why)?;
    let chosen = if dark { found.dark.clone().filter(|d| d.is_file()).or(found.picture) } else { found.picture };
    chosen.filter(|p| p.is_file()).ok_or_else(|| "The system's wallpaper is not a picture here.".into())
}

fn read_head(p: &Path) -> Vec<u8> {
    let mut head = vec![0; 512];
    let n = std::fs::File::open(p).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    head.truncate(n);
    head
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

/// Err: whether reading it is built here, and why there is nothing.
type Read = std::result::Result<Found, (bool, String)>;

fn read() -> Read {
    #[cfg(target_os = "linux")]
    {
        linux()
    }
    #[cfg(target_os = "macos")]
    {
        macos()
    }
    #[cfg(windows)]
    {
        windows()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Err((false, "Reading the system's wallpaper is not built for this system.".into()))
    }
}

// ───────── Linux ─────────

#[cfg(target_os = "linux")]
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

#[cfg(target_os = "linux")]
fn linux() -> Read {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
    let config = config_dir();
    let applets = config.as_ref().map(|c| c.join("plasma-org.kde.plasma.desktop-appletsrc"));
    let has = |name: &str| desktop.split(':').any(|d| d == name);
    if has("KDE") || (desktop.is_empty() && applets.as_ref().is_some_and(|a| a.is_file())) {
        let text = applets.and_then(|a| std::fs::read_to_string(a).ok()).ok_or((true, "Plasma's desktop settings could not be read.".to_string()))?;
        let activities = config.and_then(|c| std::fs::read_to_string(c.join("kactivitymanagerdrc")).ok());
        return plasma(&text, activities.as_deref());
    }
    let (schema, source) = if has("CINNAMON") || has("X-CINNAMON") {
        ("org.cinnamon.desktop.background", "cinnamon")
    } else if has("MATE") {
        ("org.mate.background", "mate")
    } else if has("GNOME") || has("UNITY") || has("BUDGIE") || has("PANTHEON") || has("UBUNTU") || has("COSMIC") {
        ("org.gnome.desktop.background", "gnome")
    } else {
        return Err((
            false,
            if desktop.is_empty() { "This desktop does not say which it is, so its wallpaper is not read.".into() } else { format!("Reading the wallpaper of {desktop} is not built.") },
        ));
    };
    let get = |key: &str| -> Option<String> {
        let out = std::process::Command::new("gsettings").args(["get", schema, key]).env("LC_ALL", "C").stderr(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let key = if source == "mate" { "picture-filename" } else { "picture-uri" };
    let options = get("picture-options");
    if options.as_deref().map(unquote).as_deref() == Some("none") {
        let colour = get("primary-color").map(|c| unquote(&c)).and_then(|c| hex_of(&c));
        return colour.map(|c| Found { colour: Some(c), source, ..Found::default() }).ok_or((true, "The desktop shows no picture, and its colour could not be read.".into()));
    }
    let light = get(key).map(|v| unquote(&v)).filter(|v| !v.is_empty()).ok_or((true, "The desktop names no wallpaper.".to_string()))?;
    let dark = if source == "gnome" { get("picture-uri-dark").map(|v| unquote(&v)).filter(|v| !v.is_empty() && *v != light) } else { None };
    Ok(Found { picture: Some(gnome_picture(&light)), dark: dark.map(|d| gnome_picture(&d)), colour: None, source })
}

/// `'file:///a/b c.png'` as gsettings prints a string.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn unquote(v: &str) -> String {
    v.trim().trim_start_matches('@').trim_start_matches("ms ").trim_matches(['\'', '"']).to_string()
}

/// A colour as GNOME or Plasma writes it: `#rgb`, `#rrggbb`, `#rrrrggggbbbb`, or `r,g,b`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn hex_of(c: &str) -> Option<String> {
    let c = c.trim();
    if let Some(h) = c.strip_prefix('#') {
        let h = h.to_ascii_lowercase();
        return match h.len() {
            3 => Some(h.chars().flat_map(|x| [x, x]).collect::<String>()),
            6 => Some(h),
            12 => Some([&h[0..2], &h[4..6], &h[8..10]].concat()),
            _ => None,
        }
        .filter(|x| x.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(|x| format!("#{x}"));
    }
    let n: Vec<u8> = c.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    (n.len() >= 3).then(|| format!("#{:02x}{:02x}{:02x}", n[0], n[1], n[2]))
}

/// A path from what a desktop wrote: a path, or a `file://` address. The address's path is read the same on every
/// system: on Windows `url` gives no path for one without a drive (`file:///usr/…`), which a Linux desktop writes.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn path_of(v: &str) -> PathBuf {
    if v.starts_with("file://")
        && let Ok(url) = url::Url::parse(v)
    {
        if let Ok(p) = url.to_file_path() {
            return p;
        }
        if url.host().is_none()
            && let Ok(path) = percent_encoding::percent_decode_str(url.path()).decode_utf8()
        {
            return PathBuf::from(path.into_owned());
        }
    }
    PathBuf::from(v)
}

/// GNOME's picture, or the first one a timed wallpaper's XML names.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn gnome_picture(v: &str) -> PathBuf {
    let p = path_of(v);
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"))
        && let Ok(xml) = std::fs::read_to_string(&p)
        && let Some(first) = first_in_xml(&xml)
    {
        return PathBuf::from(first);
    }
    p
}

/// The first picture a timed wallpaper's XML names: `<file>path</file>`, or, with sizes, the largest `<size>`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn first_in_xml(xml: &str) -> Option<String> {
    let inner = |tag_start: &str, tag_end: &str, from: &str| -> Option<String> {
        let at = from.find(tag_start)?;
        let rest = &from[at..];
        let open_end = rest.find('>')? + 1;
        let close = rest.find(tag_end)?;
        Some(rest[open_end..close].trim().to_string())
    };
    let file = inner("<file", "</file>", xml)?;
    if file.contains("<size") {
        // `<size width="1920" height="1080">path</size>`, several: the widest.
        let mut best: Option<(u32, String)> = None;
        let mut rest = file.as_str();
        while let Some(at) = rest.find("<size") {
            let part = &rest[at..];
            let width = part.split("width=\"").nth(1).and_then(|w| w.split('"').next()).and_then(|w| w.parse::<u32>().ok()).unwrap_or(0);
            let open_end = part.find('>')? + 1;
            let close = part.find("</size>")?;
            let path = part[open_end..close].trim().to_string();
            if best.as_ref().is_none_or(|(w, _)| width > *w) {
                best = Some((width, path));
            }
            rest = &part[close + 7..];
        }
        return best.map(|(_, p)| p);
    }
    Some(file)
}

/// Plasma's settings, read as groups of keys: `[Containments][4][Wallpaper][org.kde.image][General]`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn groups(text: &str) -> HashMap<Vec<String>, HashMap<String, String>> {
    let mut all: HashMap<Vec<String>, HashMap<String, String>> = HashMap::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            current = line[1..line.len() - 1].split("][").map(str::to_string).collect();
            all.entry(current.clone()).or_default();
        } else if let Some((k, v)) = line.split_once('=') {
            all.entry(current.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    all
}

/// The wallpaper of Plasma's desktop for the current activity on the first screen.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn plasma(applets: &str, activities: Option<&str>) -> Read {
    let all = groups(applets);
    let current = activities.and_then(|a| groups(a).get(&vec!["main".to_string()]).and_then(|m| m.get("currentActivity").cloned()));
    // Desktops, not panels: a containment with a wallpaper plugin that is not a panel.
    let mut desktops: Vec<(&Vec<String>, &HashMap<String, String>)> =
        all.iter().filter(|(g, keys)| g.len() == 2 && g[0] == "Containments" && keys.contains_key("wallpaperplugin") && keys.get("plugin").is_none_or(|p| p != "org.kde.panel")).collect();
    if let Some(cur) = &current
        && desktops.iter().any(|(_, k)| k.get("activityId") == Some(cur))
    {
        desktops.retain(|(_, k)| k.get("activityId") == Some(cur));
    }
    let screen = |k: &HashMap<String, String>| k.get("lastScreen").and_then(|s| s.parse::<i32>().ok()).filter(|s| *s >= 0).unwrap_or(i32::MAX);
    desktops.sort_by_key(|(g, k)| (screen(k), g[1].parse::<u32>().unwrap_or(u32::MAX)));
    let (group, keys) = desktops.first().ok_or((true, "Plasma's settings hold no desktop.".to_string()))?;
    let plugin = keys.get("wallpaperplugin").cloned().unwrap_or_default();
    let general = all.get([group[0].clone(), group[1].clone(), "Wallpaper".into(), plugin.clone(), "General".into()].as_slice());
    match plugin.as_str() {
        "org.kde.color" => {
            let colour = general.and_then(|g| g.get("Color")).and_then(|c| hex_of(c)).unwrap_or_else(|| "#000000".into());
            Ok(Found { colour: Some(colour), source: "plasma", ..Found::default() })
        }
        "org.kde.image" | "org.kde.slideshow" => {
            let image = general.and_then(|g| g.get("Image")).filter(|i| !i.is_empty()).ok_or((true, "Plasma shows its own default wallpaper, which its settings do not name.".to_string()))?;
            let (light, dark) = plasma_picture(image);
            Ok(Found { picture: Some(light), dark, colour: None, source: "plasma" })
        }
        other => Err((true, format!("The wallpaper comes from Plasma's \"{other}\", which Demido cannot read."))),
    }
}

/// A picture, or a wallpaper package's largest picture (and its dark one).
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn plasma_picture(image: &str) -> (PathBuf, Option<PathBuf>) {
    let p = path_of(image);
    if !p.is_dir() {
        return (p, None);
    }
    let largest = |dir: PathBuf| -> Option<PathBuf> {
        std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).filter(|f| f.is_file()).max_by_key(|f| {
            let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let (w, h) = stem.split_once('x').map(|(w, h)| (w.parse::<u64>().unwrap_or(0), h.parse::<u64>().unwrap_or(0))).unwrap_or((0, 0));
            w * h
        })
    };
    let light = largest(p.join("contents/images")).unwrap_or(p.clone());
    (light, largest(p.join("contents/images_dark")))
}

// ───────── macOS and Windows ─────────

#[cfg(target_os = "macos")]
fn macos() -> Read {
    let script = "ObjC.import('AppKit'); var u = $.NSWorkspace.sharedWorkspace.desktopImageURLForScreen($.NSScreen.mainScreen); u ? u.path.js : ''";
    let out = std::process::Command::new("/usr/bin/osascript").args(["-l", "JavaScript", "-e", script]).output().map_err(|_| (true, "macOS did not say which wallpaper it shows.".to_string()))?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        return Err((true, "macOS did not say which wallpaper it shows.".into()));
    }
    Ok(Found { picture: Some(PathBuf::from(path)), dark: None, colour: None, source: "macos" })
}

#[cfg(windows)]
fn windows() -> Read {
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Control Panel\Desktop", "/v", "WallPaper"])
        .output()
        .map_err(|_| (true, "Windows did not say which wallpaper it shows.".to_string()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let named = text.lines().find(|l| l.contains("WallPaper") && l.contains("REG_SZ")).and_then(|l| l.split("REG_SZ").nth(1)).map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    if let Some(p) = named.map(PathBuf::from).filter(|p| p.is_file()) {
        return Ok(Found { picture: Some(p), dark: None, colour: None, source: "windows" });
    }
    let copy = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper")).filter(|p| p.is_file());
    if let Some(p) = copy {
        return Ok(Found { picture: Some(p), dark: None, colour: None, source: "windows" });
    }
    let colours = std::process::Command::new("reg").args(["query", r"HKCU\Control Panel\Colors", "/v", "Background"]).output().ok();
    let colour = colours.and_then(|o| {
        let t = String::from_utf8_lossy(&o.stdout).into_owned();
        let rgb = t.lines().find(|l| l.contains("Background"))?.split("REG_SZ").nth(1)?.trim().replace(' ', ",");
        let n: Vec<u8> = rgb.split(',').filter_map(|p| p.parse().ok()).collect();
        (n.len() == 3).then(|| format!("#{:02x}{:02x}{:02x}", n[0], n[1], n[2]))
    });
    colour.map(|c| Found { colour: Some(c), source: "windows", ..Found::default() }).ok_or((true, "Windows shows no wallpaper.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLASMA: &str = "[ActionPlugins][0]\nRightButton;NoModifier=org.kde.contextmenu\n\n\
[Containments][1]\nactivityId=\nformfactor=2\nlastScreen=0\nlocation=4\nplugin=org.kde.panel\nwallpaperplugin=org.kde.image\n\n\
[Containments][4]\nactivityId=aaa\nformfactor=0\nlastScreen=1\nlocation=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.image\n\n\
[Containments][4][Wallpaper][org.kde.image][General]\nImage=/usr/share/wallpapers/second.png\n\n\
[Containments][43]\nactivityId=aaa\nformfactor=0\nlastScreen=0\nlocation=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.image\n\n\
[Containments][43][Wallpaper][org.kde.image][General]\nImage=file:///home/someone/Pictures/A%20sea.jpg\nSlidePaths=/usr/share/wallpapers/\n\n\
[Containments][50]\nactivityId=bbb\nformfactor=0\nlastScreen=0\nlocation=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.color\n\n\
[Containments][50][Wallpaper][org.kde.color][General]\nColor=30,40,50\n";

    #[test]
    fn plasmas_wallpaper_is_its_first_screens_in_the_current_activity() {
        let found = plasma(PLASMA, Some("[main]\ncurrentActivity=aaa\n")).unwrap();
        assert_eq!(found.picture.as_deref(), Some(Path::new("/home/someone/Pictures/A sea.jpg")), "screen 0 before screen 1, and a file:// address read as a path");
        let other = plasma(PLASMA, Some("[main]\ncurrentActivity=bbb\n")).unwrap();
        assert_eq!(other.colour.as_deref(), Some("#1e2832"), "a plain colour");
        assert!(plasma("[Containments][1]\nplugin=org.kde.panel\nwallpaperplugin=org.kde.image\n", None).is_err(), "panels are not desktops");
        let unread = "[Containments][2]\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.potd\n";
        assert!(plasma(unread, None).unwrap_err().1.contains("org.kde.potd"));
    }

    #[test]
    fn a_wallpaper_package_gives_its_largest_picture_and_its_dark_one() {
        let home = crate::testing::TempDir::new("demido-wallpaper-package");
        let package = home.join("Next");
        for (dir, name) in [("contents/images", "1920x1080.png"), ("contents/images", "5120x2880.png"), ("contents/images", "1280x1024.png"), ("contents/images_dark", "5120x2880.png")] {
            std::fs::create_dir_all(package.join(dir)).unwrap();
            std::fs::write(package.join(dir).join(name), b"x").unwrap();
        }
        let (light, dark) = plasma_picture(&format!("{}/", package.display()));
        assert_eq!(light, package.join("contents/images/5120x2880.png"));
        assert_eq!(dark, Some(package.join("contents/images_dark/5120x2880.png")));
    }

    #[test]
    fn gnomes_wallpaper_and_colours_are_read_as_gsettings_prints_them() {
        assert_eq!(unquote("'file:///usr/share/backgrounds/gnome/blobs-l.svg'\n"), "file:///usr/share/backgrounds/gnome/blobs-l.svg");
        assert_eq!(path_of("file:///usr/share/backgrounds/a%20b.jpg"), PathBuf::from("/usr/share/backgrounds/a b.jpg"));
        assert_eq!(hex_of("#023c88"), Some("#023c88".into()));
        assert_eq!(hex_of("#0000ffff0000"), Some("#00ff00".into()));
        assert_eq!(hex_of("#abc"), Some("#aabbcc".into()));
        let timed = "<background><starttime/><static><duration>1</duration><file>/usr/share/backgrounds/gnome/adwaita-l.jxl</file></static></background>";
        assert_eq!(first_in_xml(timed).as_deref(), Some("/usr/share/backgrounds/gnome/adwaita-l.jxl"));
        let sized = "<background><static><file><size width=\"1024\" height=\"768\">/a/small.jpg</size><size width=\"3840\" height=\"2160\">/a/large.jpg</size></file></static></background>";
        assert_eq!(first_in_xml(sized).as_deref(), Some("/a/large.jpg"));
    }
}
