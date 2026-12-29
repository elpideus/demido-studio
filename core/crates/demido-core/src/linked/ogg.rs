//! A voice message recorded in the window, made into what WhatsApp sends as one (DECISIONS G24): Opus in an Ogg
//! file. Browsers built on Chromium record Opus in WebM (`MediaRecorder`), so the same Opus packets are taken out
//! of the WebM and put in Ogg (RFC 7845), unchanged: nothing is decoded or encoded again.
//!
//! WebM is EBML: an element is an id and a size (each a variable-length number), then its contents. Only what a
//! recording needs is read: the track's `CodecPrivate` (Opus's own header, `OpusHead`) and each `SimpleBlock` or
//! `Block` (the track number, a time, flags, then one Opus packet). A packet's length in samples is read from its
//! first byte (RFC 6716, 3.1) to set each Ogg page's granule position.

use crate::{Error, Result};

const SEGMENT: u32 = 0x1853_8067;
const CLUSTER: u32 = 0x1F43_B675;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const BLOCK_GROUP: u32 = 0xA0;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK: u32 = 0xA1;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const AUDIO: u32 = 0xE1;
const CHANNELS: u32 = 0x9F;

/// A variable-length number at `at`: its value (without its length marker when `strip`) and its length.
fn vint(data: &[u8], at: usize, strip: bool) -> Option<(u64, usize)> {
    let first = *data.get(at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || at + len > data.len() {
        return None;
    }
    let mut value = if strip { u64::from(first) & ((1u64 << (8 - len)) - 1) } else { u64::from(first) };
    for b in &data[at + 1..at + len] {
        value = (value << 8) | u64::from(*b);
    }
    Some((value, len))
}

/// The Opus packets of a WebM recording, with its `OpusHead` and its number of channels.
/// What is taken out of a recording: Opus's header (when it has one), its number of channels, its packets.
type Recording = (Option<Vec<u8>>, u8, Vec<Vec<u8>>);

fn packets(webm: &[u8]) -> Result<Recording> {
    let bad = || Error::Invalid("The recording is not a WebM file of Opus sound.".into());
    let (mut at, mut head, mut channels, mut opus, mut out) = (0usize, None, 1u8, false, Vec::new());
    while at < webm.len() {
        let Some((id, id_len)) = vint(webm, at, false) else { break };
        let Some((size, size_len)) = vint(webm, at + id_len, true) else { break };
        let start = at + id_len + size_len;
        // An element of unknown size (all ones) or one that holds others is gone into, not over.
        let unknown = size == (1u64 << (7 * size_len)) - 1;
        if matches!(id as u32, SEGMENT | CLUSTER | TRACKS | TRACK_ENTRY | BLOCK_GROUP | AUDIO) || unknown {
            at = start;
            continue;
        }
        let end = start.checked_add(size as usize).filter(|e| *e <= webm.len()).ok_or_else(bad)?;
        let body = &webm[start..end];
        match id as u32 {
            CODEC_ID => opus = body.starts_with(b"A_OPUS"),
            CODEC_PRIVATE => head = Some(body.to_vec()),
            CHANNELS => channels = body.last().copied().unwrap_or(1).max(1),
            SIMPLE_BLOCK | BLOCK => {
                // The track number (a variable-length number), a 16-bit time, a byte of flags, then the packet.
                let (_, n) = vint(body, 0, true).ok_or_else(bad)?;
                if body.len() > n + 3 {
                    out.push(body[n + 3..].to_vec());
                }
            }
            _ => {}
        }
        at = end;
    }
    if !opus || out.is_empty() {
        return Err(bad());
    }
    Ok((head, channels, out))
}

/// How many samples, at 48 kHz, an Opus packet holds (RFC 6716, 3.1).
fn samples(packet: &[u8]) -> u64 {
    let Some(toc) = packet.first() else { return 0 };
    let config = toc >> 3;
    let per_frame: u64 = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config & 3)],
        12..=15 => [480, 960][usize::from(config & 1)],
        _ => [120, 240, 480, 960][usize::from(config & 3)],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u64::from(packet.get(1).map_or(0, |b| b & 0x3F)),
    };
    per_frame * frames
}

/// Ogg's own CRC: polynomial 0x04C11DB7, not reflected, starting at none.
fn crc(data: &[u8]) -> u32 {
    let mut c = 0u32;
    for b in data {
        c ^= u32::from(*b) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04C1_1DB7 } else { c << 1 };
        }
    }
    c
}

/// One Ogg page holding one packet.
fn page(out: &mut Vec<u8>, packet: &[u8], kind: u8, granule: u64, sequence: u32) {
    let start = out.len();
    out.extend_from_slice(b"OggS");
    out.push(0);
    out.push(kind);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&0x4445_4D49u32.to_le_bytes()); // the stream's serial number: "DEMI"
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    // A packet is cut into segments of 255 bytes; one shorter (perhaps empty) ends it.
    let mut lacing = vec![255u8; packet.len() / 255];
    lacing.push((packet.len() % 255) as u8);
    out.push(lacing.len() as u8);
    out.extend_from_slice(&lacing);
    out.extend_from_slice(packet);
    let sum = crc(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&sum.to_le_bytes());
}

/// A WebM recording of Opus sound as an Ogg Opus file, and how long it is in seconds.
pub fn webm_to_ogg(webm: &[u8]) -> Result<(Vec<u8>, u32)> {
    let (head, channels, packets) = packets(webm)?;
    let head = head.filter(|h| h.starts_with(b"OpusHead")).unwrap_or_else(|| {
        // No header kept: Opus's own, for this many channels, with the usual pre-skip of 312 samples.
        let mut h = b"OpusHead".to_vec();
        h.push(1);
        h.push(channels);
        h.extend_from_slice(&312u16.to_le_bytes());
        h.extend_from_slice(&48_000u32.to_le_bytes());
        h.extend_from_slice(&[0, 0, 0]);
        h
    });
    let pre_skip = u64::from(u16::from_le_bytes([head[10], head[11]]));
    let mut tags = b"OpusTags".to_vec();
    let vendor = b"Demido Studio";
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&0u32.to_le_bytes());
    let mut out = Vec::with_capacity(webm.len() + packets.len() * 28 + 128);
    page(&mut out, &head, 0x02, 0, 0);
    page(&mut out, &tags, 0x00, 0, 1);
    let mut granule = 0u64;
    for (i, p) in packets.iter().enumerate() {
        granule += samples(p);
        let last = i + 1 == packets.len();
        // A packet bigger than a page takes is not something a recording makes.
        if p.len() > 255 * 254 {
            return Err(Error::Invalid("The recording has a packet too big for one page.".into()));
        }
        page(&mut out, p, if last { 0x04 } else { 0x00 }, granule, i as u32 + 2);
    }
    let seconds = (granule.saturating_sub(pre_skip) as f64 / 48_000.0).round() as u32;
    Ok((out, seconds.max(1)))
}

/// How long an Ogg Opus file is, in seconds: its last page says how many samples there are up to it.
pub fn seconds(ogg: &[u8]) -> Option<u32> {
    let find = |what: &[u8]| ogg.windows(what.len()).position(|w| w == what);
    let head = find(b"OpusHead")?;
    let pre_skip = u64::from(u16::from_le_bytes(ogg.get(head + 10..head + 12)?.try_into().ok()?));
    let last = ogg.windows(4).rposition(|w| w == b"OggS")?;
    let samples = u64::from_le_bytes(ogg.get(last + 6..last + 14)?.try_into().ok()?);
    Some(((samples.saturating_sub(pre_skip) as f64 / 48_000.0).round() as u32).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An element, as WebM writes one: its id's bytes, a one-byte size, its contents.
    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.push(0x80 | body.len() as u8);
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn a_webm_recording_becomes_an_ogg_opus_file_with_its_packets_unchanged() {
        let mut head = b"OpusHead".to_vec();
        head.extend_from_slice(&[1, 1, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
        let track = el(&[0xAE], &[el(&[0x86], b"A_OPUS"), el(&[0x63, 0xA2], &head), el(&[0xE1], &el(&[0x9F], &[1]))].concat());
        // Two packets: a first byte of 0x78 is Opus's hybrid mode, 20 ms, one frame.
        let block = |n: u8| el(&[0xA3], &[0x81, 0, 0, 0x80, 0x78, n, n]);
        let mut webm = el(&[0x1A, 0x45, 0xDF, 0xA3], b"webm");
        // The segment and the cluster of unknown size, as MediaRecorder writes them.
        webm.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        webm.extend(el(&[0x16, 0x54, 0xAE, 0x6B], &track));
        webm.extend_from_slice(&[0x1F, 0x43, 0xB6, 0x75, 0xFF]);
        webm.extend(el(&[0xE7], &[0]));
        webm.extend(block(1));
        webm.extend(block(2));
        let (ogg, seconds) = webm_to_ogg(&webm).unwrap();
        assert_eq!(seconds, 1);
        let pages: Vec<usize> = ogg.windows(4).enumerate().filter(|(_, w)| w == b"OggS").map(|(i, _)| i).collect();
        assert_eq!(pages.len(), 4, "the header, the tags, and one page for each packet");
        assert_eq!(&ogg[pages[0] + 28..pages[0] + 36], b"OpusHead");
        assert_eq!(ogg[pages[0] + 5], 0x02, "the first page begins the stream");
        assert_eq!(ogg[pages[3] + 5], 0x04, "the last ends it");
        let granule = u64::from_le_bytes(ogg[pages[3] + 6..pages[3] + 14].try_into().unwrap());
        assert_eq!(granule, 1920, "two packets of 960 samples");
        assert_eq!(&ogg[pages[3] + 28..pages[3] + 31], &[0x78, 2, 2], "the packet as it was");
        // Each page's CRC is right: computed again with the field emptied, it is the same.
        for (i, at) in pages.iter().enumerate() {
            let end = pages.get(i + 1).copied().unwrap_or(ogg.len());
            let mut p = ogg[*at..end].to_vec();
            let kept = u32::from_le_bytes(p[22..26].try_into().unwrap());
            p[22..26].copy_from_slice(&[0, 0, 0, 0]);
            assert_eq!(crc(&p), kept);
        }
        assert!(webm_to_ogg(b"not webm").is_err());
    }

    #[test]
    fn an_opus_packet_says_how_long_it_is() {
        assert_eq!(samples(&[0x78]), 960); // CELT, 20 ms, one frame
        assert_eq!(samples(&[0x79]), 1920); // two frames
        assert_eq!(samples(&[0x7B, 0x03]), 2880); // three frames, said in the second byte
        assert_eq!(samples(&[0x08]), 960); // SILK, 20 ms
    }
}
