#!/usr/bin/env python3
"""The words each model is asked in (DECISIONS L30; LATER 1; research note 13): Demido's own trial of a model's use of
tools, run on the models on this computer, and its table printed. For each model: right decisions of 26, in each
wording of the question before a tool, and right of 12 in each wording of the question after a tool's result (whether
a second tool is needed: "two tools in a row"). The trial is the one the window runs (`POST /models/<id>/trial`).

    python3 -I core/dev/wording-trial.py            (TRIAL_MODELS=Qwen3-4B-Q4_K_M,... to choose)

A model another program serves on this computer with llama.cpp's server (a debug build of Demido only):
    TRIAL_AT=http://127.0.0.1:8080 TRIAL_MODELS=<its alias> python3 -I core/dev/wording-trial.py
Nothing is kept for it in Demido; the scores are read from Demido's log.

Runs on a scratch data folder that shares the real runtime and models, read only. Uses the graphics card for a
minute or two a model. Nothing leaves the computer: the tools are a clock and a calculator, and nothing is searched."""
import json, os, shutil, subprocess, sys, tempfile, time, urllib.request

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
D = os.path.join(REPO, "core/target/debug/demido")
REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
PORT = 7398
MODELS = os.environ.get("TRIAL_MODELS", "Qwen3-0.6B-Q8_0,granite-3.3-2b-instruct-Q4_K_M,Qwen3-1.7B-Q8_0,Qwen3-4B-Q4_K_M").split(",")


AT = os.environ.get("TRIAL_AT")


def api(home, method, path, body=None):
    key = open(os.path.join(home, "key")).read().strip()
    data = json.dumps(body).encode() if body is not None else None
    headers = {"Authorization": f"Bearer {key}", **({"Content-Type": "application/json"} if data else {})}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/api/v1{path}", data=data, method=method, headers=headers)
    with urllib.request.urlopen(req, timeout=60) as r:
        body = r.read()
        return json.loads(body) if body else None


def main():
    if not os.access(D, os.X_OK):
        sys.exit("Build first: cargo build --manifest-path core/Cargo.toml")
    home = tempfile.mkdtemp(prefix="demido-wording-")
    for link in ("runtimes", "models"):
        os.symlink(os.path.join(REAL, link), os.path.join(home, link))
    env = dict(os.environ, DEMIDO_HOME=home, DEMIDO_VAULT="file")
    server = subprocess.Popen([D, "serve", "--listen", f"127.0.0.1:{PORT}"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(2.5)
    try:
        print(f"{'model':34} {'before a tool, of 26':40} {'after a result, of 12':40} chosen")
        for model in MODELS:
            api(home, "POST", f"/models/{model}/trial", {"at": AT} if AT else None)
            while model in (api(home, "GET", "/models/trials") or []):
                time.sleep(2)
            if AT:
                told = [e for e in api(home, "GET", "/events?after=0&limit=1000") if e["kind"] == "model.tried" and e.get("subject") == model]
                t = told[-1]["data"] if told else None
            else:
                m = next((x for x in api(home, "GET", "/models")["models"] if x["id"] == model), None)
                t = m and m.get("tried")
            if not t:
                print(f"{model:34} (not tried: see the server's log)")
                continue
            asks = "  ".join(f"{k} {v[0]}" for k, v in t["asks"].items())
            nexts = "  ".join(f"{k} {v[0]}" for k, v in t["asks_next"].items())
            print(f"{model:34} {asks:40} {nexts:40} {t['ask']}/{t['ask_next']}  ({t['took_ms'] // 1000} s)", flush=True)
            if not AT:
                api(home, "POST", f"/models/{model}/unload")
    finally:
        server.terminate()
        server.wait()
        for link in ("runtimes", "models"):
            os.unlink(os.path.join(home, link))
        shutil.rmtree(home, ignore_errors=True)


if __name__ == "__main__":
    main()
