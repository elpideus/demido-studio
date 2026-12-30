//! A session's folder, as the person sees it in the window (brief 4.24): what is in it, and each file, to
//! look at and, for text, to save (DECISIONS Q1 to Q6).
//!
//! Only inside the session's folder: every path is checked the way the tools check theirs
//! (`tools::files::placed`), so `..`, an absolute path elsewhere or a link that leads out is refused before
//! anything is opened. What passed is then opened from the folder itself, held open (`crate::beneath`): a server a
//! model left running there cannot put a link in its way.
//!
//! A file is given back as what it is, with one exception made for safety: whatever a browser would run as
//! a page (HTML, XML, JavaScript) is sent as plain text, and every file goes with `nosniff` and a `sandbox`
//! policy. An SVG is sent as a picture: in an `<img>` it runs nothing, and opened by itself the policy holds
//! it. The files are served from the same address as Demido's own API, which the person's sign-in opens; a
//! page in their folder that ran there could act on Demido as them.

pub mod bring;
pub mod kinds;
pub mod letters;
pub mod lists;
pub mod named;
pub mod order;
pub mod outside;
pub mod pack;
pub mod search;
pub mod site;
pub mod small;
pub mod undo;
pub mod work;

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::beneath::{Beneath, Dir};
use crate::tools::files::{Placed, placed_exactly, placed_itself};
use crate::{Error, Result};

use named::for_the_eye as said;
use work::Going;

/// A file that was being written this long ago is written no more.
const LEFT_BEHIND: std::time::Duration = std::time::Duration::from_secs(2 * 24 * 3600);

/// So many files of a folder whose names do not say what they are are looked into; in a folder of more, the others are
/// taken for what their endings say, and looked into when they are opened.
const LOOKED_INTO: usize = 1_000;

/// The largest text file that has a version and can be saved from the window: 8 MB.
pub const MOST_SAVED: u64 = 8_000_000;

/// What the window shows a file as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Markdown,
    Html,
    Text,
    Image,
    Svg,
    Pdf,
    Video,
    Audio,
    Other,
}

impl Kind {
    /// Markdown, a page or other text: what can be edited.
    pub fn is_text(self) -> bool {
        matches!(self, Kind::Markdown | Kind::Html | Kind::Text)
    }

    pub fn word(self) -> &'static str {
        match self {
            Kind::Markdown => "markdown",
            Kind::Html => "html",
            Kind::Text => "text",
            Kind::Image => "image",
            Kind::Svg => "svg",
            Kind::Pdf => "pdf",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Other => "other",
        }
    }

    /// The type it is sent with. Nothing a browser would run as a page.
    pub fn content_type(self, ext: &str) -> &'static str {
        match self {
            Kind::Markdown | Kind::Html | Kind::Text => "text/plain; charset=utf-8",
            Kind::Svg => "image/svg+xml",
            Kind::Pdf => "application/pdf",
            Kind::Image => match ext {
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "webp" => "image/webp",
                "avif" => "image/avif",
                "bmp" => "image/bmp",
                "ico" => "image/x-icon",
                "tif" | "tiff" => "image/tiff",
                _ => "application/octet-stream",
            },
            Kind::Video => match ext {
                "mp4" | "m4v" => "video/mp4",
                "webm" => "video/webm",
                "mov" => "video/quicktime",
                "ogv" => "video/ogg",
                _ => "application/octet-stream",
            },
            Kind::Audio => match ext {
                "mp3" => "audio/mpeg",
                "wav" => "audio/wav",
                "ogg" | "oga" => "audio/ogg",
                "opus" => "audio/opus",
                "flac" => "audio/flac",
                "m4a" | "aac" => "audio/mp4",
                _ => "application/octet-stream",
            },
            Kind::Other => "application/octet-stream",
        }
    }
}

/// What a file is shown as, by its name alone. `None`: its name does not say.
pub fn kind_by_name(path: &Path) -> Option<Kind> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    Some(match ext.as_str() {
        "md" | "markdown" | "mdx" => Kind::Markdown,
        "html" | "htm" | "xhtml" => Kind::Html,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico" | "tif" | "tiff" => Kind::Image,
        "svg" => Kind::Svg,
        "pdf" => Kind::Pdf,
        "mp4" | "m4v" | "webm" | "mov" | "ogv" => Kind::Video,
        "mp3" | "wav" | "ogg" | "oga" | "opus" | "flac" | "m4a" | "aac" => Kind::Audio,
        _ => return None,
    })
}

/// What a file is shown as: by its name, and for a name that says nothing, by whether its start is text.
pub fn kind_of(path: &Path) -> Kind {
    kind_by_name(path).unwrap_or_else(|| kind_by_start(File::open(path).ok()))
}

/// The same for a file of a folder held open.
fn kind_in(folder: &Beneath, at: &Path) -> Kind {
    kind_by_name(at).unwrap_or_else(|| kind_by_start(folder.open(at).ok()))
}

/// Text is valid UTF-8 without a zero byte, in its first 8 kB.
fn kind_by_start(file: Option<File>) -> Kind {
    let mut start = vec![0u8; 8192];
    let read = file.and_then(|mut f| std::io::Read::read(&mut f, &mut start).ok()).unwrap_or(0);
    start.truncate(read);
    let text = !start.contains(&0) && (std::str::from_utf8(&start).is_ok() || std::str::from_utf8(&start[..start.len().saturating_sub(3)]).is_ok());
    if text { Kind::Text } else { Kind::Other }
}

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq, Serialize, ToSchema)]
#[schema(as = FolderEntry)]
pub struct Entry {
    pub name: String,
    /// From the session's folder, with `/` between the parts.
    pub path: String,
    /// `folder` or `file`.
    pub kind: String,
    /// For a file: what the window shows it as (`markdown`, `html`, `text`, `image`, `svg`, `pdf`, `video`,
    /// `audio`, `other`). None where nobody looked: in a folder of thousands, a file whose name does not say.
    pub shown_as: Option<String>,
    /// Bytes, for a file.
    pub size: u64,
    /// When it last changed, in milliseconds since 1970.
    pub modified: Option<i64>,
    /// It is a link to what is shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link: bool,
}

impl Entry {
    pub fn is_folder(&self) -> bool {
        self.kind == "folder"
    }
}

/// What is in one folder of a session's folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
pub struct Listing {
    /// The session's folder, its full path.
    pub folder: String,
    /// The folder listed, from the session's folder (`` for itself).
    pub path: String,
    /// Folders first, then files, each in the order asked for. In a large folder a part of them: ask for the next with
    /// `from`, and the same `mark`.
    pub entries: Vec<Entry>,
    /// How many more there are after these.
    pub more: usize,
    /// How many there are in all, how many of them are folders, and what the files hold.
    pub all: usize,
    pub folders: usize,
    pub size: u64,
    /// Changes when anything in the list does. A request that names it is answered with `same` and no entries.
    pub mark: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub same: bool,
}

impl Listing {
    /// A part of it: from the `from`th entry on, `most` of them.
    pub fn part(&self, from: usize, most: usize) -> Listing {
        let from = from.min(self.entries.len());
        let to = from.saturating_add(most).min(self.entries.len());
        Listing { entries: self.entries[from..to].to_vec(), more: self.entries.len() - to, folder: self.folder.clone(), path: self.path.clone(), mark: self.mark.clone(), ..*self }
    }

    /// Only that nothing changed.
    pub fn unchanged(&self) -> Listing {
        Listing { entries: Vec::new(), more: 0, same: true, folder: self.folder.clone(), path: self.path.clone(), mark: self.mark.clone(), ..*self }
    }
}

/// A path inside the folder, as given in a request: `` is the folder itself. Links on it are followed. Taken letter for
/// letter: a name may begin or end with a space.
fn resolved(folder: &Path, path: &str) -> Result<Placed> {
    placed_exactly(folder, path.trim_start_matches('/')).map_err(|why| Error::Invalid(format!("{why}.")))
}

/// The same for the thing itself: a link at its end is the link.
fn resolved_itself(folder: &Path, path: &str) -> Result<Placed> {
    placed_itself(folder, path.trim_start_matches('/')).map_err(|why| Error::Invalid(format!("{why}.")))
}

/// What is at a path, or that there is nothing there, in words.
fn looked_at(place: &Placed, path: &str, what: &str) -> Result<Metadata> {
    place.folder.look(&place.at).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Error::NotFound(format!("There is no {what}\"{}\" in the folder.", said(path))),
        _ => e.into(),
    })
}

/// When a file last changed, in milliseconds since 1970.
fn modified_of(meta: &Metadata) -> Option<i64> {
    meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64)
}

/// Something in a folder, as the window is given it. A link is shown for what it leads to.
fn entry_of(place: &Placed) -> Result<Entry> {
    let (dir, name) = place.folder.place(&place.at)?;
    entry_in(place.folder.path(), &dir, name, place.shown(), &mut 1)
}

/// The same by its name in a folder held open. `look`: how many files may still be looked into to know what they are.
fn entry_in(root: &Path, dir: &Dir, name: &OsStr, path: String, look: &mut usize) -> Result<Entry> {
    let mut meta = dir.look(name)?;
    let link = meta.is_symlink();
    let led_to = if link { placed_exactly(root, &path).ok() } else { None };
    if let Some(real) = &led_to {
        meta = real.folder.look(&real.at)?;
    }
    // What it is follows from the file itself where it is a link: `notes` may lead to `notes.md`.
    let real_name = led_to.as_ref().and_then(|real| real.at.file_name()).unwrap_or(name);
    let shown_as = (!meta.is_dir()).then(|| match kind_by_name(Path::new(real_name)) {
        Some(kind) => Some(kind),
        None if *look > 0 => {
            *look -= 1;
            Some(kind_by_start(match &led_to {
                Some(real) => real.folder.open(&real.at).ok(),
                None => dir.open(name).ok(),
            }))
        }
        None => kinds::guess(&real_name.to_string_lossy()),
    });
    Ok(Entry {
        name: named::text_of(name),
        path,
        kind: if meta.is_dir() { "folder" } else { "file" }.into(),
        shown_as: shown_as.flatten().map(|kind| kind.word().to_string()),
        size: if meta.is_dir() { 0 } else { meta.len() },
        modified: modified_of(&meta),
        link,
    })
}

/// What is in a folder of the session's folder: all of it, by name.
pub fn list(folder: &Path, path: &str) -> Result<Listing> {
    list_as(folder, path, true, order::Order::default(), |_| true)
}

/// What is in a folder: all of it, whole and in the order asked for. `hidden`: with what begins with a dot. `shows` says
/// of a real path whether it is shown at all.
pub fn list_as(folder: &Path, path: &str, hidden: bool, order: order::Order, shows: impl Fn(&Path) -> bool) -> Result<Listing> {
    let place = resolved(folder, path)?;
    let not_one = || Error::NotFound(format!("\"{}\" is not a folder in the folder.", said(path)));
    let dir = place.folder.dir(&place.at).map_err(|e| if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) { not_one() } else { e.into() })?;
    let listed = if place.at.as_os_str().is_empty() { String::new() } else { place.shown() };
    let (root, mut look) = (place.folder.path(), LOOKED_INTO);
    let mut entries: Vec<Entry> = Vec::new();
    for found in dir.entries()? {
        let name = found.file_name();
        if crate::beneath::is_half_written(&name) {
            // Left by a computer that went off in the middle of it: what it was to be is where it came from.
            if found.metadata().is_ok_and(|m| touched(&m).is_some_and(|t| t.elapsed().is_ok_and(|since| since > LEFT_BEHIND))) {
                let _ = dir.remove(&name);
            }
            continue;
        }
        if (!hidden && name.as_encoded_bytes().starts_with(b".")) || !shows(&dir.path().join(&name)) {
            continue;
        }
        let text = named::text_of(&name);
        let path = if listed.is_empty() { text } else { format!("{listed}/{text}") };
        // A link is shown only if what it leads to is inside the folder.
        if found.file_type().is_ok_and(|kind| kind.is_symlink()) && resolved(folder, &path).is_err() {
            continue;
        }
        entries.extend(entry_in(root, &dir, &name, path, &mut look).ok());
    }
    order::sort(&mut entries, order);
    let mut mark = std::hash::DefaultHasher::new();
    for e in &entries {
        std::hash::Hash::hash(&(&e.name, &e.kind, e.size, e.modified, e.link), &mut mark);
    }
    Ok(Listing {
        folder: root.display().to_string(),
        path: listed,
        more: 0,
        all: entries.len(),
        folders: entries.iter().filter(|e| e.is_folder()).count(),
        size: entries.iter().map(|e| e.size).sum(),
        mark: format!("{:016x}", std::hash::Hasher::finish(&mark)),
        same: false,
        entries,
    })
}

/// When something was last written, or given its name or its date. Not the time it says it changed: a copy has that of
/// what it is a copy of, from years ago.
fn touched(meta: &Metadata) -> Option<std::time::SystemTime> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(u64::try_from(meta.ctime()).ok()?))
    }
    #[cfg(not(unix))]
    {
        meta.created().ok()
    }
}

/// All that is in a folder, counted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, ToSchema)]
#[schema(as = FolderCounted)]
pub struct Counted {
    pub files: u64,
    pub folders: u64,
    /// What the files hold, in bytes.
    pub size: u64,
    /// Not everything: it was stopped, took too long, or some folders do not open.
    pub part: bool,
}

/// How long a folder is counted.
const COUNTED_FOR: std::time::Duration = std::time::Duration::from_secs(120);

/// Counts all that is in a folder and below it. Links are not followed.
pub fn count(folder: &Path, path: &str, going: &Going) -> Result<Counted> {
    let place = resolved(folder, path)?;
    let (began, mut out) = (std::time::Instant::now(), Counted::default());
    let mut waiting = vec![place.at.clone()];
    while let Some(at) = waiting.pop() {
        let Ok(entries) = place.folder.dir(&at).and_then(|dir| dir.entries()) else {
            out.part = true;
            continue;
        };
        for entry in entries {
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => {
                    out.folders += 1;
                    waiting.push(at.join(entry.file_name()));
                }
                Ok(meta) => {
                    out.files += 1;
                    out.size += meta.len();
                    let _ = going.step(meta.len());
                }
                Err(_) => out.part = true,
            }
        }
        if going.stopped() || began.elapsed() > COUNTED_FOR {
            out.part = true;
            break;
        }
    }
    Ok(out)
}

/// A whole path as people write it: without the `\\?\` that Windows's own begin with.
pub fn as_written(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    text.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(text)
}

/// Where a path really is, its links followed: for whoever must know what it leads to.
pub fn real(folder: &Path, path: &str) -> Result<std::path::PathBuf> {
    resolved(folder, path).map(|place| place.path())
}

/// The same for the thing itself.
pub fn real_itself(folder: &Path, path: &str) -> Result<std::path::PathBuf> {
    resolved_itself(folder, path).map(|place| place.path())
}

/// Whether anything has this path, a link that leads nowhere too.
pub fn is_there(folder: &Path, path: &str) -> Result<bool> {
    let place = resolved_itself(folder, path)?;
    match place.folder.look(&place.at) {
        Ok(_) => Ok(true),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// What has a path already, told by that path, which may go through a link; none when nothing has it.
pub fn there(folder: &Path, path: &str) -> Result<Option<Entry>> {
    if !is_there(folder, path)? {
        return Ok(None);
    }
    let path = path.trim_matches('/').to_string();
    Ok(Some(match entry(folder, &path) {
        Ok(found) => Entry { path, ..found },
        // A link whose end is away, or outside: it is there, and what it is nobody can say.
        Err(_) => Entry { name: path.rsplit('/').next().unwrap_or(&path).into(), path, kind: "file".into(), shown_as: None, size: 0, modified: None, link: true },
    }))
}

/// The names of all there is in a folder, those with a dot too.
pub(crate) fn names_in(folder: &Path, path: &str) -> Result<Vec<String>> {
    let place = resolved_itself(folder, path)?;
    Ok(place.folder.dir(&place.at)?.entries()?.iter().map(|e| named::text_of(&e.file_name())).collect())
}

/// What something holds, its links not followed.
pub(crate) fn weight(folder: &Path, path: &str) -> u64 {
    resolved_itself(folder, path).ok().and_then(|place| Spot::of(&place).ok()).map_or(0, |spot| spot.size())
}

/// Removes a folder with nothing in it; false when there is something, or it is none.
pub(crate) fn remove_empty(folder: &Path, path: &str) -> Result<bool> {
    let place = resolved_itself(folder, path)?;
    let (dir, name) = place.folder.place(&place.at)?;
    if !dir.look(name)?.is_dir() || !dir.dir(name)?.entries()?.is_empty() {
        return Ok(false);
    }
    dir.remove_dir(name)?;
    Ok(true)
}

/// One thing of a folder, looked at by itself.
pub fn entry(folder: &Path, path: &str) -> Result<Entry> {
    let place = resolved_itself(folder, path)?;
    if place.at.as_os_str().is_empty() {
        return Ok(Entry {
            name: String::new(),
            path: String::new(),
            kind: "folder".into(),
            shown_as: None,
            size: 0,
            modified: place.folder.look(&place.at).ok().as_ref().and_then(modified_of),
            link: false,
        });
    }
    looked_at(&place, path, "")?;
    entry_of(&place)
}

/// A file of the session's folder, opened to be sent.
#[derive(Debug)]
pub struct Opened {
    pub file: File,
    pub size: u64,
    pub kind: Kind,
    pub content_type: &'static str,
    pub modified: Option<std::time::SystemTime>,
}

/// Opens a file of the session's folder to be looked at.
pub fn open(folder: &Path, path: &str) -> Result<Opened> {
    let place = resolved(folder, path)?;
    if looked_at(&place, path, "file ")?.is_dir() {
        return Err(Error::Invalid(format!("\"{}\" is a folder.", said(path))));
    }
    let file = place.folder.open(&place.at)?;
    let meta = file.metadata()?;
    let kind = kind_in(&place.folder, &place.at);
    let ext = place.at.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    Ok(Opened { size: meta.len(), content_type: kind.content_type(&ext), kind, modified: meta.modified().ok(), file })
}

/// A `Range` that asks for bytes the file does not have, or that cannot be read.
#[derive(Debug, PartialEq, Eq)]
pub struct NotInFile;

/// The part of a file a `Range` header asks for (`bytes=start-end`, one range), as start and length.
/// `None`: the whole file.
pub fn range(header: Option<&str>, size: u64) -> std::result::Result<Option<(u64, u64)>, NotInFile> {
    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else { return Ok(None) };
    if spec.contains(',') {
        return Ok(None);
    }
    let number = |s: &str| s.parse::<u64>().map_err(|_| NotInFile);
    let (from, to) = spec.split_once('-').ok_or(NotInFile)?;
    let (start, end) = match (from.trim(), to.trim()) {
        ("", last) => (size.saturating_sub(number(last)?), size.saturating_sub(1)),
        (from, "") => (number(from)?, size.saturating_sub(1)),
        (from, to) => (number(from)?, number(to)?.min(size.saturating_sub(1))),
    };
    if size == 0 || start > end || start >= size {
        return Err(NotInFile);
    }
    Ok(Some((start, end - start + 1)))
}

/// A mark for what a file holds, which changes whenever it does: the start of its SHA-256, as an HTTP
/// entity tag. Not the time it changed: two saves in one second, on a disk that keeps whole seconds, would
/// have the same time and the same size.
pub fn version_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    version_from(&Sha256::digest(bytes))
}

/// The same, from the SHA-256 of what is in the file.
pub(crate) fn version_from(sha256: &[u8]) -> String {
    format!("\"{}\"", sha256[..16].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// A text file, once saved.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Saved {
    pub path: String,
    pub size: u64,
    /// When it last changed, in milliseconds since 1970.
    pub modified: Option<i64>,
    /// What it holds now, as `ETag` gives it: the next save says it replaces this.
    pub version: String,
}

/// Writes `text` over a text file of the session's folder, if it still holds what the person opened.
///
/// `replaces` is the `If-Match` of the request: the version the person opened, or `*` for whatever is
/// there. When the file has changed since (the model or another program wrote it), nothing is written.
/// The text is written beside the file and then moved into place, so that a file is never left half
/// written; it keeps its permissions, and its line ends (`letters`).
pub fn save(folder: &Path, path: &str, text: &[u8], replaces: &str) -> Result<Saved> {
    // A link (to a file inside the folder: `resolved` saw to that) is saved through, as an editor does,
    // not replaced by a file of its own.
    let file = resolved(folder, path)?;
    let meta = looked_at(&file, path, "file ")?;
    if meta.is_dir() {
        return Err(Error::Invalid(format!("\"{}\" is a folder.", said(path))));
    }
    if !kind_in(&file.folder, &file.at).is_text() {
        return Err(Error::Invalid(format!("\"{}\" is not a text file. Only text is edited here.", said(path))));
    }
    if text.len() as u64 > MOST_SAVED {
        return Err(Error::Invalid(format!("That is more than {} MB, the most saved from here.", MOST_SAVED / 1_000_000)));
    }
    if std::str::from_utf8(text).is_err() {
        return Err(Error::Invalid("That text is not UTF-8, so it was not saved.".into()));
    }
    let any = replaces.split(',').any(|v| v.trim() == "*");
    if meta.len() > MOST_SAVED {
        return Err(Error::Invalid(format!("\"{}\" is larger than {} MB, so it is not edited here.", said(path), MOST_SAVED / 1_000_000)));
    }
    let was = file.folder.read(&file.at)?;
    if !any {
        let now = version_of(&was);
        if !replaces.split(',').any(|v| v.trim() == now) {
            return Err(Error::Changed(format!("\"{}\" changed after it was opened (the model or another program wrote it), so it was not saved. Open it again to see what changed.", said(path))));
        }
    }
    let text = letters::as_written(&was, text)?;
    file.folder.write(&file.at, &text)?;
    let meta = file.folder.look(&file.at)?;
    Ok(Saved { path: path.trim_start_matches('/').to_string(), size: meta.len(), modified: modified_of(&meta), version: version_of(&text) })
}

/// Puts text into the session's folder as a file, as the person asks: a file a model gave (an artifact),
/// kept on disk. A file that is there is replaced only when `replace` says so; the folders on the way are
/// made. Only inside the session's folder.
pub fn put(folder: &Path, path: &str, text: &[u8], replace: bool) -> Result<Entry> {
    let path = path.trim_start_matches('/');
    if path.trim().is_empty() {
        return Err(Error::Invalid("Name the file it goes in.".into()));
    }
    // A link that is there is written through, to its file inside the folder.
    let file = resolved(folder, path)?;
    match file.folder.look(&file.at) {
        Ok(there) if there.is_dir() => return Err(Error::Invalid(format!("\"{}\" is a folder.", said(path)))),
        Ok(_) if !replace => return Err(Error::Busy(format!("There is a file \"{}\" in the folder already.", said(path)))),
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    file.folder.write(&file.at, text)?;
    entry_of(&file)
}

/// Renames a file or a folder of the session's folder, as the person asks: both names inside it, and the new
/// one not taken. The folders on the way to the new name are made.
pub fn rename(folder: &Path, from: &str, to: &str) -> Result<Entry> {
    across(folder, from, folder, to, false, &Going::unseen())
}

/// Whether what has a name in a folder is the very thing that is to be given it: "notes.md" becomes "Notes.md", on a disk
/// that takes the two for one name.
fn is_itself(old: &Placed, new: &Placed) -> bool {
    if old.at.parent() != new.at.parent() || old.at == new.at || old.folder.path() != new.folder.path() {
        return false;
    }
    let Ok((dir, name)) = new.folder.place(&new.at) else { return false };
    let (Ok(one), Ok(other), Ok(false)) = (old.folder.look(&old.at), dir.look(name), dir.has_exactly(name)) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (one.dev(), one.ino()) == (other.dev(), other.ino())
    }
    #[cfg(not(unix))]
    {
        let small = |p: &Placed| p.at.to_string_lossy().to_lowercase();
        one.len() == other.len() && small(old) == small(new)
    }
}

/// A file or a folder the person deleted in the window, kept for a while so that it can be put back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = FileDeleted)]
pub struct Deleted {
    /// Empty when it was deleted for good: nothing is kept.
    pub id: String,
    /// Where it was, from the session's folder.
    pub path: String,
    /// Its size; a folder's is what all its files hold.
    pub size: u64,
    /// When it was deleted, in milliseconds since 1970.
    pub at: i64,
    /// `file` or `folder`.
    #[serde(default = "a_file")]
    pub kind: String,
    /// False when the person deleted it for good: there is nothing to put back.
    #[serde(default = "kept_by_default")]
    pub kept: bool,
}

fn a_file() -> String {
    "file".into()
}

fn kept_by_default() -> bool {
    true
}

/// How long a deleted file or folder is kept: 30 days.
pub const KEPT_DELETED_MS: i64 = 30 * 24 * 3600 * 1000;

/// The most that is copied to be kept when what is deleted is on another disk than Demido's own folder (where
/// it would otherwise only be moved): 1 GB. Beyond it the person deletes it for good, or moves it themselves.
pub const KEPT_ACROSS_DISKS: u64 = 1 << 30;

/// How long what is deleted may take to be copied there.
const MADE_WITHIN_MS: i64 = 3600 * 1000;

/// Something by its name in a folder held open: what is moved or copied, or where it goes.
pub(crate) struct Spot {
    dir: Dir,
    name: OsString,
}

impl Spot {
    /// By its path, in a folder that is there: Demido's own places, where nobody puts links.
    pub(crate) fn at(path: &Path) -> std::io::Result<Self> {
        let none = || std::io::Error::new(ErrorKind::InvalidInput, "that is no place for a file");
        let name = path.file_name().ok_or_else(none)?.to_os_string();
        Ok(Self { dir: Beneath::of(path.parent().ok_or_else(none)?)?.dir(Path::new(""))?, name })
    }

    /// In a session's folder.
    fn of(place: &Placed) -> std::io::Result<Self> {
        let (dir, name) = place.folder.place(&place.at)?;
        Ok(Self { dir, name: name.to_os_string() })
    }

    /// The same, the folders on the way made.
    fn made(place: &Placed) -> std::io::Result<Self> {
        let (dir, name) = place.folder.make_place(&place.at)?;
        Ok(Self { dir, name: name.to_os_string() })
    }

    fn remove(&self) -> std::io::Result<()> {
        self.dir.remove(&self.name)
    }

    /// What it holds, its links not followed.
    fn size(&self) -> u64 {
        size_of(&self.dir, &self.name)
    }
}

fn size_of(dir: &Dir, name: &OsStr) -> u64 {
    match dir.look(name) {
        Ok(meta) if meta.is_dir() => dir.dir(name).and_then(|own| Ok(own.entries()?.iter().map(|e| size_of(&own, &e.file_name())).sum())).unwrap_or(0),
        Ok(meta) if meta.is_file() => meta.len(),
        _ => 0,
    }
}

/// Something that was copied, as it was just before it was read.
struct Was {
    kind: std::fs::FileType,
    size: u64,
    changed: Option<std::time::SystemTime>,
    /// What was in it, when it is a folder.
    held: Vec<(OsString, Was)>,
}

impl Was {
    fn of(meta: &Metadata) -> Self {
        Self { kind: meta.file_type(), size: meta.len(), changed: meta.modified().ok(), held: Vec::new() }
    }

    /// Whether it is so still. A folder is, whatever is in it.
    fn is(&self, now: &Metadata) -> bool {
        self.kind == now.file_type() && (now.is_dir() || (self.size == now.len() && self.changed == now.modified().ok()))
    }
}

/// Copies a file or a folder with all it holds: a link is copied as a link, never followed; permissions and
/// the time each last changed (which Files shows) are kept. Says what was copied.
fn copy_tree(from: &Dir, name: &OsStr, to: &Dir, as_name: &OsStr, going: &Going) -> std::io::Result<Was> {
    going.go_on()?;
    let meta = from.look(name)?;
    let mut was = Was::of(&meta);
    if meta.is_symlink() {
        to.link_like(as_name, &from.read_link(name)?, &meta)?;
        return Ok(was);
    }
    if meta.is_dir() {
        let (source, copy) = (from.dir(name)?, to.make_dir(as_name)?);
        for entry in source.entries()? {
            let name = entry.file_name();
            let held = copy_tree(&source, &name, &copy, &name, going)?;
            was.held.push((name, held));
        }
    } else if meta.is_file() {
        // On the disk before the one it is a copy of may go.
        to.copy_in_for_good(as_name, &mut from.open(name)?, &mut |bytes| going.step(bytes))?;
    } else {
        // A pipe or a socket is of the program that made it, and holds nothing.
        return Ok(was);
    }
    to.set_like(as_name, &meta)?;
    Ok(was)
}

/// Takes away what was copied, and only that: what came there since, or is not what it was, is nowhere else, and stays.
/// How many such things there are.
fn take_away(from: &Dir, name: &OsStr, was: &Was) -> std::io::Result<usize> {
    let now = match from.look(name) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        now => now?,
    };
    if !was.is(&now) {
        return Ok(1);
    }
    if !now.is_dir() {
        return from.remove_file(name).map(|_| 0);
    }
    let own = from.dir(name)?;
    let mut stays = 0;
    for (name, was) in &was.held {
        stays += take_away(&own, name, was)?;
    }
    let known: std::collections::HashSet<&OsString> = was.held.iter().map(|(name, _)| name).collect();
    stays += own.entries()?.iter().filter(|e| !known.contains(&e.file_name())).count();
    if stays == 0 {
        drop(own);
        from.remove_dir(name)?;
    }
    Ok(stays)
}

/// Copies a file or a folder with all it holds, or nothing: what was half copied is removed.
fn copy_whole(from: &Spot, to: &Spot, going: &Going) -> Result<Was> {
    if to.dir.look(&to.name).is_ok() {
        return Err(std::io::Error::from(ErrorKind::AlreadyExists).into());
    }
    going.more(from.size());
    copy_tree(&from.dir, &from.name, &to.dir, &to.name, going).map_err(|e| {
        let _ = to.remove();
        if going.stopped() { stopped() } else { e.into() }
    })
}

/// The person stopped it.
pub(crate) fn stopped() -> Error {
    Error::Stopped("You stopped it.".into())
}

/// Moves a file or a folder, across disks too, by copying: the session's folder and Demido's own may be on
/// different ones. Never over something that is there. Copying across disks stops at `most` (409); what was half copied
/// is removed.
fn move_tree(from: &Spot, to: &Spot, most: Option<u64>, going: &Going) -> Result<()> {
    match from.dir.rename_new(&from.name, &to.dir, &to.name) {
        Ok(()) => Ok(()),
        // Copying would only make a second one: the first could not be taken away.
        Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) || (cfg!(unix) && matches!(e.kind(), ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem)) => {
            Err(e.into())
        }
        // Open in another program, which Windows keeps in its place.
        Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => Err(e.into()),
        Err(_) => carry_across(from, to, most, going),
    }
}

fn carry_across(from: &Spot, to: &Spot, most: Option<u64>, going: &Going) -> Result<()> {
    if let Some(most) = most {
        let size = from.size();
        if size > most {
            return Err(Error::Busy(format!(
                "It holds {} and is on another disk than Demido's own folder: too much to copy there and keep. Delete it for good, or move it out yourself.",
                crate::tools::files::sized(size)
            )));
        }
    }
    let was = copy_whole(from, to, going)?;
    match take_away(&from.dir, &from.name, &was) {
        Ok(0) => Ok(()),
        Ok(n) => Err(Error::Invalid(format!(
            "It is at its new place. {} at the old one while it was copied, and {} left there, so that nothing is lost.",
            if n == 1 { "One thing came or changed".to_string() } else { format!("{n} things came or changed") },
            if n == 1 { "is" } else { "are" }
        ))),
        Err(e) => Err(Error::Invalid(format!("It is at its new place whole, but could not be taken away from the old one: {}.", crate::error::of_a_file(&e)))),
    }
}

/// Moves something from one place to another, or copies it: all there is in it, hidden files and links too, and the
/// first one goes only once the other is whole. A link is moved as the link it is. Never over something that is there.
pub fn across(folder: &Path, from: &str, to_folder: &Path, to: &str, copy: bool, going: &Going) -> Result<Entry> {
    let (from, to) = (from.trim_start_matches('/'), to.trim_start_matches('/'));
    let (old, new) = (resolved_itself(folder, from)?, resolved_itself(to_folder, to)?);
    if old.at.as_os_str().is_empty() || new.at.as_os_str().is_empty() {
        return Err(Error::Invalid("Name what moves, and where to.".into()));
    }
    looked_at(&old, from, "")?;
    match new.folder.look(&new.at) {
        Ok(_) if !copy && is_itself(&old, &new) => {
            let (dir, name) = old.folder.place(&old.at)?;
            dir.rename(name, &dir, new.at.file_name().unwrap_or(name))?;
            return entry_of(&new);
        }
        Ok(_) => return Err(Error::Busy(format!("There is a \"{}\" there already.", said(to)))),
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    if new.path().starts_with(old.path()) {
        return Err(Error::Invalid(format!("\"{}\" cannot go inside itself.", said(from))));
    }
    let (source, target) = (Spot::of(&old)?, Spot::made(&new)?);
    if copy {
        copy_whole(&source, &target, going)?;
    } else {
        move_tree(&source, &target, None, going)?;
    }
    entry_of(&new)
}

/// Deletes a file or a folder of the session's folder, as the person asks: it is moved into `kept_in`
/// (Demido's own place for the session's deleted files) and kept there for 30 days, to be put back; or,
/// `for_good`, removed with nothing kept. Not the session's folder itself. Of a link the link goes, and what it leads to
/// stays.
pub fn delete(folder: &Path, path: &str, kept_in: &Path, for_good: bool) -> Result<Deleted> {
    delete_with(folder, path, kept_in, for_good, &Going::unseen())
}

pub(crate) fn delete_with(folder: &Path, path: &str, kept_in: &Path, for_good: bool, going: &Going) -> Result<Deleted> {
    let target = resolved_itself(folder, path)?;
    if target.at.as_os_str().is_empty() {
        return Err(Error::Invalid("The folder itself is not deleted here.".into()));
    }
    let meta = target.folder.look(&target.at).map_err(|_| Error::NotFound(format!("There is nothing named \"{}\" in the folder.", said(path))))?;
    let there = Spot::of(&target)?;
    let kind = if meta.is_dir() { "folder" } else { "file" };
    let mut deleted = Deleted { id: uuid::Uuid::now_v7().to_string(), path: target.shown(), size: there.size(), at: crate::now_ms(), kind: kind.into(), kept: !for_good };
    if for_good {
        there.remove()?;
        deleted.id = String::new();
        return Ok(deleted);
    }
    let place = kept_in.join(&deleted.id);
    std::fs::create_dir_all(&place)?;
    crate::files::write(&place.join("deleted.json"), serde_json::to_vec(&deleted).map_err(|e| Error::Other(e.to_string()))?)?;
    if let Err(e) = Spot::at(&place.join("file")).map_err(Error::from).and_then(|kept| move_tree(&there, &kept, Some(KEPT_ACROSS_DISKS), going)) {
        // A copy that is there is whole: part of what it was made from may be gone already, so it stays.
        if std::fs::symlink_metadata(place.join("file")).is_err() {
            let _ = std::fs::remove_dir_all(&place);
        }
        return Err(e);
    }
    Ok(deleted)
}

/// The files and folders deleted from a session's folder that are still kept, the most recent first. Those
/// kept longer than 30 days are let go. One whose note cannot be read is not listed, for nobody knows where it was;
/// what was deleted is still there, and stays as long as any other.
pub fn deleted(kept_in: &Path) -> Result<Vec<Deleted>> {
    let Ok(entries) = std::fs::read_dir(kept_in) else { return Ok(Vec::new()) };
    let now = crate::now_ms();
    let mut kept: Vec<Deleted> = Vec::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let note = crate::files::read_json::<Deleted>(&entry.path().join("deleted.json"));
        // Without its note, its age is that of its place, which nothing has changed since.
        let at = match &note {
            Ok(Some(d)) => d.at,
            _ => entry.metadata().map(|m| modified_of(&m).unwrap_or(now)).unwrap_or(now),
        };
        let there = !matches!(std::fs::symlink_metadata(entry.path().join("file")), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        // A place without what it is for is one that is being made this moment: 1 GB from a slow disk takes a while.
        if now - at > KEPT_DELETED_MS || (!there && now - at > MADE_WITHIN_MS) {
            let _ = std::fs::remove_dir_all(entry.path());
        } else if let (Ok(Some(d)), true) = (&note, there) {
            kept.push(d.clone());
        } else if let (Err(why), true) = (&note, there) {
            tracing::warn!("Something deleted is kept in {} but its note is lost: {why}", entry.path().display());
        }
    }
    kept.sort_by_key(|d| std::cmp::Reverse(d.at));
    Ok(kept)
}

/// Puts a deleted file or folder back where it was. Never over one that is there now: with `beside`, it gets a name of its
/// own next to it.
pub fn put_back(folder: &Path, kept_in: &Path, id: &str, beside: bool) -> Result<Entry> {
    let gone = || Error::NotFound("That deleted file is no longer kept.".into());
    if id.is_empty() || id.contains(['/', '\\']) || id.contains("..") {
        return Err(gone());
    }
    let place = kept_in.join(id);
    let deleted: Deleted = serde_json::from_slice(&std::fs::read(place.join("deleted.json")).map_err(|_| gone())?).map_err(|_| gone())?;
    let mut target = resolved_itself(folder, &deleted.path)?;
    if target.folder.look(&target.at).is_ok() {
        if !beside {
            return Err(Error::Busy(format!("There is a \"{}\" in the folder now.", said(&deleted.path))));
        }
        target.at = free_beside(&target, "")?;
    }
    move_tree(&Spot::at(&place.join("file"))?, &Spot::made(&target)?, None, &Going::unseen())?;
    let _ = std::fs::remove_dir_all(&place);
    entry_of(&target)
}

/// Lets one deleted thing go for good, before its time; all of them, without an id.
pub fn let_go(kept_in: &Path, id: Option<&str>) -> Result<()> {
    let gone = |e: std::io::Error| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(Error::from(e)) };
    match id {
        Some(id) if uuid::Uuid::try_parse(id).is_err() => Err(Error::NotFound("That deleted file is no longer kept.".into())),
        Some(id) => std::fs::remove_dir_all(kept_in.join(id)).or_else(gone),
        None => std::fs::remove_dir_all(kept_in).or_else(gone),
    }
}

/// A path beside something that is there, by a name nothing has.
fn free_beside(place: &Placed, word: &str) -> Result<std::path::PathBuf> {
    let (dir, name) = place.folder.place(&place.at)?;
    let free = named::free(&named::text_of(name), word, |n| dir.look(&named::name_of(n)).is_ok());
    Ok(place.at.with_file_name(named::name_of(&free)))
}

/// A path for something new in a folder: its own name, or one like it that nothing has.
pub fn free_path(folder: &Path, path: &str, word: &str) -> Result<String> {
    if is_there(folder, path)? { free_path_but(folder, path, word, |_| false) } else { Ok(path.trim_start_matches('/').to_string()) }
}

/// A path beside this one that nothing has, nor will have: `but` knows those that are promised.
pub(crate) fn free_path_but(folder: &Path, path: &str, word: &str, but: impl Fn(&str) -> bool) -> Result<String> {
    let place = resolved_itself(folder, path)?;
    let (dir, _) = place.folder.place(&place.at)?;
    let at = site::At::new("", path);
    let free = named::free(at.name(), word, |n| but(&site::joined(at.parent(), n)) || dir.look(&named::name_of(n)).is_ok());
    Ok(site::joined(at.parent(), &free))
}

/// Copies something over what is there: whole beside it first, then the old one goes into the bin and this one gets its
/// name. When anything of that fails, the old one is where it was.
pub(crate) fn copy_over(folder: &Path, from: &str, to_folder: &Path, to: &str, kept_in: &Path, going: &Going) -> Result<(Entry, Deleted)> {
    let (old, new) = (resolved_itself(folder, from)?, resolved_itself(to_folder, to)?);
    let (dir, name) = new.folder.place(&new.at)?;
    let beside = Spot { dir, name: crate::beneath::half_written_name() };
    copy_whole(&Spot::of(&old)?, &beside, going)?;
    let done = swapped(&beside, name, to_folder, to, kept_in, going);
    if done.is_err() {
        let _ = beside.remove();
    }
    Ok((entry_of(&new)?, done?))
}

/// The old one into the bin, and what is whole beside it to its name.
fn swapped(beside: &Spot, name: &OsStr, folder: &Path, path: &str, kept_in: &Path, going: &Going) -> Result<Deleted> {
    let gone = delete_with(folder, path, kept_in, false, going)?;
    if let Err(e) = beside.dir.rename_new(&beside.name, &beside.dir, name) {
        put_back(folder, kept_in, &gone.id, false)?;
        return Err(e.into());
    }
    Ok(gone)
}

/// A file that is on its way into a folder: written beside its place as its content comes, and there under its name only
/// once it is whole. Let go before that, nothing is left of it.
pub struct Arriving {
    place: Placed,
    dir: Dir,
    beside: OsString,
    file: Option<File>,
}

impl Arriving {
    /// Begins one. The folders on the way are made.
    pub fn at(folder: &Path, path: &str) -> Result<Self> {
        if path.trim().is_empty() {
            return Err(Error::Invalid("Name the file it goes in.".into()));
        }
        let place = resolved_itself(folder, path)?;
        let (dir, _) = place.folder.make_place(&place.at)?;
        let (beside, file) = dir.beside()?;
        Ok(Self { place, dir, beside, file: Some(file) })
    }

    /// The file to write in: taken once.
    pub fn file(&mut self) -> Option<File> {
        self.file.take()
    }

    /// The path it goes to.
    pub fn path(&self) -> String {
        self.place.shown()
    }

    /// The same under another name in the same folder.
    pub fn named(mut self, path: &str) -> Result<Self> {
        let name = named::path_of(path);
        self.place.at.set_file_name(name.file_name().ok_or_else(|| Error::Invalid("Name the file it goes in.".into()))?);
        Ok(self)
    }

    /// All of it is written: it takes the place of what is there, which goes into the bin.
    pub fn over(self, kept_in: &Path, changed: Option<std::time::SystemTime>) -> Result<(Entry, Deleted)> {
        self.written(changed)?;
        let name = self.place.at.file_name().unwrap_or_default();
        let beside = Spot { dir: self.place.folder.place(&self.place.at)?.0, name: self.beside.clone() };
        let gone = swapped(&beside, name, self.place.folder.path(), &self.place.shown(), kept_in, &Going::unseen())?;
        Ok((entry_of(&self.place)?, gone))
    }

    /// All of it is written: it gets its name, unless something has that by now (409). `changed`: when it last changed
    /// where it came from.
    pub fn whole(self, changed: Option<std::time::SystemTime>) -> Result<Entry> {
        self.written(changed)?;
        let name = self.place.at.file_name().unwrap_or_default();
        self.dir
            .settle(&self.beside, name)
            .map_err(|e| if e.kind() == ErrorKind::AlreadyExists { Error::Busy(format!("There is a \"{}\" there already.", said(&self.place.shown()))) } else { e.into() })?;
        entry_of(&self.place)
    }

    /// On the disk, with its date.
    fn written(&self, changed: Option<std::time::SystemTime>) -> Result<()> {
        let file = File::options().write(true).open(self.dir.path().join(&self.beside))?;
        if let Some(changed) = changed {
            // A nicety: a disk that will not take it does not stop the file.
            let _ = file.set_times(std::fs::FileTimes::new().set_modified(changed));
        }
        Ok(file.sync_all()?)
    }
}

impl Drop for Arriving {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = self.dir.remove_file(&self.beside);
    }
}

/// Makes a folder, and those on the way. Not one that is there (409).
pub fn make_folder(folder: &Path, path: &str) -> Result<Entry> {
    if path.trim().is_empty() {
        return Err(Error::Invalid("Name the folder.".into()));
    }
    let place = resolved_itself(folder, path)?;
    if place.folder.look(&place.at).is_ok() {
        return Err(Error::Busy(format!("There is a \"{}\" there already.", said(path))));
    }
    place.folder.make_dir(&place.at)?;
    entry_of(&place)
}

/// What is different between a text file as it is now and the person's edit of it, as a unified diff:
/// `-` for lines only the file has, `+` for lines only the edit has.
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct Compared {
    pub diff: String,
    /// In a few characters: `+3 −1`.
    pub stat: String,
}

/// Compares a text file of the session's folder with `mine`, the person's edit of it.
pub fn compare(folder: &Path, path: &str, mine: &[u8]) -> Result<Compared> {
    let file = resolved(folder, path)?;
    if !file.folder.look(&file.at).is_ok_and(|m| m.is_file()) || !kind_in(&file.folder, &file.at).is_text() {
        return Err(Error::Invalid(format!("\"{}\" is not a text file in the folder.", said(path))));
    }
    let now = file.folder.read(&file.at)?;
    let shown = crate::tools::diff::of_file(path.trim_start_matches('/'), Some(&now), Some(&letters::as_written(&now, mine)?));
    let stat = shown.stat();
    Ok(Compared { diff: shown.text, stat })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> crate::testing::TempDir {
        let dir = crate::testing::TempDir::new("demido-folder");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("README.md"), "# Hello\n").unwrap();
        std::fs::write(dir.join("page.html"), "<script>alert(1)</script>").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("Makefile"), "all:\n\techo hi\n").unwrap();
        std::fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        std::fs::write(dir.join("photo.png"), [0x89, b'P', b'N', b'G']).unwrap();
        dir
    }

    #[test]
    fn a_folder_is_listed_folders_first_with_what_each_file_is_shown_as() {
        let dir = folder();
        let l = list(&dir, "").unwrap();
        let names: Vec<(&str, &str, Option<&str>)> = l.entries.iter().map(|e| (e.name.as_str(), e.kind.as_str(), e.shown_as.as_deref())).collect();
        assert_eq!(
            names,
            [
                ("src", "folder", None),
                ("blob.bin", "file", Some("other")),
                ("Makefile", "file", Some("text")),
                ("page.html", "file", Some("html")),
                ("photo.png", "file", Some("image")),
                ("README.md", "file", Some("markdown"))
            ]
        );
        assert_eq!(list(&dir, "src").unwrap().entries[0].path, "src/main.rs");
    }

    #[test]
    fn nothing_outside_the_folder_is_listed_or_opened() {
        let dir = folder();
        let beside = dir.parent().unwrap().join(format!("beside-{}", uuid::Uuid::new_v4()));
        std::fs::write(&beside, "not yours").unwrap();
        assert!(list(&dir, "..").is_err());
        let name = beside.file_name().unwrap().to_str().unwrap();
        assert!(open(&dir, &format!("../{name}")).is_err(), "a file that is there, beside the folder");
        assert!(open(&dir, beside.to_str().unwrap()).is_err(), "an absolute path elsewhere");
        #[cfg(unix)]
        {
            // A link inside that leads out is neither listed nor opened.
            std::os::unix::fs::symlink(&beside, dir.join("way-out")).unwrap();
            assert!(!list(&dir, "").unwrap().entries.iter().any(|e| e.name == "way-out"));
            assert!(open(&dir, "way-out").is_err());
        }
        std::fs::remove_file(beside).ok();
    }

    #[test]
    fn a_page_is_sent_as_text_and_a_picture_as_itself() {
        let dir = folder();
        assert_eq!(open(&dir, "page.html").unwrap().content_type, "text/plain; charset=utf-8", "never as a page that would run");
        assert_eq!(open(&dir, "README.md").unwrap().content_type, "text/plain; charset=utf-8");
        assert_eq!(open(&dir, "photo.png").unwrap().content_type, "image/png");
        assert_eq!(open(&dir, "blob.bin").unwrap().content_type, "application/octet-stream");
        assert!(open(&dir, "src").is_err());
    }

    #[test]
    fn a_range_is_read_as_browsers_ask_for_one() {
        assert_eq!(range(None, 100), Ok(None));
        assert_eq!(range(Some("bytes=0-"), 100), Ok(Some((0, 100))));
        assert_eq!(range(Some("bytes=10-19"), 100), Ok(Some((10, 10))));
        assert_eq!(range(Some("bytes=-10"), 100), Ok(Some((90, 10))));
        assert_eq!(range(Some("bytes=90-500"), 100), Ok(Some((90, 10))));
        assert_eq!(range(Some("bytes=100-"), 100), Err(NotInFile));
        assert_eq!(range(Some("bytes=0-1,5-6"), 100), Ok(None), "several ranges: the whole file");
    }

    #[test]
    fn a_file_is_put_in_the_folder_and_one_that_is_there_replaced_only_when_asked() {
        let dir = folder();
        let put_in = put(&dir, "pages/sol.html", b"<h1>Sol</h1>", false).unwrap();
        assert_eq!((put_in.path.as_str(), put_in.shown_as.as_deref(), put_in.size), ("pages/sol.html", Some("html"), 12));
        assert_eq!(std::fs::read_to_string(dir.join("pages/sol.html")).unwrap(), "<h1>Sol</h1>");
        assert!(matches!(put(&dir, "README.md", b"# Mine", false), Err(Error::Busy(_))), "a file that is there is not replaced unasked");
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Hello\n");
        put(&dir, "README.md", b"# Mine", true).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Mine");
        assert!(put(&dir, "../outside.md", b"x", false).is_err());
        assert!(put(&dir, "src", b"x", true).is_err(), "not over a folder");
        assert!(put(&dir, "  ", b"x", false).is_err());
    }

    #[test]
    fn a_file_is_made_and_renamed_inside_the_folder_and_nothing_is_overwritten() {
        let dir = folder();
        // A new file: `put` without replacing.
        assert_eq!(put(&dir, "notes/new.md", b"", false).unwrap().path, "notes/new.md");
        let moved = rename(&dir, "notes/new.md", "drafts/idea.md").unwrap();
        assert_eq!((moved.path.as_str(), moved.kind.as_str()), ("drafts/idea.md", "file"));
        assert!(dir.join("drafts/idea.md").is_file() && !dir.join("notes/new.md").exists());
        assert!(matches!(rename(&dir, "drafts/idea.md", "README.md"), Err(Error::Busy(_))), "not over a file that is there");
        assert!(rename(&dir, "README.md", "../README.md").is_err());
        assert!(rename(&dir, "../elsewhere", "here.md").is_err());
        assert!(matches!(rename(&dir, "missing.md", "x.md"), Err(Error::NotFound(_))));
        assert!(matches!(rename(&dir, "src", "src/inner"), Err(Error::Invalid(_))), "not into itself");
        assert_eq!(rename(&dir, "src", "code").unwrap().kind, "folder");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_file_in_the_folder_is_saved_through_not_replaced() {
        let dir = folder();
        std::os::unix::fs::symlink(dir.join("README.md"), dir.join("readme-link.md")).unwrap();
        let opened = version_of(&std::fs::read(dir.join("README.md")).unwrap());
        save(&dir, "readme-link.md", b"# Through the link\n", &opened).unwrap();
        assert!(std::fs::symlink_metadata(dir.join("readme-link.md")).unwrap().file_type().is_symlink(), "still a link");
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Through the link\n");
        put(&dir, "readme-link.md", b"# Put through\n", true).unwrap();
        assert!(std::fs::symlink_metadata(dir.join("readme-link.md")).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Put through\n");
    }

    #[test]
    fn a_deleted_file_is_kept_and_put_back_where_it_was_never_over_another() {
        let dir = folder();
        let kept = crate::testing::TempDir::new("demido-deleted");
        let gone = delete(&dir, "src/main.rs", &kept, false).unwrap();
        assert_eq!((gone.path.as_str(), gone.size), ("src/main.rs", 13));
        assert!(!dir.join("src/main.rs").exists());
        assert_eq!(deleted(&kept).unwrap(), vec![gone.clone()]);
        // Something new in its place: it is not put back over it.
        std::fs::write(dir.join("src/main.rs"), "new").unwrap();
        assert!(matches!(put_back(&dir, &kept, &gone.id, false), Err(Error::Busy(_))));
        std::fs::remove_file(dir.join("src/main.rs")).unwrap();
        let back = put_back(&dir, &kept, &gone.id, false).unwrap();
        assert_eq!((back.path.as_str(), std::fs::read_to_string(dir.join("src/main.rs")).unwrap().as_str()), ("src/main.rs", "fn main() {}\n"));
        assert!(deleted(&kept).unwrap().is_empty(), "put back: no longer kept");
        // Only inside, never the folder itself; a file kept past 30 days is let go.
        assert!(matches!(delete(&dir, "", &kept, false), Err(Error::Invalid(_))));
        assert!(delete(&dir, "../outside.md", &kept, false).is_err());
        let old = delete(&dir, "Makefile", &kept, false).unwrap();
        let stale = Deleted { at: crate::now_ms() - KEPT_DELETED_MS - 1, ..old.clone() };
        std::fs::write(kept.join(&old.id).join("deleted.json"), serde_json::to_vec(&stale).unwrap()).unwrap();
        assert!(deleted(&kept).unwrap().is_empty());
        assert!(!kept.join(&old.id).exists(), "let go of");
        assert!(put_back(&dir, &kept, "../../etc", false).is_err());
    }

    #[test]
    fn what_was_deleted_stays_when_only_its_note_is_broken() {
        let dir = folder();
        let kept = crate::testing::TempDir::new("demido-deleted");
        let (cut, none) = (delete(&dir, "src", &kept, false).unwrap(), delete(&dir, "Makefile", &kept, false).unwrap());
        std::fs::write(kept.join(&cut.id).join("deleted.json"), "{\"id\": \"01").unwrap();
        std::fs::remove_file(kept.join(&none.id).join("deleted.json")).unwrap();
        assert!(deleted(&kept).unwrap().is_empty(), "nobody knows where they were");
        assert_eq!(std::fs::read_to_string(kept.join(&cut.id).join("file/main.rs")).unwrap(), "fn main() {}\n");
        assert!(kept.join(&none.id).join("file").is_file());
        // As long as any other.
        let old = std::time::SystemTime::now() - std::time::Duration::from_millis(KEPT_DELETED_MS as u64 + 60_000);
        #[cfg(unix)]
        {
            std::fs::File::open(kept.join(&cut.id)).unwrap().set_times(std::fs::FileTimes::new().set_modified(old)).unwrap();
            deleted(&kept).unwrap();
            assert!(!kept.join(&cut.id).exists() && kept.join(&none.id).exists());
        }
        #[cfg(not(unix))]
        let _ = old;
    }

    #[test]
    fn a_deleted_folder_is_kept_whole_and_put_back_with_its_links_as_links() {
        let dir = folder();
        let kept = crate::testing::TempDir::new("demido-deleted-folder");
        std::fs::create_dir_all(dir.join("src/deep")).unwrap();
        std::fs::write(dir.join("src/deep/notes.md"), "deep").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("../README.md", dir.join("src/readme")).unwrap();
        let gone = delete(&dir, "src", &kept, false).unwrap();
        assert_eq!((gone.kind.as_str(), gone.kept, gone.size), ("folder", true, 13 + 4));
        assert!(!dir.join("src").exists());
        assert!(dir.join("README.md").is_file(), "what a link inside led to is not touched");
        assert_eq!(deleted(&kept).unwrap(), vec![gone.clone()]);
        let back = put_back(&dir, &kept, &gone.id, false).unwrap();
        assert_eq!((back.kind.as_str(), back.path.as_str()), ("folder", "src"));
        assert_eq!(std::fs::read_to_string(dir.join("src/deep/notes.md")).unwrap(), "deep");
        #[cfg(unix)]
        assert_eq!(std::fs::read_link(dir.join("src/readme")).unwrap(), Path::new("../README.md"), "still a link, as it was");
        assert!(deleted(&kept).unwrap().is_empty());

        // For good: nothing kept, nothing to put back.
        let gone = delete(&dir, "src", &kept, true).unwrap();
        assert!(!gone.kept && gone.id.is_empty() && !dir.join("src").exists());
        assert!(deleted(&kept).unwrap().is_empty());
        assert!(put_back(&dir, &kept, "", false).is_err());
        // Of a link the link goes, and comes back as that link.
        #[cfg(unix)]
        {
            std::fs::create_dir(dir.join("real")).unwrap();
            std::fs::write(dir.join("real/a"), "a").unwrap();
            std::os::unix::fs::symlink("real", dir.join("alias")).unwrap();
            let gone = delete(&dir, "alias", &kept, false).unwrap();
            assert!(dir.join("real/a").is_file() && !dir.join("alias").exists() && gone.size == 0);
            put_back(&dir, &kept, &gone.id, false).unwrap();
            assert_eq!(std::fs::read_link(dir.join("alias")).unwrap(), Path::new("real"));
            delete(&dir, "alias", &kept, true).unwrap();
            assert!(dir.join("real/a").is_file() && std::fs::symlink_metadata(dir.join("alias")).is_err());
        }
    }

    #[test]
    fn a_folder_copied_to_be_kept_keeps_its_times_links_and_stops_when_too_big() {
        let dir = folder();
        let elsewhere = crate::testing::TempDir::new("demido-copied");
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        std::fs::set_times(dir.join("src/main.rs"), std::fs::FileTimes::new().set_modified(old)).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("main.rs", dir.join("src/link.rs")).unwrap();
        let (from, to) = (Spot::at(&dir.join("src")).unwrap(), Spot::at(&elsewhere.join("src")).unwrap());
        copy_whole(&from, &to, &Going::unseen()).unwrap();
        assert_eq!(std::fs::metadata(elsewhere.join("src/main.rs")).unwrap().modified().unwrap(), old);
        #[cfg(unix)]
        assert!(std::fs::symlink_metadata(elsewhere.join("src/link.rs")).unwrap().file_type().is_symlink());
        // Over the limit, on another disk: nothing is copied, nothing is lost.
        let too_much = Spot::at(&elsewhere.join("more")).unwrap();
        assert!(matches!(carry_across(&from, &too_much, Some(5), &Going::unseen()), Err(Error::Busy(_))));
        assert!(dir.join("src/main.rs").is_file() && !elsewhere.join("more").exists());
        carry_across(&from, &too_much, None, &Going::unseen()).unwrap();
        assert!(!dir.join("src").exists() && elsewhere.join("more/main.rs").is_file());
    }

    /// A move to another disk is a copy, then what was copied goes. A camera that puts its photos there goes on meanwhile.
    #[test]
    fn what_came_or_changed_while_a_folder_was_moved_to_another_disk_stays() {
        let dir = folder();
        let elsewhere = crate::testing::TempDir::new("demido-moved");
        std::fs::write(dir.join("src/lib.rs"), "one").unwrap();
        std::fs::create_dir_all(dir.join("src/deep/empty")).unwrap();
        let (from, to) = (Spot::at(&dir.join("src")).unwrap(), Spot::at(&elsewhere.join("src")).unwrap());
        let was = copy_whole(&from, &to, &Going::unseen()).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "one and more").unwrap();
        std::fs::write(dir.join("src/deep/came.rs"), "new").unwrap();
        assert_eq!(take_away(&from.dir, &from.name, &was).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(), "one and more");
        assert_eq!(std::fs::read_to_string(dir.join("src/deep/came.rs")).unwrap(), "new");
        assert!(!dir.join("src/main.rs").exists() && !dir.join("src/deep/empty").exists(), "what is at its new place goes");
        // Nothing came: all of it goes.
        let again = Spot::at(&elsewhere.join("again")).unwrap();
        carry_across(&from, &again, None, &Going::unseen()).unwrap();
        assert!(!dir.join("src").exists() && elsewhere.join("again/deep/came.rs").is_file());
    }

    #[test]
    fn a_copy_of_something_old_is_not_taken_for_one_that_was_left_half_written() {
        let dir = folder();
        let copying = dir.join(crate::beneath::half_written_name());
        std::fs::write(&copying, "a film of years ago, on its way").unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        File::options().write(true).open(&copying).unwrap().set_modified(old).unwrap();
        assert!(!list(&dir, "").unwrap().entries.iter().any(|e| e.name.starts_with(".demido-")));
        assert!(copying.is_file());
    }

    /// The window asks about the paths it is going to write, and finds what was said of each by that path.
    #[cfg(unix)]
    #[test]
    fn what_has_a_path_is_told_by_that_path_and_a_link_that_leads_nowhere_has_one_too() {
        let dir = crate::testing::TempDir::new("demido-folder");
        std::fs::create_dir_all(dir.join("real/in")).unwrap();
        std::fs::write(dir.join("real/in/a.txt"), "one").unwrap();
        std::os::unix::fs::symlink("real", dir.join("way")).unwrap();
        std::os::unix::fs::symlink("nowhere", dir.join("lost")).unwrap();
        let told = |path: &str| there(&dir, path).unwrap().map(|e| (e.path, e.name, e.size, e.link));
        assert_eq!(told("real/in/b.txt"), None);
        assert_eq!(told("way/in/a.txt"), Some(("way/in/a.txt".into(), "a.txt".into(), 3, false)));
        assert_eq!(told("lost"), Some(("lost".into(), "lost".into(), 7, true)));
    }

    #[test]
    fn what_is_still_being_copied_to_be_kept_is_not_let_go() {
        let kept = crate::testing::TempDir::new("demido-deleted-slowly");
        let note = |id: &str, ago: i64| {
            let on_its_way = Deleted { id: id.into(), path: "film.mkv".into(), size: 1 << 30, at: crate::now_ms() - ago, kind: "file".into(), kept: true };
            std::fs::create_dir_all(kept.join(id)).unwrap();
            crate::files::write(&kept.join(id).join("deleted.json"), serde_json::to_vec(&on_its_way).unwrap()).unwrap();
        };
        note("slow", 5 * 60_000);
        note("given-up", 24 * 3_600_000);
        assert!(deleted(&kept).unwrap().is_empty());
        assert!(kept.join("slow").is_dir() && !kept.join("given-up").exists());
    }

    /// A server left running in the folder swaps a folder for a link while the person works there: whatever they do
    /// lands in the folder or not at all.
    #[cfg(target_os = "linux")]
    #[test]
    fn nothing_the_person_does_is_led_outside_by_a_link_swapped_in() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = folder();
        let outside = crate::testing::TempDir::new("demido-folder-outside");
        let kept = crate::testing::TempDir::new("demido-folder-kept");
        std::fs::write(outside.join("main.rs"), "the person's own").unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|all| {
            all.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let _ = std::fs::rename(dir.join("src"), dir.join("aside"));
                    let _ = std::os::unix::fs::symlink(&*outside, dir.join("src"));
                    let _ = std::fs::remove_file(dir.join("src"));
                    let _ = std::fs::rename(dir.join("aside"), dir.join("src"));
                }
            });
            for n in 0..2_000 {
                let _ = put(&dir, &format!("src/new{n}.md"), b"x", false);
                let _ = save(&dir, "src/main.rs", b"fn main() { }", "*");
                let _ = rename(&dir, "README.md", "src/README.md").and_then(|_| rename(&dir, "src/README.md", "README.md"));
                let _ = delete(&dir, "src/main.rs", &kept, false).and_then(|gone| put_back(&dir, &kept, &gone.id, false));
                if let Ok(mut opened) = open(&dir, "src/main.rs") {
                    let mut text = String::new();
                    std::io::Read::read_to_string(&mut opened.file, &mut text).unwrap();
                    assert_ne!(text, "the person's own");
                }
            }
            done.store(true, Ordering::Relaxed);
        });
        assert_eq!(std::fs::read_to_string(outside.join("main.rs")).unwrap(), "the person's own");
        assert_eq!(std::fs::read_dir(&*outside).unwrap().count(), 1, "nothing was made or removed there");
    }

    #[test]
    fn what_goes_to_another_place_goes_whole_and_a_link_goes_as_the_link_it_is() {
        let (dir, other) = (folder(), crate::testing::TempDir::new("demido-folder-other"));
        std::fs::write(dir.join("src/.hidden"), "h").unwrap();
        across(&dir, "src", &other, "from/src", true, &Going::unseen()).unwrap();
        assert!(dir.join("src/main.rs").exists() && other.join("from/src/main.rs").exists() && other.join("from/src/.hidden").exists());
        assert!(matches!(across(&dir, "src", &other, "from/src", false, &Going::unseen()), Err(Error::Busy(_))));
        assert!(matches!(across(&dir, "nothing", &other, "x", false, &Going::unseen()), Err(Error::NotFound(_))));
        assert!(
            across(&dir, "src", &dir, "src/in/itself", true, &Going::unseen()).is_err()
                && across(&dir, "../x", &other, "x", true, &Going::unseen()).is_err()
                && across(&dir, "", &other, "x", true, &Going::unseen()).is_err()
        );
        let moved = across(&dir, "src", &other, "moved", false, &Going::unseen()).unwrap();
        assert_eq!((moved.path.as_str(), moved.kind.as_str(), dir.join("src").exists()), ("moved", "folder", false));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("README.md", dir.join("to-readme")).unwrap();
            across(&dir, "to-readme", &other, "to-readme", false, &Going::unseen()).unwrap();
            assert!(dir.join("README.md").exists() && other.join("to-readme").is_symlink(), "what a link leads to stays where it is");
        }
        // On the disk before the original goes, whichever way it is copied.
        std::fs::write(other.join("a.txt"), "whole").unwrap();
        let (from, to) = (Spot::at(&other.join("a.txt")).unwrap(), Spot::at(&dir.join("a.txt")).unwrap());
        carry_across(&from, &to, None, &Going::unseen()).unwrap();
        assert!(std::fs::read_to_string(dir.join("a.txt")).unwrap() == "whole" && !other.join("a.txt").exists());
    }

    #[test]
    fn an_edit_is_compared_with_the_file_as_it_is_now() {
        let dir = folder();
        let compared = compare(&dir, "README.md", b"# Hello\n\nMine.\n").unwrap();
        assert_eq!(compared.stat, "+2 −0");
        assert!(compared.diff.contains("+Mine.") && compared.diff.contains("--- a/README.md"), "{}", compared.diff);
        assert!(compare(&dir, "photo.png", b"x").is_err());
        assert!(compare(&dir, "../elsewhere.md", b"x").is_err());
    }

    #[test]
    fn a_text_file_is_saved_only_over_what_was_opened_and_never_half_written() {
        let dir = folder();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join("README.md"), std::fs::Permissions::from_mode(0o640)).unwrap();
        }
        let opened = version_of(&std::fs::read(dir.join("README.md")).unwrap());
        let saved = save(&dir, "README.md", b"# Changed\n", &opened).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Changed\n");
        assert_eq!((saved.size, saved.version.as_str()), (10, version_of(b"# Changed\n").as_str()));
        assert_ne!(saved.version, opened, "a new version");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("README.md")).unwrap().permissions().mode() & 0o777, 0o640, "it keeps its permissions");
        }

        // Saved over the version first opened: the file changed since, and nothing is written.
        assert!(matches!(save(&dir, "README.md", b"# Mine\n", &opened), Err(Error::Changed(_))));
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Changed\n");
        // Over whatever is there, when the person says so.
        save(&dir, "README.md", b"# Mine\n", "*").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Mine\n");
        // Nothing is left beside it.
        assert!(!std::fs::read_dir(&*dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".demido-")));

        // One in other letters is not written over, whatever is asked: its own would be lost.
        std::fs::write(dir.join("old.txt"), b"Caff\xe8\r\n").unwrap();
        assert!(matches!(save(&dir, "old.txt", "Caff\u{fffd}\n".as_bytes(), "*"), Err(Error::Invalid(_))));
        assert_eq!(std::fs::read(dir.join("old.txt")).unwrap(), b"Caff\xe8\r\n");
        // What an editor does not show stays as it is.
        std::fs::write(dir.join("windows.txt"), "\u{feff}one\r\ntwo\r\n").unwrap();
        let saved = save(&dir, "windows.txt", b"one\nthree\n", "*").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("windows.txt")).unwrap(), "\u{feff}one\r\nthree\r\n");
        assert_eq!(saved.version, version_of(&std::fs::read(dir.join("windows.txt")).unwrap()));
        assert_eq!(compare(&dir, "windows.txt", b"one\nfour\n").unwrap().stat, "+1 −1");

        // Only text, only inside, only UTF-8, only a file that is there.
        assert!(matches!(save(&dir, "photo.png", b"x", "*"), Err(Error::Invalid(_))));
        assert!(save(&dir, "../outside.md", b"x", "*").is_err());
        assert!(matches!(save(&dir, "README.md", &[0xff, 0xfe, 0x00], "*"), Err(Error::Invalid(_))));
        assert!(matches!(save(&dir, "src", b"x", "*"), Err(Error::Invalid(_))));
        assert!(save(&dir, "new.md", b"x", "*").is_err(), "a new file is not made here");
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "# Mine\n");
    }
}
