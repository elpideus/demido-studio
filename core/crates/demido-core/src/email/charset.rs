//! What a mail's bytes say, in the charset they came in (DECISIONS Y3): the subject, the names, the text and the names of
//! its files. Mail is older than UTF-8, and in Japan, China, Korea and Russia much of it is still written in the
//! charsets of before, under names no list of charsets has, under the wrong name, or under none.
//!
//! - **The name a mail gives is believed when the bytes fit it.** The charsets are encoding_rs's, the ones browsers read;
//!   mail's own seven-bit ones (ISO-2022 in its Japanese, Korean and Chinese kinds, HZ) are read here.
//! - **When they do not fit**, or no name is given: UTF-8 if the bytes are that, else what Firefox's detector (chardetng)
//!   finds, which is told the country of the sender's address.
//! - **A header is put in order before it is parsed** (`header`): its encoded words and its bare bytes become UTF-8, and
//!   the parser then splits the addresses. Words cut in the middle of a character are joined first.

use std::borrow::Cow;

use base64::Engine as _;
use encoding_rs::Encoding;
use mail_parser::Charset;

const ESC: u8 = 0x1b;

/// One way to read bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Known(Charset),
    /// ISO-2022, in any of its kinds: seven bits, the charset changed by escapes.
    Shifted,
    /// HZ: GB 2312 in seven bits, between `~{` and `~}`.
    Hz,
    /// What the detector found.
    Found(&'static Encoding),
}

/// The name the parser knows a charset by, for a name a mail program gave it: `cp932` is Shift_JIS, `win-1251` is
/// windows-1251. `None`: no charset's name.
fn proper_name(label: &str) -> Option<Cow<'static, str>> {
    let l = label.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
    if Charset::from_label(l.as_bytes()).is_some() {
        return Some(l.into());
    }
    let number = &l[l.trim_end_matches(|c: char| c.is_ascii_digit()).len()..];
    // Windows' numbers for its code pages, however the letters before them are written.
    if ["cp", "cp-", "win", "win-", "windows", "windows-", "x-cp", "x-ms-cp", "x-windows-", "ms", "ms-", "ibm", "ibm-", "codepage-"].contains(&&l[..l.len() - number.len()]) {
        let page = match number.parse::<u32>().ok()? {
            874 => "windows-874",
            932 | 943 => "shift_jis",
            936 => "gbk",
            949 => "euc-kr",
            950 => "big5",
            20866 => "koi8-r",
            21866 => "koi8-u",
            50220..=50222 => "iso-2022-jp",
            50225 => "iso-2022-kr",
            51932 => "euc-jp",
            51949 => "euc-kr",
            52936 => "hz-gb-2312",
            54936 => "gb18030",
            65000 => "utf-7",
            65001 => "utf-8",
            n @ 1250..=1258 => return Some(format!("windows-{n}").into()),
            n @ 28591..=28606 => return Some(format!("iso-8859-{}", n - 28590).into()),
            _ => return None,
        };
        return Some(page.into());
    }
    if let Some((_, part)) = l.split_once("8859").filter(|_| l.starts_with("iso")) {
        let part: String = part.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
        return Charset::from_label(format!("iso-8859-{part}").as_bytes()).map(|_| format!("iso-8859-{part}").into());
    }
    const BEGIN: &[(&str, &str)] = &[
        ("utf-8", "utf-8"),
        ("utf8", "utf-8"),
        ("utf7", "utf-7"),
        ("unicode-1-1-utf-7", "utf-7"),
        ("x-unicode-2-0-utf-7", "utf-7"),
        ("latin-1", "iso-8859-1"),
        ("latin-2", "iso-8859-2"),
        ("iso-2022-jp", "iso-2022-jp"),
        ("iso2022-jp", "iso-2022-jp"),
        ("iso2022jp", "iso-2022-jp"),
        ("iso-2022-kr", "iso-2022-kr"),
        ("iso2022-kr", "iso-2022-kr"),
        ("iso-2022-cn", "iso-2022-cn"),
        ("shift", "shift_jis"),
        ("sjis", "shift_jis"),
        ("x-sjis", "shift_jis"),
        ("euc-jp", "euc-jp"),
        ("eucjp", "euc-jp"),
        ("x-euc-jp", "euc-jp"),
        ("euc-jis", "euc-jp"),
        ("gb18030", "gb18030"),
        ("gb2312", "gb18030"),
        ("gbk", "gbk"),
        ("euc-cn", "gb18030"),
        ("euccn", "gb18030"),
        ("hz", "hz-gb-2312"),
        ("big5", "big5"),
        ("big-5", "big5"),
        ("euc-kr", "euc-kr"),
        ("euckr", "euc-kr"),
        ("ks_c", "euc-kr"),
        ("ksc", "euc-kr"),
        ("ks-c", "euc-kr"),
        ("uhc", "euc-kr"),
        ("koi8-u", "koi8-u"),
        ("koi8", "koi8-r"),
        ("tis620", "windows-874"),
        ("tis-620", "windows-874"),
    ];
    BEGIN.iter().find(|(start, _)| l.starts_with(start)).map(|(_, name)| (*name).into())
}

/// How a mail says its bytes are read, by the name it gives. `None`: no name it could be, or `us-ascii`, which bytes
/// that have to be asked about are not.
fn way_of(label: &str) -> Option<Way> {
    let name = proper_name(label)?;
    Some(match name.as_ref() {
        n if n.contains("2022") => Way::Shifted,
        "hz-gb-2312" => Way::Hz,
        "us-ascii" | "ascii" | "ansi_x3.4-1968" | "iso646-us" => return None,
        n => match Charset::from_label(n.as_bytes())? {
            Charset::Replacement | Charset::XUserDefined => return None,
            c => Way::Known(c),
        },
    })
}

impl Way {
    /// The text, and how many characters could not be read.
    fn read<'x>(self, bytes: &'x [u8]) -> (Cow<'x, str>, usize) {
        let counted = |(text, bad): (Cow<'x, str>, bool)| {
            let n = if bad { text.chars().filter(|c| *c == char::REPLACEMENT_CHARACTER).count().max(1) } else { 0 };
            (text, n)
        };
        match self {
            Way::Known(c) => counted(c.decode_checked(bytes)),
            Way::Found(e) => counted(e.decode_without_bom_handling(bytes)),
            Way::Shifted => {
                let (text, bad) = shifted(bytes);
                (text.into(), bad)
            }
            Way::Hz => {
                let (text, bad) = hz(bytes);
                (text.into(), bad)
            }
        }
    }

    /// Charsets of two bytes a character, and Thai's: bytes in them can be good UTF-8 by chance.
    fn far(self) -> bool {
        matches!(self, Way::Known(Charset::ShiftJis | Charset::EucJp | Charset::EucKr | Charset::Big5 | Charset::Gbk | Charset::Gb18030 | Charset::Windows874 | Charset::Tis620))
    }

    /// Whether the text reads as if the name were wrong, though every byte has a meaning in it: accented Western letters
    /// in long runs of different ones, as no Western language has them; Russian with its capitals inside the words, as
    /// KOI8 and Windows' Cyrillic look when one is read as the other; Japanese made mostly of the half-width letters.
    fn doubtful(self, text: &str) -> bool {
        match self {
            Way::Known(Charset::Windows1252 | Charset::Iso8859_15 | Charset::Windows1254 | Charset::Macintosh) => {
                let between = |c: char| c.is_ascii() || matches!(c, '\u{a0}' | '«' | '»' | '€' | '™' | '\u{2000}'..='\u{206f}');
                text.split(between).any(|run| run.chars().count() >= 4 && run.chars().collect::<std::collections::HashSet<_>>().len() >= 3)
            }
            Way::Known(Charset::Windows1251 | Charset::Koi8R | Charset::Koi8U | Charset::Iso8859_5) => {
                let turned = |upper_first: bool| {
                    text.split(|c: char| !c.is_alphabetic()).any(|word| {
                        let mut letters = word.chars().filter(|c| !c.is_ascii());
                        letters.next().is_some_and(|c| c.is_uppercase() == upper_first) && word.chars().count() >= 3 && letters.all(|c| c.is_uppercase() != upper_first)
                    })
                };
                turned(false) && !turned(true)
            }
            Way::Known(Charset::ShiftJis) => {
                let beyond = text.chars().filter(|c| !c.is_ascii()).count();
                let half = text.chars().filter(|c| ('\u{ff61}'..='\u{ff9f}').contains(c)).count();
                half >= 4 && half * 2 > beyond
            }
            _ => false,
        }
    }
}

/// How these bytes are read: by the names given for them, in their order, when the bytes fit; else as they look.
fn choose(labels: &[&str], country: Option<&str>, bytes: &[u8]) -> Way {
    let utf8 = Way::Known(Charset::Utf8);
    let named: Vec<Way> = labels.iter().filter_map(|l| way_of(l)).collect();
    if let Some((mark, _)) = Encoding::for_bom(bytes) {
        return if mark == encoding_rs::UTF_8 { utf8 } else { Way::Known(Charset::Utf16) };
    }
    let wide = |w: &Way| matches!(w, Way::Known(Charset::Utf16 | Charset::Utf16Le | Charset::Utf16Be));
    if bytes.is_ascii() {
        // Said to be of two bytes a character, and not one zero among them: it is not.
        let seven = |w: &&Way| matches!(w, Way::Shifted | Way::Hz | Way::Known(Charset::Utf7)) || (wide(w) && bytes.contains(&0));
        let escaped = bytes.windows(2).any(|w| w[0] == ESC && matches!(w[1], b'$' | b'('));
        return named.iter().find(seven).copied().unwrap_or(if escaped { Way::Shifted } else { utf8 });
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let beyond: Vec<char> = text.chars().filter(|c| !c.is_ascii()).collect();
        let surely = beyond.len() >= 2 && beyond.iter().all(|c| *c >= '\u{800}');
        if surely || !named.first().is_some_and(|w| w.far() || (wide(w) && bytes.contains(&0))) {
            return utf8;
        }
    }
    let mut best: Option<(Way, usize)> = None;
    for way in named.into_iter().chain([utf8]) {
        let (text, bad) = way.read(bytes);
        let beyond = text.chars().filter(|c| !c.is_ascii()).count();
        // A byte or two lost on the way does not make a name wrong.
        let doubtful = way.doubtful(&text);
        if bad * 8 <= beyond && !doubtful {
            return way;
        }
        if best.is_none_or(|(_, b)| bad < b) {
            best = Some((way, bad));
        }
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    let country = country.filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
    let found = Way::Found(detector.guess(country.map(str::as_bytes), chardetng::Utf8Detection::Allow));
    match best {
        Some((way, bad)) if bad < found.read(bytes).1 => way,
        _ => found,
    }
}

/// The text of a part: `label` is the charset its `Content-Type` names. An HTML part may name one itself.
pub(super) fn read(label: Option<&str>, html: bool, country: Option<&str>, bytes: &[u8]) -> String {
    let said = if html { said_in_html(bytes) } else { None };
    let labels: Vec<&str> = [label, said.as_deref()].into_iter().flatten().collect();
    let text = choose(&labels, country, bytes).read(bytes).0;
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_string()
}

/// The charset an HTML page names in its head: `<meta charset=…>`, or in its `http-equiv`.
fn said_in_html(bytes: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let after = head.split("<meta").skip(1).find_map(|m| m.split('>').next()?.split_once("charset=").map(|(_, a)| a.to_string()))?;
    let name: String = after.trim_start_matches(['"', '\'', ' ']).chars().take_while(|c| !matches!(c, '"' | '\'' | ';' | '/' | ' ' | '>')).collect();
    (!name.is_empty()).then_some(name)
}

/// The country at the end of the sender's address, for the detector: `jp` for `news@example.co.jp`.
pub(super) fn country(header: &[u8]) -> Option<String> {
    let from = fields(header).into_iter().find(|f| f.get(..5).is_some_and(|n| n.eq_ignore_ascii_case(b"from:")))?;
    let at = from.iter().rposition(|b| *b == b'@')?;
    let host: String = from[at + 1..].iter().map(|b| *b as char).take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
    let last = host.trim_end_matches('.').rsplit_once('.')?.1.to_ascii_lowercase();
    (last.len() == 2).then_some(last)
}

/// A header's fields, each with the lines it was folded over.
fn fields(header: &[u8]) -> Vec<&[u8]> {
    let (mut out, mut from) = (Vec::new(), 0);
    for (i, b) in header.iter().enumerate() {
        if *b == b'\n' && !matches!(header.get(i + 1), Some(b' ' | b'\t')) {
            out.push(&header[from..=i]);
            from = i + 1;
        }
    }
    if from < header.len() {
        out.push(&header[from..]);
    }
    out
}

/// A header the parser reads rightly: what is written in it as bare bytes, and its encoded words, are in UTF-8. `label` is
/// the charset the message's text is in, which its bare bytes most often are in too; left out, the header's own
/// `Content-Type` is asked.
pub(super) fn header<'x>(block: &'x [u8], label: Option<&str>, country_said: Option<&str>) -> Cow<'x, [u8]> {
    let bare = |f: &[u8]| f.contains(&ESC) || std::str::from_utf8(f).is_err();
    let mut out = Cow::Borrowed(block);
    if bare(block) {
        let own = charset_of(block);
        let labels: Vec<&str> = own.as_deref().into_iter().chain(label).collect();
        let from = country(block);
        // All of it together says more of its charset than a name of two characters does.
        let all: Vec<u8> = fields(block).into_iter().filter(|f| bare(f)).flatten().copied().collect();
        let way = choose(&labels, country_said.or(from.as_deref()), &all);
        out = fields(block).into_iter().flat_map(|f| if bare(f) { way.read(f).0.into_owned().into_bytes() } else { f.to_vec() }).collect::<Vec<u8>>().into();
    }
    if let Some(with) = words_in_order(&out, country_said) {
        out = with.into();
    }
    if let Some(with) = parameters_in_order(&out) {
        out = with.into();
    }
    out
}

/// The charset a header's own `Content-Type` names.
fn charset_of(block: &[u8]) -> Option<String> {
    let field = fields(block).into_iter().find(|f| f.get(..13).is_some_and(|n| n.eq_ignore_ascii_case(b"content-type:")))?;
    let field = String::from_utf8_lossy(field).to_ascii_lowercase();
    let after = field.split_once("charset=")?.1.trim_start_matches('"');
    let name: String = after.chars().take_while(|c| !matches!(c, '"' | ';' | ' ' | '\r' | '\n')).collect();
    (!name.is_empty()).then_some(name)
}

/// One encoded word (RFC 2047) at the start of these bytes: its charset, whether it is base64, what it holds, its length.
fn word(at: &[u8]) -> Option<(&str, bool, &[u8], usize)> {
    let rest = at.strip_prefix(b"=?")?;
    let name = rest.iter().take(80).position(|b| *b == b'?')?;
    let label = std::str::from_utf8(&rest[..name]).ok().filter(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_graphic()))?;
    let how = rest.get(name + 1)?.to_ascii_lowercase();
    if !matches!(how, b'b' | b'q') || rest.get(name + 2) != Some(&b'?') {
        return None;
    }
    let held = &rest[name + 3..];
    // As long as a line of a mail may be, and no longer.
    let end = held[..held.len().min(1000)].windows(2).position(|w| w == b"?=")?;
    // The charset may have a language after it (RFC 2231): `iso-2022-jp*ja`.
    (!held[..end].contains(&b'\n')).then(|| (label.split('*').next().unwrap_or(label), how == b'b', &held[..end], 2 + name + 3 + end + 2))
}

/// The `Q` of RFC 2047: `_` is a space, `=E3` a byte.
fn q(held: &[u8]) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(held.len()), 0);
    while i < held.len() {
        let hex = (held[i] == b'=').then(|| held.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match (held[i], hex) {
            (_, Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (b'_', _) => out.push(b' '),
            (b, _) => out.push(b),
        }
        i += 1;
    }
    out
}

/// The bytes of words that stand one after the other in one charset, joined: a character may be cut between them, and in
/// base64 a group of four letters too. `None`: they hold no base64.
fn joined(words: &[(&str, bool, &[u8], usize)]) -> Option<Vec<u8>> {
    let lenient = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new().with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true),
    );
    let (mut out, mut waiting) = (Vec::new(), Vec::new());
    for (i, (_, base64, held, _)) in words.iter().enumerate() {
        if !base64 {
            out.extend(q(held));
            continue;
        }
        waiting.extend(held.iter().filter(|b| !b.is_ascii_whitespace()));
        let goes_on = waiting.len() % 4 != 0 && !waiting.ends_with(b"=") && words.get(i + 1).is_some_and(|w| w.1);
        if !goes_on {
            out.extend(lenient.decode(&waiting).ok()?);
            waiting.clear();
        }
    }
    Some(out)
}

/// The header with its encoded words in UTF-8. `None`: they are already, or it has none.
fn words_in_order(block: &[u8], country: Option<&str>) -> Option<Vec<u8>> {
    let (mut out, mut i, mut changed) = (Vec::with_capacity(block.len()), 0, false);
    while i < block.len() {
        let Some(first) = word(&block[i..]) else {
            out.push(block[i]);
            i += 1;
            continue;
        };
        // The words after it in the same charset, with nothing but space between.
        let (mut run, mut end) = (vec![first], i + first.3);
        loop {
            let next = end + block[end..].iter().take_while(|b| b.is_ascii_whitespace()).count();
            match word(&block[next..]) {
                Some(w) if next > end && w.0.eq_ignore_ascii_case(first.0) => {
                    run.push(w);
                    end = next + w.3;
                }
                _ => break,
            }
        }
        // UTF-8, each word whole: the parser reads that itself.
        let whole_words = run.iter().all(|w| !w.1 || w.2.len() % 4 == 0);
        let whole = joined(&run).filter(|bytes| !(whole_words && way_of(first.0) == Some(Way::Known(Charset::Utf8)) && std::str::from_utf8(bytes).is_ok()));
        match whole {
            None => out.extend_from_slice(&block[i..end]),
            Some(bytes) => {
                changed = true;
                let text = choose(&[first.0], country, &bytes).read(&bytes).0.into_owned();
                let mut rest = text.as_str();
                let mut pieces = Vec::new();
                // The parser takes a word of up to 998 letters.
                while !rest.is_empty() {
                    let cut = rest.floor_char_boundary(600);
                    pieces.push(format!("=?utf-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(&rest[..cut])));
                    rest = &rest[cut..];
                }
                out.extend_from_slice(pieces.join(" ").as_bytes());
            }
        }
        i = end;
    }
    changed.then_some(out)
}

/// A file's name after RFC 2231 (`filename*=cp932''%93%FA…`), its charset called what the parser knows it by. `None`:
/// there is none to change.
fn parameters_in_order(block: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut i, mut changed) = (Vec::with_capacity(block.len()), 0, false);
    while i < block.len() {
        if block[i..].starts_with(b"*=") {
            let from = i + 2 + usize::from(block.get(i + 2) == Some(&b'"'));
            let len = block[from..].iter().take(40).position(|b| *b == b'\'').unwrap_or(0);
            let label = std::str::from_utf8(&block[from..from + len]).unwrap_or_default();
            if len > 0
                && Charset::from_label(label.as_bytes()).is_none()
                && let Some(name) = proper_name(label)
            {
                out.extend_from_slice(&block[i..from]);
                out.extend_from_slice(name.as_bytes());
                i = from + len;
                changed = true;
                continue;
            }
        }
        out.push(block[i]);
        i += 1;
    }
    changed.then_some(out)
}

/// The sets of characters ISO-2022 changes between.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    Ascii,
    /// JIS X 0201's Latin: a yen sign for the backslash, an overline for the tilde.
    Roman,
    /// JIS X 0201's half-width katakana.
    Kana,
    Jis,
    /// JIS X 0212, the rarer Japanese characters (ISO-2022-JP-1).
    Jis212,
    Gb,
    Ks,
    /// One Demido has no table of (CNS 11643, JIS X 0213's second plane).
    None,
}

/// ISO-2022: Japanese (RFC 1468, and its later kinds), Korean (RFC 1557) and Chinese (RFC 1922) in seven bits. An escape
/// says which set the bytes after it are in. What each set holds is read as its eight-bit charset.
fn shifted(bytes: &[u8]) -> (String, usize) {
    const ESCAPES: &[(&[u8], Set)] = &[
        (b"(B", Set::Ascii),
        (b"(J", Set::Roman),
        (b"(H", Set::Roman),
        (b"(I", Set::Kana),
        (b"$@", Set::Jis),
        (b"$B", Set::Jis),
        (b"$(@", Set::Jis),
        (b"$(B", Set::Jis),
        (b"$(O", Set::Jis),
        (b"$(Q", Set::Jis),
        (b"$(P", Set::None),
        (b"$(D", Set::Jis212),
        (b"$A", Set::Gb),
        (b"$(A", Set::Gb),
        (b"$(C", Set::Ks),
    ];
    // Those of the second place, which SO turns to and SI back from.
    const SECOND: &[(&[u8], Set)] = &[(b"$)C", Set::Ks), (b"$)A", Set::Gb), (b"$)G", Set::None), (b"$)E", Set::None)];
    let (mut out, mut bad) = (String::with_capacity(bytes.len()), 0);
    let (mut first, mut second, mut turned) = (Set::Ascii, Set::Ks, false);
    let mut third: Option<Way> = None;
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest[0] == ESC {
            let after = &rest[1..];
            if let Some((e, set)) = ESCAPES.iter().find(|(e, _)| after.starts_with(e)) {
                (first, turned) = (*set, false);
                i += 1 + e.len();
            } else if let Some((e, set)) = SECOND.iter().find(|(e, _)| after.starts_with(e)) {
                second = *set;
                i += 1 + e.len();
            } else if after.starts_with(b".A") || after.starts_with(b".F") {
                // ISO-2022-JP-2's Western and Greek letters, one at a time after ESC N.
                third = Some(Way::Known(if after[1] == b'A' { Charset::Windows1252 } else { Charset::Iso8859_7 }));
                i += 3;
            } else if let (Some(way), [b'N', byte, ..]) = (third, after) {
                out.push_str(&way.read(&[byte | 0x80]).0);
                i += 3;
            } else if after.starts_with(b"&@") {
                // Says which edition of JIS X 0208 comes; another escape follows.
                i += 3;
            } else {
                i += 1;
            }
            continue;
        }
        match rest[0] {
            0x0e => turned = true,
            0x0f => turned = false,
            b if b <= b' ' => {
                // Korean's turn ends with the line.
                turned &= b != b'\n';
                out.push(b as char);
            }
            b => {
                let set = if turned { second } else { first };
                match set {
                    Set::Ascii | Set::Roman => match b {
                        b'\\' if set == Set::Roman => out.push('\u{a5}'),
                        b'~' if set == Set::Roman => out.push('\u{203e}'),
                        b if b.is_ascii() => out.push(b as char),
                        _ => {
                            bad += 1;
                            out.push(char::REPLACEMENT_CHARACTER);
                        }
                    },
                    Set::Kana => out.push(char::from_u32(0xff61 + (b & 0x7f) as u32 - 0x21).filter(|c| *c <= '\u{ff9f}').unwrap_or(char::REPLACEMENT_CHARACTER)),
                    _ => {
                        let low = rest.get(1).copied().filter(|b| *b > b' ' && *b != ESC);
                        let (high, low) = (b | 0x80, low.map(|b| b | 0x80));
                        let read = match (set, low) {
                            (Set::Jis, Some(low)) => Some(encoding_rs::EUC_JP.decode_without_bom_handling(&[high, low]).0.into_owned()),
                            (Set::Jis212, Some(low)) => Some(encoding_rs::EUC_JP.decode_without_bom_handling(&[0x8f, high, low]).0.into_owned()),
                            (Set::Gb, Some(low)) => Some(encoding_rs::GBK.decode_without_bom_handling(&[high, low]).0.into_owned()),
                            (Set::Ks, Some(low)) => Some(encoding_rs::EUC_KR.decode_without_bom_handling(&[high, low]).0.into_owned()),
                            _ => None,
                        };
                        match read.filter(|t| !t.contains(char::REPLACEMENT_CHARACTER)) {
                            Some(text) => out.push_str(&text),
                            None => {
                                bad += 1;
                                out.push(char::REPLACEMENT_CHARACTER);
                            }
                        }
                        i += usize::from(low.is_some());
                    }
                }
            }
        }
        i += 1;
    }
    (out, bad)
}

/// HZ (RFC 1843): GB 2312 in seven bits between `~{` and `~}`; `~~` is a tilde, and a tilde at a line's end joins it to
/// the next.
fn hz(bytes: &[u8]) -> (String, usize) {
    let (mut out, mut bad, mut chinese, mut i) = (String::with_capacity(bytes.len()), 0, false, 0);
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1).copied()) {
            (b'~', Some(b'{')) => (chinese, i) = (true, i + 1),
            (b'~', Some(b'}')) => (chinese, i) = (false, i + 1),
            (b'~', Some(b'~')) if !chinese => {
                out.push('~');
                i += 1;
            }
            (b'~', Some(b'\n')) if !chinese => i += 1,
            (high, Some(low)) if chinese && high > b' ' && low > b' ' => {
                let text = encoding_rs::GBK.decode_without_bom_handling(&[high | 0x80, low | 0x80]).0.into_owned();
                bad += usize::from(text.contains(char::REPLACEMENT_CHARACTER));
                out.push_str(&text);
                i += 1;
            }
            (b, _) => {
                chinese &= b != b'\n';
                bad += usize::from(!b.is_ascii());
                out.push(if b.is_ascii() { b as char } else { char::REPLACEMENT_CHARACTER });
            }
        }
        i += 1;
    }
    (out, bad)
}

#[cfg(test)]
mod tests;
