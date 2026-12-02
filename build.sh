#!/usr/bin/env bash
# Builds the termindows web app (Rust → WebAssembly) into dist/.
set -euo pipefail
cd "$(dirname "$0")"
# dist/: the shipped UI (embedded in the app, served by termindows-serve): always a real shell.
cargo build -p termindows-ui --target wasm32-unknown-unknown --release
rm -rf dist && mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist/pkg target/wasm32-unknown-unknown/release/termindows_ui.wasm
cp web/index.html web/style.css web/favicon.svg dist/
# dist-mockup/: test-only, the mock-up's scripted session, which the pixel tests compare against
# the reference mock-up and the real UI against.
cargo build -p termindows-ui --target wasm32-unknown-unknown --release --features mockup --target-dir target/mockup
rm -rf dist-mockup && mkdir -p dist-mockup
wasm-bindgen --target web --no-typescript --out-dir dist-mockup/pkg target/mockup/wasm32-unknown-unknown/release/termindows_ui.wasm
cp web/index.html web/style.css web/favicon.svg dist-mockup/
echo "dist/ ready: cargo run -p termindows-serve --release -- dist 8080"
