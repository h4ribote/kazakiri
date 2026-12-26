#!/usr/bin/env bash
# Tests the model compiler, regenerates every stored model and compares the result with the stored GLB and the one that the flight prototype uses.
# Generates into a temporary directory, keeps compiled binaries in tools/.build, and exits nonzero when a test, a geometry check, the validator or a comparison fails.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
models="${1:-$root/models}"
compiler="$root/tools/modelgen"
export CARGO_TARGET_DIR="$root/tools/.build/modelgen"
temp="$(mktemp -d)"
trap 'rm -rf "$temp"' EXIT

cargo test --release --quiet --locked --manifest-path "$compiler/Cargo.toml"
cargo build --release --quiet --locked --manifest-path "$compiler/Cargo.toml"
modelgen="$CARGO_TARGET_DIR/release/modelgen"

# A model with a part in the air has to be refused.
cp "$compiler/selftest/floating.ron" "$temp/"
if "$modelgen" "$temp/floating.ron" > "$temp/floating.log" 2>&1 || ! grep -q "floating, touches nothing" "$temp/floating.log"; then
  echo "FAIL a floating part was accepted"
  exit 1
fi

"$root/tools/glbcheck/run.sh" "$compiler/models/example.glb" "$models"/*/*.glb

check() {
  local source="$1" name dir
  name="$(basename "$source" .ron)"
  dir="$temp/$name"
  mkdir "$dir"
  cp "$source" "$dir/" || return 1
  "$modelgen" "$dir/$name.ron" --game || return 1
  cmp "$dir/$name.glb" "${source%.ron}.glb" || return 1
  # Models that the flight prototype uses have to match their description too.
  local used="$root/prototypes/flight/assets/models/$name.glb"
  if [[ -e "$used" ]]; then
    cmp "$dir/${name}_game.glb" "$used" || return 1
    echo "matches the prototype"
  fi
}

sources=("$compiler/models/example.ron")
for path in "$models"/*/; do
  sources+=("$path$(basename "$path").ron")
done
pids=()
for source in "${sources[@]}"; do
  check "$source" > "$temp/$(basename "$source" .ron).log" 2>&1 &
  pids+=("$!")
done

failed=0
for i in "${!sources[@]}"; do
  name="$(basename "${sources[$i]}" .ron)"
  if wait "${pids[$i]}"; then
    echo "PASS $name $(grep "^matches" "$temp/$name.log" || true)"
  else
    echo "FAIL $name"
    cat "$temp/$name.log"
    failed=1
  fi
done
exit "$failed"
