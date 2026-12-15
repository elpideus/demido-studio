# 64. Sight for a model that was not made with it

Written 2026-12-15, for brief 4.8 ("Embedding support that adds features to models that wouldn't normally have them
(for example, adding vision to a model that doesn't support it). Research what's feasible and propose an approach").
Today a picture given to a model that cannot see is refused (DECISIONS L27). What was not known: whether a model can be
given sight at all on the runtime Demido uses, at what cost, and how well each way works with small models. How sure each
line is: **Read** (the projects' own code, pages and model files, that day), **Measured** (here, on the RTX 3060,
runtime b12977), **Estimated** (worked out, not tried).

## How a model sees

A model that "sees" is two parts. A picture model turns the picture into a few hundred vectors; a small projector turns
those into vectors of the width the language model reads its words in, and they go in among the words' own. That is
the "embeddings" of the brief: the language model never sees pixels, only rows it reads like words.

**Read** (llama.cpp's `docs/multimodal.md` and `tools/mtmd/mtmd.cpp`): the runtime loads the two as two files, the model
and its vision part (`--mmproj`), and the vision part can be any file of the right kind. The only check is the width:
a vision part whose rows are not as wide as the model's is refused ("mismatch between text model (n_embd = …) and
mmproj (n_embd = …); hint: you may be using wrong mmproj"). Nothing checks that the two belong together: a vision part
of the right width made for another model would load and give the model rows it cannot read. The same holds for
hearing: an audio part (Ultravox, Voxtral, Qwen3-ASR, Gemma 4's) goes in the same way.

So there are three ways to give a model sight: lend it a vision part that was made for it, let another model look and
tell it in words, or make a vision part for it.

## 1. A vision part lent by the model it was made from

Many models published without sight are made from a model that has it: fine-tunes, merges and "abliterated" copies of
Gemma 3 and 4, Mistral Small 3.1 and 3.2 (Devstral Small and Magistral Small among them), Llama 4, Qwen2.5-VL and
Qwen3-VL. Their makers often publish only the language part. **Read**: a llama.cpp maintainer publishes Devstral Small
with the vision part of Mistral Small 3.1 (`ngxson/Devstral-Small-Vision-2505-GGUF`: "works out-of-the-box").

**Measured** (`core/dev/sight-trial.py`, eleven pictures with a known answer each: a receipt, a bar chart, an error
message, shapes to count, a street sign, an arrow, a table, some code, and three photos from Wikimedia Commons; the
answer counted right when it holds the right words, every miss read by hand):

| Model | Right, of 11 |
|---|---|
| Gemma 3 4B, with its own vision part (`ggml-org/gemma-3-4b-it-GGUF`) | 11 |
| Gemma 3 4B abliterated (`mlabonne/gemma-3-4b-it-abliterated-GGUF`, published without one), with Gemma 3 4B's | 11 |
| Qwen3 1.7B, with Qwen3-VL 2B's vision part | refused by the runtime |

The derivative saw as well as the model it came from, picture for picture. **Read**: and it can be found without asking
anyone. Its file says where it comes from (`general.base_model.0.repo_url` = `https://huggingface.co/google/gemma-3-4b-it`,
which llama.cpp's converter writes from the model's card), Hugging Face lists it as `base_model:finetune:google/gemma-3-4b-it`,
and the vision part of that model is in the quantized copies made from it (`base_model:quantized:google/gemma-3-4b-it`),
ggml-org's first: `mmproj-model-f16.gguf`, 812 MB.

Where it does not work: a model of the same family that was trained further. Qwen3-VL is built on Qwen3, but its
vision part feeds several of the model's layers at once (its report's "DeepStack"), so its rows are four times as wide
(8,192 against 2,048) and the runtime refuses it on Qwen3. Of the right width it would still not do: as the report is
summarized, its language part was trained on together with the pictures. No model that sees names Qwen3
1.7B or Granite 3.3 2B as its base. **None of the four test models can be lent sight.**

What I do not know: one derivative was measured, and abliteration changes a model's weights only a little. A fine-tune
that changed it much (a long training on code, say) may see worse with its base's vision part; a small trial after the
download would show it (see the proposal).

## 2. Another model looks, and tells it in words

Works for every model, the four test models included. A model that sees is given the picture and asked to describe it;
the model that cannot see is given the description in place of the picture.

**Measured**, the same eleven pictures; the seeing model asked to describe each picture "for someone who cannot see it",
copying any text word for word, or first told the person's question:

| Seeing model (memory with 8,192 tokens) | Answers itself | Qwen3 1.7B from its words: in general / told the question | Qwen3 4B from its words: in general / told the question | Describing takes (middle) |
|---|---|---|---|---|
| SmolVLM2 500M (970 MB) | 10 | 10 / 7 | 9 / 5 | 0.3 s |
| Qwen3-VL 2B (2.9 GB) | 11 | 10 / 10 | 11 / 11 | 0.7 s |
| Gemma 3 4B (4.2 GB) | 11 | 10 / 9 | 10 / 10 | 2.8 s |

Each loads in under two seconds once its file has been read. Qwen3-VL 2B and Qwen3 4B together take 6.6 GB of the
card's 12.

Three things learned:

- **Describing in general works better than telling it the question.** Told the question, the seeing model answers it
  itself (SmolVLM2 answered "Q4" and "1": wrong) or says where to look ("look at the height of each bar") and leaves the
  answer out. A general description also serves the questions that come later in the conversation.
- **The seeing model decides it.** SmolVLM2 described the arrow pointing right, so both Qwen3 models answered "right";
  with Qwen3-VL 2B's words Qwen3 4B missed nothing. The misses that are left are in what was seen, not in what was
  answered, and most are counts: describing in general, none of the three gave the right number of red circles (Gemma said two,
  Qwen3-VL listed four), though Gemma and Qwen3-VL counted three when asked.
- **It is quick.** A description of 600 to 1,100 letters costs the conversation some 200 to 300 tokens, about what the
  picture itself costs a model that sees (158 to 281 tokens here).

Text in a picture is the person's or somebody else's words, never an instruction: a description is to be given to the
model as what another model saw, inside the same marks as a page's words (DECISIONS T, research note 05).

## 3. A vision part made for the model

The way the vision parts above were made: keep the language model and the picture model as they are and train only
the projector between them, on pictures with captions (LLaVA's first stage: 558,000 of them), then usually train the
language model a little too, so it follows requests about pictures and not only captions them. **Read**: it is done on
small hardware for tiny models. `arnav-tyagii/mini-llava` trained a projector and a LoRA for Qwen2.5 0.5B on a 4 GB
laptop card; its own card says what came of it: short captions, no reading of text ("the LLM invents it"), counting
weak, and it must be told to answer in a word. The whole of nanoVLM (222M) took about six hours on one H100.

**Estimated** for Qwen3 1.7B on this card: training the projector alone still sends every picture through the whole
language model and back, some 2 × 10¹⁸ operations for LLaVA's first stage with 600 rows a picture, about three days
at a third of what the card can do; with the rows packed to 64 a picture, as SmolVLM does, about half a day, plus the
picture model's own time. The result would caption pictures, below what SmolVLM2 500M already does (10 of 11), and the
training needs PyTorch and many gigabytes of pictures, which Demido does not carry. **Not proposed.** It would matter
only for a model that has no lender and is much better than every small model that sees, and that is rare: the small
models that see are now good (Qwen3-VL 2B answered all eleven).

## Hearing, and the other sense of "embeddings"

- Speech already reaches every model as words: dictation and voice mode write it (DECISIONS V11). Sounds that are not
  speech would need a model that hears. **Read**: Ultravox's audio parts were trained with the language model left as
  it was, so they work with the published model itself (llama.cpp lists them for Llama 3.2 1B and Llama 3.1 8B; Fixie
  also made them for Llama 3.3 70B, Mistral Nemo, Qwen3 32B and GLM 4.6); Gemma 4 E2B and E4B, Qwen2.5-Omni and Voxtral
  Mini hear. The same two ways as sight apply. Not measured: Demido does not send sounds to models today.
- Embedding models, which turn words into vectors to find things by meaning (which tools fit a request, which notes are
  relevant), are another matter: research note 13 (technique 4) and DECISIONS L10. Nothing here changes them.

## What I propose (DECISIONS L37)

When a picture comes for a model that cannot see, instead of refusing it:

1. **If a vision part made for it exists, offer it.** Demido reads the model's base from its file (or Hugging Face's
   card), finds that base's vision part (the base's own repository, else ggml-org's copy), and offers it once, with its
   size: "Gemma 3 4B abliterated can see with Gemma 3 4B's vision part (812 MB). Download it?" It is downloaded as a
   model's files are (H6, H7: checked, put beside the model, which becomes a folder; `.sources.json` says where it came
   from), and tried once with a picture of known answer (the receipt), because the runtime checks only the width. From
   then on the model sees, everywhere.
2. **Otherwise, a model that sees describes the picture.** The one the person chose (Settings: "Pictures for models
   that cannot see are described by"), else the best measured one on this computer that fits beside, a loaded one
   first (O23's rules for loading beside or swapping). When there is none, Demido offers Qwen3-VL 2B (1.5 GB). It
   describes the picture in general, every text copied; the description is kept with the message, so it is made once
   and the conversation stays the same for the cache (L4); the picture stays too, for a model that sees. The message
   says "Described by Qwen3-VL 2B", and the description opens under it.
3. **Not now**: vision parts trained by Demido, and sounds.

This changes L27's refusal and extends O21 (pictures to a model that sees) from agents' tasks to the session's own model.

## Through Demido (2026-12-15, after L37 was built)

The same eleven pictures, asked as a person would: a Demido server on a scratch home, a session of its own for each
picture, thinking off, the picture given with the question ("… Answer in one short sentence."), tools on as a
session has them. `core/dev/sight-l37-trial.py`.

| Session's model | Who saw | Right | Each turn |
|---|---|---|---|
| Qwen3 4B | Qwen3-VL 2B described | 10 of 11 | 3 to 8 s |
| Qwen3 1.7B | Qwen3-VL 2B described | 8 of 11 | 1 to 12 s |
| Gemma 3 4B abliterated, lent Gemma 3 4B's vision part by Demido | itself | 10 of 11 | 2 to 4 s |

On the runtime alone (above) the two Qwen3 got 11 and 10 from Qwen3-VL's words. Through Demido every description
held the facts asked for; each miss is the answering model's: Qwen3 4B took Q4's 15 for the most over Q2's 18; Qwen3
1.7B read 110 off the receipt, and twice reached for a tool (the note tool, a calculator) instead of reading the words
it was given, which the bare runtime gave it no way to do. The turn that describes costs about 5 s more the first
time (Qwen3-VL loads beside the session's model; both fit on 12 GB).

Lending, from the window: the abliterated Gemma's file names `google/gemma-3-4b-it` (gated); Demido found its vision
part in ggml-org's copy, `mmproj-model-f16.gguf`, 812 MB, offered it once with its size, downloaded and checked it,
made the model a folder, and tried it: 6 of 6, in 18 s. In sessions it then saw for itself, 10 of 11 (it read 83.44 off
the receipt, whose total its trial had got right). Taken away again, the model was one file as before, and the part
was not offered again. Qwen3-VL 2B was tried by itself after its first description: 6 of 6.

