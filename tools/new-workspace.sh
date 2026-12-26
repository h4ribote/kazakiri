#!/usr/bin/env bash
# Creates work/<task> with its own copy of the model compiler, so that agents working in parallel never share files.
# Definitions of the named models of art/, those that they extend, and all shared files of art/ are copied to work/<task>/out for rework.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ $# -lt 1 ]]; then
  echo "usage: new-workspace.sh <task> [model...]" >&2
  exit 2
fi
task="$1"
shift
if [[ ! "$task" =~ ^[a-z0-9][a-z0-9-]*$ ]]; then
  echo "error: task name must use lowercase letters, digits and hyphens: $task" >&2
  exit 2
fi
sources=("$root/tools/modelgen/models/example.ron")
for model in "$@"; do
  # A variant needs the definition that it extends as well.
  while [[ -n "$model" ]]; do
    source="$root/art/$model/$model.ron"
    if [[ ! -f "$source" ]]; then
      echo "error: art/ has no model with this name: $model" >&2
      exit 2
    fi
    if [[ " ${sources[*]} " == *" $source "* ]]; then
      break
    fi
    sources+=("$source")
    model="$(sed -n 's/^ *extends: *"\([^"]*\)".*/\1/p' "$source")"
  done
done

target="$root/work/$task"
mkdir -p "$root/work"
if ! mkdir "$target"; then
  echo "error: workspace is already in use or cannot be created: $target" >&2
  exit 1
fi
mkdir "$target/out"
cp -r "$root/tools/modelgen/"{Cargo.toml,Cargo.lock,src,scripts} "$target/"
cp "${sources[@]}" "$target/out/"
find "$root/art" -maxdepth 1 -name '*.ron' -exec cp {} "$target/out/" \;

echo "created $target"
echo "build:    cd $target && cargo build --release"
echo "generate: ./target/release/modelgen out/example.ron --game"
echo "validate: $root/tools/glbcheck/run.sh out/example_game.glb"
echo "finish:   out/<name>.ron and its pictures go to art/<name>/, out/<name>_game.glb becomes packs/std/models/<name>/<name>.glb, and out/<name>_1.glb and out/<name>_2.glb go next to it"
