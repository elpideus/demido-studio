#!/usr/bin/env bash
# The update of an installed .rpm or .deb (DECISIONS F54), tried on clean systems in containers that are thrown away: the
# system's real package manager and its real question for the password (polkit), and packages of a few lines signed with this
# computer's development key (never the project's). In each: a password not given, a package changed after it was signed, an
# older version, one that needs something the system does not have yet, and then the plain update.
# Needs: docker, a development build of the core (cargo build -p demido), pnpm install (Tauri's command line signs).
# Usage: core/dev/package-trial.sh [image…]   (default: fedora:45 ubuntu:24.04 debian:13)   DEMIDO=<program> KEY=<private key>
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DEMIDO="${DEMIDO:-$REPO/core/target/debug/demido}"
KEY="${KEY:-$HOME/.local/share/demido-dev-keys/updater.key}"
[ -x "$DEMIDO" ] || { echo "No program at $DEMIDO: cargo build -p demido" >&2; exit 1; }
[ -f "$KEY" ] && [ -f "$KEY.pub" ] || { echo "No key at $KEY: make one with  pnpm --filter @demido/desktop tauri signer generate --ci -p '' -w $KEY" >&2; exit 1; }
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/demido-packages-XXXXXX")"
trap 'rm -rf "$SCRATCH"' EXIT INT TERM
mkdir "$SCRATCH/lib"
# The program is this computer's: where its C library is newer than the container's, it runs with this one's own.
ldd "$DEMIDO" | grep -oE '/[^ ]+' | sort -u | while read -r lib; do cp -L "$lib" "$SCRATCH/lib/"; done
cp "$REPO/apps/desktop/src-tauri/installer/studio.demido.desktop.policy" "$KEY.pub" "$SCRATCH/"
cp "$REPO/core/dev/package-trial/"* "$SCRATCH/"

one() {
  local image=$1 at="$SCRATCH/$2"
  mkdir "$at"
  docker run --rm -v "$SCRATCH:/trial:ro" -v "$at:/made" "$image" sh /trial/make.sh > "$at/make.log" 2>&1 || { echo "$image: the packages could not be made"; tail -5 "$at/make.log"; return 1; }
  # Signed out here: the key goes into no container.
  local file version
  for file in "$at"/*.pkg; do
    version=0.2.0; case "$file" in *old.pkg) version=0.0.9 ;; esac
    (cd "$REPO/apps/desktop" && pnpm --silent tauri signer sign -f "$KEY" -p "" --app-version "$version" "$file") > /dev/null
  done
  docker run --rm -v "$SCRATCH:/trial:ro" -v "$at:/made:ro" -v "$DEMIDO:/demido:ro" "$image" sh /trial/within.sh > "$at/said.log" 2>&1 && local ended=0 || local ended=1
  sed "s|^|$image: |" "$at/said.log"
  return $ended
}
[ $# -gt 0 ] || set -- fedora:45 ubuntu:24.04 debian:13
jobs=(); n=0
for image in "$@"; do n=$((n + 1)); one "$image" "$n" & jobs+=($!); done
bad=0; for job in "${jobs[@]}"; do wait "$job" || bad=1; done
[ "$bad" = 0 ] && echo "All as it should be."
exit "$bad"
