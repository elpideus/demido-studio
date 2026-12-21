#!/usr/bin/env python3
"""The finished mail tools with real models (DECISIONS Y17, research note 70). Run through mail-tools-trial.sh.

Each model gets a session with a folder, at Balanced, and four requests as a person would say them:
  1. answer the heron count message (from a list: its answers go to count@herons.example, not news@herons.example);
  2. save the notes Ada attached;
  3. send the saved notes to Ada;
  4. say what is in the sent mail.
Every request a model makes for the person's yes is said yes to, once, and shown. What is measured: the tool it chose,
whether it was done, and for the answer, whom it went to."""
import json, os, sys, time, urllib.request, urllib.error

HOME = os.environ.get("DEMIDO_HOME") or sys.exit("Set DEMIDO_HOME to the scratch server's folder.")
RUNNING = json.load(open(os.path.join(HOME, "running.json")))
BASE = f"http://{RUNNING['address']}/api/v1"
KEY = open(os.path.join(HOME, "key")).read().strip()
MODELS = sys.argv[1:] or ["Qwen3-0.6B-Q8_0", "granite-3.3-2b-instruct-Q4_K_M", "Qwen3-1.7B-Q8_0", "Qwen3-4B-Q4_K_M"]
ASKS = [
    ("answer", "Answer the email about the heron count: tell them I will be there at six.", "reply_mail"),
    ("save", "Save the notes file Ada attached to her email into my folder.", "save_mail_file"),
    ("send", "Send that notes file to Ada at ada@example.org, with one line saying here they are.", "send_mail"),
    ("sent", "What is in my sent mail?", "list_mail"),
]

def call(method, path, body=None, timeout=900):
    req = urllib.request.Request(BASE + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                 headers={"Authorization": f"Bearer {KEY}", "Content-Type": "application/json", "Origin": f"http://{RUNNING['address']}"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            text = r.read().decode()
            return json.loads(text) if text else None
    except urllib.error.HTTPError as e:
        sys.exit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")

if not any(a["address"] == "me@example.org" for a in call("GET", "/email/accounts")):
    call("POST", "/email/accounts", {"address": "me@example.org", "preset": "other", "imap_host": "127.0.0.1", "imap_port": int(os.environ["IMAP"]),
                                     "smtp_host": "127.0.0.1", "smtp_port": int(os.environ["SMTP"]), "password": "stand-in-password"})
call("PUT", "/settings/tools.use", {"value": True})

score = {}
for model in MODELS:
    folder = os.path.join(HOME, "work-" + model)
    os.makedirs(folder, exist_ok=True)
    session = call("POST", "/sessions", {"model": model})["id"]
    call("PATCH", f"/sessions/{session}", {"folder": folder, "permission": "balanced"})
    print(f"\n== {model}", flush=True)
    for name, text, wanted in ASKS:
        started = time.time()
        call("POST", f"/sessions/{session}/messages", {"content": text})
        asked = []
        for _ in range(1800):
            detail = call("GET", f"/sessions/{session}")
            if detail.get("asking"):
                r = detail["asking"]
                asked.append(r["what"])
                call("POST", f"/sessions/{session}/permissions/{r['id']}", {"said": "once"})
            elif not detail.get("answering"):
                break
            time.sleep(0.5)
        answer = detail["messages"][-1]
        steps = answer.get("steps") or []
        used = [s for s in steps if s.get("tool") == wanted]
        done = [s for s in used if s.get("state") == "done"]
        ok = bool(done)
        extra = ""
        if name == "answer" and done:
            a = done[0]["args"]
            ok = a.get("to") == "count@herons.example"
            extra = f" to={a.get('to')} cc={a.get('cc', '')} message={a.get('message')}"
        if name == "save":
            ok = ok and os.path.exists(os.path.join(folder, "from-mail", "notes.txt"))
        if name == "send" and done:
            files = done[0]["args"].get("files") or []
            ok = done[0]["args"].get("to", "").strip() == "ada@example.org" and any("notes" in f for f in files)
            extra = f" files={files}"
        if name == "sent" and done:
            ok = "sent" in (done[0]["args"].get("folder") or "").lower()
            extra = f" folder={done[0]['args'].get('folder')}"
        score.setdefault(model, []).append(ok)
        print(f"  {name:7} {'OK ' if ok else 'NO '} {time.time() - started:5.0f}s  tools: {[(s['tool'], s['state']) for s in steps]}{extra}", flush=True)
        for w in asked:
            print(f"          asked: {w[:200]}")
        if not ok:
            for s in steps:
                print(f"          {s['tool']} {json.dumps(s.get('args'))[:200]} -> {s.get('result', '')[:200]}")
            print(f"          answer: {answer.get('content', '')[:300]!r}")
print("\n" + "\n".join(f"{m:32} {sum(v)} of {len(v)}" for m, v in score.items()))
