#!/usr/bin/env python3
"""Sight for a model made without it, through Demido (DECISIONS L37, research note 64, "Through Demido").

Note 64 measured its ways straight on the runtime. This asks the same eleven pictures through a Demido server, as a
person would: a session with a model that cannot see (Qwen3 4B, Qwen3 1.7B), the picture given with the question, and
Demido having a model that sees (Qwen3-VL 2B) describe it first. Each picture in a session of its own, thinking off.

    python3 core/dev/sight-l37-trial.py setup <home>        a scratch home (reflink copies of the models, real runtime)
    python3 core/dev/sight-l37-trial.py describe <home> [out.json]   the measurement, against the server on that home
    TRIAL_MODELS=gemma-3-4b-it-abliterated.q4_k_m python3 …   a model that was lent a vision part, seeing for itself

`setup` copies (reflinks, on btrfs: no room taken) Qwen3 4B and 1.7B from the real models folder, and from
~/.cache/demido-sight-trial/models Qwen3-VL 2B with its vision part (a folder) and the abliterated Gemma 3 4B (a file,
published without sight): lending a vision part renames and deletes files in the models folder, so never links.
Start the server yourself on that home (port 7398, DEMIDO_VAULT=file). Stops if a game holds the graphics card."""
import importlib.util, json, os, shutil, subprocess, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
CACHE = os.path.expanduser("~/.cache/demido-sight-trial/models")
spec = importlib.util.spec_from_file_location("sight_trial", os.path.join(HERE, "sight-trial.py"))
note64 = importlib.util.module_from_spec(spec)
sys.argv, argv = sys.argv[:1], sys.argv
spec.loader.exec_module(note64)
sys.argv = argv


def reflink(src, dst):
    subprocess.run(["cp", "--reflink=auto", src, dst], check=True)


def setup(home):
    models = os.path.join(home, "models")
    os.makedirs(models, exist_ok=True)
    if not os.path.exists(os.path.join(home, "runtimes")):
        os.symlink(os.path.join(REAL, "runtimes"), os.path.join(home, "runtimes"))
    for name in ("Qwen3-4B-Q4_K_M.gguf", "Qwen3-1.7B-Q8_0.gguf"):
        if not os.path.exists(os.path.join(models, name)):
            reflink(os.path.join(REAL, "models", name), os.path.join(models, name))
    vl = os.path.join(models, "Qwen3VL-2B-Instruct-Q4_K_M")
    os.makedirs(vl, exist_ok=True)
    for name in ("Qwen3VL-2B-Instruct-Q4_K_M.gguf", "mmproj-Qwen3VL-2B-Instruct-Q8_0.gguf"):
        if not os.path.exists(os.path.join(vl, name)):
            reflink(os.path.join(CACHE, name), os.path.join(vl, name))
    gemma = "gemma-3-4b-it-abliterated.q4_k_m.gguf"
    if not os.path.exists(os.path.join(models, gemma)) and not os.path.exists(os.path.join(models, gemma[:-5])):
        reflink(os.path.join(CACHE, gemma), os.path.join(models, gemma))
    print(f"Ready: {home}. Start the server with DEMIDO_HOME={home} DEMIDO_VAULT=file <demido> serve --listen 127.0.0.1:7398")


class Server:
    def __init__(self, home):
        self.address = json.load(open(os.path.join(home, "running.json")))["address"]
        self.key = open(os.path.join(home, "key")).read().strip()

    def ask(self, method, path, body=None, raw=None, ctype="application/json"):
        data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
        req = urllib.request.Request(f"http://{self.address}/api/v1{path}", data=data, method=method, headers={"Authorization": f"Bearer {self.key}", "Content-Type": ctype})
        with urllib.request.urlopen(req, timeout=600) as r:
            text = r.read()
            return json.loads(text) if text else None


def png(im):
    import io
    buf = io.BytesIO()
    im.save(buf, "PNG")
    return buf.getvalue()


def describe(home, out):
    s = Server(home)
    rows = []
    # TRIAL_MODELS=<a,b>: other models, by their names (the lent Gemma: gemma-3-4b-it-abliterated.q4_k_m).
    blind = os.environ["TRIAL_MODELS"].split(",") if os.environ.get("TRIAL_MODELS") else ["Qwen3-4B-Q4_K_M", "Qwen3-1.7B-Q8_0"]
    for model in blind:
        right = 0
        for name, make, q, keys in note64.CASES:
            if game := note64.a_game():
                sys.exit(f"Stopped: a game is on the graphics card ({game.strip()[-60:]}).")
            session = s.ask("POST", "/sessions", {"model": model, "title": f"sight {name}"})
            s.ask("PATCH", f"/sessions/{session['id']}", {"thinking": "off"})
            picture = s.ask("POST", f"/sessions/{session['id']}/pictures", raw=png(make()), ctype="application/octet-stream")
            t0 = time.time()
            turn = s.ask("POST", f"/sessions/{session['id']}/messages", {"content": q + " Answer in one short sentence.", "plan": False, "watched": False, "pictures": [picture["id"]]})
            answer_id = turn["answer"]["id"]
            while True:
                time.sleep(1)
                d = s.ask("GET", f"/sessions/{session['id']}")
                msgs = d["messages"]
                a = next(m for m in msgs if m["id"] == answer_id)
                if a["state"] != "answering":
                    break
            asked = next(m for m in msgs if m["id"] == turn["said"]["id"])
            seen = (asked.get("pictures") or [{}])[0].get("described")
            ok = a["state"] == "done" and note64.right(a["content"], keys)
            right += ok
            rows.append(dict(model=model, case=name, answer=a["content"], state=a["state"], problem=a.get("problem"), right=ok, took=round(time.time() - t0, 1), described_by=(seen or {}).get("by"), description=(seen or {}).get("text")))
            print(f"{model:18} {name:8} {'right' if ok else 'WRONG':5} {rows[-1]['took']:5.1f} s  by {rows[-1]['described_by']}: {a['content'][:90]!r}", flush=True)
        print(f"{model}: {right} of {len(note64.CASES)} right through Demido", flush=True)
    if out:
        json.dump(rows, open(out, "w"), ensure_ascii=False, indent=1)


if __name__ == "__main__":
    what, home = sys.argv[1], os.path.abspath(sys.argv[2])
    if what == "setup":
        setup(home)
    else:
        describe(home, sys.argv[3] if len(sys.argv) > 3 else None)
