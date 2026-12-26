#!/usr/bin/env bash
# Renders one picture of a mission without a display, using the software Vulkan driver. Further options go to the game, such as --mission, --camera and --after.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ $# -lt 1 ]]; then
  echo "usage: shot.sh <directory> [option]..." >&2
  exit 2
fi
folder="$(realpath -m "$1")"
shift
cd "$root"
cargo build --quiet -p kazakiri
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json WGPU_BACKEND=vulkan RUST_LOG="${RUST_LOG:-error}"
timeout 120 "${CARGO_TARGET_DIR:-target}/debug/kazakiri" --shots "$folder" "$@"
ls "$folder"
