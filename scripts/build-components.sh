#!/usr/bin/env bash
# Construit les composants WASM de components/*/source et dépose le .wasm
# (champ entry du hubio.toml) à côté du manifeste.
#
# Prérequis : rustup target add wasm32-unknown-unknown ; cargo install wasm-tools.
# Le .wasm construit est versionné : les tests du cœur et l'image l'utilisent
# sans avoir à installer cette chaîne.
set -euo pipefail
cd "$(dirname "$0")/.."

for src in components/*/source; do
  dir=$(dirname "$src")
  entry=$(sed -n 's/^entry *= *"\(.*\.wasm\)"/\1/p' "$dir/hubio.toml")
  [ -n "$entry" ] || continue
  name=$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$src/Cargo.toml" | head -1 | tr - _)
  echo "== $dir → $entry"
  cargo build --manifest-path "$src/Cargo.toml" --release --locked --target wasm32-unknown-unknown
  wasm-tools component new "$src/target/wasm32-unknown-unknown/release/$name.wasm" -o "$dir/$entry"
  wasm-tools validate "$dir/$entry"
  ls -l "$dir/$entry"
done
