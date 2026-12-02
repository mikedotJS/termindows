#!/usr/bin/env bash
# Builds the termindows desktop app. The web build (dist/) is embedded in the binary.
#   ./build-desktop.sh           native binary for this machine (target/release/termindows)
#   ./build-desktop.sh windows   termindows.exe + WebView2Loader.dll, zipped, and the installer
#                                termindows-setup.exe, from Linux (MinGW, NSIS)
set -euo pipefail
cd "$(dirname "$0")"
./build.sh
if [ "${1:-}" = "windows" ]; then
  T=x86_64-pc-windows-gnu
  cargo build -p termindows --release --target $T
  OUT=dist-windows/termindows
  rm -rf dist-windows && mkdir -p $OUT
  cp target/$T/release/termindows.exe $OUT/
  cp "$(find target/$T/release/build -path '*webview2-com-sys*/out/x64/WebView2Loader.dll' | head -1)" $OUT/
  (cd dist-windows && zip -qr termindows-windows-x64.zip termindows)
  echo "dist-windows/termindows-windows-x64.zip ready"
  # The installer (NSIS: apt install nsis).
  if command -v makensis > /dev/null; then
    V=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/desktop/Cargo.toml | head -1)
    makensis -V2 -DVERSION="$V" -DAPPDIR="$PWD/$OUT" -DOUTFILE="$PWD/dist-windows/termindows-setup.exe" installer/termindows.nsi
    echo "dist-windows/termindows-setup.exe ready"
  else
    echo "makensis not found: no installer (apt install nsis)"
  fi
else
  cargo build -p termindows --release
  echo "target/release/termindows ready"
fi
