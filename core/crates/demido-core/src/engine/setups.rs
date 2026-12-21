//! Ways to run a model besides all of it on the graphics card (DECISIONS K37, research note 49).
//!
//! A model made of experts (a mixture of experts: Qwen3 30B A3B, gpt-oss, Qwen4 35B A3B) uses a few of them for each
//! word. So its experts can stay in the computer's memory while the rest of it is on the card, with the experts used
//! most kept on the card in the room that is left. That is the owner's setup for Qwen4 35B A3B (2026-12-09), which ran
//! a 38.6 GB model on a 12 GB card at about 21 words a second, worked out here for any such model and this computer.
//! Each setup is a set of `llama-server`'s own settings, written in the model's section of the presets. More come as
//! models need them.
//!
//! A dense model too big for the card (every weight used for every word) keeps every layer on the card but the
//! feed-forward weights of its first layers in the computer's memory (DECISIONS K41, research note 69): its attention
//! and its whole context stay on the card, and it writes faster with a long context than with whole layers off it.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// How a model is run, as the person chose it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// Demido decides: its experts in the computer's memory when it would not fit on the card otherwise.
    #[default]
    Auto,
    /// All of it on the graphics card, as far as it goes (the runtime's own way).
    Card,
    /// Its experts in the computer's memory, the rest on the card.
    Experts,
    /// Every layer on the card, the feed-forward weights of its first layers in the computer's memory (a dense model).
    Ffn,
}

impl Way {
    pub fn is_auto(&self) -> bool {
        *self == Way::Auto
    }

    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "auto" => Some(Way::Auto),
            "card" => Some(Way::Card),
            "experts" => Some(Way::Experts),
            "ffn" => Some(Way::Ffn),
            _ => None,
        }
    }
}

/// The share of the misses of the experts' cache that the processor works out itself, from the experts in the
/// computer's memory, instead of carrying them to the card: the owner's 0.9, which was the fastest they tried.
const CPU_SHARE: &str = "0.9";
/// What the runtime reads in one go: large, so that the experts' work in reading a long request goes to the card in
/// big pieces (the owner's 2048, for reading and for each step of it).
const BATCH: &str = "2048";
/// The experts' cache is set in steps of this many MiB, so that a little more or less free memory does not start the
/// runtime's measuring again.
pub(super) const CACHE_STEP: u64 = 256;
/// What the model's own process takes on the card besides what the runtime measures (its CUDA context, about 300 MiB
/// on the owner's card), and a little more: left out of the cache.
const HEADROOM_MB: u64 = 512;

/// The settings of a model run with its experts in the computer's memory: `cache_mib` of the card for the experts used
/// most (none at 0), and the processor's cores and threads.
pub(super) fn experts_keys(cache_mib: u64, cores: Option<usize>, threads: usize) -> Vec<(&'static str, String)> {
    let mut keys = vec![
        // Every layer on the card, but the experts' weights in the computer's memory.
        ("n-gpu-layers", "all".to_string()),
        ("cpu-moe", "true".into()),
        // The weights are read from the file as they are used, and a table read a row at a time (Qwen4's per-layer
        // embeddings) is not kept in memory at all.
        ("load-mode", "mmap".into()),
        ("lazy-mode", "on".into()),
        // The context in half the room: flash attention, and its cache in 8-bit numbers.
        ("flash-attn", "on".into()),
        ("cache-type-k", "q8_0".into()),
        ("cache-type-v", "q8_0".into()),
        // One answer at a time.
        ("parallel", "1".into()),
        ("batch-size", BATCH.into()),
        ("ubatch-size", BATCH.into()),
    ];
    if cache_mib > 0 {
        keys.push(("moe-cache-mib", cache_mib.to_string()));
        keys.push(("moe-cache-cpu-share", CPU_SHARE.into()));
    }
    // The experts are worked out by the processor: every core for each word, every thread for reading.
    if let Some(cores) = cores {
        keys.push(("threads", cores.to_string()));
        keys.push(("threads-batch", threads.max(cores).to_string()));
    }
    keys
}

/// The settings of a dense model run with the feed-forward weights of its first `layers` layers in the computer's memory
/// (K41): every layer on the card, the context in 8-bit numbers with flash attention (note 69 measured it faster either
/// way), and the processor's cores for those weights and its threads for reading.
pub(super) fn ffn_keys(layers: u32, cores: Option<usize>, threads: usize) -> Vec<(&'static str, String)> {
    let mut keys = vec![("n-gpu-layers", "all".to_string()), ("n-cpu-ffn", layers.to_string()), ("flash-attn", "on".into()), ("cache-type-k", "q8_0".into()), ("cache-type-v", "q8_0".into())];
    if let Some(cores) = cores {
        keys.push(("threads", cores.to_string()));
        keys.push(("threads-batch", threads.max(cores).to_string()));
    }
    keys
}

/// How many layers' feed-forward weights go to the computer's memory (K41): the fewest, from the first, that leave the
/// rest fitting on the card. `free_mb` is what is free on it, `margin_mb` what Demido keeps free, `rest_mb` what the
/// model takes there with all of them in memory (its other weights, its context, the runtime's working memory), and
/// `layers` what each layer's feed-forward weights take, in bytes. All of them when even that leaves no room.
pub(super) fn ffn_layers_for(free_mb: u64, margin_mb: u64, rest_mb: u64, layers: &[u64]) -> u32 {
    let room = free_mb.saturating_sub(margin_mb).saturating_sub(rest_mb).saturating_sub(HEADROOM_MB) * MIB;
    let mut on_card = 0u64;
    let mut first_on_card = layers.len();
    for (i, bytes) in layers.iter().enumerate().rev() {
        if on_card + bytes > room {
            break;
        }
        on_card += bytes;
        first_on_card = i;
    }
    first_on_card as u32
}

const MIB: u64 = 1024 * 1024;

/// The card's memory for the experts used most, worked out (in MiB): what is free on it, less what Demido keeps free,
/// what the rest of the model takes there (its weights, its context and the runtime's working memory) and the room
/// its process needs, in steps of 256; never more than all its experts take, and none when there is no room.
pub(super) fn cache_for(free_mb: u64, margin_mb: u64, rest_mb: u64, experts_mb: Option<u64>) -> u64 {
    let room = free_mb.saturating_sub(margin_mb).saturating_sub(rest_mb).saturating_sub(HEADROOM_MB);
    let room = experts_mb.map_or(room, |all| room.min(all));
    room / CACHE_STEP * CACHE_STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owners_setup_is_written_as_the_runtime_takes_it() {
        let keys = experts_keys(3000, Some(12), 20);
        let line = keys.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ");
        assert_eq!(
            line,
            "n-gpu-layers=all cpu-moe=true load-mode=mmap lazy-mode=on flash-attn=on cache-type-k=q8_0 cache-type-v=q8_0 parallel=1 batch-size=2048 ubatch-size=2048 moe-cache-mib=3000 moe-cache-cpu-share=0.9 threads=12 threads-batch=20"
        );
        // No cache, no share of its misses; cores unknown, the runtime's own threads.
        let bare = experts_keys(0, None, 8);
        assert!(!bare.iter().any(|(k, _)| k.starts_with("moe-cache") || k.starts_with("threads")));
    }

    #[test]
    fn the_cache_is_what_is_left_on_the_card() {
        // The owner's card as the trial found it: 10,086 MiB free, 922 kept free, 4,994 for the rest of Qwen4 35B A3B,
        // and 512 for its process: 3,658, down to a step of 256.
        assert_eq!(cache_for(10_086, 922, 4_994, Some(33_483)), 3_584);
        // Never more than all the experts, and none when nothing is left.
        assert_eq!(cache_for(20_000, 900, 2_000, Some(1_000)), 768);
        assert_eq!(cache_for(4_000, 900, 4_994, None), 0);
    }

    #[test]
    fn a_way_is_read_from_its_word() {
        assert_eq!(["auto", "card", "experts", "ffn", "other"].map(Way::parse), [Some(Way::Auto), Some(Way::Card), Some(Way::Experts), Some(Way::Ffn), None]);
    }

    #[test]
    fn a_dense_model_keeps_the_fewest_layers_feed_forward_weights_in_memory() {
        let line = ffn_keys(42, Some(12), 20).iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ");
        assert_eq!(line, "n-gpu-layers=all n-cpu-ffn=42 flash-attn=on cache-type-k=q8_0 cache-type-v=q8_0 threads=12 threads-batch=20");
        // Qwen3 32B Q4_K_M as note 69 read it: 64 layers of 227 MiB. 11,200 MiB free, 900 kept free, 5,100 for the rest
        // with all of them in memory and 512 for its process leave 4,688 MiB: 20 layers on the card, the first 44 in memory.
        let qwen = vec![227 * MIB; 64];
        assert_eq!(ffn_layers_for(11_200, 900, 5_100, &qwen), 44);
        // Room for all of them: none in memory. No room at all: every one.
        assert_eq!(ffn_layers_for(40_000, 900, 5_100, &qwen), 0);
        assert_eq!(ffn_layers_for(4_000, 900, 5_100, &qwen), 64);
        // The last layers are the ones kept on the card, so a larger one among them counts as itself.
        assert_eq!(ffn_layers_for(950 + 900 + 512, 900, 0, &[100 * MIB, 100 * MIB, 600 * MIB, 300 * MIB]), 2);
    }
}
