#!/usr/bin/env bash
# Validates GLB files with the Khronos validator, installing it on first use.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
(
  flock 9
  if [[ ! -d "$here/node_modules/gltf-validator" ]]; then
    npm ci --prefix "$here" --ignore-scripts --no-audit --no-fund >&2
  fi
) 9< "$here/package-lock.json"
exec node "$here/check.js" "$@"
