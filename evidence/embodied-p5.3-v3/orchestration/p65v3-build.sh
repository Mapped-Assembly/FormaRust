#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p53-v3"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$root/venv/bin:$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.95.0
mkdir -p "$root/mujoco" "$root/logs"
python - <<'PY'
import mujoco,pathlib
root=pathlib.Path.home()/"forma-p53-v3/mujoco"
library=pathlib.Path(mujoco.__file__).parent/"libmujoco.so.3.3.7"
for name in ["libmujoco.so","libmujoco.so.3.3.7"]:
    path=root/name
    if not path.exists():path.symlink_to(library)
PY
export MUJOCO_DYNAMIC_LINK_DIR="$root/mujoco" LD_LIBRARY_PATH="$root/mujoco"
rsync -a --exclude=.git --exclude=evidence --exclude=target --exclude=node_modules "$source/" "$root/repo/"
cd "$root/repo"
find scripts -name '*.sh' -exec sed -i 's/\r$//' {} \;
cargo fmt --all
cargo fmt --manifest-path spikes/goose/Cargo.toml
for path in crates/forma-core/src/execution.rs crates/forma-core/src/observation.rs crates/forma-core/tests/persistent-grasp.rs crates/forma-service/src/physics.rs crates/forma-wasm/src/lib.rs spikes/goose/src/bin/live_reasoning.rs; do
    cp "$path" "$source/$path"
done
cargo test --locked --workspace > "$root/logs/workspace-tests.log" 2>&1
cargo clippy --locked --workspace --all-targets -- -D warnings > "$root/logs/workspace-clippy.log" 2>&1
cargo build --locked -p forma-service --features mujoco > "$root/logs/native-build.log" 2>&1
cargo test --locked -p forma-service --features mujoco > "$root/logs/native-tests.log" 2>&1
cargo clippy --locked -p forma-service --features mujoco --all-targets -- -D warnings > "$root/logs/native-clippy.log" 2>&1
bash scripts/build-browser.sh > "$root/logs/wasm-build.log" 2>&1
npm ci --prefix bindings/browser > "$root/logs/npm.log" 2>&1
node scripts/test-execution.mjs > "$root/logs/physical-regressions.log" 2>&1
node scripts/test-grasp-integration-state.mjs > "$root/logs/integration-state.log" 2>&1
node scripts/test-grasp-package.mjs > "$root/logs/grasp-package.log" 2>&1
echo "V3 builds and regression checks passed"
