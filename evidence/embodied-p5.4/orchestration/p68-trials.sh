#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p54"
attempt="${1:-attempt-1}"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$HOME/forma-p53-v3/venv/bin:$HOME/.cargo/bin:$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
export LD_LIBRARY_PATH="$HOME/forma-p53-v3/mujoco"
cp "$source/scripts/validate-trajectory.mjs" "$root/repo/scripts/"
cp "$source/scripts/prepare-trajectory-validation.py" "$root/repo/scripts/"
cd "$root/repo"
npm ci --prefix bindings/browser > "$root/logs/npm.log" 2>&1
python scripts/prepare-trajectory-validation.py "$root/$attempt"
node scripts/validate-trajectory.mjs native "$root/$attempt/cases.json" "$root/$attempt/native" "$HOME/forma-p53-v3/repo/target/debug/forma-service"
node scripts/validate-trajectory.mjs wasm "$root/$attempt/cases.json" "$root/$attempt/wasm"
