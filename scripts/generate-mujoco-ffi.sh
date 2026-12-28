#!/usr/bin/env bash
# Regenerate only when upgrading the pinned SDK. Requires bindgen-cli 0.71.1.
set -eu
include="${1:?Pass the MuJoCo 4.1.0 include directory}"
grep -Eq '^#define mjVERSION_HEADER +4001000$' "$include/mujoco/mujoco.h"
bindgen "$include/mujoco/mujoco.h" \
  --allowlist-function 'mj_(addBufferVFS|contactForce|copyData|defaultVFS|deleteData|deleteModel|deleteVFS|forward|id2name|kinematics|loadXML|makeData|objectVelocity|step|stateSize|getState|setState|version|versionString)' \
  --allowlist-type mjtState --allowlist-var mjVERSION_HEADER --no-doc-comments --no-derive-debug \
  --raw-line '// Generated from MuJoCo 4.1.0 by scripts/generate-mujoco-ffi.sh. Do not edit.' \
  -o crates/forma-service/src/physics/ffi.rs -- "-I$include"
