#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH" RUSTUP_TOOLCHAIN=1.95.0 MUJOCO_DYNAMIC_LINK_DIR=/tmp/forma55-mujoco LD_LIBRARY_PATH=/tmp/forma55-mujoco
repo=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
cd /tmp/forma65
cp "$repo/crates/forma-service/src/grasp_state_tests.rs" crates/forma-service/src/
cargo fmt --all
cp crates/forma-service/src/grasp_state_tests.rs "$repo/crates/forma-service/src/"
cargo test --locked -p forma-service --features mujoco --target-dir /tmp/forma57/target > /tmp/forma65-evidence/final-checks/native-tests-regulated.log 2>&1
cargo clippy --locked -p forma-service --features mujoco --all-targets --target-dir /tmp/forma57/target -- -D warnings > /tmp/forma65-evidence/final-checks/native-clippy-final.log 2>&1
echo "Native regulated isolation and final clippy passed"
