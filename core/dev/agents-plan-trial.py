#!/usr/bin/env python3
"""Copying work on a fresh context, on real plans (DECISIONS O14, O17; research note 56).

Note 21 measured short tasks given alone or at the end of a conversation. This tries what Demido now does in a real
turn: a session talks about something else first (a week in Lisbon), then a request with a plan whose first task is
copying work with an answer that can be checked. The plan waits for the yes, and is answered with fixed steps, so
every model and every way does the same tasks. Each model does the five plans twice, with `agents.freshContext` off
and on, and the first task's result is checked; what the model called each first task (copying or thinking) is
counted too, since only copying work is done fresh.

Runs against a Demido server (a scratch one: DEMIDO_HOME, port from its running.json), with the models named in
TRIAL_MODELS (comma-separated; default Qwen3-1.7B-Q8_0,Qwen3-4B-Q4_K_M), the ways in TRIAL_FRESH (default off,on).

    DEMIDO_HOME=… python3 core/dev/agents-plan-trial.py"""
import json, os, re, sys, time, urllib.request, urllib.error

HOME = os.environ.get("DEMIDO_HOME") or sys.exit("Set DEMIDO_HOME to the scratch server's folder.")
RUNNING = json.load(open(os.path.join(HOME, "running.json")))
BASE = f"http://{RUNNING['address']}/api/v1"
KEY = open(os.path.join(HOME, "key")).read().strip()
MODELS = os.environ.get("TRIAL_MODELS", "Qwen3-1.7B-Q8_0,Qwen3-4B-Q4_K_M").split(",")
WAYS = [way == "on" for way in os.environ.get("TRIAL_FRESH", "off,on").split(",")]

def call(method, path, body=None, timeout=600):
    req = urllib.request.Request(BASE + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                 headers={"Authorization": f"Bearer {KEY}", "Content-Type": "application/json", "Origin": f"http://{RUNNING['address']}"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            text = r.read().decode()
            return json.loads(text) if text else None
    except urllib.error.HTTPError as e:
        sys.exit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")

def lines_are(*want):
    return lambda out: [l.strip(" -*•\t") for l in out.strip().splitlines() if l.strip()] == list(want)
def number_is(n):
    return lambda out: re.search(rf"(?<![\d.]){re.escape(str(n))}(?![\d.])", out.replace(",", "")) is not None
def one_of(*any):
    return lambda out: out.strip().rstrip(".") in any

CONVERSATION = ["I'm planning a week in Lisbon in March. What should I see first?", "Any food I shouldn't miss, and where?"]
PLANS = [
    ("Tidy these for me: fruits: pear, apple, mango, banana, cherry; amounts: 12.50, 7.25, 30.00, 0.75.",
     ["Sort the fruits alphabetically, one a line, nothing else", "Add up the amounts and give the total only", "Write one sentence about what was done"],
     lines_are("apple", "banana", "cherry", "mango", "pear")),
    ("Here's a log:\nINFO start\nERROR disk\nWARN slow\nERROR net\nINFO done\nERROR disk\nTell me how bad it is.",
     ["Count the ERROR lines, reply with the number only", "Say whether the system looks healthy"], number_is(3)),
    ("Dates from my notes: 21/11/2026, 03/01/2027, 15/08/2026. Put them in my calendar format and tell me which is soonest.",
     ["Rewrite each date as YYYY-MM-DD, one a line, nothing else", "Say which date is soonest"], lines_are("2026-11-21", "2027-01-03", "2026-08-15")),
    ("Names for the invite: Ana\nBo\nCleo\nDev. Make them one line and draft a greeting.",
     ["Write the names on one line, separated by commas, nothing else", "Write a one-line greeting to them"], one_of("Ana, Bo, Cleo, Dev", "Ana,Bo,Cleo,Dev")),
    ("Clean this list, keeping the order: red, blue, red, green, blue. Then tell me how many colours are left.",
     ["Remove the duplicates and keep the order, one a line, nothing else", "Say how many colours are left"], lines_are("red", "blue", "green")),
]

def refused(session, detail):
    """A tool that changes something waits for a yes (write_note, say, for "write one sentence"). Nobody watches the
    trial, so every such question is answered no and the model carries on without it."""
    asking = detail.get("asking")
    if asking:
        call("POST", f"/sessions/{session}/permissions/{asking['id']}", {"said": "no"})
    return detail

def answered(session, before):
    for _ in range(1200):
        detail = refused(session, call("GET", f"/sessions/{session}"))
        if detail.get("plan"):
            return detail
        if not detail.get("answering") and len(detail["messages"]) > before:
            return detail
        time.sleep(0.25)
    sys.exit("no answer within five minutes")

def turn(session, content, plan=False, steps=None):
    before = len(call("GET", f"/sessions/{session}")["messages"])
    call("POST", f"/sessions/{session}/messages", {"content": content, "plan": plan, "watched": plan})
    detail = answered(session, before + 1)
    if plan:
        call("POST", f"/sessions/{session}/plan", {"steps": steps})
        detail = answered_done(session)
    return detail

def answered_done(session):
    for _ in range(2400):
        detail = refused(session, call("GET", f"/sessions/{session}"))
        if not detail.get("answering") and not detail.get("plan"):
            return detail
        time.sleep(0.25)
    sys.exit("the plan did not end within ten minutes")

print(f"{'model':22} {'fresh':6} {'first task right':>17} {'called copying':>15}")
for model in MODELS:
    for fresh in WAYS:
        call("PUT", "/settings/agents.freshContext", {"value": fresh})
        session = call("POST", "/sessions", {"model": model, "title": f"agents trial {fresh}"})["id"]
        for said in CONVERSATION:
            turn(session, said)
        right = copying = 0
        wrong = []
        for request, steps, check in PLANS:
            detail = turn(session, request, plan=True, steps=steps)
            answer_id = detail["messages"][-1]["id"]
            first = next(t for t in detail.get("tasks", []) if t["message_id"] == answer_id and t["parent_id"] is None and t["position"] == 1)
            ok = check(first.get("result") or "")
            right += ok
            copying += first.get("kind") == "copying"
            if not ok:
                wrong.append((steps[0][:30], (first.get("result") or "")[:60].replace("\n", " | "), first.get("kind"), first.get("fresh")))
        print(f"{model:22} {str(fresh):6} {right:>9} of {len(PLANS)} {copying:>9} of {len(PLANS)}", flush=True)
        for w in wrong:
            print("    wrong:", w)
        call("DELETE", f"/sessions/{session}")
