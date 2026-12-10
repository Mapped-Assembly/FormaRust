#!/usr/bin/env bash
set -uo pipefail
repo=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH" LD_LIBRARY_PATH=/tmp/forma55-mujoco
host=$1
cd /tmp/forma65
if [ "$host" = wasm ]; then cp "$repo/scripts/validate-contact-closure.mjs" scripts/; fi
for kind in legacy selected matched; do
 if [ "$host" = native ]; then
  /tmp/forma14-build-env/bin/python "$repo/scripts/validate-contact-closure.py" /tmp/forma65-service-final \
   "/tmp/forma65-evidence/$kind-cases.json" "/tmp/forma65-evidence/final-$host-$kind"
 else
  node scripts/validate-contact-closure.mjs "/tmp/forma65-evidence/$kind-cases.json" "/tmp/forma65-evidence/final-$host-$kind"
 fi
 echo "$host-$kind: $?"
done
