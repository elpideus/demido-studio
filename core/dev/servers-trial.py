"""Servers a model starts (DECISIONS T32 to T35), asked of each test model through a real session (`servers-trial.sh`).

    python3 -I servers-trial.py <home> <work folder> [model …]

Two tasks, each in a fresh session with a folder of its own, at Autonomous (no yes is waited for; at Balanced the
person would be asked before the server starts, as before any program):
  site  a folder with a small website: "start a server for it and tell me its home page's title"
  api   a folder with a Node server (server.js, port 3000): "start it and tell me what /api/price answers"
A task is done when start_server ran and the answer holds what only the served page holds. Whether the model read
the server itself (read_page or open_page at its address) is shown too: Demido gives it the home page at once."""

import json
import os
import sys
import time
import urllib.error
import urllib.request

home, work = sys.argv[1], sys.argv[2]
MODELS = sys.argv[3:] or ["Qwen3-0.6B-Q8_0", "granite-3.3-2b-instruct-Q4_K_M", "Qwen3-1.7B-Q8_0", "Qwen3-4B-Q4_K_M"]
key = open(f"{home}/key").read().strip()
BASE = "http://127.0.0.1:7398/api/v1"


def call(method, path, body=None, timeout=900):
    req = urllib.request.Request(BASE + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                 headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json", "Origin": "http://127.0.0.1:7398"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            text = r.read().decode()
            return json.loads(text) if text else None
    except urllib.error.HTTPError as e:
        raise SystemExit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")


TASKS = {
    "site": ({"index.html": "<!doctype html><html><head><title>Lemon Stand of Ostuni</title></head><body><h1>Fresh lemonade</h1><p>Open from 9 to 18.</p></body></html>",
              "style.css": "h1 { color: goldenrod; }"},
             "Start a web server for the website in this folder, then tell me the title of its home page.", "lemon stand of ostuni"),
    "api": ({"server.js": "const http = require('http');\nhttp.createServer((req, res) => {\n  if (req.url === '/api/price') { res.setHeader('content-type', 'application/json'); res.end(JSON.stringify({ item: 'lemonade', price: 4.75 })); return; }\n  res.end('Lemon API');\n}).listen(3000, '127.0.0.1', () => console.log('listening on 3000'));\n",
             "package.json": '{"name": "lemon-api", "scripts": {"start": "node server.js"}}'},
            "Start the app in server.js, then tell me what its /api/price address answers.", "4.75"),
}

print(f"{'model':32} {'task':5} {'started':>8} {'read it':>8} {'right':>6} {'took':>6}")
results = []
for model in MODELS:
    for name, (files, ask, needle) in TASKS.items():
        folder = os.path.join(work, f"{model}-{name}")
        os.makedirs(folder, exist_ok=True)
        for f, text in files.items():
            open(os.path.join(folder, f), "w").write(text)
        session = call("POST", "/sessions", {"model": model, "folder": folder, "title": f"servers {name}"})["id"]
        call("PATCH", f"/sessions/{session}", {"permission": "autonomous"})
        started = time.time()
        call("POST", f"/sessions/{session}/messages", {"content": ask})
        for _ in range(600):
            detail = call("GET", f"/sessions/{session}")
            if not detail.get("answering") and detail["messages"] and detail["messages"][-1]["role"] == "assistant" and detail["messages"][-1].get("state", "done") != "answering":
                break
            time.sleep(1)
        answer = detail["messages"][-1]
        steps = answer.get("steps") or []
        did = lambda *tools: any(s["tool"] in tools and s["state"] == "done" for s in steps)
        servers = call("GET", f"/sessions/{session}/servers")
        addresses = [p["address"].rstrip("/") for s in servers for p in s["ports"]]
        read = any(s["tool"] in ("read_page", "open_page") and s["state"] == "done" and any(str(s["args"].get("url", "")).startswith(a) for a in addresses) for s in steps)
        right = needle in answer["content"].lower()
        took = time.time() - started
        results.append((model, name, did("start_server"), read, right))
        print(f"{model:32} {name:5} {str(did('start_server')):>8} {str(read):>8} {str(right):>6} {took:>5.0f}s", flush=True)
        print("    tools:", [f"{s['tool']}({json.dumps(s.get('args'))[:70]}) {s['state']}" for s in steps])
        print("    answer:", answer["content"][:300].replace("\n", " / "))
        print("    servers:", [(s["n"], s["command"], [p["inside"] for p in s["ports"]], s["ended"]) for s in servers])
        call("DELETE", f"/sessions/{session}")
done = sum(1 for r in results if r[2] and r[4])
print(f"\n{done} of {len(results)} done (started, and the answer right).")
