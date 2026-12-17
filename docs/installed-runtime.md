# Installed native/WASM runtime candidate (#14)

OpenForma remains the public distribution owner. `package_demo.py` builds the
MuJoCo-enabled service and `scripts/build-browser.sh` from one committed source
tree, then replaces OI's development binding with that build before bundling its UI.

## Contents and build requirements

- `bin/forma-service[.exe]`: scene authority, CAD adapter, physical execution and EcoIR.
- `lib/libmujoco.so.4.1.0` on Linux; `bin/mujoco.dll` on Windows.
- `ui/`: production OI dashboard including Rust and MuJoCo WASM and worker assets.
- `runtime/`: the same binding and locked MuJoCo npm dependency for headless parity.
- Existing `bin/node`, MCP adapter, bootstrap, launchers, fixtures and offline wheels.
- `manifest.json`: exact FormaRust/OI/OpenForma revisions, native feature, pinned
  MuJoCo dependency versions, wasm-bindgen version and runtime/UI file checksums.
- Native MuJoCo distribution licenses.

Builders need Rust's WASM target, wasm-bindgen-cli 0.2.108, Node 22, Python 3.12,
`mujoco==4.1.0`, and Linux `patchelf`. Windows additionally needs the pinned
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

Both hosts pin MuJoCo 4.1.0. The native service checks the linked ABI
before loading a model and reports the engine's own version string. The
browser package pins the same version and the build rejects mismatched pins.

Run `node scripts/test-execution.mjs` after building both bindings. Receipts,
terminal states, observed positions and collision rejection must agree on
successful and faulted runs. The blocked transfer must retain only its index
receipt. The final position tolerance remains 0.2 in the declared axis unit.

The native module uses a small allowlist of C functions and their generated
type dependencies. To regenerate the declarations, install bindgen-cli 0.71.1
and libclang, then run `bash scripts/generate-mujoco-ffi.sh /path/to/mujoco/include`
followed by `cargo fmt --all`. Bindgen emits compile-time layout assertions for
the 64-bit ABI. Regenerate and check these when upgrading the SDK.
