# 69. A dense model larger than the graphics card: its FFN weights in the computer's memory

Written 2026-12-21, at night, by Claude working alone on the owner's standing request. Note 49 built a setup for a
model made of experts that is larger than the card, and left a dense one (every weight used for every word) for
later: llama.cpp has `--n-cpu-ffn` for it. Here it is measured against what the runtime does by itself. How sure:
**Measured**, on this computer, with the runtime Demido installs (llama.cpp b12977, CUDA 13.5).

## The two ways

- **Whole layers off the card** (what a dense model gets today: Demido sets no layers, so `--fit` chooses). The first
  layers stay on the card; the rest, with their part of the context, are worked out by the processor.
- **Every layer on the card, the FFN weights of the first K layers in the computer's memory** (`-ngl all
  --n-cpu-ffn K`). The attention and the whole context stay on the card; only the feed-forward weights, about four
  fifths of each layer, are read from memory by the processor.

## The model and the computer

Qwen3 32B, Qwen's own Q4_K_M (19.76 GB, 64 layers), downloaded for this into a folder of its own, not the owner's
models. Read from its file: each layer's FFN takes 227 MiB, the rest of a layer 51 MiB; the output 609 MiB, the
token table 417 MiB. An RTX 3060 of 12 GB with about 11.2 GB free (the desktop's programs on it), an i7-12700K (12
cores), 31 GiB of memory. `llama-bench`, 12 threads, flash attention, 512 tokens read and 64 written, empty and
8,192 tokens deep, two runs each. `llama-bench` has no `--n-cpu-ffn`; the same is given as `-ot` for the FFN tensors
of layers 0 to K−1.

## What was measured (words a second)

| Way | Context cache | Written, empty | Written, 8k deep | Read, empty | Read, 8k deep |
|---|---|---:|---:|---:|---:|
| Whole layers, 29 on the card (`--fit`'s choice) | f16 | 3.11 | 1.98 | 303 | 250 |
| FFN of 47 layers in memory | f16 | 2.91 | 2.84 | 302 | 261 |
| Whole layers, 30 on the card (`--fit`'s choice) | 8-bit | 3.13 | 2.71 | 302 | 236 |
| FFN of 42 layers in memory | 8-bit | 3.15 | 3.05 | 315 | 249 |

- With some context, which every session has (Demido's own instructions and tools come first), the FFN way writes
  faster: 3.05 against 2.71 at 8k with the same cache, and against 1.98 for what a dense model gets today.
- Empty, it is as fast. With fewer layers' FFN in memory it is faster still while the context is small (K = 39:
  3.35; K = 42 in f16: 3.16), but those ran out of the card's memory at 8k: **K depends on the context** the model is
  loaded with, as the experts' cache does (note 49).
- The 8-bit context cache helps either way, and the FFN way most: the context is all on the card.

## So

A dense model that would not fit on the card runs with every layer on it and the FFN weights of the first K layers
in the computer's memory, with flash attention and the context in 8-bit numbers (as the experts' setup). K is worked
out from what is free on the card, what Demido keeps free, the model's other weights and working memory as the
runtime measures them, its context, and each layer's FFN size read from its file: the fewest layers that leave the
rest fitting. The person can still choose "all on the card" (the runtime's own way).

## Through Demido (2026-12-21, the same night)

Built as DECISIONS K41 and tried in a scratch home with only this model and the real runtime: left to Demido it chose
this way before any measure (its file, 19.76 GB, is larger than the card), read its 64 layers from the file, worked out
a context of 24,576 and K = 57, and loaded in 12 s. `demido ask` wrote 54 words at 3 a second; the card held 10.2 of its
12 GB. Chosen "all on the card", it loads too (2.9 s, context 8,192): the runtime's `--fit` moves whole layers off and
measures only what it kept, so before this such a model ran that slower way rather than being refused.

Not measured: a card other than this one, Windows and macOS, and models of other shapes (a dense model whose FFN is a
smaller share of each layer gains less).
