#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p53-v3"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$root/venv/bin:$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:$PATH" RUSTUP_TOOLCHAIN=1.95.0
cd "$root/repo"
cp "$source/crates/forma-core/tests/persistent-grasp.rs" crates/forma-core/tests/
cargo fmt --all
cp crates/forma-core/tests/persistent-grasp.rs "$source/crates/forma-core/tests/"
cargo test --locked -p forma-core --test persistent-grasp > "$root/logs/persistent-tests-final.log" 2>&1
cargo clippy --locked -p forma-core --all-targets -- -D warnings > "$root/logs/core-clippy-final.log" 2>&1
cp "$source/scripts/validate-contact-closure.py" scripts/
cp "$source/scripts/validate-contact-closure.mjs" scripts/
python -m py_compile "$source/scripts/prepare-persistent-validation.py" "$source/scripts/select-persistent-policy.py" "$source/scripts/prepare-persistent-probes.py" "$source/scripts/report-persistent-validation.py" scripts/validate-contact-closure.py
node --check scripts/validate-contact-closure.mjs
node --check bindings/browser/index.js
cargo fmt --all --check
cargo fmt --manifest-path spikes/goose/Cargo.toml --check
echo "Final focused checks passed"
