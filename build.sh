#!/usr/bin/env bash
# Builds the termindows web app (Rust → WebAssembly) into dist/.
set -euo pipefail
cd "$(dirname "$0")"
# dist/: the UI (embedded in the app, served by termindows-serve), always on a real shell.
cargo build -p termindows-ui --target wasm32-unknown-unknown --release
rm -rf dist && mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist/pkg target/wasm32-unknown-unknown/release/termindows_ui.wasm
cp web/index.html web/style.css web/favicon.svg dist/
echo "dist/ ready: cargo run -p termindows-serve --release -- dist 8080"
