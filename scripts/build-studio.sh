#!/usr/bin/env bash
# Produce a self-contained browser application. No native Forma executable is built.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/build-browser.sh
npm ci --ignore-scripts --no-audit --no-fund --prefix bindings/browser
npm ci --ignore-scripts --no-audit --no-fund --prefix bindings/studio

# The npm package omits the upstream notices. Extract just the license texts
# from a checksum-pinned upstream distribution without installing or running it.
dest=target/studio-licenses
mkdir -p "$dest"
check_notices() {
    echo "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30  $dest/LICENSE" | sha256sum -c - &&
    echo "aec5167579b94d6926340175b4f764b5159f4933657556d89bbfb8238d3b3eb8  $dest/LICENSES_THIRD_PARTY.md" | sha256sum -c -
}
if ! check_notices >/dev/null 2>&1; then
    wheel=$(mktemp)
    trap 'rm -f "$wheel"' EXIT
    curl -q -fsSL --proto '=https' --retry 2 -o "$wheel" 'https://files.pythonhosted.org/packages/15/3c/00c2ec0bdf2d19e408784d8afa044d05e3c3e5250e379d47ec60e829077a/mujoco_core-4.1.0-cp311-cp311-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl'
    echo "bd020e033ab0679caff92e2776a906ef27b5f0bf729377a56089a7548aef7710  $wheel" | sha256sum -c -
    for name in LICENSE LICENSES_THIRD_PARTY.md; do
        unzip -p "$wheel" "*/licenses/$name" > "$dest/$name"
    done
    check_notices
fi
node bindings/studio/build.mjs "${1:-target/forma-studio.html}" "${2:-}"
