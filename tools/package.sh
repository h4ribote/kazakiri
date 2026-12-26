#!/usr/bin/env bash
# Tests the project, builds the Windows program and packs it with its data into dist/kazakiri-prototype-windows.zip.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target=x86_64-pc-windows-gnu
name=kazakiri-prototype-windows
cd "$root"

cargo test --quiet --workspace
cargo run --quiet -p kazakiri-sim --bin trial -- assets/aircraft/*.ron
cargo build --release -p kazakiri --target "$target"

program="target/$target/release/kazakiri.exe"
# The program must start on a plain Windows, so libraries of the cross compiler are not allowed.
if x86_64-w64-mingw32-objdump -p "$program" | grep -iE "DLL Name: (libgcc|libstdc|libwinpthread)"; then
  echo "error: the program needs libraries that Windows does not have" >&2
  exit 1
fi

rm -rf "dist/$name" "dist/$name.zip"
mkdir -p "dist/$name"
cp "$program" "dist/$name/"
cp -r assets "dist/$name/"
cp docs/manual.txt "dist/$name/README.txt"
printf 'start "" kazakiri.exe --bench\r\n' > "dist/$name/bench.bat"
printf 'start "" kazakiri.exe --bench --igpu\r\n' > "dist/$name/bench-igpu.bat"
(cd dist && zip -qr "$name.zip" "$name")
ls -l "dist/$name" "dist/$name.zip"
