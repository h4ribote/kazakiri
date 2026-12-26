#!/usr/bin/env bash
# Tests the model compiler, regenerates every model of art/ with its levels of detail and compares them byte by byte with the GLB files in packs/std/models.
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
  name="$(basename "$(dirname "$glb")")"
  file="$(basename "$glb" .glb)"
  if [[ ! -f "$art/$name/$name.ron" || ! "$file" =~ ^"$name"(_[12])?$ ]]; then
    fail "${glb#"$root/"} belongs to no definition art/$name/$name.ron with the same place and name"
  fi
done

# Copies all definitions first, because a variant reads the definition that it extends from the folder next to its own, and shared entries from the folder above.
find "$art" -maxdepth 1 -name '*.ron' -exec cp {} "$temp/" \;
for source in "$compiler/models/example.ron" "$art"/*/*.ron; do
  name="$(basename "$source" .ron)"
  mkdir "$temp/$name"
  cp "$source" "$temp/$name/"
done

# Compares a file that the compiler has written to a stored GLB.
same() {
  local written="$1" expected="$2"
  if [[ ! -f "$expected" ]]; then
    echo "${expected#"$root/"} does not exist"
    return 1
  fi
  if [[ ! -f "$written" ]]; then
    echo "${expected#"$root/"} is not a result of its definition"
    return 1
  fi
  cmp "$written" "$expected"
}

# Compares the file that the compiler writes with the given suffix, and those of all levels of detail, to a stored GLB and its levels.
check() {
  local name="$1" suffix="$2" expected="$3" dir="$temp/$1" level
  "$modelgen" "$dir/$name.ron" --game || return 1
  same "$dir/$name$suffix.glb" "$expected" || return 1
  for level in _1 _2; do
    if [[ -f "$dir/$name$level.glb" || -f "${expected%.glb}$level.glb" ]]; then
      same "$dir/$name$level.glb" "${expected%.glb}$level.glb" || return 1
    fi
  done
}

# Every model takes up to 4 GB for its pictures, so that the free memory limits how many are made at the same time.
cores="$(nproc)"
limit="$(awk '/^MemAvailable/ { print int($2 / 4194304) }' /proc/meminfo)"
limit=$((limit > cores ? cores : limit < 1 ? 1 : limit))

# Checks a model in the background and leaves a file with the ending "ok" if it passes.
start() {
  local name="$1"
  while (($(jobs -rp | wc -l) >= limit)); do
    wait -n || true
  done
  (check "$@" > "$temp/$name.log" 2>&1 && touch "$temp/$name.ok") &
}

names=(example)
start example "" "$compiler/models/example.glb"
for folder in "$art"/*/; do
  name="$(basename "$folder")"
  names+=("$name")
  start "$name" _game "$models/$name/$name.glb"
done
wait

for name in "${names[@]}"; do
  if [[ -f "$temp/$name.ok" ]]; then
    echo "PASS $name"
  else
    fail "$name"
    cat "$temp/$name.log"
  fi
done
exit "$failed"
