#!/usr/bin/env bash
# Renders a mission without a display, using the software Vulkan driver: one picture, or with --film consecutive frames that are checked for flashes, or with --tour a mission flown by the automatic pilot. Further options go to the game.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
task=--shots
if [[ "${1:-}" == --film || "${1:-}" == --tour ]]; then
  task="$1"
  shift
fi
if [[ $# -lt 1 || "$1" == -* ]]; then
  echo "usage: shot.sh [--film | --tour] <directory> [option]..." >&2
  exit 2
fi
folder="$(realpath -m "$1")"
shift
cd "$root"
cargo build --quiet -p kazakiri
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json WGPU_BACKEND=vulkan RUST_LOG="${RUST_LOG:-warn,wgpu_hal=error,bevy_render=error}"
limit=180
[[ "$task" == --shots ]] || limit=1800
timeout "$limit" "${CARGO_TARGET_DIR:-target}/debug/kazakiri" "$task" "$folder" "$@"
ls "$folder"
