#!/usr/bin/env bash
set -uo pipefail
base=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration
bash "$base/p65-wasm.sh" selected-cases selected
bash "$base/p65-wasm.sh" matched-cases matched
