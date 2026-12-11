#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p54"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$HOME/forma-p53-v3/venv/bin:$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.95.0
export MUJOCO_DYNAMIC_LINK_DIR="$HOME/forma-p53-v3/mujoco" LD_LIBRARY_PATH="$HOME/forma-p53-v3/mujoco"
export CARGO_TARGET_DIR="$HOME/forma-p53-v3/repo/target"
mkdir -p "$root/repo" "$root/logs"
rsync -a --exclude=.git --exclude=evidence --exclude=target --exclude=node_modules "$source/" "$root/repo/"
cd "$root/repo"
if [ ! -e target ]; then ln -s "$CARGO_TARGET_DIR" target; fi
find scripts -name '*.sh' -exec sed -i 's/\r$//' {} \;
cargo fmt --all
cargo fmt --manifest-path spikes/goose/Cargo.toml
rsync -a crates/ "$source/crates/"
cp spikes/goose/src/bin/live_reasoning.rs "$source/spikes/goose/src/bin/"
cargo test --locked -p forma-core --test trajectory > "$root/logs/trajectory-tests.log" 2>&1
cargo test --locked --workspace > "$root/logs/workspace-tests.log" 2>&1
cargo clippy --locked --workspace --all-targets -- -D warnings > "$root/logs/workspace-clippy.log" 2>&1
cargo test --locked -p forma-service --features mujoco > "$root/logs/native-tests.log" 2>&1
cargo build --locked -p forma-service --features mujoco > "$root/logs/native-build.log" 2>&1
bash scripts/build-browser.sh > "$root/logs/wasm-build.log" 2>&1
echo "P5.4 initial build and tests passed"
