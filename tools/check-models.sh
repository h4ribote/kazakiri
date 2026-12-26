#!/usr/bin/env bash
# Tests the model compiler, regenerates every model of art/ and compares it byte by byte with its GLB in packs/std/models.
# Also validates every GLB of the packs and reports definitions without a GLB and GLB files without a definition.
# Generates into a temporary directory, keeps compiled binaries in tools/.build, and exits nonzero when anything fails.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
art="$root/art"
models="$root/packs/std/models"
compiler="$root/tools/modelgen"
export CARGO_TARGET_DIR="$root/tools/.build/modelgen"
temp="$(mktemp -d)"
trap 'rm -rf "$temp"' EXIT
failed=0

fail() {
  echo "FAIL $1"
  failed=1
}

cargo test --release --quiet --locked --manifest-path "$compiler/Cargo.toml"
cargo build --release --quiet --locked --manifest-path "$compiler/Cargo.toml"
modelgen="$CARGO_TARGET_DIR/release/modelgen"

# A model with a part in the air has to be refused.
cp "$compiler/selftest/floating.ron" "$temp/"
if "$modelgen" "$temp/floating.ron" > "$temp/floating.log" 2>&1 || ! grep -q "floating, touches nothing" "$temp/floating.log"; then
  fail "a floating part was accepted"
fi

mapfile -t stored < <(find "$root/packs" -name '*.glb' | sort)
"$root/tools/glbcheck/run.sh" "$compiler/models/example.glb" "${stored[@]}" || fail "the validator found problems"

for glb in "$models"/*/*.glb; do
  name="$(basename "$glb" .glb)"
  if [[ ! -f "$art/$name/$name.ron" || "$glb" != "$models/$name/$name.glb" ]]; then
    fail "${glb#"$root/"} has no definition art/$name/$name.ron with the same place and name"
  fi
done

# Copies all definitions first, because a variant reads the definition that it extends from the folder next to its own.
for source in "$compiler/models/example.ron" "$art"/*/*.ron; do
  name="$(basename "$source" .ron)"
  mkdir "$temp/$name"
  cp "$source" "$temp/$name/"
done

# Compares the file that the compiler writes with the given suffix to a stored GLB.
check() {
  local name="$1" suffix="$2" expected="$3" dir="$temp/$1"
  "$modelgen" "$dir/$name.ron" --game || return 1
  if [[ ! -f "$expected" ]]; then
    echo "${expected#"$root/"} does not exist"
    return 1
  fi
  cmp "$dir/$name$suffix.glb" "$expected"
}

names=(example)
check example "" "$compiler/models/example.glb" > "$temp/example.log" 2>&1 &
pids=("$!")
for folder in "$art"/*/; do
  name="$(basename "$folder")"
  names+=("$name")
  check "$name" _game "$models/$name/$name.glb" > "$temp/$name.log" 2>&1 &
  pids+=("$!")
done

for i in "${!names[@]}"; do
  if wait "${pids[$i]}"; then
    echo "PASS ${names[$i]}"
  else
    fail "${names[$i]}"
    cat "$temp/${names[$i]}.log"
  fi
done
exit "$failed"
