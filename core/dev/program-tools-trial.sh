#!/usr/bin/env bash
# A program's session with Demido's own tools (DECISIONS U40), and changes to the window (I21), in a scratch home on
# port 7396 with no model of the person's linked (nothing loads on the graphics card): a stand-in for Claude Code
# (core/dev/claude-stand-in.sh) is Demido's copy, signed in as far as Demido can tell, and calls make_app or
# change_window on the server Demido gives it; the providers' stand-in (core/dev/providers-stand-in.py, on the port
# after) answers for models elsewhere, with any key. Nothing is sent to Anthropic or anyone. Stays running until
# stopped; prints a one-use sign-in link for a browser.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="$REPO/core/target/debug/demido"
PORT="${1:-7396}"
[ -x "$D" ] || { echo "Build first: cargo build --manifest-path core/Cargo.toml" >&2; exit 1; }
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-program-tools-XXXXXX")"
COPY="$SCRATCH/programs/claude-code/versions/2.1.330"
mkdir -p "$COPY"
cp "$REPO/core/dev/claude-stand-in.sh" "$COPY/claude"
chmod +x "$COPY/claude"
printf '{"provider":"claude-code","version":"2.1.330","path":"%s","size":%s,"checked":"a stand-in of core/dev","from":"core/dev/claude-stand-in.sh","kept_at":%s}\n' "$COPY/claude" "$(stat -c %s "$COPY/claude")" "$(date +%s000)" > "$SCRATCH/programs/claude-code/kept.json"
STANDS=$((PORT + 1060))
python3 -I "$REPO/core/dev/providers-stand-in.py" "$STANDS" > "$SCRATCH/stand-in.log" 2>&1 &
STAND=$!
export DEMIDO_HOME="$SCRATCH" DEMIDO_VAULT=file DEMIDO_DEV_PROVIDERS="http://127.0.0.1:$STANDS"
"$D" serve --listen "127.0.0.1:$PORT" --ui-dir "$REPO/apps/web/dist" > "$SCRATCH/server.log" 2>&1 &
SERVER=$!
finish() { kill "$SERVER" "$STAND" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
sleep 2
echo "Scratch home: $SCRATCH"
echo "Sign in: $("$D" open --print 2>/dev/null | grep -o "http://127.0.0.1:$PORT[^ ]*" | head -1)"
wait "$SERVER"
