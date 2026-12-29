//! The wallpaper behind Demido's windows (DECISIONS I12, I13; research note 48): Demido's own ground, the system's,
//! one of Demido's own abstract wallpapers, a gradient, a colour, or a picture of the person's. Which one is a setting
//! (`appearance.wallpaper`), the same in every window, written as one short text:
//!
//! - `theme`: as the theme in use says, else Demido's ground;
//! - `ground`: Demido's ground, as before there were wallpapers;
//! - `system`: the wallpaper of the computer the core runs on (`system`);
//! - `preset:<id>`: one of Demido's own, each with a dark and a light form;
//! - `gradient:<id>`, or `gradient:<angle>,<#rrggbb>,<#rrggbb>[,…]`: one of the list, or the person's own;
//! - `color:#rrggbb`;
//! - `picture:<id>`: a picture the person (or a model, when asked) added, kept in `wallpapers/`.
//!
//! Demido's own are data (`wallpaper/catalogue.json`): shapes of colour the window draws as CSS gradients, so nothing is
//! downloaded, nothing is anyone else's, and they are sharp at any size.

pub mod system;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{Error, Result, now_ms};

/// The setting that holds it.
pub const SETTING: &str = "appearance.wallpaper";
/// The largest picture kept: a photograph of a large screen, with room to spare.
pub const LARGEST_PICTURE: usize = 40_000_000;

/// A shape of colour in one of Demido's own wallpapers: where its middle is (percent of the width and height), how far
/// it reaches (percent of the screen's longer side), its colour and how strong it is there.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Blob {
    pub at: [f32; 2],
    pub size: f32,
    pub colour: String,
    pub strength: f32,
}

/// One of Demido's own wallpapers in one mode: a ground colour and the shapes over it.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Mesh {
    pub base: String,
    pub blobs: Vec<Blob>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub dark: Mesh,
    pub light: Mesh,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Gradient {
    pub id: String,
    pub name: String,
    /// In degrees, as CSS's `linear-gradient` takes it.
    pub angle: u16,
    pub stops: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Colour {
    pub id: String,
    pub name: String,
    pub hex: String,
}

/// Demido's own wallpapers, gradients and colours.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Catalogue {
    pub presets: Vec<Preset>,
    pub gradients: Vec<Gradient>,
    pub colours: Vec<Colour>,
}

pub fn catalogue() -> &'static Catalogue {
    static ONE: OnceLock<Catalogue> = OnceLock::new();
    ONE.get_or_init(|| serde_json::from_str(include_str!("wallpaper/catalogue.json")).expect("Demido's own wallpapers are written right"))
}

fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A gradient of the person's own: `<angle>,<#rrggbb>,<#rrggbb>[,…]`, two to four colours.
fn is_own_gradient(s: &str) -> bool {
    let mut parts = s.split(',').map(str::trim);
    let angle = parts.next().and_then(|a| a.trim_end_matches("deg").parse::<u16>().ok());
    let stops: Vec<&str> = parts.collect();
    angle.is_some_and(|a| a <= 360) && (2..=4).contains(&stops.len()) && stops.iter().all(|c| is_hex(c))
}

/// Whether a value is a wallpaper as the setting holds one.
pub fn is_wallpaper(value: &str) -> bool {
    match value.split_once(':') {
        None => matches!(value, "theme" | "ground" | "system"),
        Some(("preset", id)) => catalogue().presets.iter().any(|p| p.id == id),
        Some(("gradient", g)) => catalogue().gradients.iter().any(|x| x.id == g) || is_own_gradient(g),
        Some(("color", c)) => is_hex(c),
        Some(("picture", id)) => is_id(id),
        _ => false,
    }
}

/// A theme's wallpaper, when it names one (DECISIONS I12): any but `theme` itself and the person's own pictures, which
/// are theirs and not a theme's.
pub fn for_theme(value: Option<&serde_json::Value>) -> Result<Option<String>> {
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(w)) if w != "theme" && !w.starts_with("picture:") && is_wallpaper(w) => Ok(Some(w.clone())),
        Some(_) => Err(Error::Invalid(
            "A theme's \"wallpaper\" is \"ground\", \"system\", \"preset:<id>\" (one of Demido's own), \"gradient:<id>\", \"gradient:<angle>,<#rrggbb>,<#rrggbb>\" or \"color:#rrggbb\".".into(),
        )),
    }
}

/// What a model wrote, read as a wallpaper: a word, a name of Demido's own, a colour, a gradient, or where a picture is.
#[derive(Debug, PartialEq)]
pub enum Asked {
    /// Ready for the setting, with how to say it.
    Set(String, String),
    /// A picture at a web address.
    Address(String),
    /// A picture in the session's folder, by its path there.
    File(String),
}

/// Reads what a model asked for. Names are matched whatever their capitals; a colour is `#rrggbb` or one of Demido's
/// own by name.
pub fn asked(written: &str) -> std::result::Result<Asked, String> {
    let w = written.trim().trim_matches(['"', '\'', '`']).trim();
    let lower = w.to_lowercase();
    let c = catalogue();
    let name_of = |s: &str| s.trim().trim_start_matches("the ").trim().to_lowercase();
    if lower.is_empty() {
        return Err("say which wallpaper: \"system\", one of Demido's own by name, a gradient by name, a colour as #rrggbb, a picture's web address or its path in the folder, or \"none\"".into());
    }
    match lower.as_str() {
        "system" | "the system's" | "system's" | "the system's own" | "my own" | "desktop" => return Ok(Asked::Set("system".into(), "this computer's own wallpaper".into())),
        "none" | "ground" | "plain" | "nothing" | "default" => return Ok(Asked::Set("ground".into(), "Demido's own ground, with no wallpaper".into())),
        "theme" | "the theme's" => return Ok(Asked::Set("theme".into(), "the one the theme in use names".into())),
        _ => {}
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Ok(Asked::Address(w.to_string()));
    }
    // "gradient: Sunset", "gradient 135 #aa0000 #0000aa", "colour: Plum": the kind may be said first.
    let (kind, rest) = match lower.split_once([':', ' ']) {
        Some((k @ ("gradient" | "colour" | "color" | "preset" | "picture"), _)) => (Some(k.to_string()), w[k.len() + 1..].trim().to_string()),
        _ => (None, w.to_string()),
    };
    let rest_lower = name_of(&rest);
    if kind.as_deref().is_none_or(|k| k == "preset")
        && let Some(p) = c.presets.iter().find(|p| p.id == rest_lower || p.name.to_lowercase() == rest_lower)
    {
        return Ok(Asked::Set(format!("preset:{}", p.id), format!("{}, one of Demido's own", p.name)));
    }
    if kind.as_deref().is_none_or(|k| k == "gradient") {
        if let Some(g) = c.gradients.iter().find(|g| g.id == rest_lower || g.name.to_lowercase() == rest_lower) {
            return Ok(Asked::Set(format!("gradient:{}", g.id), format!("the gradient {}", g.name)));
        }
        let own = rest.replace("deg", "").split([',', ' ']).map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(",").to_lowercase();
        if is_own_gradient(&own) {
            return Ok(Asked::Set(format!("gradient:{own}"), format!("a gradient of {}", own.split(',').skip(1).collect::<Vec<_>>().join(", "))));
        }
    }
    if kind.as_deref().is_none_or(|k| k == "colour" || k == "color") {
        if is_hex(&rest_lower) {
            return Ok(Asked::Set(format!("color:{rest_lower}"), format!("the colour {rest_lower}")));
        }
        if let Some(col) = c.colours.iter().find(|x| x.id == rest_lower || x.name.to_lowercase() == rest_lower) {
            return Ok(Asked::Set(format!("color:{}", col.hex), format!("the colour {}", col.name)));
        }
    }
    if kind.as_deref().is_none_or(|k| k == "picture") {
        if rest_lower.starts_with("http://") || rest_lower.starts_with("https://") {
            return Ok(Asked::Address(rest));
        }
        let looks_like_a_file = rest.contains('/') || rest.contains('.') || kind.is_some();
        if looks_like_a_file {
            return Ok(Asked::File(rest));
        }
    }
    let names = |v: Vec<&str>| v.join(", ");
    Err(format!(
        "\"{w}\" is not a wallpaper Demido knows. Demido's own: {}. Gradients: {}. Colours: {}, or any #rrggbb. Or \"system\", \"none\", a picture's web address, or its path in the folder",
        names(c.presets.iter().map(|p| p.name.as_str()).collect()),
        names(c.gradients.iter().map(|g| g.name.as_str()).collect()),
        names(c.colours.iter().map(|x| x.name.as_str()).collect()),
    ))
}

/// What a file holds, by its first bytes: its type, the extension it is kept with, and whether browsers show it.
pub fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str, bool)> {
    let starts = |m: &[u8]| bytes.starts_with(m);
    let brand = bytes.get(4..12);
    Some(if starts(&[0xff, 0xd8, 0xff]) {
        ("image/jpeg", "jpg", true)
    } else if starts(b"\x89PNG\r\n\x1a\n") {
        ("image/png", "png", true)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        ("image/gif", "gif", true)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ("image/webp", "webp", true)
    } else if starts(b"BM") && bytes.len() > 26 {
        ("image/bmp", "bmp", true)
    } else if brand == Some(b"ftypavif") || brand == Some(b"ftypavis") {
        ("image/avif", "avif", true)
    } else if matches!(brand, Some(b) if b.starts_with(b"ftyp") && matches!(&b[4..], b"heic" | b"heix" | b"mif1" | b"msf1" | b"hevc")) {
        ("image/heic", "heic", false)
    } else if starts(&[0xff, 0x0a]) || starts(b"\0\0\0\x0cJXL \r\n\x87\n") {
        ("image/jxl", "jxl", false)
    } else {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
        if head.trim_start().starts_with("<svg") || (head.trim_start().starts_with("<?xml") && head.contains("<svg")) {
            ("image/svg+xml", "svg", true)
        } else {
            return None;
        }
    })
}

/// A picture the person added as a wallpaper.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WallpaperPicture)]
pub struct Picture {
    pub id: String,
    pub name: String,
    /// Where it came from, in words: a file's name, a web address, a model's session.
    pub from: String,
    pub size: u64,
    pub kind: String,
    pub added_at: i64,
}

/// The person's pictures, each a file in `wallpapers/` beside a note of its name and where it came from.
pub struct Pictures {
    dir: PathBuf,
}

impl Pictures {
    pub fn new(home: &Path) -> Self {
        Self { dir: home.join("wallpapers") }
    }

    fn note(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    pub fn list(&self) -> Vec<Picture> {
        let mut all: Vec<Picture> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| serde_json::from_slice::<Picture>(&std::fs::read(e.path()).ok()?).ok())
            .filter(|p| self.file(p).is_file())
            .collect();
        all.sort_by_key(|p| std::cmp::Reverse(p.added_at));
        all
    }

    fn file(&self, p: &Picture) -> PathBuf {
        let ext = sniff_ext(&p.kind);
        self.dir.join(format!("{}.{ext}", p.id))
    }

    pub fn get(&self, id: &str) -> Result<Picture> {
        if !is_id(id) {
            return Err(Error::NotFound("There is no such picture.".into()));
        }
        serde_json::from_slice(&std::fs::read(self.note(id)).map_err(|_| Error::NotFound("There is no such picture.".into()))?).map_err(|_| Error::NotFound("There is no such picture.".into()))
    }

    /// A picture's bytes and its type.
    pub fn bytes(&self, id: &str) -> Result<(Vec<u8>, String)> {
        let p = self.get(id)?;
        Ok((std::fs::read(self.file(&p)).map_err(|_| Error::NotFound("The picture's file is gone.".into()))?, p.kind))
    }

    /// Keeps a picture: one that browsers show, at most `LARGEST_PICTURE`, never an SVG (it can carry a script).
    pub fn add(&self, bytes: &[u8], name: &str, from: &str) -> Result<Picture> {
        if bytes.len() > LARGEST_PICTURE {
            return Err(Error::Invalid(format!("That picture is larger than a wallpaper may be ({} MB).", LARGEST_PICTURE / 1_000_000)));
        }
        let Some((kind, ext, shown)) = sniff(bytes) else { return Err(Error::Invalid("That is not a picture: a wallpaper is a JPEG, PNG, WebP, AVIF, GIF or BMP.".into())) };
        if !shown {
            return Err(Error::Invalid(format!("Browsers do not show {ext} pictures, so it cannot be a wallpaper here. Save it as a JPEG or PNG first.")));
        }
        if ext == "svg" {
            return Err(Error::Invalid("A drawing (SVG) can carry a script, so it is not taken as a wallpaper. Save it as a PNG first.".into()));
        }
        std::fs::create_dir_all(&self.dir)?;
        let id = uuid::Uuid::now_v7().simple().to_string();
        let name: String = name.trim().chars().take(120).collect();
        let picture = Picture {
            id: id.clone(),
            name: if name.is_empty() { "A picture".into() } else { name },
            from: from.chars().take(300).collect(),
            size: bytes.len() as u64,
            kind: kind.into(),
            added_at: now_ms(),
        };
        std::fs::write(self.dir.join(format!("{id}.{ext}")), bytes)?;
        std::fs::write(self.note(&id), serde_json::to_vec_pretty(&picture)?)?;
        Ok(picture)
    }

    /// Deletes a picture, its file with it.
    pub fn remove(&self, id: &str) -> Result<Picture> {
        let p = self.get(id)?;
        let _ = std::fs::remove_file(self.file(&p));
        std::fs::remove_file(self.note(id))?;
        Ok(p)
    }
}

fn sniff_ext(kind: &str) -> &'static str {
    match kind {
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/avif" => "avif",
        _ => "jpg",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demidos_own_are_written_right_and_every_kind_is_told_from_the_others() {
        let c = catalogue();
        assert_eq!((c.presets.len(), c.gradients.len(), c.colours.len()), (12, 12, 14));
        for p in &c.presets {
            for m in [&p.dark, &p.light] {
                assert!(is_hex(&m.base) && m.blobs.iter().all(|b| is_hex(&b.colour) && (0.0..=1.0).contains(&b.strength)), "{}", p.id);
            }
        }
        for ok in ["theme", "ground", "system", "preset:dune", "gradient:forest", "gradient:135,#ff0000,#0000ff", "gradient:90deg,#000000,#ffffff,#123456", "color:#1e1f22", "picture:0199aa"] {
            assert!(is_wallpaper(ok), "{ok}");
        }
        for wrong in ["", "preset:nothing", "gradient:400,#000000,#ffffff", "gradient:90,#000000", "color:red", "color:#12345", "picture:../x", "url(x)", "system:x"] {
            assert!(!is_wallpaper(wrong), "{wrong}");
        }
        assert_eq!(for_theme(Some(&serde_json::json!("preset:tide"))).unwrap().as_deref(), Some("preset:tide"));
        assert!(for_theme(Some(&serde_json::json!("picture:0199aa"))).is_err(), "the person's pictures are not a theme's");
        assert!(for_theme(Some(&serde_json::json!("theme"))).is_err());
    }

    #[test]
    fn what_a_model_writes_is_read_as_a_wallpaper() {
        let set = |w: &str| match asked(w) {
            Ok(Asked::Set(v, _)) => v,
            other => panic!("{w}: {other:?}"),
        };
        assert_eq!(set("Dune"), "preset:dune");
        assert_eq!(set("the system's"), "system");
        assert_eq!(set("none"), "ground");
        assert_eq!(set("gradient: Sunrise"), "gradient:sunrise");
        assert_eq!(set("gradient 135deg #FF0000 #0000ff"), "gradient:135,#ff0000,#0000ff");
        assert_eq!(set("#1E1F22"), "color:#1e1f22");
        assert_eq!(set("colour: Plum"), "color:#2a1b2e");
        assert_eq!(asked("https://example.org/a.jpg"), Ok(Asked::Address("https://example.org/a.jpg".into())));
        assert_eq!(asked("pictures/beach.png"), Ok(Asked::File("pictures/beach.png".into())));
        let wrong = asked("something blue").unwrap_err();
        assert!(wrong.contains("Dune") && wrong.contains("Sunrise") && wrong.contains("Plum"), "{wrong}");
    }

    #[test]
    fn a_picture_is_kept_only_when_browsers_show_it_and_it_carries_no_script() {
        let home = crate::testing::TempDir::new("demido-wallpapers");
        let pictures = Pictures::new(&home);
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let kept = pictures.add(png, "beach.png", "a file").unwrap();
        assert_eq!((kept.kind.as_str(), pictures.list().len()), ("image/png", 1));
        assert_eq!(pictures.bytes(&kept.id).unwrap().0, png);
        assert!(pictures.add(b"<svg xmlns='http://www.w3.org/2000/svg'><script>x</script></svg>", "x.svg", "").is_err());
        assert!(pictures.add(b"\0\0\0\x0cJXL \r\n\x87\nrest", "x.jxl", "").unwrap_err().to_string().contains("Browsers do not show"));
        assert!(pictures.add(b"plain words", "x.txt", "").is_err());
        pictures.remove(&kept.id).unwrap();
        assert!(pictures.list().is_empty() && pictures.get(&kept.id).is_err());
        assert!(pictures.get("../../etc").is_err());
    }
}
