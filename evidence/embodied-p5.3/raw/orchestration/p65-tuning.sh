#!/usr/bin/env bash
set -uo pipefail
export LD_LIBRARY_PATH=/tmp/forma55-mujoco
repo=/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust
for policy in policy-a policy-b; do
 /tmp/forma14-build-env/bin/python "$repo/scripts/validate-contact-closure.py" /tmp/forma57/target/debug/forma-service \
 "/tmp/forma65-evidence/$policy-tuning.json" "/tmp/forma65-evidence/native-$policy-tuning"
done
