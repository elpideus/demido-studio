//! What Demido has learned about each model on this computer, kept.
//!
//! Some things about a model are only known once the runtime has looked at it or loaded it: what it needs
//! on the graphics card, how much it can hold in mind, how long it takes to load. They cost time to find out
//! and do not change while the file stays the same, so they are written down the moment they are known
//! (the caching rule, DECISIONS P) and shown even when the runtime is not running.
//!
//! These are also the first lines of the roster that models will be given about each other, so that an
//! orchestrating model can pick a model for each agent (DECISIONS O1). How fast each one writes is learned from its real
//! answers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Which file the facts are about. Another file under the same name starts from nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Identity {
    /// Bytes on disk.
    pub size: u64,
    /// When it last changed, in milliseconds since 1970.
    pub changed_ms: u64,
}

impl Identity {
    /// Of a model file, or of a folder that holds a model of several files.
    pub fn of(path: &Path, size: u64) -> Self {
        let changed_ms = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
        Self { size, changed_ms }
    }
}

/// How a model did at choosing a model for a piece of work (DECISIONS O19; research note 20): eighteen pieces of work,
/// the roster as listed and moved, each right of 18. It may choose only with 16 or more both ways.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Chooses {
    pub listed: u32,
    pub moved: u32,
    pub of: u32,
    /// When, in milliseconds since 1970.
    pub tried_at: i64,
}

impl Tried {
    /// How it did in the words chosen for it, both questions together (IDEAS 120, H11): right, of how many. What Demido
    /// recommends models by, measured on this computer.
    pub fn score(&self) -> (u32, u32) {
        let (a, b) = (self.asks.get(&self.ask).copied().unwrap_or((0, 0)), self.asks_next.get(&self.ask_next).copied().unwrap_or((0, 0)));
        (a.0 + b.0, a.1 + b.1)
    }
}

impl Chooses {
    /// Whether it may choose: right at least 16 times in 18, with the roster moved too.
    pub fn passed(&self) -> bool {
        self.of > 0 && self.listed * 18 >= 16 * self.of && self.moved * 18 >= 16 * self.of
    }
}

/// How a model uses tools, tried on it (DECISIONS L30; LATER 1): the words its questions are asked in from now on,
/// and how often each wording was right in the trial.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Tried {
    /// The words of the question before a tool: `whether` ("Does the request need a tool? Most do not."), `which`
    /// or `can_you`.
    pub ask: String,
    /// After a tool's result: `whether`, `still` or `before`.
    pub ask_next: String,
    /// For each wording of the first question: right, and of how many.
    pub asks: std::collections::BTreeMap<String, (u32, u32)>,
    /// For each wording of the question after a result.
    pub asks_next: std::collections::BTreeMap<String, (u32, u32)>,
    /// When, in milliseconds since 1970.
    pub tried_at: i64,
    /// How long the trial took, in milliseconds.
    pub took_ms: u64,
    /// The runtime it was tried with.
    pub runtime: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Facts {
    file: Identity,
    /// The most the model itself can hold in mind, in tokens. A property of the file.
    pub context_length: Option<u64>,
    /// How long the last load took, in milliseconds.
    pub load_ms: Option<u64>,
    /// How fast it writes on this computer, in tokens a second: a running figure from real answers.
    #[serde(default)]
    pub per_second: Option<f64>,
    /// What thinking can be set to, besides off, as the runtime reports it. `None`: not asked yet.
    #[serde(default)]
    pub thinking: Option<Vec<String>>,
    /// What it takes in besides text. `None`: not asked yet.
    #[serde(default)]
    pub takes: Option<Vec<String>>,
    /// Whether its template has a place for tools. `None`: not asked yet.
    #[serde(default)]
    pub tools: Option<bool>,
    /// What it needs on the graphics card, in MiB. True only for the context, the runtime and the way it was measured
    /// with: all of it on the card, or (`measured_experts`) its experts in the computer's memory (K37).
    needs_mb: Option<u64>,
    measured_with: Option<(u64, String)>,
    #[serde(default)]
    measured_experts: bool,
    /// How it uses tools, tried on it, and the words chosen for it. `None`: not tried yet.
    #[serde(default)]
    pub tried: Option<Tried>,
    /// How it did at choosing a model for a piece of work (O19). `None`: not tried yet.
    #[serde(default)]
    pub chooses: Option<Chooses>,
    /// How many of ten copying tasks with known answers it got right on a fresh context (O22), of how many.
    #[serde(default)]
    pub copies: Option<(u32, u32)>,
    /// How many of the sight trial's pictures its descriptions held the facts of (L37), of how many. `None`: not tried.
    #[serde(default)]
    pub sight: Option<(u32, u32)>,
    /// What one token of context takes on the graphics card, in bytes, as the runtime measured it.
    #[serde(default)]
    pub kv_per_token: Option<f64>,
    /// What it takes there besides its context, in MiB, and that card's whole memory: the room it leaves.
    #[serde(default)]
    pub fixed_mb: Option<u64>,
    #[serde(default)]
    pub card_mb: Option<u64>,
    /// Run with its experts in the computer's memory (K37): what it takes on the card besides its context and the
    /// experts' cache, in MiB; a token of its context there, in bytes; and its experts in the computer's memory, in MiB.
    #[serde(default)]
    pub experts_fixed_mb: Option<u64>,
    #[serde(default)]
    pub experts_kv_per_token: Option<f64>,
    #[serde(default)]
    pub experts_host_mb: Option<u64>,
    /// How much less the card held than the runtime's measure said, once it was loaded so (K39), in MiB: found free
    /// beyond the margin after a load. Taken off that measure the next time its experts' cache is worked out.
    #[serde(default)]
    pub experts_spare_mb: Option<u64>,
    /// A dense model run with feed-forward weights in the computer's memory (K41): what it takes on the card with all of
    /// them there (its other weights and the runtime's working memory), in MiB, and what each token of context takes.
    #[serde(default)]
    pub ffn_fixed_mb: Option<u64>,
    #[serde(default)]
    pub ffn_kv_per_token: Option<f64>,
}

impl Facts {
    /// The memory need, if it was measured with this context, this runtime and this way.
    pub fn needs_mb(&self, context: u64, runtime: &str, experts: bool) -> Option<u64> {
        self.measured_with.as_ref().filter(|(c, r)| *c == context && r == runtime && self.measured_experts == experts).and(self.needs_mb)
    }
}

pub(super) struct Known {
    path: PathBuf,
    by_id: Mutex<HashMap<String, Facts>>,
}

impl Known {
    /// Reads what was kept. A missing file means nothing is known yet; one that cannot be read is kept beside.
    pub fn open(path: PathBuf) -> Self {
        let by_id = crate::files::read_json_or_aside(&path).unwrap_or_default();
        Self { path, by_id: Mutex::new(by_id) }
    }

    /// What is known about this model, if the file is still the one the facts are about.
    pub fn about(&self, id: &str, file: Identity) -> Option<Facts> {
        self.by_id.lock().unwrap_or_else(|e| e.into_inner()).get(id).filter(|f| f.file == file).cloned()
    }

    /// Takes note of how fast a real answer was written. The figure that is kept moves slowly: one odd
    /// answer (another program using the graphics card for a moment) does not rewrite it.
    pub fn learn_speed(&self, id: &str, file: Identity, per_second: f64) {
        if !(per_second.is_finite() && per_second > 0.0) {
            return;
        }
        let before = self.about(id, file).and_then(|f| f.per_second);
        let now = before.map_or(per_second, |old| old * 0.7 + per_second * 0.3);
        self.learn_with(id, file, |facts| facts.per_second = Some((now * 10.0).round() / 10.0));
    }

    /// Writes down what the model takes on the graphics card, per token of context and besides.
    pub fn learn_memory(&self, id: &str, file: Identity, kv_per_token: Option<f64>, fixed_mb: Option<u64>, card_mb: Option<u64>) {
        let (Some(kv), Some(fixed), Some(card)) = (kv_per_token, fixed_mb, card_mb) else { return };
        if self.about(id, file).is_some_and(|f| f.kv_per_token == Some(kv) && f.fixed_mb == Some(fixed) && f.card_mb == Some(card)) {
            return;
        }
        self.learn_with(id, file, |facts| {
            facts.kv_per_token = Some(kv);
            facts.fixed_mb = Some(fixed);
            facts.card_mb = Some(card);
        });
    }

    /// Writes down what the model takes run with its experts in the computer's memory.
    pub fn learn_experts_memory(&self, id: &str, file: Identity, kv_per_token: Option<f64>, fixed_mb: Option<u64>, host_mb: Option<u64>, card_mb: Option<u64>) {
        let (Some(kv), Some(fixed), Some(card)) = (kv_per_token, fixed_mb, card_mb) else { return };
        if self.about(id, file).is_some_and(|f| f.experts_kv_per_token == Some(kv) && f.experts_fixed_mb == Some(fixed) && f.experts_host_mb == host_mb && f.card_mb == Some(card)) {
            return;
        }
        self.learn_with(id, file, |facts| {
            facts.experts_kv_per_token = Some(kv);
            facts.experts_fixed_mb = Some(fixed);
            facts.experts_host_mb = host_mb;
            facts.card_mb = Some(card);
        });
    }

    /// Writes down what a dense model takes on the card run with all its feed-forward weights in the computer's memory.
    pub fn learn_ffn_memory(&self, id: &str, file: Identity, kv_per_token: Option<f64>, fixed_mb: Option<u64>, card_mb: Option<u64>) {
        let (Some(kv), Some(fixed), Some(card)) = (kv_per_token, fixed_mb, card_mb) else { return };
        if self.about(id, file).is_some_and(|f| f.ffn_kv_per_token == Some(kv) && f.ffn_fixed_mb == Some(fixed) && f.card_mb == Some(card)) {
            return;
        }
        self.learn_with(id, file, |facts| {
            facts.ffn_kv_per_token = Some(kv);
            facts.ffn_fixed_mb = Some(fixed);
            facts.card_mb = Some(card);
        });
    }

    /// Writes down how much the runtime's measure overstated what the model takes on the card, run with its experts
    /// in the computer's memory (K39).
    pub fn learn_experts_spare(&self, id: &str, file: Identity, spare_mb: u64) {
        self.learn_with(id, file, |facts| facts.experts_spare_mb = Some(spare_mb));
    }

    /// Writes down what the runtime said the model can do.
    pub fn learn_abilities(&self, id: &str, file: Identity, thinking: Vec<String>, takes: Vec<String>, tools: bool) {
        self.learn_with(id, file, |facts| {
            facts.thinking = Some(thinking);
            facts.takes = Some(takes);
            facts.tools = Some(tools);
        });
    }

    /// Writes down how a trial of its tools went (L30).
    pub fn learn_tried(&self, id: &str, file: Identity, tried: Tried) {
        self.learn_with(id, file, |facts| facts.tried = Some(tried));
    }

    /// Writes down how its trial at choosing went (O19).
    pub fn learn_chooses(&self, id: &str, file: Identity, chooses: Chooses) {
        self.learn_with(id, file, |facts| facts.chooses = Some(chooses));
    }

    /// Writes down how it did at copying work (O22).
    pub fn learn_copies(&self, id: &str, file: Identity, right: u32, of: u32) {
        self.learn_with(id, file, |facts| facts.copies = Some((right, of)));
    }

    /// Writes down how it did at the sight trial (L37).
    pub fn learn_sight(&self, id: &str, file: Identity, right: u32, of: u32) {
        self.learn_with(id, file, |facts| facts.sight = Some((right, of)));
    }

    /// The same model in another file or folder (a vision part was added to it, or taken away, L37): what was tried of
    /// its words (tools, choosing, copying) is carried over, for its language part is the same; what it takes on the
    /// card, and whether it sees, are learned again.
    pub fn carry(&self, id: &str, from: Identity, to: Identity) {
        let Some(old) = self.about(id, from) else { return };
        self.learn_with(id, to, |facts| {
            facts.tried = old.tried.clone();
            facts.chooses = old.chooses.clone();
            facts.copies = old.copies;
            facts.per_second = old.per_second;
            facts.context_length = old.context_length;
        });
    }

    /// The same model, byte for byte, in another place: all that is known of it holds.
    pub fn same(&self, id: &str, from: Identity, to: Identity) {
        let Some(old) = self.about(id, from) else { return };
        self.learn_with(id, to, |facts| *facts = Facts { file: to, ..old });
    }

    /// Adds to what is known, and writes it down if anything is new.
    pub fn learn(&self, id: &str, file: Identity, context_length: Option<u64>, needs: Option<(u64, u64, &str, bool)>, load_ms: Option<u64>) {
        self.learn_with(id, file, |facts| {
            if context_length.is_some() {
                facts.context_length = context_length;
            }
            if let Some((needs_mb, context, runtime, experts)) = needs {
                facts.needs_mb = Some(needs_mb);
                facts.measured_with = Some((context, runtime.to_string()));
                facts.measured_experts = experts;
            }
            if load_ms.is_some() {
                facts.load_ms = load_ms;
            }
        });
    }

    fn learn_with(&self, id: &str, file: Identity, change: impl FnOnce(&mut Facts)) {
        let mut all = self.by_id.lock().unwrap_or_else(|e| e.into_inner());
        let before = all.get(id).cloned();
        // A changed file starts from nothing.
        let mut facts = before.clone().filter(|f| f.file == file).unwrap_or(Facts { file, ..Facts::default() });
        change(&mut facts);
        if before.as_ref() == Some(&facts) {
            return;
        }
        all.insert(id.to_string(), facts);
        let saved = (|| -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            crate::files::write(&self.path, serde_json::to_vec_pretty(&*all).unwrap_or_default())
        })();
        if let Err(e) = saved {
            tracing::warn!("What was learned about {id} could not be kept on disk: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_are_kept_until_what_they_are_about_changes() {
        let dir = std::env::temp_dir().join(format!("demido-known-{}", uuid::Uuid::new_v4()));
        let path = dir.join("engine").join("known.json");
        let file = Identity { size: 100, changed_ms: 5 };
        let known = Known::open(path.clone());
        assert_eq!(known.about("m", file), None);

        known.learn("m", file, Some(40_960), Some((1_814, 8_192, "llama.cpp-b1-cuda", false)), None);
        known.learn("m", file, None, None, Some(820));
        let facts = known.about("m", file).unwrap();
        assert_eq!((facts.context_length, facts.load_ms), (Some(40_960), Some(820)));
        assert_eq!(facts.needs_mb(8_192, "llama.cpp-b1-cuda", false), Some(1_814));
        // The memory need was measured at one context with one runtime, all of it on the card. It says nothing about
        // another, nor about the model run with its experts in the computer's memory.
        assert_eq!(facts.needs_mb(4_096, "llama.cpp-b1-cuda", false), None);
        assert_eq!(facts.needs_mb(8_192, "llama.cpp-b2-cuda", false), None);
        assert_eq!(facts.needs_mb(8_192, "llama.cpp-b1-cuda", true), None);

        // It is on disk: a new start knows it too.
        let again = Known::open(path.clone());
        assert_eq!(again.about("m", file), Some(facts));

        // Another file under the same name: nothing is known about it, and learning starts over.
        let other = Identity { size: 200, changed_ms: 9 };
        assert_eq!(again.about("m", other), None);
        again.learn("m", other, None, None, Some(1_500));
        let fresh = again.about("m", other).unwrap();
        assert_eq!((fresh.context_length, fresh.load_ms, fresh.needs_mb(8_192, "llama.cpp-b1-cuda", false)), (None, Some(1_500), None));

        // Speed is a running figure: the first answer sets it, later ones move it a little.
        again.learn_speed("m", other, 100.0);
        assert_eq!(again.about("m", other).unwrap().per_second, Some(100.0));
        again.learn_speed("m", other, 200.0);
        assert_eq!(again.about("m", other).unwrap().per_second, Some(130.0));
        again.learn_speed("m", other, f64::NAN);
        again.learn_speed("m", other, 0.0);
        assert_eq!(again.about("m", other).unwrap().per_second, Some(130.0), "nonsense is not learned");
        std::fs::remove_dir_all(dir).ok();
    }
}
