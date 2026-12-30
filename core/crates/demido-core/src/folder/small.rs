//! Small pictures of pictures, for the tiles of a folder and for a look at a large one: made here once, and kept in
//! Demido's own folder, never beside the person's files. A folder of a hundred photographs is then a few hundred
//! kilobytes for the window, not gigabytes.
//!
//! A picture may be made to harm: a file of a few kilobytes that unpacks to a hundred thousand by a hundred thousand
//! points. Its size is read before it is opened, and what its opening may take of the memory is bounded.

use std::fs::File;
use std::io::{BufReader, Cursor, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits};
use sha2::{Digest, Sha256};

use super::looked_at;
use crate::{Error, Result};

/// The sizes they are made in: the longer side, in points.
const SIZES: [u32; 4] = [160, 320, 640, 1280];
/// A picture of more points is not opened: 200 megapixels is more than any camera's.
const MOST_POINTS: u64 = 220_000_000;
/// Nor one whose opening takes more memory.
const MOST_MEMORY: u64 = 1 << 30;
/// Nor a file larger than this.
const LARGEST: u64 = 500_000_000;
/// All small pictures together take at most so much of the disk; then those not looked at for longest go.
const ROOM: u64 = 300_000_000;
/// After so many new ones it is seen whether they do.
const LOOKED_AFTER: u32 = 200;

static MADE: AtomicU32 = AtomicU32::new(0);

/// Two at a time: each takes a core and a good part of the memory.
pub static TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(Debug, PartialEq)]
pub struct Small {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

/// Which picture it is, as it is now: another of the same name is another.
#[derive(Clone, Debug)]
pub struct Which {
    file: PathBuf,
    kept: PathBuf,
    size: u32,
    /// What the window names it by, so that it is not sent again.
    pub mark: String,
}

/// Finds a picture, and where its small one is kept. `size`: the longer side it should have at least.
pub fn which(kept_in: &Path, folder: &Path, path: &str, size: u32) -> Result<Which> {
    let place = super::resolved(folder, path)?;
    let meta = looked_at(&place, path, "file ")?;
    if !meta.is_file() || meta.len() > LARGEST {
        return Err(Error::Invalid("That is no picture a small one is made of.".into()));
    }
    let size = SIZES.into_iter().find(|s| *s >= size).unwrap_or(SIZES[SIZES.len() - 1]);
    let changed = meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).unwrap_or_default();
    let mut of = Sha256::new();
    of.update(place.path().as_os_str().as_encoded_bytes());
    of.update([0]);
    of.update(meta.len().to_le_bytes());
    of.update(changed.as_nanos().to_le_bytes());
    let name: String = of.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect();
    Ok(Which { file: place.path(), kept: kept_in.join(&name[..2]).join(format!("{name}-{size}")), size, mark: format!("\"{name}-{size}\"") })
}

/// It, when it was made before.
pub fn kept(which: &Which) -> Option<Result<Small>> {
    let bytes = std::fs::read(&which.kept).ok()?;
    // Used now: those that are not go first. Once a day is often enough to write it down.
    let day = Duration::from_secs(24 * 3600);
    if let Ok(file) = File::options().append(true).open(&which.kept)
        && file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|since| since > day))
    {
        let _ = file.set_modified(SystemTime::now());
    }
    // An empty one says that none could be made: not tried again for the same picture.
    Some(if bytes.is_empty() { Err(none()) } else { Ok(Small { content_type: if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" }, bytes }) })
}

fn none() -> Error {
    Error::Invalid("No small picture can be made of that: it is broken, too large, or of a kind Demido does not read.".into())
}

/// Makes it, and keeps it.
pub fn made(kept_in: &Path, which: &Which) -> Result<Small> {
    let made = small_of(File::open(&which.file)?, which.size);
    if let Err(why) = &made {
        tracing::debug!("No small picture was made of a file: {why}");
    }
    let bytes = made.as_ref().map_or(&[][..], |s| &s.bytes);
    // A nicety: where it cannot be kept it is made again.
    if let Some(folder) = which.kept.parent()
        && std::fs::create_dir_all(folder).is_ok()
    {
        let _ = crate::files::write(&which.kept, bytes);
    }
    if MADE.fetch_add(1, Ordering::Relaxed) % LOOKED_AFTER == LOOKED_AFTER - 1 {
        make_room(kept_in, ROOM);
    }
    made.map_err(|_| none())
}

fn small_of(file: File, size: u32) -> std::result::Result<Small, String> {
    let words = |e: image::ImageError| e.to_string();
    let mut file = BufReader::new(file);
    let mut reader = ImageReader::new(&mut file).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(words)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MOST_POINTS || width == 0 || height == 0 {
        return Err(format!("it is {width} by {height}"));
    }
    // How a camera was held, and what its colours mean, are written beside the picture.
    let turned = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let colours = decoder.icc_profile().ok().flatten();
    let mut picture = DynamicImage::from_decoder(decoder).map_err(words)?;
    if width.max(height) > size {
        // Roughly first, which is quick, and then well.
        if width.max(height) > size * 4 {
            picture = picture.thumbnail(size * 2, size * 2);
        }
        picture = picture.resize(size, size, image::imageops::FilterType::CatmullRom);
    }
    picture.apply_orientation(turned);
    let mut out = Cursor::new(Vec::new());
    let clear = picture.color().has_alpha() && picture.to_rgba8().pixels().any(|p| p.0[3] < 255);
    if clear {
        let mut encoder = PngEncoder::new(&mut out);
        colours.map(|c| encoder.set_icc_profile(c));
        DynamicImage::ImageRgba8(picture.to_rgba8()).write_with_encoder(encoder).map_err(words)?;
    } else {
        let mut encoder = JpegEncoder::new_with_quality(&mut out, 84);
        // The profile of a grey or a four-colour picture is not one of three colours.
        colours.filter(|_| picture.color().has_color()).filter(|c| c.get(16..20) == Some(b"RGB ")).map(|c| encoder.set_icc_profile(c));
        DynamicImage::ImageRgb8(picture.to_rgb8()).write_with_encoder(encoder).map_err(words)?;
    }
    Ok(Small { bytes: out.into_inner(), content_type: if clear { "image/png" } else { "image/jpeg" } })
}

/// How large a picture is, as it is seen: read from its beginning, without opening it.
pub fn dimensions(mut file: File) -> Option<(u32, u32)> {
    file.rewind().ok()?;
    let mut decoder = ImageReader::new(BufReader::new(file)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let on_its_side = decoder.orientation().is_ok_and(|o| o.to_exif() > 4);
    Some(if on_its_side { (height, width) } else { (width, height) })
}

/// Lets those go that were not looked at for longest, when all together take more than `room`.
fn make_room(kept_in: &Path, room: u64) {
    let folders = std::fs::read_dir(kept_in).into_iter().flatten().filter_map(|e| e.ok());
    let mut all: Vec<(SystemTime, u64, PathBuf)> = folders
        .flat_map(|f| std::fs::read_dir(f.path()).into_iter().flatten().filter_map(|e| e.ok()))
        .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())))
        .collect();
    let mut taken: u64 = all.iter().map(|(_, size, _)| size).sum();
    if taken <= room {
        return;
    }
    all.sort();
    for (_, size, path) in all {
        // Some room beyond, so that this is not done again at once.
        if taken <= room / 5 * 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            taken -= size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn small(dir: &Path, name: &str, size: u32) -> Result<(Small, DynamicImage)> {
        let kept_in = dir.join("kept");
        let which = which(&kept_in, dir, name, size)?;
        assert!(kept(&which).is_none());
        let made = made(&kept_in, &which);
        // The second time it is the one that was kept.
        assert_eq!(kept(&which).unwrap().ok(), made.as_ref().ok().map(|s| Small { bytes: s.bytes.clone(), content_type: s.content_type }));
        made.map(|s| {
            let picture = image::load_from_memory(&s.bytes).unwrap();
            (s, picture)
        })
    }

    /// A pipe is waited on for as long as nobody writes in it.
    #[cfg(unix)]
    #[test]
    fn what_is_no_file_is_not_opened_whatever_it_is_named() {
        let dir = TempDir::new("demido-small-pipe");
        let name = std::ffi::CString::new(dir.join("pipe.png").as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a C string that lives through the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(which(&dir.join("kept"), &dir, "pipe.png", 320).is_err());
    }

    #[test]
    fn a_picture_is_made_small_and_keeps_its_shape_and_what_is_clear() {
        let dir = TempDir::new("demido-small");
        RgbImage::from_fn(1200, 600, |x, _| Rgb([(x % 256) as u8, 40, 90])).save(dir.join("wide.png")).unwrap();
        let (s, picture) = small(&dir, "wide.png", 200).unwrap();
        assert_eq!((picture.width(), picture.height(), s.content_type), (320, 160, "image/jpeg"));
        RgbaImage::from_pixel(50, 80, Rgba([200, 10, 10, 90])).save(dir.join("clear.png")).unwrap();
        let (s, picture) = small(&dir, "clear.png", 160).unwrap();
        assert_eq!((picture.width(), picture.height(), s.content_type), (50, 80, "image/png"));
        assert_eq!(picture.to_rgba8().get_pixel(5, 5).0[3], 90);
        assert_eq!(dimensions(File::open(dir.join("wide.png")).unwrap()), Some((1200, 600)));
    }

    #[test]
    fn a_photograph_stands_as_it_was_taken() {
        let dir = TempDir::new("demido-small-turned");
        // Red on the left; written with "turn it a quarter to the right".
        let mut jpeg = Vec::new();
        RgbImage::from_fn(400, 200, |x, _| if x < 200 { Rgb([250, 0, 0]) } else { Rgb([0, 0, 250]) }).write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 95)).unwrap();
        let exif = b"\xFF\xE1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        jpeg.splice(2..2, exif.iter().copied());
        std::fs::write(dir.join("held.jpg"), jpeg).unwrap();
        let (_, picture) = small(&dir, "held.jpg", 160).unwrap();
        assert_eq!((picture.width(), picture.height()), (80, 160));
        let top = picture.to_rgb8().get_pixel(40, 10).0;
        assert!(top[0] > 200 && top[2] < 60, "{top:?}");
        assert_eq!(dimensions(File::open(dir.join("held.jpg")).unwrap()), Some((200, 400)));
    }

    #[test]
    fn a_bomb_and_a_broken_one_are_refused_and_not_tried_again() {
        let dir = TempDir::new("demido-small-bomb");
        // A PNG that says it is 60,000 by 60,000, and holds nothing.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(60_000u32.to_be_bytes());
        png.extend(60_000u32.to_be_bytes());
        png.extend([8, 6, 0, 0, 0]);
        let crc = crc32fast::hash(&png[12..]);
        png.extend(crc.to_be_bytes());
        png.extend(b"\0\0\0\0IDAT\x35\xaf\x06\x1e\0\0\0\0IEND\xae\x42\x60\x82");
        std::fs::write(dir.join("bomb.png"), png).unwrap();
        std::fs::write(dir.join("broken.jpg"), b"\xFF\xD8\xFFnot a picture").unwrap();
        for name in ["bomb.png", "broken.jpg"] {
            assert!(matches!(small(&dir, name, 160), Err(Error::Invalid(_))), "{name}");
        }
        assert!(which(&dir.join("kept"), &dir, "../elsewhere.png", 160).is_err());
    }

    #[test]
    fn the_oldest_go_when_there_is_no_room() {
        let dir = TempDir::new("demido-small-room");
        std::fs::create_dir_all(dir.join("aa")).unwrap();
        for n in 0..10u64 {
            let path = dir.join(format!("aa/{n}"));
            std::fs::write(&path, vec![0; 100]).unwrap();
            File::options().append(true).open(&path).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + n)).unwrap();
        }
        make_room(&dir, 1000);
        assert_eq!(std::fs::read_dir(dir.join("aa")).unwrap().count(), 10);
        make_room(&dir, 500);
        let mut left: Vec<_> = std::fs::read_dir(dir.join("aa")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["6", "7", "8", "9"]);
    }
}
