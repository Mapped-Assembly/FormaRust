#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
repo=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
cd /tmp/forma65
cp "$repo/scripts/validate-contact-closure.mjs" scripts/
node scripts/validate-contact-closure.mjs "/tmp/forma65-evidence/$1.json" "/tmp/forma65-evidence/wasm-$2"
