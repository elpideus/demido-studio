#!/usr/bin/env bash
# The vault's locked file (DECISIONS U41 to U43), tried on this computer with nothing of the person's: a scratch home
# on port 7398, keys kept in its file (DEMIDO_VAULT=file), a made-up key for a search service (kept, never sent).
#  1. `demido keys passphrase` locks the file: the plain file goes, the locked one shows neither key nor passphrase.
#  2. Started again, the server's keys are locked; a wrong passphrase is refused; `demido keys unlock` opens them.
#  3. On Linux with systemd 256 or newer, `demido keys systemd on` seals a credential to this computer (in the person's
#     credential store, under this scratch home's own name), and a server started by systemd with it
#     (`LoadCredentialEncrypted=`) is unlocked as it starts; `off` deletes the credential again.
#     core/dev/vault-lock-trial.sh      (DEMIDO_PROGRAM: another build of demido)
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-vault-XXXXXX")"
export DEMIDO_HOME="$SCRATCH/home" DEMIDO_VAULT=file
mkdir -p "$DEMIDO_HOME"
UNIT=demido-vault-trial-$$
PASS="grey herons wade at dawn"
STORE="${XDG_CONFIG_HOME:-$HOME/.config}/credstore.encrypted"
STORE_WAS_THERE=$([ -d "$STORE" ] && echo yes || echo no)
finish() {
  "$D" stop > /dev/null 2>&1 || true
  systemctl --user stop "$UNIT" > /dev/null 2>&1 || true
  "$D" keys systemd off > /dev/null 2>&1 || true
  # The credential store, if this trial made it and left nothing else in it.
  [ "$STORE_WAS_THERE" = no ] && rmdir "$STORE" 2> /dev/null || true
  rm -rf "$SCRATCH"
}
trap finish EXIT INT TERM
pass() { echo "PASS  $*"; }
fail() {
  echo "FAIL  $*"
  [ -f "$SCRATCH/server.log" ] && tail -15 "$SCRATCH/server.log"
  exit 1
}
ss -ltn | grep -q ":7398 " && fail "port 7398 is taken: the trial needs it"
healthy() { curl -sf http://127.0.0.1:7398/api/v1/health > /dev/null 2>&1; }
until_ok() {
  for _ in $(seq 1 "$1"); do "${@:2}" && return 0; sleep 0.25; done
  return 1
}
start() {
  "$D" serve > "$SCRATCH/server.log" 2>&1 < /dev/null &
  until_ok 120 healthy || fail "the server did not start"
}
lock() { curl -sf -H "Authorization: Bearer $(cat "$DEMIDO_HOME/key")" http://127.0.0.1:7398/api/v1/vault | jq -c .lock; }
"$D" settings set server.address 127.0.0.1:7398 > /dev/null

# ───────── 1. locked with a passphrase ─────────
start
printf 'BSA-trial-key-0123456789\n' | "$D" keys add brave > /dev/null
[ -f "$DEMIDO_HOME/vault-keys.json" ] || fail "the key is not in the plain file"
printf '%s\n%s\n' "$PASS" "$PASS" | "$D" keys passphrase > "$SCRATCH/passphrase.txt"
[ ! -f "$DEMIDO_HOME/vault-keys.json" ] || fail "the plain file is still there"
grep -q "trial-key\|herons" "$DEMIDO_HOME/vault-keys.locked" && fail "the locked file shows the key or the passphrase"
[ "$(jq -r '.keys[] | select(.name == "brave.main") | .kept_in' "$DEMIDO_HOME/vault.json")" = locked ] || fail "the key is not said to be locked"
pass "locked with a passphrase: the plain file gone, the locked one shows neither ($(stat -c %a "$DEMIDO_HOME/vault-keys.locked"))"

# ───────── 2. started again: locked until unlocked ─────────
"$D" stop > /dev/null
start
[ "$(lock | jq -r .unlocked)" = false ] || fail "started again, the keys are not locked: $(lock)"
"$D" keys | grep -q "It is locked now" || fail "\`demido keys\` does not say they are locked"
pass "started again, the keys are locked: $(lock)"
printf 'grey herons wade at dusk\n' | "$D" keys unlock > "$SCRATCH/wrong.txt" 2>&1 && fail "a wrong passphrase unlocked them"
grep -q "not the vault's passphrase" "$SCRATCH/wrong.txt" || fail "a wrong passphrase said: $(cat "$SCRATCH/wrong.txt")"
pass "a wrong passphrase is refused: $(cat "$SCRATCH/wrong.txt")"
printf '%s\n' "$PASS" | "$D" keys unlock > /dev/null
[ "$(lock | jq -r .unlocked)" = true ] || fail "the right passphrase did not unlock them"
"$D" keys | grep -q "…6789  kept in the locked file" || fail "the key is not shown as kept in the locked file: $("$D" keys)"
pass "unlocked with the passphrase; the key is in the locked file"
"$D" keys lock > /dev/null
[ "$(lock | jq -r .unlocked)" = false ] || fail "\`demido keys lock\` did not lock them"
pass "locked again by hand"

# ───────── 3. systemd unlocks it as it starts the server ─────────
if [ "$(lock | jq -r .systemd_possible)" != true ]; then
  echo "SKIP  systemd cannot keep a credential here"
else
  printf '%s\n' "$PASS" | "$D" keys unlock > /dev/null
  "$D" keys systemd on > /dev/null
  CRED="$(lock | jq -r .credential)"
  [ -f "$STORE/$CRED" ] || fail "no credential in $STORE"
  [ "$(lock | jq -c .by)" = '["passphrase","systemd"]' ] || fail "the lock does not say systemd: $(lock)"
  pass "systemd keeps a credential for it: $STORE/$CRED"
  "$D" stop > /dev/null
  systemd-run --user --quiet --unit="$UNIT" -p LoadCredentialEncrypted="$CRED" -E DEMIDO_HOME="$DEMIDO_HOME" -E DEMIDO_VAULT=file "$D" serve
  until_ok 120 healthy || fail "the server systemd started did not answer"
  [ "$(lock | jq -r .unlocked)" = true ] || fail "started by systemd with its credential, the keys are still locked: $(lock)"
  pass "started by systemd with the credential, the keys are unlocked as it starts"
  systemctl --user stop "$UNIT"
  start
  [ "$(lock | jq -r .unlocked)" = false ] || fail "started another way, the keys are not locked"
  pass "started any other way, they wait for the passphrase"
  printf '%s\n' "$PASS" | "$D" keys unlock > /dev/null
  "$D" keys systemd off > /dev/null
  [ ! -f "$STORE/$CRED" ] || fail "the credential is still there"
  pass "systemd off: the credential is deleted"
fi

# ───────── the lock taken away ─────────
printf '%s\n' "$PASS" | "$D" keys passphrase --remove > /dev/null
[ -f "$DEMIDO_HOME/vault-keys.json" ] && [ ! -f "$DEMIDO_HOME/vault-keys.locked" ] || fail "the lock was not taken away"
grep -q "BSA-trial-key-0123456789" "$DEMIDO_HOME/vault-keys.json" || fail "the key did not come back to the plain file"
pass "the lock taken away: the key is in the plain file again"
echo "All of it works."
