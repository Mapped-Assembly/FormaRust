# World ownership and handoff

[Issue #264](https://github.com/Mapped-Assembly/FormaRust/issues/264) · Source inventory at
[ae68538](https://github.com/Mapped-Assembly/FormaRust/tree/ae68538b4a53680708e1556cbde62aa847ab1f94).
The contract below separates existing stores from the integration still required.
A scene snapshot describes a layout. It does not authorize execution or identify
the complete history of a production run.

## Current writers and recovery paths

| State | Writer and identity | Durable boundary |
| --- | --- | --- |
| Layout | [Editor](../crates/forma-core/src/edit.rs) accepts a scene ID, expected revision and command ID. Undo and redo advance the revision. Selection, camera and drag previews stay local. | [Store](../crates/forma-service/src/storage.rs) locks the native data directory, keeps its UUID in `workspace-id` and atomically replaces `<hex UTF-8 scene ID>.json`. The WASM editor returns snapshot bytes to its caller. Both now check the requested scene ID on reopen. Editor retry receipts and undo stacks are session-local. |
| Geometry | [Publication](../crates/forma-core/src/publication.rs) prepares a candidate against a base asset version and explicit instance IDs. The host verifies artifact bytes and dependencies before commit. | The asset root holds immutable manifests and geometry. The native store recovers `publication-intent.json` across scene, `jobs.json` and `publications.json` writes. [Scene packages](native-scene-packages.md) carry exact registered assets and attachments. |
| Motion | [Execution](../crates/forma-core/src/execution.rs) owns stepping, feedback and request receipts. Interactive dispatch checks epoch, expected runtime revision and request ID. The action ID selects a definition. | Live state belongs to the active runtime. Only supported explicit checkpoints can continue. A measured pose never edits an authored transform. |
| Material | [Ledger](../crates/forma-core/src/lifecycle.rs) applies an operation at a ledger revision and tick. Entity identity survives movement and remains reserved after retirement. | Replay the opening manifest and ordered events through Ledger. Active locations and lineage are derived. No general durable world ledger is wired into scene save. |
| Production | [Factory](../crates/forma-core/src/factory.rs) schedules resource and job IDs from project input, timed changes and completion gates. It projects accepted work through the ledger. | Finite runs and feedback projections are reconstructed in memory. Do not apply a rendered inventory snapshot as another transaction. Durable reservations and restart remain #114 and #115. |
| Portable job | [Job](../crates/forma-core/src/portable.rs) validates guided state and a dwell checkpoint. Job ID, revision, ancestor digests and registry hash constrain continuation. | Hosts transport the serialized job. Check `accepts` before replacing a lineage. A fork records its origin and resets the new job revision. This does not package an arbitrary running factory. |

## Rules for connecting the owners

1. Resolve workspace, world, scene, authored revision and instance before resolving
   the asset pin. Two instances can share a manifest. Never use that manifest as
   a control target. A local workspace UUID is a storage identity, not a portable
   world ID. Preserve world and run IDs explicitly in the future #106 manifest.
2. Route human and agent edits through the same editor. Check the expected
   revision under the owning session's write guard. Commit only the prepared
   candidate. A competing stale edit must refresh. An identical command retry
   returns its receipt in that session. A changed payload fails. Refuse live
   publication and unresolved runtime dependencies. Rebind after replacement.
3. For #105, bind the selected instance and pin to a run, machine package,
   body and joint mapping, runtime epoch and authorized controls. Recheck before
   inference and dispatch. Losing ownership cancels dispatch. Never redirect to
   an example machine. A dispatch acknowledgement alone cannot prove motion.
4. For #106, pause at an agreed tick and persist references to the validated
   owners above in one package. Keep scene, runtime, ledger and job revisions
   separate. Stage and validate all inputs before publication. Reopen paused,
   acquire fresh authority and explicitly resume. A replay stays read-only.
   No credentials or live leases travel with the package.
5. Link completed action receipts to material operations by run and stable
   operation ID. On restart, reconcile unresolved external effects before retry.
   Neither an expired epoch nor a new editor can provide durable deduplication.
   Until those records are available, refuse automatic continuation of uncertain
   operations. A new instance cannot inherit another fixture's verification.

## Reproduce the first regression

Use Rust with the wasm32-unknown-unknown target, wasm-bindgen-cli 0.2.108,
Python 3 with Playwright and Chromium. Set CHROME_PATH for a system browser.
Run from the repository root.

```sh
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
export FORMA_WORLD_BINDINGS="$(mktemp -d)"
wasm-bindgen --target no-modules --out-dir "$FORMA_WORLD_BINDINGS" \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/debug/forma_wasm.wasm"
cargo test --locked -p forma-core --test world_ownership -- --include-ignored --nocapture
```

The [native fixture](../crates/forma-core/tests/world_ownership.rs) places west
and east presses on the same synthetic v1 pin. A native publication changes only
east to v2 and preserves placement. Active simulation and an unresolved runtime
guard independently block replacement. A separate trial starts from both v1
pins, edits east's **authored placement** in [offline Chromium](../scripts/portability/world_scene.py),
reopens the result in a fresh context and returns it to Rust. Compare the entire
scene, receipt and next publication with uninterrupted native editing. The test
prints the returned snapshot, receipt, browser version and rejection codes.

This checks scene JSON and synthetic metadata only. It does not transfer CAD
bytes, actuate a press, exercise an agent, or restore a production run. The
remaining proof requires #105 machine binding, #106 package transfer and the
spacer fixture comparison across a checkpoint.

## Selected motion in a loaded workcell

The [#105](https://github.com/Mapped-Assembly/FormaRust/issues/105)
profile supports coordinated position axes per instance. A
trusted host opens the complete workcell once. The policy submits ordinary
`ActionRequest` values to that execution. The policy cannot supply the
selection, edit the package or switch the selected instance during dispatch.

| Input | Required binding |
| --- | --- |
| Configuration | `instance_controls` pins `world_id`, `run_id`, `scene_id`, `scene_revision` and an `instances` map keyed by placed instance ID. Each entry supplies `asset_id`, `asset_version`, `source_digest`, `body`, `axis` and `action`. The existing configuration hash covers these fields. |
| Scene | Each controlled instance has one whole-body runtime dependency. This profile uses the instance ID as the registered machine ID and requires the live epoch. Replacing a pin, owner or run requires a new binding. |
| Observation request | `scope.control` contains the world, run and selected instance IDs. Grant exactly its axes and include its root body. The host can also grant read access to the peer body for comparison. Omit both selection and controls for existing unscoped packages. |
| Execution | Both adapters supply joint owner names from the compiled model. Rust verifies the joint, servo and body relationship and compares the selected neutral body origin with the authored world origin within 1e-8 m. Capabilities and receipts identify the target. Repeated request IDs retain the existing epoch-local retry semantics. |

The primary `axis` belongs to `body`. The optional `additional_axes` map
assigns each extra axis ID to its compiled joint body. For example, the XY
fixture uses `"axis": "axis-west"`, `"body": "link-west"` and
`"additional_axes": {"y-west": "stage-west"}`. Each joint must be on that
root or below it without crossing another controlled root. All actuated axes
must be accounted for exactly once. The authorized move maps one parameter to
each axis through `parameter_axes`. A Studio goal supplies the complete
`position` object, for example `{"axis-west":70,"y-west":30}`. Single-axis
sessions still accept a scalar. See [saved programs](studio.md#save-and-replay-a-program).

Run from the repository root after installing MuJoCo 4.1.0, the Rust WASM
target, wasm-bindgen-cli 0.2.108, Python Playwright and Chromium. Configure
`MUJOCO_DYNAMIC_LINK_DIR` and `LD_LIBRARY_PATH` as in the
[execution workflow](../.github/workflows/execution.yml). For a nonstandard
build directory set `FORMA_NATIVE_BIN` to the service executable.

```sh
cargo build --locked -p forma-service --features mujoco
./scripts/build-browser.sh
npm ci --prefix bindings/browser
python3 scripts/portability/instance_motion.py > target/instance-motion.json
```

The [test policy](../scripts/portability/instance_motion.py) selects each
copy in turn in fresh trials with two slides or two hinged lids. Both copies
share the same simulation in each trial. The browser loads local modules
and goes offline before constructing the runtime. The report includes the
generated packages, commands, rejection reasons, measured observations and
receipts. Require the peer pose to stay unchanged, both joint and body motion
to be within 0.1 mm or 0.1 degree of the target, matching receipts and
cross-host differences below 1e-8 in the declared units and seconds.

The declarations use synthetic CAD pins and real hashed MJCF. The test
exercises the browser runtime directly. It does not attach to a running
Studio editor, discover assets, deserialize a saved run or use an LLM.
The HTTP SO-101 example remains separate. A trusted host must allocate a
fresh epoch and invalidate sessions on disconnect or replacement. The
scheduler protects the command scope. Physical coupling can still move an
uncommanded body in other models.

## Edit and rebind one instance (#264 step 2)

After the native MuJoCo build, browser build and Playwright setup in
[Shared native and WASM execution](../.github/workflows/execution.yml), run
`python scripts/portability/instance_cad.py target/instance-cad`.
The workflow uploads the `instance-cad` directory with measured feedback and
receipts in `report.json`, one edit request per selection and four runnable
machine packages. Replay a publication with
`target/debug/forma-service prepare-instance-cad < target/instance-cad/east-edit.json`.
The offline WASM entry point is `prepare_instance_cad(request_json)`.

Both copies start on the same 160 × 80 × 40 mm Workbench extrusion. The
[trial](../scripts/portability/instance_cad.py) tries each selection independently.
It widens a slide to 190 mm or changes the lid profile from 80 to 120 mm.
Rust replaces one feature, rebuilds STEP and binary STL, checks the source
digest and prepares a scene revision for exactly one instance. The caller
owns the candidate and files. The package binds each declared body to its
version's STL at fixed density, so MuJoCo derives mass and inertia from the
edited geometry. It checks compiled spans, retained placement and peer pin,
then compares an 80 mm stroke or 45° rotation against native feedback.

This path accepts centred, axis-aligned rectangular extrusions. A live owner
blocks publication. After cancellation and disposal, the trial publishes
against the retained authored scene and starts a fresh run at neutral with
a new epoch. The old binding, a damaged mesh and commands from the previous
epoch must fail. This procedure does not transfer live joint state.

## Independent workcell distribution (#264 step 5)

The [independent workflow](../.github/workflows/independent-workcell.yml) builds a
shared `common.zip` for offline Studio, browser bindings, test drivers and
FormaRust fixtures. Each platform supplies its own `native.zip` with the Rust
CLI and MuJoCo 4.1.0. The installed jobs start on fresh x64 Linux and Windows
runners without a checkout. Both archives from the same run are required.
The tests use Python 3.12, Playwright and Chromium. The simulation runs in
the CLI and WASM. There is no HTTP server, inference endpoint or legacy
repository. The browser module test supplies local bytes through Playwright
before disconnecting. Studio opens directly from disk offline.

Download the inner ZIPs from `workcell-common` and `workcell-Linux` or
`workcell-Windows`. In a new directory, provision the browser once and use
the full workflow commit SHA in place of REVISION. On Linux add
`--with-deps` to the browser installation if system libraries are missing.

```sh
python -m pip install playwright==1.66.1
python -m playwright install chromium
python -I -m zipfile -e common.zip "clean install"
python -I -m zipfile -e native.zip "clean install"
python -I "clean install/run.py" REVISION results
```

The [driver](../scripts/workcell/run.py) verifies every installed file before
and after execution. Keep results outside the installation. The host report
records the revision, file hashes, platform, browser and measured results.
The [comparator](../scripts/workcell/compare.py) checks both reports from the
same kit, with absolute tolerance 1e-8 and relative tolerance 1e-9 for solver
values. IDs, ticks, event order, inventory and rejection digests must match.
The in-flight invalid file selection is asynchronous. Each host records
that interruption tick, compares it exactly to its first frozen frame and
requires byte-identical continuation against native from there. Only the
timing of that user input is host-specific. All scheduled boundaries must
match across hosts. Binary, browser build and ZIP metadata can differ.

For a contact-loaded checkpoint, return to the originating native platform
after offline Studio. The [replay bounds](live-checkpoints.md#compatibility)
permit small free-body differences during independent verification. Switching
native operating systems mid-run can exceed those bounds. In a separate
Windows → Studio → Linux trial the removed-stop run was rejected on return
at tick 52,223. Keep the source archive and use the originating platform.

1. Edit each slide and lid in turn. Compare scoped motion, receipts and peer
   isolation on both hosts. Exercise Studio sessions and a saved XY program.
2. Save, close, restore and advance the factory. Check rollback, credential
   rejection and the material ledger using the [live profiles](live-checkpoints.md).
3. Assemble and verify the locator on the installed runtime. Regenerate the
   uninterrupted controls. Run native → offline Studio → fresh native for
   present, removed and restored stops. Require 2/0/2 conforming spacers and
   rejection of a fresh request for spent stock without changing receipts.

These are simulated results for separate supported workcells. The same installed
runtime handles all cases. The trial uses deterministic policies and does not
test the optional Goose build or certify unrelated demos. The combined
workspace installer and OpenForma adapter remain compatibility routes only.
For existing projects, keep compatible v2 live saves intact. Import v1 scenes
with native package import and start a new configured run. Guided jobs retain
their own importer. Follow the [migration guidance](live-checkpoints.md#credential-exclusion-and-older-files)
for credentials and pinned assets. A replay cannot recover missing solver state.
