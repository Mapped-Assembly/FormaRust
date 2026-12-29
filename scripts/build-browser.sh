#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Panic locations are embedded in the distributable WASM. Keep paths useful
# without publishing the builder's home, Cargo registry or checkout path.
flags=${CARGO_ENCODED_RUSTFLAGS:-${RUSTFLAGS:-}}
if [[ -z ${CARGO_ENCODED_RUSTFLAGS:-} ]]; then
    flags=${flags// /$'\x1f'}
fi
remap_source_path() {
    local source="$1"
    if command -v cygpath >/dev/null; then
        source=$(cygpath -w "$source")
    fi
    flags+="${flags:+$'\x1f'}--remap-path-prefix=$source=$2"
}
remap_source_path "$HOME" /builder
remap_source_path "${CARGO_HOME:-$HOME/.cargo}" /cargo
remap_source_path "$PWD" /forma
export CARGO_ENCODED_RUSTFLAGS="$flags"
cargo build --locked --release --target wasm32-unknown-unknown -p forma-wasm -p forma-advisory
artifacts="${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release"
wasm-bindgen "$artifacts/forma_wasm.wasm" --target web --out-dir bindings/browser/pkg
wasm-bindgen "$artifacts/forma_advisory.wasm" --target web --out-dir bindings/browser/pkg
mkdir -p bindings/browser/test-fixtures
cp -R fixtures/runtime-slide bindings/browser/test-fixtures/
cp fixtures/room-table.oi.json bindings/browser/test-fixtures/
