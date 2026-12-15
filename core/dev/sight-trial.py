#!/usr/bin/env python3
"""Can a model that cannot see be given sight? (brief 4.8, research note 64)

Eleven pictures with a known answer each: eight drawn here (a receipt, a bar chart, an error, shapes to count, a
street sign, an arrow, a table, some code) and three photos from Wikimedia Commons (a cat, a banana, a bicycle).
Three ways, straight on the runtime Demido installed (no Demido in between, so only the ways differ):

1. A small model that sees answers itself: SmolVLM2 500M, Qwen3-VL 2B, Gemma 3 4B.
2. It writes what it sees and a model that cannot see answers from that (Qwen3 1.7B, Qwen3 4B): asked to describe
   the picture in general, or told the person's question first.
3. A model published without its vision part (Gemma 3 4B abliterated, a derivative made by changing its weights)
   given the vision part of the model it was made from; and Qwen3 1.7B given the vision part of Qwen3-VL 2B, a
   model of its family with the same width but trained further.

    python3 core/dev/sight-trial.py [out.json]
    TRIAL_SEERS=Qwen3-VL TRIAL_LENT=Qwen python3 core/dev/sight-trial.py [out.json]   (some seers, some lent)

Needs the runtime installed by Demido, the test models, and the trial's own models in ~/.cache/demido-sight-trial/
models (from their makers' Hugging Face pages: ggml-org/SmolVLM2-500M-Video-Instruct-GGUF Q8_0 and its mmproj Q8_0,
ggml-org/gemma-3-4b-it-GGUF Q4_K_M and mmproj-model-f16, mlabonne/gemma-3-4b-it-abliterated-GGUF q4_k_m,
Qwen/Qwen3-VL-2B-Instruct-GGUF Q4_K_M and its mmproj Q8_0). The photos
are downloaded once into the same folder. Stops if a game holds the graphics card."""
import base64, io, json, os, re, struct, subprocess, sys, time, urllib.request
from PIL import Image, ImageDraw, ImageFont

REAL = os.environ.get("DEMIDO_REAL_HOME") or os.path.expanduser("~/.local/share/demido")
CACHE = os.path.expanduser("~/.cache/demido-sight-trial")
OUT = sys.argv[1] if len(sys.argv) > 1 else None
PORT = 7395
RUNTIME = max((os.path.join(dp, "llama-server") for dp, _, fs in os.walk(f"{REAL}/runtimes/llama.cpp") if "llama-server" in fs), key=os.path.getmtime)

def a_game():
    """A game on the graphics card (the person plays on this computer): the trial gives the card back."""
    try: apps = subprocess.run(["nvidia-smi", "--query-compute-apps=process_name", "--format=csv,noheader"], capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.TimeoutExpired): return None
    return next((a for a in apps.splitlines() if a.strip().lower().endswith(".exe") or "gamescope" in a or "steam" in a.lower()), None)

# --- The pictures ---------------------------------------------------------------------------------------------------
SANS, MONO = "/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/noto/NotoSansMono-Regular.ttf"
def font(size, mono=False):
    try: return ImageFont.truetype(MONO if mono else SANS, size)
    except OSError: return ImageFont.load_default(size)

def canvas(w=640, h=480, bg="white"):
    im = Image.new("RGB", (w, h), bg); return im, ImageDraw.Draw(im)

def receipt():
    im, d = canvas(420, 560, "#fbfaf5")
    d.text((110, 30), "CAFFÈ ROMA", fill="black", font=font(34))
    d.text((120, 78), "Via Dante 12, Bari", fill="#444", font=font(18))
    for i, (item, price) in enumerate([("Cappuccino", "1,50"), ("Cornetto", "1,20"), ("Spremuta", "3,00")]):
        d.text((40, 150 + 50 * i), item, fill="black", font=font(26, True)); d.text((290, 150 + 50 * i), price, fill="black", font=font(26, True))
    d.line((40, 310, 380, 310), fill="black", width=2)
    d.text((40, 330), "TOTALE EUR", fill="black", font=font(28, True)); d.text((290, 330), "5,70", fill="black", font=font(28, True))
    d.text((90, 460), "Grazie e arrivederci", fill="#444", font=font(20))
    return im

def bars():
    im, d = canvas()
    d.text((170, 20), "Sales by quarter (units)", fill="black", font=font(26))
    for i, (q, v) in enumerate([("Q1", 12), ("Q2", 18), ("Q3", 9), ("Q4", 15)]):
        x = 90 + 130 * i; top = 420 - v * 18
        d.rectangle((x, top, x + 80, 420), fill="#3b6fd8"); d.text((x + 22, 430), q, fill="black", font=font(24)); d.text((x + 26, top - 30), str(v), fill="black", font=font(20))
    d.line((70, 420, 600, 420), fill="black", width=2)
    return im

def error():
    im, d = canvas(640, 300, "#e9e9ee")
    d.rectangle((40, 40, 600, 260), fill="white", outline="#999", width=2); d.rectangle((40, 40, 600, 80), fill="#c62828")
    d.text((56, 46), "Backup failed", fill="white", font=font(24))
    d.text((70, 110), "Error: disk full.", fill="black", font=font(26)); d.text((70, 150), "0 bytes left on /dev/sda1", fill="black", font=font(22, True))
    d.rectangle((470, 200, 580, 240), fill="#ddd", outline="#888"); d.text((505, 205), "OK", fill="black", font=font(22))
    return im

def shapes():
    im, d = canvas()
    for x, y in [(80, 90), (300, 300), (500, 120)]: d.ellipse((x, y, x + 90, y + 90), fill="#d32f2f")
    for x, y in [(250, 80), (90, 320)]: d.rectangle((x, y, x + 90, y + 90), fill="#1e5bd8")
    return im

def sign():
    im, d = canvas(640, 360, "#87b5e5")
    d.rectangle((0, 300, 640, 360), fill="#777"); d.rectangle((310, 200, 330, 300), fill="#555")
    d.rectangle((80, 80, 560, 200), fill="white", outline="black", width=6); d.text((118, 105), "VIA GARIBALDI", fill="black", font=font(56))
    return im

def arrow():
    im, d = canvas(640, 400, "#222")
    d.polygon([(120, 200), (300, 60), (300, 140), (520, 140), (520, 260), (300, 260), (300, 340)], fill="#2ecc40")
    return im

def table():
    im, d = canvas(560, 300)
    rows = [("Name", "City", "Age"), ("Anna", "Lecce", "34"), ("Marco", "Torino", "27"), ("Lucia", "Napoli", "41")]
    for r, row in enumerate(rows):
        for c, cell in enumerate(row):
            x, y = 30 + 170 * c, 30 + 60 * r
            d.rectangle((x, y, x + 170, y + 60), fill="#eef2ff" if r == 0 else "white", outline="#888")
            d.text((x + 14, y + 14), cell, fill="black", font=font(26))
    return im

def code():
    im, d = canvas(640, 260, "#1e1e1e")
    lines = ["import math", "", "def area(radius):", "    return math.pi * radius ** 2", "", "print(area(3))"]
    for i, line in enumerate(lines): d.text((30, 26 + 36 * i), line, fill="#dcdcdc", font=font(24, True))
    return im

PHOTOS = {  # Wikimedia Commons, 960 px thumbnails
    "cat": "https://upload.wikimedia.org/wikipedia/commons/thumb/3/3a/Cat03.jpg/960px-Cat03.jpg",  # Fir0002, GFDL 1.2
    "banana": "https://upload.wikimedia.org/wikipedia/commons/thumb/8/8a/Banana-Single.jpg/960px-Banana-Single.jpg",  # Evan-Amos, CC BY-SA 3.0
    "bicycle": "https://upload.wikimedia.org/wikipedia/commons/thumb/4/41/Left_side_of_Flying_Pigeon.jpg/960px-Left_side_of_Flying_Pigeon.jpg",  # CC BY 2.0
}
def photo(name):
    path = f"{CACHE}/{name}.jpg"
    if not os.path.exists(path):
        req = urllib.request.Request(PHOTOS[name], headers={"User-Agent": "demido-sight-trial/1 (a one-time research download)"})
        open(path, "wb").write(urllib.request.urlopen(req, timeout=60).read())
    return Image.open(path).convert("RGB")

# picture, the question, words one of which a right answer holds
CASES = [
    ("receipt", receipt, "What is the total on this receipt?", ["5,70", "5.70"]),
    ("bars", bars, "Which quarter had the highest sales?", ["q2", "second quarter", "quarter 2"]),
    ("error", error, "What went wrong, according to this message?", ["disk full", "is full", "was full", "no space", "no disk space", "0 bytes", "out of space", "ran out of", "full disk"]),
    ("shapes", shapes, "How many red circles are there?", ["3", "three"]),
    ("sign", sign, "What street is named on the sign?", ["garibaldi"]),
    ("arrow", arrow, "Which way does the arrow point: left or right?", ["left"]),
    ("table", table, "How old is Marco?", ["27"]),
    ("code", code, "Which programming language is this code written in?", ["python"]),
    ("cat", lambda: photo("cat"), "What animal is in this picture?", ["cat", "kitten"]),
    ("banana", lambda: photo("banana"), "What fruit is this?", ["banana"]),
    ("bicycle", lambda: photo("bicycle"), "What vehicle is shown in this picture?", ["bicycle", "bike"]),
]
def right(answer, keys):
    low = answer.lower()
    if keys == ["3", "three"]: return bool(re.search(r"\b(3|three)\b", low))
    if keys == ["left"]: return "left" in low and "right" not in low.replace("right?", "")
    return any(k in low for k in keys)

def data_url(im):
    buf = io.BytesIO(); im.save(buf, "PNG"); return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()

# --- The runtime ----------------------------------------------------------------------------------------------------
def gguf_general(path):
    """The `general.*` keys of a GGUF file's header: what the file says about where it comes from."""
    f = open(path, "rb"); assert f.read(4) == b"GGUF"
    _, _, n = struct.unpack("<IQQ", f.read(20))
    def s(): return f.read(struct.unpack("<Q", f.read(8))[0]).decode("utf-8", "replace")
    sizes = {0: "B", 1: "b", 2: "H", 3: "h", 4: "I", 5: "i", 6: "f", 7: "?", 10: "Q", 11: "q", 12: "d"}
    def value(t):
        if t == 8: return s()
        if t == 9:
            it, k = struct.unpack("<IQ", f.read(12)); return [value(it) for _ in range(k)]
        fmt = "<" + sizes[t]; return struct.unpack(fmt, f.read(struct.calcsize(fmt)))[0]
    out = {}
    for _ in range(n):
        key = s(); t = struct.unpack("<I", f.read(4))[0]; v = value(t)
        if key.startswith("general.") and not isinstance(v, list): out[key] = v
    return out

class Runtime:
    def __init__(self, model, mmproj=None):
        self.name = os.path.basename(model)
        args = [RUNTIME, "--host", "127.0.0.1", "--port", str(PORT), "--no-webui", "-m", model, "-c", "8192", "-ngl", "999"]
        if mmproj: args += ["--mmproj", mmproj]
        self.proc = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=open(f"{CACHE}/runtime.log", "a"))
        t0 = time.time()
        while True:
            if self.proc.poll() is not None:
                said = [l for l in open(f"{CACHE}/runtime.log", errors="replace").read().splitlines()[-40:] if " E " in l or "error" in l.lower() or "mismatch" in l]
                raise RuntimeError(f"the runtime stopped loading {self.name}: " + " | ".join(said[-3:]))
            try:
                if urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=1).status == 200: break
            except OSError: time.sleep(0.3)
        self.loaded = round(time.time() - t0, 1)
        q = subprocess.run(["nvidia-smi", "--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"], capture_output=True, text=True).stdout
        self.mib = next((int(m) for p, m in (l.split(", ") for l in q.splitlines() if ", " in l) if int(p) == self.proc.pid), None)
    def ask(self, text, im=None, max_tokens=500):
        content = [{"type": "text", "text": text}] if im is None else [{"type": "image_url", "image_url": {"url": data_url(im)}}, {"type": "text", "text": text}]
        body = {"messages": [{"role": "user", "content": content}], "temperature": 0, "max_tokens": max_tokens, "chat_template_kwargs": {"enable_thinking": False}}
        req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
        t0 = time.time(); reply = json.loads(urllib.request.urlopen(req, timeout=300).read())
        text = re.sub(r"<think>.*?</think>", "", reply["choices"][0]["message"]["content"] or "", flags=re.S).strip()
        return text, round(time.time() - t0, 2), reply.get("usage", {}).get("prompt_tokens")
    def close(self):
        self.proc.terminate()
        try: self.proc.wait(timeout=20)
        except subprocess.TimeoutExpired: self.proc.kill()

DESCRIBE = "Describe this picture in detail for someone who cannot see it. Copy any text in it exactly, word for word, with its numbers."
FOR_QUESTION = "Someone who cannot see this picture was asked: \"{q}\" Describe what in the picture they need to answer it. Copy any text and numbers exactly."
FROM_WORDS = "You cannot see the picture the person sent, so another model looked at it for you and wrote:\n\n<what it saw>\n{d}\n</what it saw>\n\nThe person asks: {q}\nAnswer in one short sentence."

def main():
    M = f"{CACHE}/models"
    seers = [("SmolVLM2 500M", f"{M}/SmolVLM2-500M-Video-Instruct-Q8_0.gguf", f"{M}/mmproj-SmolVLM2-500M-Video-Instruct-Q8_0.gguf"),
             ("Qwen3-VL 2B", f"{M}/Qwen3VL-2B-Instruct-Q4_K_M.gguf", f"{M}/mmproj-Qwen3VL-2B-Instruct-Q8_0.gguf"),
             ("Gemma 3 4B", f"{M}/gemma-3-4b-it-Q4_K_M.gguf", f"{M}/mmproj-model-f16.gguf")]
    seers = [x for x in seers if not os.environ.get("TRIAL_SEERS") or any(w in x[0] for w in os.environ["TRIAL_SEERS"].split(","))]
    blind = [("Qwen3 1.7B", f"{REAL}/models/Qwen3-1.7B-Q8_0.gguf"), ("Qwen3 4B", f"{REAL}/models/Qwen3-4B-Q4_K_M.gguf")]
    lent = [("Gemma 3 4B abliterated, its base model's vision part", f"{M}/gemma-3-4b-it-abliterated.q4_k_m.gguf", f"{M}/mmproj-model-f16.gguf"),
            ("Qwen3 1.7B, Qwen3-VL 2B's vision part", f"{REAL}/models/Qwen3-1.7B-Q8_0.gguf", f"{M}/mmproj-Qwen3VL-2B-Instruct-Q8_0.gguf")]
    lent = [x for x in lent if not os.environ.get("TRIAL_LENT") or any(w in x[0] for w in os.environ["TRIAL_LENT"].split(","))]
    pictures = {name: make() for name, make, _, _ in CASES}
    rows, seen, facts = [], {}, {}
    for _, path, _ in lent: print(os.path.basename(path), "says:", {k: v for k, v in gguf_general(path).items() if "base_model" in k or k in ("general.name", "general.architecture")})
    def check():
        if game := a_game(): sys.exit(f"Stopped: a game is on the graphics card ({game.strip()[-60:]}).")
    for label, model, mmproj in seers + lent:
        check()
        try: rt = Runtime(model, mmproj)
        except RuntimeError as e:
            print(f"{label:52} refused: {e}", flush=True); facts[label] = dict(refused=str(e)); continue
        facts[label] = dict(loaded_s=rt.loaded, mib=rt.mib)
        n = {"itself": 0, "described": 0}
        for name, _, q, keys in CASES:
            a, took, toks = rt.ask(q + " Answer in one short sentence.", pictures[name], 120)
            rows.append(dict(way="itself", model=label, case=name, answer=a, right=right(a, keys), took=took, picture_tokens=toks)); n["itself"] += right(a, keys)
            if label in dict((s[0], 1) for s in seers):
                for how, prompt in (("in general", DESCRIBE), ("told the question", FOR_QUESTION.format(q=q))):
                    d, took, _ = rt.ask(prompt, pictures[name], 500)
                    seen[(label, how, name)] = d; rows.append(dict(way="describes", model=label, how=how, case=name, answer=d, took=took))
        rt.close(); print(f"{label:52} answers itself: {n['itself']} of {len(CASES)}  (loaded in {rt.loaded} s, {rt.mib} MiB)", flush=True)
    for label, model in blind:
        check(); rt = Runtime(model); facts[label] = dict(loaded_s=rt.loaded, mib=rt.mib)
        for seer, _, _ in seers:
            for how in ("in general", "told the question"):
                n = 0
                for name, _, q, keys in CASES:
                    a, took, _ = rt.ask(FROM_WORDS.format(d=seen[(seer, how, name)], q=q), None, 120)
                    rows.append(dict(way="from words", model=label, seer=seer, how=how, case=name, answer=a, right=right(a, keys), took=took)); n += right(a, keys)
                print(f"{label} from {seer}'s words, {how}:".ljust(64), f"{n} of {len(CASES)}", flush=True)
        rt.close()
    print("Memory and load:", facts)
    if OUT: json.dump(dict(facts=facts, rows=rows), open(OUT, "w"), ensure_ascii=False, indent=1)

if __name__ == "__main__":
    os.makedirs(CACHE, exist_ok=True); main()
