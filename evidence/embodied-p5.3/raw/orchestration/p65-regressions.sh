#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:/tmp/forma14-build-env/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.95.0 MUJOCO_DYNAMIC_LINK_DIR=/tmp/forma55-mujoco LD_LIBRARY_PATH=/tmp/forma55-mujoco
export FORMA_SERVICE_BIN=/tmp/forma57/target/debug/forma-service FORMA_NATIVE_BIN=/tmp/forma57/target/debug/forma-service FORMA_OPENFORMA_PYTHON=/tmp/forma14-build-env/bin/python
repo=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
cd /tmp/forma65
cp "$repo/crates/forma-core/tests/contact-control.rs" crates/forma-core/tests/
cp "$repo/tests/test_regulated_fixture.py" tests/
cp "$repo/scripts/prepare-regulated-closure.py" scripts/
dest=/tmp/forma65-evidence/final-checks
mkdir -p "$dest"
check(){ "$@" > "$dest/$label.log" 2>&1; echo "$label: $?"; }
label=format; check cargo fmt --all
cp crates/forma-core/tests/contact-control.rs "$repo/crates/forma-core/tests/"
label=workspace-tests; check cargo test --locked --workspace --target-dir /tmp/forma57/target
label=workspace-clippy; check cargo clippy --locked --workspace --all-targets --target-dir /tmp/forma57/target -- -D warnings
label=native-clippy; check cargo clippy --locked -p forma-service --features mujoco --all-targets --target-dir /tmp/forma57/target -- -D warnings
label=goose-tests; check cargo test --locked --manifest-path spikes/goose/Cargo.toml --target-dir /tmp/forma-p3-goose-target
label=goose-clippy; check cargo clippy --locked --manifest-path spikes/goose/Cargo.toml --all-targets --target-dir /tmp/forma-p3-goose-target -- -D warnings
label=browser-state; check node scripts/test-grasp-integration-state.mjs
label=browser-package; check node scripts/test-grasp-package.mjs
label=python-install; check python -m pip install ./python
label=python-tests; check python -m unittest discover -s tests -v
