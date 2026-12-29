# Reproduce the v1 portability matrix

This is the automated scene, planning and EcoIR subset of the
[December 16 audit](https://github.com/Mapped-Assembly/FormaRust/issues/108#issuecomment-7779812318).
Use Linux or Windows x86_64, Python 3.12, stable Rust, Node 22 or 24 and npm.
Run from the FormaRust root. The first run downloads the platform workspace
(OpenForma 0.4.8, 643 MB Linux or 479 MB Windows) and open-industries 0.3.0 (34 MB).

```bash
npm ci --ignore-scripts --prefix scripts/portability
(cd scripts/portability && npx playwright install chromium)
python -m unittest discover -s scripts/portability -v
python scripts/portability/run.py
```

Use `--workspace PATH --npm PATH` with both original archives to avoid downloading
them. With the Cargo and npm caches primed, set `CARGO_NET_OFFLINE=true` to keep
the build offline. Set `CHROME_PATH` to use an existing compatible Chromium.
The workflow uploads `target/portability/matrix.json` and `matrix.md` or a
`difference.txt` on failure. A mismatch fails the job even if the final states agree.

## Candidate inventory matrix (#114)

Both Rust core portability jobs use the same candidate Studio and scene WASM
build. Each runner builds its own native CLI and executes the
[manufacturing and warehouse experiments](portable-factory.md#two-machine-contention-114)
and the [shift and restart trials](portable-factory.md#shifts-and-bounded-catch-up-115)
inside the temporary consumer. The frozen release archives serve only the v1
checks. To reproduce CI, prepare the dependencies above and the
[browser build prerequisites](browser-runtime.md#build). Build the shared kit
once from a clean checkout on Linux.

```bash
bash scripts/build-studio.sh target/agent-studio.html
python scripts/portability/inventory_matrix.py target/inventory-kit
```

Copy the kit directory to the same path on Windows at the same commit.
Run the following on each platform.

```bash
python scripts/portability/run.py --inventory-kit target/inventory-kit
```

The kit manifest pins the revision, byte lengths and hashes. Each experiment
compares every ordered response, receipt, rejection and subsequent inspection
against uninterrupted Node execution. The ordered traces are independently
pinned. Either contender may win the separate race. The runner requires an
aborted IndexedDB write and successful recovery in each case. Missing evidence
or divergence fails the report. The platform artifacts include `contention.json`,
`warehouse.json`, `shift-mill.json` and `shift-warehouse.json` alongside the matrix.

The extended report keeps the original 3/49 result in `baseline_matrix`.
The combined `matrix` covers 70 pairs with three additional candidate columns.
Only the inventory row adds coverage. The documented CLI and offline Studio
API count as verified, bringing the total to 5/70. Direct Node access to the
private WASM binding remains experimental. All seven frozen inventory cells
remain blocked. `inventory` records the tested payloads, fixture digests,
race winners and trace hashes. This measures virtual inventory transactions.
Physical transfer recovery has a [separate gate](live-checkpoints.md#interrupted-physical-transfers).

## Current advisory bindings

Test the [local advisory entry](browser-runtime.md#local-planning-and-ecoir)
from the current checkout independently of the frozen releases. With the
[browser build prerequisites](browser-runtime.md#build) installed, run

```bash
cargo test --locked -p forma-core --test eco --test production
cargo build --locked -p forma-service
./scripts/build-browser.sh
npm ci --ignore-scripts --prefix scripts/portability
(cd scripts/portability && npx playwright install --only-shell chromium)
python scripts/portability/advisory.py
```

The native CLI supplies the reference for DOM-free Node and offline Chromium.
The suite pins the bracket proposal and every production status. Only floating
measurements under EcoIR scenarios allow an absolute difference up to
`1e-9 + 1e-12 * abs(native)`. The rest, including input units, provenance,
identifiers, revisions and rejection codes, must match exactly. The byte
comparison counts uncompressed JS and WASM response bodies for each generated
binding, excluding the harness, HTTP headers and separate MuJoCo payload.

## How to read the evidence

The frozen v1 baseline reports seven capabilities × seven execution paths. The denominator
includes every cell, including gaps. Only verified local execution counts in the
numerator. A successful v1 run verifies three local pairs out of 49 for that
platform. This measures this suite's coverage, not overall ecosystem support.

| Probe | Rust service | Installed Python | Node and Chromium, both builds |
| --- | --- | --- | --- |
| Scene and history | Verified | Remote-only via HTTP | Experimental private bindings |
| Advisory production | Verified proposal | Blocked | Unsupported |
| Water and tracer | Verified CLI | Remote-only via HTTP | Unsupported |

Python in-process editing is unsupported. Blocked includes pairs without a test
in this suite. The connected workspace, simulated motion, inventory scheduling
and complete scene archive rows stay blocked in the frozen baseline. Keep using the independent
[workspace](https://github.com/Mapped-Assembly/FormaRust/issues/104),
[machine](https://github.com/Mapped-Assembly/FormaRust/issues/105) and
[archive](https://github.com/Mapped-Assembly/FormaRust/issues/106) gates.
Other target families are listed separately and have no execution evidence here.

For a cell, look up `matrix.rows[capability][host]` and the corresponding
`baseline.hosts` adapter. The run command, OS, toolchain, evidence URL and
candidate SHA apply to the whole report. `passed` lists observed pairs.
`baseline.artifacts` pins the outer archives, `payloads` records actual component
bytes and hashes. The native service, Python client and workspace WASM use
`baseline.workspace_refs`. The npm binding has independent provenance in
`baseline.npm_source`. Its original Rust commit is unknown.
See [client versions](openforma-adapter.md#client-compatibility-for-110) for new builds.

## Replay contract

The runner checks both archive sizes and hashes before extraction, verifies
the manifest and fixture digests and copies only the required files to a fresh
temporary consumer. It runs the candidate Rust editor example as a reference.
The installed wheel drives the release binary through public loopback HTTP,
saves revision 5, stops the process and reopens from disk with a new process.
Node evaluates the generated module with codecs and no network APIs or imports.
Chromium loads only in-memory assets and goes offline before editing. Both use
the generated Scene binding directly. Neither certifies a public headless SDK.

Compare the opening scene, each of five edits including undo/redo, a retry of
the first ID, a changed duplicate and a stale command. Require the original
receipt on retry, the exact two rejection codes, unchanged snapshots and an
identical reopened scene. Object keys are unordered, arrays ordered, numbers
exact. The frozen trace digest uses sorted compact Python JSON. The released
WASM binding exposes errors as text, so only its leading Rust code is compared.
The advisory proposal is compared with the pinned route and expected stock.
EcoIR requires CLI/HTTP equality and no scene mutation. No physics claim follows.

Keep [baseline-v1.json](../scripts/portability/baseline-v1.json) when adopting
a newer release. Introduce a new reviewed baseline and retain the previous
evidence. Future production replays can consume the independent
[workcell](https://github.com/Mapped-Assembly/OpenForma/pull/125) and
[resource](https://github.com/Mapped-Assembly/OpenIndustries/pull/184) fixtures.

## Current host discovery (#112)

The private workspace package exposes `@forma/runtime/scene` and
`@forma/runtime/scene.wasm` independently of the MuJoCo loader. For static
hosting use the generated module next to its WASM file. In Node, call
`initSync({module: bytes})` with bytes supplied by the embedding host.

```js
import init, {Scene, hostCapabilities, negotiate} from "./pkg/forma_wasm.js";

await init();
const host = JSON.parse(hostCapabilities());
const probe = JSON.stringify({schema_id:"forma.capability-request/1", operation:"scene.apply"});
if (host.schema_id === "forma.host-capabilities/1" && JSON.parse(negotiate(probe)).ok) {
  const scene = new Scene(documentJson, sceneId);
  try {
    const scope = JSON.parse(scene.hostCapabilities()).scene;
    if (scope.capabilities.edits_enabled) {
      const reply = JSON.parse(scene.applyChecked(commandJson));
      console.log(reply.ok ? reply.receipt : reply.error);
    }
  } finally {
    scene.free();
  }
}
```

Supply the OI or saved scene JSON, its ID, and an [edit command](../fixtures/edit-commands.json)
as strings. Keep original JSON text for large integer revisions. The report
uses protocol 1. Its version identifies the Rust package. Each listed operation
has a kind, availability and a reason if unavailable. Treat unlisted operations
as unsupported by this contract. The advisory entry exposes only
`planProduction` and `evaluateEco`. The standalone scene module supports
local editing and virtual factory execution. It has no attached physics engine.
The MuJoCo CLI checks the linked ABI before advertising measured physics.
Discovery never grants access, dispatches actions or proves physical completion.

* Native commands are `forma-service capabilities` and `forma-service negotiate`
  (one probe on stdin). Read `ok` in the reply. For `scene-session`, send one
  JSON line with `id` and `document`, followed by one line per operation.
  Use `{"op":"snapshot"}`, `{"op":"capabilities"}`, or `op` of `apply` or
  `negotiate` with the command or probe text in `input`.
* HTTP responses for global and per-scene capabilities retain their original
  fields and add `host`. Connected publication requires both durable storage
  and an authoring backend. The installed client retains transport code
  `UNAVAILABLE`. A timeout leaves the outcome of a write uncertain.
* On an interactive session use `host_capabilities` and `negotiate` with
  a nested `probe` object, or `sim.hostCapabilities()` and `sim.negotiate(probe)`.
  Inspect `runtime.actions` for grants. Probe `runtime.dispatch` with
  `expected_epoch` and `expected_revision` to verify the current owner.
  Dispatch still checks the actual action and its preconditions.
* A rejected probe or checked edit returns `ok: false` with `error.code`,
  `path`, `message` and `details`. Handle `UNSUPPORTED_OPERATION`,
  `ADAPTER_UNAVAILABLE` and `SERVICE_DISCONNECTED` explicitly. Existing
  `Scene.apply` continues to throw an Error with the same message.

Run from the checkout with the [execution workflow](../.github/workflows/execution.yml)
toolchain, MuJoCo 4.1.0 link and loader paths, Playwright and Chromium installed.

```bash
cargo build --locked -p forma-service
cp target/debug/forma-service target/forma-default
cargo build --locked -p forma-service --features mujoco
./scripts/build-browser.sh
npm ci --prefix bindings/browser
npm ci --ignore-scripts --prefix scripts/portability
node --experimental-vm-modules scripts/portability/capabilities.mjs
python scripts/portability/instance_motion.py
export FORMA_WORLD_BINDINGS="$(mktemp -d)"
wasm-bindgen --target no-modules --out-dir "$FORMA_WORLD_BINDINGS" target/wasm32-unknown-unknown/release/forma_wasm.wasm
cargo test --locked -p forma-core --test world_ownership -- --include-ignored
```

The host-capabilities CI artifact records profiles and rejection diagnostics.
The instance-motion artifact includes live session observations. The installed
Python client runs separately in Rust core CI. No legacy checkout is required.
