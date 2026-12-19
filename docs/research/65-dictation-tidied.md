# 65. Dictation tidied of "uh", words said twice and false starts

Written 2026-12-19, for brief 4.22 ("dictation tidied of ehm, repeated words and self-corrections"). Dictation in the
message box (DECISIONS V11) writes what Parakeet hears, and Parakeet writes word for word: "Do do you feel as though
there should be uh more uh…". What was not known: how much of that there is in real speech, how much simple rules take
out, whether the small models Demido runs do better, and what they take out that was meant. How sure each line is:
**Read** (the data set's own card and files, that day), **Measured** (here, on the RTX 3060, the four test models).

## The recordings

**Read**: DisfluencySpeech (amaai-lab, Apache-2.0) is one speaker saying conversations of the Switchboard corpus again,
"uh"s, repeats and restarts included. Each of its recordings has the words said (transcript A) and the same words tidied
by hand (transcript C: no filled pauses, editing terms, discourse markers or false starts). Its test half is 250
recordings, 71 MB (`core/dev/dictation-trial-setup.sh` downloads it once into `~/.cache/demido-voice-trial/`).
`core/dev/dictation-trial.py` runs Demido's own ears over them (`hear`: the voice engine with Silero, Smart Turn and
Parakeet, as dictation does), scores the result (`score`) and has it tidied through the core (`tidy`, `POST
/api/v1/voice/tidy` on a scratch server, with the rules and with each model).

Scored as the share of words different from A and from C, the fillers and repeats left, and **meant words cut**: words
of C missing from what is written (Parakeet's own mishearing counts here too, so it is the number to compare, not zero).

## What dictation writes today

**Measured**: between A and C, 13.7% of the words differ; A has 134 fillers and 115 repeats. Parakeet writes 4.4% of
words wrong against A, so it hears well, but against C it is 17.1% off, with **130 fillers and 105 repeats kept**, and
176 meant words missing (its own mishearing).

## Rules

Rules that only take words out (`voice/tidy.rs`):

- **Sounds**: "uh", "uhm", "ehm", "erm", "hmm", "äh"… in every language; "um" and "er" only from a sentence that is
  English (enough of its words among the commonest English ones), since "um" is a word in German and Portuguese and
  "er" in German.
- **Words said twice by a slip**: a run of one to three words said again at once ("from the from the", "I I"), but
  not numbers, not across a sentence's end, and not words said twice on purpose ("had had", "very very", "no no", "sì
  sì").
- **English's "you know" and "I mean"** when they are set off by commas or open a sentence with one after them ("It
  was, you know, made of bamboo"), never in a question ("Do you know the way?") or with an object ("I mean it").

**Measured** (the Rust rules through the endpoint): **10.4% off C, fillers 3, repeats 14, meant words cut 183** (7 more
than Parakeet alone), in no time. What is left after them, counted on A: "you know" 65, "well" 48, "oh" 20, "I mean" 19,
"like" 12, and false starts, which no rule can tell from meant words.

## Models

A model on this computer can take out what rules cannot: false starts, a word corrected right after, "you know"
without its commas. It is told to take words out and nothing else, answers in a JSON shape, and what it gives is used
only when its words, in order, are among the words heard and at least half are left (`only_cut`); then the rules run
again on it. **Measured**, all 250 recordings, each model then the rules:

| tidied by | off what was said | off what was tidied by hand | fillers | repeats | meant words cut | median time |
|---|---|---|---|---|---|---|
| Parakeet alone (today) | 4.4% | 17.1% | 130 | 105 | 176 | — |
| rules alone | 10.4% | **10.4%** | 3 | 14 | **183** | 0.00 s |
| Qwen3 0.6B | 12.9% | 11.6% | 1 | 13 | 281 | 0.34 s |
| Granite 3.3 2B | 15.2% | 11.3% | 1 | 5 | 342 | 0.41 s |
| Qwen3 1.7B | 13.5% | 11.3% | 1 | 11 | 295 | 0.38 s |
| Qwen3 4B, first prompt | 11.9% | 9.8% | 1 | 11 | 215 | 0.47 s |
| **Qwen3 4B, as built** | 11.7% | **9.6%** | 3 | 11 | **204** | 0.52 s |

Only Qwen3 4B comes closer to the hand-tidied text than the rules, and it still takes out more meant words. The smaller
models take out 100 to 160 meant words more than the rules: whole clauses ("more was or more you might say"), "I",
"usually". What Qwen3 4B took out wrongly was mostly **an answer opening the text** ("Yeah, I think so" became "I
think so"; "No,", "Uh-huh."), which telling it to keep them did not change (215 to 212). So Demido puts back an answer
the model took from the start ("yeah", "yes", "no", "okay", "uh-huh", "right", "sure"; not "well" or "oh", which the
hand-tidied text drops as discourse markers), with the next word written as it was heard: 212 to 204. The model also
drops commas the speaker had ("See I when I went I thought"); "As said" puts them back.

## So

- **The rules are the default** (`voice.tidy` = `words`): they take out nearly all the sounds and slips' repeats and
  cut 7 meant words in 250 recordings, at no cost.
- **A model is an option** (`model`): with Qwen3 4B it comes a little closer to text tidied by hand, takes out false
  starts, and costs half a second a sentence and 21 meant words more in 250 recordings. The setting says a small model
  may take out a word that was meant.
- **Word for word stays** (`off`).
- **"As said"** beside the microphone puts the last sentence back as it was heard, whichever way tidied it.

**Tried for real**, on a scratch server with the real voice files: the recordings fed to the dictation socket as a
microphone would (`core/dev/dictation-tidied-try.mjs`), with the rules and with Qwen3 4B loaded; and in the window, in
headless Chromium with a recording as the microphone (`core/dev/dictation-window-try.mjs`): the box filled with the
tidied sentence, "As said" was offered and put it back word for word. **Not tried**: a person's own voice and
microphone; languages other than English with a model (the rules' tests cover Italian, German and Portuguese).
