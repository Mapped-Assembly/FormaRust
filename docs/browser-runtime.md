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
Native and WASM use MuJoCo 4.1.0. The regression suite checks both hosts
against the same physical tolerances, including faulted contact positions.

## Local planning and EcoIR

The same build produces a separate `@forma/runtime/advisory` entry. A static
site can serve just `pkg/forma_advisory.js` and `pkg/forma_advisory_bg.wasm`
side by side. The parent npm package still installs MuJoCo for the execution
entry. Advisory imports load neither that entry nor any engine or CAD assets.

```js
import init, {capabilities, planProduction, evaluateEco} from "./pkg/forma_advisory.js";

await init(); // Load the adjacent WASM once. Calls below also work offline.
const supported = JSON.parse(capabilities());
const orderJson = '{"machines":[],"stock":{"part":1},"goal":{"part":1},"operations":[],"state_limit":1}';
if (supported.local.includes("planProduction")) {
  const reply = JSON.parse(planProduction(orderJson));
  console.log(reply.error ?? reply.result);
}
```

Use `orderJson` from [the bracket order](../fixtures/production/brackets.json).
In Node, the host supplies bytes. With the package installed, initialize it
as follows and pass raw JSON text to the same functions.

```js
import {readFileSync} from "node:fs";
import {initSync, planProduction, evaluateEco} from "@forma/runtime/advisory";

const url = new URL(import.meta.resolve("@forma/runtime/advisory.wasm"));
initSync({module: readFileSync(url)});
```

| Operation | Input text | Success under `result` |
| --- | --- | --- |
| `planProduction` | Same order as `forma-service plan-production` | `proposed` with route and expected stock after the first batch, `search_limit`, `unreachable` or `complete` |
| `evaluateEco` | Same `{"document": …, "scene": …}` as `forma-service eco-evaluate` | [EcoIR](ecoir.md) study, units, provenance and scenario series |

Both calls return JSON text. Preserve the original text across the JS boundary
for exact 64-bit scene revisions. For a bound water study provide the matching
scene. Omit the scene or use `null` for the unbound tracer. Errors carry the
core `error.code`, `path`, `message` and any `details`. Invalid input JSON
returns `DECODE` at `$`. Even a `complete` decision only describes the supplied
inventory. Neither call writes stock, advances a world or issues a receipt.

`capabilities()` returns `forma.advisory-capabilities/1` JSON for this artifact.
It lists the two local exports and the EcoIR models and work limit. Virtual
execution, connected operations and measured physics are unavailable here.
Scene-specific editor permissions remain with the editor.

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

Install MuJoCo 4.1.0, expose its shared library as `libmujoco.so`, and set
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
