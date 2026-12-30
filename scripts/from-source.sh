#!/usr/bin/env bash
# Builds Demido from its source on a clean system, by the words of docs/INSTALL.md ("From the source") and the README: the lines
# that install packages are read out of the document, so a package it forgets is a failure here and not at a person's.
# For a container that is thrown away, as root (.github/workflows/from-source.yml). Usage: from-source.sh apt|dnf|pacman
set -euo pipefail
[ -n "${CI:-}" ] && [ "$(id -u)" = 0 ] || { echo "This installs packages: only for a container that is thrown away (CI=1, as root)."; exit 2; }
with=${1:?apt, dnf or pacman}
cd "$(dirname "$0")/.."

# What every computer has and a container has not: a way to fetch, to unpack, and git.
case "$with" in
  apt) apt-get update -qq; apt-get install -y -qq curl ca-certificates xz-utils git > /dev/null; yes=-y ;;
  dnf) dnf install -y -q curl ca-certificates xz tar git findutils > /dev/null; yes=-y ;;
  pacman) pacman -Syu --noconfirm --needed curl ca-certificates xz tar git > /dev/null; yes=--noconfirm ;;
  *) echo "apt, dnf or pacman"; exit 2 ;;
esac

lines=$(sed -n '/^## From the source/,$p' docs/INSTALL.md | grep -E "^sudo $with " || true)
[ -n "$lines" ] || { echo "docs/INSTALL.md has no line for $with"; exit 1; }
while IFS= read -r line; do
  echo "== $line"
  # shellcheck disable=SC2086 # The words of the line are the words of the command.
  DEBIAN_FRONTEND=noninteractive ${line#sudo } $yes < /dev/null > /dev/null
done <<< "$lines"

echo "== Rust, as rustup.rs says"
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none > /dev/null
export PATH="$HOME/.cargo/bin:$PATH"

echo "== Node.js $(cat .node-version), from nodejs.org, checked against its list"
base="https://nodejs.org/dist/latest-v$(cat .node-version).x"
sums=$(curl -fsSL "$base/SHASUMS256.txt"); file=$(awk '/-linux-x64\.tar\.xz$/ { print $2 }' <<< "$sums")
curl -fsSL -o "/tmp/$file" "$base/$file"
(cd /tmp && grep -F " $file" <<< "$sums" | sha256sum -c --quiet -)
mkdir -p /opt/node && tar -xJf "/tmp/$file" -C /opt/node --strip-components=1
export PATH="/opt/node/bin:$PATH"
pnpm=$(sed -n '/^## From the source/,$p' docs/INSTALL.md | grep -oE 'npm install --global pnpm' | head -1)
echo "== $pnpm"; $pnpm > /dev/null

echo "== pnpm install, the window, the core, the desktop app"
pnpm install --frozen-lockfile
pnpm app:build
cargo build --manifest-path core/Cargo.toml --locked
cargo run --manifest-path core/Cargo.toml --locked -- system
cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml --locked
echo "Built from the source, with what docs/INSTALL.md names."
