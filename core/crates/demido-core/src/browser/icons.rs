//! The sites' own little pictures (DECISIONS Z30), beside tabs, bookmarks and the pages the person was on.
//!
//! The browser fetches them itself, from the site, the way the page's own pictures come: through Demido's proxy, and
//! without the person's cookies. No service is asked which site has which picture. A site can send anything under that
//! name, so what comes is taken only when its first bytes say it is a PNG, an ICO, a GIF or a WebP of a small size, and
//! nothing larger than a picture of that size needs is read; a drawing in SVG, which can hold a script, never is. What is
//! handed to the window keeps the kind its bytes have, whatever the site called it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use url::Url;

use super::cdp::Cdp;

/// The largest picture that is taken, and how wide or high it may be.
const AT_MOST: usize = 128 * 1024;
const ACROSS_AT_MOST: u32 = 1024;
/// The sites whose picture is known for as long as Demido runs.
const SITES_AT_MOST: usize = 500;
/// The kinds of picture that are taken.
pub(super) const KINDS: [&str; 4] = ["image/png", "image/x-icon", "image/gif", "image/webp"];

/// The pictures a page names as its own, the one nearest to the size it is drawn at first; then the one sites have had
/// since before they could name one. Run in Demido's own world on the page.
const NAMED: &str = r#"(() => {
  const size = (l) => { const n = parseInt((l.getAttribute('sizes') || '').split(/[x ]/i)[0], 10); return n > 0 ? n : 32; };
  const far = (l) => { const n = size(l); return n < 32 ? 64 - n : n - 32; };
  const named = [...document.querySelectorAll('link[rel~="icon" i][href]')].slice(0, 50).filter((l) => !/svg/i.test(l.type) && !/\.svg([?#]|$)/i.test(l.href)).sort((a, b) => far(a) - far(b));
  return [...named.slice(0, 3).map((l) => l.href), new URL('/favicon.ico', location.href).href];
})()"#;

/// A site's picture, as it was checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// Of its bytes: the same picture has the same name.
    pub id: String,
    pub kind: &'static str,
    pub bytes: Arc<Vec<u8>>,
}

/// The pictures that were seen since Demido started, by site; `None` for a site that has none to take.
#[derive(Default)]
pub(super) struct Seen(Mutex<HashMap<String, Option<Icon>>>);

impl Seen {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, Option<Icon>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What is known of a site's picture: nothing yet (`None`), that it has none, or the picture.
    pub(super) fn of(&self, site: &str) -> Option<Option<Icon>> {
        self.all().get(site).cloned()
    }

    pub(super) fn keep(&self, site: &str, icon: Option<Icon>) {
        let mut all = self.all();
        if all.len() >= SITES_AT_MOST {
            all.clear();
        }
        all.insert(site.to_string(), icon);
    }

    pub(super) fn by_id(&self, id: &str) -> Option<Icon> {
        self.all().values().flatten().find(|i| i.id == id).cloned()
    }

    pub(super) fn forget(&self) {
        self.all().clear();
    }
}

/// Takes a picture for what its bytes are, if it is one of those that are taken.
pub(super) fn taken(bytes: Vec<u8>) -> Option<Icon> {
    if bytes.len() > AT_MOST {
        return None;
    }
    let kind = kind_of(&bytes)?;
    let id = Sha256::digest(&bytes).iter().take(16).map(|b| format!("{b:02x}")).collect();
    Some(Icon { id, kind, bytes: Arc::new(bytes) })
}

fn small(across: u32, high: u32) -> bool {
    (1..=ACROSS_AT_MOST).contains(&across) && (1..=ACROSS_AT_MOST).contains(&high)
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// What a picture is, by its first bytes, when it is a kind that is taken and small.
fn kind_of(b: &[u8]) -> Option<&'static str> {
    let is = |yes: bool, kind| yes.then_some(kind);
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return is(png(b), KINDS[0]);
    }
    if b.starts_with(&[0, 0, 1, 0]) {
        return is(ico(b).unwrap_or(false), KINDS[1]);
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return is(small(le16(b, 6)?, le16(b, 8)?), KINDS[2]);
    }
    if b.starts_with(b"RIFF") && b.get(8..12)? == b"WEBP" {
        return is(webp(b).is_some_and(|(across, high)| small(across, high)), KINDS[3]);
    }
    None
}

fn png(b: &[u8]) -> bool {
    let be = |at: usize| b.get(at..at + 4).and_then(|x| x.try_into().ok()).map(u32::from_be_bytes);
    b.get(12..16) == Some(b"IHDR") && be(16).zip(be(20)).is_some_and(|(across, high)| small(across, high))
}

/// An ICO holds several pictures, each a PNG or the inside of a BMP: all of them are looked at, for any may be drawn.
fn ico(b: &[u8]) -> Option<bool> {
    let count = le16(b, 4)? as usize;
    if !(1..=64).contains(&count) {
        return Some(false);
    }
    for n in 0..count {
        let entry = 6 + n * 16;
        let (size, at) = (le32(b, entry + 8)? as usize, le32(b, entry + 12)? as usize);
        let one = b.get(at..at.checked_add(size)?)?;
        // The inside of a BMP counts its mask in its height.
        let good = if one.starts_with(b"\x89PNG\r\n\x1a\n") { png(one) } else { le32(one, 0)? == 40 && small(le32(one, 4)?, le32(one, 8)?.div_ceil(2)) };
        if !good {
            return Some(false);
        }
    }
    Some(true)
}

fn webp(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8X" => {
            let three = |at: usize| Some((le32(b, at)? & 0x00ff_ffff) + 1);
            // The last three bytes have none after them in a file that ends there.
            Some((three(24)?, u32::from(*b.get(27)?) + (u32::from(*b.get(28)?) << 8) + (u32::from(*b.get(29)?) << 16) + 1))
        }
        b"VP8L" if *b.get(20)? == 0x2f => {
            let bits = le32(b, 21)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8 " if b.get(23..26)? == [0x9d, 0x01, 0x2a] => Some((le16(b, 26)? & 0x3fff, le16(b, 28)? & 0x3fff)),
        _ => None,
    }
}

/// Reads what the browser holds ready for Demido (a file it fetched, a PDF it wrote), and lets it go. `None`: it is
/// larger than `most`, or the browser stopped giving it.
pub(super) async fn read_stream(cdp: &Cdp, page: &str, handle: &str, most: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let whole = loop {
        let Ok(piece) = cdp.call("IO.read", json!({ "handle": handle, "size": 256 * 1024 }), Some(page)).await else { break false };
        let data = piece.get("data").and_then(Value::as_str).unwrap_or_default();
        if piece.get("base64Encoded").and_then(Value::as_bool) == Some(true) {
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else { break false };
            out.extend(bytes);
        } else {
            out.extend_from_slice(data.as_bytes());
        }
        if out.len() > most {
            break false;
        }
        if piece.get("eof").and_then(Value::as_bool) != Some(false) {
            break true;
        }
    };
    let _ = cdp.call("IO.close", json!({ "handle": handle }), Some(page)).await;
    whole.then_some(out)
}

/// The picture of the site a page is of, fetched by the browser. `None`: it has none that is taken.
pub(super) async fn fetch(cdp: &Cdp, page: &str) -> Option<Icon> {
    let named = super::Browser::in_our_world(cdp, page, NAMED).await.ok()?;
    let frame = cdp.call("Page.getFrameTree", json!({}), Some(page)).await.ok()?.pointer("/frameTree/frame/id")?.as_str()?.to_string();
    for address in named.as_array()?.iter().filter_map(Value::as_str).take(4) {
        if let Some(icon) = one(cdp, page, &frame, address).await.and_then(taken) {
            return Some(icon);
        }
    }
    None
}

async fn one(cdp: &Cdp, page: &str, frame: &str, address: &str) -> Option<Vec<u8>> {
    // Written into the page itself.
    if let Some(data) = address.strip_prefix("data:image/") {
        let (_, data) = data.split_once(";base64,")?;
        return (data.len() <= AT_MOST * 2).then(|| base64::engine::general_purpose::STANDARD.decode(data).ok()).flatten();
    }
    let url = Url::parse(address).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let asked = json!({ "frameId": frame, "url": url.as_str(), "options": { "disableCache": false, "includeCredentials": false } });
    let got = cdp.call("Network.loadNetworkResource", asked, Some(page)).await.ok()?;
    let got = got.get("resource")?;
    let handle = got.get("stream").and_then(Value::as_str)?;
    let bytes = read_stream(cdp, page, handle, AT_MOST).await?;
    (got.get("success").and_then(Value::as_bool) == Some(true) && got.get("httpStatusCode").and_then(Value::as_f64) == Some(200.0)).then_some(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::browser) fn a_png(across: u32, high: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        b.extend(across.to_be_bytes());
        b.extend(high.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    fn an_ico(inside: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0, 0, 1, 0];
        b.extend((inside.len() as u16).to_le_bytes());
        let mut at = 6 + inside.len() * 16;
        for one in inside {
            b.extend([32, 32, 0, 0, 1, 0, 32, 0]);
            b.extend((one.len() as u32).to_le_bytes());
            b.extend((at as u32).to_le_bytes());
            at += one.len();
        }
        inside.iter().for_each(|one| b.extend(one));
        b
    }

    #[test]
    fn a_picture_is_what_its_bytes_say_and_small() {
        let bmp = |across: u32, high: u32| [40u32.to_le_bytes(), across.to_le_bytes(), (high * 2).to_le_bytes()].concat();
        let webp = |inside: &[u8]| [b"RIFF\0\0\0\0WEBP".as_slice(), inside].concat();
        let good: [(Vec<u8>, &str); 7] = [
            (a_png(32, 32), "image/png"),
            (an_ico(&[bmp(16, 16), a_png(256, 256)]), "image/x-icon"),
            (b"GIF89a\x20\0\x20\0".to_vec(), "image/gif"),
            (webp(b"VP8X\x0a\0\0\0\0\0\0\0\x1f\0\0\x1f\0\0"), "image/webp"),
            (webp(b"VP8L\0\0\0\0\x2f\x1f\xc0\x07\0"), "image/webp"),
            (webp(b"VP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x20\0\x20\0"), "image/webp"),
            (a_png(1024, 1024), "image/png"),
        ];
        for (bytes, kind) in good {
            assert_eq!(taken(bytes.clone()).map(|i| i.kind), Some(kind), "{bytes:?}");
        }
        assert_eq!(taken(a_png(32, 32)).unwrap().id, taken(a_png(32, 32)).unwrap().id);
    }

    #[test]
    fn what_only_calls_itself_a_picture_is_not_taken() {
        let mut heavy = a_png(32, 32);
        heavy.resize(AT_MOST + 1, 0);
        for bytes in [
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>".to_vec(),
            b"<!doctype html><script>alert(1)</script>".to_vec(),
            Vec::new(),
            heavy,
            // Drawn, it would take the memory of a wall.
            a_png(60_000, 60_000),
            a_png(0, 32),
            an_ico(&[a_png(32, 32), a_png(60_000, 60_000)]),
            an_ico(&[b"<svg/>".to_vec()]),
            // It says that its picture is past its end.
            [vec![0, 0, 1, 0, 1, 0], [255u8; 16].to_vec()].concat(),
            vec![0, 0, 1, 0, 255, 255],
            b"\x89PNG\r\n\x1a\n".to_vec(),
            b"GIF89a".to_vec(),
            b"RIFF\0\0\0\0WEBPVP8X".to_vec(),
        ] {
            assert_eq!(taken(bytes.clone()), None, "{:?}", &bytes[..bytes.len().min(40)]);
        }
    }

    #[test]
    fn what_is_known_of_sites_does_not_grow_without_end() {
        let seen = Seen::default();
        let icon = taken(a_png(16, 16)).unwrap();
        seen.keep("example.org", Some(icon.clone()));
        seen.keep("none.example", None);
        assert_eq!((seen.of("example.org"), seen.of("none.example"), seen.of("never.example")), (Some(Some(icon.clone())), Some(None), None));
        assert_eq!(seen.by_id(&icon.id), Some(icon));
        for n in 0..SITES_AT_MOST * 3 {
            seen.keep(&format!("{n}.example"), None);
        }
        assert!(seen.all().len() <= SITES_AT_MOST);
    }
}
