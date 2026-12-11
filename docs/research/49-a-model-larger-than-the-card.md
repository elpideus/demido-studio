# 49. A model larger than the graphics card: its experts in the computer's memory

Written 2026-12-09. The owner: "allow users to easily toggle on or off the setup I have for qwen (used it since the
model is extremely heavy and I still wanted to run it on my PC at decent speeds). If it can be dynamically done for
all/any models, even better. If a different setup needs to be done for different models, still fine, as we can
implement it as users request it over time". What the owner's setup is, what of it holds for any model, what the
runtime does with it, and how Demido works it out. How sure: **Read** and **Measured**, as marked.

## The owner's setup (Read, in their own folder; nothing there was changed)

Qwen4 35B A3B, uncensored, Q4_K_M: one file of 38.6 GB, with Qwen4's per-layer embedding table (the "Engram",
13.1 GiB) inside it. A mixture of experts: 256 experts, 8 used for each word, 41 layers (its file says so). On this
computer: an RTX 3060 of 12 GB and 31 GiB of memory, so the file is larger than both. Their `llama-server` line:

| Setting | Why, in their notes |
|---|---|
| `-ngl 999 -cmoe` | every layer on the card, but the experts' weights in the computer's memory |
| `--moe-cache-mib 3000 --moe-cache-cpu-share 0.90` | the experts used most cached on the card; most misses worked out by the processor. 3000 because the desktop took about 3.7 GB of the card |
| `--load-mode mmap --lazy-mode on` | the weights read from the file as used; the Engram table read a row at a time, never kept |
| `-fa on -ctk q8_0 -ctv q8_0` | flash attention, the context in 8-bit numbers |
| `-np 1 -b 2048 -ub 2048` | one answer at a time, read in large pieces |
| `-t 12 -tb 20` | the processor's cores, and its threads for reading |

They measured about 21 words a second written and 280 read, once the file had been read into memory once.

## What of it holds for any model (Read)

Every flag is llama.cpp's own (`--help` of their build, b13041, and `common/arg.cpp` at b12977, b13041 and b13098:
all five of `--cpu-moe`, `--moe-cache-mib`, `--moe-cache-cpu-share`, `--load-mode`, `--lazy-mode` are in each).
So the build Demido installs, the one llama.cpp's stable mark points at (v1.1.1, b12977), has them, and reads
Qwen4's architecture (`qwen4exp` is in its `src/llama-arch.cpp`). Nothing in the setup is Qwen's own but the reason
for `--lazy-mode`: a model without such a table is not changed by it. What depends on the computer is worked out:

- **Whether a model can run this way**: it is made of experts, which its file says (`<architecture>.expert_count`).
  A dense model has no experts to keep apart; a setup for a dense model too big for the card is another piece of
  work (llama.cpp has `--n-cpu-ffn` for that), left until someone needs it.
- **When**: all of it would not fit on the card. A model that fits is fastest all on the card.
- **The cache's size**: what is free on the card, less what the model takes there besides (its other weights, its
  context, the runtime's working memory) and what its process needs. The owner chose 3000 by hand for the free
  memory they had; Demido measures it each time the model loads.
- **Threads**: the processor's cores (12 here) and its threads (20), which Demido reads from the system.

## What the runtime does with it (Measured, 2026-12-09, b12977 as Demido installed it, the owner's file linked in)

A router started with the setup in the model's section of its presets (`[*] c = 32768`, the setup's keys as
`n-gpu-layers = all`, `cpu-moe = true`, and so on):

- **Every key was taken**: its listing showed the command line it would give the model's process, with each flag.
- **It measures the model as its presets set it**, without loading it, in under half a second: 2,423 MiB of weights
  on the card, 2,078 of working memory, the context; and 33,483 MiB of weights in the computer's memory (the experts).
- **The experts' cache is counted in the context's figure.** With 3000 MiB of cache the context took 3,493 MiB on
  the card; with none, 493. So what a model takes besides its cache is the measure less the cache, exactly.
- **It reads its presets again when asked to look at its folder again** (`GET /models?reload=1`): the cache set to
  0 in the file, its command line said 0 and it measured again. Research note 19 found an older build reading them
  only when it started; Demido does both: it reads them again, and starts a runtime again that does not.
- What is free on the card is in the same listing (10,086 MiB of 11,908 with the desktop's programs on it).

So for Qwen4 at 32k on this card: 4,994 MiB for the rest of it, and 10,086 − 922 kept free − 4,994 − 512 for its
process = 3,658 MiB for the cache, 3,584 in Demido's steps of 256. The owner's 3,000 left about as much room, with
more of the card taken by their desktop then.

## How Demido does it (DECISIONS K37)

Each model made of experts has "How it runs" on its page: Demido decides (the default), all on the card, or its
experts in memory, with the cache fitted as it loads or a figure of the person's own. Demido writes the setup into
the model's section of the presets, learns what the model takes run that way apart from what it takes all on the
card, and before the model loads it fits the cache to what is free then: written, read again by the runtime,
measured, fitted again at the context worked out for that way. A model that would not fit is no longer refused when
it is made of experts; the refusal for one that is not says so.

## Run through Demido (Measured, 2026-12-09)

A scratch Demido with llama.cpp b12977 it installed itself, the owner's file linked into its models folder (read
only), the card with about 1.9 GB taken by the desktop's programs, nothing else of the owner's running on it.

- **Demido decided by itself**: the 36.8 GB file is far beyond the card, the model is made of 256 experts, so its
  experts went to the computer's memory. Its page and `demido models` said so before anything was loaded.
- **The first load found a gap**: the runtime is still measuring a model just after it starts, so the cache was
  left at 0 (it loaded in 6 s, the file already read into memory). Demido now waits for the measure (under a second).
  Run again: started with the context worked out for that way (32k) and the cache fitted to **3,328 MiB** (the owner
  chose 3,000 by hand); loaded in 11 s; the card held 8.8 GB of its 12.
- **Changed while the runtime runs**: from the person's cache of 0 back to Demido's choice, the model unloaded and
  loaded again, the runtime read its settings again, measured, and the cache was fitted again to 3,328 MiB: loaded
  in 4 s, with no new start of the runtime.
- **Speed**, words written on three requests of about 200 words, thinking off:

| Cache of the experts on the card | Tokens a second |
|---|---|
| fitted, 3,328 MiB | 38, 28; then 35, 25, 32 |
| none | 15, 19; 18, 18 |

  So the cache about doubles it, and the owner's own figure (about 21, measured with their script) is matched or
  passed. The runtime's measure of its working memory (2,078 MiB) is larger than what it took once loaded (602), so
  about 1.5 GB of the card stays unused: the cache could be larger if Demido fitted it on what a model really takes
  once loaded. Left as it is for now: the measure is what is known before loading, and it errs on the safe side.
- **Not tried**: a model of experts that fits on the card (Demido leaves it all there); another machine; Windows and
  macOS; a context past 32k with the experts in memory; the tool trial (L30) on Qwen4, which was stopped for the
  measures (it starts again after each answer until it has run whole, and while it runs a change waits for the next
  load).

## Fitted on what a load takes (DECISIONS K39, measured 2026-12-11)

The gap above closed: Demido reads what the card has free before a model with its experts in memory loads and again
once it has loaded; what is still free beyond the memory kept free is what the runtime's measure overstated, and it is
kept and taken off the measure the next time the cache is fitted. A scratch Demido, b12977, the owner's Qwen4 35B A3B
linked read only, three loads one after the other, words written on three requests of about 200 words:

| Load | Cache of the experts on the card | Card used after (of 12,288 MiB) | Learned | Tokens a second |
|---|---|---|---|---|
| first, fresh home | none | 4,795 MiB | nothing (no cache fitted) | 29, 30, 28 |
| second | 3,840 MiB | 8,964 MiB, 2,944 free | 2,022 MiB overstated | 45 to 52 |
| third | 5,888 MiB | 11,013 MiB | nothing more | 48 to 56 |

The first load on a fresh home ran without a cache. Watched from its start (six models in the folder, nothing
loaded), the runtime lists every model as `unmeasured`, then measures them one after another, a few tenths of a second
each: Qwen4's turn came 2.1 s after it first answered, and a file it could not read ended `failed`. Demido waited
only while a model said `measuring`, so a load that started the runtime fitted on nothing. It now waits for a model's
turn too (DECISIONS K40). Run again on a fresh home, Qwen4 loaded first thing: **3,840 MiB of cache at once**, 47, 50
and 44 tokens a second, and the 2,007 MiB the measure overstated learned at that first load.
The cache grew past what the owner chose by hand (3,000) to nearly twice that, and the card still keeps its margin.

