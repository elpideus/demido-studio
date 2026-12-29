#!/usr/bin/env bash
# `demido update`, tried with no real release (DECISIONS F21 to F23): a server installed from a release's folder in a
# scratch place, a stand-in for the project's releases on this computer announcing a newer version, signed with a
# development key of this computer's (never the project's, which is the owner's to make), and the server updated
# through the command line: checked, tried on a copy of the database, installed, started again as the new version, the
# old files kept. Three times: a new version that crashes as it starts (the one before is back by itself, and says so),
# one that comes up, and the way back from it when asked.
# Needs: pnpm install (Tauri's command line, to sign), cargo build of the core, pnpm app:build.
# Usage: core/dev/server-update-trial.sh   (KEY=<private key file>, default ~/.local/share/demido-dev-keys/updater.key;
#        DEMIDO_PROGRAM, DEMIDO_UI: the builds to install; DEMIDO_NEW: the program built with DEMIDO_VERSION=9.9.9, when
#        it is there already; PORT, RELEASES_PORT; STAY=1 stops before installing and leaves the server and the stand-in running, for the window)
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
KEY="${KEY:-$HOME/.local/share/demido-dev-keys/updater.key}"
[ -f "$KEY" ] && [ -f "$KEY.pub" ] || { echo "No key at $KEY: make one with  pnpm --filter @demido/desktop tauri signer generate --ci -p '' -w $KEY" >&2; exit 1; }
D="${DEMIDO_PROGRAM:-$REPO/core/target/debug/demido}"
UI="${DEMIDO_UI:-$REPO/apps/web/dist}"
HELPER="$REPO/core/helpers/whatsapp/target/debug/demido-whatsapp"
[ -x "$D" ] && [ -f "$UI/index.html" ] || { echo "Build the core and the window first." >&2; exit 1; }
[ -f "$HELPER" ] || HELPER="$D"   # WhatsApp's helper is not used here; any file stands in for it.
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-server-update-XXXXXX")"
PORT="${PORT:-7398}" RELEASES_PORT="${RELEASES_PORT:-7396}"
STAND=""
finish() {
  [ -n "$STAND" ] && kill "$STAND" 2>/dev/null
  # The server, whichever version answers now: by the port it listens on.
  local pid; pid="$(ss -ltnp 2>/dev/null | sed -n "s/.*127\.0\.0\.1:$PORT .*pid=\([0-9]*\).*/\1/p" | head -1)"
  [ -n "$pid" ] && [ -z "${STAY:-}" ] && kill "$pid" 2>/dev/null
  wait 2>/dev/null || true
  [ -z "${STAY:-}" ] && rm -rf "$SCRATCH"
}
trap finish EXIT INT TERM

# The new version: the same program, stamped 9.9.9, packaged and signed as the release workflow does it.
NEW="${DEMIDO_NEW:-}"
if [ -z "$NEW" ]; then
  echo "Building the program stamped as 9.9.9…"
  (cd "$REPO" && DEMIDO_VERSION=9.9.9 CARGO_TARGET_DIR="$REPO/core/target/trial-9.9.9" cargo build --quiet -j 2 --manifest-path core/Cargo.toml -p demido)
  NEW="$REPO/core/target/trial-9.9.9/debug/demido"
fi
mkdir -p "$SCRATCH/releases/releases/latest/download" "$SCRATCH/releases/api" "$SCRATCH/releases/files" "$SCRATCH/pieces"
node "$REPO/scripts/package-release.mjs" --version 9.9.9 --platform linux-x64 --program "$NEW" --helper "$HELPER" --ui "$UI" --out "$SCRATCH/releases/files" > /dev/null
ARCHIVE="$SCRATCH/releases/files/demido-studio-9.9.9-linux-x64.tar.gz"
(cd "$REPO/apps/desktop" && pnpm --silent tauri signer sign -f "$KEY" -p "" --app-version 9.9.9 "$ARCHIVE" > /dev/null)
node "$REPO/scripts/desktop-installers.mjs" server --archive "$ARCHIVE" --platform linux-x64 --out "$SCRATCH/pieces" > /dev/null
python3 -I - "$SCRATCH" "$RELEASES_PORT" <<'PY'
import json, sys
scratch, port = sys.argv[1], sys.argv[2]
pieces = json.load(open(f"{scratch}/pieces/updater-server-linux-x64.json"))
platforms = {k: {"signature": v["signature"], "url": f"http://127.0.0.1:{port}/files/{v['file']}"} for k, v in pieces.items()}
latest = {"version": "9.9.9", "notes": "A trial release: nothing in it is new.\nIt is the same program, stamped 9.9.9.", "pub_date": "2026-12-10T00:00:00Z", "platforms": platforms}
json.dump(latest, open(f"{scratch}/releases/releases/latest/download/latest.json", "w"))
json.dump([{"tag_name": "v9.9.9", "prerelease": False, "draft": False, "html_url": f"http://127.0.0.1:{port}/tag/v9.9.9",
            "assets": [{"name": "latest.json", "browser_download_url": f"http://127.0.0.1:{port}/releases/latest/download/latest.json"}]}],
          open(f"{scratch}/releases/api/releases", "w"))
PY
python3 -I -m http.server "$RELEASES_PORT" --bind 127.0.0.1 --directory "$SCRATCH/releases" > "$SCRATCH/releases.log" 2>&1 &
STAND=$!

# The server as a release installs it: its own folder, the program beside the window's files.
INSTALLED="$SCRATCH/installed/demido-studio"
mkdir -p "$INSTALLED"
cp "$D" "$INSTALLED/demido"
cp -r "$UI" "$INSTALLED/ui"
export DEMIDO_HOME="$SCRATCH/home" DEMIDO_VAULT=file DEMIDO_DEV_UPDATES_AT="http://127.0.0.1:$RELEASES_PORT" DEMIDO_DEV_UPDATE_KEY="$(cat "$KEY.pub")"
mkdir -p "$DEMIDO_HOME"
"$INSTALLED/demido" settings set server.address "127.0.0.1:$PORT" > /dev/null
serve() {
  (cd "$SCRATCH" && setsid env "$@" "$INSTALLED/demido" serve >> "$SCRATCH/server.log" 2>&1 < /dev/null &)
  for _ in $(seq 1 40); do curl -sf -o /dev/null "http://127.0.0.1:$PORT/api/v1/health" && break; sleep 0.25; done
}
runs() { curl -s "http://127.0.0.1:$PORT/api/v1/health" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["version"])'; }
is() { [ "$2" = "$3" ] && echo "ok: $1 ($2)" || { echo "NOT OK: $1: $2, not $3" >&2; exit 1; }; }
WAS="$("$INSTALLED/demido" --version | cut -d' ' -f2)"
if [ -n "${STAY:-}" ]; then serve; else serve DEMIDO_DEV_CRASHES_AS=9.9.9; fi
echo "== before: $(curl -s "http://127.0.0.1:$PORT/api/v1/health")"
echo "== demido update --check"
"$INSTALLED/demido" update --check
if [ -n "${STAY:-}" ]; then
  echo "Left running on $PORT, offering 9.9.9, for the window to install (scratch: $SCRATCH)."
  echo "Sign in: $("$INSTALLED/demido" open --print 2>/dev/null | head -1)"
  trap - EXIT
  wait "$STAND"
  exit 0
fi
echo "== demido update --yes, to a version that crashes as it starts"
"$INSTALLED/demido" update --yes && { echo "NOT OK: that was no success" >&2; exit 1; }
is "the version before is back by itself" "$(runs)" "$WAS"
is "and it is one server" "$(pgrep -fc "^$INSTALLED/demido serve")" 1
"$INSTALLED/demido" events | grep -m1 updates.went_back
"$INSTALLED/demido" stop
echo "== demido update --yes, to one that comes up"
serve
"$INSTALLED/demido" update --yes
is "the new version runs" "$(runs)" 9.9.9
sleep 5
is "it is not on trial any more" "$(ls "$DEMIDO_HOME/updates")" ""
echo "== after: $(curl -s "http://127.0.0.1:$PORT/api/v1/health")"
echo "== the folder: $(cd "$INSTALLED" && ls -A | tr '\n' ' ')"
echo "== kept from before: $(cat "$INSTALLED/.demido-before/version") ($(cd "$INSTALLED/.demido-before" && ls -A | tr '\n' ' '))"
echo "== the program now says: $("$INSTALLED/demido" --version)"
echo "== demido update --back --yes"
"$INSTALLED/demido" update --back --yes
is "the version before runs again" "$(runs)" "$WAS"
echo "== the folder: $(cd "$INSTALLED" && ls -A | tr '\n' ' ')"
