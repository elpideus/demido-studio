#!/usr/bin/env bash
# Starting the server with the computer (DECISIONS F20), tried on this computer without touching the person's own
# service manager, autostart or settings: a scratch home on port 7398, and a stand-in folder for where the entry goes
# (DEMIDO_START_DIR). It:
#   1. turns it on from a terminal and checks the unit with systemd's own `systemd-analyze --user verify`;
#   2. starts the server as the entry would, then starts it again: the second ends quietly (`--if-not-running`);
#   3. turns it on and off through the server's setting, as the window does, and sees the server keep its entry when
#      it starts with the setting on.
#
#     core/dev/start-with-computer-trial.sh            (DEMIDO_PROGRAM: another build of demido)
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-start-XXXXXX")"
export DEMIDO_HOME="$SCRATCH/home" DEMIDO_VAULT=file DEMIDO_START_DIR="$SCRATCH/places"
mkdir -p "$DEMIDO_HOME"
SERVER=""
finish() { [ -n "$SERVER" ] && kill "$SERVER" 2>/dev/null; wait 2>/dev/null || true; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
"$D" settings set server.address 127.0.0.1:7398 > /dev/null

echo "== 1. on, from a terminal"
"$D" start-with-computer on --ui-dir "$REPO/apps/web/dist"
UNIT="$DEMIDO_START_DIR/systemd/user/demido.service"
if [ -f "$UNIT" ]; then
  echo "--- the unit:"; cat "$UNIT"
  echo "--- enabled: $(readlink "$DEMIDO_START_DIR/systemd/user/default.target.wants/demido.service")"
  echo "--- systemd-analyze --user verify:"; systemd-analyze --user verify "$UNIT" && echo "(nothing to say: it is a valid unit)"
  EXEC="$(sed -n 's/^ExecStart=//p' "$UNIT")"
else
  ENTRY="$DEMIDO_START_DIR/autostart/demido-server.desktop"
  echo "--- the desktop entry:"; cat "$ENTRY"
  EXEC="$(sed -n 's/^Exec=//p' "$ENTRY")"
fi

echo "== 2. started as the entry would start it, twice"
bash -c "exec $EXEC" > "$SCRATCH/first.log" 2>&1 &
SERVER=$!
for _ in $(seq 1 40); do curl -sf -o /dev/null http://127.0.0.1:7398/api/v1/health && break; sleep 0.25; done
echo "first: $(curl -s http://127.0.0.1:7398/api/v1/health)"
echo "second: $(bash -c "exec $EXEC" 2>&1 | tail -1) (exit $?)"

echo "== 3. through the server's setting, as the window does"
KEY="$(cat "$DEMIDO_HOME/key")"
put() { curl -s -X PUT -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' -d "{\"value\":$1}" http://127.0.0.1:7398/api/v1/settings/server.startWithComputer | python3 -I -c 'import json,sys; d=json.load(sys.stdin); print("setting:", d.get("value", d))'; }
put false
echo "after off: $("$D" start-with-computer --json | python3 -I -c 'import json,sys; d=json.load(sys.stdin); print("on" if d["on"] else "off", d["place"])')"
put true
echo "after on: $("$D" start-with-computer)"
# The server writes it again for itself when it starts with the setting on: an entry made by hand is put right.
kill "$SERVER"; wait "$SERVER" 2>/dev/null || true; SERVER=""
[ -f "$UNIT" ] && sed -i 's#^ExecStart=.*#ExecStart=/nowhere/demido serve#' "$UNIT"
echo "spoiled: $("$D" start-with-computer | tail -1)"
"$D" serve --ui-dir "$REPO/apps/web/dist" > "$SCRATCH/second.log" 2>&1 &
SERVER=$!
for _ in $(seq 1 40); do curl -sf -o /dev/null http://127.0.0.1:7398/api/v1/health && break; sleep 0.25; done
sleep 1
echo "after the server started: $("$D" start-with-computer | sed -n 2p)"
put false
echo "taken out: $([ -e "$UNIT" ] && echo "no, still at $UNIT" || echo yes)"
