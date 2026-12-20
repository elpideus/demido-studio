#!/usr/bin/env bash
# Servers a model starts (brief 4.26, DECISIONS T32 to T35), tried for real: a scratch home on port 7398 with the real
# runtime, the real models and the real copy of the browser linked (read only by this server; the browser's own
# profile is not linked: a fresh one is made here), and `servers-trial.py` asking each test model to start a website
# and a Node API in a folder and say what they serve. Nothing of the person's server is touched.
#
#     DEMIDO_BIN=core/target/work/debug/demido core/dev/servers-trial.sh [model …]
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_BIN:-$REPO/core/target/debug/demido}"
REAL="${DEMIDO_REAL_HOME:-$HOME/.local/share/demido}"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-servers-XXXXXX")"
H="$SCRATCH/home"
mkdir -p "$H/programs/browser"
ln -s "$REAL/runtimes" "$H/runtimes"
ln -s "$REAL/models" "$H/models"
[ -d "$REAL/programs/browser/versions" ] && ln -s "$REAL/programs/browser/versions" "$H/programs/browser/versions" && cp "$REAL/programs/browser/browser.json" "$H/programs/browser/" 2>/dev/null || true
export DEMIDO_HOME="$H" DEMIDO_VAULT=file
"$D" serve --listen 127.0.0.1:7398 --ui-dir "$REPO/apps/web/dist" > "$SCRATCH/server.log" 2>&1 &
SERVER=$!
# The links are removed, never what they lead to.
finish() { kill "$SERVER" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; rm -f "$H/runtimes" "$H/models" "$H/programs/browser/versions"; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
sleep 3
python3 -I -u "$REPO/core/dev/servers-trial.py" "$H" "$SCRATCH/work" "$@"
