//! The letters a text file is written in. Demido writes UTF-8. A file in other letters is shown, and never written
//! over: what was read of it as UTF-8 has lost every letter that is none there. One in UTF-8 keeps what an editor does
//! not show of it: the mark at its start, and the way Windows ends a line.

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};

use crate::{Error, Result};

/// As their mark says, as UTF-8 when they are, and else as Windows wrote western text.
pub fn letters_of(bytes: &[u8]) -> &'static Encoding {
    match Encoding::for_bom(bytes) {
        Some((marked, _)) => marked,
        None if std::str::from_utf8(bytes).is_ok() => UTF_8,
        None => WINDOWS_1252,
    }
}

/// Bytes as text, without the mark at their start.
pub fn text_of(bytes: &[u8]) -> String {
    letters_of(bytes).decode(bytes).0.into_owned()
}

/// How a text file is sent to the window: in which letters, and its version, when it can be saved again.
pub fn sent(bytes: &[u8]) -> (String, Option<String>) {
    let letters = letters_of(bytes);
    (format!("text/plain; charset={}", letters.name().to_lowercase()), std::str::from_utf8(bytes).is_ok().then(|| super::version_of(bytes)))
}

/// `text` as it is written over a file that holds `was`.
pub fn as_written(was: &[u8], text: &[u8]) -> Result<Vec<u8>> {
    const MARK: &[u8] = b"\xef\xbb\xbf";
    if std::str::from_utf8(was).is_err() {
        return Err(Error::Invalid(format!(
            "It is written in an older kind of letters ({}), and some of them would be lost. Save it as UTF-8 in the program it comes from, and it can be written in here.",
            letters_of(was).name().to_lowercase()
        )));
    }
    // An editor gives every line the plain end; what was read from the disk itself has those that were there.
    let plain = |t: &[u8]| t.iter().enumerate().filter(|(i, b)| **b == b'\n' && (*i == 0 || t[i - 1] != b'\r')).count();
    let (ends, plain_ends) = (was.windows(2).filter(|w| w == b"\r\n").count(), plain(was));
    let windows = ends > plain_ends && plain(text) > plain_ends;
    let mut out = Vec::with_capacity(text.len() + MARK.len() + if windows { ends } else { 0 });
    if was.starts_with(MARK) && !text.starts_with(MARK) {
        out.extend(MARK);
    }
    for (i, b) in text.iter().enumerate() {
        if windows && *b == b'\n' && (i == 0 || text[i - 1] != b'\r') {
            out.push(b'\r');
        }
        out.push(*b);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_sent_in_its_own_letters_and_only_one_in_utf8_can_be_saved() {
        let (kind, version) = sent("Caffè\r\n".as_bytes());
        assert_eq!((kind.as_str(), version), ("text/plain; charset=utf-8", Some(crate::folder::version_of("Caffè\r\n".as_bytes()))));
        assert_eq!(sent(b"Caff\xe8"), ("text/plain; charset=windows-1252".into(), None));
        assert_eq!(sent(b"\xff\xfeC\0a\0"), ("text/plain; charset=utf-16le".into(), None));
        // Marked as UTF-8, and not: a letter cut in half.
        assert_eq!(sent(b"\xef\xbb\xbfCaff\xc3").1, None);
        assert_eq!((text_of(b"Caff\xe8").as_str(), text_of(b"\xef\xbb\xbfa").as_str()), ("Caffè", "a"));
    }

    #[test]
    fn what_is_written_over_a_file_keeps_its_mark_and_its_line_ends() {
        let over = |was: &[u8], text: &str| String::from_utf8(as_written(was, text.as_bytes()).unwrap()).unwrap();
        assert_eq!(over(b"a\r\nb\r\n", "a\nb\nc\n"), "a\r\nb\r\nc\r\n");
        assert_eq!(over(b"\xef\xbb\xbfa\n", "b\n"), "\u{feff}b\n");
        assert_eq!(over(b"\xef\xbb\xbfa\r\n", "\u{feff}b\r\n"), "\u{feff}b\r\n", "once each");
        assert_eq!(over(b"a\nb\n", "a\r\nb\n"), "a\r\nb\n", "as it was given");
        assert_eq!(over(b"a\r\nb\r\nc\n", "a\r\nz\r\nc\n"), "a\r\nz\r\nc\n", "ends of both kinds stay where they were");
        assert_eq!(over(b"", "a\n"), "a\n");
        assert!(as_written(b"Caff\xe8", b"Caff").is_err() && as_written(b"\xff\xfeC\0", b"C").is_err());
    }
}
