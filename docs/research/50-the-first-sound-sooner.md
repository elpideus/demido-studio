# 50. The first sound sooner: Pocket TTS a frame at a time

Written 2026-12-10, for wave 2's "reading an answer aloud; dictation; the first sound sooner" (the owner's order of
2026-12-04). Reading aloud and dictation were built and tried before (DECISIONS V11), and so were the two ideas the
owner placed with them, 41 (small sounds) and 43 (voice mode in a session): V12 and V13. What was left is the wait
before Demido's voice starts (V10, IDEAS 146). Research note 36 read where it comes from; this note says what Kyutai's
own code does about it, what was built, and what it measured. How sure each line is: **Read** or **Measured**, as
marked.

## Where the wait was (Read, note 36; sherpa-onnx 2.0.3)

sherpa-onnx's Pocket makes a sentence in two loops one after the other (`offline-tts-pocket-impl.h`,
`GenerateSingleSentence`): every latent frame first, then the decoder over them, fifteen at a time. No sound comes
before the whole sentence's frames exist, so the first sound of an answer waited for its whole first sentence,
1.2 to 2.1 s for one of 15 to 20 words (V10). And before each sentence it gives the main model the voice's recording
again (ten seconds of it, about 125 positions), then the text, though the state the voice leaves is the same for every
sentence. Two smaller things: its end of speech is tested with `eos_step > 0`, so a sentence whose end the model hears
at the first frame runs to 500 frames (40 s: likely the "." of V10); and nothing smooths the first samples a fresh
decoder gives.

## What Kyutai's own code does (Read; `kyutai-labs/pocket-tts`, MIT, `pocket_tts/models/tts_model.py`)

- **Each frame to the decoder as soon as it is made.** A thread decodes every latent the generator has queued in one
  call, "the first frame never waits" (`_decode_audio_worker`); `max_decoder_frames_per_call = 1` is frame by frame.
  Mimi's decoder keeps a state from call to call, so cutting the frames differently changes nothing of the sound.
- **A voice is a state.** Its predefined voices are the model's states after the voice's prompt, worked out once
  ("states precomputed"), and each text starts from that state.
- **A fade at the start**: "a fresh Mimi decoder state puts a small step (about −41 dBFS) in its first samples, heard
  as a click … fade the first 5 ms in".
- **The text is prepared** (`prepare_text_prompt`): a capital first, a full stop added when the text ends with none,
  and short texts padded with spaces (that last only for models whose settings ask it).
- Its newest model (`english_2026-04`) runs with a temperature of 0.3 and one decoding step; the model in
  sherpa-onnx's package, which Demido downloads, is the first one, with sherpa-onnx's 0.7 and five steps. Changing the
  model is not part of this work.

## What was built (DECISIONS V14)

`core/crates/demido/src/voice/pocket.rs`: Pocket's five ONNX parts from sherpa-onnx's package, driven through `ort` on
the onnxruntime sherpa-onnx brings, as Smart Turn already is. Carried over from sherpa-onnx: the order the parts run
in, their states (zeros shaped from each session's own description of its inputs, a dimension left open made 1), the
SentencePiece tokenizer over `vocab.json` and `token_scores.json` (spaces as "▁", the best split found from the end,
a byte no piece starts with said as its `<0xNN>` piece), the voice read at 24 kHz with sherpa-onnx's own resampler
(the voices are 32 kHz), its first ten seconds, and long text cut at 200 characters as sherpa-onnx cuts it. Then, as
Kyutai's code does: the main model's state after the voice kept once per voice; each frame decoded as it is made (two
first, then four, eight, then fifteen at a time: measured below); the first 5 ms faded in; a capital and a full stop. The
end of speech is tested with `>= 0`. The noise each frame starts from is Demido's own (SplitMix64 and Box–Muller),
with sherpa-onnx's variance.

**The check against sherpa-onnx's own sound** (`pocket_matches_sherpa`): with no noise (temperature 0) both say a
sentence the same way every time, so their samples can be compared one for one.

## Measured

On this computer's processor (20 threads; the engine given 4, as the core gives it), with the owner's own model
server idle, `core/dev/voice-first-sound-trial.py`: each engine started as reading aloud starts it, measured over its
own frames, voice 1410, the sentences of V10's trial. Parakeet writes down what was said, and its wrong words are
counted against the text.

**Checked against sherpa-onnx** (`pocket_matches_sherpa`, temperature 0): decoded fifteen frames at a time as
sherpa-onnx does, the new driver's sound is sherpa-onnx's, sample for sample (no difference at all, two sentences of
51 and 54 frames). So the tokenizer, the states, the voice read once and the loop are sherpa-onnx's.

**Decoded in smaller pieces, the sound changes a little.** Mimi's decoder is exact whatever the pieces in Kyutai's own
code; this ONNX export is not: from its first samples, the sound of a sentence decoded one frame at a time, or two,
four, eight then fifteen, differs from the fifteen-at-a-time sound (16 to 20 dB below it; the spectra close, a
log-spectral distance of 0.10 to 0.14). Where two pieces join, the sound jumps no more than anywhere else: no click.
Which way is nearer Kyutai's own was not found out (it would need PyTorch and Kyutai's weights).

**The schedule, chosen by measuring it** (24 sentences each, temperature 0.7):

| Decoded | A sentence to its first sound (median) | Gaps the window would hear | Words heard wrong |
|---|---|---|---|
| fifteen at a time (as sherpa-onnx) | 0.31 s | 0 | 2.8% |
| one, then two, four, eight, fifteen | 0.051 s | 1 (19 ms) | 6.8% |
| two, then four, eight, fifteen | 0.064 s | 0 | 2.5% |

A first piece of one frame alone loses the start of a sentence often enough to hear (the first word, in the
diagnostic too), for 13 ms. Two frames first.

**Old engine against new** (32 sentences each, temperature 0.7):

| | sherpa-onnx's Pocket | Demido's, a frame at a time |
|---|---|---|
| a sentence to its first sound | median 1.03 s (0.64 to 1.82) | median **0.077 s** (0.058 to 0.142) |
| a press of the speaker, the engine started for it | 1.85 s | 0.91 s |
| getting ready | 0.71 s | 0.79 s (opening Pocket 484 ms, the voice 66 ms, a first saying 220 ms) |
| after a stop, the next sentence heard | 2.20 s | **0.06 s** (the stopped one's sound ended within 9 ms) |
| work per second of speech | 0.27 s | 0.28 s |
| gaps the window would hear | 0 | 0 |
| words heard wrong | 2.8% | 3.0% |

The words are the same within the trial (a first round gave the old engine 6.6%, with the same sentences: the noise
each frame starts from makes some sayings worse than others).

**What a press waits for.** Getting ready is most of a press with nothing ready (0.8 s), and most of that is opening
Pocket's parts. So the core keeps a speaking engine ready after a read, and the window gets one ready when the pointer
comes over a speaker (DECISIONS V15). In a scratch home, through the core's socket as the window uses it
(`core/dev/voice-read-dictate-trial.sh`, the answer from the providers' stand-in): nothing ready, 0.86 s from the
press to the first sound; read again, 0.076 s; stopped and read again, 0.066 s; got ready 1.5 s before, 0.070 s. A
ready engine holds 535 MB with Pocket's voice reader open, 457 MB with it opened only to read the voice (the old
engine: 501 MB).

**Not measured:** a person listening; another computer; Windows and macOS.
