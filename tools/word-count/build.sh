#!/usr/bin/env bash
# Builds word_count's component from its source and packs it, signed (DECISIONS C12):
#   tools/word-count/build.sh [<key file>]
#   tools/word-count/build.sh --component <file>     only the component, to compare it with the one in package/
# The key defaults to ~/.local/share/demido-dev-keys/tools.key, a development key of this computer's, made when it
# is not there; never in the repository. The package and its signature go to tools/word-count/dist/.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
# The same source gives the same file wherever it is built: the folders of the computer that builds it stay out.
component() {
  cd "$HERE"
  RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HERE=/word-count --remap-path-prefix=$(rustc --print sysroot)=/rust" \
    CARGO_TARGET_DIR="$HERE/target" cargo build -j 2 --release --locked --target wasm32-wasip2
}
if [ "${1:-}" = --component ]; then
  OUT="$(realpath "$(dirname "$2")")/$(basename "$2")"
  ( component )
  cp "$HERE/target/wasm32-wasip2/release/word_count.wasm" "$OUT"
  exit 0
fi
KEY="${1:-$HOME/.local/share/demido-dev-keys/tools.key}"
( component )
cp "$HERE/target/wasm32-wasip2/release/word_count.wasm" "$HERE/package/tool.wasm"
cargo run --quiet --manifest-path "$REPO/core/Cargo.toml" -p demido-core --example pack_tool -- "$HERE/package" "$KEY" "$HERE/dist"
