# 43. Decision models

Written 2026-12-07, after research note 42, at the owner's word: "I have seen pi also relies a lot of models like
Jev....". Read the same day: pi's own use of them (`earendil-works/pi` at `e531482`: `docs/models.md`,
`docs/llama-cpp.md`, `examples/extensions/jev-router.ts`, `packages/ai/src/api/system-one-shared.ts` and
`llama-cpp-classify.ts`); Hugging Face's "Decision models" collection (`ggml-org`, 16 models) and each model's card
data through Hugging Face's API; JevBench (`fstandhartinger/jevbench`, MIT, independent of TypeSafe) and its
published results of v1.6.1 (140 rows); press and documentation on llama.cpp's endpoint; and Demido's own installed
runtime. How sure: **Read** for all of it, **Checked** where marked; nothing was run on Demido's models.

## What they are (Read)

A decision model does not chat. It is given a **state** (JSON, and with some models pictures) and **typed
questions**, and answers each in one pass, with probabilities: a **choice** among labels (each with what it means),
a **yes or no**, or a **score** on a scale. The answer is a distribution, not text, and good ones are calibrated: a
0.8 is right about eight times in ten. The format is TypeSafe's "System One" API (`POST /v1/systemone`,
`{ state, questions }` in, `{ answers, usage }` out).

Who serves them, late 2026:
- **Hosted, closed**: TypeSafe's **Jev** (the first; weights unpublished; trained for calibrated decisions; USD 0.042
  per million input tokens, output free), Cloudflare's Clef, OpenAI's Decisions API (GPT-6 Luna), Gemini Decision 1,
  Microsoft-Decision-1, Baseten's, through their own APIs and OpenRouter, Vercel, OpenCode.
- **On a computer**: llama.cpp's `llama-server` answers `/v1/systemone` since build b11361 (2 October 2026); Ollama,
  LM Studio and vLLM too. **Checked**: Demido's installed runtime, llama.cpp b12359, has it (`/v1/systemone` is in
  its `libllama-server-impl.so`).
- **Open models** (Hugging Face's collection, GGUF for llama.cpp; licence from each model's card):

| Model | Size of the file (Q4 or Q8) | Licence |
|---|---|---|
| Julia-1 (144 M parameters) | 0.17 GB | Apache-2.0 |
| Laya (421 M, ModernBERT) | 0.45 GB | Apache-2.0 |
| d1-omni-600M (LiquidAI) | 0.41 GB | LiquidAI's own |
| vLLM d3-edge, d3-lite | 0.81, 1.08 GB | Apache-2.0 |
| d1-3B (LiquidAI) | 1.67 GB | LiquidAI's own |
| Kev-4B, lev (Qwen3.5-4B) | 3.0 GB | Apache-2.0 |
| vLLM d3-mini, d3-nano | 3.7, 2.6 GB | Apache-2.0 |
| Clef-Flash (9 B), Bespoke-Nimble-9B | 6.7, 6.3 GB | Apache-2.0; **CC-BY-NC-4.0** |
| Clef, OpenJev, vLLM d3 (27 B) | about 19.5 GB | Apache-2.0; **CC-BY-NC-4.0** (OpenJev) |

Not in the collection, on JevBench: H2O-Lightning-4B (H2O.ai, Qwen3.5-4B, Apache-2.0, 4.7 B parameters).

## How pi uses them (Read)

pi supports them widely, as a model type of its own (`classifier`) with some eight providers and llama.cpp, but **its
own loop does not use them**. They are reached three ways: from codemode scripts (`models.classify`), from extensions
(`ctx.modelRegistry.classify`), and through virtual models: its `jev-router.ts` example asks Jev how demanding the
first request is, plans on a strong model or a cheaper one by the answer, and moves to the cheapest after the first
file is edited. And any chat model on llama.cpp becomes a classifier: the question with its answers under one-token
labels, `/completion` with one token and `n_probs`, the answer read from the labels' probabilities (note 42).

## How good they are (Read: JevBench v1.6.1)

JevBench's decisions are hard ones (math, code, rules and law, finance, support, safety, judging answers), written
and cross-checked by frontier models and frozen before any system ran; part of them is held back. "Intelligence" is
accuracy above chance, 0 to 100; "calibration" how far the probabilities can be trusted. Rows of interest:

| System | Intelligence | Calibration | Time, median |
|---|---:|---:|---:|
| Jev 1.13.0 (TypeSafe, hosted) | 63.6 | 90.6 | 0.24 s |
| Kev 27B (Qwen3.8-27B) | 64.2 | 93.7 | 0.18 s |
| H2O-Lightning-4B v1.1 | 60.0 | 90.0 | 0.03 s |
| Clef (27 B) | 59.1 | 91.6 | 0.21 s |
| Clef-Flash (9 B) | 42.2 | 85.5 | 0.10 s |
| lev (4 B) | 41.1 | 82.3 | 0.10 s |
| Qwen3 4B, its own label probabilities | 34.0 | 35.2 | 0.05 s |
| kev 0.6B | 7.6 | 66.3 | 0.06 s |
| Qwen3 0.6B, its own label probabilities | 5.6 | 10.9 | 0.03 s |
| Qwen3 1.7B, its own label probabilities | 5.1 | 11.5 | 0.03 s |
| lev-350m | 4.8 | 81.9 | 0.02 s |
| Laya (421 M) | 1.8 | 63.2 | 0.83 s |

What it says:
- **On hard decisions, below about 4 B there is little above chance**, decision model or not.
- **A chat model's own label probabilities are poorly calibrated**: Qwen3's at 11 to 35, where trained decision
  models are at 80 to 94. The confidence that note 42 counted on does not come for free from Demido's chat models.
- **A decision-tuned 4 B model is close to Jev**, calibrated, and fast (H2O-Lightning-4B: 60.0, 90.0, 0.03 s).
- **Small models follow the order of the answers**: one 4 B model scored 72 % on judging items with the options as
  "A. yes, B. no" and 21 % with them reversed.
- Demido's own questions ("does this request need the clock?") are far easier than JevBench's. How the small models
  do on those is not measured by anyone.

## What it means for Demido

1. **A decision model is a new kind of model for Demido, with nothing new to build into the runtime**: the router it
   runs already answers `/v1/systemone`. It would be downloaded like any model (Hub), loaded beside the chat model,
   and its answers kept as a distribution. Only open models under a licence that lets anyone use them are offered:
   not OpenJev or Bespoke-Nimble (non-commercial), and LiquidAI's only after reading its licence.
2. **Where Demido would ask one**, each to be measured before it replaces anything:
   - the tool question, "a tool, or none, and which" (today a few tokens of JSON from the chat model);
   - after a result, "does this answer the request, or is another tool needed": the "two tools in a row" question,
     paused since wave 2;
   - which model takes a request: a small local one or a provider's (with IDEAS 120, as pi's router does);
   - sorting what comes in: a chat message or a mail that needs the person, a page that asks for a sign-in (Z19).
   **Never** whether something needs the person's yes: that stays with each tool's reach, by rule, never by a model
   (T).
3. **The trial, before any of it**: Demido's own request sets (research note 13's, the paused chain trial's), the
   four test models' JSON decision as it is, against (a) the same models' label probabilities and (b) a decision
   model: H2O-Lightning-4B or lev at Q4 (3 GB) where there is room, the smallest (Julia-1, Laya, vLLM d3-edge) where
   there is not. Measured: right choices, "none" when none was needed, the time, the memory, and each with the
   options in more than one order.
4. **Jev and the other hosted ones** are a provider's model like any other: usable once the person adds a key, never
   the default, since the state would leave the computer.

This corrects research note 42's first point: reading a small chat model's own label probabilities is the cheap
way, but JevBench shows those probabilities poorly calibrated, so a decision model is the one to measure beside it.

Sources: [pi](https://github.com/earendil-works/pi) at `e531482`;
[Hugging Face's Decision models collection](https://huggingface.co/collections/ggml-org/decision-models-6abf80cca3c83f127060a769);
[JevBench](https://github.com/fstandhartinger/jevbench) and its
[v1.6.1 results](https://benchmarkheaven.com/api/decision-results/jevbench/v1.6.1/json);
[llama.cpp's typed-decision API](https://runtimewire.com/article/llama-cpp-typed-decision-api);
[decision models in llama.cpp](https://aiengineerguide.com/til/decision-models-in-llama-cpp/);
[H2O-Lightning-4B](https://huggingface.co/h2oai/h2o-lightning-4b).
