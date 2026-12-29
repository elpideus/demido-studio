#!/usr/bin/env python3
"""The demo's two stand-ins of its own, on this computer (core/dev/demo/README.md).

    stand_ins.py providers PORT            core/dev/providers-stand-in.py, and a few things more
    stand_ins.py outside PORT CERT KEY     "the internet": the server is given it as its proxy

`outside` answers the market feeds, Hugging Face's search and llama.cpp's releases with made-up data, over TLS
with the demo's own certificate, and refuses every other address. It writes one line for each request, so that
the log shows that nothing left this computer.
"""
import importlib.util
import json
import math
import random
import ssl
import sys
import threading
import time
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

HOUR, DAY = 3600, 86400

# ---------------------------------------------------------------- providers

# Phrases the demo's own sessions say (seed.py), and what the model then does.
ASKS_FOR_A_YES = "tidy my garden notes into one plan"
ANSWERS_FOR_LONG = ("in full detail", "tell me everything")


def providers(port):
    spec = importlib.util.spec_from_file_location("stand", Path(__file__).resolve().parent.parent / "providers-stand-in.py")
    stand = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(stand)
    original, here, asked_once = stand.reply_for, threading.local(), set()

    def reply_for(body):
        here.slow = False
        said = json.dumps(body.get("messages", []), ensure_ascii=False).lower()
        wants_json = "response_format" in body or "format" in body.get("output_config", {}) or "reply with one json object" in said
        if wants_json:
            if ASKS_FOR_A_YES in said and ASKS_FOR_A_YES not in asked_once:
                asked_once.add(ASKS_FOR_A_YES)
                plan = "# Garden plan\n\n1. Mend the water butt lid.\n2. Sow broad beans under cover.\n3. Ask Tendai about the compost rota.\n"
                return json.dumps({"tool": "write_file", "args": {"path": "garden-plan.md", "content": plan}})
            return original(body)
        if any(p in said for p in ANSWERS_FOR_LONG):
            here.slow = True
            line = "This is a made-up answer that is still being written, so that the screen can be seen while a model works."
            return "## Still writing\n\n" + "\n\n".join(f"**Part {i}.** {line}" for i in range(1, 200))
        return original(body)

    class Handler(stand.Handler):
        def stream(self, events, pace=0.03):
            super().stream(events, 0.6 if getattr(here, "slow", False) else pace)

    stand.reply_for = reply_for
    print(f"Provider stand-ins on http://127.0.0.1:{port}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()


# ---------------------------------------------------------------- outside

PRICES = {"XBT": 84000, "BTC": 84000, "ETH": 3150, "SOL": 172, "XRP": 1.9, "ADA": 0.71, "XDG": 0.19, "DOGE": 0.19}


def price_at(name, t):
    """A price that depends only on the name and the moment: every ask, at every size of candle, agrees."""
    base = next((v for k, v in PRICES.items() if name.upper().startswith(k)), 40 + sum(map(ord, name)) % 220)
    seed = sum(map(ord, name))
    waves = sum(math.sin(t / (period * DAY) + seed * n) * size for n, (period, size) in enumerate(((97, .16), (23, .07), (6, .035), (1.3, .012), (.11, .005)), 1))
    return base * math.exp(waves + (t - time.time()) / (900 * DAY))


def candles(name, step, start, end, at_most=720):
    """[time, open, high, low, close, volume] from `start` to `end`, the oldest first."""
    last = int(end // step * step)
    first = max(int(start // step * step), last - (at_most - 1) * step)
    out = []
    for t in range(first, last + 1, step):
        o, c = price_at(name, t), price_at(name, min(t + step, time.time()))
        r = random.Random(f"{name}{t}{step}")
        out.append([t, o, max(o, c) * (1 + r.random() * .006), min(o, c) * (1 - r.random() * .006), c, 20 + r.random() * 900])
    return out


def iso(t):
    return datetime.fromtimestamp(t, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")


HUB = [
    ("northwind-labs/Lumen-7B-Instruct-GGUF", 7_200_000_000, 412_000, 1310, "llama", "apache-2.0", "text-generation"),
    ("harbor-ai/Harbor-3B-Instruct-GGUF", 3_100_000_000, 188_500, 640, "qwen3", "apache-2.0", "text-generation"),
    ("quill-works/Quill-14B-Instruct-GGUF", 14_200_000_000, 97_300, 511, "qwen3", "mit", "text-generation"),
    ("pebble/Pebble-1B-GGUF", 1_050_000_000, 2_400_000, 220, "gemma3", "gemma", "text-generation"),
    ("lantern/Lantern-Vision-4B-GGUF", 4_300_000_000, 76_100, 388, "gemma3", "apache-2.0", "image-text-to-text"),
    ("atlas-collective/Atlas-8x7B-MoE-GGUF", 46_700_000_000, 31_900, 702, "llama", "apache-2.0", "text-generation"),
    ("sakura-jp/Kotoba-7B-日本語-GGUF", 7_400_000_000, 12_800, 96, "qwen3", "apache-2.0", "text-generation"),
    ("tiny-lab/Mote-270M-GGUF", 270_000_000, 0, 0, "gemma3", "mit", "text-generation"),
]

# What a first start offers, which is asked for by name and is in no search.
FIRST = [(f"Qwen/Qwen3-{size}-GGUF", int(float(size[:-1]) * 1_000_000_000), 900_000, 2100, "qwen3", "apache-2.0", "text-generation") for size in ("0.6B", "1.7B", "4B")]


def hub_model(row, detail=False):
    name, params, downloads, likes, arch, licence, kind = row
    out = {"id": name, "author": name.split("/")[0], "downloads": downloads, "likes": likes, "trendingScore": likes / 40,
           "lastModified": iso(time.time() - (sum(map(ord, name)) % 200) * DAY), "gated": False, "pipeline_tag": kind,
           "tags": ["gguf", "conversational"], "cardData": {"license": licence},
           "gguf": {"total": params, "architecture": arch, "context_length": 131072}}
    if detail:
        stem = name.split("/")[1].removesuffix("-GGUF")
        files = [{"rfilename": "README.md", "size": 900}]
        files += [{"rfilename": f"{stem}-{q}.gguf", "size": int(params * bits / 8)} for q, bits in (("Q3_K_M", 3.9), ("Q4_K_M", 4.85), ("Q5_K_M", 5.7), ("Q6_K", 6.6), ("Q8_0", 8.5))]
        out.update(siblings=files, sha="0" * 40)
    return out


CARD = """# A made-up model card

This model does not exist. It is written by the demo's stand-in.

| Task | Score |
| --- | --- |
| Summaries | 71 |
| Code | 64 |

```python
print("hello from a model that is not there")
```
"""


def releases():
    tag, names = "b12400", []
    for system in ("ubuntu-{}-x64.tar.gz", "win-{}-x64.zip"):
        names += [system.format(k) for k in ("cuda-13.5", "cuda-12.8", "cuda-12.4", "vulkan", "cpu")]
    names += ["ubuntu-x64.tar.gz", "macos-arm64.tar.gz"]
    assets = [{"name": f"llama-{tag}-bin-{n}", "size": 90_000_000, "browser_download_url": f"https://github.com/ggml-org/llama.cpp/releases/download/{tag}/llama-{tag}-bin-{n}"} for n in names]
    assets += [{"name": f"cudart-llama-bin-ubuntu-cuda-13.5-x64.tar.gz", "size": 410_000_000, "browser_download_url": f"https://github.com/ggml-org/llama.cpp/releases/download/{tag}/cudart-llama-bin-ubuntu-cuda-13.5-x64.tar.gz"}]
    return {"tag_name": tag, "assets": assets}


def answer(host, path, query):
    """What a known address says: (status, body), or None when the demo has nothing there."""
    one = lambda k, d="": query.get(k, [d])[0]
    now = time.time()
    if host == "api.kraken.com" and path == "/0/public/OHLC":
        pair, step = one("pair"), int(one("interval", "60")) * 60
        rows = [[t, f"{o:.5f}", f"{h:.5f}", f"{l:.5f}", f"{c:.5f}", f"{c:.5f}", f"{v:.3f}", 10] for t, o, h, l, c, v in candles(pair, step, 0, now)]
        return 200, {"error": [], "result": {pair: rows, "last": int(now)}}
    if host == "api.exchange.coinbase.com" and path.startswith("/products/"):
        name, step = path.split("/")[2], int(one("granularity", "3600"))
        when = lambda k, d: datetime.fromisoformat(one(k).replace("Z", "+00:00")).timestamp() if one(k) else d
        end = min(when("end", now), now)
        rows = candles(name, step, when("start", end - 300 * step), end, 300)
        return 200, [[t, l, h, o, c, v] for t, o, h, l, c, v in reversed(rows)]
    if host == "api.frankfurter.dev" and path.startswith("/v1/"):
        first = datetime.fromisoformat(path[4:].split("..")[0]).replace(tzinfo=timezone.utc)
        first = max(first, datetime.now(timezone.utc) - timedelta(days=1500))
        base, to = one("base", "EUR"), one("symbols", "USD")
        level = {"USD": 1.09, "GBP": .85, "CHF": .94, "JPY": 162}.get(to, 1.1) if base == "EUR" else (149 if to == "JPY" else 1.27)
        rates, day = {}, first
        while day <= datetime.now(timezone.utc):
            if day.weekday() < 5:
                rates[day.strftime("%Y-%m-%d")] = {to: round(level * math.exp(math.sin(day.timestamp() / (60 * DAY)) * .04 + math.sin(day.timestamp() / (7 * DAY)) * .008), 4)}
            day += timedelta(days=1)
        return 200, {"base": base, "rates": rates}
    if host == "api.tiingo.com":
        if path == "/tiingo/utilities/search":
            return 200, [{"ticker": t, "name": n, "assetType": "Stock", "isActive": True} for t, n in (("EXMPL", "Example Holdings"), ("DEMO", "Demo Industries"), ("HRN", "Heron Instruments"))]
        if path == "/iex/":
            return 200, [{"ticker": t.upper(), "tngoLast": price_at(t.upper(), now)} for t in one("tickers").split(",")]
        ticker = path.rstrip("/").split("/")[-2].upper()
        every = one("resampleFreq", "daily")
        step = {"daily": DAY, "weekly": 7 * DAY, "5min": 300, "15min": 900, "30min": 1800, "1hour": HOUR, "4hour": 4 * HOUR}.get(every, DAY)
        start = datetime.fromisoformat(one("startDate", "2025-01-01")).replace(tzinfo=timezone.utc).timestamp()
        return 200, [{"date": iso(t), "open": o, "high": h, "low": l, "close": c, "volume": int(v * 1000)} for t, o, h, l, c, v in candles(ticker, step, start, now, 900) if datetime.fromtimestamp(t, timezone.utc).weekday() < 5 or step >= 7 * DAY]
    if host == "huggingface.co":
        if path == "/api/models":
            words = one("search").lower()
            return 200, [hub_model(r) for r in HUB if words in r[0].lower()]
        if path.startswith("/api/models/"):
            row = next((r for r in HUB + FIRST if r[0] == path[len("/api/models/"):]), None)
            return (200, hub_model(row, True)) if row else (404, {"error": "Repository not found"})
        if path.endswith("/README.md"):
            return 200, CARD
    if host == "api.github.com" and path.startswith("/repos/ggml-org/llama.cpp/releases/"):
        return 200, releases()
    return None


KNOWN = ("api.kraken.com", "api.exchange.coinbase.com", "api.frankfurter.dev", "api.tiingo.com", "huggingface.co", "api.github.com")


def said(line):
    print(line, flush=True)


class Inside(BaseHTTPRequestHandler):
    """The requests inside a tunnel the proxy opened for a known address."""
    protocol_version = "HTTP/1.1"
    host = ""

    def log_message(self, *_):
        pass

    def do_GET(self):
        url = urlparse(self.path)
        try:
            got = answer(self.host, url.path, parse_qs(url.query))
        except (ValueError, IndexError) as e:
            got = 400, {"error": str(e)}
        said(f"{'served' if got else 'nothing'} {self.host}{url.path}")
        status, body = got or (404, {"error": "the demo has nothing here"})
        data = body.encode() if isinstance(body, str) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("content-type", "text/plain" if isinstance(body, str) else "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class Outside(BaseHTTPRequestHandler):
    tls = None

    def log_message(self, *_):
        pass

    def do_CONNECT(self):
        host = self.path.rsplit(":", 1)[0]
        self.close_connection = True
        if host not in KNOWN:
            said(f"refused {self.path}")
            return self.send_error(403, "nothing leaves this computer in the demo")
        self.send_response(200, "Connection established")
        self.end_headers()
        try:
            with self.tls.wrap_socket(self.connection, server_side=True) as inside:
                type("For", (Inside,), {"host": host})(inside, self.client_address, self.server)
        except (ssl.SSLError, OSError) as e:
            said(f"broken {host}: {e}")

    def refused(self):
        said(f"refused {self.command} {self.path}")
        self.send_error(403, "nothing leaves this computer in the demo")

    do_GET = do_POST = do_PUT = do_HEAD = do_DELETE = refused


def outside(port, cert, key):
    Outside.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    Outside.tls.load_cert_chain(cert, key)
    Outside.tls.set_alpn_protocols(["http/1.1"])
    said(f"The demo's outside on http://127.0.0.1:{port}")
    ThreadingHTTPServer(("127.0.0.1", port), Outside).serve_forever()


if __name__ == "__main__":
    what, port = sys.argv[1], int(sys.argv[2])
    providers(port) if what == "providers" else outside(port, sys.argv[3], sys.argv[4])
