#!/usr/bin/env bash
set -euo pipefail
root="$HOME/forma-p53-v3"
source=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH" LD_LIBRARY_PATH="$root/mujoco"
host="$1"; shift
for name in "$@"; do
    if [ "$host" = native ]; then
        python3 "$source/scripts/validate-contact-closure.py" "$root/repo/target/debug/forma-service" "$root/experiments/$name.json" "$root/experiments/native-$name" > "$root/logs/native-$name.log" 2>&1
    else
        cp "$source/scripts/validate-contact-closure.mjs" "$root/repo/scripts/"
        cp "$source/bindings/browser/index.js" "$root/repo/bindings/browser/"
        node "$root/repo/scripts/validate-contact-closure.mjs" "$root/experiments/$name.json" "$root/experiments/wasm-$name" > "$root/logs/wasm-$name.log" 2>&1
    fi
done
echo "$host $* completed"
