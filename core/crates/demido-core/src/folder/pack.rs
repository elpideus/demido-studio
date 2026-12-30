//! Archives: what the person chose packed into a .zip, and the usual archives unpacked, each in a folder of its own.
//!
//! An archive is a stranger's: the names in it may lead out of the folder ("../../.bashrc"), it may hold links that do,
//! and a small one may unpack to more than any disk. So every name is taken apart and only what lies below is made, links
//! are not made at all, and it is counted what comes out. It is unpacked beside its place and gets its name when it is
//! whole: stopped, or broken half way, nothing of it is left.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;

use super::site::{At, Site, Sites, joined, site};
use super::undo::said;
use super::work::Going;
use super::{Entry, named, resolved, resolved_itself, stopped};
use crate::beneath::{Beneath, Dir};
use crate::places::Places;
use crate::{Error, Result};

/// An archive of more things than this is not unpacked here.
const MOST_THINGS: usize = 300_000;
/// What comes out beyond this is looked at: is it so much more than the archive holds that nobody made it honestly?
const LOOKED_AT_FROM: u64 = 2 << 30;
const MOST_TIMES: u64 = 300;
/// Room that is left on a disk.
const LEFT_FREE: u64 = 200 << 20;
/// So many things of an archive are listed.
const LISTED: usize = 5_000;
/// A piece that is read and written.
const PIECE: usize = 256 << 10;

/* ───────── packing ───────── */

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = FilesToPack)]
pub struct ToPack {
    pub things: Vec<At>,
    pub to_place: String,
    /// The folder there the archive goes in: empty for the place itself.
    #[serde(default)]
    pub to_folder: String,
    /// Its name, `.zip` or not. Left out: that of what is packed.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub work: Option<String>,
}

/// Endings of files that are packed as they are: they were made small already.
const SMALL_ALREADY: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "heic", "jxl", "mp3", "m4a", "ogg", "opus", "flac", "mp4", "m4v", "mov", "mkv", "webm", "avi", "zip", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz",
    "zst", "tzst", "7z", "rar", "docx", "xlsx", "pptx", "odt", "epub", "jar", "gguf",
];

struct Packer<'a, W: Write + Seek> {
    zip: zip::ZipWriter<W>,
    going: &'a Going,
    left_out: Vec<String>,
}

impl<W: Write + Seek> Packer<'_, W> {
    fn options(meta: &std::fs::Metadata, name: &str) -> SimpleFileOptions {
        let changed = meta.modified().ok().and_then(|t| jiff::Timestamp::try_from(t).ok()).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()));
        let changed = changed.and_then(|z| zip::DateTime::from_date_and_time(z.year().try_into().ok()?, z.month() as u8, z.day() as u8, z.hour() as u8, z.minute() as u8, z.second() as u8).ok());
        let how = if SMALL_ALREADY.contains(&super::kinds::ending(name).as_str()) { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        let options = SimpleFileOptions::default().compression_method(how).large_file(meta.len() >= u64::from(u32::MAX)).last_modified_time(changed.unwrap_or_default());
        #[cfg(unix)]
        let options = options.unix_permissions(std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777);
        options
    }

    /// What is in a folder. What cannot be read is left out, and so is what is only half there: this archive itself, when it
    /// is made in that folder.
    fn all_in(&mut self, dir: &Dir, under: &str) -> Result<()> {
        let mut entries: Vec<OsString> = dir.entries()?.into_iter().map(|e| e.file_name()).filter(|n| !crate::beneath::is_half_written(n)).collect();
        entries.sort();
        for entry in entries {
            let path = format!("{under}{}", named::text_of(&entry));
            match self.add(dir, &entry, &path) {
                Err(Error::Io(why)) if !cannot_write(&why) => {
                    tracing::info!("Something was left out of an archive: {why}");
                    self.left_out.push(path);
                }
                done => done?,
            }
        }
        Ok(())
    }

    fn add(&mut self, dir: &Dir, name: &OsStr, path: &str) -> Result<()> {
        self.going.go_on().map_err(|_| stopped())?;
        let meta = dir.look(name)?;
        if meta.is_dir() {
            self.zip.add_directory(format!("{path}/"), Self::options(&meta, "").compression_method(zip::CompressionMethod::Stored)).map_err(broken)?;
            return self.all_in(&dir.dir(name)?, &format!("{path}/"));
        }
        // What a link leads to may be anywhere, and a pipe holds nothing.
        if !meta.is_file() {
            self.left_out.push(path.to_string());
            return Ok(());
        }
        let mut file = dir.open(name)?;
        self.zip.start_file(path, Self::options(&meta, path)).map_err(broken)?;
        let mut piece = vec![0; PIECE];
        loop {
            let read = match file.read(&mut piece) {
                Ok(0) => return Ok(()),
                Ok(read) => read,
                Err(why) => {
                    self.zip.abort_file().map_err(broken)?;
                    return Err(why.into());
                }
            };
            self.zip.write_all(&piece[..read]).map_err(|e| Error::Invalid(format!("The archive could not be written: {}.", crate::error::of_a_file(&e))))?;
            self.going.step(read as u64).map_err(|_| stopped())?;
        }
    }
}

/// Reading one file fails for that file; a disk that is full fails for all.
fn cannot_write(e: &std::io::Error) -> bool {
    use std::io::ErrorKind as K;
    matches!(e.kind(), K::StorageFull | K::QuotaExceeded | K::BrokenPipe | K::WriteZero)
}

/// What the archive's program said, for the log; and for the person that it does not go.
fn broken(e: ZipError) -> Error {
    match e {
        ZipError::Io(e) => Error::Invalid(format!("The archive could not be read or written: {}.", crate::error::of_a_file(&e))),
        e => Error::Invalid(crate::refused::logged("This archive is broken, or of a kind Demido does not know.", &e)),
    }
}

fn pack<W: Write + Seek>(places: &Places, sites: &Sites, things: &[At], zip: zip::ZipWriter<W>, going: &Going) -> Result<(W, Vec<String>)> {
    let things = super::bring::outermost(things);
    if things.is_empty() || things.iter().any(|t| t.path.is_empty() && things.len() > 1) {
        return Err(Error::Invalid("Choose what goes into the archive.".into()));
    }
    let mut all = Vec::new();
    for thing in &things {
        let here = site(sites, &thing.place)?;
        here.whole(places, &thing.path)?;
        let place = resolved_itself(&here.root, &thing.path)?;
        super::looked_at(&place, &thing.path, "")?;
        going.more(super::weight(&here.root, &thing.path));
        all.push((thing, place));
    }
    going.of_things(all.len());
    let mut packer = Packer { zip, going, left_out: Vec::new() };
    let mut names = HashSet::new();
    for (thing, place) in &all {
        going.at(thing.name());
        // A place itself: what is in it.
        if thing.path.is_empty() {
            packer.all_in(&place.folder.dir(Path::new(""))?, "")?;
            continue;
        }
        // Two of one name, from two folders.
        let name = if names.contains(thing.name()) { named::free(thing.name(), "", |n| names.contains(n)) } else { thing.name().to_string() };
        let (dir, own) = place.folder.place(&place.at)?;
        packer.add(&dir, own, &name)?;
        names.insert(name);
        going.thing_done();
    }
    Ok((packer.zip.finish().map_err(broken)?, packer.left_out))
}

/// A name for an archive of these.
pub fn name_for(sites: &Sites, things: &[At]) -> String {
    let first = things.first();
    let name = match first {
        Some(one) if things.len() == 1 && !one.path.is_empty() => {
            let folder = site(sites, &one.place).and_then(|s| super::entry(&s.root, &one.path)).is_ok_and(|e| e.is_folder());
            if folder { one.name().to_string() } else { named::halves(one.name()).0.to_string() }
        }
        Some(one) => match one.parent().rsplit('/').next().filter(|p| !p.is_empty()) {
            Some(folder) => folder.to_string(),
            None => sites.get(&one.place).map(|s| s.place.name.replace(['/', '\\', ':'], " ")).unwrap_or_default(),
        },
        None => String::new(),
    };
    format!("{}.zip", if name.trim().is_empty() { "Archive" } else { name.trim() })
}

/// Packs them into a new .zip in a folder, under a name nothing has. What could not be read, or is a link, is left out,
/// and named.
pub fn pack_into(places: &Places, sites: &Sites, wanted: &ToPack, going: &Going) -> Result<(Entry, Vec<String>)> {
    let to = site(sites, &wanted.to_place)?;
    let folder = wanted.to_folder.trim_matches('/');
    to.reach(places, folder)?;
    let name = match wanted.name.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(name) if name.contains('/') => return Err(Error::Invalid("A name has no \"/\" in it.".into())),
        Some(name) if name.to_lowercase().ends_with(".zip") => name.to_string(),
        Some(name) => format!("{name}.zip"),
        None => name_for(sites, &wanted.things),
    };
    let mut arriving = super::Arriving::at(&to.root, &joined(folder, &name))?;
    let file = arriving.file().ok_or_else(|| Error::Other("the archive has no file".into()))?;
    let (out, left_out) = pack(places, sites, &wanted.things, zip::ZipWriter::new(BufWriter::new(file)), going)?;
    drop(out.into_inner().map_err(|e| Error::from(std::io::Error::from(e.error().kind())))?);
    let free = super::free_path(&to.root, &joined(folder, &name), "")?;
    Ok((arriving.named(&free)?.whole(None)?, left_out))
}

/// The same, sent as it is made: a folder downloaded.
pub fn pack_out(places: &Places, sites: &Sites, things: &[At], out: impl Write, going: &Going) -> Result<()> {
    let (mut out, _) = pack(places, sites, things, zip::ZipWriter::new_stream(BufWriter::with_capacity(PIECE, out)), going)?;
    Ok(out.flush()?)
}

/* ───────── what is in an archive ───────── */

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Plain,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Zip,
    Tar(How),
    /// One file, made small.
    One(How),
}

fn kind_of(name: &str) -> Option<Kind> {
    let name = name.to_lowercase();
    let ends = |all: &[&str]| all.iter().any(|e| name.ends_with(e));
    Some(match () {
        () if ends(&[".zip"]) => Kind::Zip,
        () if ends(&[".tar"]) => Kind::Tar(How::Plain),
        () if ends(&[".tar.gz", ".tgz"]) => Kind::Tar(How::Gzip),
        () if ends(&[".tar.bz2", ".tbz", ".tbz2"]) => Kind::Tar(How::Bzip2),
        () if ends(&[".tar.xz", ".txz"]) => Kind::Tar(How::Xz),
        () if ends(&[".tar.zst", ".tzst"]) => Kind::Tar(How::Zstd),
        () if ends(&[".gz"]) => Kind::One(How::Gzip),
        () if ends(&[".bz2"]) => Kind::One(How::Bzip2),
        () if ends(&[".xz"]) => Kind::One(How::Xz),
        () if ends(&[".zst"]) => Kind::One(How::Zstd),
        () => return None,
    })
}

fn opened(file: File, how: How) -> Result<Box<dyn Read>> {
    let file = BufReader::with_capacity(PIECE, file);
    Ok(match how {
        How::Plain => Box::new(file),
        How::Gzip => Box::new(flate2::bufread::MultiGzDecoder::new(file)),
        How::Bzip2 => Box::new(bzip2::bufread::MultiBzDecoder::new(file)),
        // No more memory for its dictionary than any usual archive asks for.
        How::Xz => Box::new(lzma_rust2::XzReader::new_mem_limit(file, true, 512 << 10)),
        How::Zstd => Box::new(zstd::stream::read::Decoder::with_buffer(file)?),
    })
}

/// One thing in an archive.
struct Piece {
    /// Its names from the archive's top; none when they lead out of it, or are none.
    names: Option<Vec<String>>,
    /// As it is written there.
    said: String,
    folder: bool,
    file: bool,
    size: u64,
    changed: Option<SystemTime>,
    runs: bool,
    locked: bool,
}

/// A path as it is in an archive, taken apart: only names below its top. `\` parts names too, for some programs of
/// Windows write it so.
fn names_of(path: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            part if part.contains('\0') => return None,
            part => names.push(part.to_string()),
        }
    }
    (!names.is_empty() && names.len() <= 100).then_some(names)
}

/// Names as the program that packed them wrote them: in UTF-8, or in whatever letters its computer had.
fn name_text(raw: &[u8], letters: &'static encoding_rs::Encoding) -> String {
    match std::str::from_utf8(raw) {
        Ok(text) => text.to_string(),
        Err(_) => letters.decode_without_bom_handling(raw).0.into_owned(),
    }
}

fn letters_of<'a>(names: impl Iterator<Item = &'a [u8]>) -> &'static encoding_rs::Encoding {
    let mut told = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    for name in names.filter(|n| std::str::from_utf8(n).is_err()).take(2_000) {
        told.feed(name, false);
        told.feed(b"\n", false);
    }
    told.feed(b"", true);
    told.guess(None, chardetng::Utf8Detection::Deny)
}

/// What is done with each thing of an archive: false ends it there.
type Each<'a> = dyn FnMut(&Piece, &mut dyn Read) -> Result<bool> + 'a;

/// Goes through an archive. `open`: what is in the files is wanted too, not only what they are.
fn through(file: File, name: &str, open: bool, password: Option<&str>, each: &mut Each) -> Result<()> {
    let kind = kind_of(name).ok_or_else(|| Error::Invalid(format!("\"{}\" is not an archive Demido unpacks. It may open with another program.", said(name))))?;
    match kind {
        Kind::Zip => {
            let mut archive = zip::ZipArchive::new(BufReader::new(file)).map_err(broken)?;
            // Parts that several files share: a small archive that unpacks without end.
            if archive.has_overlapping_files().map_err(broken)? {
                return Err(Error::Invalid("This archive is made to unpack to far more than it holds, so it is left as it is.".into()));
            }
            let letters = letters_of(archive.file_names_raw());
            for n in 0..archive.len() {
                let piece = {
                    let entry = archive.by_index_raw(n).map_err(broken)?;
                    let said = name_text(entry.name_raw(), letters);
                    Piece {
                        names: names_of(&said),
                        folder: entry.is_dir(),
                        file: entry.is_file(),
                        size: entry.size(),
                        changed: entry.last_modified().and_then(when),
                        runs: entry.unix_mode().is_some_and(|m| m & 0o111 != 0),
                        locked: entry.encrypted(),
                        said,
                    }
                };
                let go_on = match (open && piece.file, password) {
                    (true, Some(word)) if piece.locked => each(&piece, &mut archive.by_index_decrypt(n, word.as_bytes()).map_err(locked)?)?,
                    (true, None) if piece.locked => return Err(Error::Locked("It is locked with a password.".into())),
                    (true, _) => each(&piece, &mut archive.by_index(n).map_err(broken)?)?,
                    (false, _) => each(&piece, &mut std::io::empty())?,
                };
                if !go_on {
                    break;
                }
            }
        }
        Kind::Tar(how) => {
            let odd = |e: std::io::Error| Error::Invalid(crate::refused::logged("This archive is broken: it could not be read to its end.", &e));
            let mut archive = tar::Archive::new(opened(file, how)?);
            for entry in archive.entries().map_err(odd)? {
                let mut entry = entry.map_err(odd)?;
                let kind = entry.header().entry_type();
                if matches!(kind, tar::EntryType::XGlobalHeader | tar::EntryType::XHeader) {
                    continue;
                }
                let said = String::from_utf8(entry.path_bytes().into_owned()).unwrap_or_else(|e| on_this_disk(e.as_bytes()));
                let piece = Piece {
                    names: names_of(&said),
                    said,
                    folder: kind.is_dir(),
                    file: kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse(),
                    size: entry.size(),
                    changed: entry.header().mtime().ok().map(|s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s.min(1 << 40))),
                    runs: entry.header().mode().is_ok_and(|m| m & 0o111 != 0),
                    locked: false,
                };
                if !each(&piece, &mut entry)? {
                    break;
                }
            }
        }
        Kind::One(how) => {
            let changed = file.metadata().and_then(|m| m.modified()).ok();
            let inner = named::halves(name).0.to_string();
            let piece = Piece { names: Some(vec![inner.clone()]), said: inner, folder: false, file: true, size: 0, changed, runs: false, locked: false };
            each(&piece, &mut *opened(file, how)?)?;
        }
    }
    Ok(())
}

/// Bytes that are no text, as a name of this disk would be written.
fn on_this_disk(bytes: &[u8]) -> String {
    #[cfg(unix)]
    return named::text_of(<OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes));
    #[cfg(not(unix))]
    return String::from_utf8_lossy(bytes).into_owned();
}

fn locked(e: ZipError) -> Error {
    match e {
        ZipError::InvalidPassword => Error::Locked("That is not its password.".into()),
        e => broken(e),
    }
}

fn when(t: zip::DateTime) -> Option<SystemTime> {
    let local = jiff::civil::DateTime::new(t.year() as i16, t.month() as i8, t.day() as i8, t.hour() as i8, t.minute() as i8, t.second() as i8, 0).ok()?;
    SystemTime::try_from(local.to_zoned_datetime(jiff::tz::TimeZone::system()).ok()?).ok()
}

#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = ArchiveEntry)]
pub struct Inner {
    pub path: String,
    pub folder: bool,
    pub size: u64,
    /// When it last changed, in milliseconds since 1970.
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = ArchiveListed)]
pub struct Listed {
    pub entries: Vec<Inner>,
    /// How many more there are.
    pub more: usize,
    pub files: usize,
    /// What the files come to, unpacked, as far as the archive says.
    pub size: u64,
    /// It opens only with a password.
    pub locked: bool,
}

/// What is in an archive.
pub fn contents(root: &Path, path: &str) -> Result<Listed> {
    let place = resolved(root, path)?;
    super::looked_at(&place, path, "file ")?;
    let mut out = Listed::default();
    let began = std::time::Instant::now();
    through(place.folder.open(&place.at)?, At::new("", path).name(), false, None, &mut |piece, _| {
        out.files += usize::from(piece.file);
        out.size += piece.size;
        out.locked |= piece.locked;
        if out.entries.len() < LISTED {
            let changed = piece.changed.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
            out.entries.push(Inner { path: piece.names.as_ref().map_or_else(|| piece.said.clone(), |n| n.join("/")), folder: piece.folder, size: piece.size, modified: changed });
        } else {
            out.more += 1;
        }
        // A large .tar.xz is read from end to end for this.
        Ok(began.elapsed().as_secs() < 20 && out.files < MOST_THINGS)
    })?;
    Ok(out)
}

/* ───────── unpacking ───────── */

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[schema(as = ArchiveToUnpack)]
pub struct ToUnpack {
    /// The archive's path in its place.
    pub path: String,
    /// The folder of that place it is unpacked in. Left out: the one it lies in.
    #[serde(default)]
    pub to_folder: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub work: Option<String>,
}

#[derive(Debug, Default)]
pub struct Unpacked {
    pub entry: Option<Entry>,
    /// What was not made: links, and names that lead out of the archive.
    pub left_out: Vec<String>,
}

/// Unpacks an archive beside itself, or in another folder: what is one folder in it is that folder, and what is several
/// things gets one of the archive's name. Never over anything.
pub fn unpack(places: &Places, here: &Site, wanted: &ToUnpack, going: &Going) -> Result<Unpacked> {
    here.reach(places, &wanted.path)?;
    let archive = At::new(&here.place.id, &wanted.path);
    let folder = wanted.to_folder.as_deref().unwrap_or(archive.parent()).trim_matches('/').to_string();
    here.reach(places, &folder)?;
    let place = resolved(&here.root, &wanted.path)?;
    let held = super::looked_at(&place, &wanted.path, "file ")?.len();
    let to = resolved(&here.root, &folder)?;
    let beside = crate::beneath::half_written_name();
    let to = to.folder.dir(&to.at)?;
    to.make_dir(&beside)?;
    // Whatever happens: what is left under this name is nothing the person knows.
    let made = Made(to.path().join(&beside));
    let mut left_out = Vec::new();
    let mut rest = Rest { free: crate::system::free_bytes(to.path()).map(|f| f.saturating_sub(LEFT_FREE)), held, out: 0, things: 0 };
    going.at(archive.name());
    unpack_to(&made.0, place.folder.open(&place.at)?, archive.name(), wanted.password.as_deref(), &mut left_out, &mut rest, going)?;
    let mut tops: Vec<OsString> = std::fs::read_dir(&made.0)?.filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
    let stem = named::halves(archive.name()).0.to_string();
    let (from, name) = match (tops.pop(), tops.is_empty()) {
        (Some(only), true) => (made.0.join(&only), named::text_of(&only)),
        (Some(_), false) => (made.0.clone(), stem),
        (None, _) => return Err(Error::Invalid("There is nothing in this archive that can be unpacked.".into())),
    };
    let mut path = super::free_path(&here.root, &joined(&folder, &name), "")?;
    let mut tries = 0;
    loop {
        let target = resolved_itself(&here.root, &path)?;
        let source = super::Spot::at(&from)?;
        match source.dir.rename_new(&source.name, &to, target.at.file_name().unwrap_or_default()) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 20 => {
                tries += 1;
                path = super::free_path(&here.root, &path, "")?;
            }
            done => {
                done?;
                break;
            }
        }
    }
    Ok(Unpacked { entry: Some(super::entry(&here.root, &path)?), left_out })
}

/// A folder that goes when it is let go: what was unpacked was taken out of it, or is not wanted.
struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How much may still come out.
struct Rest {
    free: Option<u64>,
    held: u64,
    out: u64,
    things: usize,
}

impl Rest {
    fn take(&mut self, bytes: u64) -> Result<()> {
        self.out += bytes;
        if self.free.is_some_and(|free| self.out > free) {
            return Err(Error::Invalid("There is not enough room on the disk for what is in this archive. Nothing was unpacked.".into()));
        }
        if self.out > LOOKED_AT_FROM && self.out / MOST_TIMES > self.held {
            return Err(Error::Invalid("This archive unpacks to far more than it holds, as one made to fill a disk does. Nothing was unpacked.".into()));
        }
        Ok(())
    }
}

fn unpack_to(folder: &Path, file: File, name: &str, password: Option<&str>, left_out: &mut Vec<String>, rest: &mut Rest, going: &Going) -> Result<()> {
    let top = Beneath::of(folder)?;
    let mut buffer = vec![0; PIECE];
    through(file, name, true, password, &mut |piece, content| {
        going.go_on().map_err(|_| stopped())?;
        rest.things += 1;
        if rest.things > MOST_THINGS {
            return Err(Error::Invalid(format!("There are more than {MOST_THINGS} things in this archive: too many to unpack here. Nothing was unpacked.")));
        }
        let Some(names) = piece.names.as_ref().filter(|_| piece.folder || piece.file) else {
            left_out.push(piece.said.clone());
            return Ok(true);
        };
        let path: PathBuf = names.iter().map(|n| named::name_of(&fit(n))).collect();
        if piece.folder {
            if top.make_dir(&path).is_err() {
                left_out.push(piece.said.clone());
            }
            return Ok(true);
        }
        let (mut out, dir, own) = match made_in(&top, &path) {
            Ok(made) => made,
            Err(e) if cannot_write(&e) => return Err(e.into()),
            Err(why) => {
                tracing::info!("Something in an archive was not made: {why}");
                left_out.push(piece.said.clone());
                return Ok(true);
            }
        };
        loop {
            let read = content.read(&mut buffer).map_err(|e| {
                if piece.locked {
                    Error::Locked("That is not its password.".into())
                } else {
                    Error::Invalid(crate::refused::logged("This archive is broken: what is in it could not be read to the end. Nothing was unpacked.", &e))
                }
            })?;
            if read == 0 {
                break;
            }
            rest.take(read as u64)?;
            out.write_all(&buffer[..read])?;
            going.step(read as u64).map_err(|_| stopped())?;
        }
        if let Some(changed) = piece.changed {
            let _ = out.set_times(std::fs::FileTimes::new().set_modified(changed));
        }
        #[cfg(unix)]
        if piece.runs {
            let _ = out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755));
        }
        #[cfg(not(unix))]
        let _ = piece.runs;
        drop((out, dir, own));
        Ok(true)
    })
}

/// A new file at a path below, by a name like its own when that is taken: two that differ only in their capitals, on a
/// disk that takes them for one.
fn made_in(top: &Beneath, path: &Path) -> std::io::Result<(File, Dir, OsString)> {
    let (dir, name) = top.make_place(path)?;
    let mut name = name.to_os_string();
    for _ in 0..100 {
        match dir.create(&name) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                name = named::name_of(&named::free(&named::text_of(&name), "", |n| dir.look(&named::name_of(n)).is_ok()));
            }
            // A disk of Windows, on another system: it takes fewer letters.
            Err(e) if matches!(e.kind(), std::io::ErrorKind::InvalidInput | std::io::ErrorKind::InvalidFilename) => {
                let fit = named::name_of(&for_windows(&named::text_of(&name)));
                if fit == name {
                    return Err(e);
                }
                name = fit;
            }
            Err(e) => return Err(e),
            Ok(file) => return Ok((file, dir, name)),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// A name that fits this system, and no longer than a disk takes.
fn fit(name: &str) -> String {
    let name = if cfg!(windows) { for_windows(name) } else { name.to_string() };
    if named::long(&name) <= named::LONGEST { name } else { named::shortened(&name) }
}

/// A name without what Windows does not take: `:` would even write into another stream of a file.
fn for_windows(name: &str) -> String {
    let name: String = name.chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control() { '_' } else { c }).collect();
    let name = name.trim_end_matches([' ', '.']);
    let stem = name.split('.').next().unwrap_or("").to_uppercase();
    let numbered = |s: &str| stem.strip_prefix(s).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if name.is_empty() || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") { format!("_{name}") } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn here(dir: &Path) -> (Places, Sites) {
        let home = dir.join("demido");
        std::fs::create_dir_all(&home).unwrap();
        let root = dir.join("work");
        std::fs::create_dir_all(&root).unwrap();
        let places = Places::new(std::sync::Arc::new(crate::db::Db::memory().unwrap()), &home);
        let place = places.add(&root.display().to_string(), Some("Work"), "folder").unwrap();
        (places, Sites::from([("w".to_string(), Site { place, root: root.canonicalize().unwrap(), kept_in: home.join("deleted") })]))
    }
    fn unpacked(places: &Places, sites: &Sites, path: &str, password: Option<&str>) -> Result<Unpacked> {
        unpack(places, &sites["w"], &ToUnpack { path: path.into(), to_folder: None, password: password.map(Into::into), work: None }, &Going::unseen())
    }
    fn names(folder: &Path) -> Vec<String> {
        let mut all: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| named::text_of(&e.unwrap().file_name())).collect();
        all.sort();
        all
    }

    #[test]
    fn what_is_packed_comes_out_as_it_was() {
        let dir = TempDir::new("demido-pack");
        let (places, sites) = here(&dir);
        let work = &sites["w"].root;
        std::fs::create_dir_all(work.join("Trip/día 1/empty")).unwrap();
        std::fs::write(work.join("Trip/día 1/日本.txt"), "words ".repeat(1000)).unwrap();
        std::fs::write(work.join("Trip/photo.jpg"), [7; 5000]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/passwd", work.join("Trip/link")).unwrap();
        let wanted = ToPack { things: vec![At::new("w", "Trip")], to_place: "w".into(), to_folder: String::new(), name: None, work: None };
        let (entry, left_out) = pack_into(&places, &sites, &wanted, &Going::unseen()).unwrap();
        assert_eq!(entry.path, "Trip.zip");
        assert_eq!(left_out, if cfg!(unix) { vec!["Trip/link".to_string()] } else { vec![] });
        // Another beside it gets a name of its own.
        assert_eq!(pack_into(&places, &sites, &wanted, &Going::unseen()).unwrap().0.path, "Trip 2.zip");
        let listed = contents(work, "Trip.zip").unwrap();
        assert_eq!((listed.files, listed.size, listed.more, listed.locked), (2, 11_000, 0, false));
        let out = unpacked(&places, &sites, "Trip.zip", None).unwrap();
        let entry = out.entry.unwrap();
        assert_eq!((entry.path.as_str(), entry.kind.as_str()), ("Trip 2", "folder"));
        assert_eq!(std::fs::read(work.join("Trip 2/día 1/日本.txt")).unwrap(), std::fs::read(work.join("Trip/día 1/日本.txt")).unwrap());
        assert!(work.join("Trip 2/día 1/empty").is_dir() && names(&work.join("Trip 2")) == ["día 1", "photo.jpg"]);
        // Sent as it is made, it is the same archive.
        let mut sent = Vec::new();
        pack_out(&places, &sites, &[At::new("w", "Trip"), At::new("w", "Trip 2/photo.jpg")], &mut sent, &Going::unseen()).unwrap();
        std::fs::write(work.join("sent.zip"), sent).unwrap();
        assert_eq!(unpacked(&places, &sites, "sent.zip", None).unwrap().entry.unwrap().path, "sent");
        assert_eq!(names(&work.join("sent")), ["Trip", "photo.jpg"]);
        assert!(!names(work).iter().any(|n| n.starts_with(".demido")), "{:?}", names(work));
    }

    #[test]
    fn an_archive_made_in_the_folder_it_packs_does_not_hold_itself() {
        let dir = TempDir::new("demido-pack-itself");
        let (places, sites) = here(&dir);
        let work = &sites["w"].root;
        std::fs::create_dir_all(work.join("Trip")).unwrap();
        std::fs::write(work.join("Trip/a.txt"), "a").unwrap();
        for (thing, name) in [("Trip", "Trip/Trip.zip"), ("", "Trip/Work.zip")] {
            let wanted = ToPack { things: vec![At::new("w", thing)], to_place: "w".into(), to_folder: "Trip".into(), name: None, work: None };
            let (entry, left_out) = pack_into(&places, &sites, &wanted, &Going::unseen()).unwrap();
            assert_eq!((entry.path.as_str(), left_out.len()), (name, 0));
            assert!(contents(work, name).unwrap().entries.iter().all(|e| !e.path.contains(".demido")), "{name}");
        }
    }

    fn zip_of(path: &Path, entries: &[(&str, &[u8])], options: SimpleFileOptions) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, bytes) in entries {
            zip.start_file(name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn nothing_of_an_archive_comes_out_of_its_folder() {
        let dir = TempDir::new("demido-unpack-out");
        let (places, sites) = here(&dir);
        let work = &sites["w"].root;
        zip_of(
            &work.join("bad.zip"),
            &[("../out.txt", b"x"), ("/abs/one.txt", b"1"), ("a/../../out.txt", b"x"), ("..\\out.txt", b"x"), ("good/two.txt", b"2"), ("win\\three.txt", b"3")],
            SimpleFileOptions::default(),
        );
        let out = unpacked(&places, &sites, "bad.zip", None).unwrap();
        assert_eq!(out.left_out.len(), 3, "{:?}", out.left_out);
        assert_eq!(names(&work.join("bad")), ["abs", "good", "win"]);
        assert!(!work.join("out.txt").exists() && !dir.join("out.txt").exists());
        // A link in a tar, and a file that is to be written through it.
        let mut tar = tar::Builder::new(File::create(work.join("links.tar")).unwrap());
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_size(0);
        tar.append_link(&mut link, "there", dir.display().to_string()).unwrap();
        let mut file = tar::Header::new_gnu();
        file.set_size(2);
        file.set_mode(0o4755);
        file.set_cksum();
        tar.append_data(&mut file, "there/through.txt", &b"hi"[..]).unwrap();
        tar.finish().unwrap();
        let out = unpacked(&places, &sites, "links.tar", None).unwrap();
        assert_eq!((out.left_out, out.entry.unwrap().path.as_str()), (vec!["there".to_string()], "there"));
        assert!(!dir.join("through.txt").exists() && work.join("there/through.txt").is_file());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(work.join("there/through.txt")).unwrap().permissions()) & 0o7777, 0o755);
    }

    #[test]
    fn every_usual_archive_is_read_and_a_locked_one_with_its_password() {
        let dir = TempDir::new("demido-unpack-kinds");
        let (places, sites) = here(&dir);
        let work = &sites["w"].root;
        let mut tar = tar::Builder::new(Vec::new());
        for name in ["one.txt", "two.txt"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(5);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, &b"hello"[..]).unwrap();
        }
        let tar = tar.into_inner().unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        std::fs::write(work.join("a.tar.gz"), gz.finish().unwrap()).unwrap();
        let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
        bz.write_all(&tar).unwrap();
        std::fs::write(work.join("b.tar.bz2"), bz.finish().unwrap()).unwrap();
        std::fs::write(work.join("c.tar.zst"), zstd::encode_all(&tar[..], 3).unwrap()).unwrap();
        let mut xz = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(3)).unwrap();
        xz.write_all(&tar).unwrap();
        std::fs::write(work.join("d.tar.xz"), xz.finish().unwrap()).unwrap();
        std::fs::write(work.join("e.tar"), &tar).unwrap();
        for (archive, folder) in [("a.tar.gz", "a"), ("b.tar.bz2", "b"), ("c.tar.zst", "c"), ("d.tar.xz", "d"), ("e.tar", "e")] {
            assert_eq!(unpacked(&places, &sites, archive, None).unwrap().entry.unwrap().path, folder);
            assert_eq!(names(&work.join(folder)), ["one.txt", "two.txt"], "{archive}");
            assert_eq!(contents(work, archive).unwrap().files, 2);
        }
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(b"plain").unwrap();
        std::fs::write(work.join("notes.txt.gz"), gz.finish().unwrap()).unwrap();
        assert_eq!(unpacked(&places, &sites, "notes.txt.gz", None).unwrap().entry.unwrap().path, "notes.txt");

        zip_of(&work.join("locked.zip"), &[("s.txt", b"secret"), ("t.txt", b"too")], SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "open"));
        assert!(contents(work, "locked.zip").unwrap().locked);
        assert!(matches!(unpacked(&places, &sites, "locked.zip", None), Err(Error::Locked(_))));
        assert!(matches!(unpacked(&places, &sites, "locked.zip", Some("wrong")), Err(Error::Locked(_))));
        assert_eq!(unpacked(&places, &sites, "locked.zip", Some("open")).unwrap().entry.unwrap().path, "locked");
        assert!(matches!(unpacked(&places, &sites, "one.rar", None), Err(Error::NotFound(_))));
        assert!(!names(work).iter().any(|n| n.starts_with(".demido")));
    }

    #[test]
    fn a_broken_one_and_a_stopped_one_leave_nothing() {
        let dir = TempDir::new("demido-unpack-broken");
        let (places, sites) = here(&dir);
        let work = &sites["w"].root;
        zip_of(&work.join("a.zip"), &[("one.txt", &[1; 50_000]), ("two.txt", &[2; 50_000])], SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored));
        let mut bytes = std::fs::read(work.join("a.zip")).unwrap();
        bytes[60_000] ^= 0xFF;
        std::fs::write(work.join("b.zip"), bytes).unwrap();
        assert!(unpacked(&places, &sites, "b.zip", None).is_err());
        let events = std::sync::Arc::new(crate::events::EventLog::new(std::sync::Arc::new(crate::db::Db::memory().unwrap())));
        let works = std::sync::Arc::new(super::super::work::Works::default());
        let going = works.begin(Some("w"), "unpack", &events).unwrap();
        works.stop("w");
        let done = unpack(&places, &sites["w"], &ToUnpack { path: "a.zip".into(), to_folder: None, password: None, work: None }, &going);
        assert!(matches!(done, Err(Error::Stopped(_))));
        assert_eq!(names(work), ["a.zip", "b.zip"]);
        let mut rest = Rest { free: None, held: 1000, out: 0, things: 0 };
        assert!(rest.take(LOOKED_AT_FROM).is_ok() && rest.take(1).is_err());
        assert!(Rest { free: Some(10), held: 1000, out: 0, things: 0 }.take(11).is_err());
    }

    #[test]
    fn names_of_other_systems_are_read_and_fit() {
        assert_eq!(for_windows("a:b?.txt"), "a_b_.txt");
        assert_eq!((for_windows("con.txt").as_str(), for_windows("end. ").as_str(), for_windows("com1").as_str(), for_windows("command").as_str()), ("_con.txt", "end", "_com1", "command"));
        let (word, _, _) = encoding_rs::SHIFT_JIS.encode("写真とメモの一覧表.txt");
        let letters = letters_of(std::iter::once(&*word));
        assert_eq!(name_text(&word, letters), "写真とメモの一覧表.txt");
        assert_eq!(name_text("é".as_bytes(), letters), "é");
        assert!((named::LONGEST - 1..=named::LONGEST).contains(&named::long(&fit(&"é".repeat(300)))));
    }
}
