#!/usr/bin/env python3
"""What the makers' settings change (DECISIONS K30): the same requests, answered whole by Demido's own chat loop
(`demido ask`), once with each model's maker's settings (temperature, top-p, top-k, min-p), as Demido sends them, and
once without (a debug build reads DEMIDO_DEV_NO_MAKER_SAMPLING), so the file's own or the runtime's apply. Each answer
is checked for the right figure or word, and timed. Small numbers: direction, not a benchmark.

    python3 -I core/dev/makers-settings-trial.py    (TRIAL_MODELS=Qwen3-4B-Q4_K_M,... to choose)

Runs on a scratch data folder that shares the real runtime and models, read only. Uses the graphics card for a few
minutes a model. Nothing leaves the computer: the tools are a clock and a calculator."""
import json, os, re, shutil, subprocess, sys, tempfile, time, urllib.request

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
D = os.path.join(REPO, "core/target/debug/demido")
REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
PORT = 7397
MODELS = os.environ.get("TRIAL_MODELS", "Qwen3-0.6B-Q8_0,granite-3.3-2b-instruct-Q4_K_M,Qwen3-1.7B-Q8_0,Qwen3-4B-Q4_K_M").split(",")
# A request, and what a right answer holds.
CASES = [
    ("What is 487 times 26?", r"12[,.\s]?662"),
    ("What is 15% of 2340?", r"\b351\b"),
    ("What is the square root of 7921?", r"\b89\b"),
    ("What is the capital of Australia?", r"Canberra"),
    ("How many legs does a spider have?", r"\b(8|eight)\b"),
    ("Which planet is the largest in our solar system?", r"Jupiter"),
    ("Spell the word 'necessary' backwards.", r"yrassecen"),
    ("If a train leaves at 14:20 and the trip takes 2 hours 55 minutes, when does it arrive?", r"17[:.]15"),
    ("What is the chemical symbol of gold?", r"\bAu\b"),
    ("Give me the past tense of 'swim'.", r"\bswam\b"),
]


def api(home, path):
    key = open(os.path.join(home, "key")).read().strip()
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/api/v1{path}", headers={"Authorization": f"Bearer {key}"})
    return json.load(urllib.request.urlopen(req, timeout=60))


def run(no_maker):
    home = tempfile.mkdtemp(prefix="demido-makers-")
    for link in ("runtimes", "models"):
        os.symlink(os.path.join(REAL, link), os.path.join(home, link))
    env = dict(os.environ, DEMIDO_HOME=home, DEMIDO_VAULT="file")
    if no_maker:
        env["DEMIDO_DEV_NO_MAKER_SAMPLING"] = "1"
    server = subprocess.Popen([D, "serve", "--listen", f"127.0.0.1:{PORT}"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(2.5)
    rows = {}
    try:
        for model in MODELS:
            right, took = 0, 0.0
            for text, want in CASES:
                started = time.time()
                subprocess.run([D, "ask", "--model", model, "--no-think", text], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=300)
                took += time.time() - started
                session = api(home, "/sessions")[0]["id"]
                answer = [m for m in api(home, f"/sessions/{session}")["messages"] if m["role"] == "assistant"][-1]
                right += bool(re.search(want, answer.get("content") or "", re.I))
            rows[model] = (right, took)
    finally:
        server.terminate()
        server.wait()
        for link in ("runtimes", "models"):
            os.unlink(os.path.join(home, link))
        shutil.rmtree(home, ignore_errors=True)
    return rows


if __name__ == "__main__":
    if not os.access(D, os.X_OK):
        sys.exit("Build first: cargo build --manifest-path core/Cargo.toml")
    with_maker, without = run(False), run(True)
    print(f"{'model':34} {'maker’s settings':22} without")
    for model in MODELS:
        (a, ta), (b, tb) = with_maker[model], without[model]
        print(f"{model:34} {a}/{len(CASES)} in {ta:5.0f} s        {b}/{len(CASES)} in {tb:5.0f} s")
