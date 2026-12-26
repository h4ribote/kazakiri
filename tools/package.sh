#!/usr/bin/env bash
# Tests the project, builds the Windows program and packs it with its content into dist/kazakiri-windows.zip.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target=x86_64-pc-windows-gnu
name=kazakiri-windows
cd "$root"

for tool in x86_64-w64-mingw32-gcc x86_64-w64-mingw32-objdump zip; do
  command -v "$tool" > /dev/null || { echo "error: $tool is missing" >&2; exit 1; }
done
# Large files that git-lfs has not fetched are small text files.
if grep -rlI --include='*.glb' --include='*.ttf' '^version https://git-lfs' packs crates/game/assets; then
  echo "error: these files have not been fetched; run git lfs pull" >&2
  exit 1
fi

cargo test --quiet --workspace
cargo run --quiet -p kazakiri-check
cargo build --release -p kazakiri -p kazakiri-check --target "$target"

programs=("${CARGO_TARGET_DIR:-target}/$target/release/"{kazakiri,kazakiri-check}.exe)
libraries="$(for program in "${programs[@]}"; do x86_64-w64-mingw32-objdump -p "$program"; done | sed -n 's/^\s*DLL Name: //p' | tr '[:upper:]' '[:lower:]' | sort -u)"
[[ -n "$libraries" ]] || { echo "error: the libraries of the programs cannot be read" >&2; exit 1; }
# The programs must start on a plain Windows, so they may only need libraries that belong to it.
known='^(advapi32|avrt|bcrypt|bcryptprimitives|combase|comctl32|comdlg32|crypt32|d2d1|d3d11|d3d12|d3dcompiler_47|dbghelp|dwmapi|dwrite|dxgi|gdi32|imm32|kernel32|msvcrt|ncrypt|ntdll|ole32|oleaut32|opengl32|powrprof|propsys|rpcrt4|secur32|setupapi|shell32|shlwapi|ucrtbase|uiautomationcore|user32|userenv|uxtheme|winmm|ws2_32|api-ms-win-[a-z0-9-]+)\.dll$'
if foreign="$(grep -vE "$known" <<< "$libraries")"; then
  echo "error: the programs need libraries that Windows may not have:" >&2
  echo "$foreign" >&2
  exit 1
fi

rm -rf "dist/$name" "dist/$name.zip"
mkdir -p "dist/$name"
cp "${programs[@]}" crates/game/assets/BIZUDGothic-OFL.txt "dist/$name/"
cp -r packs schemas "dist/$name/"
# Text files get the line ends and the mark that old Windows editors need.
for file in manual.txt:README.txt modding.md:modding.md settings.toml:settings.toml; do
  { printf '\xef\xbb\xbf'; sed 's/$/\r/' "docs/${file%%:*}"; } > "dist/$name/${file##*:}"
done
printf 'cd /d "%%~dp0"\r\nstart "" kazakiri.exe --bench\r\n' > "dist/$name/bench.bat"
printf 'cd /d "%%~dp0"\r\nstart "" kazakiri.exe --bench --igpu\r\n' > "dist/$name/bench-igpu.bat"
printf 'cd /d "%%~dp0"\r\nkazakiri-check.exe\r\npause\r\n' > "dist/$name/check.bat"
(cd dist && zip -qr "$name.zip" "$name")
ls -l "dist/$name" "dist/$name.zip"
