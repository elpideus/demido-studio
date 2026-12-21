#!/usr/bin/env bash
# The finished mail tools with real models (DECISIONS Y17, research note 70): a scratch home with the real runtime
# and models, the mail stand-in (`demido mail-stand-in`, development builds) spoken to in the clear, and
# core/dev/mail-tools-trial.py, which asks each model to answer a message, save a file from one, send it on, and look
# in the sent mail. DEMIDO_PROGRAM: another build of demido. Arguments: the models (all four test models when none).
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
REAL="${DEMIDO_REAL_HOME:-$HOME/.local/share/demido}"
[ -x "$D" ] || { echo "Build first: cargo build --manifest-path core/Cargo.toml" >&2; exit 1; }
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-mail-tools-XXXXXX")"
ln -s "$REAL/runtimes" "$SCRATCH/runtimes"
ln -s "$REAL/models" "$SCRATCH/models"
"$D" mail-stand-in > "$SCRATCH/mail.log" 2>&1 &
MAIL=$!
export DEMIDO_HOME="$SCRATCH" DEMIDO_VAULT=file DEMIDO_DEV_MAIL_PLAIN=1
"$D" serve --listen 127.0.0.1:7399 > "$SCRATCH/server.log" 2>&1 &
SERVER=$!
finish() { kill "$SERVER" "$MAIL" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
sleep 3
IMAP="$(sed -n 's/.*IMAP 127\.0\.0\.1:\([0-9]*\).*/\1/p' "$SCRATCH/mail.log")"
SMTP="$(sed -n 's/.*SMTP 127\.0\.0\.1:\([0-9]*\).*/\1/p' "$SCRATCH/mail.log")"
IMAP="$IMAP" SMTP="$SMTP" python3 -I "$REPO/core/dev/mail-tools-trial.py" "$@"
