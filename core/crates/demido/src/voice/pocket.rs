//! Demido's voice a frame at a time (DECISIONS V14; research notes 36 and 50; IDEAS 146).
//!
//! Pocket TTS's ONNX parts, as sherpa-onnx packages them, driven here through `ort` on the onnxruntime that
//! sherpa-onnx brings, as Smart Turn already is. sherpa-onnx makes every frame of a sentence before it decodes any
//! of them into sound (its `GenerateSingleSentence`), so the first sound of an answer waited for the whole of its
//! first sentence (DECISIONS V10). Here each frame goes to the decoder as soon as it is made: the first sound comes
//! after a few frames' work, and a stop takes effect between two frames, not at the end of the sentence.
//!
//! Carried over from sherpa-onnx 2.0.3 (Apache-2.0: `offline-tts-pocket-impl.h`, `offline-tts-pocket-model.cc`,
//! `sentence-piece-tokenizer.cc`): the order the parts run in, their states, the tokenizer, how the voice is read.
//! Checked against sherpa-onnx's own sound, sample for sample, in `pocket_matches_sherpa` below. Three things are
//! Demido's own, all as Kyutai's code (MIT) does them: the main model's state after the voice is worked out once per
//! voice, not again before each sentence; the first 5 ms of a sentence fade in (a fresh decoder clicks); and a
//! sentence is given a capital and a full stop when it has none. One sherpa-onnx fault is not carried over: a
//! sentence whose end Pocket hears at its first frame ends there, rather than running to 500 frames (40 s).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorElementType, ValueType};

/// Pocket's sound: 24 kHz, mono.
pub const SAMPLE_RATE: i32 = 24_000;
/// A latent frame: 32 values, 80 ms of sound.
const LATENT: usize = 32;
/// The most of a voice's recording that is read (sherpa-onnx's `max_reference_audio_len`).
const VOICE_AT_MOST_S: usize = 10;
/// A piece longer than this (in characters) is said in parts (sherpa-onnx's `max_char_in_sentence`).
const LONGEST: usize = 200;
/// The end of speech: once the main model's logit passes this, a few more frames, then the end.
const END_LOGIT: f32 = -4.0;
/// How many frames go to the decoder at a time: two first, then more at a time, so that the first sound is soon and
/// the decoder is not called once a frame for the whole sentence. Measured (research note 50): a first piece of one
/// frame alone made the start of a sentence worse to hear (6.8% of words heard wrong, against 2.5% from two) for
/// 13 ms less wait; this export of Mimi's decoder sounds a little different for pieces of different sizes.
const DECODE_AFTER: &[usize] = &[2, 4, 8];
/// Every chunk after those, in frames: sherpa-onnx's `chunk_size`.
const DECODE_EVERY: usize = 15;
/// The fade at the start of a sentence: 5 ms (Kyutai's code; a fresh decoder state puts a step in its first
/// samples, heard as a click).
const FADE_IN: usize = SAMPLE_RATE as usize / 200;

/// How a sentence is made. The defaults are sherpa-onnx's.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The noise each frame starts from has this variance (its standard deviation is the square root). 0: none,
    /// and every saying of a sentence is the same.
    pub temperature: f32,
    /// Euler steps of the flow that makes a frame.
    pub steps: usize,
    /// The most frames a piece is given: 500, 40 s.
    pub max_frames: usize,
    /// Frames made after the end of speech is heard.
    pub frames_after_end: usize,
    /// The noise's seed; a new one each time when left out.
    pub seed: Option<u64>,
    /// Whether the start of a sentence fades in and the text is given a capital and a full stop (off to compare
    /// with sherpa-onnx's own sound).
    pub demidos_own: bool,
    /// How many frames go to the decoder at a time: these first, then `decode_every` at a time.
    pub decode_after: Vec<usize>,
    pub decode_every: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self { temperature: 0.7, steps: 5, max_frames: 500, frames_after_end: 3, seed: None, demidos_own: true, decode_after: DECODE_AFTER.to_vec(), decode_every: DECODE_EVERY }
    }
}

/// What saying a piece came to.
#[derive(Debug, Default, Clone, Copy)]
pub struct Said {
    pub samples: usize,
    pub frames: usize,
    /// From the start of the piece to its first sound.
    pub first_ms: Option<u64>,
    /// It was stopped before its end.
    pub stopped: bool,
}

/// A voice, read once: the main model's state after it was given the voice's recording. It is the same for every
/// sentence said in that voice, so it is worked out once and each sentence starts from it (as Kyutai's code keeps
/// its voices; sherpa-onnx gives the model the recording again before each sentence).
pub struct Voice(Vec<DynValue>);

/// A state tensor of zeros, as sherpa-onnx makes one from a session's own description of its input.
#[derive(Clone, Debug)]
struct Zero {
    ty: TensorElementType,
    shape: Vec<i64>,
}

impl Zero {
    fn of(dtype: &ValueType) -> Result<Self> {
        let ty = dtype.tensor_type().ok_or_else(|| anyhow!("a state that is not a tensor"))?;
        // A dimension the model leaves open is made 1, as sherpa-onnx does.
        let shape = dtype.tensor_shape().ok_or_else(|| anyhow!("a state with no shape"))?.iter().map(|&d| if d < 0 { 1 } else { d }).collect();
        Ok(Self { ty, shape })
    }

    fn make(&self) -> Result<DynValue> {
        let n = self.shape.iter().product::<i64>().max(0) as usize;
        let shape = self.shape.clone();
        Ok(match self.ty {
            TensorElementType::Float32 => Tensor::from_array((shape, vec![0f32; n]))?.into_dyn(),
            TensorElementType::Bool => Tensor::from_array((shape, vec![false; n]))?.into_dyn(),
            TensorElementType::Int64 => Tensor::from_array((shape, vec![0i64; n]))?.into_dyn(),
            other => return Err(anyhow!("Pocket TTS has a state of a type sherpa-onnx does not make: {other:?}")),
        })
    }
}

/// Pocket's tokenizer: SentencePiece's unigram model over `vocab.json` and `token_scores.json`, as sherpa-onnx's
/// `SentencePieceTokenizer` reads it: spaces become "▁", one is put first, the best-scoring split is found from
/// the end, and a byte no piece starts with is said as its `<0xNN>` piece.
pub struct Tokenizer {
    pieces: HashMap<Vec<u8>, (i64, f32)>,
    longest: usize,
    bytes: Vec<(i64, f32)>,
}

/// A score lower than any (sherpa-onnx's `kNegInf`).
const NEVER: f32 = -1e30;

impl Tokenizer {
    pub fn open(vocab: &Path, scores: &Path) -> Result<Self> {
        let read = |p: &Path| -> Result<serde_json::Map<String, serde_json::Value>> {
            let text = std::fs::read_to_string(p).with_context(|| format!("{} could not be read", p.display()))?;
            match serde_json::from_str(&text)? {
                serde_json::Value::Object(map) => Ok(map),
                _ => Err(anyhow!("{} is not what Pocket's tokenizer reads", p.display())),
            }
        };
        let (vocab, scores) = (read(vocab)?, read(scores)?);
        let mut pieces = HashMap::with_capacity(vocab.len());
        for (piece, id) in &vocab {
            let id = id.as_i64().ok_or_else(|| anyhow!("a piece with no number: {piece}"))?;
            let score = scores.get(piece).and_then(|s| s.as_f64()).unwrap_or(0.0) as f32;
            pieces.insert(piece.as_bytes().to_vec(), (id, score));
        }
        let longest = pieces.keys().map(Vec::len).max().unwrap_or(1);
        let bytes = (0..=255u8).map(|b| pieces.get(format!("<0x{b:02X}>").as_bytes()).copied().unwrap_or((-1, NEVER))).collect();
        Ok(Self { pieces, longest, bytes })
    }

    pub fn encode(&self, input: &str) -> Vec<i64> {
        let mut text = input.replace(' ', "\u{2581}").into_bytes();
        if !text.starts_with("\u{2581}".as_bytes()) {
            text.splice(0..0, "\u{2581}".bytes());
        }
        let n = text.len();
        let mut best = vec![NEVER; n + 1];
        let mut next = vec![usize::MAX; n + 1];
        let mut id = vec![-1i64; n + 1];
        best[n] = 0.0;
        for i in (0..n).rev() {
            for j in i + 1..=(i + self.longest).min(n) {
                if let Some(&(piece, score)) = self.pieces.get(&text[i..j]) {
                    let total = score + best[j];
                    if total > best[i] {
                        (best[i], next[i], id[i]) = (total, j, piece);
                    }
                }
            }
            if next[i] == usize::MAX {
                let (piece, score) = self.bytes[text[i] as usize];
                (best[i], next[i], id[i]) = (score + best[i + 1], i + 1, piece);
            }
        }
        let mut ids = Vec::new();
        let mut i = 0;
        while i < n {
            let (j, piece) = (next[i], id[i]);
            if j <= i || j == usize::MAX || piece < 0 {
                break;
            }
            ids.push(piece);
            i = j;
        }
        ids
    }
}

/// The noise each frame starts from: normal, from a small generator of Demido's own (SplitMix64, Box–Muller).
struct Noise {
    state: u64,
    spare: Option<f64>,
}

impl Noise {
    fn new(seed: u64) -> Self {
        Self { state: seed, spare: None }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// In (0, 1].
    fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) + 1) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        if let Some(s) = self.spare.take() {
            return s;
        }
        let (u, v) = (self.uniform(), self.uniform());
        let r = (-2.0 * u.ln()).sqrt();
        let a = std::f64::consts::TAU * v;
        self.spare = Some(r * a.sin());
        r * a.cos()
    }

    fn fill(&mut self, out: &mut [f32], stddev: f32) {
        for x in out {
            *x = (self.normal() * stddev as f64) as f32;
        }
    }
}

fn a_seed() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    now ^ (std::process::id() as u64).rotate_left(32) ^ COUNT.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// A piece of text as Pocket is given it: in parts of at most `LONGEST` characters, each cut at the last space or
/// mark of punctuation before its end (sherpa-onnx's `SplitLongSentence`).
pub fn parts(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.trim().chars().collect();
    // sherpa-onnx's `IsChunkBoundary` and `IsSpace`.
    let boundary = |c: char| matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '，' | '；' | '：' | '。' | '！' | '？');
    let space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c' | '\x0b');
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let end = (start + LONGEST).min(chars.len());
        let mut cut = end;
        if end < chars.len() {
            for i in (start + 1..=end).rev() {
                let c = chars[i - 1];
                if space(c) {
                    cut = i - 1;
                    break;
                }
                if boundary(c) {
                    cut = i;
                    break;
                }
            }
            if cut <= start {
                cut = end;
            }
        }
        let piece: String = chars[start..cut].iter().collect::<String>().trim().to_string();
        if !piece.is_empty() {
            out.push(piece);
        }
        start = cut;
        while start < chars.len() && space(chars[start]) {
            start += 1;
        }
    }
    out
}

/// A capital first, and a full stop at the end when the piece has no mark there: Pocket ends a sentence it can
/// hear ending (Kyutai's `prepare_text_prompt`).
pub fn prepared(text: &str) -> String {
    let text = text.trim();
    let mut out = String::with_capacity(text.len() + 1);
    let mut capital = false;
    for c in text.chars() {
        if !capital && c.is_alphanumeric() {
            capital = true;
            out.extend(c.to_uppercase());
        } else {
            if !capital && !matches!(c, '"' | '\'' | '(' | '[' | '“' | '‘' | '«' | '¿' | '¡') {
                capital = true;
            }
            out.push(c);
        }
    }
    if !out.ends_with(['.', '!', '?', '…', '"', '\'', ')', '”', '’', '»']) {
        out.push('.');
    }
    out
}

/// Pocket TTS, open.
pub struct Pocket {
    text_conditioner: Session,
    lm_main: Session,
    lm_flow: Session,
    decoder: Session,
    /// Where the parts are: the voice's reader (`encoder.onnx`) is opened only to read a voice, and let go after.
    dir: std::path::PathBuf,
    threads: usize,
    tokenizer: Tokenizer,
    main_states: Vec<Zero>,
    decoder_states: Vec<Zero>,
    /// The width of the main model's text input (1024).
    text_width: usize,
    _environment: ort::environment::Environment,
}

fn open_session(environment: &ort::environment::Environment, path: &Path, threads: usize) -> Result<Session> {
    Session::builder(environment)
        .map_err(|e| anyhow!("{e}"))?
        .with_intra_threads(threads.max(1))
        .map_err(|e| anyhow!("{e}"))?
        .with_inter_threads(1)
        .map_err(|e| anyhow!("{e}"))?
        .commit_from_file(path)
        .map_err(|e| anyhow!("{} could not be opened: {e}", path.display()))
}

/// Runs a session on inputs in its own order, and gives its outputs in theirs.
fn run(session: &mut Session, inputs: Vec<SessionInputValue<'_>>) -> Result<Vec<DynValue>> {
    let outputs = session.run(&inputs[..]).map_err(|e| anyhow!("{e}"))?;
    Ok(outputs.into_iter().map(|(_, v)| v).collect())
}

/// A sequence of no frames, for the runs that only set the main model's state.
fn empty_sequence() -> Result<Tensor<f32>> {
    Ok(Tensor::from_array(([1usize, 0, LATENT], Vec::<f32>::new()))?)
}

fn floats(value: &DynValue) -> Result<&[f32]> {
    Ok(value.try_extract_tensor::<f32>().map_err(|e| anyhow!("{e}"))?.1)
}

impl Pocket {
    /// Opens Pocket's parts from the folder sherpa-onnx's package was unpacked into.
    pub fn open(dir: &Path, threads: usize) -> Result<Self> {
        let environment = ort::init().with_name("demido-pocket").build().map_err(|e| anyhow!("onnxruntime could not be started: {e}"))?;
        let session = |name: &str| open_session(&environment, &dir.join(name), threads);
        let (text_conditioner, lm_main, lm_flow, decoder) = (session("text_conditioner.onnx")?, session("lm_main.int8.onnx")?, session("lm_flow.int8.onnx")?, session("decoder.int8.onnx")?);
        // The main model: the sequence and the conditioning first, then its states; the decoder: the latents
        // first, then its states (sherpa-onnx's `InitLmMain`, `InitMimiDecoder`).
        let main_states = lm_main.inputs().iter().skip(2).map(|o| Zero::of(o.dtype())).collect::<Result<Vec<_>>>()?;
        let decoder_states = decoder.inputs().iter().skip(1).map(|o| Zero::of(o.dtype())).collect::<Result<Vec<_>>>()?;
        let text_width = lm_main.inputs().get(1).and_then(|o| o.dtype().tensor_shape()).and_then(|s| s.last().copied()).filter(|&d| d > 0).unwrap_or(1024) as usize;
        let tokenizer = Tokenizer::open(&dir.join("vocab.json"), &dir.join("token_scores.json"))?;
        Ok(Self { text_conditioner, lm_main, lm_flow, decoder, dir: dir.to_path_buf(), threads, tokenizer, main_states, decoder_states, text_width, _environment: environment })
    }

    /// Reads a voice from its recording: its first 10 seconds, at 24 kHz (sherpa-onnx's `GetVoiceEmbedding`).
    pub fn voice(&mut self, samples: &[f32], rate: i32) -> Result<Voice> {
        let audio = if rate == SAMPLE_RATE {
            samples.to_vec()
        } else {
            sherpa_onnx::LinearResampler::create(rate, SAMPLE_RATE).ok_or_else(|| anyhow!("the voice's {rate} Hz could not be made 24 kHz"))?.resample(samples, true)
        };
        let n = audio.len().min(VOICE_AT_MOST_S * SAMPLE_RATE as usize);
        if n == 0 {
            return Err(anyhow!("the voice's recording is empty"));
        }
        let x = Tensor::from_array(([1usize, 1, n], audio[..n].to_vec()))?;
        // Opened for this alone: kept, it would hold memory for as long as the voice is kept ready (DECISIONS V15).
        let mut encoder = open_session(&self._environment, &self.dir.join("encoder.onnx"), self.threads)?;
        let out = run(&mut encoder, vec![x.into()])?;
        drop(encoder);
        let embedding = out.into_iter().next().ok_or_else(|| anyhow!("Pocket read nothing of the voice"))?;
        let zeros = self.main_states.iter().map(Zero::make).collect::<Result<Vec<_>>>()?;
        let (_, _, state) = self.main_step(empty_sequence()?.into(), embedding.into(), zeros.into_iter().map(SessionInputValue::from).collect())?;
        Ok(Voice(state))
    }

    /// One run of the main model: what it gives (its conditioning and its logit for the end of speech), and its
    /// state after.
    fn main_step(&mut self, sequence: SessionInputValue<'_>, conditioning: SessionInputValue<'_>, state: Vec<SessionInputValue<'_>>) -> Result<(DynValue, DynValue, Vec<DynValue>)> {
        let mut inputs = vec![sequence, conditioning];
        inputs.extend(state);
        let mut out = run(&mut self.lm_main, inputs)?.into_iter();
        let (Some(made), Some(end)) = (out.next(), out.next()) else {
            return Err(anyhow!("Pocket's main model gave too little"));
        };
        Ok((made, end, out.collect()))
    }

    /// One frame: `steps` Euler steps of the flow from the noise, under the main model's conditioning.
    fn flow(&mut self, conditioning: &DynValue, mut x: Vec<f32>, steps: usize) -> Result<Vec<f32>> {
        let dt = 1.0 / steps as f32;
        for i in 0..steps {
            let s = i as f32 / steps as f32;
            let t = s + dt;
            let inputs = vec![
                conditioning.into(),
                Tensor::from_array(([1usize, 1], vec![s]))?.into(),
                Tensor::from_array(([1usize, 1], vec![t]))?.into(),
                Tensor::from_array(([1usize, x.len()], x.clone()))?.into(),
            ];
            let out = run(&mut self.lm_flow, inputs)?;
            let v = floats(out.first().ok_or_else(|| anyhow!("Pocket's flow gave nothing"))?)?;
            for (a, b) in x.iter_mut().zip(v) {
                *a += dt * b;
            }
        }
        Ok(x)
    }

    fn decode(&mut self, latents: &[f32], state: &mut Vec<DynValue>) -> Result<Vec<f32>> {
        let frames = latents.len() / LATENT;
        let mut inputs = vec![Tensor::from_array(([1usize, frames, LATENT], latents.to_vec()))?.into()];
        inputs.extend(state.drain(..).map(SessionInputValue::from));
        let mut out = run(&mut self.decoder, inputs)?.into_iter();
        let audio = out.next().ok_or_else(|| anyhow!("Pocket's decoder gave nothing"))?;
        *state = out.collect();
        Ok(floats(&audio)?.to_vec())
    }

    /// Says one piece of text (at most `LONGEST` characters: `parts`). `sound` is given the sound as it is made;
    /// `go_on` is asked between frames, and the piece stops at once when it says no.
    pub fn say(&mut self, text: &str, voice: &Voice, settings: &Settings, mut sound: impl FnMut(&[f32]), go_on: impl Fn() -> bool) -> Result<Said> {
        let started = std::time::Instant::now();
        let text = if settings.demidos_own { prepared(text) } else { text.to_string() };
        let tokens = self.tokenizer.encode(&text);
        let tokens = Tensor::from_array(([1usize, tokens.len()], tokens))?;
        let text_embedding = run(&mut self.text_conditioner, vec![tokens.into()])?.into_iter().next().ok_or_else(|| anyhow!("Pocket's text conditioner gave nothing"))?;
        // The text, after the voice, sets the main model's state; what it gives for it is not used.
        let (_, _, mut state) = self.main_step(empty_sequence()?.into(), text_embedding.into(), voice.0.iter().map(SessionInputValue::from).collect())?;
        let empty_text = Tensor::from_array(([1usize, 0, self.text_width], Vec::<f32>::new()))?.into_dyn();
        let mut decoder_state = self.decoder_states.iter().map(Zero::make).collect::<Result<Vec<_>>>()?;
        let mut noise = Noise::new(settings.seed.unwrap_or_else(a_seed));
        let stddev = settings.temperature.max(0.0).sqrt();
        // The first frame is given "nothing yet", as NaN.
        let mut current = vec![f32::NAN; LATENT];
        let mut pending: Vec<f32> = Vec::new();
        let mut said = Said::default();
        let mut decoded = 0usize;
        let mut end_at: Option<usize> = None;
        let mut fade = settings.demidos_own;
        let mut out = |pending: &mut Vec<f32>, decoder_state: &mut Vec<DynValue>, this: &mut Self, said: &mut Said| -> Result<()> {
            if pending.is_empty() {
                return Ok(());
            }
            let mut audio = this.decode(pending, decoder_state)?;
            pending.clear();
            if fade {
                let n = FADE_IN.min(audio.len());
                for (i, s) in audio[..n].iter_mut().enumerate() {
                    *s *= i as f32 / n as f32;
                }
                fade = false;
            }
            if said.first_ms.is_none() && !audio.is_empty() {
                said.first_ms = Some(started.elapsed().as_millis() as u64);
            }
            said.samples += audio.len();
            sound(&audio);
            Ok(())
        };
        for step in 0..settings.max_frames {
            if !go_on() {
                said.stopped = true;
                return Ok(said);
            }
            let sequence = Tensor::from_array(([1usize, 1, LATENT], current.clone()))?;
            let (conditioning, end, next) = self.main_step(sequence.into(), (&empty_text).into(), state.drain(..).map(SessionInputValue::from).collect())?;
            state = next;
            let logit = floats(&end)?.first().copied().unwrap_or(f32::NEG_INFINITY);
            if end_at.is_none() && logit > END_LOGIT {
                end_at = Some(step);
            }
            if end_at.is_some_and(|at| step >= at + settings.frames_after_end) {
                break;
            }
            let mut start = vec![0f32; LATENT];
            if stddev > 0.0 {
                noise.fill(&mut start, stddev);
            }
            current = self.flow(&conditioning, start, settings.steps)?;
            pending.extend_from_slice(&current);
            said.frames += 1;
            let due = settings.decode_after.get(decoded).copied().unwrap_or(settings.decode_every).max(1);
            if pending.len() / LATENT >= due {
                if !go_on() {
                    said.stopped = true;
                    return Ok(said);
                }
                out(&mut pending, &mut decoder_state, self, &mut said)?;
                decoded += 1;
            }
        }
        if go_on() {
            out(&mut pending, &mut decoder_state, self, &mut said)?;
        } else {
            said.stopped = true;
        }
        Ok(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_pieces_are_cut_where_sherpa_cuts_them() {
        assert_eq!(parts("  A short one.  "), vec!["A short one."]);
        let long = format!("{} and then, {}", "word ".repeat(36).trim(), "more ".repeat(30).trim());
        let cut = parts(&long);
        assert!(cut.len() >= 2, "{cut:?}");
        assert!(cut.iter().all(|p| p.chars().count() <= LONGEST), "{cut:?}");
        assert_eq!(cut.join(" ").split_whitespace().collect::<Vec<_>>(), long.split_whitespace().collect::<Vec<_>>());
        // No space and no mark: cut at the limit.
        assert_eq!(parts(&"x".repeat(450)).iter().map(|p| p.len()).collect::<Vec<_>>(), vec![200, 200, 50]);
    }

    #[test]
    fn a_piece_is_given_a_capital_and_an_end() {
        assert_eq!(prepared("hello there"), "Hello there.");
        assert_eq!(prepared("\"well,\" she said"), "\"Well,\" she said.");
        assert_eq!(prepared("Is it?"), "Is it?");
        assert_eq!(prepared("3 cats"), "3 cats.");
        assert_eq!(prepared("già fatto…"), "Già fatto…");
    }

    #[test]
    fn the_noise_is_normal_and_follows_its_seed() {
        let mut a = Noise::new(7);
        let xs: Vec<f64> = (0..200_000).map(|_| a.normal()).collect();
        let mean = xs.iter().sum::<f64>() / xs.len() as f64;
        let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / xs.len() as f64;
        assert!(mean.abs() < 0.01 && (var - 1.0).abs() < 0.02, "mean {mean}, variance {var}");
        let (mut b, mut c) = (Noise::new(42), Noise::new(42));
        let (mut x, mut y) = (vec![0f32; 32], vec![0f32; 32]);
        b.fill(&mut x, 0.8);
        c.fill(&mut y, 0.8);
        assert_eq!(x, y);
    }

    #[test]
    fn the_tokenizer_finds_the_best_split_and_falls_back_to_bytes() {
        let dir = std::env::temp_dir().join(format!("demido-pocket-tokenizer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut vocab = serde_json::Map::new();
        let mut scores = serde_json::Map::new();
        let mut add = |piece: &str, score: f64| {
            let id = vocab.len();
            vocab.insert(piece.into(), id.into());
            scores.insert(piece.into(), score.into());
        };
        add("<unk>", 0.0);
        for b in 0..=255u8 {
            add(&format!("<0x{b:02X}>"), 0.0);
        }
        add("\u{2581}", -2.0);
        add("\u{2581}he", -3.0);
        add("llo", -3.0);
        add("\u{2581}hello", -4.0);
        add("h", -5.0);
        add("e", -5.0);
        add("l", -5.0);
        add("o", -5.0);
        add("w", -5.0);
        add("r", -5.0);
        add("d", -5.0);
        add("\u{2581}w", -6.0);
        add("or", -6.0);
        add("ld", -6.0);
        std::fs::write(dir.join("vocab.json"), serde_json::Value::Object(vocab.clone()).to_string()).unwrap();
        std::fs::write(dir.join("scores.json"), serde_json::Value::Object(scores).to_string()).unwrap();
        let t = Tokenizer::open(&dir.join("vocab.json"), &dir.join("scores.json")).unwrap();
        let id = |p: &str| vocab[p].as_i64().unwrap();
        // "▁hello" whole (-4) beats "▁he" + "llo" (-6).
        assert_eq!(t.encode("hello"), vec![id("\u{2581}hello")]);
        assert_eq!(t.encode("hello world"), vec![id("\u{2581}hello"), id("\u{2581}w"), id("or"), id("ld")]);
        // "!" is no piece: its byte.
        assert_eq!(t.encode("hello!"), vec![id("\u{2581}hello"), id("<0x21>")]);
        // A leading space is not doubled.
        assert_eq!(t.encode(" hello"), vec![id("\u{2581}hello")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Pocket here, against sherpa-onnx's own Pocket, with no noise (temperature 0), so that both say a sentence
    /// the same way every time: their sound must be the same, sample for sample, up to the rounding of a different
    /// order of sums. Needs the voice files (`DEMIDO_VOICE_FILES`, as Demido downloads them):
    ///
    ///     DEMIDO_VOICE_FILES=~/.cache/demido-voice-files cargo test -p demido pocket_matches_sherpa -- --ignored
    #[test]
    #[ignore = "needs the voice files (DEMIDO_VOICE_FILES) and a few seconds of the processor"]
    fn pocket_matches_sherpa() {
        let dir = std::path::PathBuf::from(std::env::var("DEMIDO_VOICE_FILES").expect("DEMIDO_VOICE_FILES"));
        let wave = sherpa_onnx::Wave::read(&dir.join("voices/1410.wav").display().to_string()).expect("voice 1410");
        let (voice_samples, voice_rate) = (wave.samples().to_vec(), wave.sample_rate());
        let p = |n: &str| Some(dir.join("pocket").join(n).display().to_string());
        let mut config = sherpa_onnx::OfflineTtsConfig::default();
        config.model.pocket.lm_flow = p("lm_flow.int8.onnx");
        config.model.pocket.lm_main = p("lm_main.int8.onnx");
        config.model.pocket.encoder = p("encoder.onnx");
        config.model.pocket.decoder = p("decoder.int8.onnx");
        config.model.pocket.text_conditioner = p("text_conditioner.onnx");
        config.model.pocket.vocab_json = p("vocab.json");
        config.model.pocket.token_scores_json = p("token_scores.json");
        config.model.num_threads = 4;
        let tts = sherpa_onnx::OfflineTts::create(&config).expect("sherpa-onnx's Pocket");
        let mut pocket = Pocket::open(&dir.join("pocket"), 4).expect("Pocket");
        let voice = pocket.voice(&voice_samples, voice_rate).expect("the voice");
        let like_sherpa = Settings { temperature: 0.0, demidos_own: false, decode_after: vec![], decode_every: 15, ..Settings::default() };
        let worst = |a: &[f32], b: &[f32]| a.iter().zip(b).fold(0f32, |m, (x, y)| m.max((x - y).abs()));
        for text in ["It will be sunny in Rome tomorrow, with a high of nineteen degrees.", "The train leaves at half past seven, so be at the station by seven fifteen!"] {
            let extra: HashMap<String, serde_json::Value> = [("temperature".to_string(), serde_json::json!(0.0))].into();
            let generation = sherpa_onnx::GenerationConfig {
                speed: 1.0,
                silence_scale: 1.0,
                reference_audio: Some(voice_samples.clone()),
                reference_sample_rate: voice_rate,
                extra: Some(extra),
                ..Default::default()
            };
            let theirs = tts.generate_with_config(text, &generation, None::<fn(&[f32], f32) -> bool>).expect("sherpa-onnx's sound").samples().to_vec();
            let peak = theirs.iter().fold(0f32, |m, s| m.max(s.abs()));
            let mut say = |settings: &Settings| {
                let mut ours = Vec::new();
                let said = pocket.say(text, &voice, settings, |s| ours.extend_from_slice(s), || true).expect("our sound");
                assert_eq!(said.samples, ours.len());
                (ours, said)
            };
            // Made as sherpa-onnx makes it, fifteen frames to the decoder at a time: the same sound.
            let (ours, said) = say(&like_sherpa);
            assert_eq!(ours.len(), theirs.len(), "{text}: {} samples against sherpa-onnx's {}", ours.len(), theirs.len());
            let same = worst(&ours, &theirs);
            eprintln!("{text}: {} samples ({} frames); as sherpa-onnx makes it, the largest difference {same:.2e} (peak {peak:.3})", ours.len(), said.frames);
            assert!(same <= peak * 1e-3, "{text}: a difference of {same} against a peak of {peak}");
            // A frame at a time, as Demido says it: what the decoder makes of frames given in smaller pieces.
            for (name, after, every) in [("2, 4, 8, then 15", DECODE_AFTER.to_vec(), DECODE_EVERY), ("one at a time", vec![], 1)] {
                let (pieces, said) = say(&Settings { decode_after: after, decode_every: every, ..like_sherpa.clone() });
                assert_eq!(pieces.len(), theirs.len());
                let diff = worst(&pieces, &theirs);
                // To look at them: the sound, raw 32-bit floats at 24 kHz, beside sherpa-onnx's.
                if let Ok(to) = std::env::var("DEMIDO_POCKET_SOUNDS") {
                    let raw = |x: &[f32]| x.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
                    let stem = text.split_whitespace().next().unwrap_or("x");
                    let _ = std::fs::write(format!("{to}/{stem}-sherpa.f32"), raw(&theirs));
                    let _ = std::fs::write(format!("{to}/{stem}-{}.f32", if every == 1 { "each" } else { "growing" }), raw(&pieces));
                }
                let first = pieces.iter().zip(&theirs).position(|(x, y)| (x - y).abs() > peak * 1e-3);
                eprintln!("  decoded {name}: first sound after {:?} ms; the largest difference {diff:.2e}, the first above 0.1% of the peak at sample {first:?}", said.first_ms);
            }
        }
    }
}
