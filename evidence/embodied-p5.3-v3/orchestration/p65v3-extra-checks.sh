#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p53-v3"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$root/venv/bin:$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.95.0
export PYTHONPATH="$root/repo/python" LD_LIBRARY_PATH="$root/mujoco"
cd "$root/repo"
cp "$source/spikes/goose/src/bin/live_reasoning.rs" spikes/goose/src/bin/
cargo fmt --manifest-path spikes/goose/Cargo.toml
cp spikes/goose/src/bin/live_reasoning.rs "$source/spikes/goose/src/bin/"
cargo test --locked --manifest-path spikes/goose/Cargo.toml > "$root/logs/goose-tests.log" 2>&1
cargo clippy --locked --manifest-path spikes/goose/Cargo.toml --all-targets -- -D warnings > "$root/logs/goose-clippy.log" 2>&1
cp "$source/scripts/prepare-regulated-closure.py" scripts/
cp "$source/tests/test_regulated_fixture.py" tests/
python -m unittest discover -s tests > "$root/logs/python-tests.log" 2>&1
echo "Goose and Python checks passed"
