#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p54"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$HOME/forma-p53-v3/venv/bin:$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.95.0 CARGO_TARGET_DIR="$HOME/forma-p53-v3/repo/target"
export MUJOCO_DYNAMIC_LINK_DIR="$HOME/forma-p53-v3/mujoco" LD_LIBRARY_PATH="$HOME/forma-p53-v3/mujoco"
export FORMA_TEST_BINARY="$CARGO_TARGET_DIR/debug/forma-service"
export FORMA_TRAJECTORY_FIXTURE="$root/attempt-1/fixtures/gantry-obstacle"
export FORMA_TEST_FIXTURE="$root/repo/fixtures/grasp-gantry"
cd "$root/repo"
cp "$source/spikes/goose/src/bin/live_reasoning.rs" spikes/goose/src/bin/
cargo fmt --manifest-path spikes/goose/Cargo.toml
cp spikes/goose/src/bin/live_reasoning.rs "$source/spikes/goose/src/bin/"
cargo test --locked --manifest-path spikes/goose/Cargo.toml > "$root/logs/goose-tests.log" 2>&1
cargo test --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning -- --ignored > "$root/logs/goose-real-tests.log" 2>&1
cargo clippy --locked --manifest-path spikes/goose/Cargo.toml --all-targets -- -D warnings > "$root/logs/goose-clippy.log" 2>&1
cargo clippy --locked -p forma-service --features mujoco --all-targets -- -D warnings > "$root/logs/native-clippy.log" 2>&1
node scripts/test-execution.mjs > "$root/logs/physical-regressions.log" 2>&1
node scripts/test-grasp-integration-state.mjs > "$root/logs/integration-state.log" 2>&1
node scripts/test-grasp-package.mjs > "$root/logs/grasp-package.log" 2>&1
echo "Goose real-session and physical regression checks passed"
