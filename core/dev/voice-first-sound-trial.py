#!/usr/bin/env python3
"""How soon Demido's voice starts, and whether it plays without a gap (DECISIONS V10, V14; research note 50).

Each engine given is started as reading aloud starts it (`demido voice-engine --only speak`) and measured over its
own frames, as the core talks to it:

  - from the start of the program to its first sound, with the first sentence sent at once (what a press of the
    speaker waits for, as the core starts an engine for each answer read aloud);
  - from a sentence sent to its first sound, once the engine is ready;
  - gaps: the window plays each piece of sound after the one before, 30 ms after it arrives at the soonest
    (`data/voice.ts`); a piece that arrives after the one before has finished is a gap heard;
  - a stop: how long after `x` the sound goes on coming;
  - the words Parakeet hears wrong in what was said, against the text.

    ~/.cache/demido-voice-trial/venv/bin/python -I core/dev/voice-first-sound-trial.py before=<demido> after=<demido>

A name may carry the new engine's decoding schedule after a colon, which is given to it as DEMIDO_POCKET_DECODE:
`fifteen:/15=<demido>` decodes fifteen frames at a time, as sherpa-onnx does.

Uses Demido's own voice files (~/.cache/demido-voice-files, voice 1410) and the processor, for a few minutes.
Downloads nothing."""
import os, re, struct, subprocess, sys, time, threading, queue, json

import numpy as np
import sherpa_onnx

V = os.path.expanduser(os.environ.get("TRIAL_VOICE_DIR", "~/.cache/demido-voice-files"))
THREADS = os.environ.get("TRIAL_THREADS", "4")
ROUNDS = int(os.environ.get("TRIAL_ROUNDS", "3"))
SENTENCES = [
    "Signs of ADHD in a child include difficulty focusing, hyperactivity, impulsivity, and trouble following instructions.",
    "It will be sunny in Rome tomorrow, with a high of nineteen degrees and a light wind from the sea.",
    "What is the keyboard model, and which characters come out wrong when you type?",
    "The train leaves at half past seven, so you should be at the station by seven fifteen.",
    "I found three flights to Lisbon next Friday, and the cheapest one costs one hundred and twelve euros.",
    "Before you change the battery, turn the device off and wait for the light to go out.",
    "Yes, I can do that, and I will send you the list in a minute.",
    "The meeting moved to Thursday afternoon, because two of the people could not come on Wednesday.",
]
LONG = ("Herons stand still in shallow water for a long time, and when a fish comes close enough they strike with their "
        "long necks, so quickly that the fish has no time to swim away.")


def words(text):
    return re.sub(r"[^a-z0-9' ]", " ", text.lower().replace("-", " ")).split()


def errors(said, heard):
    a, b = words(said), words(heard)
    d = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        prev, d[0] = d[0], i
        for j, y in enumerate(b, 1):
            prev, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, prev + (x != y))
    return d[len(b)], len(a)


q = os.path.join(V, "parakeet")
ear = sherpa_onnx.OfflineRecognizer.from_transducer(encoder=f"{q}/encoder.int8.onnx", decoder=f"{q}/decoder.int8.onnx", joiner=f"{q}/joiner.int8.onnx", tokens=f"{q}/tokens.txt",
                                                    num_threads=4, model_type="nemo_transducer", decoding_method="greedy_search")


def heard(samples):
    stream = ear.create_stream()
    stream.accept_waveform(24000, samples)
    ear.decode_stream(stream)
    return stream.result.text.strip()


class Engine:
    def __init__(self, program, decode=None):
        self.started = time.perf_counter()
        env = dict(os.environ, DEMIDO_POCKET_DECODE=decode) if decode else None
        self.p = subprocess.Popen([program, "voice-engine", "--dir", V, "--voice", os.path.join(V, "voices", "1410.wav"), "--threads", THREADS, "--only", "speak"],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env)
        self.frames = queue.Queue()
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        out = self.p.stdout
        while True:
            head = out.read(5)
            if len(head) < 5:
                self.frames.put(None)
                return
            n = struct.unpack("<I", head[1:])[0]
            self.frames.put((time.perf_counter(), head[:1], out.read(n)))

    def send(self, kind, payload=b""):
        self.p.stdin.write(kind + struct.pack("<I", len(payload)) + payload)
        self.p.stdin.flush()

    def say(self, n, text):
        self.send(b"s", struct.pack("<I", n) + text.encode())

    def next(self, timeout=120):
        return self.frames.get(timeout=timeout)

    def ready(self):
        while True:
            f = self.next()
            if f is None:
                raise SystemExit("the engine stopped before it was ready")
            if f[1] == b"e" and json.loads(f[2])["event"] in ("voice", "error"):
                return f[0] - self.started, json.loads(f[2])

    def quit(self):
        try:
            self.send(b"q")
            self.p.wait(10)
        except Exception:
            self.p.kill()


def collect(engine, sent_at):
    """One sentence's sound, as it comes: (arrival, samples) pieces, until its `said`."""
    pieces = []
    while True:
        f = engine.next()
        if f is None:
            raise SystemExit("the engine stopped")
        t, kind, payload = f
        if kind == b"o":
            pieces.append((t - sent_at, np.frombuffer(payload[4:], dtype=np.int16).astype(np.float32) / 32768))
        elif kind == b"e":
            e = json.loads(payload)
            if e["event"] == "said":
                return pieces, e
            if e["event"] == "error":
                raise SystemExit(f"the engine failed: {e}")


def gaps(pieces):
    """What the window would hear: each piece after the one before, 30 ms after it arrives at the soonest."""
    end, count, total = None, 0, 0.0
    for at, samples in pieces:
        start = at + 0.03 if end is None else max(at + 0.03, end)
        if end is not None and start > end + 0.001:
            count, total = count + 1, total + (start - end)
        end = start + len(samples) / 24000
    return count, total


def trial(name, program):
    name, _, decode = name.partition(":")
    print(f"== {name}: {program}" + (f" (decoding {decode})" if decode else ""), flush=True)
    # A press of the speaker: the program started and the first sentence sent at once.
    presses = []
    for _ in range(ROUNDS):
        e = Engine(program, decode)
        e.say(1, SENTENCES[1])
        pieces, _ = collect(e, e.started)
        presses.append(pieces[0][0])
        e.quit()
    engine = Engine(program, decode)
    ready, voice_event = engine.ready()
    firsts, gap_n, gap_s, pieces_n, wrong, total, length, work = [], 0, 0.0, 0, 0, 0, 0.0, 0.0
    n = 0
    for _ in range(ROUNDS):
        for text in SENTENCES:
            n += 1
            sent = time.perf_counter()
            engine.say(n, text)
            pieces, said = collect(engine, sent)
            work += time.perf_counter() - sent
            firsts.append(pieces[0][0])
            c, s = gaps(pieces)
            gap_n, gap_s, pieces_n = gap_n + c, gap_s + s, pieces_n + len(pieces)
            audio = np.concatenate([p for _, p in pieces])
            length += len(audio) / 24000
            e, k = errors(text, heard(audio))
            wrong, total = wrong + e, total + k
    # A stop, 0.3 s after a long sentence was sent (with the old engine, while its frames are being made), then a
    # short sentence at once: how much of the stopped one still comes after the stop, and how soon the next is heard.
    stops, nexts = [], []
    for _ in range(ROUNDS):
        n += 1
        long_n = n
        engine.say(n, LONG)
        time.sleep(0.3)
        stopped = time.perf_counter()
        engine.send(b"x")
        n += 1
        engine.say(n, "Okay, go on.")
        after = 0.0
        while True:
            f = engine.next()
            if f is None:
                raise SystemExit("the engine stopped")
            t, kind, payload = f
            if kind == b"o":
                which = struct.unpack("<I", payload[:4])[0]
                if which == long_n and t > stopped:
                    after = t - stopped
                elif which == n:
                    nexts.append(t - stopped)
                    break
        collect(engine, stopped)
        stops.append(after)
    engine.quit()
    print(f"press to first sound (start, then the first sentence): median {np.median(presses):.2f} s, slowest {max(presses):.2f} s")
    parts = ", ".join(f"{k[:-3]} {voice_event[k]} ms" for k in ("open_ms", "voice_ms", "warm_ms") if k in voice_event)
    print(f"ready after {ready:.2f} s{f' ({parts})' if parts else ''}; a sentence to its first sound: median {np.median(firsts):.3f} s, slowest {max(firsts):.3f} s, quickest {min(firsts):.3f} s")
    print(f"{work / length:.2f} s of work per second of speech; {pieces_n} pieces of sound, {gap_n} gaps heard ({gap_s * 1000:.0f} ms in all)")
    print(f"a stop: the stopped sentence's sound still came for at most {max(stops) * 1000:.0f} ms after it; the next sentence's first sound after median {np.median(nexts):.2f} s, at most {max(nexts):.2f} s")
    print(f"words heard wrong {wrong}/{total} ({100 * wrong / total:.1f}%)\n", flush=True)


for arg in sys.argv[1:]:
    name, _, program = arg.partition("=")
    trial(name, program)
