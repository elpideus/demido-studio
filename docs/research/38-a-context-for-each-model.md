# 38. A context for each model, worked out

2026-12-04. For DECISIONS K35 (and the part of L12 the brief asked for: "a default calculated based on the
system and loaded model(s)"). Wave 1 of the owner's order of the same day: "compaction sized per model".

## The question

Every model was loaded with room for 8,192 tokens, whatever it was and whatever the computer had. A
conversation is made shorter at three quarters of that (L12), so the shortening was one size for all too.
What should each model get by default instead?

## What the runtime already says

llama.cpp's router measures each model at the context it is given and lists, per device, what the weights,
the context and the runtime's working space take (`memory.min`, with `n_ctx`). Divided by `n_ctx`, the
context's part is what one token takes. The router test's figure for Qwen3 0.6B: 469,762,048 bytes at
4,096 tokens, so 114,688 bytes a token, exactly what its shape gives (28 layers, 8 key and 8 value heads of
128, two bytes each). Qwen3 4B: 36 layers, the same heads, 147,456 bytes a token (144 KiB).

So nothing has to be guessed from the file: once a model has been loaded, Demido knows its cost per token,
what it takes besides, and the card's size. This holds for any architecture the runtime reads, including
ones whose layers do not all keep a full context (sliding windows, recurrent layers), which a count from the
file's names would get wrong.

llama.cpp can also fit a model by itself (`--fit`, on by default, with a 1 GiB margin and at least 4,096
tokens). It fits one model to the memory free when it loads, so the first model takes nearly everything:
left alone, a 610 MB model took 5.3 GB (K32). Demido keeps naming the context, and works it out itself.

## Measured on this computer

RTX 3060, 12 GB; llama.cpp b12359, CUDA 13.5; Qwen3 4B Q4_K_M; flash attention on; `llama-bench`.

| Prompt read at once | Tokens a second | Time |
|---|---|---|
| 4,096 | 3,708 | 1.1 s |
| 8,192 | 3,275 | 2.5 s |
| 16,384 | 2,621 | 6.2 s |
| 28,672 | 2,004 | 14.3 s |

| Writing, with this much before it | Tokens a second |
|---|---|
| nothing | 119 |
| 8,192 | 86 |
| 28,672 | 52 |

The runtime keeps what it read between turns, so a long conversation is read whole only when that is lost
(after shortening, or when another model took the card). Then 28k tokens cost about 14 seconds before the
first word. Writing stays well above reading speed even at 28k.

## What the makers measured

The Qwen3 technical report (arXiv 2505.09388, appendix A.1.1, RULER) gives Qwen3 4B about 91 out of 100 at
32k tokens without thinking and about 86.5 with it, close to the 8B. Past 32k the Qwen3 models are
stretched (YaRN, a factor of 4), and the report's own numbers fall. I could not read the 0.6B and 1.7B rows
from the copy I had: not checked.

## What follows

- A model's context, by default, is the most whose memory fits in **half** the room left on the card after
  its weights and working space, less what is kept free (`models.reserve`). Half, so that another model, or
  an agent's, can be loaded beside it (O15) without the first being unloaded.
- In steps of 4,096 tokens, at least 4,096, and at most **32,768** or what the model itself can hold. 32k
  because past it reading gets slow on a card like this one (a full read of 28k already takes 14 s) and
  the makers' own long-context scores fall; a person who wants more gives a model its own context.
- A model not loaded yet has not been measured: 8,192 until it has. A computer with no graphics card gets
  8,192 too (reading on a processor is far slower).
- A figure learned while the runtime runs is used at its next start, never before: the runtime holds the
  context it was started with, and Demido must make conversations shorter at what the runtime really has.
- Shortening follows by itself: three quarters of each model's context (L12).

On this card that gives Qwen3 4B 28,672 tokens (shortened at about 21,500), and Qwen3 0.6B and 1.7B and
Granite 2B the 32k ceiling.

## Tried

On a scratch data folder with the real runtime and models (`core/dev/real-models-ui.sh`): Qwen3 4B loaded
at 8,192; the runtime's measure gave 147,456 bytes a token (as its shape says), 2,701 MiB besides, a card of
11,908 MiB. The runtime kept 8,192 while it ran. Started again, the presets gave it 28,672 (and 32,768 to
the three other models, which the router had measured without loading them); it loaded needing 6,754 MiB,
and the card had 7,881 of 12,288 MiB in use with the desktop's, so another 4 GB model still fits beside it.

## Not known

- Whether small models use a long conversation well. RULER is a test of finding things; a conversation is
  harder. The 4B's 91 at 32k says it can; whether Demido's own work goes better at 28k than at 8k was not
  measured.
- The figures are for one card and one runtime build. Another card changes the room and the speeds; the
  rule follows by itself, but the 32k ceiling was chosen on this card.
