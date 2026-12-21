#!/usr/bin/env bash
# Start the local workbench. An optional GGUF argument starts llama.cpp too.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
model_port="${FORMA_MODEL_PORT:-8080}"
model="${FORMA_MODEL:-qwen-local}"
web_port="${FORMA_STUDIO_PORT:-5173}"
workspace="${FORMA_WORKSPACE:-$HOME/.forma/studio}"
if (( $# > 1 )); then echo "Usage: bash scripts/studio.sh [model.gguf | --qwen]" >&2; exit 2; fi
command -v curl >/dev/null || { echo 'Studio needs curl on PATH.' >&2; exit 2; }
if [[ -x "$root/bin/llama/llama-server" ]]; then
    export PATH="$root/bin/llama:$PATH"
fi
if [[ "${1:-}" == --qwen ]]; then
    command -v llama-server >/dev/null || { echo 'Add llama-server to PATH first.' >&2; exit 2; }
    cache="${XDG_CACHE_HOME:-$HOME/.cache}/forma"
    name=qwen2.5-1.5b-instruct-q4_k_m.gguf
    sha=6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e
    mkdir -p "$cache"
    if [[ ! -f "$cache/$name" ]]; then
        echo "Downloading Qwen 2.5 1.5B Instruct Q4_K_M (1.12 GB) from Hugging Face"
        tmp=$(mktemp "$cache/.qwen.XXXXXXXX")
        trap 'rm -f "$tmp"' EXIT
        curl -q -fL --retry 2 --proto '=https' "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/$name" -o "$tmp"
        echo "$sha  $tmp" | sha256sum -c -
        mv "$tmp" "$cache/$name"
        trap - EXIT
    else
        echo "$sha  $cache/$name" | sha256sum -c -
    fi
    set -- "$cache/$name"
fi
if (( $# == 1 )); then
    test -f "$1" || { echo "No GGUF file at $1" >&2; exit 2; }
    gguf="$(realpath "$1")"
    command -v llama-server >/dev/null || { echo 'Add llama-server to PATH first.' >&2; exit 2; }
fi
cd "$root"
if [[ -f Cargo.toml ]]; then
    cargo build --locked -p forma-service
    bash scripts/build-browser.sh
    if [[ ! -f bindings/browser/node_modules/@mujoco/mujoco/mujoco.wasm ]] ||
       ! node -e "process.exit(require('./bindings/browser/node_modules/@mujoco/mujoco/package.json').version==='4.1.0'?0:1)"; then
        npm ci --ignore-scripts --prefix bindings/browser
    fi
    service=target/debug/forma-service
else
    service=bin/forma-service
fi
if [[ -n "${gguf:-}" ]]; then
    llama-server -m "$gguf" -a "$model" -c 4096 -np 1 -t "${FORMA_THREADS:-4}" --host 127.0.0.1 --port "$model_port" &
    pid=$!
    trap 'kill "$pid" 2>/dev/null || true' EXIT
    for ((i=0;i<120;i++)); do
        kill -0 "$pid" || exit 1
        if curl -q -fs --noproxy '*' --max-time 1 "http://127.0.0.1:$model_port/health" >/dev/null; then break; fi
        sleep 1
    done
    kill -0 "$pid" || exit 1
    if (( i == 120 )); then echo 'Model did not become ready.' >&2; exit 1; fi
fi
"$service" studio "$workspace" "$model_port" "$model" "$web_port"
