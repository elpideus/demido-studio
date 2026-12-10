#!/usr/bin/env bash
# Being reached from elsewhere (DECISIONS F28 to F30), tried on this computer with nothing of the person's: scratch
# homes on ports 7398 (this computer) and 7399 (HTTPS).
#  1. `demido server expose network`: Demido's own authority signs a certificate that curl trusts, once given the
#     authority downloaded from /authority.crt (whose fingerprint `demido server` shows), at the .local name and at a
#     network address; `demido server close` starts the server again with nothing beyond this computer.
#  2. `demido server expose internet`, against Pebble (Let's Encrypt's own test server, downloaded once from its
#     release into the cache, with its stand-in DNS answering 127.0.0.1 for every name): the certificate is fetched by
#     TLS-ALPN-01 on Demido's own listener, and curl trusts it given Pebble's root. Then a start that would fail is
#     refused before the server stops.
#     core/dev/server-expose-trial.sh      (DEMIDO_PROGRAM, DEMIDO_UI: other builds of demido and of the window)
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
UI="${DEMIDO_UI:-$REPO/apps/web/dist}"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-expose-XXXXXX")"
PEBBLE_VERSION=v2.10.3
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/demido-dev/pebble-$PEBBLE_VERSION"
export DEMIDO_VAULT=file
PIDS=()
HOMES=()
finish() {
  for h in "${HOMES[@]}"; do DEMIDO_HOME="$h" "$D" stop > /dev/null 2>&1 || true; done
  for p in "${PIDS[@]}"; do kill "$p" 2> /dev/null || true; done
  wait 2> /dev/null || true
  rm -rf "$SCRATCH"
}
trap finish EXIT INT TERM
pass() { echo "PASS  $*"; }
fail() {
  echo "FAIL  $*"
  for l in "$SCRATCH"/*.log; do [ -f "$l" ] && { echo "--- $l"; tail -15 "$l"; }; done
  exit 1
}
# Tries a command until it succeeds, for up to a number of quarter seconds.
until_ok() {
  local tries="$1"
  shift
  for _ in $(seq 1 "$tries"); do "$@" > /dev/null 2>&1 && return 0; sleep 0.25; done
  return 1
}
healthy() { curl -sf "http://127.0.0.1:7398/api/v1/health" | grep -q '"ok"'; }
listening() { ss -ltn | grep -q ":$1 "; }
not_listening() { ! listening "$1"; }
start() {
  DEMIDO_HOME="$1" "$D" serve --ui-dir "$UI" > "$SCRATCH/$2.log" 2>&1 < /dev/null &
  PIDS+=($!)
  until_ok 120 healthy || fail "the server in $2 did not start"
}

for port in 7398 7399 14000 15000 8053 8055; do
  listening "$port" && fail "port $port is taken: the trial needs it"
done

# ───────── 1. the same network ─────────
export DEMIDO_HOME="$SCRATCH/lan"
HOMES+=("$DEMIDO_HOME")
mkdir -p "$DEMIDO_HOME"
"$D" settings set server.address 127.0.0.1:7398 > /dev/null
"$D" server expose network --port 7399 --yes > "$SCRATCH/lan-expose.txt"
grep -qE "server.tls +files → lan" "$SCRATCH/lan-expose.txt" && grep -q "authority.crt" "$SCRATCH/lan-expose.txt" || { cat "$SCRATCH/lan-expose.txt"; fail "expose network said something else"; }
pass "expose network: remote on every address, Demido's own certificate, what to do on a device"
start "$DEMIDO_HOME" lan
curl -sf http://127.0.0.1:7398/authority.crt -o "$SCRATCH/authority.crt" || fail "the authority is not served"
openssl x509 -inform der -in "$SCRATCH/authority.crt" -out "$SCRATCH/authority.pem"
print="$(openssl x509 -in "$SCRATCH/authority.pem" -noout -fingerprint -sha256 | cut -d= -f2)"
shown="$("$D" server --json | jq -r .authority)"
[ "$print" = "$shown" ] || fail "the authority downloaded ($print) is not the one shown ($shown)"
pass "the authority downloaded from /authority.crt is the one \`demido server\` shows: $shown"
NAME="$("$D" server --json | jq -r '.names[]' | grep '\.local$' | head -1 || true)"
if [ -n "$NAME" ]; then
  curl -sf --cacert "$SCRATCH/authority.pem" --resolve "$NAME:7399:127.0.0.1" "https://$NAME:7399/api/v1/health" | grep -q '"ok"' || fail "https://$NAME:7399 is not trusted"
  pass "https://$NAME:7399 answers with a certificate the authority signed"
fi
IP="$("$D" server --json | jq -r '.names[]' | grep -E '^[0-9]+(\.[0-9]+){3}$' | head -1 || true)"
if [ -n "$IP" ]; then
  curl -sf --cacert "$SCRATCH/authority.pem" "https://$IP:7399/api/v1/health" | grep -q '"ok"' || fail "https://$IP:7399 is not trusted"
  pass "https://$IP:7399 answers too, by its address"
  curl -sf "https://$IP:7399/api/v1/health" > /dev/null 2>&1 && fail "a device that does not trust the authority was let in"
  pass "a device that does not trust the authority is refused"
fi
[ "$("$D" server --json | jq -r .remote)" != null ] || fail "\`demido server\` does not say where it is reached"
"$D" server close --yes > "$SCRATCH/lan-close.txt"
until_ok 120 not_listening 7399 || fail "after close, it still listens on 7399"
until_ok 120 healthy || fail "after close, it did not start again"
[ "$("$D" server --json | jq -r .remote)" = null ] || fail "after close, \`demido server\` still says it is reached from elsewhere"
pass "close: started again, on this computer only"
"$D" stop > /dev/null

# ───────── 2. a domain, with Let's Encrypt's test server ─────────
if [ ! -x "$CACHE/pebble" ] || [ ! -x "$CACHE/pebble-challtestsrv" ]; then
  mkdir -p "$CACHE" "$SCRATCH/download"
  for part in pebble pebble-challtestsrv; do
    curl -sSfL -o "$SCRATCH/download/$part.tar.gz" "https://github.com/letsencrypt/pebble/releases/download/$PEBBLE_VERSION/$part-linux-amd64.tar.gz"
    tar -xzf "$SCRATCH/download/$part.tar.gz" -C "$SCRATCH/download"
    install -m 755 "$SCRATCH/download/$part-linux-amd64/linux/amd64/$part" "$CACHE/$part"
  done
  for f in test/certs/localhost/cert.pem test/certs/localhost/key.pem test/certs/pebble.minica.pem; do
    curl -sSfL -o "$CACHE/$(basename "$f")" "https://raw.githubusercontent.com/letsencrypt/pebble/$PEBBLE_VERSION/$f"
  done
fi
cat > "$SCRATCH/pebble.json" << EOF
{ "pebble": { "listenAddress": "127.0.0.1:14000", "managementListenAddress": "127.0.0.1:15000",
  "certificate": "$CACHE/cert.pem", "privateKey": "$CACHE/key.pem", "httpPort": 5002, "tlsPort": 7399,
  "ocspResponderURL": "", "externalAccountBindingRequired": false, "keyAlgorithm": "ecdsa",
  "profiles": { "default": { "description": "trial", "validityPeriod": 7776000 } } } }
EOF
"$CACHE/pebble-challtestsrv" -defaultIPv4 127.0.0.1 -defaultIPv6 "" -dnsserver 127.0.0.1:8053 -doh "" -http01 "" -https01 "" -tlsalpn01 "" -management 127.0.0.1:8055 > "$SCRATCH/dns.log" 2>&1 &
PIDS+=($!)
PEBBLE_VA_NOSLEEP=1 "$CACHE/pebble" -config "$SCRATCH/pebble.json" -dnsserver 127.0.0.1:8053 > "$SCRATCH/pebble.log" 2>&1 &
PIDS+=($!)
until_ok 80 curl -sf --cacert "$CACHE/pebble.minica.pem" https://localhost:14000/dir || fail "Pebble did not start"

export DEMIDO_HOME="$SCRATCH/acme"
HOMES+=("$DEMIDO_HOME")
mkdir -p "$DEMIDO_HOME"
"$D" settings set server.address 127.0.0.1:7398 > /dev/null
"$D" server expose internet --name demido.test --port 7399 --email trial@example.org --yes > "$SCRATCH/acme-expose.txt"
grep -qE "server.tls +files → acme" "$SCRATCH/acme-expose.txt" && grep -q "forward TCP 443" "$SCRATCH/acme-expose.txt" || { cat "$SCRATCH/acme-expose.txt"; fail "expose internet said something else"; }
pass "expose internet: remote on every address, a certificate from Let's Encrypt for demido.test, what to do on the router"
# Only this computer's address for the trial: Pebble reaches it there.
"$D" settings set server.remote 127.0.0.1:7399 > /dev/null
DEMIDO_DEV_ACME_DIRECTORY=https://localhost:14000/dir DEMIDO_DEV_ACME_ROOT="$CACHE/pebble.minica.pem" start "$DEMIDO_HOME" acme
curl -sf --cacert "$CACHE/pebble.minica.pem" https://localhost:15000/roots/0 > "$SCRATCH/pebble-root.pem" || fail "Pebble gave no root"
trusted() { curl -sf --cacert "$SCRATCH/pebble-root.pem" --resolve demido.test:7399:127.0.0.1 https://demido.test:7399/api/v1/health | grep -q '"ok"'; }
until_ok 240 trusted || fail "no certificate from Pebble within a minute ($("$D" events --json --limit 30 | jq -c '[.[] | select(.kind | startswith("server.certificate"))] | .[0]'))"
pass "https://demido.test:7399 answers with the certificate Pebble issued after the TLS-ALPN-01 challenge on Demido's own listener"

# A start that would fail is refused while the server still answers.
"$D" settings set server.names "" > /dev/null
code="$(curl -s -o "$SCRATCH/refused.json" -w '%{http_code}' -X POST -H "Authorization: Bearer $(cat "$DEMIDO_HOME/key")" -H "Origin: http://127.0.0.1:7398" http://127.0.0.1:7398/api/v1/server/restart)"
[ "$code" = 422 ] && grep -q "would not start" "$SCRATCH/refused.json" || fail "a restart that would fail was not refused ($code: $(cat "$SCRATCH/refused.json"))"
healthy || fail "the server stopped after all"
pass "a restart that would not start is refused, and the server goes on: $(jq -r .error.message "$SCRATCH/refused.json")"
echo "All of it works."
