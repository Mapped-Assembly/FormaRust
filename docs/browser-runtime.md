# Rust-owned browser runtime

`forma-core::execution::Execution` is the task authority. It validates the package,
configuration content pin and task before execution, owns coordinated controls,
rate limits, completion predicates, uninterrupted dwell, timeout, pause/cancel,
physical excursion checks, and completion receipts. The native MuJoCo executable and the
browser compile the same implementation. Unsupported action handlers fail closed.

`forma-wasm` exposes that implementation and the existing core `Editor` with
wasm-bindgen. `bindings/browser` supplies MuJoCo's ABI, verified artifact loading,
and a worker clock. Its MuJoCo instance is private. OI receives a read-only visual
model and full body snapshots; it sends lifecycle commands rather than running
an independent task loop. Display slowdown does not control physics stepping.

## Build

Install Rust stable, `rustup target add wasm32-unknown-unknown`, and
`cargo install wasm-bindgen-cli --version 0.2.108 --locked`. Then:

```sh
./scripts/build-browser.sh
cd bindings/browser
npm ci
npm pack
```

OI consumes the generated tarball, including WASM and TypeScript bindings; it
requires neither a Rust toolchain nor a second repository at runtime. The
binding is a private distribution artifact, not a separately published service.
WASM MuJoCo is pinned to 4.1.0; the native Rust ABI is pinned to 3.3.7; passing identical
completion gates does not imply bit-for-bit numerical parity across engines.

## Current supported execution

Native scalar hinge/slide position servos, complete axis bindings, pinned MJCF
and assets, `move` actions, position and numeric observation conditions, and
simulated completion. Servo and gravity-load validation happen during MuJoCo
binding. Contact penetration and joint excursion are checked during Rust stepping.
Hardware, PD torque adapters, ideal process execution, and other handlers are
not implemented by this browser binding and must not be presented as supported.
The simulation task and the editable scene are separate Rust instances; layout
edits are not silently applied to an active physics model.

The clock accepts at most 100 ms per call to avoid unbounded catch-up after tab
suspension. Reported simulation time remains engine time. This is a virtual
simulation, not a hard-real-time or hardware controller.

## Migration boundary

OI's active runtime page no longer mounts the OF observer or derives articulated
motion from joint declarations. The active editor supports local WASM commits
using the existing Rust importer, validation, history and receipts. Native HTTP
editing/authoring remains available for existing consumers.

Deleted OI's Python live loop, WAT/Python policy, JSON workcell controller,
physics replay executor, joint synchronization and remote OpenForma execution SDK.
The installed articulated demo and its launcher are retired. `open-industries/runtime`
now exports the shared binding; `open-industries/openforma` and `rust-runtime` are removed.

OpenForma's older hardware, jog/lease, tool-IK, path and ideal-process controllers
still exist. The general OI layout editor also remains separate from the Rust
editor. Those capabilities are not migrated by this change; the entire repository
is not yet a single scene/simulation authority. The active WASM machine page owns
one MuJoCo model/data pair and one Rust Execution, with only display copies in OI.

## Native execution and physical acceptance

Install MuJoCo 3.3.7, expose its shared library as `libmujoco.so`, and set
`MUJOCO_DYNAMIC_LINK_DIR` and `LD_LIBRARY_PATH` to that directory:

```sh
cargo build --locked -p forma-service --features mujoco
./target/debug/forma-service execute /path/machine-package.json /path/task.json
node scripts/test-execution.mjs
```

`configuration.json` and hash-pinned model assets live beside the package.
`test-execution.mjs` executes a saved linear stage on both hosts, then adds a fixed
wall: the stage cannot reach its command and must fault without a receipt. An
optional directory argument exercises both unchanged full-size SO-101 lane tasks.
The shared physics module validates servo semantics, limits, gravity load, hashes
and MJCF dependencies. Native/JS bindings perform ABI access, not task decisions.
