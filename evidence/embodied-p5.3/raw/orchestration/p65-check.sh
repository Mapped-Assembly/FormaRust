#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:/tmp/forma14-build-env/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.95.0 MUJOCO_DYNAMIC_LINK_DIR=/tmp/forma55-mujoco LD_LIBRARY_PATH=/tmp/forma55-mujoco
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
mkdir -p /tmp/forma65-evidence
if [ ! -d /tmp/forma65 ]; then git clone --branch feat/embodied-contact-closure https://github.com/Mapped-Assembly/FormaRust.git /tmp/forma65 || exit 1; fi
cd /tmp/forma65 || exit 1
cp "$source/crates/forma-core/src/execution.rs" crates/forma-core/src/
cp "$source/crates/forma-core/tests/contact-control.rs" crates/forma-core/tests/
cp "$source/crates/forma-core/src/grasp.rs" crates/forma-core/src/
cp "$source/crates/forma-core/tests/grasp-feasibility.rs" crates/forma-core/tests/
dest=/tmp/forma65-evidence/${1:-initial}
mkdir -p "$dest"
check() { "$@" > "$dest/$label.log" 2>&1; echo "$label: $?"; }
label=format-before; check cargo fmt --all --check
label=format; check cargo fmt --all
cp crates/forma-core/src/execution.rs "$source/crates/forma-core/src/"
cp crates/forma-core/tests/contact-control.rs "$source/crates/forma-core/tests/"
cp crates/forma-core/src/grasp.rs "$source/crates/forma-core/src/"
cp crates/forma-core/tests/grasp-feasibility.rs "$source/crates/forma-core/tests/"
label=workspace-tests; check cargo test --locked --workspace --target-dir /tmp/forma57/target
label=workspace-clippy; check cargo clippy --locked --workspace --all-targets --target-dir /tmp/forma57/target -- -D warnings
label=native-tests; check cargo test --locked -p forma-service --features mujoco --target-dir /tmp/forma57/target
label=native-build; check cargo build --locked -p forma-service --features mujoco --target-dir /tmp/forma57/target
label=wasm-build; check bash scripts/build-browser.sh
label=npm; check npm ci --prefix bindings/browser
export FORMA_NATIVE_BIN=/tmp/forma57/target/debug/forma-service
label=physical-regressions; check node scripts/test-execution.mjs
