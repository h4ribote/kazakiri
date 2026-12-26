#!/usr/bin/env bash
# Creates work/<task> with its own copy of the model compiler, so that agents working in parallel never share files.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ $# -ne 1 ]]; then
  echo "usage: new-workspace.sh <task>" >&2
  exit 2
fi
task="$1"
if [[ ! "$task" =~ ^[a-z0-9][a-z0-9-]*$ ]]; then
  echo "error: task name must use lowercase letters, digits and hyphens: $task" >&2
  exit 2
fi

target="$root/work/$task"
mkdir -p "$root/work"
if ! mkdir "$target"; then
  echo "error: workspace is already in use or cannot be created: $target" >&2
  exit 1
fi
mkdir "$target/out"
cp -r "$root/tools/modelgen/"{Cargo.toml,Cargo.lock,src,scripts} "$target/"
cp "$root/tools/modelgen/models/example.ron" "$target/out/"

echo "created $target"
echo "build:    cd $target && cargo build --release"
echo "generate: ./target/release/modelgen out/example.ron"
echo "validate: $root/tools/glbcheck/run.sh out/example.glb"
