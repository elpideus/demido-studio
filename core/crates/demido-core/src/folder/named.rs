//! A file's name as text, and that text as the name again.
//!
//! A disk takes names that are no text: on Linux any bytes at all (an old disk's names in Latin-1, a name cut in the
//! middle of a letter), on Windows halves of letters. The window and the API speak text, and a name that came out of a
//! listing as "caf�.txt" would find nothing when it is given back. So what is no text is written as letters nobody
//! uses, one for each byte, from the end of Unicode's private range; a name that really holds one of those letters has
//! it written byte by byte too. Every name then has a text of its own, and every such text leads to its name.
//!
//! For the eye, [`for_the_eye`] puts "�" where they are.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// A byte that is no text (0x80 to 0xFF) is this and the byte.
#[cfg(unix)]
const BYTES: u32 = 0x10_F700;
/// Half of a letter (0xD800 to 0xDFFF) is this and how far it is into them.
#[cfg(windows)]
const HALVES: u32 = 0x10_F000;

fn stands_for_no_text(c: char) -> bool {
    #[cfg(unix)]
    return (BYTES + 0x80..=BYTES + 0xFF).contains(&u32::from(c));
    #[cfg(windows)]
    return (HALVES..HALVES + 0x800).contains(&u32::from(c));
}

/// A name, or a whole path, as text that leads back to it.
pub fn text_of(name: &OsStr) -> String {
    if let Some(text) = name.to_str()
        && !text.chars().any(stands_for_no_text)
    {
        return text.to_string();
    }
    let mut out = String::with_capacity(name.len() * 2);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let as_they_are = |out: &mut String, bytes: &[u8]| out.extend(bytes.iter().filter_map(|b| char::from_u32(BYTES + u32::from(*b))));
        for part in name.as_bytes().utf8_chunks() {
            for c in part.valid().chars() {
                if stands_for_no_text(c) { as_they_are(&mut out, c.encode_utf8(&mut [0; 4]).as_bytes()) } else { out.push(c) }
            }
            as_they_are(&mut out, part.invalid());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let half = |out: &mut String, unit: u16| out.extend(char::from_u32(HALVES + u32::from(unit) - 0xD800));
        for c in char::decode_utf16(name.encode_wide()) {
            match c {
                Ok(c) if stands_for_no_text(c) => c.encode_utf16(&mut [0; 2]).iter().for_each(|unit| half(&mut out, *unit)),
                Ok(c) => out.push(c),
                Err(e) => half(&mut out, e.unpaired_surrogate()),
            }
        }
    }
    out
}

/// The name such a text is of.
pub fn name_of(text: &str) -> OsString {
    if !text.chars().any(stands_for_no_text) {
        return text.into();
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = Vec::with_capacity(text.len());
        for c in text.chars() {
            // Only bytes from 0x80 on are written so: no "/" and no end of a name can come out of one.
            if stands_for_no_text(c) { bytes.push((u32::from(c) - BYTES) as u8) } else { bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()) }
        }
        OsString::from_vec(bytes)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut units = Vec::with_capacity(text.len());
        for c in text.chars() {
            if stands_for_no_text(c) { units.push((u32::from(c) - HALVES + 0xD800) as u16) } else { units.extend_from_slice(c.encode_utf16(&mut [0; 2])) }
        }
        OsString::from_wide(&units)
    }
}

/// A path inside a folder as the window is given it: its names with `/` between them.
pub fn path_text(path: &Path) -> String {
    path.components().map(|c| text_of(c.as_os_str())).collect::<Vec<_>>().join("/")
}

/// And as a path again.
pub fn path_of(text: &str) -> PathBuf {
    PathBuf::from(name_of(text))
}

/// A name for a sentence: what is no text as "�", and nothing in it that breaks a line or turns what follows it round.
pub fn for_the_eye(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if stands_for_no_text(c) => '\u{FFFD}',
            c if c.is_control() || matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}') => ' ',
            c => c,
        })
        .collect()
}

/// The longest a name is, in the bytes (on Windows and the Mac, about the letters) disks count.
pub(super) const LONGEST: usize = 255;

/// A name without its ending, and the ending with its dot: `plan` and `.md`. One that only begins with a dot has none.
pub fn halves(name: &str) -> (&str, &str) {
    let at = name.rfind('.').filter(|at| *at > 0).unwrap_or(name.len());
    // "archive.tar.gz" is one ending.
    let at = if name[..at].to_lowercase().ends_with(".tar") && at > 4 { at - 4 } else { at };
    name.split_at(at)
}

/// How long a name is, as its disk counts it.
pub(super) fn long(name: &str) -> usize {
    if cfg!(windows) { name.encode_utf16().count() } else { name_of(name).len() }
}

/// A name that is too long for a disk, without letters from its end, before the ending.
pub fn shortened(name: &str) -> String {
    let (stem, ending) = halves(name);
    let ending = if long(ending) < LONGEST / 2 { ending } else { "" };
    let mut stem = stem;
    while long(stem) + long(ending) > LONGEST {
        stem = &stem[..stem.char_indices().next_back().map_or(0, |(at, _)| at)];
    }
    format!("{stem}{ending}")
}

/// A name nothing has yet: `plan copy.md`, then `plan copy 2.md`; without a word, `plan 2.md`. One that would be too long
/// for a disk loses letters from its end, before the ending.
pub fn free(name: &str, word: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ending) = halves(name);
    let mut n = if word.is_empty() { 2 } else { 1 };
    loop {
        let mut more = if word.is_empty() { String::new() } else { format!(" {word}") };
        if n > 1 {
            more.push_str(&format!(" {n}"));
        }
        let mut stem = stem;
        while !stem.is_empty() && long(stem) + long(&more) + long(ending) > LONGEST {
            stem = &stem[..stem.char_indices().next_back().map_or(0, |(at, _)| at)];
        }
        let next = format!("{stem}{more}{ending}");
        if !taken(&next) {
            return next;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_text_is_that_text() {
        for name in ["plan.md", "קובץ.txt", "a\nb", " spaces ", "日本語", "\u{202E}gpj.exe", "\u{E000} private", "\u{10FFFF}"] {
            assert_eq!(text_of(OsStr::new(name)), name);
            assert_eq!(name_of(name), OsString::from(name));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_no_text_leads_back_to_itself_and_to_nothing_else() {
        use std::os::unix::ffi::OsStrExt;
        let names: [&[u8]; 7] = [b"caf\xE9.txt", b"\xFF\xFE", b"a\xC3", b"\xE2\x82", "\u{10F7E9}".as_bytes(), b"\xF4\x8F\x9F", b"x\x80y\xBFz"];
        let mut seen = std::collections::HashSet::new();
        for name in names {
            let name = OsStr::from_bytes(name);
            let text = text_of(name);
            assert_eq!(name_of(&text), name, "{text:?}");
            assert!(!text.contains(['/', '\0']) && seen.insert(text));
        }
        // The letter that stands for a byte is not taken for one when it is really in a name.
        assert_ne!(text_of(OsStr::new("\u{10F7E9}")), text_of(OsStr::from_bytes(b"\xE9")));
        assert_eq!(for_the_eye(&text_of(OsStr::from_bytes(b"caf\xE9.txt"))), "caf\u{FFFD}.txt");
        assert_eq!(path_text(Path::new(OsStr::from_bytes(b"a\xE9/b"))), "a\u{10F7E9}/b");
        // No byte below 0x80 can be made with one: nothing leads up, or into another folder.
        for c in (0x10_F700..=0x10_F77F).filter_map(char::from_u32) {
            assert_eq!(name_of(&c.to_string()), OsString::from(c.to_string()));
        }
    }

    #[test]
    fn a_free_name_is_found_and_fits() {
        let taken = |all: &'static [&'static str]| move |n: &str| all.contains(&n);
        assert_eq!(free("plan.md", "copy", taken(&["plan.md"])), "plan copy.md");
        assert_eq!(free("plan.md", "copy", taken(&["plan.md", "plan copy.md"])), "plan copy 2.md");
        assert_eq!(free("plan.md", "", taken(&["plan.md", "plan 2.md"])), "plan 3.md");
        assert_eq!(free(".env", "copy", taken(&[])), ".env copy");
        assert_eq!(free("site.tar.gz", "", taken(&[])), "site 2.tar.gz");
        let name = format!("{}.md", "é".repeat(126));
        let made = free(&name, "copy", taken(&[]));
        assert!(long(&made) <= LONGEST && made.ends_with("é copy.md"), "{made}");
        let made = free(&format!("{}.md", "é".repeat(LONGEST - 3)), "copy", taken(&[]));
        assert!((LONGEST - 1..=LONGEST).contains(&long(&made)) && made.ends_with("é copy.md"), "{made}");
    }
}
