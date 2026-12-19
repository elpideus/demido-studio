"""Tools that update by themselves (DECISIONS C21), tried against a running scratch server. Started by
`TOOL_UPDATES=1 core/dev/tool-list-trial.sh`, which serves the list, word_count's versions and its latest.json.

    python3 -I tool-update-try.py <home> <port> <list url> <list key> <served word_count folder> <auditor model>

Installs word_count 0.1.0 from the list, turns "update by themselves" on, then announces one version after another
(by copying latest-<v>.json over latest.json) and waits for the server's own round to say what it did with it."""

import json
import shutil
import sys
import time
import urllib.request

home, port, list_url, list_key, served, auditor = sys.argv[1:]
key = open(f"{home}/key").read().strip()


def api(method, path, body=None, timeout=60):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(f"http://127.0.0.1:{port}/api/v1{path}", data=data, method=method,
                                 headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"})
    try:
        return json.loads(urllib.request.urlopen(req, timeout=timeout).read() or b"null")
    except urllib.error.HTTPError as e:
        raise SystemExit(f"{method} {path}: {e.code} {e.read().decode()[:400]}")


def last_seq():
    got = api("GET", "/events?limit=1")
    return got[-1]["seq"] if got else 0


def installed():
    return next((t["manifest"]["version"] for t in api("GET", "/tools/installed") if t["manifest"]["name"] == "word_count"), None)


def announce(version, at_most):
    """Announces `version` and waits for the round's verdict on it: ("updated" | "held", data, seconds)."""
    seq = last_seq()
    shutil.copy(f"{served}/latest-{version}.json", f"{served}/latest.json")
    start = time.time()
    while time.time() - start < at_most:
        for e in api("GET", f"/events?after={seq}&limit=200"):
            seq = e["seq"]
            if e["subject"] == "word_count" and e["kind"] in ("tool.updated", "tool.update_held"):
                return e["kind"].split(".")[1].replace("update_", ""), e["data"], round(time.time() - start, 1)
            if e["subject"] == "word_count" and e["kind"] == "tool.audited":
                print(f"    {e['data']['model']} looked at {e['data']['version']}: {e['data']['verdict']}")
        time.sleep(1)
    return "nothing", None, at_most


api("POST", "/tools/lists", {"url": list_url, "key": list_key})
api("POST", "/tools/listed/install", {"list": list_url, "name": "word_count", "agreed": True})
print(f"Installed from the list: word_count {installed()}")
api("PUT", "/settings/tools.auto_update", {"value": True})

cases = [
    ("0.2.0", "updated", "same key, asks nothing more"),
    ("0.3.0", "held", "asks for a site too"),
    ("audit", None, None),
    ("0.4.0", "held", "a model looks at it; its guidance steers"),
    ("0.5.0", "updated", "a model looks at it; ordinary"),
]
failed = 0
for version, want, what in cases:
    if version == "audit":
        api("PUT", "/settings/tools.audit", {"value": auditor})
        print(f"tools.audit set to {auditor}")
        continue
    got, data, took = announce(version, 600)
    ok = got == want
    failed += not ok
    print(f"{'ok ' if ok else 'BAD'} {version} ({what}): {got} after {took} s, installed now {installed()}; {json.dumps(data)}")
    # A held update is not held again at the next round (nor looked at again by the model).
    if got == "held":
        seq = last_seq()
        time.sleep(40)
        again = [e for e in api("GET", f"/events?after={seq}&limit=200") if e["subject"] == "word_count" and e["kind"].startswith("tool.")]
        failed += bool(again)
        print(f"{'ok ' if not again else 'BAD'} {version} at the next rounds: {len(again)} more events")
print("All as expected." if not failed else f"{failed} not as expected.")
sys.exit(1 if failed else 0)
