//! What a GGUF file says about itself before its weights: its names, and the sampling settings its makers
//! put in it (research note 19). Only the first part of the file is read, and only up to the tokenizer's
//! long lists: a few kilobytes.

use std::io::{BufReader, Read};
use std::path::Path;

use super::sampling::Sampling;

/// A GGUF file's own names for itself, and its settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    /// `qwen3`, `qwen35`, `gemma4`, `granite`…
    pub architecture: Option<String>,
    /// "Qwen3", "gemma-4".
    pub basename: Option<String>,
    /// "1.7B".
    pub size_label: Option<String>,
    /// What it was trained for: "Instruct", "it", "Base".
    pub finetune: Option<String>,
    /// What it calls itself in full: "Qwen3 1.7B Instruct".
    pub name: Option<String>,
    /// What the file is (`general.type`): `model`, `mmproj` (the part that sees), `adapter` (changes to another model).
    /// `None`: it does not say, as older files do not.
    pub kind: Option<String>,
    /// The most it can hold in mind, in tokens (`<architecture>.context_length`).
    pub context_length: Option<u64>,
    /// It was made to turn texts into numbers that can be compared (`<architecture>.pooling_type`), not to answer.
    pub embeds: bool,
    /// The repository of the model it was made from, when it says (`owner/name`).
    pub base_repo: Option<String>,
    /// How many experts it is made of (`<architecture>.expert_count`): a mixture of experts, which can keep them in
    /// the computer's memory (DECISIONS K37). `None` for a model that is not.
    pub experts: Option<u32>,
    /// `general.sampling.*`: what llama.cpp takes for itself when it is not told otherwise.
    pub sampling: Sampling,
}

/// The most read from a file before giving up on finding the end of its names: far beyond any real one.
const AT_MOST: u64 = 16 * 1024 * 1024;

enum Got {
    Text(String),
    Number(f64),
    Other,
}

fn take<const N: usize>(r: &mut impl Read) -> Option<[u8; N]> {
    let mut b = [0u8; N];
    r.read_exact(&mut b).ok()?;
    Some(b)
}

fn u32_of(r: &mut impl Read) -> Option<u32> {
    take::<4>(r).map(u32::from_le_bytes)
}

fn u64_of(r: &mut impl Read) -> Option<u64> {
    take::<8>(r).map(u64::from_le_bytes)
}

fn text(r: &mut impl Read) -> Option<String> {
    let n = u64_of(r)?;
    if n > 1024 * 1024 {
        return None;
    }
    let mut b = vec![0u8; n as usize];
    r.read_exact(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

/// The size of a fixed-size value of a GGUF type, in bytes.
fn width(kind: u32) -> Option<u64> {
    Some(match kind {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4..=6 => 4,
        10..=12 => 8,
        _ => return None,
    })
}

/// A number of any of GGUF's number types.
fn number(r: &mut impl Read, kind: u32) -> Option<f64> {
    Some(match kind {
        0 | 7 => take::<1>(r)?[0] as f64,
        1 => take::<1>(r)?[0] as i8 as f64,
        2 => u16::from_le_bytes(take::<2>(r)?) as f64,
        3 => i16::from_le_bytes(take::<2>(r)?) as f64,
        4 => u32::from_le_bytes(take::<4>(r)?) as f64,
        5 => i32::from_le_bytes(take::<4>(r)?) as f64,
        6 => f32::from_le_bytes(take::<4>(r)?) as f64,
        10 => u64::from_le_bytes(take::<8>(r)?) as f64,
        11 => i64::from_le_bytes(take::<8>(r)?) as f64,
        12 => f64::from_le_bytes(take::<8>(r)?),
        _ => return None,
    })
}

fn value(r: &mut impl Read, kind: u32) -> Option<Got> {
    match kind {
        8 => text(r).map(Got::Text),
        9 => {
            let (inner, count) = (u32_of(r)?, u64_of(r)?);
            if count > 50_000_000 {
                return None;
            }
            for _ in 0..count {
                match inner {
                    8 => {
                        text(r)?;
                    }
                    _ => {
                        let w = width(inner)?;
                        std::io::copy(&mut (&mut *r).take(w), &mut std::io::sink()).ok()?;
                    }
                }
            }
            Some(Got::Other)
        }
        _ => number(r, kind).map(Got::Number),
    }
}

/// `https://huggingface.co/owner/name` as `owner/name`.
fn repo_of(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://huggingface.co/")?.trim_end_matches('/');
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !name.is_empty()).then(|| format!("{owner}/{name}"))
}

/// Reads a GGUF file's names and settings. `None` when it is not a GGUF file, or cannot be read.
pub fn read(path: &Path) -> Option<Header> {
    let file = std::fs::File::open(path).ok()?;
    let mut r = BufReader::new(file).take(AT_MOST);
    let mut h = Header::default();
    names_in(&mut r, &mut h).map(|()| h)
}

/// What the first bytes of a GGUF file say of it (a file that is not here yet: `hub::places`), as far as they go. `None`
/// when they are not a GGUF file's.
pub fn read_start(bytes: &[u8]) -> Option<Header> {
    let mut h = Header::default();
    let starts_well = bytes.len() >= 8 && bytes.starts_with(b"GGUF") && (2..=3).contains(&u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]));
    // Where they end, what was read until there stands.
    let _ = names_in(&mut std::io::Cursor::new(bytes), &mut h);
    starts_well.then_some(h)
}

fn names_in(r: &mut impl Read, h: &mut Header) -> Option<()> {
    if &take::<4>(r)? != b"GGUF" {
        return None;
    }
    let version = u32_of(r)?;
    if !(2..=3).contains(&version) {
        return None;
    }
    let (_tensors, keys) = (u64_of(r)?, u64_of(r)?);
    for _ in 0..keys.min(100_000) {
        let key = text(r)?;
        // The tokenizer's lists come next, and nothing wanted here comes after them.
        if key.starts_with("tokenizer.") {
            break;
        }
        let kind = u32_of(r)?;
        let got = value(r, kind)?;
        match (key.as_str(), got) {
            ("general.architecture", Got::Text(t)) => h.architecture = Some(t),
            ("general.type", Got::Text(t)) => h.kind = Some(t),
            ("general.name", Got::Text(t)) => h.name = Some(t),
            ("general.basename", Got::Text(t)) => h.basename = Some(t),
            ("general.size_label", Got::Text(t)) => h.size_label = Some(t),
            ("general.finetune", Got::Text(t)) => h.finetune = Some(t),
            ("general.base_model.0.repo_url", Got::Text(t)) => h.base_repo = repo_of(&t),
            ("general.sampling.temp", Got::Number(n)) => h.sampling.temperature = Some(n),
            ("general.sampling.top_p", Got::Number(n)) => h.sampling.top_p = Some(n),
            ("general.sampling.top_k", Got::Number(n)) if n >= 0.0 => h.sampling.top_k = Some(n as u32),
            ("general.sampling.min_p", Got::Number(n)) => h.sampling.min_p = Some(n),
            ("general.sampling.penalty_repeat", Got::Number(n)) => h.sampling.repeat_penalty = Some(n),
            (k, Got::Number(n)) if k.ends_with(".expert_count") && !k.starts_with("general.") && n >= 2.0 => h.experts = Some(n as u32),
            (k, Got::Number(n)) if k.ends_with(".context_length") && !k.starts_with("general.") && n >= 1.0 => h.context_length = Some(n as u64),
            // 0 is none; 4 ranks texts, which is another thing to ask.
            (k, Got::Number(n)) if k.ends_with(".pooling_type") => h.embeds = (1.0..=3.0).contains(&n),
            _ => {}
        }
    }
    Some(())
}

/// A GGML weight type's block: how many weights it holds and in how many bytes (ggml's `ggml_type`), for the types
/// models are shipped in. `None` for one not known here.
fn block(kind: u32) -> Option<(u64, u64)> {
    Some(match kind {
        0 => (1, 4),      // F32
        1 | 30 => (1, 2), // F16, BF16
        2 => (32, 18),    // Q4_0
        3 => (32, 20),    // Q4_1
        6 => (32, 22),    // Q5_0
        7 => (32, 24),    // Q5_1
        8 => (32, 34),    // Q8_0
        9 => (32, 36),    // Q8_1
        10 => (256, 84),  // Q2_K
        11 => (256, 110), // Q3_K
        12 => (256, 144), // Q4_K
        13 => (256, 176), // Q5_K
        14 => (256, 210), // Q6_K
        15 => (256, 292), // Q8_K
        16 => (256, 66),  // IQ2_XXS
        17 => (256, 74),  // IQ2_XS
        18 => (256, 98),  // IQ3_XXS
        19 => (256, 50),  // IQ1_S
        20 => (32, 18),   // IQ4_NL
        21 => (256, 110), // IQ3_S
        22 => (256, 82),  // IQ2_S
        23 => (256, 136), // IQ4_XS
        29 => (256, 56),  // IQ1_M
        34 => (256, 54),  // TQ1_0
        35 => (256, 66),  // TQ2_0
        39 => (32, 17),   // MXFP4
        _ => return None,
    })
}

/// What each layer's feed-forward weights (`blk.<n>.ffn_*`) take, in bytes, in the order of the layers, from the file's
/// table of tensors (DECISIONS K41): what a dense model run with the first layers' of them in the computer's memory
/// leaves on the card. Read past the tokenizer's lists to the table: a few megabytes, once for each file. `None` when the
/// file cannot be read so far, has no such weights, or holds a kind of weight not known here. A model split into several
/// files has the layers of its first.
pub fn ffn_layers(path: &Path) -> Option<Vec<u64>> {
    let file = std::fs::File::open(path).ok()?;
    let mut r = BufReader::new(file).take(4 * AT_MOST);
    if &take::<4>(&mut r)? != b"GGUF" {
        return None;
    }
    let version = u32_of(&mut r)?;
    if !(2..=3).contains(&version) {
        return None;
    }
    let (tensors, keys) = (u64_of(&mut r)?, u64_of(&mut r)?);
    for _ in 0..keys.min(100_000) {
        text(&mut r)?;
        let kind = u32_of(&mut r)?;
        value(&mut r, kind)?;
    }
    let mut layers: Vec<u64> = Vec::new();
    for _ in 0..tensors.min(1_000_000) {
        let name = text(&mut r)?;
        let dims = u32_of(&mut r)?;
        if dims > 8 {
            return None;
        }
        let mut weights: u64 = 1;
        for _ in 0..dims {
            weights = weights.checked_mul(u64_of(&mut r)?)?;
        }
        let kind = u32_of(&mut r)?;
        u64_of(&mut r)?;
        let Some((layer, part)) = name.strip_prefix("blk.").and_then(|rest| rest.split_once('.')) else { continue };
        let Ok(layer) = layer.parse::<usize>() else { continue };
        if !part.starts_with("ffn_") || layer >= 10_000 {
            continue;
        }
        let (each, bytes) = block(kind)?;
        if layers.len() <= layer {
            layers.resize(layer + 1, 0);
        }
        layers[layer] += weights / each * bytes;
    }
    layers.iter().any(|b| *b > 0).then_some(layers)
}

/// Writes a small GGUF file with a tokenizer list and these tensors (name, dimensions, type), without their weights.
/// For tests.
#[cfg(test)]
pub(crate) fn write_tensors_for_test(path: &Path, tensors: &[(&str, &[u64], u32)]) {
    let mut b: Vec<u8> = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes());
    b.extend((tensors.len() as u64).to_le_bytes());
    b.extend(1u64.to_le_bytes());
    let name = |b: &mut Vec<u8>, k: &str| {
        b.extend((k.len() as u64).to_le_bytes());
        b.extend(k.as_bytes());
    };
    name(&mut b, "tokenizer.ggml.tokens");
    b.extend(9u32.to_le_bytes());
    b.extend(8u32.to_le_bytes());
    b.extend(2u64.to_le_bytes());
    for t in ["a", "b"] {
        name(&mut b, t);
    }
    for (n, dims, kind) in tensors {
        name(&mut b, n);
        b.extend((dims.len() as u32).to_le_bytes());
        for d in *dims {
            b.extend(d.to_le_bytes());
        }
        b.extend(kind.to_le_bytes());
        b.extend(0u64.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// Writes a small GGUF file with these string and float keys, and a tokenizer list after them. For tests.
#[cfg(test)]
pub(crate) fn write_for_test(path: &Path, texts: &[(&str, &str)], floats: &[(&str, f32)]) {
    let mut b: Vec<u8> = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes());
    b.extend(0u64.to_le_bytes());
    b.extend(((texts.len() + floats.len() + 1) as u64).to_le_bytes());
    let key = |b: &mut Vec<u8>, k: &str| {
        b.extend((k.len() as u64).to_le_bytes());
        b.extend(k.as_bytes());
    };
    for (k, v) in texts {
        key(&mut b, k);
        b.extend(8u32.to_le_bytes());
        b.extend((v.len() as u64).to_le_bytes());
        b.extend(v.as_bytes());
    }
    for (k, v) in floats {
        key(&mut b, k);
        b.extend(6u32.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    key(&mut b, "tokenizer.ggml.tokens");
    b.extend(9u32.to_le_bytes());
    b.extend(8u32.to_le_bytes());
    b.extend(2u64.to_le_bytes());
    for t in ["a", "b"] {
        b.extend((t.len() as u64).to_le_bytes());
        b.extend(t.as_bytes());
    }
    std::fs::write(path, b).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bytes_of_a_file_say_what_they_hold_of_it() {
        let dir = crate::testing::TempDir::new("demido-gguf-start");
        let path = dir.join("m.gguf");
        write_for_test(&path, &[("general.architecture", "qwen3"), ("general.type", "model"), ("general.name", "Qwen3 1.7B"), ("general.size_label", "1.7B")], &[]);
        let bytes = std::fs::read(&path).unwrap();
        let whole = read_start(&bytes).unwrap();
        assert_eq!((whole.name.as_deref(), whole.kind.as_deref(), whole.size_label.as_deref()), (Some("Qwen3 1.7B"), Some("model"), Some("1.7B")));
        // Cut in the middle of a name: what came before it stands.
        let some = read_start(&bytes[..70]).unwrap();
        assert_eq!((some.architecture.as_deref(), some.size_label), (Some("qwen3"), None));
        assert_eq!(read_start(b"<!doctype html><title>A page</title>"), None);
        assert_eq!(read_start(b"GG"), None);
    }

    #[test]
    fn a_files_names_and_settings_are_read_and_its_lists_are_not() {
        let dir = std::env::temp_dir().join(format!("demido-gguf-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("m.gguf");
        write_for_test(
            &path,
            &[("general.architecture", "qwen3"), ("general.basename", "Qwen3"), ("general.size_label", "1.7B"), ("general.base_model.0.repo_url", "https://huggingface.co/Qwen/Qwen3-1.7B-Base")],
            &[("general.sampling.temp", 0.6), ("general.sampling.top_k", 20.0), ("qwen3.expert_used_count", 8.0)],
        );
        let h = read(&path).unwrap();
        assert_eq!(h.experts, None, "the experts it uses for each word are not how many it has");
        assert_eq!((h.architecture.as_deref(), h.basename.as_deref(), h.size_label.as_deref(), h.base_repo.as_deref()), (Some("qwen3"), Some("Qwen3"), Some("1.7B"), Some("Qwen/Qwen3-1.7B-Base")));
        assert_eq!((h.sampling.temperature.map(|t| (t * 100.0).round() / 100.0), h.sampling.top_k), (Some(0.6), Some(20)));
        std::fs::write(dir.join("not.gguf"), b"not a model at all").unwrap();
        assert_eq!(read(&dir.join("not.gguf")), None);
        write_for_test(&path, &[("general.architecture", "qwen4exp")], &[("qwen4exp.expert_count", 256.0), ("qwen4exp.expert_used_count", 8.0)]);
        assert_eq!(read(&path).unwrap().experts, Some(256));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn each_layers_feed_forward_weights_are_summed_from_the_table_of_tensors() {
        let dir = std::env::temp_dir().join(format!("demido-gguf-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dense.gguf");
        // Q4_K is 144 bytes for 256 weights, Q6_K 210, F32 4 a weight; the attention and the table are not counted.
        write_tensors_for_test(
            &path,
            &[
                ("token_embd.weight", &[5120, 1000], 12),
                ("blk.0.attn_q.weight", &[5120, 8192], 12),
                ("blk.0.ffn_gate.weight", &[5120, 2560], 12),
                ("blk.0.ffn_up.weight", &[5120, 2560], 12),
                ("blk.0.ffn_down.weight", &[2560, 5120], 14),
                ("blk.0.ffn_norm.weight", &[5120], 0),
                ("blk.1.ffn_gate.weight", &[5120, 2560], 12),
                ("blk.1.ffn_up.weight", &[5120, 2560], 12),
                ("blk.1.ffn_down.weight", &[2560, 5120], 12),
            ],
        );
        let q4k = 5120 * 2560 / 256 * 144;
        assert_eq!(ffn_layers(&path), Some(vec![2 * q4k + 5120 * 2560 / 256 * 210 + 5120 * 4, 3 * q4k]));
        // A kind of weight not known here: no sizes rather than wrong ones.
        write_tensors_for_test(&path, &[("blk.0.ffn_up.weight", &[256], 99)]);
        assert_eq!(ffn_layers(&path), None);
        write_tensors_for_test(&path, &[("blk.0.attn_q.weight", &[256], 12)]);
        assert_eq!(ffn_layers(&path), None, "no feed-forward weights");
        std::fs::remove_dir_all(dir).ok();
    }
}
