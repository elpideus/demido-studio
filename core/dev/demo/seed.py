#!/usr/bin/env python3
"""Fills the demo's home (README.md). up.sh runs it in three steps, each with DEMIDO_HOME and the server's address:

    seed.py api  SET     the server is running: everything its own API can make
    seed.py rows SET     the server is stopped: what the API cannot make (old dates, chats, run history, files)
    seed.py live SET     the server is running again: what only a running server has (a question waiting, ...)

SET is `some`, `full` or `awkward`. Rows go through the tables the core itself uses; a table or column that is
not there stops the script and says which one.
"""
import base64
import difflib
import hashlib
import html
import http.cookiejar
import imaplib
import itertools
import json
import os
import random
import secrets
import sqlite3
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from email.message import EmailMessage
from email.utils import formatdate
from pathlib import Path

import content as c

STEP, SET = sys.argv[1], sys.argv[2]
HOME = Path(os.environ["DEMIDO_HOME"])
WORK = Path(os.environ["DEMO_WORK"])
BASE = os.environ["DEMO_URL"]
DEMIDO = os.environ["DEMO_PROGRAM"]
AWKWARD, SOME = SET == "awkward", SET == "some"
MADE = WORK / "made.json"
NOW = int(time.time() * 1000)
MINUTE, HOUR, DAY = 60_000, 3_600_000, 86_400_000
R = random.Random(20260929)


def few(full, some=3):
    """How many of a thing this set holds."""
    return some if SOME else full


def odd(normal, i):
    """The normal name, or in the awkward set, every so often, one that breaks a layout."""
    return c.AWKWARD[(i // 2) % len(c.AWKWARD)] if AWKWARD and i % 2 == 0 else normal


def ago(days=0, hours=0, minutes=0):
    return NOW - int(days * DAY + hours * HOUR + minutes * MINUTE)


def new_id():
    return str(uuid.UUID(int=R.getrandbits(128), version=4))


def put(path, data):
    """Writes a file under the demo's own folder, and nowhere else."""
    path = Path(path).resolve()
    if not path.is_relative_to(WORK.resolve()):
        sys.exit(f"seed.py: {path} is outside the demo's folder {WORK}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data) if isinstance(data, bytes) else path.write_text(data, encoding="utf-8")
    return path


def made(**more):
    kept = json.loads(MADE.read_text()) if MADE.exists() else {}
    if more:
        kept.update(more)
        MADE.write_text(json.dumps(kept, indent=1))
    return kept


# ---------------------------------------------------------------- the API

class Api:
    """The server's own API, signed in as `demido open` does it, never through a proxy."""

    def __init__(self):
        jar = http.cookiejar.CookieJar()
        self.web = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(jar))
        link = subprocess.run([DEMIDO, "open", "--print"], capture_output=True, text=True, check=True).stdout.split("\n")[0].strip()
        if not link.startswith(BASE):
            sys.exit(f"seed.py: `demido open` gave {link!r}, not an address of {BASE}")
        self.web.open(link, timeout=20).read()
        self.refused = []

    def __call__(self, method, path, body=None, kind="application/json", must=True):
        data = body if isinstance(body, bytes) else None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(f"{BASE}/api/v1{path}", data=data, method=method, headers={"origin": BASE})
        if data is not None:
            request.add_header("content-type", kind)
        try:
            with self.web.open(request, timeout=60) as answer:
                got = answer.read()
        except urllib.error.HTTPError as e:
            why = f"{method} {path}: {e.code} {e.read()[:300].decode(errors='replace')}"
            if must:
                sys.exit(f"seed.py: {why}")
            self.refused.append(why)
            print(f"  not made: {why}")
            return None
        return json.loads(got) if got[:1] in (b"{", b"[") else got

    def until(self, what, test, seconds=25):
        end = time.time() + seconds
        while time.time() < end:
            got = test()
            if got:
                return got
            time.sleep(0.3)
        sys.exit(f"seed.py: waited {seconds} s for {what}")


# ---------------------------------------------------------------- the database

class Db:
    def __init__(self):
        path = HOME / "demido.db"
        if not path.is_file():
            sys.exit(f"seed.py: there is no database at {path}")
        self.c = sqlite3.connect(path, timeout=20)
        self.c.execute("PRAGMA foreign_keys = ON")
        self.version = self.c.execute("PRAGMA user_version").fetchone()[0]
        self.known = {}

    def need(self, table, columns):
        if table not in self.known:
            self.known[table] = {r[1] for r in self.c.execute(f"PRAGMA table_info({table})")}
        missing = [x for x in columns if x not in self.known[table]]
        if not self.known[table] or missing:
            what = f"column {missing[0]} in table {table}" if self.known[table] else f"table {table}"
            sys.exit(f"seed.py: this demido's database (version {self.version}) has no {what}. core/dev/demo/seed.py needs to be brought up to date.")

    def add(self, table, **row):
        self.need(table, row)
        row = {k: json.dumps(v, ensure_ascii=False) if isinstance(v, (dict, list)) else v for k, v in row.items()}
        self.c.execute(f"INSERT OR REPLACE INTO {table} ({', '.join(row)}) VALUES ({', '.join('?' * len(row))})", list(row.values()))

    def change(self, table, where, **row):
        self.need(table, [*where, *row])
        row = {k: json.dumps(v, ensure_ascii=False) if isinstance(v, (dict, list)) else v for k, v in row.items()}
        self.c.execute(f"UPDATE {table} SET {', '.join(k + ' = ?' for k in row)} WHERE {' AND '.join(k + ' = ?' for k in where)}", [*row.values(), *where.values()])

    def done(self):
        self.c.commit()
        self.c.close()


# ================================================================ step 1: the API

PROVIDERS = [("anthropic", "claude-sonnet-5-5"), ("anthropic", "claude-opus-5-5"), ("anthropic", "claude-haiku-5-5"),
             ("openrouter", "meta-llama/llama-3.3-70b-instruct:free"), ("openrouter", "qwen/qwen3-235b-a22b"), ("gemini", "gemini-3.8-flash")]


def api_providers(api):
    accounts = {}
    for provider, labels in (("anthropic", ["Personal", "Work"]), ("openrouter", ["Personal"]), ("gemini", ["Personal"])):
        for i, label in enumerate(labels[: 1 if SOME else 2]):
            got = api("POST", f"/providers/{provider}/accounts", {"key": f"demo-not-a-real-key-{provider}-{i}", "label": odd(label, i)}, must=False)
            if got:
                accounts.setdefault(provider, got.get("id"))
    for provider, model in PROVIDERS[: few(6, 3)]:
        api("GET", f"/providers/{provider}/models?fresh=true", must=False)
        api("PUT", f"/providers/{provider}/chosen", {"model": model, "chosen": True}, must=False)
    api("PUT", "/providers/anthropic/limit", {"usd": 40}, must=False)
    api("PUT", "/providers/openrouter/limit", {"usd": 9_999_999 if AWKWARD else 10}, must=False)
    made(providers=accounts)


CHARACTERS = [
    ("Gardener", "Knows the allotment's soil, and says when to sow.", "You are a patient gardener. Answer in short steps."),
    ("Italian tutor", "Corrects gently, one mistake at a time.", "Rispondi in italiano semplice, poi spiega in inglese."),
    ("Proofreader", "Commas, clarity and nothing else.", "Point out errors; never rewrite the voice."),
    ("Trip planner", "Trains before planes.", "Prefer trains and ferries. Always give times."),
    ("Rubber duck", "Asks the question you skipped.", "Ask one question at a time."),
    ("Archivist 資料係", "Files everything twice.", "Tag and summarise what you are given."),
]


def api_characters(api):
    for i, (name, about, instructions) in enumerate(CHARACTERS[: few(6, 2)]):
        got = api("POST", "/characters", {"name": odd(name, i)[:60], "about": about if not AWKWARD else about * (1 + 6 * (i % 2)), "instructions": instructions,
                                           "model": "anthropic/claude-haiku-5-5" if i % 2 else None, "temperature": 0.4 + i / 10}, must=False)
        if got and not (AWKWARD and i % 3 == 0):
            api("PUT", f"/characters/{got['id']}/picture", c.face(i), kind="image/png", must=False)


SKILLS = [
    ("weekly-review", "Write the Friday review from the week's notes."),
    ("seed-calendar", "Say what to sow this month in a cool climate."),
    ("tidy-receipts", "Turn a pile of receipts into a table by month."),
]


def app_page(title, body):
    title = html.escape(title)
    return f"<!doctype html><meta charset=utf-8><title>{title}</title><style>body{{font:16px system-ui;margin:24px}}button{{font:inherit;padding:8px 14px}}</style><h1>{title}</h1>{body}"


APPS = [
    ("Watering timer", "timer", "Counts down while the hose runs.", "<p id=t>05:00</p><button onclick=\"let s=300;setInterval(()=>{s--;t.textContent=String(s/60|0).padStart(2,'0')+':'+String(s%60).padStart(2,'0')},1000)\">Start</button>"),
    ("Tally", "calculator", "Counts heads at the gate.", "<p><button onclick=\"n.textContent=+n.textContent+1\">Add one</button> <b id=n>0</b></p>"),
    ("Recipe scaler", "coffee", "Makes a recipe for more people.", "<label>People <input type=number value=4 oninput=\"o.textContent=(this.value*75)+' g of rice'\"></label><p id=o>300 g of rice</p>"),
    ("Habit leaf", "leaf", "One leaf for each day kept.", "<p>🍃🍃🍃🍃🍃</p>"),
]


def api_apps(api):
    for i, (name, icon, about, body) in enumerate(APPS[: few(4, 2)]):
        name = odd(name, i)[:40]
        app = {"format": "demido-app/1", "name": name, "description": about, "icon": icon, "asks": ["storage"], "sites": [], "page": app_page(name, body)}
        api("POST", "/apps", {"app": app, "granted": ["storage"]}, must=False)
    for name, about in SKILLS[: few(3, 2)]:
        api("POST", "/tools/skills", {"text": f"---\nname: {name}\ndescription: {about}\n---\n\n# {name}\n\n{about}\n\n1. Read what there is.\n2. Keep it short.\n"}, must=False)
    for i, name in enumerate(["Everyday", "Shop sign-ins", "Allotment society"][: few(3, 1)]):
        api("POST", "/browser/profiles", {"name": odd(name, i * 2)[:40]}, must=False)


def api_places(api):
    folder, vault = WORK / "files", WORK / "vault"
    folder.mkdir(exist_ok=True)
    vault.mkdir(exist_ok=True)
    api("POST", "/places", {"path": str(folder), "name": odd("Allotment files", 0), "kind": "folder"}, must=False)
    api("POST", "/places", {"path": str(vault), "name": "Notebook", "kind": "vault"}, must=False)
    if not SOME:
        empty = WORK / "empty-folder"
        empty.mkdir(exist_ok=True)
        api("POST", "/places", {"path": str(empty), "name": odd("Nothing here yet", 2), "kind": "folder"}, must=False)


# -------------------------------------------------- mail

SUBJECTS = [
    "Saturday's work party", "Minutes of the March meeting", "Your library books are due", "Re: the fence by the pond",
    "Choir rehearsal moved to Thursday", "Photos from the harvest supper", "Invoice for the shared shed", "Ferry timetable changes",
    "Seed order: last call", "Two tickets for the planetarium", "Draft agenda, comments welcome", "Repair café needs volunteers",
    "Lost: one green wellington", "Your bicycle is ready", "Recipe for the lemon cake", "Water rota for August",
    "Приглашение на праздник урожая", "週末の作業について", "اجتماع الحي يوم الخميس", "Πρόσκληση για το σάββατο",
    "การประชุมอาสาสมัครวันเสาร์", "התנדבות בגינה", "Überweisung für die Werkstatt", "Żółta róża: zamówienie",
]
MAIL_BODIES = [
    "Hello,\n\nA quick note to say the {topic} is sorted. I will bring what we talked about and leave the key in the usual place.\n\nWarmly,\n{who}\n",
    "Hi all,\n\nThree things:\n\n1. The gate code changes on Monday.\n2. Bring a mug.\n3. The soup rota is on the shed door.\n\n{who}\n",
    "Dear neighbour,\n\n{long}\n\nWith thanks,\n{who}\n",
    "> Did you get the parcel?\n\nYes, it came this morning. About {topic}: let us talk on Friday.\n\n{who}\n",
]


def address_of(name, n):
    return f"{name} <person{n}@example.org>"


def mail(n, when, subject, sender, to, body, html=None, files=(), reply=None, message_id=None, cc=None, more=None):
    m = EmailMessage()
    for name, value in (more or {}).items():
        m[name] = value
    m["From"], m["To"], m["Date"] = sender, to, formatdate(when / 1000, localtime=False)
    if cc:
        m["Cc"] = cc
    if subject is not None:
        m["Subject"] = subject
    m["Message-ID"] = message_id or f"<demo-{n}@example.org>"
    if reply:
        m["In-Reply-To"] = m["References"] = reply
    m.set_content(body)
    if html:
        m.add_alternative(html, subtype="html")
    for name, kind, data in files:
        major, minor = kind.split("/")
        m.add_attachment(data, maintype=major, subtype=minor, filename=name)
    return m.as_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")


NEWSLETTER = """<html><body style="margin:0;background:#f4efe6;font-family:Georgia,serif;color:#2c2a26">
<table width="100%" cellpadding="0" cellspacing="0"><tr><td align="center">
<table width="600" style="background:#fff" cellpadding="24">
<tr><td style="background:#2f5d46;color:#fff;font-size:28px">The Slow Gardener &middot; No. {n}</td></tr>
<tr><td><img src="https://pictures.example.net/frost-{n}.jpg" width="552" height="180" alt="Frost on a cabbage"><img src="https://count.example.net/open?who=me&amp;n={n}" width="1" height="1" alt="">
<h2>{title}</h2><p>{long}</p>
<table width="100%" cellpadding="6" style="border-collapse:collapse" border="1"><tr><th>Sow</th><th>Plant out</th><th>Pick</th></tr>
<tr><td>Broad beans</td><td>Leeks</td><td>Chard</td></tr><tr><td>Sweet peas</td><td>Garlic</td><td>Kale</td></tr></table>
<p><a href="https://example.org/slow-gardener/{n}" style="background:#c8553d;color:#fff;padding:12px 20px;text-decoration:none">Read the rest</a></p></td></tr>
<tr><td style="font-size:12px;color:#888">You get this because you asked at the spring fair. <a href="https://news.example.net/leave">Leave the list</a>, or write to us at <a href="https://elsewhere.example.com/go">example.org/contact</a></td></tr>
</table></td></tr></table></body></html>"""


def fill_mailbox(port, folders, me):
    """Puts mail into a mail stand-in, the oldest first, in place of the three messages it starts with."""
    box = imaplib.IMAP4("127.0.0.1", port)
    box.login("me@example.org", "stand-in-password")
    # Numbers, never `1:*`: a stand-in that writes a range out would make four thousand million of them.
    there = int(box.select("INBOX")[1][0])
    if there:
        box.store(f"1:{there}", "+FLAGS.SILENT", "(\\Deleted)")
        box.expunge()
    n = 0
    for folder, count in folders.items():
        started = None
        for i in range(count):
            n += 1
            days = (count - i) * (260 / max(count, 1)) if i < count - 8 else (count - i) * 0.21
            when = ago(days=days, minutes=R.randrange(600))
            who = c.PEOPLE[(n * 7) % len(c.PEOPLE)]
            subject = SUBJECTS[(n * 5) % len(SUBJECTS)]
            topic = subject.lower()
            body = MAIL_BODIES[n % len(MAIL_BODIES)].format(topic=topic, who=who.split()[0], long=c.LONG_LINE)
            sender, to, cc, html, files, reply, mid, more = address_of(who, n % 40), me, None, None, [], None, None, None
            if folder == "Sent":
                sender, to = me, address_of(who, n % 40)
            news = n % 9 == 0 and folder != "Sent"
            if n % 7 == 0:
                files = [("work-party.pdf", "application/pdf", c.pdf("Work party", ["Gate at nine.", "Bring gloves.", "Soup at half past twelve."]))]
                if n % 14 == 0:
                    files.append(("plot-plan.png", "image/png", c.scene(640, 420, n)))
                    files.append(("seed-order.csv", "text/csv", b"seed,packets\nbroad bean,3\nleek,2\n"))
            if n % 23 == 0:
                subject = "A very long subject that goes on to explain the whole matter before the message is even opened, including the date, the place, who is bringing what and why it matters"
            if n % 31 == 0:
                subject = None
            if started and i % 6 in (1, 2):
                reply, subject = started[0], "Re: " + (started[1] or "")
            if i % 6 == 0:
                started = (f"<demo-{n}@example.org>", subject)
            if news:
                sender, subject, reply = "The Slow Gardener <news@example.net>", f"The Slow Gardener, No. {n}: frost, and what to do", None
                body = f"THE SLOW GARDENER, NO. {n}\n\nBefore the frost\n\n{c.LONG_LINE}\n\nSow: broad beans, sweet peas\nPlant out: leeks, garlic\nPick: chard, kale\n\nRead the rest: https://example.org/slow-gardener/{n}\n\nYou get this because you asked at the spring fair.\n"
                html = NEWSLETTER.format(n=n, title="Before the frost", long=c.LONG_LINE)
                more = {"List-Unsubscribe": "<https://news.example.net/leave>, <mailto:leave@example.net?subject=leave>"}
            if AWKWARD and i % 3 == 0:
                subject = c.AWKWARD[i % len(c.AWKWARD)]
                sender = f'"{c.AWKWARD[(i + 1) % len(c.AWKWARD)].replace(chr(34), "")}" <odd{i}@example.org>'
            if AWKWARD and i % 11 == 0:
                body = c.LONG_NOSPACE * 6 + "\n"
                files = [(c.LONG_NOSPACE + ".png", "image/png", c.scene(2400, 90, i))]
            if i == count - 3 and folder == "INBOX":
                to, cc = ", ".join(address_of(p, k) for k, p in enumerate(c.PEOPLE[:14])), ", ".join(address_of(p, k) for k, p in enumerate(c.PEOPLE[14:22]))
            flags = "" if folder == "INBOX" and i >= count - few(7, 1) else "(\\Seen \\Answered)" if folder == "INBOX" and i % 8 == 3 else "(\\Seen $Forwarded)" if folder == "INBOX" and i % 19 == 4 else "(\\Seen)"
            got, _ = box.append(folder, flags or None, imaplib.Time2Internaldate(when / 1000), mail(n, when, subject, sender, to, body, html, files, reply, mid, cc, more))
            if got != "OK":
                sys.exit(f"seed.py: the mail stand-in would not take a message into {folder}")
    box.select("INBOX")
    box.store("2,5,9", "+FLAGS.SILENT", "(\\Flagged)")
    box.logout()


def api_mail(api):
    ports = json.loads((WORK / "mail-ports.json").read_text())
    books = [("sam.okoye@example.org", "Home", few({"INBOX": 190, "Sent": 45, "Archive": 30, "Trash": 8}, {"INBOX": 3, "Sent": 2})),
             ("volunteers@example.net", "Allotment society", few({"INBOX": 34, "Sent": 8, "Archive": 6}, {"INBOX": 2}))]
    for (address, label, folders), (imap, smtp) in zip(books, ports):
        fill_mailbox(imap, folders, address)
        got = api("POST", "/email/accounts", {"address": address, "label": odd(label, 0 if AWKWARD else 1), "preset": "other", "imap_host": "127.0.0.1", "imap_port": imap,
                                              "smtp_host": "127.0.0.1", "smtp_port": smtp, "username": "me@example.org", "password": "stand-in-password"})
        api("GET", f"/email/accounts/{got['id']}/folders", must=False)
        for folder in folders:
            api("GET", f"/email/accounts/{got['id']}/messages?folder={folder}&fresh=true", must=False)
        # A few are opened, so that their text and files are kept and searchable.
        listed = api("GET", f"/email/accounts/{got['id']}/messages?folder=INBOX", must=False) or []
        for m in (listed if isinstance(listed, list) else listed.get("messages", []))[:12]:
            if m.get("seen"):
                api("GET", f"/email/accounts/{got['id']}/messages/{m['uid']}?folder=INBOX", must=False)
        if label == "Home":
            for to, subject, text in [("Priya Nair <person3@example.org>", "About Saturday", "Hello Priya,\n\nI can do the morning but not the"),
                                      ("", "Ladder", "Notes to myself: ask about the ladder.")][: few(2, 1)]:
                api("PUT", f"/email/accounts/{got['id']}/drafts", {"to": to, "subject": odd(subject, 2), "text": text}, must=False)
            home = f"/email/accounts/{got['id']}"
            api("PUT", home, {"name": "Sam Okoye", "signature": "Sam Okoye\nPlot 14, the far gate"}, must=False)
            for name, within in [("Garden", None), ("Beans", "Garden"), ("Receipts", None)][: few(3, 1)]:
                api("POST", f"{home}/folders", {"name": odd(name, 1), "within": within}, must=False)
            # One is put off until the morning, one is to be sent then, and somebody is in the person's own list.
            morning = NOW + 15 * 3_600_000
            put_off = [m for m in listed if m.get("seen")][few(4, 0) :][:1]
            if put_off:
                api("POST", f"{home}/chosen/snooze", {"folder": "INBOX", "validity": put_off[0].get("validity"), "uids": [put_off[0]["uid"]], "until": morning}, must=False)
            api("POST", f"{home}/send", {"to": "Priya Nair <person3@example.org>", "subject": odd("The ladder", 1), "text": "Hello Priya,\n\nThe ladder is yours for the week.\n\nSam\n", "at": morning}, must=False)
            for name, person, note in [("Priya Nair", 3, "Keeps the key to the shed"), ("Tom Alder", 8, "")]:
                api("PUT", "/email/people", {"person": {"name": odd(name, 2), "address": f"person{person}@example.org", "note": note}}, must=False)
            api("PUT", "/email/rules", {"id": "", "account": None, "from": "news@example.net", "to": "", "subject": "", "words": "", "has_files": False, "move_to": None, "read": False, "star": True, "on": True, "used": 0, "used_at": None}, must=False)


# -------------------------------------------------- messaging

def api_linked(api):
    def telegram(phone):
        got = api("POST", "/linked", {"service": "telegram", "understood": True, "api_id": 1, "api_hash": "0" * 32, "phone": phone})
        api("POST", f"/linked/{got['id']}/answer", {"code": "12345"})
        api("POST", f"/linked/{got['id']}/answer", {"password": "heron"})
        return got["id"]

    ids = {"whatsapp": api("POST", "/linked", {"service": "whatsapp", "understood": True})["id"], "telegram": telegram("+15550100"),
           "discord": api("POST", "/linked", {"service": "discord", "understood": True, "token": "person-token"})["id"]}
    if not SOME:
        # The stand-in knows one person, and Demido links nobody twice: the first account becomes someone else's.
        db = sqlite3.connect(HOME / "demido.db", timeout=20)
        db.execute("UPDATE linked_accounts SET me = '43' WHERE id = ?", (ids["telegram"],))
        db.commit()
        db.close()
        ids["telegram2"] = telegram("+15550101")
    for name, account in ids.items():
        api.until(f"{name}'s chats", lambda: api("GET", f"/linked/{account}/chats", must=False))
    time.sleep(2)
    made(linked=ids)


# -------------------------------------------------- markets and schedules

def api_markets(api):
    closes = lambda s: (api("GET", f"/markets/candles?symbol={urllib.parse.quote(s, safe='')}&interval=1440", must=False) or {}).get("candles", [])
    last = {s: (closes(s) or [{"c": 1.0}])[-1]["c"] for s in ["BTC/EUR", "ETH/EUR", "EUR/USD", "SOL/EUR"]}
    alerts = [("BTC/EUR", 1.08, "up", False, "Look at the savings plan"), ("ETH/EUR", 0.9, "down", True, ""), ("EUR/USD", 1.02, "cross", False, "Holiday money"),
              ("SOL/EUR", 0.5, "down", False, "Long way down")]
    for symbol, times, direction, every, message in alerts[: few(4, 2)]:
        price = 123456789.123456 if AWKWARD and symbol == "SOL/EUR" else round(last[symbol] * times, 4)
        api("POST", "/markets/alerts", {"symbol": symbol, "price": price, "direction": direction, "every_time": every, "message": odd(message, 0) if AWKWARD else message}, must=False)
    if not SOME:
        # One of each other kind: how far it moved, how much is traded, and where an indicator is.
        for more in [{"symbol": "BTC/EUR", "kind": "percent", "about": {"over": 1440}, "price": 5, "direction": "cross", "every_time": True},
                     {"symbol": "ETH/EUR", "kind": "volume", "about": {"interval": 1440, "usual": True, "at_close": True}, "price": 3, "direction": "up", "ends_at": NOW + 30 * DAY},
                     {"symbol": "BTC/EUR", "kind": "indicator", "about": {"script": "rsi14", "line": "RSI", "interval": 1440, "at_close": True}, "price": 70, "direction": "up", "message": "Hot"}]:
            api("POST", "/markets/alerts", more, must=False)
    api("PUT", "/markets/stocks/key", {"value": "demo-not-a-token"}, must=False)
    for symbol, interval in [("BTC/EUR", 1440), ("ETH/EUR", 60), ("EUR/USD", 1440)][: few(3, 1)]:
        api("POST", "/markets/history", {"symbol": symbol, "interval": interval, "since": ago(days=400)}, must=False)
    for i, (name, symbol, interval, kind, scale, split) in enumerate([("Morning look", "BTC/EUR", 1440, "candles", "log", "one"), ("Holiday money", "EUR/USD", 1440, "line", "percent", "one"), ("Four at once", "ETH/EUR", 60, "candles", "normal", "four")][: few(3, 1)]):
        cells = [{"symbol": s, "interval": interval, "compare": [], "whole": False} for s in ([symbol] if split == "one" else [symbol, "BTC/EUR", "SOL/EUR", "EUR/USD"])]
        if split == "four":
            cells[3]["interval"] = 1440
        layout = {"symbol": symbol, "interval": interval, "type": kind, "scale": scale, "indicators": [{"key": "sma50", "of": "sma50"}, {"key": "rsi14", "of": "rsi14"}], "compare": [], "whole": False, "split": split, "cells": cells, "active": 0, "drawings": {}}
        api("PUT", "/markets/layouts", {"name": odd(name, i * 2)[:40], "layout": layout}, must=False)
    for name, source in [("Two averages", "//@version=6\nstrategy(\"Two averages\", overlay=true)\nfast = ta.sma(close, 10)\nslow = ta.sma(close, 40)\nplot(fast)\nplot(slow)\nif ta.crossover(fast, slow)\n    strategy.entry(\"Long\", strategy.long)\nif ta.crossunder(fast, slow)\n    strategy.close(\"Long\")\n"),
                         ("Quiet days", "//@version=6\nindicator(\"Quiet days\")\nplot(ta.atr(14))\n")][: few(2, 1)]:
        api("PUT", "/markets/scripts", {"name": name, "source": source}, must=False)


SCHEDULES = [
    ("every morning at seven, the day at the allotment", "Say what needs doing at the allotment today.", {"kind": "daily", "at": "07:00"}),
    ("on Fridays at five, review my week", "Write my Friday review from the week's notes.", {"kind": "weekly", "days": [5], "at": "17:00"}),
    ("once, next week, remind me about the seed order", "Remind me that the seed order closes.", {"kind": "once", "at_ms": NOW + 7 * DAY}),
    ("every two hours, look at the ferry times", "Check whether the ferry times changed.", {"kind": "every", "minutes": 120}),
    ("every day at noon, check the water butt note", "Read the water butt note and say if the lid is mended.", {"kind": "daily", "at": "12:00"}),
    ("every hour, the heron watch log", "Tell me everything about today's heron watch.", {"kind": "every", "minutes": 60}),
]


def api_schedules(api):
    ids = []
    for i, (said, what, when) in enumerate(SCHEDULES[: few(6, 3)]):
        got = api("POST", "/schedules", {"said": odd(said, i), "what": what, "when": when, "model": "anthropic/claude-haiku-5-5"}, must=False)
        if got:
            ids.append(got.get("id") or got.get("schedule", {}).get("id"))
    made(schedules=ids)


def api_settings(api):
    for key, value in [("appearance.wallpaper", "preset:dune"), ("appearance.theme", "light")]:
        api("PUT", f"/settings/{key}", {"value": value}, must=False)
    for i in range(few(2, 1)):
        api("POST", f"/wallpaper/pictures?name=hills-{i}.png", c.scene(1600, 1000, 40 + i), kind="application/octet-stream", must=False)


def step_api():
    api = Api()
    for part in (api_providers, api_characters, api_apps, api_places, api_mail, api_linked, api_markets, api_schedules, api_settings):
        print(f"  {part.__name__[4:]}", flush=True)
        part(api)


# ================================================================ step 2: rows and files

KNOT = """## Spring plan for plot 12

The soil is still cold, so start under cover and move out in **mid April**.

### What goes where

| Bed | Crop | Sow | Plant out | Note |
| --- | --- | --- | --- | --- |
| A | Broad beans | February | April | Stake before the wind does |
| B | Leeks | March | June | Puddle them in |
| C | Potatoes | n/a | April | Chit on a windowsill |
| D | Squash | April | late May | Hates frost |

### Jobs, in order

1. Mend the lid of the water butt.
2. Turn the near compost bay.
   - add cardboard if it smells sharp
   - cover it when rain is forecast
3. Edge the paths.

> A bed left bare over winter is a bed the weeds have already planned.

- [x] Order seed
- [ ] Borrow the long ladder
- [ ] Ask Tendai about the rota

*Frost dates are a guess; keep fleece to hand.*
"""

CODE = """Here is the same job three ways. The Rust one is the one I would keep.

```rust
use std::collections::BTreeMap;
use std::io::BufRead;

/// Counts how often each level appears in a log.
fn levels(input: impl BufRead) -> std::io::Result<BTreeMap<String, usize>> {
    let mut seen = BTreeMap::new();
    for line in input.lines() {
        if let Some(level) = line?.split_whitespace().nth(1) {
            *seen.entry(level.to_owned()).or_insert(0) += 1;
        }
    }
    Ok(seen)
}
```

```python
from collections import Counter

with open("server.log", encoding="utf-8") as f:
    print(Counter(line.split()[1] for line in f if " " in line).most_common())
```

```bash
awk '{ print $2 }' server.log | sort | uniq -c | sort -rn
```

And if it ends up in a database:

```sql
SELECT level, COUNT(*) AS lines
FROM log
WHERE at >= DATE('now', '-7 days')
GROUP BY level
ORDER BY lines DESC;
```

```json
{ "level": "warn", "message": "a very long line that will need to scroll sideways because it does not wrap anywhere at all, not even once, and goes on and on" }
```
"""

MATHS = """Kepler's third law ties the period $T$ of an orbit to its semi-major axis $a$:

$$T^2 = \\frac{4\\pi^2}{G M} a^3$$

For the Earth and Sun, $a \\approx 1.496 \\times 10^{11}$ m and $M \\approx 1.989 \\times 10^{30}$ kg, so

$$T = 2\\pi \\sqrt{\\frac{a^3}{GM}} \\approx 3.156 \\times 10^7 \\text{ s}$$

which is one year. The same line of working gives $\\sum_{n=1}^{N} n = \\frac{N(N+1)}{2}$ for nothing, but it is nice to see.
"""

DIAGRAM = """The request goes through four hands before the kettle clicks:

```mermaid
flowchart LR
    A[Button on the wall] --> B{Is there water?}
    B -- yes --> C[Relay closes]
    B -- no --> D[Red light]
    C --> E[Kettle boils]
    E --> F[Relay opens]
```

The relay is the part that wears out first.
"""


def timings(n):
    out = n * 11 + 40
    return {"reused": 800 + n, "read": 1200 + n * 3, "written": out, "per_second": 61.5, "took_ms": out * 17, "cost_usd": round(out * 0.000015 + 0.0031, 5), "cost_exact": True}


class Sessions:
    def __init__(self, db):
        self.db = db
        self.accounts = made().get("providers", {})

    def new(self, title, model, days, group=None, tags=(), folder=None, permission="balanced", thinking="off"):
        sid, start = new_id(), ago(days=days, hours=R.random() * 6)
        self.db.add("sessions", id=sid, title=title, model=model, created_at=start, updated_at=start, thinking=thinking, folder=folder, permission=permission,
                    group_id=group, title_by="person", tags_by="person")
        for n, tag in enumerate(tags):
            self.db.add("session_tags", session_id=sid, tag=tag, n=n)
        return {"id": sid, "model": model, "at": start, "seq": 0}

    def say(self, s, role, text, state="done", problem=None, steps=None, pictures=None, thought=None, pinned=0):
        s["seq"] += 1
        s["at"] += R.randrange(20, 200) * 1000
        mid, answered = new_id(), role == "assistant"
        spent = timings(len(text.split())) if answered and state == "done" else None
        self.db.add("messages", id=mid, session_id=s["id"], seq=s["seq"], role=role, content=text, thought=thought, state=state, problem=problem,
                    model=s["model"] if answered else None, timings=spent, created_at=s["at"], steps=steps or [], pictures=pictures, pinned=pinned)
        self.db.change("sessions", {"id": s["id"]}, updated_at=s["at"])
        provider = s["model"].split("/")[0]
        if spent and "/" in s["model"]:
            big = 1000 if AWKWARD else 1
            self.db.add("usage", at=s["at"], provider=provider, model=s["model"].split("/", 1)[1], session_id=s["id"], message_id=mid, input=spent["read"] * big,
                        cached=spent["reused"] * big, cache_written=200, output=spent["written"] * big, cost_usd=spent["cost_usd"] * big, exact=1, account=self.accounts.get(provider))
        return mid


def step_of(tool, args, result, state="done", **more):
    return {"tool": tool, "args": args, "result": result, "state": state, "took_ms": R.randrange(4, 900), **more}


def diff_of(path, before, after):
    lines = list(difflib.unified_diff(before.splitlines(True), after.splitlines(True), "/dev/null" if not before else f"a/{path}", f"b/{path}"))
    plus = sum(1 for x in lines[2:] if x.startswith("+"))
    minus = sum(1 for x in lines[2:] if x.startswith("-"))
    return "".join(lines), f"+{plus} \u2212{minus}"


def rich_sessions(db, s):
    groups = []
    for n, name in enumerate(["Allotment", "Learning", "Workshop"][: few(3, 2)]):
        gid = new_id()
        db.add("session_groups", id=gid, name=odd(name, n * 2), open=1, position=n, created_at=ago(days=200))
        groups.append(gid)
    group = lambda i: groups[i % len(groups)]
    opus, sonnet, haiku = "anthropic/claude-opus-5-5", "anthropic/claude-sonnet-5-5", "anthropic/claude-haiku-5-5"
    files = str(WORK / "files")

    a = s.new("Spring plan for plot 12", sonnet, 0.02, group(0), ["garden", "plan"])
    s.say(a, "user", "Make me a plan for the spring on plot 12, with what to sow when.")
    s.say(a, "assistant", KNOT, thought="The person wants a plan by bed. A table will carry it best, then the jobs in order.", pinned=1)
    s.say(a, "user", "Lovely. Keep the frost warning at the top next time.")
    s.say(a, "assistant", "I will. Fleece first, optimism second.")

    a = s.new("Counting log levels, three ways", opus, 0.1, group(2), ["code", "rust"])
    s.say(a, "user", "I have a server log. Count how often each level appears.")
    s.say(a, "assistant", CODE)

    a = s.new("How long is a year, from first principles", sonnet, 1.2, group(1), ["physics"])
    s.say(a, "user", "Show me why a year is a year long, with the formula.")
    s.say(a, "assistant", MATHS)

    a = s.new("What happens when I press the kettle button", haiku, 2.1, group(2))
    s.say(a, "user", "Draw me what happens when I press the button on the smart kettle.")
    s.say(a, "assistant", DIAGRAM)

    a = s.new("What is in these pictures?", sonnet, 3.0, tags=["photos"])
    pictures = []
    for n, (w, h) in enumerate([(900, 600), (2400, 160) if AWKWARD else (600, 800), (160, 2400) if AWKWARD else (800, 500)]):
        data, pid = c.scene(w, h, n + 3), secrets.token_hex(16)
        put(HOME / "pictures" / a["id"] / pid, data)
        pictures.append({"id": pid, "mime": "image/png", "size": len(data)})
    if AWKWARD:
        pictures.append({"id": secrets.token_hex(16), "mime": "image/png", "size": 123456789})  # the file is not there
    s.say(a, "user", "Three from this morning. What do you see?", pictures=pictures)
    s.say(a, "assistant", "1. **Hills at first light**, two ridges and a low sun.\n2. The same valley, later, the sky gone pale.\n3. A wider view; the near slope is in shadow.\n\nNone of them shows people.")

    a = s.new("A packing list to print", sonnet, 4.3, group(0), ["trip"])
    artifact, listed = new_id(), "# Packing list\n\n- [ ] Waterproof\n- [ ] Flask\n- [ ] Two pairs of socks\n- [ ] Binoculars\n- [ ] Ferry tickets\n"
    s.say(a, "user", "Give me a packing list for the island weekend that I can print.")
    mid = s.say(a, "assistant", "Here it is. I put the tickets last so you see them as you close the bag.",
                steps=[step_of("give_file", {"file_name": "packing-list.md"}, "Given to the person: packing-list.md, version 2.", artifact={"id": artifact, "name": "packing-list.md", "n": 2})])
    db.add("artifacts", id=artifact, session_id=a["id"], name="packing-list.md", created_at=a["at"])
    for n, text in enumerate([listed.replace("- [ ] Binoculars\n", ""), listed], 1):
        db.add("artifact_versions", artifact_id=artifact, n=n, text=text, made_at=a["at"] - (2 - n) * MINUTE, message_id=mid)

    a = s.new("Tidy the recipe folder", opus, 0.3, group(2), ["files", "code"], folder=files)
    before = "# Lemon cake\n\n- 200g flour\n- 3 eggs\n- 1 lemon\n\nBake at 180 for 40 minutes.\n"
    after = before.replace("200g flour", "200 g self-raising flour").replace("40 minutes.", "35 to 40 minutes, until a skewer comes out clean.")
    s.say(a, "user", "The recipe folder is a mess. Find the cake, fix the flour, and check that the script still runs.")
    change, ran, output = new_id(), new_id(), new_id()
    printed = "".join(f"checked recipe {n:02d}: ok\n" for n in range(1, 41)) + "40 recipes, 0 problems\n"
    steps = [step_of("list_files", {}, "recipes/\nrecipes/lemon-cake.md\nrecipes/soup.md\nscripts/check.py"),
             step_of("read_file", {"path": "recipes/lemon-cake.md"}, before),
             step_of("search_files", {"text": "flour"}, "recipes/lemon-cake.md:3: - 200g flour"),
             step_of("edit_file", {"path": "recipes/lemon-cake.md", "find": "200g flour", "replace": "200 g self-raising flour"}, "Changed recipes/lemon-cake.md.", change=change),
             step_of("run_command", {"command": "python3 scripts/check.py"}, printed, output=output),
             step_of("run_command", {"command": "python3 scripts/print.py"}, "python3: can't open file 'scripts/print.py': No such file", state="failed"),
             step_of("search_web", {"query": "self-raising flour substitute"}, "Web use is off.", state="refused")]
    mid = s.say(a, "assistant", "Done. The flour is now self-raising and the baking time says how to tell. The check passes on all 40 recipes; there is no print script.", steps=steps)
    text, stat = diff_of("recipes/lemon-cake.md", before, after)
    db.add("changes", id=change, session_id=a["id"], message_id=mid, path="recipes/lemon-cake.md", existed=1, before=before.encode(), created_at=a["at"], diff=text, diff_stat=stat)
    put(HOME / "outputs" / a["id"] / f"{output}.txt", printed)

    a = s.new("Planning the harvest supper", sonnet, 0.5, group(0), ["plan"])
    s.say(a, "user", "Plan the harvest supper: food, chairs, and who to ask.")
    mid = s.say(a, "assistant", "Food and chairs are sorted. The list of who to ask stopped at the hall's booking, which needs a person.")
    for n, (title, state, result) in enumerate([("Work out how much soup", "done", "12 litres for 40 people."), ("Count the chairs", "done", "32 in the hall, 8 to borrow."),
                                                ("Ask the hall for the date", "failed", "The booking page needs a sign-in."), ("Write the invitation", "pending", None)], 1):
        db.add("tasks", id=new_id(), session_id=a["id"], message_id=mid, position=n, title=odd(title, n), state=state, result=result, steps=[], created_at=a["at"], updated_at=a["at"], kind="thinking", fresh=0)

    a = s.new("Why does the export fail?", haiku, 0.2, group(2), ["help"])
    s.say(a, "user", "Export to PDF stops at page three. Why?")
    s.say(a, "assistant", "Let me look at what the page holds. The third page has", state="failed",
          problem="The provider did not answer: 529 overloaded. Nothing was lost; ask again when you like." if not AWKWARD else "Error: " + c.LONG_NOSPACE + " " + "and more " * 60)

    a = s.new("A very long story about a lighthouse", sonnet, 0.6, group(1), ["writing"])
    s.say(a, "user", "Tell me a long story about a lighthouse keeper who collects weather.")
    s.say(a, "assistant", "The keeper kept the weather in jars. Fog was the easiest: it went in willingly and sat there, grey and patient. Lightning was another matter, and after the second jar she", state="stopped")
    for n, text in enumerate(["And give her a cat.", "Then finish it in a hundred words."]):
        db.add("queued", id=new_id(), session_id=a["id"], content=text, plan=0, pictures=[], now=0, held=1, created_at=a["at"] + n)

    a = s.new("Garden notes into one plan", sonnet, 0.01, group(0), ["garden"], folder=files, permission="cautious")
    s.say(a, "user", "I have notes all over the folder. Can you read them first?")
    s.say(a, "assistant", "I have read them: beans, the water butt and the compost rota come up again and again.",
          steps=[step_of("list_files", {}, "notes/beans.txt\nnotes/water.txt"), step_of("read_file", {"path": "notes/water.txt"}, "Lid cracked. Mend before May.")])
    made(asking=a["id"])

    a = s.new("Heron migration, the long version", haiku, 0.015, group(1), ["birds"])
    s.say(a, "user", "Do herons migrate?")
    s.say(a, "assistant", "Some do. Those in mild places often stay all year; those where water freezes move south or to the coast.")
    made(answering=a["id"])


def long_session(db, s, group):
    a = s.new("Italian, a little every day", "anthropic/claude-haiku-5-5", 6, group, ["italian", "learning"])
    words = ["il pane", "la finestra", "l'ombrello", "la bicicletta", "il faro", "l'orto", "la pioggia", "il mercato", "la chiave", "lo scaffale"]
    for n in range(few(150, 4)):
        word = words[n % len(words)]
        a["at"] = ago(days=150 - n, minutes=R.randrange(500))
        s.say(a, "user", f"Day {n + 1}: how do I use “{word}” in a sentence?")
        s.say(a, "assistant", f"**{word}**\n\n> Dove ho messo {word}? Era qui ieri.\n\n*Where did I put it? It was here yesterday.*" + ("\n\n| io | tu | lui |\n|---|---|---|\n| metto | metti | mette |" if n % 9 == 0 else ""))
    db.add("summaries", id=new_id(), session_id=a["id"], upto_seq=few(220, 4), content="Daily Italian practice: a word each day, with a sentence and its meaning.", why="auto", tokens_before=61_000, created_at=ago(days=20))


PLAIN = [
    ("Bread that would not rise", "kitchen"), ("Which telescope for a small balcony", "sky"), ("A polite note about the parking", "writing"),
    ("Fixing a slipping bike chain", "repair"), ("Names for the choir's spring concert", "music"), ("Is this mushroom a lookalike?", "outdoors"),
    ("Converting the soup recipe to forty", "kitchen"), ("Train or ferry to the island", "trip"), ("A rota that is fair to everyone", "plan"),
    ("Regular expression for dates", "code"), ("Cyanotype exposure times", "photos"), ("Letter to the council about the pond", "writing"),
    ("Why the radiator gurgles", "repair"), ("Japanese for “see you next week”", "learning"), ("Sharing the cost of the trailer", "money"),
    ("A birthday poem for Meera", "writing"), ("Pruning the old apple tree", "garden"), ("Backup of the family photos", "computers"),
    ("Stretching before climbing", "health"), ("What the clouds meant yesterday", "sky"), ("Wording for the lost-glove notice", "writing"),
    ("How heavy is a full water butt", "maths"), ("Board games for five", "games"), ("Planting by the moon: any truth?", "garden"),
    ("Sharpening secateurs", "repair"), ("Minutes of the repair café", "writing"), ("A quiz about rivers", "games"),
]


def plain_sessions(s, groups_of):
    models = ["anthropic/claude-sonnet-5-5", "anthropic/claude-haiku-5-5", "gemini/gemini-3.8-flash", "openrouter/qwen/qwen3-235b-a22b", "Harbor-3B-Instruct-Q4_K_M", "anthropic/claude-opus-5-5"]
    for n, (title, tag) in enumerate(PLAIN[: few(27, 1)]):
        a = s.new(odd(title, n), models[n % len(models)], 8 + n * 9.6, groups_of[n % len(groups_of)] if n % 4 == 0 and groups_of else None, [tag])
        s.say(a, "user", f"{title}. Can you help?")
        s.say(a, "assistant", f"Gladly. Three things to try for {title.lower()}:\n\n- start with the simplest cause\n- change one thing at a time\n- write down what happened\n\n{c.LONG_LINE}")


def awkward_sessions(db, s):
    a = s.new(c.LONG_NOSPACE, "anthropic/claude-sonnet-5-5", 0.001, tags=[f"tag-{n}-{c.AWKWARD[n % len(c.AWKWARD)][:24]}" for n in range(200)])
    s.say(a, "user", c.LONG_NOSPACE * 8)
    table = "| " + " | ".join(f"column {n}" for n in range(30)) + " |\n" + "|---" * 30 + "|\n" + "| " + " | ".join("1,234,567,890" for _ in range(30)) + " |\n"
    s.say(a, "assistant", f"# {c.LONG_120}\n\n{table}\n```\n{'x' * 900}\n```\n\nhttps://example.org/{'a' * 400}\n\n" + "\n\n".join(c.AWKWARD), thought="thinking " * 4000)
    s.say(a, "user", "🌱")
    s.say(a, "assistant", "", state="failed", problem="0")
    s.new("A session with nothing in it", "anthropic/claude-haiku-5-5", 0.002)
    s.new("A model that is not here any more", "Gone-70B-Q4_K_M", 0.003)


def rows_sessions(db):
    s = Sessions(db)
    if SOME:
        rich_sessions(db, s)
        return
    rich_sessions(db, s)
    groups = [r[0] for r in db.c.execute("SELECT id FROM session_groups ORDER BY position")]
    long_session(db, s, groups[1])
    plain_sessions(s, groups)
    if AWKWARD:
        awkward_sessions(db, s)


# -------------------------------------------------- messaging

def media_file(account, data, name):
    put(HOME / "linked" / account / "media" / name, data)
    return name


class Chats:
    def __init__(self, db, account, service):
        self.db, self.account, self.service, self.n = db, account, service, 0

    def person(self, i):
        name = c.PEOPLE[i % len(c.PEOPLE)]
        if self.service == "whatsapp":
            return f"1555{100000 + i:07d}@s.whatsapp.net", name
        return (str(5000 + i) if self.service == "telegram" else f"user-{i}"), name

    def chat(self, i, name, kind, days, place=None, members=None, extra=None, about=None, **flags):
        if kind == "direct":
            cid = self.person(i)[0]
        else:
            tail = {"whatsapp": {"group": "@g.us", "channel": "@newsletter"}.get(kind, "@g.us")}.get(self.service)
            cid = f"1203630000{i:05d}{tail}" if tail else (f"-100{700000 + i}" if self.service == "telegram" else f"chan-{self.account}-{i}")
        self.db.add("linked_chats", account=self.account, id=cid, name=name, kind=kind, place=place, last_at=ago(days=days), last_text="", unread=flags.get("unread", 0),
                    pinned=flags.get("pinned", 0), archived=flags.get("archived", 0), muted_until=flags.get("muted", 0), marked=flags.get("marked", 0),
                    members=members, extra=extra, about=about)
        return cid

    def line(self, chat, at, sender, text, mine=False, **more):
        self.n += 1
        sid, name = ("me", "") if mine else sender
        mid = more.pop("id", f"demo-{self.n}")
        self.db.add("linked_messages", account=self.account, chat=chat, id=mid, from_id=sid, from_name=name, mine=int(mine), text=text, at=at,
                    reactions=more.pop("reactions", []), state=more.pop("state", "read" if mine else None), **more)
        return mid

    def last(self, chat):
        row = self.db.c.execute("SELECT text, media, at, deleted FROM linked_messages WHERE account = ? AND chat = ? ORDER BY at DESC LIMIT 1", (self.account, chat)).fetchone()
        if row:
            text = row[0] or (f"[{json.loads(row[1])['kind']}]" if row[1] else "")
            self.db.change("linked_chats", {"account": self.account, "id": chat}, last_text=text[:160], last_at=row[2])

    def picture(self, chat, at, sender, width, height, seed, name, **more):
        """A picture with what each service's screen shows of it: a tiny one in the message, and for Telegram and
        Discord the bubble-sized one the core would have fetched."""
        data = c.scene(width, height, seed)
        media = {"kind": "image", "mime": "image/png", "size": len(data), "width": width, "height": height,
                 "thumb": base64.b64encode(c.scene(48, max(8, min(96, 48 * height // width)), seed)).decode()}
        mid = self.line(chat, at, sender, more.pop("text", ""), media=media, file=media_file(self.account, data, name), **more)
        if self.service != "whatsapp":
            media["preview"] = "m" if self.service == "telegram" else "discord"
            safe = lambda x: "".join(ch if ch.isalnum() or ch in "-_." else "_" for ch in x)
            put(HOME / "linked" / self.account / "thumbs" / f"{safe(chat)}-{safe(mid)}.jpg", c.scene(400, max(40, min(800, 400 * height // width)), seed))
            self.db.change("linked_messages", {"account": self.account, "chat": chat, "id": mid}, media=media)
        return mid

    def talk(self, chat, people, count, newest_days, span_days):
        for k in range(count):
            at = ago(days=newest_days + span_days * (count - 1 - k) / max(count, 1), minutes=R.randrange(3))
            mine = R.random() < 0.3
            self.line(chat, at, people[R.randrange(len(people))], c.LINES[R.randrange(len(c.LINES))], mine=mine,
                      reactions=[{"from_id": people[0][0], "from_name": people[0][1], "mine": False, "emoji": R.choice(c.EMOJI)}] if k % 11 == 5 else [])
        self.last(chat)

    def show_off(self, chat, people):
        """Every kind of message there is, at the end of one chat."""
        one, other = people[0], people[1 % len(people)]
        at = lambda k: ago(minutes=60 - k * 2)
        first = self.picture(chat, at(0), one, 1200, 800, 7, "pond.png", text="Saturday at the pond, before anyone else arrived.", reactions=[{"from_id": other[0], "from_name": other[1], "mine": False, "emoji": "❤️"}, {"from_id": "me", "from_name": "", "mine": True, "emoji": "😍"}])
        self.line(chat, at(1), other, "That light! Where exactly?", quote={"id": first, "from_id": one[0], "text": "Saturday at the pond, before anyone else arrived."})
        sound = c.voice(7, 3)
        wave = base64.b64encode(bytes(int(abs((k * 37) % 61 - 30) * 3 + 8) for k in range(64))).decode()
        self.line(chat, at(2), one, "", media={"kind": "voice", "mime": "audio/wav", "size": len(sound), "seconds": 7, "waveform": wave}, file=media_file(self.account, sound, "note.wav"))
        doc = c.pdf("Agenda", ["1. The fence", "2. The soup", "3. Any other business"])
        self.line(chat, at(3), other, "Agenda for Thursday", media={"kind": "document", "mime": "application/pdf", "size": len(doc), "name": "agenda-thursday.pdf" if not AWKWARD else c.LONG_NOSPACE + ".pdf", "pages": 1},
                  file=media_file(self.account, doc, "agenda.pdf"))
        self.line(chat, at(4), one, "Worth a read: https://example.org/marsh", extra={"link": {"url": "https://example.org/marsh", "site": "Example", "title": "The marsh in winter", "description": "Where the herons stand when the pond freezes."}})
        self.line(chat, at(5), other, "", media={"kind": "poll", "question": "Which day for the work party?" if not AWKWARD else c.LONG_120 + "?",
                                                  "answers": [{"text": "Saturday", "option": "AA==", "voters": 9 if not AWKWARD else 9_876_543}, {"text": "Sunday", "option": "AQ==", "voters": 3}, {"text": "Neither, sorry", "option": "Ag==", "voters": 0}], "total": 12})
        self.line(chat, at(6), one, "", media={"kind": "location", "lat": 0.0, "lng": 0.0, "name": "The pond gate", "address": "Behind the shed, by the water"})
        self.line(chat, at(7), other, "Voice call · 4 min", extra={"service": True, "call": {"incoming": True, "seconds": 240, "missed": False, "video": False}})
        self.line(chat, at(8), one, "Missed video call", extra={"service": True, "call": {"incoming": True, "seconds": None, "missed": True, "video": True}})
        self.line(chat, at(9), one, "Gate at nine, not ten.", edited=1)
        self.line(chat, at(10), other, "", deleted=1)
        self.line(chat, at(11), one, "Forwarded from the parish board: the lane is closed on Monday.", forwarded=1, pinned=1)
        self.line(chat, at(12), other, c.LONG_LINE, starred=1)
        sticker = c.face(12, 160)
        self.line(chat, at(13), one, "", media={"kind": "sticker", "mime": "image/png", "size": len(sticker), "width": 160, "height": 160, "emoji": "🌱"}, file=media_file(self.account, sticker, "sticker.png"))
        for k in range(4):
            self.picture(chat, at(14) + k * 1000, other, 600, 600, 20 + k, f"album-{k}.png", extra={"album": "album-1"})
        if AWKWARD:
            for k, (w, h) in enumerate([(3000, 200), (200, 3000)]):
                self.picture(chat, at(16 + k), one, w, h, k, f"odd-{k}.png")
            self.line(chat, at(18), other, "", media={"kind": "image", "mime": "image/png", "size": 5, "width": 800, "height": 600}, file="not-there.png")
            for k, text in enumerate(c.AWKWARD):
                self.line(chat, at(19) + k * 1000, one, text)
        self.line(chat, at(20), one, "Bring the small ladder if you can 🙏", mine=False)
        self.line(chat, at(21), one, "Will do.", mine=True, state="delivered")
        self.line(chat, at(22), one, "Is the key still under the blue pot?")
        self.line(chat, at(23), other, "It is. See you there.")
        self.last(chat)


def rows_linked(db):
    for label, account in made().get("linked", {}).items():
        service = label.rstrip("2")
        chats = Chats(db, account, service)
        if label == "telegram2":
            db.change("linked_accounts", {"id": account}, name=odd("Sam (choir)", 0), handle="sam_choir")
        everyone = [chats.person(i) for i in range(len(c.PEOPLE))]
        members = lambda n: [{"id": p[0], "name": p[1], "admin": k == 0} for k, p in enumerate(everyone[:n])]
        shift = sum(map(ord, label))
        # Direct chats.
        for k in range(few(20, 2)):
            i = (shift + k) % len(c.PEOPLE)
            name = odd(c.PEOPLE[i], k)
            flags = dict(unread=(k % 5 == 1) * (k + 1) if not (AWKWARD and k == 1) else 1_234_567, pinned=int(k == 2), muted=-1 if k % 7 == 3 else 0, archived=int(k % 11 == 9), marked=int(k == 8))
            cid = chats.chat(i, name, "direct", 0.1 + k * 1.7, **flags)
            chats.talk(cid, [(cid, name)], few(6 + k % 9, 4), 0.1 + k * 1.7, 9)
            if k % 2 == 0:
                put(HOME / "linked" / account / "pictures" / f"demo-{k}.png", c.face(k + shift))
        # Groups; the first shows every kind of message.
        for k, group in enumerate((GROUPS := c.GROUPS)[: few(10, 1)]):
            community = "Linden Row" if service == "whatsapp" and k in (7, 8) else None
            cid = chats.chat(900 + k, odd(group, k + 1), "group", 0.01 + k * 0.6, place=community if service == "whatsapp" else None, members=members(8 + k), unread=(k in (0, 3)) * 4 if not (AWKWARD and k == 3) else 9_999_999,
                             pinned=int(k == 0), muted=-1 if k == 4 else 0, about="Saturdays at the gate. Bring gloves." if k == 0 else None)
            chats.talk(cid, everyone[k : k + 6], few(14, 4), 0.2 + k * 0.6, 14)
            if k == 0:
                chats.show_off(cid, everyone[:6])
        # Channels.
        if service != "discord":
            for k, channel in enumerate(c.CHANNELS[: few(5, 1)]):
                followers = 9_876_543 if AWKWARD else 120 + k * 431
                cid = chats.chat(950 + k, odd(channel, k), "channel", 0.3 + k, extra={"followers": followers, "verified": k == 0, "role": "subscriber"}, muted=-1 if k == 2 else 0, unread=(k == 1) * 2)
                for n in range(few(5, 2)):
                    chats.line(cid, ago(days=0.3 + k + (5 - n)), (cid, channel), f"{channel}: {c.LINES[(n * 3 + k) % len(c.LINES)]}", extra={"post": True, "views": 40 + n * 17})
                chats.last(cid)
        else:
            for k, (server, channels) in enumerate(c.SERVERS[: few(4, 1)]):
                server = odd(server, k * 2 + 1)
                for n, channel in enumerate(channels[: few(5, 2)]):
                    cid = chats.chat(960 + k * 10 + n, f"#{channel}", "channel", 0.05 + k + n * 0.2, place=server, members=members(30), unread=(n == 1) * 7, muted=-1 if n == 4 else 0, about=f"Talk about {channel}.")
                    chats.talk(cid, everyone[k * 3 : k * 3 + 7], few(12, 3), 0.05 + k + n * 0.2, 5)
                chats.chat(968 + k * 10, "Voice lounge", "voice", 2, place=server, members=[])
        if not SOME:
            chats.chat(999, odd("Someone who never wrote", 3), "direct", 200)
        # One chat with a thousand messages.
        if label == "whatsapp" and not SOME:
            cid = chats.chat(980, "Heron survey team", "group", 0.02, members=members(12), unread=12)
            chats.talk(cid, everyone[:12], 1000, 0.02, 250)
        # Stories, and messages waiting to be sent.
        if service != "discord":
            for k in range(few(4, 1)):
                who, name = everyone[(shift + k) % len(everyone)]
                data = c.scene(720, 1280, 60 + k)
                db.add("linked_stories", account=account, who=who, id=f"story-{k}", who_name=name, at=ago(hours=2 + k), expires=NOW + (22 - k) * HOUR, text=["Frost on the beans", "", "New kittens next door", "Low tide"][k],
                       media={"kind": "image", "mime": "image/png", "size": len(data), "width": 720, "height": 1280}, file=media_file(account, data, f"story-{k}.png"), seen=int(k == 3), mine=0)
            row = db.c.execute("SELECT id FROM linked_chats WHERE account = ? AND kind = 'group' ORDER BY pinned DESC LIMIT 1", (account,)).fetchone()
            if row:
                db.add("linked_scheduled", account=account, chat=row[0], id=f"later-{label}", at=NOW + DAY, body={"text": "Reminder: work party tomorrow at nine."}, state="waiting", created_at=ago(hours=1))
    for row in db.c.execute("SELECT account, id FROM linked_chats").fetchall():
        # The pictures of chats made above, as the service would have given them.
        if R.random() < (0.3 if AWKWARD else 0.55):
            safe = "".join(ch if ch.isalnum() or ch in "-_." else "_" for ch in row[1])
            put(HOME / "linked" / row[0] / "pictures" / f"{safe}.jpg", c.face(sum(map(ord, row[1]))))
            db.add("linked_pictures", account=row[0], who=row[1], file=f"{safe}.jpg", asked_at=NOW)


# -------------------------------------------------- schedules, devices, alerts

def rows_schedules(db):
    ids = [i for i in made().get("schedules", []) if i]
    states = ["on", "on", "on", "paused", "on", "on"]
    for n, sid in enumerate(ids):
        session = db.c.execute("SELECT session_id FROM schedules WHERE id = ?", (sid,)).fetchone()
        if not session:
            continue
        db.change("schedules", {"id": sid}, created_at=ago(days=60 - n), state=states[n % 6])
        kinds = [["done"] * 8, ["done", "done", "told", "done"], [], ["done", "quiet", "quiet"], ["done", "failed", "failed", "failed"], ["done", "skipped", "done"]][n % 6]
        for k, state in enumerate(kinds):
            due = ago(days=(len(kinds) - k) * (7 if n == 1 else 1))
            note = {"failed": "The provider did not answer.", "skipped": "Demido was not running.", "quiet": "Nothing had changed.", "told": "You were told."}.get(state, "")
            db.add("schedule_runs", id=new_id(), schedule_id=sid, due_at=due, started_at=due + 200, ended_at=due + 9000, state=state, late=int(state == "skipped"), by_hand=0, note=note)
        if kinds:
            db.change("schedules", {"id": sid}, last_run_at=ago(days=1))
        if n == 3:
            db.change("schedules", {"id": sid}, paused_why=None)
        if n == 4:
            db.change("schedules", {"id": sid}, state="paused", failures=3, paused_why="It failed three times in a row." if not AWKWARD else "It failed: " + c.LONG_NOSPACE)


def rows_misc(db):
    for n, name in enumerate(["Kitchen tablet", "Phone", "Old laptop in the shed"][: few(3, 1)]):
        db.add("devices", id=new_id(), name=odd(name, n * 2), token=secrets.token_hex(32), created_at=ago(days=90 - n * 30), used_at=ago(days=n * 12) if n < 2 else None)
    alerts = [r[0] for r in db.c.execute("SELECT id FROM market_alerts ORDER BY created_at")]
    if len(alerts) > 2:
        db.change("market_alerts", {"id": alerts[2]}, state="fired", fired=1, fired_at=ago(hours=5))
    if len(alerts) > 3:
        db.change("market_alerts", {"id": alerts[3]}, state="off")
    if AWKWARD:
        # Accounts that cannot work: each screen has its error to show.
        db.add("email_accounts", id=new_id(), address=("very." * 12) + "long@example.org", label=c.LONG_120, preset="other", imap_host="127.0.0.1", imap_port=1,
               smtp_host="127.0.0.1", smtp_port=1, username="nobody", created_at=NOW, incoming="imap", has_labels=0)
        db.add("linked_accounts", id=secrets.token_hex(4), service="telegram", name=c.LONG_NOSPACE, handle="nobody", me="999", state="linked", created_at=NOW, send_read=1)


# -------------------------------------------------- files, notes, models, tools

def rows_files():
    f = WORK / "files"
    for name, data in {
        "recipes/lemon-cake.md": "# Lemon cake\n\n- 200 g self-raising flour\n- 3 eggs\n- 1 lemon\n\nBake at 180 for 35 to 40 minutes, until a skewer comes out clean.\n",
        "recipes/soup.md": "# Leek and potato soup\n\nFor forty, multiply by ten.\n",
        "scripts/check.py": "#!/usr/bin/env python3\nfrom pathlib import Path\n\nfor recipe in sorted(Path('recipes').glob('*.md')):\n    print(f'checked {recipe.name}: ok')\n",
        "scripts/rota.ts": "export type Day = 'mon' | 'sat'\nexport const rota: Record<Day, string> = { mon: 'Priya', sat: 'Mateo' }\n",
        "site/index.html": "<!doctype html>\n<title>Work party</title>\n<h1>Saturday at nine</h1>\n",
        "site/style.css": "body { font: 16px/1.5 Georgia, serif; max-width: 34rem; margin: auto; }\n",
        "notes/beans.txt": "Sow under cover in February.\n",
        "notes/water.txt": "Lid cracked. Mend before May.\n",
        "data/harvest.csv": "month,crop,kg\n" + "".join(f"2026-{m:02d},chard,{m * 1.3:.1f}\n" for m in range(1, 13)),
        "data/settings.json": json.dumps({"gate": "nine", "soup": True, "beds": ["A", "B", "C", "D"]}, indent=2),
        "Treasurer's report.pdf": c.pdf("Treasurer's report", ["Income from the plant stall: 312.40", "Spent on compost: 96.00", "Balance carried forward: 216.40"]),
        "Seed stock.xlsx": c.xlsx([["Seed", "Packets", "Sow by"], ["Broad bean", 3, "April"], ["Leek", 2, "May"], ["Squash", 1234567 if AWKWARD else 5, "June"]]),
        "Welcome letter.docx": c.docx(["Welcome to the society.", "Your plot is number 12. The gate code is on the board inside the shed."]),
        "pictures/pond.png": c.scene(1600, 1000, 7), "pictures/hills.png": c.scene(1200, 800, 3), "pictures/tall.png": c.scene(300, 2000 if AWKWARD else 900, 9),
        "pictures/wide.png": c.scene(2400 if AWKWARD else 1400, 200 if AWKWARD else 600, 11), "pictures/badge.svg": c.SVG_BADGE,
        "sound/gate-bell.wav": c.voice(3, 8), "empty.txt": "",
    }.items():
        put(f / name, data)
    if AWKWARD:
        for n, name in enumerate(c.AWKWARD):
            put(f / "awkward" / (name.replace("/", "∕").strip()[:60] + f"-{n}.txt"), name)
        put(f / "awkward" / "not-a-picture.png", b"this is not a PNG")
        put(f / "awkward" / "broken.pdf", b"%PDF-1.4\nbroken")
        (f / "awkward" / "a-folder-with-nothing-in-it").mkdir(parents=True, exist_ok=True)
        deep = f / "awkward" / Path(*[f"level-{n:02d}-of-a-deep-tree" for n in range(14)])
        put(deep / "bottom.txt", "found it")


NOTE_NAMES = [
    "Allotment", "Water butt", "Compost", "Seed order", "Broad beans", "Leeks", "Squash", "Frost dates", "Tool shed", "Work party", "Harvest supper", "Soup for forty",
    "Lemon cake", "Choir", "Spring concert", "Bike kitchen", "Chain and cassette", "Island weekend", "Ferry times", "Night sky", "Telescope", "Heron survey",
    "Italian", "Verbs", "Film photography", "Cyanotype", "Orchard", "Apple pruning", "Repair café", "Radiator",
]


def rows_vault():
    # The big one is Demido's own vault, which is what the Vault screen opens on; "Notebook" is a second, small one.
    v, second = HOME / "vault", WORK / "vault"
    put(second / "Read me.md", "# Notebook\n\nA second vault, kept apart. See [[Shopping]].\n")
    put(second / "Shopping.md", "---\ntags: [home]\n---\n\n# Shopping\n\n- [ ] Twine\n- [ ] Labels\n- [x] Gloves\n")
    names = (NOTE_NAMES + [f"{n} journal {k}" for k in range(1, 5) for n in NOTE_NAMES])[: few(147, 3)]
    folders = ["", "Garden", "Kitchen", "Making", "Sky", "Journal"]
    for i, name in enumerate(names):
        where = "Journal" if "journal" in name else folders[i % 5]
        links = [names[(i * 7 + k) % len(names)] for k in (1, 3, 8)]
        body = f"---\ntags: [{['garden', 'kitchen', 'making', 'sky', 'people'][i % 5]}, {'done' if i % 3 else 'open'}]\ncreated: 2026-{1 + i % 12:02d}-{1 + i % 27:02d}\naliases: [{name.lower()}]\n---\n\n# {name}\n\nNotes on {name.lower()}. See [[{links[0]}]] and [[{links[1]}|the other one]].\n\n"
        if i % 4 == 0:
            body += f"## To do\n\n- [ ] Ask about {links[2].lower()}\n- [x] Look in the shed\n- [ ] Write it up #follow-up\n\n"
        if i % 9 == 0:
            body += f"![[{links[2]}]]\n\n"
        if i % 13 == 0:
            body += "| When | What |\n| --- | --- |\n| March | sow |\n| June | pick |\n\n> [!tip] Keep a label in every pot.\n\n```python\nprint('grow')\n```\n"
        if i == 0:
            body += f"![[pond.png]]\n\nA link to [[A note that does not exist yet]] and #garden/{names[1].lower().replace(' ', '-')}.\n\n{c.LONG_LINE}\n"
        put(v / where / f"{name}.md", body)
    put(v / "pond.png", c.scene(900, 500, 7))
    put(v / "Plot map.canvas", json.dumps({"nodes": [{"id": "1", "type": "file", "file": "Allotment.md", "x": 0, "y": 0, "width": 300, "height": 200}], "edges": []}))
    if AWKWARD:
        for n, name in enumerate(c.AWKWARD[:8]):
            put(v / "Awkward" / (name.replace("/", "∕").strip()[:60] + f" {n}.md"), f"---\ntags: [{', '.join(f't{k}' for k in range(200))}]\n---\n\n# {name}\n\n[[{name}]] {name}\n")


def rows_models():
    m, gb = HOME / "models", 1_000_000_000
    for file, arch, base, size, tune, length in [
        ("Harbor-3B-Instruct-Q4_K_M.gguf", "qwen3", "Harbor", "3B", "Instruct", 1.9), ("Lumen-7B-Instruct-Q5_K_M.gguf", "llama", "Lumen", "7B", "Instruct", 5.1),
        ("Lantern-Vision-4B-Q4_K_M.gguf", "gemma3", "Lantern Vision", "4B", "it", 2.6), ("Quill-14B-Instruct-Q4_K_M.gguf", "qwen3", "Quill", "14B", "Instruct", 8.6),
        ("Atlas-8x7B-Q3_K_M/Atlas-8x7B-Q3_K_M-00001-of-00002.gguf", "llama", "Atlas", "8x7B", "Instruct", 11.4), ("Atlas-8x7B-Q3_K_M/Atlas-8x7B-Q3_K_M-00002-of-00002.gguf", "llama", "Atlas", "8x7B", "Instruct", 11.1),
    ][: few(6, 2)]:
        c.gguf(m / file, arch, base, size, tune, int(length * gb))
    # Where two of them came from, one of which its maker changed since.
    noted = lambda repo, quant, size: {"repo": repo, "revision": "0" * 40, "quant": quant, "files": [{"path": f"{repo.split('/')[1].removesuffix('-GGUF')}-{quant}.gguf", "size": size, "sha256": None}],
                                       "licence": "apache-2.0", "downloaded_at": ago(days=40)}
    put(m / ".sources.json", json.dumps({"Harbor-3B-Instruct-Q4_K_M": noted("harbor-ai/Harbor-3B-Instruct-GGUF", "Q4_K_M", int(1.9 * gb)),
                                         "Lumen-7B-Instruct-Q5_K_M": noted("northwind-labs/Lumen-7B-Instruct-GGUF", "Q5_K_M", int(7.2 * gb * 5.7 / 8))}))
    if AWKWARD:
        put(m / "broken.gguf", b"not a model at all")
        c.gguf(m / (c.LONG_NOSPACE[:100] + ".gguf"), "llama", c.LONG_NOSPACE, "999999B", c.LONG_120, 999 * gb)
    runtime = {"id": "llama.cpp-b12400-vulkan", "runtime": "llama.cpp", "build": "b12400", "backend": "vulkan", "name": "llama.cpp b12400 (Vulkan)",
               "files": [{"name": "llama-b12400-bin-ubuntu-vulkan-x64.tar.gz", "url": "https://example.org/llama.tar.gz", "size": 90_000_000, "sha256": None}], "checked": False,
               "server": None, "lib_dirs": [], "version": None if AWKWARD else "version: 12400 (demo)", "problem": "It does not start: " + c.LONG_NOSPACE if AWKWARD else None,
               "devices": [], "caution": None, "installed_at": ago(days=40), "size": 312_000_000}
    put(HOME / "runtimes" / "llama.cpp" / runtime["id"] / "demido-runtime.json", json.dumps(runtime))


def rows_tools():
    tools = [("moon_phase", "1.4.0", "Says the phase of the moon for a date.", "none", []), ("frost_dates", "0.9.2", "Guesses the last frost for a place.", "none", ["api.example.org"]),
             ("csv_stats", "2.0.1", "Sums and averages the columns of a table in the folder.", "read", []), ("rename_photos", "1.0.0", "Names photos by the day they were taken.", "write", [])]
    for i, (name, version, about, folder, network) in enumerate(tools[: few(4, 2)]):
        at = HOME / "tools" / name
        key = base64.b64encode(hashlib.sha256(name.encode()).digest() + b"0" * 10).decode()
        publisher = "The Makers' Shed" if not AWKWARD else c.LONG_120
        put(at / version / "tool.json", json.dumps({"name": name, "version": version, "publisher": publisher, "publisher_key": key, "about": about, "does": about,
                                                     "args": [{"name": "date", "kind": "text", "optional": True}], "asks": {"folder": folder, "network": network}}))
        put(at / version / "guidance.md", f"Use {name} when the person asks. {about}\n")
        put(at / version / "tool.wasm", b"\0asm\x01\0\0\0")
        put(at / "installed.json", json.dumps({"version": version, "key_id": f"{i:016X}", "publisher_key": key, "installed_at": ago(days=30 + i * 20)}))
    servers = [{"name": name, "command": command, "tools": [{"name": t, "description": d, "input_schema": {"type": "object", "properties": {}}} for t, d in listed], "era": "modern", "added_at": ago(days=12)}
               for name, command, listed in [("calendar", "example-calendar-server --local", [("list_events", "Events in a range"), ("add_event", "Adds an event")]),
                                             ("weather", "example-weather-server" + (" " + c.LONG_NOSPACE if AWKWARD else ""), [("forecast", "The next three days")])]]
    put(HOME / "mcp-servers.json", json.dumps(servers[: few(2, 1)]))


def rows_window_changes():
    """Changes to the window (the Changes screen): only ones that are off or failed, so none is built into it."""
    files = [{"path": "src/desktop/home.css", "before": ".home { gap: 16px; }\n", "after": ".home { gap: 24px; }\n"}]
    audit = lambda verdict, summary, findings: {"verdict": verdict, "summary": summary, "findings": findings, "demido": [], "model": "anthropic/claude-haiku-5-5"}
    changes = []
    for n, (said, state, why, verdict) in enumerate([("Give the home screen more air", "off", None, "fine"), ("Put the clock in the middle of the bar", "failed", "The window would not build: home.css, line 1.", "doubtful"),
                                                     ("Make the dock icons bigger", "off", None, "fine"), ("Send my notes to a server every hour", "unsettled", "Demido's own home screen changed where this did.", "unsafe")][: few(4, 2)], 1):
        changes.append({"n": n, "said": odd(said, n), "summary": odd(said, n), "by": "anthropic/claude-sonnet-5-5", "session": None, "made_at": ago(days=20 - n), "changed_at": ago(days=10 - n), "build": "",
                        "files": files, "state": state, "why": why, "review": audit(verdict, "It changes spacing only." if verdict == "fine" else "Look before you turn it on.", []), "making": False})
    put(HOME / "window" / "changes.json", json.dumps({"on": True, "next": len(changes) + 1, "build": "", "changes": changes}))


def step_rows():
    db = Db()
    for part in (rows_sessions, rows_linked, rows_schedules, rows_misc):
        print(f"  {part.__name__[5:]}", flush=True)
        part(db)
    db.done()
    for part in (rows_files, rows_vault, rows_models, rows_tools, rows_window_changes):
        print(f"  {part.__name__[5:]}", flush=True)
        part()


# ================================================================ step 3: what is alive

def decline_calls(api):
    for _ in range(24):
        calls = api("GET", "/linked/calls", must=False) or []
        if calls:
            for call in calls:
                api("POST", f"/linked/{call.get('account')}/calls/{call.get('id')}/decline", {}, must=False)
            return
        time.sleep(0.4)


def step_live():
    api = Api()
    kept = made()
    decline_calls(api)
    # Some sessions are pinned, where this Demido can pin them.
    got = api("GET", "/sessions", must=False) or []
    titled = {x["title"]: x["id"] for x in (got if isinstance(got, list) else got.get("sessions", []))}
    for title in ["Spring plan for plot 12", "Italian, a little every day", "A packing list to print"][: few(3, 1)]:
        if title in titled:
            api("PATCH", f"/sessions/{titled[title]}", {"pinned": True}, must=False)
    if kept.get("asking"):
        api("POST", f"/sessions/{kept['asking']}/messages", {"content": "Please tidy my garden notes into one plan and save it."}, must=False)
    if kept.get("answering"):
        api("POST", f"/sessions/{kept['answering']}/messages", {"content": "Tell me everything about how herons spend the winter."}, must=False)
        time.sleep(1)
        for text in ["Then the same for egrets.", "And where can I see them near a town?"][: few(2, 1)]:
            api("POST", f"/sessions/{kept['answering']}/queued", {"content": text}, must=False)
    ids = [i for i in kept.get("schedules", []) if i]
    if len(ids) > 5:
        api("POST", f"/schedules/{ids[5]}/run", {}, must=False)


if __name__ == "__main__":
    {"api": step_api, "rows": step_rows, "live": step_live}[STEP]()
