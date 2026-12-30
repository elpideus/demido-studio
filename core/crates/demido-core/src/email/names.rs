//! A mailbox's name as people read it, and as an IMAP server writes it (DECISIONS Y21).
//!
//! RFC 3501 (5.1.3) has names in ASCII, everything else in a UTF-7 of its own: "Entwürfe" is `Entw&APw-rfe`. A server
//! that was told `ENABLE UTF8=ACCEPT` (RFC 6855) writes them as they are, and some write UTF-8 without being asked.
//! All three are read here. Demido asks for UTF-8 only of a server that knows nothing else (`UTF8=ONLY`): for the rest a
//! mailbox keeps one name, whatever the server learns to do later.

use base64::Engine as _;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

const BASE64: GeneralPurpose =
    GeneralPurpose::new(&IMAP_MUTF7, GeneralPurposeConfig::new().with_encode_padding(false).with_decode_padding_mode(DecodePaddingMode::RequireNone).with_decode_allow_trailing_bits(true));

/// A name as it is read. One that is not written as the rules say is left as it is.
pub(super) fn read(wire: &str) -> String {
    if !wire.is_ascii() || !wire.contains('&') {
        return wire.to_string();
    }
    let mut out = String::with_capacity(wire.len());
    let mut rest = wire;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('-') else { return wire.to_string() };
        let inner = &rest[at + 1..at + end];
        if inner.is_empty() {
            out.push('&');
        } else {
            let Ok(bytes) = BASE64.decode(inner) else { return wire.to_string() };
            let (pairs, []) = bytes.as_chunks::<2>() else { return wire.to_string() };
            let units: Vec<u16> = pairs.iter().map(|b| u16::from_be_bytes(*b)).collect();
            let Ok(text) = String::from_utf16(&units) else { return wire.to_string() };
            out.push_str(&text);
        }
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    // A name with a line break or the like in it could not be shown, nor be told from another.
    if out.chars().any(char::is_control) { wire.to_string() } else { out }
}

/// A name as a server is told it.
pub(super) fn write(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut other: Vec<u8> = Vec::new();
    let end = |other: &mut Vec<u8>, out: &mut String| {
        if !other.is_empty() {
            out.push('&');
            out.push_str(&BASE64.encode(&*other));
            out.push('-');
            other.clear();
        }
    };
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            end(&mut other, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                other.extend_from_slice(&unit.to_be_bytes());
            }
        }
    }
    end(&mut other, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_accents_are_read_and_written_as_servers_have_them() {
        for (wire, name) in [
            ("INBOX", "INBOX"),
            ("Entw&APw-rfe", "Entwürfe"),
            ("&BB4EQgQ,BEAEMAQyBDsENQQ9BD0ESwQ1-", "Отправленные"),
            ("~peter/mail/&U,BTFw-/&ZeVnLIqe-", "~peter/mail/台北/日本語"),
            ("Tom &- Jerry", "Tom & Jerry"),
            ("&2Dzf5g-", "🏦"),
            ("Citt&AOA-", "Città"),
        ] {
            assert_eq!(read(wire), name);
            assert_eq!(write(name), wire);
        }
    }

    #[test]
    fn a_name_not_written_by_the_rules_is_left_as_it_is() {
        for odd in ["Posta élettronica", "A & B", "half &AP", "&A-", "&!!!!-", "&AAo-"] {
            assert_eq!(read(odd), odd);
        }
    }
}
