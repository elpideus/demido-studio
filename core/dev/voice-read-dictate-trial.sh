#!/usr/bin/env bash
# Reading aloud and dictation for real (DECISIONS V11): a scratch data folder with the real runtime, models and
# voice files (nothing of the person's server is touched), a short answer from a real model, then
# voice-read-dictate-try.mjs against it. The WAVs are 16 kHz mono 16-bit recordings of speech.
#
#     core/dev/voice-read-dictate-trial.sh <speech.wav>...
#
# DEMIDO_PROGRAM: another build of demido (a build of work not yet committed, in its own target folder).
# TRIAL_MODEL=stand-in: the answer comes from the providers' stand-in (core/dev/providers-stand-in.py), so that
# no model is loaded on the graphics card and nothing leaves the computer.
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
REAL="${DEMIDO_REAL_HOME:-$HOME/.local/share/demido}"
VOICE="${DEMIDO_VOICE_FILES:-$HOME/.cache/demido-voice-files}"
MODEL="${TRIAL_MODEL:-Qwen3-4B-Q4_K_M}"
[ -x "$D" ] || { echo "Build first: cargo build --manifest-path core/Cargo.toml" >&2; exit 1; }
[ -d "$VOICE" ] || { echo "No voice files in $VOICE" >&2; exit 1; }
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-voice-try-XXXXXX")"
ln -s "$REAL/runtimes" "$SCRATCH/runtimes"
ln -s "$REAL/models" "$SCRATCH/models"
ln -s "$VOICE" "$SCRATCH/voice"
export DEMIDO_HOME="$SCRATCH" DEMIDO_VAULT=file
STAND=""
if [ "$MODEL" = stand-in ]; then
  python3 -I "$REPO/core/dev/providers-stand-in.py" 8455 > "$SCRATCH/stand-in.log" 2>&1 &
  STAND=$!
  export DEMIDO_DEV_PROVIDERS=http://127.0.0.1:8455
fi
"$D" serve --listen 127.0.0.1:7399 > "$SCRATCH/server.log" 2>&1 &
SERVER=$!
# The links are removed, never what they lead to.
finish() { kill "$SERVER" $STAND 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; rm -f "$SCRATCH/runtimes" "$SCRATCH/models" "$SCRATCH/voice"; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
sleep 2
if [ "$MODEL" = stand-in ]; then
  echo "stand-in-key" | "$D" keys add anthropic Trial > /dev/null
  # Nothing is sent to a model that is not chosen.
  curl -sf -X PUT -H "Authorization: Bearer $(cat "$SCRATCH/key")" -H 'Content-Type: application/json' \
    -d '{"model":"claude-sonnet-5-5","chosen":true}' http://127.0.0.1:7399/api/v1/providers/anthropic/chosen > /dev/null
  MODEL=anthropic/claude-sonnet-5-5
fi
"$D" ask --model "$MODEL" --no-think "In three short sentences, say what a grey heron eats." > "$SCRATCH/answer.txt" 2>&1
SESSION="$(curl -s -H "Authorization: Bearer $(cat "$SCRATCH/key")" http://127.0.0.1:7399/api/v1/sessions | python3 -I -c 'import json,sys; print(json.load(sys.stdin)[0]["id"])')"
MESSAGE="$(curl -s -H "Authorization: Bearer $(cat "$SCRATCH/key")" "http://127.0.0.1:7399/api/v1/sessions/$SESSION" | python3 -I -c 'import json,sys; m=[x for x in json.load(sys.stdin)["messages"] if x["role"]=="assistant"]; print(m[-1]["id"])')"
echo "The answer to read: $(grep -v '^$' "$SCRATCH/answer.txt" | tail -3 | cut -c1-300)"
node "$REPO/core/dev/voice-read-dictate-try.mjs" 127.0.0.1:7399 "$(cat "$SCRATCH/key")" "$MESSAGE" "$@"
echo "--- what the core wrote about voice:"
grep -i "voice" "$SCRATCH/server.log" | tail -8 | cut -c1-200 || true
