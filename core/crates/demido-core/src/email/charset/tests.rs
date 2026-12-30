//! Mail in the charsets it comes in: whole messages, as mail programs write them, byte for byte.

use encoding_rs::*;

use super::super::list::Flags;
use super::super::read::{Said, said_in};
use super::super::{Summary, summary_of};
use super::*;

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Text in a charset, as bytes; every character is in it.
fn bytes(charset: &'static Encoding, text: &str) -> Vec<u8> {
    let (bytes, _, lost) = charset.encode(text);
    assert!(!lost, "{text} is not in {}", charset.name());
    bytes.into_owned()
}

fn head(raw: &[u8]) -> Summary {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").map_or(raw.len(), |at| at + 4);
    summary_of("a", "INBOX", 1, 1, Flags::default(), 0, None, &raw[..end]).0
}

/// A message with its subject, its sender's name, its text and its file's name in one charset, under the name `label`
/// gives it.
fn message(label: &str, subject: &[u8], name: &[u8], body: &[u8], file: &[u8]) -> Vec<u8> {
    let mut raw = format!(
        "From: =?{label}?B?{}?= <kaigi@example.com>\r\nTo: me@example.org\r\nSubject: =?{label}?B?{}?=\r\nDate: Tue, 24 Nov 2026 07:30:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain; charset=\"{label}\"\r\nContent-Transfer-Encoding: 8bit\r\n\r\n",
        b64(name),
        b64(subject)
    )
    .into_bytes();
    raw.extend_from_slice(body);
    raw.extend_from_slice(
        format!("\r\n--b1\r\nContent-Type: application/pdf; name=\"=?{label}?B?{}?=\"\r\nContent-Disposition: attachment; filename=\"=?{label}?B?{}?=\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0=\r\n--b1--\r\n", b64(file), b64(file))
            .as_bytes(),
    );
    raw
}

/// The same text in every part of a message, in a charset under one of its names.
fn all_of_it(label: &str, encode: &dyn Fn(&str) -> Vec<u8>, subject: &str, name: &str, body: &str, file: &str) {
    let raw = message(label, &encode(subject), &encode(name), &encode(body), &encode(file));
    let s = head(&raw);
    assert_eq!((s.subject.as_str(), s.from.as_str()), (subject, format!("{name} <kaigi@example.com>").as_str()), "{label}");
    let Said { text, files, .. } = said_in(&raw);
    assert_eq!((text.trim(), files), (body, vec![file.to_string()]), "{label}");
}

#[test]
fn every_charset_mail_comes_in_is_read_in_subject_names_text_and_files() {
    let japanese = ["会議の資料をお送りします", "山田 太郎", "お世話になっております。\n資料をお送りします。ご確認ください。", "会議資料.pdf"];
    let simplified = ["关于会议的通知", "王小明", "您好，\n附件是会议资料，请查收。", "会议资料.pdf"];
    let traditional = ["關於會議的通知", "陳大文", "您好，\n附件是會議資料，請查收。", "會議資料.pdf"];
    let korean = ["회의 자료를 보내드립니다", "김철수", "안녕하세요.\n회의 자료를 첨부합니다. 확인 부탁드립니다.", "회의자료.pdf"];
    let russian = ["Материалы к совещанию", "Иван Петров", "Добрый день!\nМатериалы во вложении.", "Отчёт.pdf"];
    let ukrainian = ["Матеріали до наради", "Олена Ковальчук", "Доброго дня!\nЇх додано до листа.", "Звіт.pdf"];
    let cases: &[(&'static Encoding, &[&str], [&str; 4])] = &[
        (SHIFT_JIS, &["Shift_JIS", "x-sjis", "cp932", "Windows-31J", "ms932"], japanese),
        (EUC_JP, &["EUC-JP", "x-euc-jp", "eucJP-ms", "cp51932"], japanese),
        (ISO_2022_JP, &["ISO-2022-JP", "iso-2022-jp-ms", "cp50220", "CP50221", "iso-2022-jp-2", "csISO2022JP"], japanese),
        (GBK, &["GB2312", "gbk", "x-gbk", "cp936", "GB_2312-80", "euc-cn"], simplified),
        (GB18030, &["GB18030", "gb18030-2005"], simplified),
        (BIG5, &["Big5", "cp950", "big5-eten", "cn-big5"], traditional),
        (EUC_KR, &["EUC-KR", "ks_c_5601-1987", "cp949", "uhc", "ms949"], korean),
        (KOI8_R, &["KOI8-R", "koi8r"], russian),
        (KOI8_U, &["KOI8-U"], ukrainian),
        (WINDOWS_1251, &["windows-1251", "cp1251", "win-1251", "CP-1251"], russian),
        (ISO_8859_5, &["ISO-8859-5"], russian),
        (IBM866, &["ibm866", "cp866"], russian),
        (WINDOWS_1250, &["windows-1250", "cp1250"], ["Žluťoučký kůň", "Jiří Dvořák", "Dobrý den,\npříloha je připojena.", "Zpráva.pdf"]),
        (ISO_8859_2, &["ISO-8859-2", "latin2"], ["Zażółć gęślą jaźń", "Łukasz Żak", "Dzień dobry,\nw załączniku.", "Załącznik.pdf"]),
        (WINDOWS_1252, &["windows-1252", "ISO-8859-1", "iso8859-1", "latin-1"], ["Réunion à l’été", "Søren Müller", "Déjà vu : « garçon » – 5 €", "Résumé.pdf"]),
        (ISO_8859_15, &["ISO-8859-15"], ["Cœur à 5 €", "Zoë", "Un œuf à 2 €.", "Œuvre.pdf"]),
        (WINDOWS_1253, &["windows-1253"], ["Καλημέρα", "Γιώργος", "Σας στέλνω το αρχείο.", "Αρχείο.pdf"]),
        (ISO_8859_7, &["ISO-8859-7"], ["Καλημέρα", "Γιώργος", "Σας στέλνω το αρχείο.", "Αρχείο.pdf"]),
        (WINDOWS_1254, &["windows-1254", "ISO-8859-9"], ["Toplantı çağrısı", "Ayşe Öğüt", "Dosya ektedir, iyi günler.", "Çağrı.pdf"]),
        (WINDOWS_1255, &["windows-1255"], ["שלום רב", "דוד", "הקובץ מצורף.", "מסמך.pdf"]),
        (WINDOWS_1256, &["windows-1256"], ["مرحبا بكم", "أحمد", "الملف مرفق.", "ملف.pdf"]),
        (WINDOWS_1257, &["windows-1257"], ["Žinutė apie šįryt", "Rūta", "Laba diena, failas pridėtas.", "Žinutė.pdf"]),
        (WINDOWS_1258, &["windows-1258"], ["Đơn hàng", "Đăng", "Đơn hàng đã gửi", "Đơn.pdf"]),
        (WINDOWS_874, &["windows-874", "TIS-620"], ["สวัสดีครับ", "สมชาย", "ส่งเอกสารมาให้ครับ", "เอกสาร.pdf"]),
        (UTF_8, &["UTF-8", "utf8", "utf-8"], ["会議 – été 🎉", "山田", "絵文字も 🎉", "資料🎉.pdf"]),
    ];
    for (charset, labels, [subject, name, body, file]) in cases {
        for label in *labels {
            // Vietnamese in windows-1258 writes some accents after their letter: only what is one character in it is used.
            if charset.encode(subject).2 || charset.encode(body).2 || charset.encode(file).2 {
                assert_eq!(*charset, WINDOWS_1258, "{label}");
                all_of_it(label, &|t| bytes(charset, t), "Đơn", name, "Đơn", "Đơn.pdf");
                continue;
            }
            all_of_it(label, &|t| bytes(charset, t), subject, name, body, file);
        }
    }
}

/// The seven-bit kinds no browser reads any more, and mail still has.
#[test]
fn seven_bit_korean_chinese_and_the_later_japanese_are_read() {
    let of = |label: &str, bytes: &[u8]| read(Some(label), false, None, bytes);
    assert_eq!(of("ISO-2022-KR", b"\x1b$)C\x0e>H3gGO<<?d\x0f \x0eH8@G\x0f \x0e@Z7a\x0f"), "안녕하세요 회의 자료");
    assert_eq!(of("HZ-GB-2312", b"~{Dc:C#,;aRiWJAO~} (100~~200)"), "你好，会议资料 (100~200)");
    assert_eq!(of("ISO-2022-CN", b"\x1b$)A\x0e;aRi\x0f ok"), "会议 ok");
    assert_eq!(of("iso-2022-jp-1", b"\x1b$(D<t\x1b$B$5$s$N;qNA\x1b(B"), "彅さんの資料");
    assert_eq!(of("iso-2022-jp-2", b"\x1b$B2q5D\x1b(B \x1b$(CH8@G\x1b(B \x1b$A;aRi\x1b(B \x1b.A\x1bNi"), "会議 회의 会议 é");
    assert_eq!(of("iso-2022-jp", b"\x1b(I6@6E\x1b(B"), "ｶﾀｶﾅ");
    assert_eq!(of("utf-7", b"+TxqLcDBujMdlmQ- ok"), "会議の資料 ok");
    assert_eq!(of("unicode-1-1-utf-7", b"+TxqLcDBujMdlmQ-"), "会議の資料");
    // In a subject and in a file's name too, which the parser alone gives back as one mark for "unreadable".
    let kr = b"\x1b$)C\x0eH8@G\x0f";
    let raw = message("iso-2022-kr", kr, kr, kr, kr);
    let Said { text, files, .. } = said_in(&raw);
    assert_eq!((head(&raw).subject.as_str(), text.trim(), files[0].as_str()), ("회의", "회의", "회의"));
}

/// A character cut between two encoded words, as many programs cut them: in the bytes, in base64's groups of four, and in
/// the Q encoding; the escapes of ISO-2022-JP left out of the second.
#[test]
fn words_cut_in_the_middle_of_a_character_are_whole_again() {
    let subject = "会議の資料をお送りします";
    for (charset, label) in [(SHIFT_JIS, "cp932"), (EUC_JP, "euc-jp"), (UTF_8, "utf-8"), (GB18030, "gb18030"), (ISO_2022_JP, "iso-2022-jp")] {
        let whole = bytes(charset, subject);
        for cut in 1..whole.len() - 1 {
            let raw = format!("Subject: =?{label}?B?{}?=\r\n =?{label}?B?{}?= ok\r\n\r\n", b64(&whole[..cut]), b64(&whole[cut..]));
            assert_eq!(head(raw.as_bytes()).subject, format!("{subject} ok"), "{label} at {cut}");
        }
        let letters = b64(&whole);
        for cut in 1..letters.len() - 4 {
            let raw = format!("Subject: =?{label}?B?{}?=\r\n\t=?{label}?B?{}?=\r\n\r\n", &letters[..cut], &letters[cut..]);
            assert_eq!(head(raw.as_bytes()).subject, subject, "{label}, its base64 cut at {cut}");
        }
        let q: Vec<String> = whole.iter().map(|b| format!("={b:02X}")).collect();
        let raw = format!("Subject: =?{label}?Q?{}?= =?{label}?Q?{}?=\r\n\r\n", q[..5].concat(), q[5..].concat());
        assert_eq!(head(raw.as_bytes()).subject, subject, "{label} in Q");
    }
    // A name with a comma in it, in Japanese: still one sender.
    let name = bytes(ISO_2022_JP, "山田, 太郎");
    let raw = format!("From: =?iso-2022-jp?B?{}?= <taro@example.jp>\r\n\r\n", b64(&name));
    assert_eq!(head(raw.as_bytes()).from, "\"山田, 太郎\" <taro@example.jp>");
}

/// A header with no encoded words at all, its bytes bare, as older programs in Asia and Russia write it; and names of files
/// after RFC 2231.
#[test]
fn bare_headers_and_named_parameters_are_read() {
    let bare = |charset: &'static Encoding, label: &str, from: &str, subject: &str| {
        let kind = if label.is_empty() { String::new() } else { format!("; charset={label}") };
        let raw = [b"From: \"".to_vec(), bytes(charset, from), b"\" <a@example.jp>\r\nSubject: ".to_vec(), bytes(charset, subject), format!("\r\nContent-Type: text/plain{kind}\r\n\r\n").into_bytes()]
            .concat();
        let s = head(&raw);
        assert_eq!((s.from, s.subject), (format!("{from} <a@example.jp>"), subject.to_string()), "{} as {label:?}", charset.name());
    };
    bare(SHIFT_JIS, "Shift_JIS", "表示 太郎", "会議の資料をお送りします");
    bare(SHIFT_JIS, "", "表示 太郎", "会議の資料をお送りします");
    bare(ISO_2022_JP, "ISO-2022-JP", "山田 太郎", "会議の資料をお送りします");
    bare(ISO_2022_JP, "", "山田 太郎", "会議の資料をお送りします");
    bare(EUC_KR, "ks_c_5601-1987", "김철수", "회의 자료를 보내드립니다");
    bare(WINDOWS_1251, "windows-1251", "Иван Петров", "Материалы к совещанию");
    bare(UTF_8, "", "山田 太郎", "会議の資料");
    let pct = |b: &[u8]| b.iter().map(|b| format!("%{b:02X}")).collect::<String>();
    for (charset, label) in [(SHIFT_JIS, "cp932"), (SHIFT_JIS, "Shift_JIS"), (ISO_2022_JP, "iso-2022-jp"), (GBK, "gb2312"), (UTF_8, "utf-8")] {
        let (one, two) = (pct(&bytes(charset, "会")), pct(&bytes(charset, "資料.pdf")));
        let name = |parameter: &str| {
            let raw = format!(
                "Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nx\r\n--b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment;\r\n {parameter}\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0=\r\n--b--\r\n"
            );
            said_in(raw.as_bytes()).files
        };
        if charset != GBK {
            assert_eq!(name(&format!("filename*={label}''{one}{two}")), ["会資料.pdf"], "{label}");
            assert_eq!(name(&format!("filename*0*={label}'ja'{one};\r\n filename*1*={two}")), ["会資料.pdf"], "{label}, in two");
        }
    }
    // The name of a file as bare bytes, in the charset the text is in.
    let raw = [
        b"Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain; charset=Shift_JIS\r\n\r\n".to_vec(),
        bytes(SHIFT_JIS, "資料です。"),
        b"\r\n--b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"".to_vec(),
        bytes(SHIFT_JIS, "表.pdf"),
        b"\"\r\n\r\nx\r\n--b--\r\n".to_vec(),
    ]
    .concat();
    assert_eq!(said_in(&raw).files, ["表.pdf"]);
}

/// The wrong name, or none: what the bytes are is found. And a right name is believed.
#[test]
fn a_wrong_or_missing_name_does_not_make_mail_unreadable() {
    let japanese = "お世話になっております。会議の資料をお送りします。ご確認のほど、よろしくお願いいたします。";
    let russian = "Добрый день! Высылаю материалы к завтрашнему совещанию, посмотрите, пожалуйста.";
    let chinese = "您好，附件是明天会议的资料，请查收。如有问题请随时联系我们。";
    let korean = "안녕하세요. 내일 회의 자료를 첨부합니다. 확인 부탁드립니다.";
    let german = "Schöne Grüße aus Köln, wir hören uns später.";
    let wrong: &[(&'static Encoding, Option<&str>, &str)] = &[
        (UTF_8, None, japanese),
        (UTF_8, Some("iso-8859-1"), japanese),
        (UTF_8, Some("iso-8859-1"), german),
        (UTF_8, Some("us-ascii"), russian),
        (UTF_8, Some("gb2312"), chinese),
        (UTF_8, Some("x-unknown"), german),
        (SHIFT_JIS, None, japanese),
        (SHIFT_JIS, Some("us-ascii"), japanese),
        (SHIFT_JIS, Some("iso-8859-1"), japanese),
        (SHIFT_JIS, Some("utf-8"), japanese),
        (EUC_JP, None, japanese),
        (EUC_JP, Some("shift_jis"), japanese),
        (ISO_2022_JP, None, japanese),
        (ISO_2022_JP, Some("us-ascii"), japanese),
        (ISO_2022_JP, Some("utf-8"), japanese),
        (GBK, None, chinese),
        (GBK, Some("iso-8859-1"), chinese),
        (EUC_KR, None, korean),
        (EUC_KR, Some("utf-8"), korean),
        (WINDOWS_1251, None, russian),
        (WINDOWS_1251, Some("iso-8859-1"), russian),
        (WINDOWS_1251, Some("koi8-r"), russian),
        (KOI8_R, Some("windows-1251"), russian),
        (WINDOWS_1252, None, german),
        (WINDOWS_1252, Some("utf-8"), german),
        // Right names, for text that could be doubted.
        (WINDOWS_1252, Some("iso-8859-1"), "« À » — ÄÖÜ"),
        (WINDOWS_1251, Some("windows-1251"), "СРОЧНО: ответьте"),
        (KOI8_R, Some("koi8-r"), "СРОЧНО"),
        (SHIFT_JIS, Some("shift_jis"), "ﾃｽﾄ送信"),
        (GBK, Some("gb2312"), "联通"),
    ];
    for (charset, label, text) in wrong {
        assert_eq!(read(*label, false, None, &bytes(charset, text)), *text, "{} called {label:?}", charset.name());
    }
    // A byte lost on the way costs its character, not the message.
    let mut cut = bytes(UTF_8, japanese);
    cut.remove(40);
    let read_cut = read(Some("utf-8"), false, None, &cut);
    assert!(read_cut.starts_with("お世話になって") && read_cut.ends_with("お願いいたします。"), "{read_cut}");
    // An HTML part that names its charset only in its head.
    let page = [b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=euc-jp\"></head><body>".to_vec(), bytes(EUC_JP, "資料"), b"</body></html>".to_vec()].concat();
    assert!(read(None, true, None, &page).contains("資料"));
    let raw = [b"Content-Type: text/html\r\n\r\n".to_vec(), page].concat();
    assert_eq!(said_in(&raw).text.trim(), "資料");
    // UTF-16 with its mark.
    let wide: Vec<u8> = [0xfeffu16].into_iter().chain("会議 ok".encode_utf16()).flat_map(u16::to_le_bytes).collect();
    assert_eq!(read(None, false, None, &wide), "会議 ok");
    assert_eq!(read(Some("utf-16"), false, None, "Grüße".as_bytes()), "Grüße", "called two bytes a character, and is not");
}

/// Nothing a stranger writes makes reading fail or go on for ever.
#[test]
fn broken_mail_is_read_as_far_as_it_goes() {
    for raw in [
        &b"Subject: =?iso-2022-jp?B?????=\r\n\r\n"[..],
        b"Subject: =?\r\n\r\n",
        b"Subject: =?cp932?B?\r\n\r\n",
        b"Subject: =?cp932?Q?=8?= =?cp932?Q?=E?=\r\n\r\n",
        b"Subject: \x1b$B\r\n\r\n",
        b"Subject: \x1b\r\n\r\n",
        b"Subject: \x1b$(\r\n\r\n",
        b"\xff\xfe",
        b"",
    ] {
        head(raw);
        said_in(raw);
    }
    let long = [b"Subject: ".to_vec(), b"=?a?b?".repeat(200_000), b"\r\n\r\n".to_vec()].concat();
    let started = std::time::Instant::now();
    head(&long);
    assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
}
