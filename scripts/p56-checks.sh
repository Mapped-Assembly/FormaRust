#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
: "${MUJOCO_DYNAMIC_LINK_DIR:?Set the pinned native MuJoCo library directory}"
export LD_LIBRARY_PATH="$MUJOCO_DYNAMIC_LINK_DIR:${LD_LIBRARY_PATH:-}"
out=evidence/embodied-p5.6/checks/regressions-$(date -u +%Y%m%dT%H%M%SZ)
mkdir -p "$out"
cargo test --locked --workspace > "$out/workspace.log" 2>&1
echo $? > "$out/workspace.exit"
cargo test --locked -p forma-service --features mujoco > "$out/native.log" 2>&1
echo $? > "$out/native.exit"
cargo +1.95.0 test --locked --manifest-path spikes/goose/Cargo.toml > "$out/goose.log" 2>&1
echo $? > "$out/goose.exit"
python scripts/test-embodied-p5-budget.py > "$out/budget.log" 2>&1
echo $? > "$out/budget.exit"
