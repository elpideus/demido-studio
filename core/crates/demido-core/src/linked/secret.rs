//! Telegram's secret chats, the part that is only arithmetic (DECISIONS G45): the key two devices agree on, the
//! end-to-end encryption of each message, the secret layer's own objects, and the rules of their sequence
//! numbers. What Telegram is asked and what Demido keeps is `secrets.rs`'s.
//!
//! Written from Telegram's documentation (core.telegram.org/api/end-to-end, and its pages on sequence numbers,
//! perfect forward secrecy and files) and checked against TDLib, Telegram's own library (BSL-1.0): its
//! `SecretChatActor`, `mtproto/Transport` and `DhHandshake`, read on 2026-12-05.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use grammers_crypto::aes::{ige_decrypt, ige_encrypt};
use md5::Md5;
use num_bigint::BigUint;
use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// The layer Demido speaks: TDLib's current one (spoilers and custom emoji in entities).
pub const LAYER: i32 = 144;
/// The oldest layer a message may come in: MTProto 2.0's encryption is required from it on.
pub const OLDEST: i32 = 73;
/// A new key is agreed after this many messages, or after a week, whichever comes first.
pub const REKEY_AFTER: i64 = 100;
pub const REKEY_WEEK_MS: i64 = 7 * 24 * 3_600_000;

/// Bytes from the system's randomness.
pub fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("the system gives randomness");
    b
}

pub fn random_i64() -> i64 {
    i64::from_le_bytes(random(8).try_into().expect("eight bytes"))
}

/// A key two devices agreed on: 256 bytes, and its id (the lower 64 bits of its SHA-1).
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub bytes: Vec<u8>,
    pub id: i64,
}

impl Key {
    pub fn new(bytes: Vec<u8>) -> Self {
        let sha = Sha1::digest(&bytes);
        Self { id: i64::from_le_bytes(sha[12..20].try_into().expect("eight bytes")), bytes }
    }
}

/// Telegram's Diffie-Hellman group, checked: a safe 2048-bit prime, and a generator of the subgroup of prime order.
#[derive(Clone, Debug)]
pub struct Group {
    pub g: u32,
    pub p: BigUint,
}

/// Primes already found safe, so that each is tested once (the test takes a while).
static SAFE: LazyLock<Mutex<HashSet<Vec<u8>>>> = LazyLock::new(Mutex::default);

impl Group {
    pub fn checked(g: i32, p: &[u8]) -> Result<Self, String> {
        let known = SAFE.lock().unwrap_or_else(|e| e.into_inner()).contains(p);
        let n = BigUint::from_bytes_be(p);
        if !known {
            match grammers_crypto::check_dh_prime(&n, g) {
                Ok(true) => {
                    SAFE.lock().unwrap_or_else(|e| e.into_inner()).insert(p.to_vec());
                }
                _ => return Err("Telegram's numbers for the key are not safe ones; no secret chat was started".into()),
            }
        }
        Ok(Self { g: g as u32, p: n })
    }

    /// Both sides check what the other sent: more than 1, less than p - 1, and away from both ends by 2^1984.
    fn sound(&self, g_x: &BigUint) -> Result<(), String> {
        let one = BigUint::from(1u32);
        let edge = BigUint::from(1u32) << (2048 - 64);
        if g_x <= &one || g_x >= &(&self.p - &one) || g_x < &edge || g_x > &(&self.p - &edge) {
            return Err("the other side's half of the key is not a safe one".into());
        }
        Ok(())
    }

    /// This side's half: a secret number (the system's randomness, mixed with Telegram's) and g to its power.
    pub fn half(&self, telegram_random: &[u8]) -> (Vec<u8>, Vec<u8>) {
        loop {
            let mut a = random(256);
            for (x, r) in a.iter_mut().zip(telegram_random) {
                *x ^= r;
            }
            let g_a = BigUint::from(self.g).modpow(&BigUint::from_bytes_be(&a), &self.p);
            if self.sound(&g_a).is_ok() {
                return (a, padded(g_a.to_bytes_be()));
            }
        }
    }

    /// The key, from this side's secret and the other side's half.
    pub fn key(&self, a: &[u8], g_b: &[u8]) -> Result<Key, String> {
        let g_b = BigUint::from_bytes_be(g_b);
        self.sound(&g_b)?;
        Ok(Key::new(padded(g_b.modpow(&BigUint::from_bytes_be(a), &self.p).to_bytes_be())))
    }
}

/// A number as 256 bytes, big-endian.
fn padded(mut b: Vec<u8>) -> Vec<u8> {
    while b.len() < 256 {
        b.insert(0, 0);
    }
    b
}

/// MTProto 2.0's key and initial vector for a message, from its key and `x` (0 for what the chat's creator sends, 8
/// for what the other side sends).
fn kdf(key: &[u8], msg_key: &[u8], x: usize) -> ([u8; 32], [u8; 32]) {
    let a = Sha256::new().chain_update(msg_key).chain_update(&key[x..x + 36]).finalize();
    let b = Sha256::new().chain_update(&key[40 + x..76 + x]).chain_update(msg_key).finalize();
    let mut aes = [0u8; 32];
    let mut iv = [0u8; 32];
    aes[..8].copy_from_slice(&a[..8]);
    aes[8..24].copy_from_slice(&b[8..24]);
    aes[24..].copy_from_slice(&a[24..32]);
    iv[..8].copy_from_slice(&b[..8]);
    iv[8..24].copy_from_slice(&a[8..24]);
    iv[24..].copy_from_slice(&b[24..32]);
    (aes, iv)
}

fn msg_key(key: &[u8], x: usize, data: &[u8]) -> [u8; 16] {
    let large = Sha256::new().chain_update(&key[88 + x..120 + x]).chain_update(data).finalize();
    large[8..24].try_into().expect("sixteen bytes")
}

/// A message encrypted for the other side: the key's id, the message's key, and the message, its length first and
/// 12 to 1024 random bytes after it.
pub fn encrypt(key: &Key, creator: bool, payload: &[u8]) -> Vec<u8> {
    let x = if creator { 0 } else { 8 };
    let mut data = (payload.len() as u32).to_le_bytes().to_vec();
    data.extend_from_slice(payload);
    let mut pad = 12 + (16 - (data.len() + 12) % 16) % 16;
    // A random number of whole blocks more, as MTProto 2.0 allows, so that lengths say less.
    let more = usize::from(random(1)[0] % 16) * 16;
    if pad + more <= 1024 {
        pad += more;
    }
    data.extend(random(pad));
    let mk = msg_key(&key.bytes, x, &data);
    let (aes, iv) = kdf(&key.bytes, &mk, x);
    ige_encrypt(&mut data, &aes, &iv);
    let mut out = key.id.to_le_bytes().to_vec();
    out.extend_from_slice(&mk);
    out.extend(data);
    out
}

/// A message from the other side, decrypted with whichever key it names (the current one, or the one before or
/// after a key change). Answers the key's id and the message.
pub fn decrypt(keys: &[&Key], creator: bool, bytes: &[u8]) -> Result<(i64, Vec<u8>), String> {
    if bytes.len() < 24 + 16 || !(bytes.len() - 24).is_multiple_of(16) {
        return Err("a secret message of a wrong length".into());
    }
    let id = i64::from_le_bytes(bytes[..8].try_into().expect("eight bytes"));
    let key = keys.iter().find(|k| k.id == id).ok_or("a secret message under a key this chat does not have")?;
    let x = if creator { 8 } else { 0 };
    let mk = &bytes[8..24];
    let mut data = bytes[24..].to_vec();
    let (aes, iv) = kdf(&key.bytes, mk, x);
    ige_decrypt(&mut data, &aes, &iv);
    let real = msg_key(&key.bytes, x, &data);
    if real.iter().zip(mk).fold(0u8, |d, (a, b)| d | (a ^ b)) != 0 {
        return Err("a secret message that does not check out (its key differs)".into());
    }
    let len = u32::from_le_bytes(data[..4].try_into().expect("four bytes")) as usize;
    if len > data.len() - 4 {
        return Err("a secret message whose length is wrong".into());
    }
    let pad = data.len() - 4 - len;
    if !(12..=1024).contains(&pad) {
        return Err("a secret message whose padding is wrong".into());
    }
    Ok((id, data[4..4 + len].to_vec()))
}

/// A file's fingerprint, which Telegram keeps beside the encrypted file: MD5 of its key and initial vector, the first
/// four bytes XORed with the next four.
pub fn file_fingerprint(key: &[u8], iv: &[u8]) -> i32 {
    let d = Md5::new().chain_update(key).chain_update(iv).finalize();
    i32::from_le_bytes(d[..4].try_into().expect("four")) ^ i32::from_le_bytes(d[4..8].try_into().expect("four"))
}

/// A file decrypted in place, its padding cut off.
pub fn decrypt_file(data: &mut Vec<u8>, key: &[u8], iv: &[u8], size: usize) -> Result<(), String> {
    let key: [u8; 32] = key.try_into().map_err(|_| "a file key of a wrong length")?;
    let iv: [u8; 32] = iv.try_into().map_err(|_| "a file's initial vector of a wrong length")?;
    data.truncate(data.len() - data.len() % 16);
    ige_decrypt(data, &key, &iv);
    data.truncate(size.min(data.len()));
    Ok(())
}

/// A file encrypted to send: a new key and initial vector, the file padded to whole blocks.
pub fn encrypt_file(data: &[u8]) -> (Vec<u8>, [u8; 32], [u8; 32]) {
    let key: [u8; 32] = random(32).try_into().expect("32");
    let iv: [u8; 32] = random(32).try_into().expect("32");
    let mut out = data.to_vec();
    let pad = (16 - out.len() % 16) % 16;
    out.extend(random(pad));
    ige_encrypt(&mut out, &key, &iv);
    (out, key, iv)
}

/* ───────── the secret layer's objects ───────── */

/// A message of the secret layer, with its sequence numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Layered {
    pub layer: i32,
    pub in_seq: i32,
    pub out_seq: i32,
    pub message: Secret,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Secret {
    Message(Box<Message>),
    Service { random_id: i64, action: Action },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub random_id: i64,
    /// Seconds it lasts once seen; 0 forever.
    pub ttl: i32,
    pub text: String,
    /// As Demido's lines say them (`tg.rs`, `entities_of`).
    pub entities: Vec<Value>,
    pub media: Option<Media>,
    pub reply_to: Option<i64>,
    pub silent: bool,
    pub grouped: Option<i64>,
    pub via_bot: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Media {
    /// A file: a photo, a video, a document, a voice message, a sound, a sticker, a GIF.
    File(File),
    Place {
        lat: f64,
        long: f64,
        title: String,
        address: String,
    },
    Contact {
        phone: String,
        first: String,
        last: String,
    },
    Page {
        url: String,
    },
    /// A sticker of a public set, by reference (Telegram's own documents, not encrypted).
    Sticker {
        emoji: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    /// `image`, `video`, `gif`, `voice`, `audio`, `sticker` or `document`.
    pub kind: String,
    pub mime: String,
    pub name: Option<String>,
    pub size: i64,
    pub key: Vec<u8>,
    pub iv: Vec<u8>,
    pub thumb: Vec<u8>,
    pub w: i32,
    pub h: i32,
    pub seconds: i32,
    pub waveform: Option<Vec<u8>>,
    pub emoji: Option<String>,
    pub caption: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Ttl(i32),
    Read(Vec<i64>),
    Delete(Vec<i64>),
    Screenshot(Vec<i64>),
    Flush,
    Resend {
        from: i32,
        to: i32,
    },
    Layer(i32),
    /// `typing`, `recording` or `paused`.
    Typing(&'static str),
    RequestKey {
        exchange: i64,
        g_a: Vec<u8>,
    },
    AcceptKey {
        exchange: i64,
        g_b: Vec<u8>,
        fingerprint: i64,
    },
    AbortKey(i64),
    CommitKey {
        exchange: i64,
        fingerprint: i64,
    },
    Noop,
}

/* TL, as the secret layer writes it: little-endian numbers; bytes and strings with their length first and padded
to four; vectors with their constructor and count. */

#[derive(Default)]
struct W(Vec<u8>);

impl W {
    fn int(&mut self, v: i32) {
        self.0.extend(v.to_le_bytes());
    }
    fn id(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn long(&mut self, v: i64) {
        self.0.extend(v.to_le_bytes());
    }
    fn bytes(&mut self, b: &[u8]) {
        let start = self.0.len();
        if b.len() < 254 {
            self.0.push(b.len() as u8);
        } else {
            self.0.push(254);
            self.0.extend(&(b.len() as u32).to_le_bytes()[..3]);
        }
        self.0.extend(b);
        while !(self.0.len() - start).is_multiple_of(4) {
            self.0.push(0);
        }
    }
    fn string(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn longs(&mut self, v: &[i64]) {
        self.id(0x1cb5c415);
        self.int(v.len() as i32);
        for x in v {
            self.long(*x);
        }
    }
}

struct R<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let got = self.b.get(self.at..self.at + n).ok_or("a secret message cut short")?;
        self.at += n;
        Ok(got)
    }
    fn int(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("four")))
    }
    fn id(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("four")))
    }
    fn long(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().expect("eight")))
    }
    fn double(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().expect("eight")))
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let first = self.take(1)?[0];
        let (len, head) = if first == 254 {
            let l = self.take(3)?;
            (usize::from(l[0]) | usize::from(l[1]) << 8 | usize::from(l[2]) << 16, 4)
        } else {
            (usize::from(first), 1)
        };
        let got = self.take(len)?.to_vec();
        let pad = (4 - (head + len) % 4) % 4;
        self.take(pad)?;
        Ok(got)
    }
    fn string(&mut self) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.bytes()?).into_owned())
    }
    fn vector<T>(&mut self, mut one: impl FnMut(&mut Self) -> Result<T, String>) -> Result<Vec<T>, String> {
        if self.id()? != 0x1cb5c415 {
            return Err("a secret message with a broken list".into());
        }
        let n = self.int()?;
        if !(0..=10_000).contains(&n) {
            return Err("a secret message with a list too long".into());
        }
        (0..n).map(|_| one(self)).collect()
    }
}

impl Layered {
    /// As it is encrypted: `decryptedMessageLayer`, with 15 to 31 random bytes the layer asks for.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = W::default();
        w.id(0x1be31789);
        w.bytes(&random(15 + usize::from(random(1)[0] % 17)));
        w.int(self.layer);
        w.int(self.in_seq);
        w.int(self.out_seq);
        write_secret(&mut w, &self.message);
        w.0
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, String> {
        let mut r = R { b, at: 0 };
        if r.id()? != 0x1be31789 {
            return Err("a secret message of a layer older than 17, which Demido does not read".into());
        }
        r.bytes()?;
        let layer = r.int()?;
        let in_seq = r.int()?;
        let out_seq = r.int()?;
        let message = read_secret(&mut r)?;
        Ok(Self { layer, in_seq, out_seq, message })
    }
}

fn write_secret(w: &mut W, s: &Secret) {
    match s {
        Secret::Message(m) => {
            let flags = (u32::from(m.silent) << 5)
                | (u32::from(m.media.is_some()) << 9)
                | (u32::from(!m.entities.is_empty()) << 7)
                | (u32::from(m.via_bot.is_some()) << 11)
                | (u32::from(m.reply_to.is_some()) << 3)
                | (u32::from(m.grouped.is_some()) << 17);
            w.id(0x91cc4674);
            w.id(flags);
            w.long(m.random_id);
            w.int(m.ttl);
            w.string(&m.text);
            if let Some(media) = &m.media {
                write_media(w, media);
            }
            if !m.entities.is_empty() {
                let known: Vec<&Value> = m.entities.iter().filter(|e| entity_id(e).is_some()).collect();
                w.id(0x1cb5c415);
                w.int(known.len() as i32);
                for e in known {
                    write_entity(w, e);
                }
            }
            if let Some(b) = &m.via_bot {
                w.string(b);
            }
            if let Some(r) = m.reply_to {
                w.long(r);
            }
            if let Some(g) = m.grouped {
                w.long(g);
            }
        }
        Secret::Service { random_id, action } => {
            w.id(0x73164160);
            w.long(*random_id);
            write_action(w, action);
        }
    }
}

fn write_media(w: &mut W, m: &Media) {
    match m {
        Media::File(f) if f.kind == "image" => {
            w.id(0xf1fa8d78);
            w.bytes(&f.thumb);
            w.int(if f.thumb.is_empty() { 0 } else { 90 });
            w.int(if f.thumb.is_empty() { 0 } else { 90 });
            w.int(f.w);
            w.int(f.h);
            w.int(f.size as i32);
            w.bytes(&f.key);
            w.bytes(&f.iv);
            w.string(&f.caption);
        }
        Media::File(f) => {
            w.id(0x6abd9782);
            w.bytes(&f.thumb);
            w.int(if f.thumb.is_empty() { 0 } else { 90 });
            w.int(if f.thumb.is_empty() { 0 } else { 90 });
            w.string(&f.mime);
            w.long(f.size);
            w.bytes(&f.key);
            w.bytes(&f.iv);
            let mut attributes = W::default();
            let mut n = 0;
            if let Some(name) = &f.name {
                attributes.id(0x15590068);
                attributes.string(name);
                n += 1;
            }
            match f.kind.as_str() {
                "voice" | "audio" => {
                    let voice = f.kind == "voice";
                    attributes.id(0x9852f9c6);
                    attributes.id((u32::from(voice) << 10) | (u32::from(f.waveform.is_some()) << 2));
                    attributes.int(f.seconds);
                    if let Some(wave) = &f.waveform {
                        attributes.bytes(wave);
                    }
                    n += 1;
                }
                "video" | "gif" => {
                    attributes.id(0x0ef02ce6);
                    attributes.id(0);
                    attributes.int(f.seconds);
                    attributes.int(f.w);
                    attributes.int(f.h);
                    n += 1;
                    if f.kind == "gif" {
                        attributes.id(0x11b58939);
                        n += 1;
                    }
                }
                "sticker" => {
                    attributes.id(0x3a556302);
                    attributes.string(f.emoji.as_deref().unwrap_or(""));
                    attributes.id(0xffb62b95);
                    attributes.id(0x6c37c15c);
                    attributes.int(f.w);
                    attributes.int(f.h);
                    n += 2;
                }
                _ => {}
            }
            w.id(0x1cb5c415);
            w.int(n);
            w.0.extend(attributes.0);
            w.string(&f.caption);
        }
        Media::Place { lat, long, title, address } if title.is_empty() && address.is_empty() => {
            w.id(0x35480a59);
            w.0.extend(lat.to_le_bytes());
            w.0.extend(long.to_le_bytes());
        }
        Media::Place { lat, long, title, address } => {
            w.id(0x8a0df56f);
            w.0.extend(lat.to_le_bytes());
            w.0.extend(long.to_le_bytes());
            w.string(title);
            w.string(address);
            w.string("");
            w.string("");
        }
        Media::Contact { phone, first, last } => {
            w.id(0x588a0a97);
            w.string(phone);
            w.string(first);
            w.string(last);
            w.int(0);
        }
        Media::Page { url } => {
            w.id(0xe50511d8);
            w.string(url);
        }
        Media::Sticker { .. } => w.id(0x089f5c4a),
    }
}

fn entity_id(e: &Value) -> Option<u32> {
    Some(match e["kind"].as_str()? {
        "bold" => 0xbd610bc9,
        "italic" => 0x826f8b60,
        "underline" => 0x9c4e7e8b,
        "strike" => 0xbf0693d4,
        "code" => 0x28a20571,
        "pre" => 0x73924be0,
        "spoiler" => 0x32ca960f,
        "quote" => 0x020df5d0,
        "link" => 0x76a6d327,
        "url" => 0x6ed02538,
        "email" => 0x64e475c2,
        "phone" => 0x9b69e34b,
        "mention" => 0xfa04579d,
        "hashtag" => 0x6f635b0d,
        "command" => 0x6cef8ac7,
        _ => return None,
    })
}

fn write_entity(w: &mut W, e: &Value) {
    let Some(id) = entity_id(e) else { return };
    w.id(id);
    w.int(e["offset"].as_i64().unwrap_or(0) as i32);
    w.int(e["length"].as_i64().unwrap_or(0) as i32);
    match e["kind"].as_str() {
        Some("pre") => w.string(e["language"].as_str().unwrap_or("")),
        Some("link") => w.string(e["url"].as_str().unwrap_or("")),
        _ => {}
    }
}

fn write_action(w: &mut W, a: &Action) {
    match a {
        Action::Ttl(s) => {
            w.id(0xa1733aec);
            w.int(*s);
        }
        Action::Read(ids) => {
            w.id(0x0c4f40be);
            w.longs(ids);
        }
        Action::Delete(ids) => {
            w.id(0x65614304);
            w.longs(ids);
        }
        Action::Screenshot(ids) => {
            w.id(0x8ac1f475);
            w.longs(ids);
        }
        Action::Flush => w.id(0x6719e45c),
        Action::Resend { from, to } => {
            w.id(0x511110b0);
            w.int(*from);
            w.int(*to);
        }
        Action::Layer(l) => {
            w.id(0xf3048883);
            w.int(*l);
        }
        Action::Typing(state) => {
            w.id(0xccb27641);
            w.id(match *state {
                "recording" => 0xd52f73f7,
                "paused" => 0xfd5ec8f5,
                _ => 0x16bf744e,
            });
        }
        Action::RequestKey { exchange, g_a } => {
            w.id(0xf3c9611b);
            w.long(*exchange);
            w.bytes(g_a);
        }
        Action::AcceptKey { exchange, g_b, fingerprint } => {
            w.id(0x6fe1735b);
            w.long(*exchange);
            w.bytes(g_b);
            w.long(*fingerprint);
        }
        Action::AbortKey(exchange) => {
            w.id(0xdd05ec6b);
            w.long(*exchange);
        }
        Action::CommitKey { exchange, fingerprint } => {
            w.id(0xec2e0b9b);
            w.long(*exchange);
            w.long(*fingerprint);
        }
        Action::Noop => w.id(0xa82fdd63),
    }
}

fn read_secret(r: &mut R) -> Result<Secret, String> {
    match r.id()? {
        // Today's, and layer 46's, which lacks `silent` and `grouped_id`.
        id @ (0x91cc4674 | 0x36b091de) => {
            let flags = r.id()?;
            let random_id = r.long()?;
            let ttl = r.int()?;
            let text = r.string()?;
            let media = if flags & (1 << 9) != 0 { read_media(r)? } else { None };
            let entities = if flags & (1 << 7) != 0 { r.vector(read_entity)?.into_iter().flatten().collect() } else { Vec::new() };
            let via_bot = if flags & (1 << 11) != 0 { Some(r.string()?) } else { None };
            let reply_to = if flags & (1 << 3) != 0 { Some(r.long()?) } else { None };
            let grouped = if id == 0x91cc4674 && flags & (1 << 17) != 0 { Some(r.long()?) } else { None };
            Ok(Secret::Message(Box::new(Message { random_id, ttl, text, entities, media, reply_to, silent: flags & (1 << 5) != 0, grouped, via_bot })))
        }
        // Layer 23's and layer 8's.
        0x204d3878 => {
            let random_id = r.long()?;
            let ttl = r.int()?;
            let text = r.string()?;
            let media = read_media(r)?;
            Ok(Secret::Message(Box::new(Message { random_id, ttl, text, media, ..Message::default() })))
        }
        0x1f814f1f => {
            let random_id = r.long()?;
            r.bytes()?;
            let text = r.string()?;
            let media = read_media(r)?;
            Ok(Secret::Message(Box::new(Message { random_id, text, media, ..Message::default() })))
        }
        0x73164160 => {
            let random_id = r.long()?;
            Ok(Secret::Service { random_id, action: read_action(r)? })
        }
        0xaa48327d => {
            let random_id = r.long()?;
            r.bytes()?;
            Ok(Secret::Service { random_id, action: read_action(r)? })
        }
        other => Err(format!("a secret message of a kind Demido does not know ({other:#x})")),
    }
}

fn read_action(r: &mut R) -> Result<Action, String> {
    Ok(match r.id()? {
        0xa1733aec => Action::Ttl(r.int()?),
        0x0c4f40be => Action::Read(r.vector(|r| r.long())?),
        0x65614304 => Action::Delete(r.vector(|r| r.long())?),
        0x8ac1f475 => Action::Screenshot(r.vector(|r| r.long())?),
        0x6719e45c => Action::Flush,
        0x511110b0 => Action::Resend { from: r.int()?, to: r.int()? },
        0xf3048883 => Action::Layer(r.int()?),
        0xccb27641 => Action::Typing(match r.id()? {
            0xd52f73f7 | 0x88f27fbc => "recording",
            0xfd5ec8f5 => "paused",
            _ => "typing",
        }),
        0xf3c9611b => Action::RequestKey { exchange: r.long()?, g_a: r.bytes()? },
        0x6fe1735b => Action::AcceptKey { exchange: r.long()?, g_b: r.bytes()?, fingerprint: r.long()? },
        0xdd05ec6b => Action::AbortKey(r.long()?),
        0xec2e0b9b => Action::CommitKey { exchange: r.long()?, fingerprint: r.long()? },
        0xa82fdd63 => Action::Noop,
        other => return Err(format!("a secret action Demido does not know ({other:#x})")),
    })
}

fn read_entity(r: &mut R) -> Result<Option<Value>, String> {
    let id = r.id()?;
    let (offset, length) = (r.int()?, r.int()?);
    let kind = match id {
        0xbd610bc9 => "bold",
        0x826f8b60 => "italic",
        0x9c4e7e8b => "underline",
        0xbf0693d4 => "strike",
        0x28a20571 => "code",
        0x32ca960f => "spoiler",
        0x020df5d0 => "quote",
        0x6ed02538 => "url",
        0x64e475c2 => "email",
        0x9b69e34b => "phone",
        0xfa04579d => "mention",
        0x6f635b0d | 0x4c4e743f => "hashtag",
        0x6cef8ac7 => "command",
        0x73924be0 => return Ok(Some(json!({ "kind": "pre", "offset": offset, "length": length, "language": r.string()? }))),
        0x76a6d327 => return Ok(Some(json!({ "kind": "link", "offset": offset, "length": length, "url": r.string()? }))),
        0x352dca58 => {
            r.int()?;
            "mention"
        }
        0xc8cf05f8 => {
            r.long()?;
            return Ok(None);
        }
        // Unknown and bank cards: their place is kept, nothing is drawn.
        0xbb92ba95 | 0x761e6af4 => return Ok(None),
        other => return Err(format!("an entity Demido does not know ({other:#x})")),
    };
    Ok(Some(json!({ "kind": kind, "offset": offset, "length": length })))
}

/// A photo size (only in a sticker of a public set): read past.
fn skip_photo_size(r: &mut R) -> Result<(), String> {
    let id = r.id()?;
    r.string()?;
    match id {
        0x0e17e23c => {}
        0x77bfb61b | 0xe9a734fa => {
            match r.id()? {
                0x7c596b46 => {
                    r.long()?;
                    r.int()?;
                    r.long()?;
                }
                0x53d69076 => {
                    r.int()?;
                    r.long()?;
                    r.int()?;
                    r.long()?;
                }
                other => return Err(format!("a file place Demido does not know ({other:#x})")),
            }
            r.int()?;
            r.int()?;
            if id == 0x77bfb61b {
                r.int()?;
            } else {
                r.bytes()?;
            }
        }
        other => return Err(format!("a photo size Demido does not know ({other:#x})")),
    }
    Ok(())
}

/// A document's attributes, into the file they describe.
fn read_attributes(r: &mut R, f: &mut File) -> Result<(), String> {
    let mut animated = false;
    let n = {
        if r.id()? != 0x1cb5c415 {
            return Err("a secret message with a broken list".into());
        }
        r.int()?
    };
    for _ in 0..n {
        match r.id()? {
            0x6c37c15c => {
                f.w = r.int()?;
                f.h = r.int()?;
            }
            0x11b58939 => animated = true,
            0xfb0a5727 => f.kind = "sticker".into(),
            0x3a556302 => {
                f.kind = "sticker".into();
                f.emoji = Some(r.string()?);
                match r.id()? {
                    0x861cc8a0 => {
                        r.string()?;
                    }
                    0x9de7a269 => {
                        r.long()?;
                        r.long()?;
                    }
                    _ => {}
                }
            }
            0x5910cccb => {
                f.seconds = r.int()?;
                f.w = r.int()?;
                f.h = r.int()?;
                f.kind = "video".into();
            }
            0x0ef02ce6 => {
                r.id()?;
                f.seconds = r.int()?;
                f.w = r.int()?;
                f.h = r.int()?;
                f.kind = "video".into();
            }
            0x051448e5 => {
                f.seconds = r.int()?;
                f.kind = "audio".into();
            }
            0xded218e0 => {
                f.seconds = r.int()?;
                r.string()?;
                r.string()?;
                f.kind = "audio".into();
            }
            0x9852f9c6 => {
                let flags = r.id()?;
                f.seconds = r.int()?;
                if flags & 1 != 0 {
                    r.string()?;
                }
                if flags & 2 != 0 {
                    r.string()?;
                }
                if flags & 4 != 0 {
                    f.waveform = Some(r.bytes()?);
                }
                f.kind = if flags & (1 << 10) != 0 { "voice" } else { "audio" }.into();
            }
            0x15590068 => f.name = Some(r.string()?),
            other => return Err(format!("a file's attribute Demido does not know ({other:#x})")),
        }
    }
    if animated && f.kind == "video" {
        f.kind = "gif".into();
    }
    Ok(())
}

fn read_media(r: &mut R) -> Result<Option<Media>, String> {
    let thumb = |r: &mut R, f: &mut File| -> Result<(), String> {
        f.thumb = r.bytes()?;
        r.int()?;
        r.int()?;
        Ok(())
    };
    let id = r.id()?;
    let mut f = File::default();
    Ok(Some(match id {
        0x089f5c4a => return Ok(None),
        0x32798a8c | 0xf1fa8d78 => {
            thumb(r, &mut f)?;
            f.kind = "image".into();
            f.mime = "image/jpeg".into();
            f.w = r.int()?;
            f.h = r.int()?;
            f.size = i64::from(r.int()?);
            f.key = r.bytes()?;
            f.iv = r.bytes()?;
            if id == 0xf1fa8d78 {
                f.caption = r.string()?;
            }
            Media::File(f)
        }
        0x4cee6ef3 | 0x524a415d | 0x970c8c0e => {
            thumb(r, &mut f)?;
            f.kind = "video".into();
            f.seconds = r.int()?;
            f.mime = if id == 0x4cee6ef3 { "video/mp4".into() } else { r.string()? };
            f.w = r.int()?;
            f.h = r.int()?;
            f.size = i64::from(r.int()?);
            f.key = r.bytes()?;
            f.iv = r.bytes()?;
            if id == 0x970c8c0e {
                f.caption = r.string()?;
            }
            Media::File(f)
        }
        0xb095434b => {
            thumb(r, &mut f)?;
            f.kind = "document".into();
            f.name = Some(r.string()?);
            f.mime = r.string()?;
            f.size = i64::from(r.int()?);
            f.key = r.bytes()?;
            f.iv = r.bytes()?;
            Media::File(f)
        }
        0x7afe8ae2 | 0x6abd9782 => {
            thumb(r, &mut f)?;
            f.kind = "document".into();
            f.mime = r.string()?;
            f.size = if id == 0x6abd9782 { r.long()? } else { i64::from(r.int()?) };
            f.key = r.bytes()?;
            f.iv = r.bytes()?;
            read_attributes(r, &mut f)?;
            f.caption = r.string()?;
            Media::File(f)
        }
        0x6080758f | 0x57e0a9cb => {
            f.kind = "voice".into();
            f.seconds = r.int()?;
            f.mime = if id == 0x57e0a9cb { r.string()? } else { "audio/ogg".into() };
            f.size = i64::from(r.int()?);
            f.key = r.bytes()?;
            f.iv = r.bytes()?;
            Media::File(f)
        }
        0x35480a59 => Media::Place { lat: r.double()?, long: r.double()?, title: String::new(), address: String::new() },
        0x8a0df56f => {
            let (lat, long) = (r.double()?, r.double()?);
            let (title, address) = (r.string()?, r.string()?);
            r.string()?;
            r.string()?;
            Media::Place { lat, long, title, address }
        }
        0x588a0a97 => {
            let m = Media::Contact { phone: r.string()?, first: r.string()?, last: r.string()? };
            r.int()?;
            m
        }
        0xe50511d8 => Media::Page { url: r.string()? },
        0xfa95b0dd => {
            r.long()?;
            r.long()?;
            r.int()?;
            r.string()?;
            r.int()?;
            skip_photo_size(r)?;
            r.int()?;
            read_attributes(r, &mut f)?;
            Media::Sticker { emoji: f.emoji.unwrap_or_default() }
        }
        other => return Err(format!("a secret file of a kind Demido does not know ({other:#x})")),
    }))
}

/// Telegram's long-standing 2048-bit safe prime (with g = 3), for the stand-in and the tests.
#[cfg(any(test, debug_assertions))]
pub const STAND_IN_PRIME: &str = "c71caeb9c6b1c9048e6c522f70f13f73980d40238e3e21c14934d037563d930f48198a0aa7c14058229493d22530f4dbfa336f6e0ac925139543aed44cce7c3720fd51f69458705ac68cd4fe6b6b13abdc9746512969328454f18faf8c595f642477fe96bb2a941d5bcd1d4ac8cc49880708fa9b378e3c4f3a9060bee67cf9a4a4a695811051907e162753b56b0f6b410dba74d8a84b2a14b3144e0ef1284754fd17ed950d5965b4b9dd46582db1178d169c6bc465b0d6ff9ca3928fef5b9ae4e418fc15e83ebea0f87fa9ff5eed70050ded2849f47bf959d956850ce929851f0d8115f635b105ee2e4e15d04b2454bf6f4fadf034b10403119cd8e3b92fcc5b";

#[cfg(any(test, debug_assertions))]
pub fn stand_in_group() -> Group {
    let p: Vec<u8> = (0..STAND_IN_PRIME.len()).step_by(2).map(|i| u8::from_str_radix(&STAND_IN_PRIME[i..i + 2], 16).expect("hex")).collect();
    Group::checked(3, &p).expect("Telegram's prime is a safe one")
}

/* ───────── sequence numbers ───────── */

/// Where a chat's messages stand (TDLib's `SeqNoState`): how many of the other side's this side has taken in
/// order, how many it sent, and how many of its own the other side says it took.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seq {
    pub creator: bool,
    pub my_in: i32,
    pub my_out: i32,
    pub his_in: i32,
}

#[derive(Debug, PartialEq)]
pub enum Check {
    /// In its order: take it.
    Next,
    /// Taken already: drop it.
    Old,
    /// Some before it are missing: keep it until they come, and ask for them.
    Gap,
    Bad(&'static str),
}

impl Seq {
    fn x(&self) -> i32 {
        if self.creator { 0 } else { 1 }
    }

    /// The numbers the next message sent carries; it counts as sent.
    pub fn next_out(&mut self) -> (i32, i32) {
        self.my_out += 1;
        (self.my_in * 2 + self.x(), self.my_out * 2 - 1 - self.x())
    }

    /// Where a message that came stands, by its numbers (TDLib's `check_seq_no`).
    pub fn check(&self, in_seq: i32, out_seq: i32) -> Check {
        if in_seq < 0 {
            return Check::Next;
        }
        if in_seq % 2 != 1 - self.x() || out_seq % 2 != self.x() {
            return Check::Bad("its numbers are of the wrong side");
        }
        let (his_in, his_out) = (in_seq / 2, out_seq / 2);
        if his_out < self.my_in {
            return Check::Old;
        }
        if his_out > self.my_in {
            return Check::Gap;
        }
        if his_in < self.his_in {
            return Check::Bad("the other side's count went back");
        }
        if self.my_out < his_in {
            return Check::Bad("the other side counts more than was sent");
        }
        Check::Next
    }

    /// A message taken in its order.
    pub fn took(&mut self, in_seq: i32, out_seq: i32) {
        if in_seq >= 0 {
            self.my_in = out_seq / 2 + 1;
            self.his_in = in_seq / 2;
        }
    }

    /// The range to ask the other side to send again, up to the message before one kept for later: by their
    /// places among the other side's messages, written with this side's parity (as TDLib's `run_fill_gaps` does).
    pub fn resend_range(&self, waiting_out_seq: i32) -> (i32, i32) {
        (self.my_in * 2 + self.x(), (waiting_out_seq / 2 - 1) * 2 + self.x())
    }
}

/// The layer messages are written in: the other side's, from the oldest Demido reads to its own.
pub fn layer_with(his: i32) -> i32 {
    his.clamp(OLDEST, LAYER)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> Group {
        stand_in_group()
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn two_sides_agree_on_a_key_and_each_reads_what_the_other_wrote() {
        let g = group();
        let (a, g_a) = g.half(&random(256));
        let (b, g_b) = g.half(&random(256));
        let (ka, kb) = (g.key(&a, &g_b).unwrap(), g.key(&b, &g_a).unwrap());
        assert_eq!(ka, kb, "one key, on both sides");
        let sent = encrypt(&ka, true, b"from the creator");
        assert_eq!(decrypt(&[&kb], false, &sent).unwrap().1, b"from the creator");
        assert!(decrypt(&[&kb], true, &sent).is_err(), "read as the wrong side, it does not check out");
        let back = encrypt(&kb, false, b"and back");
        assert_eq!(decrypt(&[&ka], true, &back).unwrap().1, b"and back");
        let mut broken = back.clone();
        let last = broken.len() - 1;
        broken[last] ^= 1;
        assert!(decrypt(&[&ka], true, &broken).is_err(), "a changed byte is caught");
        // A half that is not a safe one is refused.
        assert!(g.key(&a, &[1]).is_err());
        assert!(Group::checked(3, &hex("17")).is_err(), "not a 2048-bit safe prime");
    }

    #[test]
    fn the_secret_layers_messages_go_out_and_come_back_as_they_were() {
        let message = Layered {
            layer: LAYER,
            in_seq: 4,
            out_seq: 7,
            message: Secret::Message(Box::new(Message {
                random_id: 77,
                ttl: 30,
                text: "Herons at dawn".into(),
                entities: vec![json!({ "kind": "bold", "offset": 0, "length": 6 }), json!({ "kind": "link", "offset": 10, "length": 4, "url": "https://example.org" })],
                reply_to: Some(5),
                silent: true,
                ..Message::default()
            })),
        };
        assert_eq!(Layered::from_bytes(&message.to_bytes()).unwrap(), message);
        for action in [
            Action::Ttl(10),
            Action::Read(vec![1, 2]),
            Action::Delete(vec![3]),
            Action::Flush,
            Action::Resend { from: 1, to: 5 },
            Action::Layer(144),
            Action::Typing("recording"),
            Action::RequestKey { exchange: 9, g_a: vec![7; 256] },
            Action::AcceptKey { exchange: 9, g_b: vec![8; 256], fingerprint: -4 },
            Action::AbortKey(9),
            Action::CommitKey { exchange: 9, fingerprint: 12 },
            Action::Noop,
        ] {
            let service = Layered { layer: 101, in_seq: 0, out_seq: 1, message: Secret::Service { random_id: 3, action } };
            assert_eq!(Layered::from_bytes(&service.to_bytes()).unwrap(), service);
        }
        let photo = Media::File(File { kind: "image".into(), mime: "image/jpeg".into(), size: 1234, key: vec![1; 32], iv: vec![2; 32], w: 640, h: 480, caption: "Nest".into(), ..File::default() });
        let voice = Media::File(File { kind: "voice".into(), mime: "audio/ogg".into(), size: 99, key: vec![1; 32], iv: vec![2; 32], seconds: 4, waveform: Some(vec![5; 63]), ..File::default() });
        let doc =
            Media::File(File { kind: "document".into(), mime: "application/pdf".into(), name: Some("map.pdf".into()), size: 5_000_000_000, key: vec![1; 32], iv: vec![2; 32], ..File::default() });
        for media in [photo, voice, doc] {
            let m = Layered { layer: LAYER, in_seq: 0, out_seq: 1, message: Secret::Message(Box::new(Message { random_id: 1, media: Some(media), ..Message::default() })) };
            assert_eq!(Layered::from_bytes(&m.to_bytes()).unwrap(), m);
        }
    }

    #[test]
    fn sequence_numbers_say_what_is_next_old_or_missing() {
        let (mut creator, mut other) = (Seq { creator: true, ..Seq::default() }, Seq::default());
        // The creator sends two; the other side takes the first, then the second.
        let one = creator.next_out();
        let two = creator.next_out();
        assert_eq!((one, two), ((0, 1), (0, 3)));
        assert_eq!(other.check(two.0, two.1), Check::Gap, "the first is missing");
        assert_eq!(other.check(one.0, one.1), Check::Next);
        other.took(one.0, one.1);
        assert_eq!(other.check(one.0, one.1), Check::Old);
        assert_eq!(other.check(two.0, two.1), Check::Next);
        other.took(two.0, two.1);
        // The answer says the other side took both.
        let back = other.next_out();
        assert_eq!(back, (5, 0));
        assert_eq!(creator.check(back.0, back.1), Check::Next);
        creator.took(back.0, back.1);
        assert_eq!((creator.my_in, creator.his_in), (1, 2));
        assert_eq!(creator.check(4, 1), Check::Bad("its numbers are of the wrong side"));
        // Missing from 1 to 2 of the other side's: asked again by their numbers.
        let gap = Seq { creator: true, my_in: 1, my_out: 3, his_in: 2 };
        assert_eq!(gap.resend_range(6), (2, 4));
        assert_eq!(layer_with(46), OLDEST);
        assert_eq!(layer_with(200), LAYER);
    }

    #[test]
    fn a_files_key_is_checked_by_its_fingerprint_and_the_file_comes_back_whole() {
        let file = b"a heron at dawn, in a photo".to_vec();
        let (mut sealed, key, iv) = encrypt_file(&file);
        assert!(sealed.len().is_multiple_of(16));
        decrypt_file(&mut sealed, &key, &iv, file.len()).unwrap();
        assert_eq!(sealed, file);
        assert_ne!(file_fingerprint(&key, &iv), file_fingerprint(&iv, &key));
    }
}
