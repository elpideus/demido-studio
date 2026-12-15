#!/usr/bin/env python3
"""Can a small model write a Mermaid chart, and what must it be told? (DECISIONS L34, research note 62)

Fourteen requests that want a chart (of ten kinds, two in Italian) and ten that do not, most with the same words in
them, asked twice of each of the four test models, through `demido ask` in a scratch home: with the form Demido shows
(`tools.charts` on) and without. Counted: answers with a chart, charts that can be drawn (`demido chart`), those that
had to be mended or written again, those of the right kind that hold the request's own words, and charts nobody asked
for.

    DEMIDO_BIN=core/target/debug/demido python3 core/dev/chart-trial.py [out.json]

Needs a runtime installed by Demido and the test models. Downloads nothing; the internet tools are off."""
import json, os, re, shutil, sqlite3, subprocess, sys, tempfile, time, collections, urllib.request

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
D = os.path.abspath(os.environ.get("DEMIDO_BIN") or os.path.join(REPO, "core/target/debug/demido"))
REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
OUT = sys.argv[1] if len(sys.argv) > 1 else None
MODELS = [m for m in ["Qwen3-0.6B-Q8_0", "granite-3.3-2b-instruct-Q4_K_M", "Qwen3-1.7B-Q8_0", "Qwen3-4B-Q4_K_M"] if os.path.exists(f"{REAL}/models/{m}.gguf")]
# TRIAL_MODELS=4B: only the models whose names hold one of these.
MODELS = [m for m in MODELS if not os.environ.get("TRIAL_MODELS") or any(w in m for w in os.environ["TRIAL_MODELS"].split(","))]

def a_game():
    """A game on the graphics card (the person plays on this computer): the trial gives the card back."""
    try: apps = subprocess.run(["nvidia-smi", "--query-compute-apps=process_name", "--format=csv,noheader"], capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.TimeoutExpired): return None
    return next((a for a in apps.splitlines() if a.strip().lower().endswith(".exe") or "gamescope" in a or "steam" in a.lower()), None)
PORT = 7396

# asked, the chart's first word when it is the right kind, words a chart of it has (most of them must be there)
CHART = [
 ("Draw a flowchart of how to make tea (with milk or without).", "flowchart graph", ["water", "tea", "milk"]),
 ("Make a diagram of what happens when a user logs in to a website: browser, server, database.", "flowchart graph sequence", ["browser", "server", "database"]),
 ("Show me a sequence diagram of a customer ordering a pizza by phone.", "sequence", ["customer", "pizza", "order"]),
 ("Give me a pie chart of my spending: rent 900, food 400, transport 150, fun 120.", "pie", ["900", "400", "150", "120"]),
 ("Draw a Gantt chart for repainting a room: buy paint 1 day, cover furniture 1 day, paint 2 days, dry 1 day. Start on 2 March 2027.", "gantt", ["2027-03-02", "paint", "cover", "dry"]),
 ("Make a mind map about learning Italian.", "mindmap", ["italian", "vocab", "gramma"]),
 ("Draw the class diagram of a library: Book, Author, Member, Loan.", "classDiagram", ["book", "author", "member", "loan"]),
 ("Show the states of an order as a state diagram: placed, paid, shipped, delivered, cancelled.", "stateDiagram", ["placed", "paid", "shipped", "delivered", "cancelled"]),
 ("Fammi un diagramma di flusso per decidere se prendere l'ombrello.", "flowchart graph", ["ombrello", "pio"]),
 ("Fai un grafico a torta: lavoro 8 ore, sonno 7, famiglia 5, altro 4.", "pie", ["lavoro", "sonno", "famiglia", "altro"]),
 ("Flowchart: if the engine does not start (dead battery? no fuel?), what do I check first?", "flowchart graph", ["battery", "fuel"]),
 ("Draw a timeline of the moon landings from Apollo 11 to Apollo 17.", "timeline", ["11", "12", "17"]),
 ("Can you plot my running as a bar chart? Monday 5 km, Wednesday 8 km, Friday 3 km, Sunday 12 km.", "xychart", ["5", "8", "3", "12"]),
 ("Visualize the tables of a blog as an ER diagram: users, posts, comments.", "er", ["user", "post", "comment"]),
]
PLAIN = [
 "What is a flowchart used for?",
 "Which is better for showing shares of a whole, a pie chart or a bar chart?",
 "How do I add a chart to a slide in PowerPoint?",
 "What is the difference between a graph and a tree in computer science?",
 "How do I make a pie chart in Excel?",
 "What does this graph show about inflation, in general?",
 "Cos'è un diagramma di Gantt?",
 "Hello! How are you today?",
 "What is the capital of France?",
 "Show me how to tie a bowline knot.",
]

HOME = tempfile.mkdtemp(prefix="demido-chart-trial-")
for part in ("runtimes", "models"): os.symlink(f"{REAL}/{part}", f"{HOME}/{part}")
ENV = dict(os.environ, DEMIDO_HOME=HOME, DEMIDO_VAULT="file")
def demido(*args, **more): return subprocess.run([D, *args], env=ENV, capture_output=True, text=True, **more)
for name, value in (("web.use", "false"), ("models.tryTools", "false"), ("sessions.name", "never"), ("tools.artifacts", "never")): demido("settings", "set", name, value)
server = subprocess.Popen([D, "serve", "--listen", f"127.0.0.1:{PORT}"], env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
kept = []
try:
    for _ in range(120):
        try:
            if urllib.request.urlopen(f"http://127.0.0.1:{PORT}/api/v1/health", timeout=1).status == 200: break
        except OSError: time.sleep(0.25)
    else: sys.exit("The scratch server did not start.")
    # As in real use: each model is first tried on its use of tools, and asked in the words it does best in (L30).
    key = open(f"{HOME}/key").read().strip()
    def api(method, path): return json.loads(urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{PORT}/api/v1{path}", method=method, headers={"Authorization": f"Bearer {key}"}), timeout=60).read() or b"null")
    for model in MODELS:
        demido("models", "load", model)
        api("POST", f"/models/{model}/trial")
        while api("GET", "/models/trials"): time.sleep(1)
        for way in ("the form shown", "nothing said"):
            demido("settings", "set", "tools.charts", "true" if way == "the form shown" else "false")
            n = collections.Counter()
            for _ in range(2 if way == "the form shown" else 1):
                for said, kind, words in CHART + [(p, "", []) for p in PLAIN]:
                    if game := a_game(): sys.exit(f"Stopped: a game is on the graphics card ({game.strip()[-60:]}).")
                    t0 = time.time()
                    try: demido("ask", "--model", model, said, timeout=240)
                    except subprocess.TimeoutExpired: n["gave up after 4 minutes"] += 1
                    db = sqlite3.connect(f"file:{HOME}/demido.db?mode=ro", uri=True)
                    text, problem = db.execute("SELECT content, problem FROM messages WHERE role = 'assistant' ORDER BY created_at DESC, seq DESC LIMIT 1").fetchone(); db.close()
                    blocks = re.findall(r"```mermaid[^\n]*\n(.*?)(?:\n[ \t]*```|$)", text, re.S)
                    row = dict(model=model, way=way, said=said, kind=kind, text=text, problem=problem, took=round(time.time() - t0, 1), drawn=None, mended="")
                    n["asked" if kind else "not asked"] += 1
                    if blocks and not kind: n["drawn though not asked"] += 1
                    if blocks and kind:
                        made = demido("chart", "-", "--svg", f"{HOME}/chart.svg", input=blocks[0])
                        row["drawn"] = made.returncode == 0; row["mended"] = made.stderr.strip()
                        low = blocks[0].lower()
                        right = any(low.strip().startswith(w.lower()) for w in kind.split()) and sum(w in low for w in words) >= max(1, len(words) - 1)
                        n["a chart"] += 1; n["can be drawn"] += row["drawn"]; n["mended"] += bool(row["drawn"] and row["mended"]); n["written again"] += "wrote it again" in (problem or ""); n["right kind, its words"] += bool(row["drawn"] and right)
                    kept.append(row)
            print(f"{model[:22]:23} {way:15}", dict(n), flush=True)
finally:
    server.terminate()
    try: server.wait(timeout=20)
    except subprocess.TimeoutExpired: server.kill()
    for part in ("runtimes", "models"): os.unlink(f"{HOME}/{part}")
    shutil.rmtree(HOME, ignore_errors=True)
    if OUT: json.dump(kept, open(OUT, "w"), ensure_ascii=False, indent=1)
