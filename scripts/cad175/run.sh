#!/usr/bin/env bash
# Linux host. Set MUJOCO_DYNAMIC_LINK_DIR to a directory with both library names.
set -euo pipefail
cd "$(dirname "$0")/../.."
export LD_LIBRARY_PATH="${MUJOCO_DYNAMIC_LINK_DIR:?Supply MuJoCo 4.1.0}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
cargo build --locked -p forma-service --bin forma-service
cargo build --release --locked -p forma-service --features mujoco --example cad175_native
cargo build --release --locked -p forma-wasm --target wasm32-unknown-unknown --example cad175_browser
wasm-bindgen target/wasm32-unknown-unknown/release/examples/cad175_browser.wasm --target web --out-dir target/cad175/pkg
python scripts/cad175/bench.py
python scripts/cad175/test_parity.py
