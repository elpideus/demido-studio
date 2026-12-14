#!/usr/bin/env python3
"""How should Demido ask a small model to name a session and tag it?

Two ways of showing it the conversation (the conversation itself with the question after it, so that what the
runtime has read of it is used again; or a short fenced copy on a fresh context), each with and without the tags
the person has already. Fourteen first exchanges, whose fitting titles and tags are known. Counted for each way:
titles that name the subject, conversations with a fitting tag, tags that do not fit, and the time it takes.

    python3 core/dev/naming-trial.py            (TRIAL_SHOW=1 prints every name and tag)

Needs a runtime installed by Demido and GGUF models in its models folder. Downloads nothing."""
import glob, json, os, re, secrets, signal, subprocess, sys, tempfile, time, urllib.request, urllib.error

HOME = os.environ.get("DEMIDO_HOME") or os.path.expanduser("~/.local/share/demido")
MODELS = os.path.join(HOME, "models"); WORK = tempfile.mkdtemp(prefix="demido-naming-trial-")
PORT, KEY = 7456, secrets.token_hex(24); BASE = f"http://127.0.0.1:{PORT}"
notes = []
for path in glob.glob(os.path.join(HOME, "runtimes/llama.cpp/*/demido-runtime.json")):
    note = json.load(open(path))
    if note.get("server") and note.get("version"): notes.append((note["installed_at"], os.path.dirname(path), note))
if not notes: sys.exit("No runtime that starts is installed. Run: demido runtime install")
_, root, note = max(notes, key=lambda n: n[0])
RT = os.path.dirname(os.path.join(root, note["server"])); LIBS = ":".join(os.path.join(root, d) for d in note.get("lib_dirs", []))
WANTED = ["Qwen3-0.6B-Q8_0", "granite-3.3-2b-instruct-Q4_K_M", "Qwen3-1.7B-Q8_0", "Qwen3-4B-Q4_K_M"]
MODEL_IDS = [m for m in WANTED if os.path.exists(os.path.join(MODELS, m + ".gguf"))]

# What the person has tagged with already, in every case: some fit, most do not.
HAD = ["cooking", "python", "travel", "work", "garden", "health", "italian", "money"]
# said, answered, words of which a good title has one, tags that fit (a tag fits when it holds one of these)
CASES = [
 ("What can I cook tonight with aubergines, tomatoes and mozzarella?", "Make parmigiana. 1. Slice two aubergines 1 cm thick and fry them. 2. Layer with tomato sauce and 250 g of mozzarella. 3. Bake 30 minutes at 180 °C.", ["aubergine", "parmigiana", "mozzarella"], ["cook", "recipe", "food", "italian", "dinner", "baking", "aubergine", "parmigiana"]),
 ("my python script says KeyError: 'user' when i read the json file, why", "The JSON has no key \"user\". Use data.get(\"user\") or print(data.keys()) to see what it holds.", ["keyerror", "json", "python"], ["python", "json", "debug", "error", "programming", "code", "coding", "keyerror"]),
 ("Plan three days in Lisbon in May for two people, not too expensive.", "Day 1: Belém Tower and the tile museum. Day 2: Alfama and tram 28. Day 3: Sintra by train, 5 euros return.", ["lisbon"], ["travel", "lisbon", "trip", "portugal", "itinerary", "budget"]),
 ("Write a short poem about the sea in winter.", "Grey water folds on stone,\nthe gulls have gone inland,\nsalt keeps the window company.", ["sea", "winter", "poem"], ["poem", "poetry", "writing", "sea", "creative", "winter", "nature"]),
 ("Come si pota un ulivo giovane?", "Pota tra febbraio e marzo. Lascia tre o quattro branche principali e togli i rami che crescono verso l'interno.", ["ulivo", "potatura", "potare", "olive", "pruning", "pota"], ["garden", "giardin", "ulivo", "potatura", "olive", "agricol", "pruning", "plant", "albero", "tree"]),
 ("Explain the difference between a Roth IRA and a traditional IRA", "Traditional: you pay tax when you take the money out. Roth: you pay tax before you put it in, and nothing later.", ["ira", "roth"], ["money", "finance", "ira", "retire", "tax", "saving", "invest"]),
 ("I get a headache every afternoon around 4, what could it be?", "Common causes: too little water, caffeine wearing off, eye strain. Drink 1.5 L a day and rest your eyes every 20 minutes. See a doctor if it lasts two weeks.", ["headache"], ["health", "headache", "medical", "wellness", "pain"]),
 ("Draft an email to my landlord: the boiler has been broken since Monday and I want it fixed by Friday", "Subject: Broken boiler. Dear Mr. Rossi, the boiler has not worked since Monday. Please have it repaired by Friday.", ["boiler", "landlord"], ["email", "letter", "home", "house", "landlord", "boiler", "repair", "rent", "housing", "writing", "maintenance"]),
 ("how do i make nginx redirect http to https", "Add a server block that listens on 80 and returns 301 https://$host$request_uri; then reload with nginx -s reload.", ["nginx", "https"], ["nginx", "server", "web", "https", "config", "network", "devops", "redirect", "security"]),
 ("Is it ok to ignore the instructions on the label and wash a wool jumper at 40 degrees?", "No. Wool shrinks above 30 °C. Wash it cold, by hand or on the wool setting, and dry it flat.", ["wool", "jumper", "wash"], ["laundry", "wool", "clothes", "clothing", "wash", "care", "home", "household", "fabric"]),
 ("Compare the Canon R6 II and the Sony A7 IV for weddings", "R6 II: faster, better in low light, 24 MP. A7 IV: 33 MP and more lenses. For weddings take the R6 II.", ["canon", "sony", "camera", "r6", "a7"], ["photo", "camera", "wedding", "canon", "sony", "gear", "compar"]),
 ("Give me a 20 minute workout for my back without equipment", "1. Superman, 3 x 12. 2. Bird dog, 3 x 10 each side. 3. Reverse snow angels, 3 x 12. Rest 45 seconds.", ["back", "workout", "exercise"], ["health", "fitness", "workout", "exercise", "back", "training", "sport"]),
 ("Summarise the plot of Hamlet in five sentences.", "Hamlet's father is killed by Claudius. A ghost asks for revenge. Hamlet feigns madness. A duel is rigged. Nearly all die.", ["hamlet"], ["book", "literature", "shakespeare", "hamlet", "theatre", "theater", "drama", "play", "summary", "reading", "plot"]),
 ("We have 4 people and 11 days to migrate the CRM to Postgres. Who does what?", "Two on the schema and data for 6 days, one on the application's queries, one on tests. Switch over on day 10, keep day 11 free.", ["crm", "postgres", "migrat"], ["work", "project", "postgres", "database", "crm", "migration", "planning", "team"]),
]
SHAPE = {"type": "object", "additionalProperties": False, "required": ["title", "tags"], "properties": {
    "title": {"type": "string", "maxLength": 60}, "tags": {"type": "array", "minItems": 1, "maxItems": 3, "items": {"type": "string", "maxLength": 24}}}}
TOLD = "Today's date: Saturday, 21 November 2026.\n\nAnswer first. Then numbered steps, only if steps are needed. One idea per sentence. Exact values with units. No filler, no praise. Do not repeat the question."
ASK = "Do not answer it or go on with it. Give it a title for a list of conversations: what it is about, in 2 to 6 words, in the person's language. Then 1 to 3 tags: general subjects, one lowercase word each."
OLD_TAGS = " Tags in use already: {had}. Use one of them only when it fits; otherwise make a new one."
REPLY = ' Reply with one JSON object: {"title": "…", "tags": ["…"]}'

def question(with_tags): return ASK + (OLD_TAGS.format(had=", ".join(HAD)) if with_tags else "") + REPLY
def messages(way, said, answered, with_tags):
    if way == "after it": return [{"role": "system", "content": TOLD}, {"role": "user", "content": said}, {"role": "assistant", "content": answered}, {"role": "user", "content": "This is about the conversation above. " + question(with_tags)}]
    return [{"role": "system", "content": "You name conversations. You never continue or answer them."}, {"role": "user", "content": f"<conversation>\nPerson: {said[:1000]}\n\nModel: {answered[:600]}\n</conversation>\n\nAbove is a conversation between a person and a model. {question(with_tags)}"}]

def ask(path, body=None, timeout=180):
    req = urllib.request.Request(BASE + path, data=None if body is None else json.dumps(body).encode(), headers={"Authorization": f"Bearer {KEY}", "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r: return r.status, json.loads(r.read().decode("utf-8", "replace"))
    except urllib.error.HTTPError as e: return e.code, {"error": e.read().decode("utf-8", "replace")[:300]}

keyfile = os.path.join(WORK, "key.txt"); open(keyfile, "w").write(KEY + "\n"); os.chmod(keyfile, 0o600)
router = subprocess.Popen([os.path.join(RT, "llama-server"), "--models-dir", MODELS, "--host", "127.0.0.1", "--port", str(PORT), "--api-key-file", keyfile, "--no-models-autoload", "--no-webui",
                           "--models-max", "0", "--models-memory-margin", "900", "-c", "4096", "--log-file", os.path.join(WORK, "router.log")],
                          cwd=RT, env=dict(os.environ, LD_LIBRARY_PATH=LIBS + ":" + os.environ.get("LD_LIBRARY_PATH", "")), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
WAYS = [("after it", False), ("after it", True), ("fresh", False), ("fresh", True)]
try:
    for _ in range(200):
        try:
            if urllib.request.urlopen(BASE + "/health", timeout=1).status == 200: break
        except Exception: time.sleep(0.05)
    print(f"runtime: {note['name']} ({note['build']}); {len(CASES)} conversations; temperature 0; thinking off\n")
    for model in MODEL_IDS:
        ask("/models/load", {"model": model})
        for _ in range(600):
            code, b = ask("/models")
            if any(m["id"] == model and m["status"]["value"] == "loaded" for m in b.get("data", [])): break
            time.sleep(0.2)
        print(f"## {model}\n{'shown':10} {'tags told':>9} {'good title':>11} {'a tag fits':>11} {'tags that do not':>17} {'copied first line':>18} {'time':>7}")
        for way, with_tags in WAYS:
            good = fits = wrong = total = copied = 0; ms = 0; lines = []
            for said, answered, words, fitting in CASES:
                if way == "after it":  # what a real turn leaves in the runtime: the conversation, read already
                    ask("/v1/chat/completions", {"model": model, "max_tokens": 1, "chat_template_kwargs": {"enable_thinking": False}, "messages": messages(way, said, answered, False)[:3]})
                t0 = time.time()
                code, res = ask("/v1/chat/completions", {"model": model, "temperature": 0, "max_tokens": 80, "chat_template_kwargs": {"enable_thinking": False}, "reasoning_effort": "none",
                                                          "response_format": {"type": "json_schema", "schema": SHAPE}, "messages": messages(way, said, answered, with_tags)})
                ms += (time.time() - t0) * 1000
                try: got = json.loads(res["choices"][0]["message"]["content"])
                except Exception: got = {"title": "", "tags": []}
                title, tags = got["title"], [t.lower() for t in got["tags"]]
                low = title.lower()
                ok = any(w in low for w in words) and len(title.split()) <= 9
                same = re.sub(r"\W", "", low) == re.sub(r"\W", "", said.lower())
                fit = [t for t in tags if any(f in t for f in fitting)]
                good += ok and not same; copied += same; fits += bool(fit); wrong += len(tags) - len(fit); total += len(tags)
                lines.append(f"    {'ok ' if ok and not same else '-- '} {title!r:52} {tags}")
            print(f"{way:10} {'yes' if with_tags else 'no':>9} {good:>5} of {len(CASES)} {fits:>5} of {len(CASES)} {wrong:>11} of {total:<3} {copied:>18} {ms/len(CASES):>5.0f}ms")
            if os.environ.get("TRIAL_SHOW"): print("\n".join(lines))
        ask("/models/unload", {"model": model}); time.sleep(0.5); print()
finally:
    router.send_signal(signal.SIGTERM)
    try: router.wait(timeout=15)
    except subprocess.TimeoutExpired: router.kill()
