#!/usr/bin/env bash
# Signing in from elsewhere (DECISIONS F24 to F27), tried on this computer: a scratch home whose plain listener also
# answers to demido.localhost (a name a browser treats as secure, so a passkey and the sign-in box can be tried at it
# over plain HTTP), and an HTTPS listener with a certificate of its own for that name, which no authority signed (how a
# paired device trusts a certificate by its fingerprint). Nothing of the person's: a scratch home, ports 7399 and 7443.
# Prints a sign-in link for this computer, and the address to try the sign-in box at.
#     core/dev/signin-trial.sh            (DEMIDO_PROGRAM, DEMIDO_UI: other builds of demido and of the window)
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
UI="${DEMIDO_UI:-$REPO/apps/web/dist}"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-signin-XXXXXX")"
export DEMIDO_HOME="$SCRATCH/home" DEMIDO_VAULT=file
mkdir -p "$DEMIDO_HOME"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 7 -subj "/CN=demido.localhost" \
  -addext "subjectAltName=DNS:demido.localhost" -keyout "$SCRATCH/key.pem" -out "$SCRATCH/cert.pem" 2> /dev/null
"$D" settings set server.address 127.0.0.1:7399 > /dev/null
"$D" settings set server.remote 127.0.0.1:7443 > /dev/null
"$D" settings set server.names demido.localhost > /dev/null
"$D" settings set server.tlsCert "$SCRATCH/cert.pem" > /dev/null
"$D" settings set server.tlsKey "$SCRATCH/key.pem" > /dev/null
"$D" serve --ui-dir "$UI" > "$SCRATCH/server.log" 2>&1 &
SERVER=$!
finish() { kill "$SERVER" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; rm -rf "$SCRATCH"; }
trap finish EXIT INT TERM
for _ in $(seq 1 40); do curl -sf -o /dev/null http://127.0.0.1:7399/api/v1/health && break; sleep 0.25; done
echo "Scratch home: $SCRATCH"
echo "Certificate: $(openssl x509 -in "$SCRATCH/cert.pem" -noout -fingerprint -sha256 | cut -d= -f2)"
echo "Sign in here: http://127.0.0.1:7399$("$D" open --print 2>/dev/null | sed -n 's#^http://127.0.0.1:7399##p' | head -1)"
echo "The sign-in box: http://demido.localhost:7399/   HTTPS: https://demido.localhost:7443/"
wait "$SERVER"
