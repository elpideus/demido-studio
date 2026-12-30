#!/usr/bin/env bash
# A throw-away Demido full of made-up content, on stand-ins only (README.md).
# Usage: core/dev/demo/up.sh <demido program> <ui dist folder> <port> [empty|some|full|awkward]
# The stand-ins take <port>+1000 (providers), +1001 (the outside), +1002 (Discord); Ctrl+C stops everything.
# DEMIDO_DEMO_BASE is another first port of the three, for when a second one runs a port or two beside this.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
die() { echo "up.sh: $*" >&2; exit 1; }

[ $# -eq 3 ] || [ $# -eq 4 ] || die "use: up.sh <demido program> <ui dist folder> <port> [empty|some|full|awkward]"
D="$(realpath -e -- "$1")" || die "no such program: $1"
UI="$(realpath -e -- "$2")" || die "no such folder: $2"
PORT="$3"; SET="${4:-full}"
[ -f "$D" ] && [ -x "$D" ] || die "$D is not a program"
[ -f "$UI/index.html" ] || die "$UI holds no built window (no index.html)"
[[ "$PORT" =~ ^[1-9][0-9]{3,4}$ ]] && [ "$PORT" -ge 1024 ] && [ "$PORT" -le 64000 ] || die "a port from 1024 to 64000, not $PORT"
[ "$PORT" -ne 7341 ] || die "7341 is where your own Demido listens"
case "$SET" in empty|some|full|awkward) ;; *) die "empty, some, full or awkward, not $SET" ;; esac
for tool in python3 node openssl curl; do command -v "$tool" >/dev/null || die "$tool is needed"; done

# ---- its own folder, and no one else's
MINE=
if [ -n "${DEMIDO_DEMO_DIR:-}" ]; then
  W="$(realpath -m -- "$DEMIDO_DEMO_DIR")"
else
  W="$(mktemp -d "${TMPDIR:-/tmp}/demido-demo-XXXXXX")"; W="$(realpath -e -- "$W")"; MINE=1
fi
OWNER="$(realpath -m -- "${HOME:?}/.local/share/demido")"
[ -n "$W" ] && [ "$W" != / ] || die "no folder to work in"
case "$W/" in "$OWNER"/*) die "$W is inside your own Demido's data" ;; esac
case "$OWNER/" in "$W"/*) die "$W holds your own Demido's data" ;; esac
if [ -z "$MINE" ] && [ -d "$W" ] && [ -n "$(ls -A -- "$W")" ] && [ ! -f "$W/.demido-demo" ]; then die "$W is not empty and was not made by up.sh"; fi

# ---- the ports must be free: a second server would be seeded, or yours would answer
BASE="${DEMIDO_DEMO_BASE:-$((PORT + 1000))}"
[[ "$BASE" =~ ^[1-9][0-9]{3,4}$ ]] && [ "$BASE" -ge 1024 ] && [ "$BASE" -le 65000 ] || die "DEMIDO_DEMO_BASE: a port from 1024 to 65000, not $BASE"
for p in "$PORT" "$BASE" $((BASE + 1)) $((BASE + 2)); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then die "port $p is taken"; fi
done

mkdir -p -- "$W"; touch -- "$W/.demido-demo"
for d in home files vault empty-folder logs tls sam; do rm -rf -- "${W:?}/${d:?}"; done
rm -f -- "${W:?}/made.json" "${W:?}/demo.json" "${W:?}/mail-ports.json"
mkdir -p -- "$W/home" "$W/logs" "$W/tls" "$W/sam"
# A made-up person's home too: nothing the server or a picture of it looks at is yours.
export HOME="$W/sam"
unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME

PIDS=()
finish() {
  trap - EXIT INT TERM
  for pid in "${PIDS[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
  if [ -n "$MINE" ]; then rm -rf -- "${W:?}"; else echo "Stopped. The folder is left at $W"; fi
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# wait_line <file> <text> <what>: until a program has said it is there.
wait_line() {
  for _ in $(seq 150); do grep -q -- "$2" "$1" 2>/dev/null && return 0; sleep 0.1; done
  cat -- "$1" >&2; die "$3 did not start"
}

# ---- a certificate of the demo's own, for the stand-in that answers for the internet
T="$W/tls"
ec=(-newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes)
openssl req -x509 "${ec[@]}" -days 3 -keyout "$T/ca.key" -out "$T/ca.pem" -subj "/CN=Demido demo" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
openssl req "${ec[@]}" -keyout "$T/leaf.key" -out "$T/leaf.csr" -subj "/CN=demo stand-in" 2>/dev/null
printf '%s\n' "basicConstraints=CA:FALSE" "extendedKeyUsage=serverAuth" \
  "subjectAltName=$(python3 -B -c 'import sys; sys.path.insert(0, sys.argv[1]); import stand_ins; print(",".join("DNS:" + h for h in stand_ins.KNOWN))' "$HERE")" > "$T/leaf.ext"
openssl x509 -req -in "$T/leaf.csr" -CA "$T/ca.pem" -CAkey "$T/ca.key" -CAcreateserial -days 3 -extfile "$T/leaf.ext" -out "$T/leaf.pem" 2>/dev/null

# ---- the stand-ins
export PYTHONDONTWRITEBYTECODE=1
python3 "$HERE/stand_ins.py" providers "$BASE" > "$W/logs/providers.log" 2>&1 & PIDS+=($!)
python3 "$HERE/stand_ins.py" outside $((BASE + 1)) "$T/leaf.pem" "$T/leaf.key" > "$W/logs/outside.log" 2>&1 & PIDS+=($!)
node "$HERE/../discord-stand-in.mjs" $((BASE + 2)) > "$W/logs/discord.log" 2>&1 & PIDS+=($!)
wait_line "$W/logs/providers.log" "Provider stand-ins" "the providers' stand-in"
wait_line "$W/logs/outside.log" "outside on" "the outside's stand-in"

# The environment Demido gets: its own home, stand-ins for every service, and the outside's stand-in as its
# proxy, so that a request to anywhere else is answered "no" here and written down.
unset DEMIDO_DEV_TELEGRAM_ME DEMIDO_DEV_TELEGRAM_CALLS DEMIDO_DEV_BROWSER DEMIDO_DEV_BROWSER_LIST DEMIDO_DEV_RUNTIME_SOURCE \
  DEMIDO_DEV_TOOLS DEMIDO_MAIL_STAND_IN_TRIAL DEMIDO_MAIL_STAND_IN_GMAIL
export DEMIDO_HOME="$W/home" DEMIDO_VAULT=file DEMIDO_DEV_MAIL_PLAIN=1 DEMIDO_DEV_LINKED=stand-in \
  DEMIDO_DEV_PROVIDERS="http://127.0.0.1:$BASE" DEMIDO_DEV_DISCORD="http://127.0.0.1:$((BASE + 2))" SSL_CERT_FILE="$T/ca.pem" \
  HTTPS_PROXY="http://127.0.0.1:$((BASE + 1))" HTTP_PROXY="http://127.0.0.1:$((BASE + 1))" ALL_PROXY="http://127.0.0.1:$((BASE + 1))" \
  NO_PROXY="127.0.0.1,localhost,::1"
export https_proxy="$HTTPS_PROXY" http_proxy="$HTTP_PROXY" all_proxy="$ALL_PROXY" no_proxy="$NO_PROXY"
export DEMO_WORK="$W" DEMO_URL="http://127.0.0.1:$PORT" DEMO_PROGRAM="$D"

MAIL=()
if [ "$SET" != empty ]; then
  for n in 1 2; do
    # The second says it is Gmail's kind, so that one account has labels.
    if [ "$n" = 2 ]; then export DEMIDO_MAIL_STAND_IN_GMAIL=1; fi
    "$D" mail-stand-in > "$W/logs/mail$n.log" 2>&1 < /dev/null & PIDS+=($!)
    wait_line "$W/logs/mail$n.log" "Mail stand-in: IMAP" "mail stand-in $n"
    MAIL+=("[$(sed -nE 's/.*IMAP 127\.0\.0\.1:([0-9]+), SMTP 127\.0\.0\.1:([0-9]+).*/\1, \2/p' "$W/logs/mail$n.log" | head -1)]")
  done
  unset DEMIDO_MAIL_STAND_IN_GMAIL
  printf '[%s, %s]\n' "${MAIL[0]}" "${MAIL[1]}" > "$W/mail-ports.json"
fi

# Nothing that reaches out on its own.
for pair in web.use=off updates.check=off models.tryTools=off sessions.name=never; do
  "$D" settings set "${pair%%=*}" "${pair#*=}" > /dev/null || die "the setting ${pair%%=*} was not taken"
done
printf '{"home": "%s", "program": "%s", "url": "%s", "set": "%s"}\n' "$W/home" "$D" "$DEMO_URL" "$SET" > "$W/demo.json"

SERVER=
serve() {
  "$D" serve --listen "127.0.0.1:$PORT" --ui-dir "$UI" > "$W/logs/server-$1.log" 2>&1 & SERVER=$!
  PIDS+=("$SERVER")
  for _ in $(seq 150); do
    kill -0 "$SERVER" 2>/dev/null || break
    curl --noproxy '*' -sf "$DEMO_URL/api/v1/health" > /dev/null && return 0
    sleep 0.2
  done
  tail -20 -- "$W/logs/server-$1.log" >&2; die "the server did not start"
}

if [ "$SET" != empty ]; then
  echo "Filling ($SET): through the API"
  serve api
  python3 "$HERE/seed.py" api "$SET"
  kill "$SERVER"; wait "$SERVER" 2>/dev/null || true
  echo "Filling ($SET): rows and files"
  python3 "$HERE/seed.py" rows "$SET"
  serve run
  python3 "$HERE/seed.py" live "$SET"
else
  serve run
fi

echo
echo "Demido ($SET) on $DEMO_URL   folder $W"
echo "Sign in (good for one minute): $("$D" open --print 2>/dev/null | head -1)"
echo "Another link: DEMIDO_HOME=$W/home $D open --print"
echo "Pictures:     node $HERE/look.mjs $W <folder for the pictures>"
echo "Asked of the outside and refused: $(grep -c '^refused' "$W/logs/outside.log" || true) (see $W/logs/outside.log)"
echo "Ctrl+C stops everything."
wait "$SERVER"
