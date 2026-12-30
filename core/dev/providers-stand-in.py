#!/usr/bin/env python3
"""Stand-ins for Anthropic, Gemini and OpenRouter, and for the search services Brave, Exa and Tavily, on this
computer: to try Demido's providers and searches with a key without a key or money.

    python3 core/dev/providers-stand-in.py 8455 &
    DEMIDO_DEV_PROVIDERS=http://127.0.0.1:8455 DEMIDO_VAULT=file DEMIDO_HOME=/tmp/demido-trial \\
        core/target/debug/demido serve --listen 127.0.0.1:7399 --ui-dir apps/web/dist

Only a development build listens to DEMIDO_DEV_PROVIDERS. DEMIDO_VAULT=file keeps the trial's keys out of
the system keyring. Any key works here, and a key that starts with "bad" is refused, as a real provider
refuses one it does not know. Each answer says what it was asked, so a trial shows what Demido sent. An answer to
something asked "slowly" comes a word every 0.3 s. With STAND_IN_KEEP=<file>, each request's body is kept there.

The shapes are the ones the providers' own documentation shows (docs/research/18-keys-and-providers.md, and
docs/research/30-search-with-a-key.md for the search services). Their results point at pages that do not
exist (example.org): a trial shows what was asked and what was counted, not real pages.
Nothing here reaches the internet.
"""
import json
import os
import re
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ANTHROPIC_MODELS = [
    {"id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "max_input_tokens": 1_000_000, "max_tokens": 128_000,
     "capabilities": {"image_input": {"supported": True}, "structured_outputs": {"supported": True},
                      "thinking": {"supported": True, "types": {"adaptive": {"supported": True}, "enabled": {"supported": False}}},
                      "effort": {"supported": True, "low": {"supported": True}, "medium": {"supported": True}, "high": {"supported": True}, "xhigh": {"supported": True}, "max": {"supported": True}}}},
    {"id": "claude-sonnet-5-5", "display_name": "Claude Sonnet 5.5", "max_input_tokens": 1_000_000, "max_tokens": 128_000,
     "capabilities": {"image_input": {"supported": True}, "structured_outputs": {"supported": True},
                      "thinking": {"supported": True, "types": {"adaptive": {"supported": True}}},
                      "effort": {"supported": True, "low": {"supported": True}, "medium": {"supported": True}, "high": {"supported": True}, "xhigh": {"supported": True}, "max": {"supported": True}}}},
    {"id": "claude-haiku-5-5", "display_name": "Claude Haiku 5.5", "max_input_tokens": 1_000_000, "max_tokens": 128_000,
     "capabilities": {"thinking": {"supported": True, "types": {"adaptive": {"supported": True}}},
                      "effort": {"supported": True, "low": {"supported": True}, "medium": {"supported": True}, "high": {"supported": True}, "xhigh": {"supported": True}, "max": {"supported": True}}}},
]
OPENROUTER_MODELS = [
    {"id": "meta-llama/llama-3.3-70b-instruct:free", "name": "Meta: Llama 3.3 70B Instruct (free)", "context_length": 131072,
     "pricing": {"prompt": "0", "completion": "0"}, "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
     "supported_parameters": ["max_tokens", "temperature", "response_format"]},
    {"id": "google/gemini-3.5-flash", "name": "Google: Gemini 3.5 Flash", "context_length": 1048576,
     "pricing": {"prompt": "0.0000015", "completion": "0.0000075"}, "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]},
     "supported_parameters": ["reasoning", "response_format"], "reasoning": {"supported_efforts": ["high", "medium", "low", "minimal"], "mandatory": True}},
    {"id": "qwen/qwen3-235b-a22b", "name": "Qwen: Qwen3 235B A22B", "context_length": 131072,
     "pricing": {"prompt": "0.00000013", "completion": "0.0000006"}, "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
     "supported_parameters": ["reasoning", "response_format"]},
]
GEMINI_MODELS = ["gemini-3.8-flash", "gemini-3.5-flash-lite", "gemini-2.5-flash", "gemini-3.8-flash-tts", "gemini-embedding-2"]


def asked_about(body):
    """The last thing the person said, shortened: what the stand-in answers about."""
    last = next((m.get("content", "") for m in reversed(body.get("messages", [])) if m.get("role") == "user"), "")
    # A message with pictures: its words (OpenAI's text parts, Anthropic's text blocks), not the pictures' bytes.
    if isinstance(last, list):
        words = [p.get("text", "") for p in last if isinstance(p, dict) and p.get("type") == "text"]
        last = "\n".join(words) + f"\n(with {sum(1 for p in last if isinstance(p, dict) and p.get('type') in ('image', 'image_url'))} picture(s))"
    return last.strip().splitlines()[-1][:120] if last.strip() else "(nothing)"


# What install_theme gives back: once one is there, the theme was installed or could not be. (A no from the person
# ends the request in Demido itself.)
THEME_DONE = ("Added, and in use now", "is not a theme", "not one the person gave", "is one of Demido's own themes", "there is no theme")


# The page the stand-in writes for "make me an app": a counter that keeps its count with Demido and says every fifth.
COUNTER_PAGE = """<!doctype html><html><head><meta charset="utf-8"><title>Counter</title><style>
body { margin: 0; display: grid; place-items: center; height: 100vh; background: var(--d-color-bg-canvas); color: var(--d-color-text-primary); font-family: var(--d-font-family-sans); }
.card { display: grid; gap: 12px; justify-items: center; padding: 28px 36px; border-radius: var(--d-radius-lg); background: var(--d-color-bg-surface); }
button { padding: 8px 18px; border: 0; border-radius: var(--d-radius-md); background: var(--d-color-accent-base); color: var(--d-color-accent-on); font: inherit; cursor: pointer; }
#n { font-size: 56px; font-variant-numeric: tabular-nums; }
p { margin: 0; color: var(--d-color-text-secondary); font-size: 13px; }
</style></head><body><div class="card"><div id="n">0</div><button id="more">Count</button><p id="said"></p></div><script>
(async () => {
  const store = await demido.use('storage');
  const notify = await demido.use('notify');
  let n = store ? ((await store.get('n')) || 0) : 0;
  const show = () => { document.getElementById('n').textContent = n; };
  show();
  document.getElementById('more').onclick = async () => { n++; show(); if (store) await store.set('n', n); if (notify && n % 5 === 0) notify.show(n + ' counted.'); };
  document.getElementById('said').textContent = store ? 'Kept by Demido' : 'Not kept: storage was not granted';
})();
</script></body></html>"""


def since(body, words):
    """The last message of the person's that has these words (as `re.search` finds them), and what tools gave after it."""
    texts = [(m.get("role"), m["content"] if isinstance(m.get("content"), str) else json.dumps(m.get("content"), ensure_ascii=False)) for m in body.get("messages", [])]
    for i in range(len(texts) - 1, -1, -1):
        found = texts[i][0] == "user" and "<result>" not in texts[i][1] and re.search(words, texts[i][1])
        if found:
            return found, [t for role, t in texts[i + 1:] if role == "user" and "<result>" in t]
    return None, []


def window_step(body):
    """The next step of a change to the window the person asked for with "Change this", or None."""
    msgs = body.get("messages", [])
    person = next((m.get("content", "") for m in msgs if m.get("role") == "user" and "change_window" in str(m.get("content", ""))), "")
    if not isinstance(person, str) or not person:
        return None
    whole = json.dumps(msgs)
    if "Changed src/" in whole or "is ready (change " in whole or whole.count("does not compile") >= 2 or "is not in src/" in whole:
        return None
    # The person's own words, before what the window says of it: a decision has the list of the tools before them.
    words = next(iter(re.findall(r"([^\n]+)\n\n\(I (?:pointed at|asked for) this", person)), person.strip().splitlines()[0]).strip()
    at = re.search(r"It is written at (src/[^ ,:]+):(\d+)", person)
    part = re.search(r"window: [^,“]+, “([^”]+)”", person)
    # "Make it again" (the window of changes): no part was pointed at, so the words between the first quotes are looked for.
    quoted = re.findall("“([^”]+)”", words)
    if not at and "Make it again on the window as it is now" in person and len(quoted) == 2:
        given = "\n".join(str(m.get("content")) for m in msgs if m.get("role") == "user" and "<result>" in str(m.get("content")))
        at = re.search(r"^(src/[^ ,:]+):(\d+): .*" + re.escape(quoted[0]), given, re.M)
        if not at:
            return None if "find_in_window" in json.dumps([m for m in msgs if m.get("role") == "assistant"]) else {"tool": "find_in_window", "args": {"words": quoted[0]}}
        part = re.match("(.*)", quoted[0])
    if not at:
        return None
    path, line = at.group(1), int(at.group(2))
    if "lines " + str(max(1, line - 4)) + " to" not in whole and f"{path}, lines" not in whole:
        return {"tool": "read_window_file", "args": {"path": path, "from_line": max(1, line - 4)}}
    low = words.lower()
    named = re.search(r"(?:call it|rename it to|say)\s+[“\"']([^”\"']+)[”\"']", words, re.I)
    if named and part:
        return {"tool": "change_window", "args": {"path": path, "said": words, "find": part.group(1), "replace": named.group(1), "summary": f"(Stand-in) It now says “{named.group(1)}”."}}
    if part and any(w in low for w in ("corner", "bottom", "move")):
        label = part.group(1).replace('"', '\\"')
        rule = f'[aria-label="{label}"] {{ position: fixed; inset: auto 20px 20px auto; z-index: 50; }}\n'
        return {"tool": "change_window", "args": {"path": "src/styles/changes.css", "said": words, "text": rule, "summary": f"(Stand-in) Moved “{part.group(1)}” to the bottom right corner."}}
    return None


def reply_for(body):
    """A decision when one is asked for (a JSON shape, or the tools' question), else an answer."""
    wants_json = "response_format" in body or "output_config" in body and "format" in body.get("output_config", {})
    last = json.dumps(body.get("messages", [])[-1:])
    if wants_json or "Reply with one JSON object" in last:
        # A theme looked at (DECISIONS I7): a verdict by what its CSS plainly does, so that a trial sees one come back.
        whole = json.dumps(body)
        if "You look at a theme for Demido Studio" in whole:
            css = whole.split("<css>")[1].split("</css>")[0] if "<css>" in whole else ""
            bad = [r for r in ("display: none", "display:none", "content:", "pointer-events: none", "opacity: 0") if r in css]
            if bad:
                return json.dumps({"verdict": "unsafe", "summary": "(Stand-in) Its CSS has " + ", ".join(bad) + " on parts of Demido.", "findings": [f"(Stand-in) {b} in its CSS" for b in bad]})
            return json.dumps({"verdict": "fine", "summary": "(Stand-in) Colours and a layout; nothing that hides anything.", "findings": []})
        # An app looked at (DECISIONS I15): a verdict by what its page plainly does.
        if "You look at an app for Demido Studio" in whole:
            bad = [r for r in ("eval(", "top.location", "document.cookie") if r in whole]
            if bad:
                return json.dumps({"verdict": "unsafe", "summary": "(Stand-in) Its page has " + ", ".join(bad) + ".", "findings": [f"(Stand-in) {b} in its page" for b in bad]})
            return json.dumps({"verdict": "fine", "summary": "(Stand-in) A small page that does what its name says.", "findings": []})
        # A change to the window looked at (DECISIONS I23): a verdict by what it plainly adds.
        if "You look at a change to the code of Demido Studio's window" in whole:
            bad = [r for r in ("/permission", "eval(", "document.cookie") if r in whole]
            if bad:
                return json.dumps({"verdict": "unsafe", "summary": "(Stand-in) The change has " + ", ".join(bad) + ".", "findings": [f"(Stand-in) {b} in the change" for b in bad]})
            return json.dumps({"verdict": "fine", "summary": "(Stand-in) It changes what the person asked for, and nothing else.", "findings": []})
        # A change to Demido's window, asked with "Change this" (DECISIONS I21): the message names change_window and says
        # where the part is written. Read it first, then change it: a "move … corner" adds a rule for the part's label to
        # src/styles/changes.css; "call it “…”" puts those words in place of the part's own in its file.
        said = json.dumps(body.get("messages", []))
        window = window_step(body)
        if window:
            return json.dumps(window)
        # "make me an app" in the person's message: make_app, once (DECISIONS I14); its page is asked for after.
        said = json.dumps(body.get("messages", []))
        if "make me an app" in said.lower() and "Made the app" not in said:
            return json.dumps({"tool": "make_app", "args": {"name": "Counter", "icon": "target", "asks": ["storage", "notify"], "description": "Counts, and keeps the count."}})
        # "my app “<name>”" with "change it" (the Apps window's own words): read, then changed, once.
        person, used = since(body, r"my app “([^”]+)” in Demido: read it, then change it")
        if person and len(used) < 2:
            return json.dumps({"tool": "change_app" if used else "read_app", "args": {"app": person.group(1)}})
        # "use the tool <name> with <JSON>": any tool at all, once for each time it is said; so a trial can have a model use
        # an MCP server's tool or a skill.
        person, used = since(body, r"use the tool [a-z0-9_]+")
        uses = re.findall(r"use the tool ([a-z0-9_]+)(?: with (\{.*?\})(?=[\s.,;]|$))?", person.string) if person else []
        if len(used) < len(uses):
            name, args = uses[len(used)]
            return json.dumps({"tool": name, "args": json.loads(args or "{}")})
        # "install this theme" in the person's message: install_theme from the message, once ("without an audit": not
        # looked at by a model).
        said = json.dumps(body.get("messages", []))
        if "install this theme" in said.lower() and not any(done in said for done in THEME_DONE):
            return json.dumps({"tool": "install_theme", "args": {"from": "message", **({"audit": "no"} if "without an audit" in said.lower() else {})}})
        # "search the web for <words>" in the person's message, before any result came back: a search, so that
        # a trial can see a search with a key go through a session. Once a result is in, no tool.
        said = json.dumps(body.get("messages", []))
        # "set the wallpaper to <what>": the wallpaper (DECISIONS I12), once, before it was answered.
        setter = "set the wallpaper to "
        if setter in said.lower() and "The wallpaper is now" not in said and "is not a wallpaper Demido knows" not in said:
            at = said.lower().index(setter) + len(setter)
            return json.dumps({"tool": "set_wallpaper", "args": {"wallpaper": said[at:].split("\\n")[0].split('"')[0].split("\\")[0].strip(" .?!")}})
        # "use the sign-ins <name>": the person's set of sign-ins (DECISIONS Z20), once, before it was answered.
        chooser = "use the sign-ins "
        if chooser in said.lower() and "from its next page" not in said and "no set of sign-ins" not in said:
            at = said.lower().index(chooser) + len(chooser)
            return json.dumps({"tool": "use_sign_ins", "args": {"name": said[at:].split("\\n")[0].split('"')[0].split("\\")[0].strip(" .?!")}})
        # "show me the page <address>": a page opened for the person (Z21), once, before it was answered.
        shower = "show me the page "
        if shower in said.lower() and "is open for the person" not in said and "could not be opened" not in said:
            at = said.lower().index(shower) + len(shower)
            address = said[at:].split("\\n")[0].split('"')[0].split(" ")[0].strip(" .?!")
            return json.dumps({"tool": "show_page", "args": {"url": address}})
        # "run the script <javascript>": a script of the model's own on the page (DECISIONS Z22), once, before it gave.
        runner = "run the script "
        if runner in said.lower() and said.lower().rfind(runner) > max(said.rfind("The script gave"), said.rfind("the script failed")):
            at = said.lower().rindex(runner) + len(runner)
            try:
                script = json.loads('"' + said[at:].split("\\n")[0].split('\\"')[0].rstrip("\\") + '"').strip()
            except ValueError:
                script = "document.title"
            return json.dumps({"tool": "run_script", "args": {"script": script}})
        # "look at the page log": what the page did (Z22), once, before it came back.
        if "look at the page log" in said.lower() and said.lower().rfind("look at the page log") > max(said.rfind("Requests of this tab"), said.rfind("has made no request")):
            return json.dumps({"tool": "page_log", "args": {}})
        # "open the page <address>": the browser (DECISIONS Z), once, before any page came back.
        opener = "open the page "
        if opener in said.lower() and "On the page, what can be pressed" not in said and "could not be opened" not in said:
            at = said.lower().index(opener) + len(opener)
            address = said[at:].split("\\n")[0].split('"')[0].split(" ")[0].strip(" .?!")
            return json.dumps({"tool": "open_page", "args": {"url": address}})
        marker = "search the web for "
        if marker in said.lower() and "Results for" not in said and "No search service" not in said:
            at = said.lower().index(marker) + len(marker)
            words = said[at:].split("\\n")[0].split('"')[0].strip(" .?!")[:80]
            return json.dumps({"tool": "search_web", "args": {"query": words}})
        return '{"tool": "none", "args": {}}'
    if "Write the app's whole page now" in last:
        # Changed: the same page with larger numbers, so that a trial sees which version it looks at.
        return COUNTER_PAGE.replace("font-size: 56px", "font-size: 120px") if since(body, "read it, then change it")[0] else COUNTER_PAGE
    return f"(Stand-in) You asked: “{asked_about(body)}”. This answer comes from core/dev/providers-stand-in.py, not from a real model."


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        sys.stderr.write("stand-in: " + fmt % args + "\n")

    def key(self):
        return self.headers.get("x-api-key") or (self.headers.get("authorization") or "").removeprefix("Bearer ").strip()

    def send_json(self, status, value):
        data = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def stream(self, events, pace=0.03):
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("transfer-encoding", "chunked")
        self.end_headers()
        for kind, data in events:
            line = (f"event: {kind}\n" if kind else "") + f"data: {data if isinstance(data, str) else json.dumps(data)}\n\n"
            chunk = line.encode()
            self.wfile.write(f"{len(chunk):x}\r\n".encode() + chunk + b"\r\n")
            self.wfile.flush()
            time.sleep(pace)
        self.wfile.write(b"0\r\n\r\n")

    def refuse_bad_key(self, provider):
        if not self.key().startswith("bad"):
            return False
        if provider == "anthropic":
            self.send_json(401, {"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}})
        else:
            self.send_json(401, {"error": {"code": 401, "message": "No auth credentials found"}})
        return True

    def search_results(self, query):
        return [
            {"title": f"Stand-in result about {query}", "url": "https://example.org/stand-in-1", "passage": f"A stand-in passage that mentions {query}. Nothing here is real."},
            {"title": "A second stand-in page", "url": "https://example.org/stand-in-2", "passage": "Another passage, from a page that does not exist."},
        ]

    def do_GET(self):
        provider = self.path.strip("/").split("/")[0]
        if self.path.startswith("/brave/res/v1/llm/context"):
            if not self.headers.get("x-subscription-token") or self.headers.get("x-subscription-token").startswith("bad"):
                return self.send_json(401, {"type": "ErrorResponse", "error": {"code": "SUBSCRIPTION_TOKEN_INVALID", "status": 401}})
            from urllib.parse import parse_qs, urlparse
            query = parse_qs(urlparse(self.path).query).get("q", [""])[0]
            hits = self.search_results(query)
            return self.send_json(200, {"grounding": {"generic": [{"url": h["url"], "title": h["title"], "snippets": [h["passage"]]} for h in hits], "map": []},
                                        "sources": {h["url"]: {"title": h["title"], "hostname": "example.org", "age": ["Monday, November 16, 2026", "2026-11-16", "7 days ago", "2026-11-16T08:00:00Z"]} for h in hits}})
        if provider != "openrouter" and self.refuse_bad_key(provider):
            return
        if self.path.startswith("/anthropic/v1/models"):
            return self.send_json(200, {"data": ANTHROPIC_MODELS, "has_more": False, "last_id": ANTHROPIC_MODELS[-1]["id"]})
        if self.path == "/openrouter/models":
            return self.send_json(200, {"data": OPENROUTER_MODELS})
        if self.path == "/openrouter/key":
            if self.refuse_bad_key("openrouter"):
                return
            return self.send_json(200, {"data": {"label": "stand-in", "limit": 20.0, "limit_remaining": 18.75, "limit_reset": "monthly", "usage_monthly": 1.25,
                                                 "is_free_tier": False, "free_model_daily_requests": {"used": 3, "limit": 1000, "remaining": 997}}})
        if self.path == "/gemini/models":
            return self.send_json(200, {"object": "list", "data": [{"id": f"models/{m}", "object": "model", "owned_by": "google"} for m in GEMINI_MODELS]})
        self.send_json(404, {"error": {"message": f"nothing at {self.path}"}})

    def do_POST(self):
        provider = self.path.strip("/").split("/")[0]
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"{}")
        # STAND_IN_KEEP=<file>: each request's body, a line of JSON each, for a trial to read what was sent.
        if os.environ.get("STAND_IN_KEEP"):
            with open(os.environ["STAND_IN_KEEP"], "a") as kept:
                kept.write(json.dumps({"path": self.path, "body": body}) + "\n")
        if self.refuse_bad_key(provider):
            return
        if self.path == "/exa/search":
            hits = self.search_results(body.get("query", ""))
            return self.send_json(200, {"requestId": "stand-in", "results": [{"title": h["title"], "url": h["url"], "publishedDate": "2026-11-18T00:00:00.000Z", "highlights": [h["passage"]]} for h in hits],
                                        "costDollars": {"total": 0.004}, "searchTime": 100})
        if self.path == "/tavily/search":
            hits = self.search_results(body.get("query", ""))
            return self.send_json(200, {"query": body.get("query", ""), "answer": None, "images": [], "response_time": 0.5, "usage": {"credits": 1}, "request_id": "stand-in",
                                        "results": [{"title": h["title"], "url": h["url"], "content": h["passage"], "score": 0.8, "published_date": "Tue, 17 Nov 2026 17:00:00 GMT"} for h in hits]})
        text = reply_for(body)
        words = [w + " " for w in text.split(" ")]
        # "slowly" in what the person asked: a word every 0.3 s, so that a trial can send something while it answers
        # (DECISIONS L25). A decision is never slow.
        pace = 0.3 if "slowly" in asked_about(body).lower() and not text.startswith("{") else 0.03
        if self.path == "/anthropic/v1/messages":
            thinks = body.get("thinking", {}).get("type") in ("adaptive", "enabled")
            events = [("message_start", {"type": "message_start", "message": {"id": "msg_stand_in", "usage": {"input_tokens": 1200, "cache_creation_input_tokens": 300, "cache_read_input_tokens": 0, "output_tokens": 1}}})]
            if thinks:
                events += [("content_block_start", {"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}}),
                           ("content_block_delta", {"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "(Stand-in thinking.) "}})]
            events += [("content_block_delta", {"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": w}}) for w in words]
            events += [("message_delta", {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 40 + len(words)}}), ("message_stop", {"type": "message_stop"})]
            return self.stream(events, pace)
        if self.path in ("/openrouter/chat/completions", "/gemini/chat/completions"):
            free = str(body.get("model", "")).endswith(":free")
            cost = None if provider == "gemini" or free else round(0.00002 * (40 + len(words)), 6)
            events = [(None, {"id": "gen-stand-in", "choices": [{"index": 0, "delta": {"content": w}}]}) for w in words]
            events += [(None, {"id": "gen-stand-in", "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}),
                       (None, {"id": "gen-stand-in", "choices": [], "usage": {"prompt_tokens": 1500, "completion_tokens": 40 + len(words), "total_tokens": 1540 + len(words), "cost": cost, "prompt_tokens_details": {"cached_tokens": 0}}}),
                       (None, "[DONE]")]
            return self.stream(events, pace)
        self.send_json(404, {"error": {"message": f"nothing at {self.path}"}})


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8455
    print(f"Provider stand-ins on http://127.0.0.1:{port}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
