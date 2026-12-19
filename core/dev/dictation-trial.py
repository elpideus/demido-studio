#!/usr/bin/env python3
"""What dictation writes when a person speaks as people do, and how much tidying it takes (brief 4.22; research note 65).

The test half of DisfluencySpeech (amaai-lab, Apache-2.0): 250 recordings of one speaker saying Switchboard's
conversations again, "uh"s, repeats and restarts included, each with the words said (transcript A) and the same words
tidied (transcript C: no filled pauses, editing terms, discourse markers or false starts).

    python3 core/dev/dictation-trial.py hear <out.json>     # Demido's ears (voice engine: Silero, Smart Turn, Parakeet)
    python3 core/dev/dictation-trial.py score <heard.json>  # words wrong against A and against C, what is left in
    DEMIDO_BIN=core/target/work/debug/demido python3 core/dev/dictation-trial.py tidy <heard.json> <out.json>
                                                            # tidied by Demido (POST /voice/tidy) with each test model

The recordings are made once by core/dev/dictation-trial-setup.sh (16 kHz WAVs in ~/.cache/demido-voice-trial/
disfluency-speech). Voice files from the real data folder are only read. TRIAL_ONLY=n takes the first n."""
import json, os, queue, re, struct, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request, wave

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
D = os.path.abspath(os.environ.get("DEMIDO_BIN") or os.path.join(REPO, "core/target/debug/demido"))
REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
SET = os.path.expanduser("~/.cache/demido-voice-trial/disfluency-speech")
ONLY = int(os.environ.get("TRIAL_ONLY") or 0)

def clips():
    meta = json.load(open(f"{SET}/test.json"))
    return meta[:ONLY] if ONLY else meta

# ───────── words, compared ─────────
FILLERS = {"uh", "um", "uhm", "umm", "er", "erm", "ah", "eh", "ehm", "hm", "hmm", "mm", "mhm"}
def words(text):
    return re.findall(r"[a-z0-9]+(?:'[a-z]+)?", text.lower().replace("’", "'"))

def wrong(said, meant):
    """Words wrong (substituted, left out, put in) against what was meant, over the words meant."""
    a, b = words(said), words(meant)
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        prev, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            prev, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, prev + (x != y))
    return row[-1], len(b)

def left_out(said, meant):
    """Words of what was meant that are not in what was written (cut too much)."""
    have = words(said)
    out = 0
    for w in words(meant):
        if w in have: have.remove(w)
        else: out += 1
    return out

def repeats(text):
    """A word or two said twice in a row ("the the", "I don't I don't")."""
    w = words(text)
    return sum(1 for n in (1, 2, 3) for i in range(len(w) - 2 * n + 1) if w[i:i + n] == w[i + n:i + 2 * n])

def score(rows, key):
    tot = {"vs_a": 0, "vs_c": 0, "na": 0, "nc": 0, "fillers": 0, "repeats": 0, "left_out": 0}
    for r in rows:
        t = r.get(key) or ""
        e, n = wrong(t, r["transcript_a"]); tot["vs_a"] += e; tot["na"] += n
        e, n = wrong(t, r["transcript_c"]); tot["vs_c"] += e; tot["nc"] += n
        tot["fillers"] += sum(1 for x in words(t) if x in FILLERS)
        tot["repeats"] += repeats(t)
        tot["left_out"] += left_out(t, r["transcript_c"])
    return tot

def line(label, t, rows):
    return f"{label:28} words wrong vs said {100 * t['vs_a'] / t['na']:5.1f}%  vs tidied {100 * t['vs_c'] / t['nc']:5.1f}%  fillers {t['fillers']:4}  repeats {t['repeats']:4}  meant words cut {t['left_out']:4} ({len(rows)} recordings)"

# ───────── hearing, with Demido's own voice engine ─────────
def hear(out_path):
    voices = os.path.join(REAL, "voice")
    wav = next(os.path.join(voices, "voices", v) for v in sorted(os.listdir(os.path.join(voices, "voices"))) if v.endswith(".wav"))
    engine = subprocess.Popen([D, "voice-engine", "--dir", voices, "--voice", wav, "--only", "hear", "--threads", "4"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    events = queue.Queue()
    def reader():
        while True:
            head = engine.stdout.read(5)
            if len(head) < 5: events.put(None); return
            kind, n = head[0:1], struct.unpack("<I", head[1:5])[0]
            payload = engine.stdout.read(n)
            if kind == b"e": events.put(json.loads(payload))
    threading.Thread(target=reader, daemon=True).start()
    def send(kind, payload=b""):
        engine.stdin.write(kind + struct.pack("<I", len(payload)) + payload); engine.stdin.flush()
    while (e := events.get(timeout=120)) and e.get("event") != "listening": pass
    rows = []
    try:
        for k, clip in enumerate(clips()):
            with wave.open(os.path.join(SET, "wav", clip["wav"])) as w:
                pcm = w.readframes(w.getnframes())
            sound = bytes(16000 * 2 // 2) + pcm + bytes(16000 * 2)
            started = time.time()
            for i in range(0, len(sound), 640): send(b"a", sound[i:i + 640])
            # Whatever Smart Turn thinks, the clip is over: as the person pressing Done.
            send(b"n")
            heard, ended = [], False
            while True:
                try: e = events.get(timeout=1.5 if ended else 60)
                except queue.Empty: break
                if e is None: raise SystemExit("The voice engine stopped.")
                if e.get("event") == "heard": heard.append(e["text"]); ended = True
                elif e.get("event") == "heard_nothing": ended = True
            rows.append(dict(clip, heard=" ".join(heard), sentences=len(heard), seconds=round(time.time() - started, 2)))
            print(f"{k + 1:3}/{len(clips())} {rows[-1]['heard'][:110]}")
    finally:
        send(b"q"); engine.wait(timeout=20)
        json.dump(rows, open(out_path, "w"), indent=1)
    print(line("Parakeet, as dictation writes", score(rows, "heard"), rows))

# ───────── tidied by Demido, with each test model ─────────
MODELS = [m for m in ["Qwen3-0.6B-Q8_0", "granite-3.3-2b-instruct-Q4_K_M", "Qwen3-1.7B-Q8_0", "Qwen3-4B-Q4_K_M"] if os.path.exists(f"{REAL}/models/{m}.gguf")]
MODELS = [m for m in MODELS if not os.environ.get("TRIAL_MODELS") or any(w in m for w in os.environ["TRIAL_MODELS"].split(","))]
PORT = 7394

def tidy(heard_path, out_path):
    rows = json.load(open(heard_path))
    rows = rows[:ONLY] if ONLY else rows
    home = tempfile.mkdtemp(prefix="demido-dictation-trial-")
    for part in ("runtimes", "models"): os.symlink(f"{REAL}/{part}", f"{home}/{part}")
    env = dict(os.environ, DEMIDO_HOME=home, DEMIDO_VAULT="file")
    run = lambda *a: subprocess.run([D, *a], env=env, capture_output=True, text=True)
    for name, value in (("web.use", "false"), ("sessions.name", "never")): run("settings", "set", name, value)
    server = subprocess.Popen([D, "serve", "--listen", f"127.0.0.1:{PORT}"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    results = {"rules": [], **{m: [] for m in MODELS}}
    try:
        for _ in range(120):
            try:
                if urllib.request.urlopen(f"http://127.0.0.1:{PORT}/api/v1/health", timeout=1).status == 200: break
            except OSError: time.sleep(0.25)
        key = open(f"{home}/key").read().strip()
        def api(method, path, body=None):
            req = urllib.request.Request(f"http://127.0.0.1:{PORT}/api/v1{path}", method=method, data=None if body is None else json.dumps(body).encode(), headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"})
            try: return json.loads(urllib.request.urlopen(req, timeout=300).read() or b"null")
            except urllib.error.HTTPError as e: return {"problem": e.read().decode(errors="replace")[:300]}
        for label in ["rules", *MODELS]:
            if label != "rules": run("models", "load", label)
            took = []
            for r in rows:
                started = time.time()
                t = api("POST", "/voice/tidy", {"text": r["heard"], **({"model": label, "with_model": True} if label != "rules" else {"with_model": False})})
                took.append(time.time() - started)
                results[label].append(dict(r, tidied=t.get("text", r["heard"]), how=t.get("how"), problem=t.get("problem")))
            scored = score(results[label], "tidied")
            print(line(label, scored, rows) + f"  median {sorted(took)[len(took) // 2]:.2f} s")
    finally:
        server.terminate()
        try: server.wait(timeout=20)
        except subprocess.TimeoutExpired: server.kill()
        json.dump(results, open(out_path, "w"), indent=1)

if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "hear": hear(sys.argv[2])
    elif what == "score":
        rows = json.load(open(sys.argv[2]))
        print(line("as heard", score(rows, "heard"), rows))
        print(line("the words said (A)", score(rows, "transcript_a"), rows))
        print(line("tidied by hand (C)", score(rows, "transcript_c"), rows))
    elif what == "tidy": tidy(sys.argv[2], sys.argv[3])
    else: sys.exit(__doc__)
