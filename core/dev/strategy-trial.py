#!/usr/bin/env python3
"""Can a small model write a Pine strategy that Demido backtests? (DECISIONS M28, research note 63)

Ten requests for strategies, two of them in Italian, sent to each of the four test models through the real
write-run-mend loop (`POST /markets/pine/write`: the model writes, Demido's engine runs the script on BTC/EUR's daily
candles, and hands any error back to be mended, three tries at most), in a scratch home. Counted for each model:
scripts that run, those that are strategies, those that trade at least once, those that do what was asked (the
request's own parts are in the script: its indicator, its stop, its order size…), the tries it took, and the time.

    DEMIDO_BIN=core/target/work/debug/demido python3 core/dev/strategy-trial.py [out.json]

Needs a runtime installed by Demido and the test models. Reads BTC/EUR's daily candles from Kraken once (the core
keeps them six hours); the internet tools are off. TRIAL_MODELS=4B,1.7B picks models; TRIAL_SHOW=1 prints scripts."""
import json, os, re, subprocess, sys, tempfile, time, urllib.request, urllib.error

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
D = os.path.abspath(os.environ.get("DEMIDO_BIN") or os.path.join(REPO, "core/target/debug/demido"))
REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
OUT = sys.argv[1] if len(sys.argv) > 1 else None
MODELS = [m for m in ["Qwen3-0.6B-Q8_0", "granite-3.3-2b-instruct-Q4_K_M", "Qwen3-1.7B-Q8_0", "Qwen3-4B-Q4_K_M"] if os.path.exists(f"{REAL}/models/{m}.gguf")]
MODELS = [m for m in MODELS if not os.environ.get("TRIAL_MODELS") or any(w in m for w in os.environ["TRIAL_MODELS"].split(","))]
PORT = 7395

def a_game():
    """A game on the graphics card (the person plays on this computer): the trial gives the card back."""
    try: apps = subprocess.run(["nvidia-smi", "--query-compute-apps=process_name", "--format=csv,noheader"], capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.TimeoutExpired): return None
    return next((a for a in apps.splitlines() if a.strip().lower().endswith(".exe") or "gamescope" in a or "steam" in a.lower()), None)

# asked, and what the script must hold to do it: each entry a regular expression, all of them found
CASES = [
 ("A strategy: buy when the 9 EMA crosses above the 21 EMA, close when it crosses below.", [r"ta\.ema", r"crossover|crossunder|>|<", r"strategy\.(close|exit|entry)"]),
 ("RSI strategy: go long when RSI(14) crosses above 30, close the position when it crosses above 70.", [r"ta\.rsi", r"30", r"70"]),
 ("Stay long while the close is above the 200-day SMA, exit when it closes below it.", [r"ta\.sma", r"200"]),
 ("Bollinger Bands mean reversion strategy (20, 2): buy when the close is below the lower band, sell when it is above the middle band.", [r"ta\.(sma|stdev)|ta\.bb", r"20", r"2"]),
 ("A MACD (12, 26, 9) crossover strategy that goes long and short.", [r"12", r"26", r"9", r"strategy\.short"]),
 ("Breakout strategy: buy when the close makes a new 20-day high, exit when it makes a new 10-day low.", [r"ta\.highest|highest", r"ta\.lowest|lowest", r"20", r"10"]),
 ("EMA 10/30 cross strategy with a 5% stop loss and a 10% take profit.", [r"strategy\.exit", r"stop", r"limit|profit"]),
 ("Use 10% of equity per trade and 0.1% commission: buy when RSI(2) is below 10, sell when it is above 90.", [r"percent_of_equity", r"10\b", r"commission", r"ta\.rsi"]),
 ("Strategia: compra quando la media mobile a 50 giorni incrocia al rialzo quella a 200, vendi all'incrocio al ribasso.", [r"50", r"200", r"crossover|crossunder|>|<"]),
 ("Strategia con ATR: entra long quando il prezzo chiude sopra la EMA 20 e metti uno stop a 2 ATR sotto l'entrata.", [r"ta\.atr", r"ta\.ema", r"stop"]),
]

HOME = tempfile.mkdtemp(prefix="demido-strategy-trial-")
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
    key = open(f"{HOME}/key").read().strip()
    def api(method, path, body=None, timeout=600):
        req = urllib.request.Request(f"http://127.0.0.1:{PORT}/api/v1{path}", method=method, data=None if body is None else json.dumps(body).encode(), headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"})
        try: return json.loads(urllib.request.urlopen(req, timeout=timeout).read() or b"null")
        except urllib.error.HTTPError as e: return {"problem": e.read().decode(errors="replace")[:300]}
    for model in MODELS:
        if (game := a_game()):
            print(f"A game holds the card ({game.strip()}): stopped before {model}."); break
        demido("models", "load", model)
        row = {"model": model, "runs": 0, "strategy": 0, "trades": 0, "asked": 0, "tries": [], "seconds": [], "cases": []}
        for asked, parts in CASES:
            started = time.time()
            w = api("POST", "/markets/pine/write", {"request": asked, "symbol": "BTC/EUR", "interval": 1440, "model": model})
            took = time.time() - started
            if "problem" in w:
                row["cases"].append({"asked": asked, "problem": w["problem"]}); print(f"{model}: {asked[:50]}… problem {w['problem'][:120]}"); continue
            source = w.get("source") or ""
            ran = w.get("ran")
            test = (ran or {}).get("strategy")
            runs = ran is not None and not w.get("error")
            trades = len(test["trades"]) if test else 0
            did = runs and test is not None and all(re.search(p, source, re.I) for p in parts)
            row["runs"] += runs; row["strategy"] += test is not None; row["trades"] += trades > 0; row["asked"] += did
            row["tries"].append(w.get("tries", 0)); row["seconds"].append(round(took, 1))
            row["mended"] = row.get("mended", 0) + bool(w.get("mended"))
            row["cases"].append({"asked": asked, "runs": runs, "strategy": test is not None, "trades": trades, "did": did, "tries": w.get("tries"), "error": w.get("error"), "mended": w.get("mended"), "source": source, "seconds": round(took, 1)})
            print(f"{model}: {'runs' if runs else 'error'}, {'strategy' if test else 'no strategy'}, {trades} trades, {'did it' if did else 'not what was asked'}, {w.get('tries')} tries, {took:.0f} s{', mended: ' + '; '.join(w['mended']) if w.get('mended') else ''}: {asked[:60]}")
            if os.environ.get("TRIAL_SHOW"): print(source, "\n", w.get("error") or "", "\n")
        n = len(CASES)
        print(f"== {model}: runs {row['runs']}/{n}, strategies {row['strategy']}/{n}, trading {row['trades']}/{n}, as asked {row['asked']}/{n}, tries {sum(row['tries'])}, median {sorted(row['seconds'])[len(row['seconds']) // 2] if row['seconds'] else 0} s\n")
        kept.append(row)
finally:
    server.terminate()
    try: server.wait(timeout=20)
    except subprocess.TimeoutExpired: server.kill()
    if OUT: json.dump(kept, open(OUT, "w"), indent=1)
print("model | runs | strategy | trades | as asked | mended | tries | median s")
for r in kept:
    n = len(r["cases"])
    print(f"{r['model']} | {r['runs']}/{n} | {r['strategy']}/{n} | {r['trades']}/{n} | {r['asked']}/{n} | {r.get('mended', 0)} | {sum(r['tries'])} | {sorted(r['seconds'])[len(r['seconds']) // 2] if r['seconds'] else 0}")
