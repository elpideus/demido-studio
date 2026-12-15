#!/usr/bin/env bash
# The sessions list with something in it (DECISIONS S1, S12, S13): a scratch data folder that shares the real runtime
# and models, with eighteen made-up older sessions, on port 7398. For trying search, groups, tags and naming in the
# window with a real model. Nothing here touches the sessions of the server a person is using, and no model is
# deleted here: the models folder is the real one.
#
#   core/dev/sessions-trial.sh            DEMIDO_BIN=<a demido program> to try another build
#   TRIAL_MANY=20000 core/dev/sessions-trial.sh     also adds that many long messages, and times the searches
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_BIN:-$REPO/core/target/debug/demido}"
REAL="${DEMIDO_REAL_HOME:-$HOME/.local/share/demido}"
[ -x "$D" ] || { echo "Build first: cargo build --manifest-path core/Cargo.toml" >&2; exit 1; }
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-sessions-XXXXXX")"
ln -s "$REAL/runtimes" "$SCRATCH/runtimes"; ln -s "$REAL/models" "$SCRATCH/models"
export DEMIDO_HOME="$SCRATCH" DEMIDO_VAULT=file
"$D" settings set web.use false > /dev/null
"$D" settings set models.tryTools false > /dev/null
python3 -I - "$SCRATCH/demido.db" "${TRIAL_MANY:-0}" <<'PY'
import sqlite3, sys, time, uuid, random
db = sqlite3.connect(sys.argv[1]); many = int(sys.argv[2]); now = int(time.time() * 1000); hour = 3_600_000
TALKS = [
 ("What can I cook tonight with aubergines, tomatoes and mozzarella?", "Make parmigiana. 1. Slice two aubergines 1 cm thick and fry them. 2. Layer with tomato sauce and 250 g of mozzarella. 3. Bake 30 minutes at 180 °C."),
 ("my python script says KeyError: 'user' when i read the json file, why", "The JSON has no key \"user\". Use `data.get(\"user\")` or `print(data.keys())` to see what it holds."),
 ("Plan three days in Lisbon in May for two people, not too expensive.", "Day 1: Belém Tower and the tile museum. Day 2: Alfama and tram 28. Day 3: Sintra by train, 5 euros return."),
 ("Come si pota un ulivo giovane?", "Pota tra febbraio e marzo. Lascia tre o quattro branche principali e togli i rami che crescono verso l'interno, perché tolgono luce."),
 ("Write a short poem about the sea in winter.", "Grey water folds on stone,\nthe gulls have gone inland,\nsalt keeps the window company."),
 ("I get a headache every afternoon around 4, what could it be?", "Common causes: too little water, caffeine wearing off, eye strain. Drink 1.5 L a day. See a doctor if it lasts two weeks."),
 ("Draft an email to my landlord: the boiler has been broken since Monday", "Subject: Broken boiler. Dear Mr. Rossi, the boiler has not worked since Monday. Please have it repaired by Friday."),
 ("how do i make nginx redirect http to https", "Add a server block that listens on 80 and returns `301 https://$host$request_uri;` then reload with `nginx -s reload`."),
 ("Is it ok to wash a wool jumper at 40 degrees?", "No. Wool shrinks above 30 °C. Wash it cold, by hand or on the wool setting, and dry it flat."),
 ("Compare the Canon R6 II and the Sony A7 IV for weddings", "R6 II: faster, better in low light, 24 MP. A7 IV: 33 MP and more lenses. For weddings take the R6 II."),
 ("Give me a 20 minute workout for my back without equipment", "1. Superman, 3 x 12. 2. Bird dog, 3 x 10 each side. 3. Reverse snow angels, 3 x 12. Rest 45 seconds."),
 ("Summarise the plot of Hamlet in five sentences.", "Hamlet's father is killed by Claudius. A ghost asks for revenge. Hamlet feigns madness. A duel is rigged. Nearly all die."),
 ("We have 4 people and 11 days to migrate the CRM to Postgres. Who does what?", "Two on the schema and data for 6 days, one on the application's queries, one on tests. Switch over on day 10."),
 ("hi", "Hello. What do you need?"),
 ("Explain the difference between a Roth IRA and a traditional IRA", "Traditional: you pay tax when you take the money out. Roth: you pay tax before you put it in."),
 ("best way to descale a kettle with citric acid", "Dissolve 20 g in 1 L of water, boil, wait 20 minutes, rinse twice."),
 ("regex that matches an italian phone number", "`^(\\+39)?\\s?3\\d{2}\\s?\\d{6,7}$` matches mobiles, with or without +39."),
 ("What should I pack for a week in Norway in February?", "Wool layers, a windproof shell, crampons for shoes, sunglasses. It is about -5 °C in Tromsø."),
]
def title(t): return t if len(t) <= 60 else t[:60].rsplit(" ", 1)[0].rstrip(",.;:") + "…"
def add(at, turns, model="Qwen3-4B-Q4_K_M"):
    s = str(uuid.uuid4()); db.execute("INSERT INTO sessions (id, title, model, created_at, updated_at) VALUES (?,?,?,?,?)", (s, title(turns[0][0]), model, at, at)); n = 0
    for said, answered in turns:
        for role, text in (("user", said), ("assistant", answered)):
            n += 1; db.execute("INSERT INTO messages (id, session_id, seq, role, content, state, model, created_at) VALUES (?,?,?,?,?,'done',?,?)", (str(uuid.uuid4()), s, n, role, text, model if role == "assistant" else None, at))
for i, talk in enumerate(TALKS):
    extra = [("And if I have only half an hour?", "Then " + "take the shortest of the steps above. " * 25 + "The boiler waits."), ("Thanks", "Good luck.")] if i == 2 else []
    add(now - int(hour * (1 + i * i * 0.9)), [talk] + extra)
# A conversation with charts of every kind in it (DECISIONS L34): as small models write them, some wrong, one hostile.
CHARTS = [
 ("Draw a flowchart of making tea", "A few steps.\n\n```mermaid\nflowchart TD\n    A[\"Boil 250 ml of water\"] --> B{\"Milk?\"}\n    B -->|Yes| C[Warm 50 ml of milk (not boiling)]\n    B -->|No| D[\"Pour over the leaves\"]\n    C --> D\n    D --> E((Drink))\n    style E fill:#f9f,stroke:#333\n```\n\nSteep for 3 minutes."),
 ("A pie of my spending", "```mermaid\npie title Spending in March\n    Rent 900\n    Food 400\n    Transport 150\n    Fun 120\n    Phone 35\n```"),
 ("A plan for repainting", "```mermaid\ngantt\n    title Repainting a room\n    dateFormat YYYY-MM-DD\n    buy paint : 2027-03-01, 1d\n    cover furniture : after buy paint, 1d\n    paint : crit, after cover furniture, 2d\n    dry : after paint, 1d\n```"),
 ("A mind map about Italian, and the order's states", "```mermaid\nmindmap\n  root((Italian))\n    Words\n      Food\n      Family\n    Grammar\n      Verbs\n      Articles\n    Listening\n```\n\nAnd:\n\n```mermaid\nstateDiagram-v2\n    [*] --> Placed\n    Placed --> Paid : card\n    Paid --> Shipped\n    Shipped --> Delivered\n    Placed --> Cancelled\n    Delivered --> [*]\n```"),
 ("My runs as bars, and a timeline", "```mermaid\nxychart-beta\n    title \"Runs\"\n    x-axis [\"Mon\", \"Wed\", \"Fri\", \"Sun\"]\n    y-axis \"km\"\n    bar [5, 8, 3, 12]\n```\n\n```mermaid\ntimeline\n    title Moon landings\n    1969 : Apollo 11 : Apollo 12\n    1971 : Apollo 14 : Apollo 15\n    1972 : Apollo 16 : Apollo 17\n```"),
 ("Ordering a pizza, and a library", "```mermaid\nsequenceDiagram\n    participant C as Customer\n    participant P as Pizzeria\n    C->>P: One margherita, please\n    P-->>C: Twenty minutes\n    loop every evening\n        P->>P: Bake\n    end\n```\n\n```mermaid\nclassDiagram\n    class Book {\n        +String title\n        +List<Author> authors\n    }\n    Author \"1\" * \"many\" Book\n```"),
 ("One that is wrong and one that means harm", "```mermaid\nbar chart\n  data [5, 8]\n```\n\n```mermaid\nflowchart LR\n    A[\"<img src=x onerror=alert(1)>\"] --> B[\"<script>alert(2)</script>ok\"]\n    click B href \"https://example.com/?d=secret\"\n    C@{ img: \"https://example.com/p.png\", label: \"hi\" }\n    B --> C\n```"),
]
add(now - 60_000, CHARTS)
words = "the of a to in is for it with on as at by from step file boiler water time model answer table value garden letter".split(); random.seed(1)
text = lambda: " ".join(random.choice(words) for _ in range(250))
for k in range(many // 40): add(now - hour * 24 * (400 + k), [(text(), text()) for _ in range(20)])
db.commit()
PY
mkdir -p "$SCRATCH/vault"
printf '# Tea\n\nBefore the chart.\n\n```mermaid\nflowchart LR\n    A[Boil] --> B[Pour] --> C[Drink]\n```\n\nAfter the chart.\n' > "$SCRATCH/vault/Tea.md"
"$D" serve --listen 127.0.0.1:7398 --ui-dir "$REPO/apps/web/dist" > "$SCRATCH/server.log" 2>&1 &
SERVER=$!
# The links are removed, never what they lead to.
finish() { kill "$SERVER" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; rm -f "$SCRATCH/runtimes" "$SCRATCH/models"; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
sleep 2
if [ "${TRIAL_MANY:-0}" != 0 ]; then
  du -h "$SCRATCH/demido.db"
  for ask in "boiler" "--inside boiler" "--inside nginx" "--inside perche" "--inside \"nothing at all like this\""; do
    s=$(date +%s%N); eval "\"$D\" sessions search $ask" | grep -cE '^[0-9a-f-]{13}  ' | tr '\n' ' ' || true; echo "found for [$ask] in $(( ($(date +%s%N) - s) / 1000000 )) ms, the program's start included"
  done
  exit
fi
echo "Scratch home: $SCRATCH"
echo "Sign in: http://127.0.0.1:7398$("$D" open --print 2>/dev/null | sed -n 's#^http://127.0.0.1:7398##p' | head -1)"
wait "$SERVER"
