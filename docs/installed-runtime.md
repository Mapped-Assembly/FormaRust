# Installed native/WASM runtime candidate (#14)

OpenForma remains the public distribution owner. `package_demo.py` builds the
MuJoCo-enabled service and `scripts/build-browser.sh` from one committed source
tree, then replaces OI's development binding with that build before bundling its UI.

## Contents and build requirements

- `bin/forma-service[.exe]`: scene authority, CAD adapter, physical execution and EcoIR.
- `lib/libmujoco.so.3.3.7` on Linux; `bin/mujoco.dll` on Windows.
- `ui/`: production OI dashboard including Rust and MuJoCo WASM and worker assets.
- `runtime/`: the same binding and locked MuJoCo npm dependency for headless parity.
- Existing `bin/node`, MCP adapter, bootstrap, launchers, fixtures and offline wheels.
- `manifest.json`: exact FormaRust/OI/OpenForma revisions, native feature, pinned
  MuJoCo dependency versions, wasm-bindgen version and runtime/UI file checksums.
- Native MuJoCo distribution licenses.

Builders need Rust's WASM target, wasm-bindgen-cli 0.2.108, Node 22, Python 3.12,
`mujoco==3.3.7`, and Linux `patchelf`. Windows additionally needs the pinned
MuJoCo SDK import library through `MUJOCO_DYNAMIC_LINK_DIR`; the release workflow
downloads and checksum-verifies that SDK. These are **build** requirements only.

Linux embeds `$ORIGIN/../lib` in the executable's RUNPATH. Extraction directory and
working directory are arbitrary; users do not set `LD_LIBRARY_PATH`. Windows
uses normal adjacent-DLL lookup. Windows installed parity remains a required CI
gate, not an inferred consequence of Linux success.

## Acceptance

`installed-distribution-test.py ARCHIVE` installs the bundled OpenForma wheel into
a fresh environment, verifies version-specific manifest resolution and checksum
rejection, acquires components through `forma install`, exercises occupied-port
failure/recovery, MCP and installed EcoIR CLI/HTTP equivalence, then shuts down.
Deleting the test manifest before startup verifies pinned offline component reuse.

OI's installed workspace acceptance tests native CAD publication, dashboard edits,
save/reopen, duplicate startup, owned endpoint cleanup and failed-start preservation.
Set `FORMA_EXECUTION_TEST` to this repository's `scripts/test-execution.mjs` to
add native/headless-WASM/Chromium physical acceptance against the extracted bundle.
`FORMA_INSTALLED_BUNDLE` makes the existing physical regression use packaged
executables, bindings and fixtures, with `LD_LIBRARY_PATH` removed.

The old articulated demo path was retired by #45. Release validation must use
shared Rust execution rather than the obsolete `--with-motion-example` option
from unmerged #44. #43's logical-item work and OI #147's retired agent demo are
not prerequisites. OpenForma's machine-server PRs are not required for standalone
Rust execution. The focused OI viewer integration must be reviewed before final
release pins are approved.

Candidate archive tests are not proof of an updated public release. Existing
published 0.4.5 assets remain immutable; a later approved version is required to
make these capabilities the default public installation. Do not close #14 until
the complete installed acceptance matrix is satisfied.

## Numerical parity scope

The pinned native engine is MuJoCo 3.3.7; the existing npm WASM engine is 4.1.0.
Both use the same Rust execution core. Successful action IDs, status, observation
keys and declared position gates must agree. Collision rejection uses the existing
fixture bounds (no completion receipts, slide below 12 mm and positive contact
penetration). Contact equilibria are not bit-identical across these engine
versions: the installed regression observed 10.587540 mm native versus 10.296136 mm
WASM. No physical constraint, task timeout or completion gate is relaxed.
Full cross-engine numerical identity is not claimed.
