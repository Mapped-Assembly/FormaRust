#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --release --target wasm32-unknown-unknown -p forma-wasm -p forma-advisory
wasm-bindgen target/wasm32-unknown-unknown/release/forma_wasm.wasm --target web --out-dir bindings/browser/pkg
wasm-bindgen target/wasm32-unknown-unknown/release/forma_advisory.wasm --target web --out-dir bindings/browser/pkg
mkdir -p bindings/browser/test-fixtures
cp -R fixtures/runtime-slide bindings/browser/test-fixtures/
cp fixtures/room-table.oi.json bindings/browser/test-fixtures/
