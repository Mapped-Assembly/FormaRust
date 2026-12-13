#!/usr/bin/env bash
# Credential-free native build; configure MuJoCo and Python as in the existing docs.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
: "${MUJOCO_DYNAMIC_LINK_DIR:?Set the pinned native MuJoCo library directory}"
export LD_LIBRARY_PATH="$MUJOCO_DYNAMIC_LINK_DIR:${LD_LIBRARY_PATH:-}"
out=evidence/embodied-p5.6/checks/build-$(date -u +%Y%m%dT%H%M%SZ)
mkdir -p "$out"
cargo build --locked -p forma-service --features mujoco > "$out/build-native.log" 2>&1
cargo +1.95.0 build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning > "$out/build-goose.log" 2>&1
