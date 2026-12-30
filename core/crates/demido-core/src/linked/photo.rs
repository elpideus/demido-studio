//! A photo as it is sent. Cameras and phones write into its file where it was taken; WhatsApp's and Telegram's own apps make
//! the picture anew before it goes, so that nothing of it is left. Here the picture stays as it is, and what is written about
//! it goes, for in a chat that is sealed from end to end nobody else can take it out. A file sent as a file stays whole.

use std::path::Path;

use crate::Result;

/// The file of something to send, as `kind`: a photo's without what is written about it. The same however often it is done.
pub(super) async fn ready(path: &Path, kind: &str) -> Result<()> {
    if kind != "image" {
        return Ok(());
    }
    let photo = tokio::fs::read(path).await?;
    let Some(clean) = jpeg(&photo).or_else(|| png(&photo)).filter(|clean| *clean != photo) else { return Ok(()) };
    // Whole or not at all: a half of it would be sent at the next try.
    let part = path.with_extension("part");
    tokio::fs::write(&part, &clean).await?;
    tokio::fs::rename(&part, path).await?;
    Ok(())
}

/// A JPEG with only what draws it: no Exif, XMP or IPTC, nothing that comes after its end (a short film, as phones add one).
/// Which way up it stands is said in its Exif, and is said again; its colours stay.
fn jpeg(photo: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut at) = (photo.strip_prefix(&[0xff, 0xd8]).map(|_| vec![0xff, 0xd8])?, 2);
    loop {
        let [0xff, kind] = *photo.get(at..at + 2)? else { return None };
        if kind == 0xd9 {
            out.extend([0xff, kind]);
            return Some(out);
        }
        let end = at + 2 + usize::from(u16::from_be_bytes(photo.get(at + 2..at + 4)?.try_into().ok()?));
        let (part, said) = (photo.get(at..end)?, photo.get(at + 4..end)?);
        match kind {
            0xe1 => out.extend(said.strip_prefix(b"Exif\0\0").and_then(way_up).map(turned).unwrap_or_default()),
            0xe2 if !said.starts_with(b"ICC_PROFILE") => {}
            0xe3..=0xed | 0xef | 0xfe => {}
            _ => out.extend_from_slice(part),
        }
        at = end;
        // After a scan's head comes the picture itself, up to the next mark.
        if kind == 0xda {
            let scan = &photo[at..];
            let long = scan.windows(2).position(|w| w[0] == 0xff && !matches!(w[1], 0 | 0xd0..=0xd7 | 0xff));
            out.extend_from_slice(&scan[..long.unwrap_or(scan.len())]);
            // Cut short, as some are: what there is of it.
            let Some(long) = long else { return Some(out) };
            at += long;
        }
    }
}

/// How a photo is turned, as its Exif says it: 2 to 8. One that stands as it is says 1, or nothing.
fn way_up(exif: &[u8]) -> Option<u8> {
    let little = exif.starts_with(b"II");
    let two = |at: usize| exif.get(at..at + 2).and_then(|b| b.try_into().ok()).map(|b| if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) });
    let four = |at: usize| exif.get(at..at + 4).and_then(|b| b.try_into().ok()).map(|b| if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) });
    let first = usize::try_from(four(4)?).ok()?;
    let entry = (0..usize::from(two(first)?)).map(|n| first + 2 + n * 12).find(|at| two(*at) == Some(0x0112))?;
    two(entry + 8).and_then(|way| u8::try_from(way).ok()).filter(|way| (2..=8).contains(way))
}

/// An Exif that says which way up a photo stands, and nothing else.
fn turned(way: u8) -> Vec<u8> {
    [b"\xff\xe1\0\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".as_slice(), &[way], &[0; 6]].concat()
}

/// A PNG without its words and its Exif.
fn png(photo: &[u8]) -> Option<Vec<u8>> {
    let mark = b"\x89PNG\r\n\x1a\n";
    let (mut out, mut rest) = (mark.to_vec(), photo.strip_prefix(mark)?);
    while !rest.is_empty() {
        let long = usize::try_from(u32::from_be_bytes(rest.get(..4)?.try_into().ok()?)).ok()?.checked_add(12)?;
        let (part, after) = rest.split_at_checked(long)?;
        if !matches!(&part[4..8], b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt") {
            out.extend_from_slice(part);
        }
        rest = after;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_about_a_picture_goes_and_the_picture_stays() {
        let part = |name: &[u8; 4], of: &[u8]| [&u32::try_from(of.len()).unwrap().to_be_bytes(), name.as_slice(), of, b"crc."].concat();
        let head = [b"\x89PNG\r\n\x1a\n".to_vec(), part(b"IHDR", b"10 by 10")].concat();
        let (picture, end) = (part(b"IDAT", b"the pond"), part(b"IEND", b""));
        let clean = png(&[head.clone(), part(b"eXIf", b"40.73 N"), part(b"iTXt", b"XML:com.adobe.xmp"), picture.clone(), end.clone()].concat()).unwrap();
        assert_eq!(clean, [head, picture, end].concat());
        assert_eq!(png(&clean).unwrap(), clean);

        // Little-endian, as most phones write it, and once more: the same.
        let little = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0\0\0\0\0";
        assert_eq!(way_up(little), Some(8));
        let photo = [b"\xff\xd8".to_vec(), turned(8), b"\xff\xda\0\x04..the \xff\0pond\xff\xda\0\x04..finer\xff\xd9".to_vec()].concat();
        assert_eq!(jpeg(&photo).unwrap(), photo);
        assert_eq!(jpeg(&[photo.clone(), b"ftyp: a film, at 40.73 N".to_vec()].concat()).unwrap(), photo);
        // Cut short, or no photo at all: left as it is.
        for other in [&photo[..20], b"a heron", b"", b"\xff\xd8"] {
            assert!(jpeg(other).is_none() && png(other).is_none());
        }
    }
}
